//! Text copied on one side appears on the other. Mutter's own interface and the desktop portal
//! have the same calls with slightly different names and arguments.

use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Result, bail};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::unix::pipe;
use tokio::time::timeout;
use zbus::{Connection, Message, ObjectPath, OwnedObjectPath, OwnedVariant, Variant};

use super::OnClipboard;

const TEXT_TYPES: &[&str] = &["text/plain;charset=utf-8", "text/plain", "UTF8_STRING", "TEXT", "STRING"];
/// Password managers mark what they copy with this.
const SECRET: &str = "x-kde-passwordManagerHint";
const MAX_CLIP: usize = 1 << 20;
const CALL: Duration = Duration::from_secs(2);

pub enum Api {
    Mutter { session: OwnedObjectPath },
    Portal { session: OwnedObjectPath },
}

pub struct Clipboard {
    conn: Connection,
    api: Api,
    /// What the phone sent last. The PC's programs fetch it from us.
    ours: Mutex<Arc<str>>,
    reading: tokio::sync::Mutex<()>,
    callback: Arc<Mutex<Option<OnClipboard>>>,
}

impl Clipboard {
    pub fn new(conn: Connection, api: Api, callback: Arc<Mutex<Option<OnClipboard>>>) -> Clipboard {
        Clipboard { conn, api, ours: Mutex::new("".into()), reading: Default::default(), callback }
    }

    async fn call<B>(&self, method: &str, body: &B) -> Result<Message>
    where
        B: serde::Serialize + zbus::DynamicType,
    {
        let (dest, path, iface) = match &self.api {
            Api::Mutter { session } => (super::mutter::RD, session.as_ref(), super::mutter::RD_SESSION),
            Api::Portal { .. } => {
                (super::portal::BUS, ObjectPath::try_from(super::portal::PATH)?, super::portal::CLIPBOARD)
            }
        };
        Ok(timeout(CALL, self.conn.call_method(Some(dest), path, Some(iface), method, body)).await??)
    }

    pub async fn set(&self, text: &str) -> Result<()> {
        let mut end = text.len().min(MAX_CLIP);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        *self.ours.lock().unwrap() = text[..end].into();
        let types = Variant::from(TEXT_TYPES.to_vec());
        match &self.api {
            Api::Mutter { .. } => self.call("SetSelection", &(HashMap::from([("mime-types", types)]),)).await?,
            Api::Portal { session } => {
                self.call("SetSelection", &(session, HashMap::from([("mime_types", types)]))).await?
            }
        };
        Ok(())
    }

    /// A program on the PC pastes: hand over our text.
    pub async fn transfer(&self, serial: u32) {
        let done = self.write(serial).await;
        if let Err(e) = &done {
            log::warn!("clipboard write failed: {e:#}");
        }
        let ok = done.is_ok();
        let _ = match &self.api {
            Api::Mutter { .. } => self.call("SelectionWriteDone", &(serial, ok)).await,
            Api::Portal { session } => self.call("SelectionWriteDone", &(session, serial, ok)).await,
        };
    }

    async fn write(&self, serial: u32) -> Result<()> {
        let reply = match &self.api {
            Api::Mutter { .. } => self.call("SelectionWrite", &(serial,)).await?,
            Api::Portal { session } => self.call("SelectionWrite", &(session, serial)).await?,
        };
        let mut pipe = pipe::Sender::from_owned_fd(descriptor(&reply)?)?;
        let text = self.ours.lock().unwrap().clone();
        for part in text.as_bytes().chunks(64 << 10) {
            timeout(CALL, pipe.write_all(part)).await??;
        }
        Ok(())
    }

    /// Something was copied on the PC: read it and hand it to the phones.
    pub async fn owner_changed(&self, options: &HashMap<String, OwnedVariant>) {
        let get = |key: &str| options.get(key).or_else(|| options.get(&key.replace('-', "_")));
        if get("session-is-owner").is_some_and(|v| matches!(**v, Variant::Bool(true))) {
            return;
        }
        let mut offered = vec![];
        if let Some(v) = get("mime-types") {
            strings(v, &mut offered);
        }
        if offered.iter().any(|t| t == SECRET) {
            return log::info!("a password was copied on the PC; it stays there");
        }
        let Some(wanted) = TEXT_TYPES.iter().find(|t| offered.iter().any(|o| o == *t)) else { return };
        let _one_at_a_time = self.reading.lock().await;
        for wait in [0, 120] {
            // a new owner may need a moment until it can serve its text
            tokio::time::sleep(Duration::from_millis(wait)).await;
            match self.read(wanted).await {
                Ok(text) if !text.is_empty() => {
                    let callback = self.callback.lock().unwrap().clone();
                    if let Some(f) = callback.filter(|_| *text != **self.ours.lock().unwrap()) {
                        f(text);
                    }
                    return;
                }
                Ok(_) => {}
                Err(e) => log::debug!("clipboard read failed: {e:#}"),
            }
        }
    }

    async fn read(&self, mime: &str) -> Result<String> {
        let reply = match &self.api {
            Api::Mutter { .. } => self.call("SelectionRead", &(mime,)).await?,
            Api::Portal { session } => self.call("SelectionRead", &(session, mime)).await?,
        };
        let mut pipe = pipe::Receiver::from_owned_fd(descriptor(&reply)?)?;
        let mut data = vec![];
        let mut part = vec![0; 64 << 10];
        loop {
            match timeout(CALL, pipe.read(&mut part)).await?? {
                0 => break,
                n => data.extend_from_slice(&part[..n]),
            }
            if data.len() > MAX_CLIP {
                bail!("more than {MAX_CLIP} bytes");
            }
        }
        Ok(String::from_utf8_lossy(&data).into_owned())
    }
}

pub fn descriptor(reply: &Message) -> Result<OwnedFd> {
    let body = reply.body();
    let (fd,): (zbus::Fd<'_>,) = body.deserialize()?;
    Ok(std::os::fd::AsFd::as_fd(&fd).try_clone_to_owned()?)
}

/// Every string in a value: the desktops wrap this list in a structure, some of them twice.
fn strings(v: &Variant<'_>, out: &mut Vec<String>) {
    match v {
        Variant::Str(s) => out.push(s.to_string()),
        Variant::Variant(v) => strings(v, out),
        Variant::Array(a) => a.iter().for_each(|v| strings(v, out)),
        Variant::Structure(s) => s.fields().iter().for_each(|v| strings(v, out)),
        _ => {}
    }
}
