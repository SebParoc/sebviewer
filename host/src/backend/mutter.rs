//! GNOME, through the interface that its own Remote Desktop uses. Unlike the desktop portal it
//! never asks "share your screen?", which nobody could answer on a PC that just woke up alone.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use futures_util::StreamExt;
use tokio::runtime::Handle;
use tokio::time::timeout;
use zbus::{Connection, Fd, Message, MessageStream, OwnedObjectPath, OwnedVariant, Variant};

use super::clipboard::{Api, Clipboard};
use super::pipewire::Capture;
use super::{Backend, Frame, OnClipboard, evdev_button, keymap};
use crate::keys::{keysym_for_char, keysym_for_name};

pub const RD: &str = "org.gnome.Mutter.RemoteDesktop";
pub const RD_SESSION: &str = "org.gnome.Mutter.RemoteDesktop.Session";
const RD_PATH: &str = "/org/gnome/Mutter/RemoteDesktop";
const SC: &str = "org.gnome.Mutter.ScreenCast";
const SC_PATH: &str = "/org/gnome/Mutter/ScreenCast";
const SC_SESSION: &str = "org.gnome.Mutter.ScreenCast.Session";
const DISPLAY: &str = "org.gnome.Mutter.DisplayConfig";
const DISPLAY_PATH: &str = "/org/gnome/Mutter/DisplayConfig";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const CURSOR_IN_PICTURE: u32 = 1;
const CALL: Duration = Duration::from_secs(5);
/// A key code that no layout gives a meaning.
const NO_KEY: u32 = 240;

type Monitor = ((String, String, String, String), Vec<Mode>, HashMap<String, OwnedVariant>);
type Mode = (String, i32, i32, f64, f64, Vec<f64>, HashMap<String, OwnedVariant>);
type Logical = (i32, i32, f64, u32, bool, Vec<(String, String, String, String)>, HashMap<String, OwnedVariant>);
type Displays = (u32, Vec<Monitor>, Vec<Logical>, HashMap<String, OwnedVariant>);

/// Whether GNOME answers on the bus. At login this program can start a moment before GNOME does.
pub fn available(rt: &Handle) -> bool {
    let gnome = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.split(':').any(|d| d == "GNOME"));
    let tries = if gnome { 50 } else { 1 };
    rt.block_on(async {
        let conn = Connection::session().await.ok()?;
        let dbus = "org.freedesktop.DBus";
        for i in 0..tries {
            if i > 0 {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            let owner = conn.call_method(Some(dbus), "/org/freedesktop/DBus", Some(dbus), "GetNameOwner", &(RD,));
            if timeout(CALL, owner).await.ok()?.is_ok() {
                return Some(());
            }
        }
        None
    })
    .is_some()
}

struct Session {
    conn: Connection,
    path: OwnedObjectPath,
    stream: OwnedObjectPath,
    capture: Capture,
    clipboard: Option<Arc<Clipboard>>,
    /// this GNOME can take a keyboard layout from us
    keymaps: bool,
    open: Arc<AtomicBool>,
    watcher: tokio::task::JoinHandle<()>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.watcher.abort();
    }
}

#[derive(Default)]
struct Pressed {
    keys: BTreeSet<u32>,
    buttons: BTreeSet<i32>,
}

pub struct MutterBackend {
    rt: Handle,
    session: Mutex<Option<Arc<Session>>>,
    pressed: Mutex<Pressed>,
    on_clipboard: Arc<Mutex<Option<OnClipboard>>>,
}

async fn call<B>(conn: &Connection, dest: &str, path: &str, iface: &str, method: &str, body: &B) -> Result<Message>
where
    B: serde::Serialize + zbus::DynamicType,
{
    let reply = timeout(CALL, conn.call_method(Some(dest), path, Some(iface), method, body)).await;
    reply.with_context(|| format!("{method}: no answer"))?.map_err(|e| anyhow!("{method}: {e}"))
}

fn path_of(reply: &Message) -> Result<OwnedObjectPath> {
    Ok(reply.body().deserialize::<(OwnedObjectPath,)>()?.0)
}

async fn property(conn: &Connection, path: &str, name: &str) -> Result<OwnedVariant> {
    let reply = call(conn, RD, path, PROPERTIES, "Get", &(RD_SESSION, name)).await?;
    Ok(reply.body().deserialize::<(OwnedVariant,)>()?.0)
}

