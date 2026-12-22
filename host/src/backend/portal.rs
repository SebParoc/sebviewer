//! Wayland desktops other than GNOME (KDE…), through the desktop portal. It asks once which
//! screen to share, and gives a token so that it needn't ask again.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use futures_util::StreamExt;
use tokio::runtime::Handle;
use tokio::time::timeout;
use zbus::{Connection, Message, MessageStream, OwnedObjectPath, OwnedVariant, Variant};

use super::clipboard::{Api, Clipboard, descriptor};
use super::pipewire::Capture;
use super::{Backend, Frame, OnClipboard, evdev_button};
use crate::config;
use crate::keys::{keysym_for_char, keysym_for_name};

pub const BUS: &str = "org.freedesktop.portal.Desktop";
pub const PATH: &str = "/org/freedesktop/portal/desktop";
pub const CLIPBOARD: &str = "org.freedesktop.portal.Clipboard";
const REMOTE: &str = "org.freedesktop.portal.RemoteDesktop";
const SCREENCAST: &str = "org.freedesktop.portal.ScreenCast";
const SESSION: &str = "org.freedesktop.portal.Session";
const REQUEST: &str = "org.freedesktop.portal.Request";
const TOKEN: &str = "portal_restore_token";

const KEYBOARD_AND_POINTER: u32 = 1 | 2;
const MONITOR: u32 = 1;
const CURSOR_IN_PICTURE: u32 = 2;
const UNTIL_REVOKED: u32 = 2;
const CALL: Duration = Duration::from_secs(5);
/// For the dialog. While it is open nobody else can sign in, so it can't stay for ever.
const ANSWER: Duration = Duration::from_secs(180);

type Options<'a> = HashMap<&'a str, Variant<'a>>;
type Results = HashMap<String, OwnedVariant>;

struct Session {
    conn: Connection,
    path: OwnedObjectPath,
    node: u32,
    capture: Capture,
    clipboard: Option<Arc<Clipboard>>,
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
    keys: BTreeSet<i32>,
    buttons: BTreeSet<i32>,
}

pub struct PortalBackend {
    rt: Handle,
    session: Mutex<Option<Arc<Session>>>,
    pressed: Mutex<Pressed>,
    on_clipboard: Arc<Mutex<Option<OnClipboard>>>,
}

fn token() -> String {
    static COUNT: AtomicU32 = AtomicU32::new(1);
    format!("sebviewer{}_{}", std::process::id(), COUNT.fetch_add(1, Relaxed))
}

async fn call<B>(conn: &Connection, path: &str, iface: &str, method: &str, body: &B) -> Result<Message>
where
    B: serde::Serialize + zbus::DynamicType,
{
    let reply = timeout(CALL, conn.call_method(Some(BUS), path, Some(iface), method, body)).await;
    reply.with_context(|| format!("{method}: no answer"))?.map_err(|e| anyhow!("{method}: {e}"))
}

fn number(results: &Results, key: &str) -> u32 {
    match results.get(key).map(|v| &**v) {
        Some(Variant::U32(n)) => *n,
        _ => 0,
    }
}

/// A portal request is answered later, with a signal.
struct Requests<'a> {
    conn: &'a Connection,
    signals: MessageStream,
}

