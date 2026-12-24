//! The WebSocket server the phones talk to. PROTOCOL.md describes every message.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::IpAddr;
use std::os::fd::{AsRawFd, RawFd};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, mpsc, watch};
use tokio::time::{sleep, sleep_until, timeout, timeout_at};
use tokio_tungstenite::tungstenite::handshake::server::{Callback, ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig, frame::coding::CloseCode};
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_tungstenite::{WebSocketStream, accept_hdr_async_with_config};

use crate::auth::{Lockout, pin_matches};
use crate::backend::Backend;
use crate::input::{Action, InputQueue, Owner};
use crate::link::Link;
use crate::net;
use crate::stream::{Pictures, Stream, Viewer};

/// A client that never acknowledges pictures gets two of them this often.
const ACK_TIMEOUT: Duration = Duration::from_secs(3);
/// One that does is waited for: more pictures would only queue up behind the late ones.
const LATE_ACK_TIMEOUT: Duration = Duration::from_secs(20);
/// App versions up to 0.8.0 restart the fade of their "Connecting" overlay on every picture, and
/// while it is there it swallows all touches. A gap after the first picture lets it finish.
const FIRST_PICTURE_PAUSE: Duration = Duration::from_millis(350);
const SIGN_IN_TIME: Duration = Duration::from_secs(10);
const CLOSE_TIME: Duration = Duration::from_secs(3);
const KEEPALIVE: Duration = Duration::from_secs(20);
/// The app sends a ping every 2 s. After this long without a word it is out of reach.
const SILENCE: Duration = Duration::from_secs(6);
const MAX_MESSAGE: usize = 1 << 20;
const MAX_FIRST_MESSAGE: usize = 4096;
const MAX_CLIENTS: usize = 8;
const MAX_TERMINALS: usize = 8;
const MAX_PENDING: usize = 32;
const MAX_PENDING_PER_ADDRESS: usize = 8;
const MAX_SCROLL: i64 = 50;
const MAX_TEXT_CHARS: usize = 65_536;
const MAX_HELD: usize = 64;
/// A dead capture is given this long to be restarted by the next sign-in, then restarts by itself.
const RESTART_AFTER: Duration = Duration::from_millis(1500);
const RESTART_MAX_WAIT: Duration = Duration::from_secs(30);

type Ws = WebSocketStream<TcpStream>;

pub struct Server {
    backend: Arc<dyn Backend>,
    pub stream: Arc<Stream>,
    pub input: Arc<InputQueue>,
    /// How often a phone has moved, clicked or typed: Claude stops when the user takes over.
    pub touches: AtomicU64,
    pin: Option<String>,
    hostname: String,
    lockout: Mutex<Lockout>,
    clients: Mutex<HashMap<u64, mpsc::Sender<Message>>>,
    pending: Arc<Mutex<HashMap<IpAddr, usize>>>,
    restarting: Mutex<()>,
    next_id: AtomicU64,
    /// How many phones are in the terminal section (term.rs).
    terminals: AtomicUsize,
}

/// Counts a connection that has not signed in yet.
struct Pending(Arc<Mutex<HashMap<IpAddr, usize>>>, IpAddr);

impl Drop for Pending {
    fn drop(&mut self) {
        let mut map = self.0.lock().unwrap();
        if let Some(n) = map.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                map.remove(&self.1);
            }
        }
    }
}

impl Server {
    pub fn new(
        backend: Arc<dyn Backend>,
        stream: Arc<Stream>,
        input: Arc<InputQueue>,
        pin: Option<String>,
        hostname: String,
    ) -> Arc<Server> {
        let server = Arc::new(Server {
            backend: backend.clone(),
            stream,
            input,
            touches: AtomicU64::new(0),
            pin,
            hostname,
            lockout: Mutex::default(),
            clients: Mutex::default(),
            pending: Arc::default(),
            restarting: Mutex::default(),
            next_id: AtomicU64::new(1),
            terminals: AtomicUsize::new(0),
        });
        let weak = Arc::downgrade(&server);
        backend.on_clipboard(Arc::new(move |text: String| {
            if let Some(s) = weak.upgrade() {
                s.clipboard_from_pc(&text);
            }
        }));
        server
    }