async fn primary_monitor(conn: &Connection) -> Result<String> {
    let reply = call(conn, DISPLAY, DISPLAY_PATH, DISPLAY, "GetCurrentState", &()).await?;
    let (_, monitors, logical, _): Displays = reply.body().deserialize()?;
    let primary = logical.iter().filter(|l| l.4).find_map(|l| l.5.first());
    primary.or_else(|| monitors.first().map(|m| &m.0)).map(|m| m.0.clone()).context("no monitor is on")
}

/// Mutter describes a "KeymapCapabilities" property but never fills it in, so look for the method.
async fn takes_keymaps(conn: &Connection, path: &str) -> bool {
    let reply = call(conn, RD, path, "org.freedesktop.DBus.Introspectable", "Introspect", &()).await;
    reply.is_ok_and(|r| r.body().deserialize::<(String,)>().is_ok_and(|(xml,)| xml.contains("\"SetKeymap\"")))
}

impl Session {
    async fn open(on_clipboard: Arc<Mutex<Option<OnClipboard>>>) -> Result<Session> {
        // One connection per session: if this process dies, GNOME ends the session with it.
        let conn = Connection::session().await?;
        // The only signal that is broadcast; the others are addressed to us.
        let rule = format!("type='signal',sender='{RD}',interface='{RD_SESSION}',member='Closed'");
        let dbus = "org.freedesktop.DBus";
        call(&conn, dbus, "/org/freedesktop/DBus", dbus, "AddMatch", &(rule.as_str(),)).await?;
        let mut signals = MessageStream::from(&conn);

        let path = path_of(&call(&conn, RD, RD_PATH, RD, "CreateSession", &()).await?)?;
        let id = property(&conn, &path, "SessionId").await?;
        let options = HashMap::from([("remote-desktop-session-id", &*id)]);
        let cast = path_of(&call(&conn, SC, SC_PATH, SC, "CreateSession", &(options,)).await?)?;
        let monitor = primary_monitor(&conn).await?;
        let options = HashMap::from([("cursor-mode", Variant::U32(CURSOR_IN_PICTURE))]);
        let stream =
            path_of(&call(&conn, SC, &cast, SC_SESSION, "RecordMonitor", &(monitor.as_str(), options)).await?)?;
        call(&conn, RD, &path, RD_SESSION, "Start", &()).await?;
        let node = timeout(Duration::from_secs(10), async {
            while let Some(message) = signals.next().await {
                let Ok(m) = message else { continue };
                let h = m.header();
                if h.member().is_some_and(|n| n.as_str() == "PipeWireStreamAdded")
                    && h.path().is_some_and(|p| p.as_str() == stream.as_str())
                {
                    return Ok(m.body().deserialize::<(u32,)>()?.0);
                }
            }
            bail!("the D-Bus connection ended")
        })
        .await
        .context("GNOME did not provide a PipeWire stream")??;

        let clipboard = match call(
            &conn,
            RD,
            &path,
            RD_SESSION,
            "EnableClipboard",
            &(HashMap::<&str, Variant<'_>>::new(),),
        )
        .await
        {
            Ok(_) => Some(Arc::new(Clipboard::new(conn.clone(), Api::Mutter { session: path.clone() }, on_clipboard))),
            Err(e) => {
                log::info!("clipboard not available: {e:#}");
                None
            }
        };
        let keymaps = takes_keymaps(&conn, &path).await;
        let open = Arc::new(AtomicBool::new(true));
        let watcher = tokio::spawn(watch(signals, path.clone(), clipboard.clone(), open.clone()));

        // GNOME makes our keyboard and mouse when they are first used. On a PC without its own,
        // programs only then start to listen, and that first key or click would be lost.
        let _ = call(&conn, RD, &path, RD_SESSION, "NotifyPointerMotionRelative", &(0.0, 0.0)).await;
        for down in [true, false] {
            let _ = call(&conn, RD, &path, RD_SESSION, "NotifyKeyboardKeycode", &(NO_KEY, down)).await;
        }
        let capture = tokio::task::spawn_blocking(move || Capture::start(node, None)).await??;
        let (w, h) = capture.size();
        log::info!(
            "GNOME remote desktop session started on {monitor}, {w}x{h}, clipboard {}, typing {}",
            if clipboard.is_some() { "on" } else { "off" },
            if keymaps { "any character" } else { "only what is on the keyboard layout (needs a newer GNOME)" },
        );
        Ok(Session { conn, path, stream, capture, clipboard, keymaps, open, watcher })
    }

    fn alive(&self) -> bool {
        self.open.load(Relaxed) && !self.capture.ended()
    }

    async fn rd<B>(&self, method: &str, body: &B) -> Result<Message>
    where
        B: serde::Serialize + zbus::DynamicType,
    {
        call(&self.conn, RD, &self.path, RD_SESSION, method, body).await
    }

    async fn layout_is_latin(&self) -> bool {
        let Ok(current) = property(&self.conn, &self.path, "CurrentKeymap").await else { return true };
        let Variant::Dict(d) = &*current else { return true };
        d.iter().all(|(k, v)| {
            let name = match v {
                Variant::Variant(v) => v,
                v => v,
            };
            match (k, name) {
                (Variant::Str(k), Variant::Str(name)) if k.as_str() == "name" => keymap::is_latin(name),
                _ => true,
            }
        })
    }

    async fn type_with_keymaps(&self, text: &str, cancelled: &dyn Fn() -> bool) -> Result<()> {
        let mut result = Ok(());
        'text: for map in keymap::split(text) {
            let options = HashMap::from([
                ("keymap-type", Variant::U32(0)),
                ("xkb-keymap-format", Variant::U32(1)),
                ("xkb-keymap", Variant::from(Fd::from(keymap::to_fd(&map.text)?))),
                ("xkb-keymap-layout-index", Variant::U32(0)),
                // Not locked: a lock would outlive this process if it were killed right now.
                ("lock-keymap", Variant::Bool(false)),
            ]);
            result = self.rd("SetKeymap", &(options,)).await.map(drop);
            if result.is_err() {
                break;
            }
            for code in map.presses {
                if cancelled() {
                    break 'text;
                }
                for down in [true, false] {
                    result = self.rd("NotifyKeyboardKeycode", &(code, down)).await.map(drop);
                    if result.is_err() {
                        break 'text;
                    }
                }
            }
        }
        // No options: back to the user's own layout.
        let nothing = HashMap::<&str, Variant<'_>>::new();
        if let Err(first) = self.rd("SetKeymap", &(&nothing,)).await {
            log::warn!("could not restore the keyboard layout, trying again: {first:#}");
            self.rd("SetKeymap", &(&nothing,)).await?;
        }
        result
    }
}