impl Requests<'_> {
    async fn send<B, F>(&mut self, iface: &str, method: &str, mut options: Options<'_>, body: F) -> Result<Results>
    where
        B: serde::Serialize + zbus::DynamicType,
        F: FnOnce(Options<'_>) -> B,
    {
        let token = token();
        let me = self.conn.unique_name().context("not on a bus")?.trim_start_matches(':').replace('.', "_");
        let request = format!("{PATH}/request/{me}/{token}");
        options.insert("handle_token", Variant::from(token.as_str()));
        let body = body(options);
        call(self.conn, PATH, iface, method, &body).await?;
        let answer = async {
            while let Some(message) = self.signals.next().await {
                let Ok(m) = message else { continue };
                let h = m.header();
                if h.member().is_some_and(|n| n.as_str() == "Response")
                    && h.path().is_some_and(|p| p.as_str() == request)
                {
                    let (code, results): (u32, Results) = m.body().deserialize()?;
                    if code != 0 {
                        bail!("{method} was cancelled or failed (code {code})");
                    }
                    return Ok(results);
                }
            }
            bail!("the D-Bus connection ended")
        };
        timeout(ANSWER, answer).await.with_context(|| format!("{method}: nobody answered the dialog on the PC"))?
    }
}

struct Granted {
    path: OwnedObjectPath,
    results: Results,
}

impl Granted {
    fn may_control(&self) -> bool {
        number(&self.results, "devices") & KEYBOARD_AND_POINTER == KEYBOARD_AND_POINTER
    }
}

async fn ask(requests: &mut Requests<'_>, saved: Option<&str>) -> Result<Granted> {
    let conn = requests.conn;
    let session_token = token();
    let options = HashMap::from([("session_handle_token", Variant::from(session_token.as_str()))]);
    let created = requests.send(REMOTE, "CreateSession", options, |o| (to_owned(o),)).await?;
    let path: OwnedObjectPath = match created.get("session_handle").map(|v| &**v) {
        Some(Variant::Str(s)) => OwnedObjectPath::try_from(s.as_str())?,
        Some(Variant::ObjectPath(p)) => p.to_owned().into(),
        _ => bail!("the portal gave no session"),
    };
    let mut devices =
        HashMap::from([("types", Variant::U32(KEYBOARD_AND_POINTER)), ("persist_mode", Variant::U32(UNTIL_REVOKED))]);
    if let Some(t) = saved {
        devices.insert("restore_token", Variant::from(t));
    }
    let p = path.clone();
    requests.send(REMOTE, "SelectDevices", devices, move |o| (p, to_owned(o))).await?;
    let sources = HashMap::from([
        ("types", Variant::U32(MONITOR)),
        ("multiple", Variant::Bool(false)),
        ("cursor_mode", Variant::U32(CURSOR_IN_PICTURE)),
    ]);
    let p = path.clone();
    requests.send(SCREENCAST, "SelectSources", sources, move |o| (p, to_owned(o))).await?;
    if let Err(e) = call(conn, PATH, CLIPBOARD, "RequestClipboard", &(&path, Options::new())).await {
        log::info!("the portal has no clipboard: {e:#}");
    }
    if saved.is_none() {
        log::warn!(
            "A system dialog is asking which screen to share. Pick your monitor, turn on remote interaction (keyboard and mouse) and press Share. Only needed once."
        );
    }
    let p = path.clone();
    let results = requests.send(REMOTE, "Start", HashMap::new(), move |o| (p, "", to_owned(o))).await?;
    log::info!("The portal granted devices {}", number(&results, "devices"));
    Ok(Granted { path, results })
}

fn to_owned(options: Options<'_>) -> HashMap<String, OwnedVariant> {
    options.into_iter().filter_map(|(k, v)| Some((k.to_owned(), v.try_into_owned().ok()?))).collect()
}

impl Session {
    fn alive(&self) -> bool {
        self.open.load(Relaxed) && !self.capture.ended()
    }

    async fn open(on_clipboard: Arc<Mutex<Option<OnClipboard>>>) -> Result<Session> {
        let conn = Connection::session().await?;
        for iface in [REQUEST, SESSION, CLIPBOARD] {
            let rule = format!("type='signal',sender='{BUS}',interface='{iface}'");
            let dbus = "org.freedesktop.DBus";
            conn.call_method(Some(dbus), "/org/freedesktop/DBus", Some(dbus), "AddMatch", &(rule.as_str(),)).await?;
        }
        let mut requests = Requests { conn: &conn, signals: MessageStream::from(&conn) };
        let mut cfg = config::load();
        let saved = cfg.get(TOKEN).and_then(|v| v.as_str()).map(str::to_owned);
        let mut granted = ask(&mut requests, saved.as_deref()).await?;
        if saved.is_some() && !granted.may_control() {
            // An old token can bring back the picture without keyboard and mouse.
            log::warn!(
                "The saved permission doesn't include keyboard and mouse; asking again. Turn on remote interaction in the dialog on the PC."
            );
            let _ = call(&conn, &granted.path, SESSION, "Close", &()).await;
            cfg.remove(TOKEN);
            config::save(&cfg)?;
            granted = ask(&mut requests, None).await?;
        }
        if !granted.may_control() {
            log::error!(
                "Remote interaction was not allowed: the phone will see the screen but can't use it. To be asked again, run with --reset-permissions."
            );
        }
        if let Some(Variant::Str(new)) = granted.results.get("restore_token").map(|v| &**v)
            && Some(new.as_str()) != saved.as_deref()
        {
            cfg.insert(TOKEN.into(), new.as_str().into());
            config::save(&cfg)?;
        }
        let node = first_stream(&granted.results).context("no screen was shared")?;
        let path = granted.path;
        let clipboard = matches!(granted.results.get("clipboard_enabled").map(|v| &**v), Some(Variant::Bool(true)))
            .then(|| Arc::new(Clipboard::new(conn.clone(), Api::Portal { session: path.clone() }, on_clipboard)));
        let open = Arc::new(AtomicBool::new(true));
        let watcher = tokio::spawn(watch(requests.signals, path.clone(), clipboard.clone(), open.clone()));
        let reply = call(&conn, PATH, SCREENCAST, "OpenPipeWireRemote", &(&path, Options::new())).await?;
        let remote = descriptor(&reply)?;
        let capture = tokio::task::spawn_blocking(move || Capture::start(node, Some(remote))).await??;
        let (w, h) = capture.size();
        log::info!("Portal session started, {w}x{h}, clipboard {}", if clipboard.is_some() { "on" } else { "off" });
        Ok(Session { conn, path, node, capture, clipboard, open, watcher })
    }
}

/// `streams` is a list of (PipeWire node, properties).
fn first_stream(results: &Results) -> Option<u32> {
    let Variant::Array(streams) = &**results.get("streams")? else { return None };
    let first = streams.iter().next()?;
    let Variant::Structure(s) = first else { return None };
    match s.fields().first()? {
        Variant::U32(node) => Some(*node),
        _ => None,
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
        match (h.interface().map(|i| i.as_str()), h.member().map(|n| n.as_str())) {
            (Some(SESSION), Some("Closed")) if h.path().is_some_and(|p| p.as_str() == path.as_str()) => {
                if open.load(Relaxed) {
                    log::warn!("The desktop closed the screen sharing session");
                }
                break;
            }
            (Some(CLIPBOARD), Some("SelectionTransfer")) => {
                if let (Some(c), Ok((session, _, serial))) =
                    (&clipboard, m.body().deserialize::<(OwnedObjectPath, String, u32)>())
                    && session == path
                {
                    let c = c.clone();
                    tokio::spawn(async move { c.transfer(serial).await });
                }
            }
            (Some(CLIPBOARD), Some("SelectionOwnerChanged")) => {
                if let (Some(c), Ok((session, options))) =
                    (&clipboard, m.body().deserialize::<(OwnedObjectPath, Results)>())
                    && session == path
                {
                    let c = c.clone();
                    tokio::spawn(async move { c.owner_changed(&options).await });
                }
            }
            _ => {}
        }
    }
    open.store(false, Relaxed);
}

impl PortalBackend {
    pub fn new(rt: Handle) -> PortalBackend {
        PortalBackend { rt, session: Mutex::default(), pressed: Mutex::default(), on_clipboard: Arc::default() }
    }

    fn session(&self) -> Option<Arc<Session>> {
        self.session.lock().unwrap().clone()
    }

    /// Waits for the answer. The portal handles calls on several threads: a press and its release
    /// under way at once could swap places, and the key would stay down for good.
    fn notify<B>(&self, method: &str, body: impl FnOnce(OwnedObjectPath, Options<'static>, u32) -> B)
    where
        B: serde::Serialize + zbus::DynamicType,
    {
        let Some(s) = self.session().filter(|s| s.alive()) else { return };
        let body = body(s.path.clone(), Options::new(), s.node);
        if let Err(e) = self.rt.block_on(call(&s.conn, PATH, REMOTE, method, &body)) {
            log::warn!("input failed: {e:#}");
        }
    }

    fn keysym(&self, keysym: u32, down: bool) {
        let ks = keysym as i32;
        self.notify("NotifyKeyboardKeysym", |s, o, _| (s, o, ks, u32::from(down)));
        let keys = &mut self.pressed.lock().unwrap().keys;
        if down {
            keys.insert(ks)
        } else {
            keys.remove(&ks)
        };
    }
}

impl Backend for PortalBackend {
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
            let _ = self.rt.block_on(call(&s.conn, &s.path, SESSION, "Close", &()));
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
        self.notify("NotifyPointerMotionAbsolute", |s, o, node| (s, o, node, x, y));
    }

    fn pointer_button(&self, button: i64, down: bool) {
        let Some(code) = evdev_button(button) else { return };
        self.notify("NotifyPointerButton", |s, o, _| (s, o, code, u32::from(down)));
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
                self.notify("NotifyPointerAxisDiscrete", |s, o, _| (s, o, axis, steps));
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
            self.notify("NotifyKeyboardKeysym", |s, o, _| (s, o, ks, 0u32));
        }
        for code in buttons {
            self.notify("NotifyPointerButton", |s, o, _| (s, o, code, 0u32));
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