    /// Runs until `stop` turns true, then says goodbye to everyone.
    pub async fn serve(self: &Arc<Self>, listener: TcpListener, mut stop: watch::Receiver<bool>) {
        let mut tasks = tokio::task::JoinSet::new();
        let for_clients = stop.clone();
        let supervisor = tokio::spawn(self.clone().keep_capturing());
        loop {
            tokio::select! {
                _ = stop.wait_for(|s| *s) => break,
                Some(_) = tasks.join_next() => {}
                accepted = listener.accept() => match accepted {
                    Ok((tcp, peer)) => {
                        let ip = peer.ip().to_canonical();
                        if let Some(pending) = self.admit(ip) {
                            tasks.spawn(self.clone().handle(tcp, ip, pending, for_clients.clone()));
                        }
                    }
                    Err(e) => {
                        log::warn!("could not accept a connection: {e}");
                        sleep(Duration::from_millis(100)).await;
                    }
                },
            }
        }
        supervisor.abort();
        drop(listener);
        let _ =
            timeout(CLOSE_TIME + Duration::from_secs(1), async { while tasks.join_next().await.is_some() {} }).await;
    }

    fn admit(&self, ip: IpAddr) -> Option<Pending> {
        let mut map = self.pending.lock().unwrap();
        if map.values().sum::<usize>() >= MAX_PENDING || map.get(&ip).is_some_and(|n| *n >= MAX_PENDING_PER_ADDRESS) {
            log::debug!("too many unfinished sign-ins, turned {ip} away");
            return None;
        }
        *map.entry(ip).or_default() += 1;
        Some(Pending(self.pending.clone(), ip))
    }

    // ------------------------------------------------------------ capture
    fn ensure_capture(&self) -> anyhow::Result<()> {
        let _one_at_a_time = self.restarting.lock().unwrap();
        if self.backend.alive() {
            return Ok(());
        }
        log::info!("Starting screen capture");
        self.backend.stop();
        self.backend.start()
    }

    pub async fn ensure_capture_async(self: &Arc<Self>) -> anyhow::Result<()> {
        let s = self.clone();
        tokio::task::spawn_blocking(move || s.ensure_capture()).await?
    }

    /// Brings the capture back after a suspend or an ended share while phones are connected.
    async fn keep_capturing(self: Arc<Self>) {
        let mut wait = RESTART_AFTER;
        let mut dead_since: Option<Instant> = None;
        loop {
            sleep(Duration::from_millis(250)).await;
            if self.backend.alive() || self.clients.lock().unwrap().is_empty() {
                dead_since = None;
                wait = RESTART_AFTER;
                continue;
            }
            if dead_since.get_or_insert_with(Instant::now).elapsed() < wait {
                continue;
            }
            log::warn!("Screen capture stopped, starting it again");
            if let Err(e) = self.ensure_capture_async().await {
                wait = (wait * 2).min(RESTART_MAX_WAIT);
                log::warn!("that failed ({e:#}); next try in {:.0} s", wait.as_secs_f64());
            }
            dead_since = None;
        }
    }

    fn clipboard_from_pc(&self, text: &str) {
        let msg = Message::text(json!({"t": "clip", "s": text}).to_string());
        for client in self.clients.lock().unwrap().values() {
            let _ = client.try_send(msg.clone());
        }
    }