async fn watch(
    mut signals: MessageStream,
    path: OwnedObjectPath,
    clipboard: Option<Arc<Clipboard>>,
    open: Arc<AtomicBool>,
) {
    while let Some(message) = signals.next().await {
        let Ok(m) = message else { continue };
        let h = m.header();
        // GNOME 51 sends the clipboard's signals a second time, on its new clipboard interface.
        if h.interface().is_none_or(|i| i.as_str() != RD_SESSION)
            || h.path().is_none_or(|p| p.as_str() != path.as_str())
        {
            continue;
        }
        match (h.member().map(|n| n.as_str()), &clipboard) {
            (Some("Closed"), _) => {
                if open.load(Relaxed) {
                    log::warn!("The desktop closed the screen sharing session");
                }
                break;
            }
            (Some("SelectionTransfer"), Some(c)) => {
                if let Ok((_, serial)) = m.body().deserialize::<(String, u32)>() {
                    let c = c.clone();
                    tokio::spawn(async move { c.transfer(serial).await });
                }
            }
            (Some("SelectionOwnerChanged"), Some(c)) => {
                if let Ok((options,)) = m.body().deserialize::<(HashMap<String, OwnedVariant>,)>() {
                    let c = c.clone();
                    tokio::spawn(async move { c.owner_changed(&options).await });
                }
            }
            _ => {}
        }
    }
    open.store(false, Relaxed);
}

impl MutterBackend {
    pub fn new(rt: Handle) -> MutterBackend {
        MutterBackend { rt, session: Mutex::default(), pressed: Mutex::default(), on_clipboard: Arc::default() }
    }

    fn session(&self) -> Option<Arc<Session>> {
        self.session.lock().unwrap().clone()
    }