    // ------------------------------------------------------------ sign-in
    async fn handle(self: Arc<Self>, tcp: TcpStream, ip: IpAddr, pending: Pending, stop: watch::Receiver<bool>) {
        let _ = tcp.set_nodelay(true);
        let at = tcp.local_addr().ok().map(|a| a.ip());
        let deadline = tokio::time::Instant::now() + SIGN_IN_TIME;
        let config = WebSocketConfig::default()
            .read_buffer_size(16 << 10)
            .max_message_size(Some(MAX_MESSAGE))
            .max_frame_size(Some(MAX_MESSAGE));
        let accept = accept_hdr_async_with_config(tcp, NoBrowsers(ip), Some(config));
        let mut ws = match timeout_at(deadline, accept).await {
            Ok(Ok(ws)) => ws,
            // The app opens and closes a bare connection to see whether a PC is online.
            Ok(Err(e)) => return log::debug!("no WebSocket from {ip}: {e}"),
            Err(_) => return log::debug!("no WebSocket from {ip} in time"),
        };
        let Some(auth) = first_message(&mut ws, deadline).await else {
            return refuse(ws, None).await;
        };
        let terminal = auth.get("only").and_then(Value::as_str) == Some("term");
        // A shell is more than the screen, which the lock screen protects while the user is away: from a network others are in
        // too, it always takes the PIN.
        let for_terminal = terminal && self.pin.is_none() && !at.is_some_and(net::on_tailscale);
        let its_pin = if for_terminal { crate::config::get_or_create_pin().map(Some) } else { Ok(None) };
        let its_pin = match its_pin {
            Ok(pin) => pin,
            Err(e) => return refuse(ws, Some(format!("the PC can't keep a PIN: {e:#}"))).await,
        };
        if let Some(pin) = self.pin.as_ref().or(its_pin.as_ref()) {
            let now = Instant::now();
            let locked = self.lockout.lock().unwrap().locked(ip, now);
            if let Some(secs) = locked {
                // The app gives up on a text with "PIN" or "attempts" in it, and retries on others.
                return refuse(ws, Some(format!("too many attempts, wait {secs} s"))).await;
            }
            let given = auth.get("pin").and_then(as_text).unwrap_or_default();
            if for_terminal && given.is_empty() {
                log::info!("{ip} asks for the terminal, which takes the PIN (s-viewer-host --show-pin)");
                return refuse(ws, Some("PIN needed for the terminal".into())).await;
            }
            if !pin_matches(&given, pin) {
                self.lockout.lock().unwrap().failed(ip, now);
                log::warn!("Rejected connection from {ip} (bad PIN)");
                return refuse(ws, Some("wrong PIN".into())).await;
            }
            self.lockout.lock().unwrap().succeeded(ip);
        }
        let name = auth.get("name").and_then(as_text).unwrap_or_else(|| "?".into());
        let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
        if terminal {
            drop(pending);
            return self.terminal(ws, &name, ip, stop).await;
        }
        if self.clients.lock().unwrap().len() >= MAX_CLIENTS {
            log::warn!("Turned {ip} away: {MAX_CLIENTS} devices are connected");
            return refuse(ws, Some("too many devices are connected to this PC".into())).await;
        }
        if let Err(e) = self.ensure_capture_async().await {
            log::error!("could not start screen capture: {e:#}");
            return refuse(ws, Some(format!("screen capture failed: {e:#}"))).await;
        }
        drop(pending);
        // newer apps say that they keep the user's zoom when the picture's size changes
        let any_size = auth.get("any_size").is_some_and(truthy);
        self.session(ws, name, ip, any_size, stop).await;
    }

    /// A phone in the terminal section: S-term's panes instead of the screen.
    async fn terminal(&self, ws: Ws, name: &str, ip: IpAddr, stop: watch::Receiver<bool>) {
        struct Counted<'a>(&'a AtomicUsize);
        impl Drop for Counted<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Relaxed);
            }
        }
        let others = self.terminals.fetch_add(1, Relaxed);
        let _counted = Counted(&self.terminals);
        if others >= MAX_TERMINALS {
            return refuse(ws, Some("too many devices are connected to this PC".into())).await;
        }
        log::info!("{name} opened the terminal from {ip}");
        let (w, h) = self.backend.size();
        let hello = json!({"t": "hello", "w": w, "h": h, "name": self.hostname, "version": crate::VERSION, "term": 1});
        crate::term::session(ws, name, hello, stop).await;
    }

    // ------------------------------------------------------------ session
    async fn session(
        self: Arc<Self>,
        ws: Ws,
        name: String,
        ip: IpAddr,
        any_size: bool,
        mut stop: watch::Receiver<bool>,
    ) {
        log::info!("{name} connected from {ip}");
        let began = Instant::now();
        let socket = ws.get_ref().as_raw_fd(); // open for as long as `messages` is
        let (sink, mut messages) = ws.split();
        let (control, control_rx) = mpsc::channel(64);
        let (w, h) = self.backend.size();
        let hello = json!({"t": "hello", "w": w, "h": h, "name": self.hostname, "version": crate::VERSION});
        let _ = control.try_send(Message::text(hello.to_string()));
        let id = self.next_id.fetch_add(1, Relaxed);
        self.clients.lock().unwrap().insert(id, control.clone());
        let (viewer, pictures) = self.stream.watch();
        let flow = Arc::new(Flow::new(any_size));
        let mut writer = tokio::spawn(write(sink, control_rx, pictures, flow.clone()));
        let mut client = Client {
            server: &self,
            control: &control,
            flow: &flow,
            viewer: &viewer,
            socket,
            name: &name,
            owner: Arc::default(),
            held_buttons: BTreeSet::new(),
            held_keys: BTreeSet::new(),
            inputs: BTreeMap::new(),
            pings: false,
            slow: false,
        };

        let mut heard = Instant::now();
        let mut pinged: Option<Instant> = None;
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let mut writer_ended = false;
        let end = loop {
            tokio::select! {
                message = messages.next() => {
                    heard = Instant::now();
                    pinged = None;
                    match message {
                        Some(Ok(Message::Text(t))) => client.message(t.as_str()),
                        Some(Ok(Message::Close(_))) => break End::Closed,
                        Some(Ok(_)) => {}
                        Some(Err(WsError::Capacity(e))) => {
                            log::warn!("{name} sent more than {MAX_MESSAGE} bytes at once: {e}");
                            break End::Close(CloseCode::Size, "message too big");
                        }
                        Some(Err(e)) => {
                            log::debug!("connection error: {e}");
                            break End::Gone;
                        }
                        None => break End::Gone,
                    }
                }
                _ = tick.tick() => {
                    let quiet = heard.elapsed();
                    if quiet > SILENCE && client.pings && client.holds_something() {
                        log::info!("nothing heard from {name}, letting go of its keys");
                        client.release_held();
                    }
                    match pinged {
                        Some(t) if t.elapsed() >= KEEPALIVE => break End::Close(CloseCode::Error, "keepalive ping timeout"),
                        None if quiet >= KEEPALIVE => {
                            pinged = Some(Instant::now());
                            let _ = control.try_send(Message::Ping(Default::default()));
                        }
                        _ => {}
                    }
                }
                _ = stop.wait_for(|s| *s) => break End::Close(CloseCode::Away, ""),
                _ = &mut writer => { writer_ended = true; break End::Gone }
            }
        };

        // First let go of everything on the PC; the goodbye may take a while.
        client.owner.leave();
        client.release_held();
        let inputs = std::mem::take(&mut client.inputs);
        let slow = if client.slow { flow.link.lock().unwrap().speed() } else { None };
        let slow = slow.map(|s| format!(", slow link of about {:.0} KB/s", s / 1024.0)).unwrap_or_default();
        let last = {
            let mut clients = self.clients.lock().unwrap();
            clients.remove(&id);
            clients.is_empty()
        };
        if last {
            self.input.push(Action::ReleaseAll, None);
        }
        drop(viewer);
        log::info!(
            "{name} disconnected after {:.0}s: frames sent {}, acked {}, ack timeouts {}, input {inputs:?}{slow}",
            began.elapsed().as_secs_f64(),
            flow.sent.load(Relaxed),
            flow.acked.load(Relaxed),
            flow.timeouts.load(Relaxed),
        );

        match end {
            End::Gone => {}
            End::Closed => {
                // reading on sends the answer to the phone's close
                let _ = timeout(CLOSE_TIME, async { while let Some(Ok(_)) = messages.next().await {} }).await;
            }
            End::Close(code, reason) => {
                let _ = control.try_send(Message::Close(Some(CloseFrame { code, reason: reason.into() })));
                if let Ok(Ok(sink)) = timeout(CLOSE_TIME, &mut writer).await {
                    writer_ended = true;
                    let _ = timeout(CLOSE_TIME, drain(messages, sink)).await;
                }
            }
        }
        if !writer_ended {
            writer.abort();
        }
    }
}