    /// Waits for the answer: two calls under way at once could arrive in the wrong order.
    fn notify<B>(&self, method: &str, body: &B)
    where
        B: serde::Serialize + zbus::DynamicType,
    {
        if let Some(s) = self.session().filter(|s| s.alive())
            && let Err(e) = self.rt.block_on(s.rd(method, body))
        {
            log::warn!("input failed: {e:#}");
        }
    }

    fn keysym(&self, keysym: u32, down: bool) {
        self.notify("NotifyKeyboardKeysym", &(keysym, down));
        let keys = &mut self.pressed.lock().unwrap().keys;
        if down {
            keys.insert(keysym)
        } else {
            keys.remove(&keysym)
        };
    }
}

impl Backend for MutterBackend {
    fn start(&self) -> Result<()> {
        let session = self.rt.block_on(Session::open(self.on_clipboard.clone()))?;
        *self.pressed.lock().unwrap() = Pressed::default();
        *self.session.lock().unwrap() = Some(Arc::new(session));
        Ok(())
    }

    fn stop(&self) {
        if self.alive() {
            self.release_all();
        }
        let old = self.session.lock().unwrap().take();
        if let Some(s) = old
            && s.open.swap(false, Relaxed)
        {
            let _ = self.rt.block_on(s.rd("Stop", &()));
        }
    }

    fn alive(&self) -> bool {
        self.session().is_some_and(|s| s.alive())
    }

    fn size(&self) -> (u32, u32) {
        self.session().map_or((0, 0), |s| s.capture.size())
    }

    fn next_frame(&self, limit: Duration) -> Option<Arc<Frame>> {
        match self.session() {
            Some(s) => s.capture.next_frame(limit),
            None => {
                std::thread::sleep(limit);
                None
            }
        }
    }

    fn set_active(&self, active: bool) {
        if let Some(s) = self.session() {
            s.capture.set_active(active);
        }
    }

    fn pointer_move(&self, x: f64, y: f64) {
        if let Some(s) = self.session() {
            self.notify("NotifyPointerMotionAbsolute", &(s.stream.as_str(), x, y));
        }
    }

    fn pointer_button(&self, button: i64, down: bool) {
        let Some(code) = evdev_button(button) else { return };
        self.notify("NotifyPointerButton", &(code, down));
        let buttons = &mut self.pressed.lock().unwrap().buttons;
        if down {
            buttons.insert(code)
        } else {
            buttons.remove(&code)
        };
    }

    fn scroll(&self, dx: i64, dy: i64) {
        for (axis, steps) in [(0u32, dy as i32), (1, dx as i32)] {
            if steps != 0 {
                self.notify("NotifyPointerAxisDiscrete", &(axis, steps));
            }
        }
    }

    fn key(&self, name: &str, down: bool) {
        match keysym_for_name(name) {
            Some(ks) => self.keysym(ks, down),
            None => log::debug!("unknown key {name:?}"),
        }
    }

    fn type_text(&self, text: &str, cancelled: &dyn Fn() -> bool) {
        let Some(s) = self.session().filter(|s| s.alive()) else { return };
        if s.keymaps {
            let plain = text.chars().all(keymap::on_any_latin_layout) && self.rt.block_on(s.layout_is_latin());
            if !plain {
                if let Err(e) = self.rt.block_on(s.type_with_keymaps(text, cancelled)) {
                    log::warn!("typing failed: {e:#}");
                }
                return;
            }
        }
        for c in text.chars() {
            if cancelled() {
                return;
            }
            let ks = keysym_for_char(c);
            self.keysym(ks, true);
            self.keysym(ks, false);
        }
    }

    fn release_all(&self) {
        let Pressed { keys, buttons } = std::mem::take(&mut *self.pressed.lock().unwrap());
        for ks in keys {
            self.notify("NotifyKeyboardKeysym", &(ks, false));
        }
        for code in buttons {
            self.notify("NotifyPointerButton", &(code, false));
        }
    }

    fn set_clipboard(&self, text: &str) {
        if let Some(c) = self.session().and_then(|s| s.clipboard.clone())
            && let Err(e) = self.rt.block_on(c.set(text))
        {
            log::warn!("could not set the clipboard: {e:#}");
        }
    }

    fn on_clipboard(&self, callback: OnClipboard) {
        *self.on_clipboard.lock().unwrap() = Some(callback);
    }
}