enum End {
    /// The phone closed the connection.
    Closed,
    /// The connection is broken.
    Gone,
    /// We close it.
    Close(CloseCode, &'static str),
}

/// Waits for the phone to hang up. Closing with unread data in the socket would reset the
/// connection, and the phone might never see why it was closed.
async fn drain(messages: SplitStream<Ws>, sink: SplitSink<Ws, Message>) {
    let Ok(mut ws) = messages.reunite(sink) else { return };
    let mut buf = [0u8; 16 << 10];
    while let Ok(1..) = ws.get_mut().read(&mut buf).await {}
}

/// Browsers put an `Origin` in every WebSocket handshake and pages can't remove it; the app never
/// sends one. So a web page open on this PC can't take it over through localhost.
struct NoBrowsers(IpAddr);

impl Callback for NoBrowsers {
    #[allow(clippy::result_large_err)] // the library's signature
    fn on_request(self, request: &Request, response: Response) -> Result<Response, ErrorResponse> {
        let headers = request.headers();
        let Some(origin) = headers.get("origin").or_else(|| headers.get("sec-websocket-origin")) else {
            return Ok(response);
        };
        log::warn!("Refused a web page ({origin:?}) that tried to connect from {}", self.0);
        let mut no = ErrorResponse::new(Some("browsers may not connect\n".into()));
        *no.status_mut() = StatusCode::FORBIDDEN;
        Err(no)
    }
}

/// The `auth` message, or `None` if this client isn't going to send one. The app's ping timer can
/// fire before its `auth` is out, so pings and acks are skipped.
async fn first_message(ws: &mut Ws, deadline: tokio::time::Instant) -> Option<Value> {
    for _ in 0..16 {
        let data = match timeout_at(deadline, ws.next()).await.ok()?? {
            Ok(Message::Text(t)) => t.into(),
            Ok(Message::Binary(b)) => b,
            Ok(Message::Ping(_) | Message::Pong(_)) => continue,
            _ => return None,
        };
        if data.len() > MAX_FIRST_MESSAGE {
            return None;
        }
        let msg: Value = serde_json::from_slice(&data).ok()?;
        match msg.get("t")?.as_str()? {
            "auth" => return Some(msg),
            "ping" | "ack" => {}
            _ => return None,
        }
    }
    None
}

async fn refuse(mut ws: Ws, why: Option<String>) {
    let _ = timeout(CLOSE_TIME, async {
        if let Some(msg) = why {
            let _ = ws.send(Message::text(json!({"t": "err", "msg": msg}).to_string())).await;
        }
        let _ = ws.close(Some(CloseFrame { code: CloseCode::Normal, reason: "".into() })).await;
        while let Some(Ok(_)) = ws.next().await {}
    })
    .await;
}

// ---------------------------------------------------------------- pictures
struct Flow {
    link: Mutex<Link>,
    /// How many pictures may be under way.
    window: AtomicUsize,
    ack: Notify,
    sent: AtomicU64,
    acked: AtomicU64,
    timeouts: AtomicU64,
}

impl Flow {
    fn new(any_size: bool) -> Flow {
        Flow {
            link: Mutex::new(Link::new(any_size)),
            window: AtomicUsize::new(2),
            ack: Notify::new(),
            sent: AtomicU64::new(0),
            acked: AtomicU64::new(0),
            timeouts: AtomicU64::new(0),
        }
    }
}

/// Sends the host's messages and the newest picture. A picture is chosen only once the phone is
/// ready for it, so a slow link shows the present, not the past.
async fn write(
    mut sink: SplitSink<Ws, Message>,
    mut control: mpsc::Receiver<Message>,
    mut pictures: Pictures,
    flow: Arc<Flow>,
) -> SplitSink<Ws, Message> {
    let mut seq = 0;
    let mut size = None;
    let mut pause: Option<tokio::time::Instant> = None;
    let mut last_sent = tokio::time::Instant::now();
    loop {
        let (full, patience) = {
            let link = flow.link.lock().unwrap();
            let patience = if link.acks() { LATE_ACK_TIMEOUT } else { ACK_TIMEOUT };
            (link.in_flight() >= flow.window.load(Relaxed), patience)
        };
        let timer = if full { last_sent + patience } else { pause.unwrap_or(last_sent) };
        let next = async {
            let newer = |p: &Option<Arc<_>>| p.as_ref().is_some_and(|p: &Arc<crate::stream::Picture>| p.seq > seq);
            pictures.wait_for(newer).await.ok().and_then(|p| p.clone())
        };
        tokio::select! {
            biased;
            message = control.recv() => {
                let Some(message) = message else { return sink };
                let closing = matches!(message, Message::Close(_));
                if sink.send(message).await.is_err() || closing {
                    return sink;
                }
            }
            () = flow.ack.notified(), if full => {}
            () = sleep_until(timer), if full || pause.is_some() => {
                if full {
                    flow.link.lock().unwrap().forget_in_flight();
                    flow.timeouts.fetch_add(1, Relaxed);
                } else {
                    pause = None;
                }
            }
            picture = next, if !full && pause.is_none() => {
                let Some(p) = picture else { return sink };
                if size != Some(p.screen) {
                    size = Some(p.screen);
                    let msg = json!({"t": "size", "w": p.screen.0, "h": p.screen.1});
                    if sink.send(Message::text(msg.to_string())).await.is_err() {
                        return sink;
                    }
                }
                seq = p.seq;
                flow.link.lock().unwrap().sent(p.jpeg.len(), p.size, Instant::now());
                if sink.send(Message::Binary(p.jpeg.clone())).await.is_err() {
                    return sink;
                }
                last_sent = tokio::time::Instant::now();
                if flow.sent.fetch_add(1, Relaxed) == 0 {
                    pause = Some(last_sent + FIRST_PICTURE_PAUSE);
                }
            }
        }
    }
}

// ------------------------------------------------------------------- input
struct Client<'a> {
    server: &'a Server,
    control: &'a mpsc::Sender<Message>,
    flow: &'a Flow,
    viewer: &'a Viewer,
    socket: RawFd,
    name: &'a str,
    owner: Arc<Owner>,
    held_buttons: BTreeSet<i64>,
    held_keys: BTreeSet<String>,
    inputs: BTreeMap<&'static str, u64>,
    pings: bool,
    /// Whether the link has ever been too slow for what the phone asked for.
    slow: bool,
}

const KNOWN: &[&str] = &["move", "btn", "click", "scroll", "key", "text", "clip", "cfg"];

impl Client<'_> {
    fn message(&mut self, text: &str) {
        let done = serde_json::from_str::<Value>(text).map_err(|_| "not JSON").and_then(|m| self.apply(&m));
        if let Err(why) = done {
            log::debug!("ignored a message ({why}): {:.80}", text.escape_debug().to_string());
        }
    }

    /// Fields are read leniently (`"3"`, `1.7` and `true` are numbers), as the Python host did.
    fn apply(&mut self, m: &Value) -> Result<(), &'static str> {
        let t = m.get("t").and_then(Value::as_str).unwrap_or_default();
        if !matches!(t, "ack" | "ping") {
            let known = KNOWN.iter().find(|k| **k == t).copied().unwrap_or("other");
            *self.inputs.entry(known).or_default() += 1;
            if !matches!(known, "cfg" | "clip" | "other") {
                self.server.touches.fetch_add(1, Relaxed);
            }
        }
        match t {
            "ack" => {
                self.flow.acked.fetch_add(1, Relaxed);
                self.fit_to_link(true);
                self.flow.ack.notify_one();
            }
            "ping" => {
                self.pings = true;
                let pong = json!({"t": "pong", "ts": m.get("ts")});
                let _ = self.control.try_send(Message::text(pong.to_string()));
            }
            "move" => {
                if let Some((x, y)) = self.position(m)? {
                    self.push(Action::Move(x, y));
                }
            }
            "btn" => {
                self.move_first(m)?;
                let b = field(m, "b", 1, as_int)?;
                let down = m.get("d").is_none_or(truthy);
                if !down {
                    self.held_buttons.remove(&b);
                } else if self.held_buttons.len() < MAX_HELD {
                    self.held_buttons.insert(b);
                } else {
                    return Err("too many buttons held");
                }
                self.push(Action::Button(b, down));
            }
            "click" => {
                self.move_first(m)?;
                let b = field(m, "b", 1, as_int)?;
                for _ in 0..field(m, "n", 1, as_int)?.clamp(1, 3) {
                    self.push(Action::Button(b, true));
                    self.push(Action::Button(b, false));
                }
            }
            "scroll" => {
                let steps = |k| field(m, k, 0, as_int).map(|n| n.clamp(-MAX_SCROLL, MAX_SCROLL));
                self.push(Action::Scroll(steps("dx")?, steps("dy")?));
            }
            "key" => {
                let Some(k) = m.get("k").and_then(as_text).filter(|k| !k.is_empty() && k.len() <= 64) else {
                    return Ok(());
                };
                match m.get("d").map(truthy) {
                    None => {
                        self.push(Action::Key(k.clone(), true));
                        self.push(Action::Key(k, false));
                    }
                    Some(true) if self.held_keys.len() >= MAX_HELD => return Err("too many keys held"),
                    Some(true) => {
                        self.held_keys.insert(k.clone());
                        self.push(Action::Key(k, true));
                    }
                    Some(false) => {
                        self.held_keys.remove(&k);
                        self.push(Action::Key(k, false));
                    }
                }
            }
            "text" => {
                if let Some(s) = m.get("s").and_then(as_text).filter(|s| !s.is_empty()) {
                    self.push(Action::Text(match s.char_indices().nth(MAX_TEXT_CHARS) {
                        Some((end, _)) => s[..end].to_owned(),
                        None => s,
                    }));
                }
            }
            "clip" => {
                if let Some(s) = m.get("s").and_then(as_text).filter(|s| !s.is_empty()) {
                    self.push(Action::Clipboard(s));
                }
            }
            "cfg" => {
                let stream = &self.server.stream;
                if let Some(v) = m.get("fps") {
                    let fps = as_float(v)?;
                    stream.change(|s| s.fps = fps.clamp(1.0, 60.0));
                }
                if let Some(v) = m.get("q") {
                    let q = as_int(v)?;
                    stream.change(|s| s.quality = q.clamp(10, 95) as i32);
                }
                if let Some(v) = m.get("w") {
                    let w = as_int(v)?;
                    stream.change(|s| s.max_width = w.clamp(320, 4096) as u32);
                }
                log::info!("stream settings: {:?}", stream.settings());
                self.flow.link.lock().unwrap().start_over();
                self.fit_to_link(false);
            }
            _ => {}
        }
        Ok(())
    }

    /// Makes the pictures as large as this phone's link can carry in time.
    fn fit_to_link(&mut self, acked: bool) {
        let (now, round_trip) = (Instant::now(), net::round_trip(self.socket));
        let settings = self.server.stream.settings();
        let ceiling = settings.size(self.server.backend.size().0);
        let mut link = self.flow.link.lock().unwrap();
        if acked {
            link.acked(now, round_trip);
        }
        let limit = link.limit(ceiling, now);
        self.flow.window.store(link.window(round_trip, settings.fps), Relaxed);
        self.viewer.set_limit(limit);
        if limit.moving != ceiling && !self.slow {
            self.slow = true;
            let speed = link.speed().unwrap_or_default() / 1024.0;
            log::info!("the link to {} carries about {speed:.0} KB/s: sending lighter pictures", self.name);
        }
        log::debug!("link {:?} B/s, round trip {round_trip:?}, {limit:?}", link.speed().map(|s| s as u64));
    }

    fn push(&self, action: Action) {
        self.server.input.push(action, Some(&self.owner));
    }

    fn move_first(&self, m: &Value) -> Result<(), &'static str> {
        if let Some((x, y)) = self.position(m)? {
            // not merged with later moves: the click belongs exactly here
            self.push(Action::Move(x, y));
        }
        Ok(())
    }

    /// 0..1 of the screen to pixels, if the message has both coordinates.
    fn position(&self, m: &Value) -> Result<Option<(f64, f64)>, &'static str> {
        let (Some(x), Some(y)) = (m.get("x"), m.get("y")) else { return Ok(None) };
        let (w, h) = self.server.backend.size();
        let px = |v: f64, size: u32| v.clamp(0.0, 1.0) * f64::from(size.saturating_sub(1).max(1));
        Ok(Some((px(as_float(x)?, w), px(as_float(y)?, h))))
    }

    fn holds_something(&self) -> bool {
        !self.held_buttons.is_empty() || !self.held_keys.is_empty()
    }

    fn release_held(&mut self) {
        for b in std::mem::take(&mut self.held_buttons) {
            self.server.input.push(Action::Button(b, false), None);
        }
        for k in std::mem::take(&mut self.held_keys) {
            self.server.input.push(Action::Key(k, false), None);
        }
    }
}

// ------------------------------------------------------------ lenient JSON
fn field<T>(m: &Value, key: &str, default: T, read: fn(&Value) -> Result<T, &'static str>) -> Result<T, &'static str> {
    m.get(key).map_or(Ok(default), read)
}

fn as_float(v: &Value) -> Result<f64, &'static str> {
    let f = match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        _ => None,
    };
    f.filter(|f| f.is_finite()).ok_or("not a number")
}

fn as_int(v: &Value) -> Result<i64, &'static str> {
    match v {
        Value::String(s) => s.trim().parse().map_err(|_| "not a whole number"),
        Value::Number(n) if n.is_i64() => Ok(n.as_i64().unwrap_or_default()),
        _ => as_float(v).map(|f| f.trunc() as i64),
    }
}

fn as_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lenient_numbers() {
        assert_eq!(as_int(&json!("3")), Ok(3));
        assert_eq!(as_int(&json!(2.9)), Ok(2));
        assert_eq!(as_int(&json!(-2.9)), Ok(-2));
        assert_eq!(as_int(&json!(true)), Ok(1));
        assert!(as_int(&json!("1.5")).is_err());
        assert!(as_int(&Value::Null).is_err());
        assert_eq!(as_float(&json!("0.25")), Ok(0.25));
        assert_eq!(as_float(&json!(1)), Ok(1.0));
        for bad in ["nan", "inf", "abc", ""] {
            assert!(as_float(&json!(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn null_is_not_a_text() {
        assert_eq!(as_text(&Value::Null), None);
        assert_eq!(as_text(&json!(5)).as_deref(), Some("5"));
    }
}
