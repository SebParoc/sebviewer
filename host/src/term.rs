//! The terminal section of the app: S-term's panes on the phone. Every S-term window on this PC listens on a socket
//! (`$XDG_RUNTIME_DIR/s-term/windows/<pid>.sock`); this connects to all of them, makes one list of their panes and
//! passes on what the phone and the window of the open pane say to each other. PROTOCOL.md has the messages.
//!
//! A phone that signs in for the terminal gets no pictures, and the screen capture isn't started for it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpStream, UnixStream};
use tokio::sync::{mpsc, watch};
use tokio::time::timeout;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, frame::coding::CloseCode};

const KEEPALIVE: Duration = Duration::from_secs(20);
/// How often new S-term windows are looked for.
const LOOK: Duration = Duration::from_millis(700);
/// A window that said no (the setting is off, or it is an older S-term) is asked again after this.
const AGAIN: Duration = Duration::from_secs(4);
/// A new S-term may need this long until it answers.
const STARTS: Duration = Duration::from_secs(20);
/// How long a window has for its first line. An older S-term hangs up after a second.
const FIRST_LINE: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    Asking,
    Ready,
    /// "Panes in S-viewer" is off in its settings.
    Off,
    /// An S-term that can't do this yet.
    Old,
    /// Nobody listens: a socket left behind by a window that crashed.
    Dead,
}

/// One S-term window.
struct Window {
    state: State,
    to: mpsc::Sender<String>,
    since: Instant,
    panes: Vec<Value>,
    folders: Vec<Value>,
}

enum Heard {
    Line(String),
    /// The connection ended; or there was none.
    Over {
        connected: bool,
    },
}

/// What a line from a window is, without reading all of it.
#[derive(serde::Deserialize)]
struct Head<'a> {
    #[serde(borrow, default)]
    is: std::borrow::Cow<'a, str>,
}

struct Terminal {
    dir: PathBuf,
    windows: BTreeMap<u32, Window>,
    heard: mpsc::Sender<(u32, Heard)>,
    phone: mpsc::Sender<Message>,
    /// The window of the pane the phone shows.
    open: Option<u32>,
    /// A pane that was asked for while no S-term ran.
    wanted: Option<(Value, Instant)>,
    told: Value,
}

/// Where S-term's windows listen.
fn windows_dir() -> PathBuf {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()).map(PathBuf::from);
    runtime.unwrap_or_else(|| crate::config::home().join(".cache")).join("s-term/windows")
}

fn program() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let usual = crate::config::home().join(".local/bin");
    std::env::split_paths(&path).chain([usual]).map(|d| d.join("s-term")).find(|p| p.is_file())
}

/// Serves one phone until it goes.
pub async fn session(ws: WebSocketStream<TcpStream>, name: &str, hello: Value, mut stop: watch::Receiver<bool>) {
    let (mut sink, mut messages) = ws.split();
    let (phone, mut to_phone) = mpsc::channel::<Message>(64);
    let mut writer = tokio::spawn(async move {
        while let Some(m) = to_phone.recv().await {
            let last = matches!(m, Message::Close(_));
            if sink.send(m).await.is_err() || last {
                break;
            }
        }
        sink
    });
    let _ = phone.try_send(Message::text(hello.to_string()));
    let (heard, mut from_windows) = mpsc::channel(64);
    let mut t = Terminal {
        dir: windows_dir(),
        windows: BTreeMap::new(),
        heard,
        phone: phone.clone(),
        open: None,
        wanted: None,
        told: Value::Null,
    };
    let mut tick = tokio::time::interval(LOOK);
    let (mut last, mut pinged) = (Instant::now(), None::<Instant>);
    let code = loop {
        tokio::select! {
            message = messages.next() => {
                (last, pinged) = (Instant::now(), None);
                match message {
                    Some(Ok(Message::Text(m))) => t.heard_phone(m.as_str()).await,
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break None,
                    Some(Ok(_)) => {}
                }
            }
            Some((pid, h)) = from_windows.recv() => t.heard_window(pid, h).await,
            _ = tick.tick() => {
                t.look().await;
                match pinged {
                    Some(at) if at.elapsed() >= KEEPALIVE => break Some(CloseCode::Error),
                    None if last.elapsed() >= KEEPALIVE => {
                        pinged = Some(Instant::now());
                        let _ = phone.try_send(Message::Ping(Default::default()));
                    }
                    _ => {}
                }
            }
            _ = async { drop(stop.wait_for(|s| *s).await) } => break Some(CloseCode::Away),
            _ = &mut writer => return log::info!("{name} left the terminal"),
        }
    };
    log::info!("{name} left the terminal");
    drop(t);
    let _ = timeout(Duration::from_secs(3), async {
        let frame = CloseFrame { code: code.unwrap_or(CloseCode::Normal), reason: "".into() };
        let _ = phone.send(Message::Close(Some(frame))).await;
        let _ = (&mut writer).await;
        while let Some(Ok(_)) = messages.next().await {}
    })
    .await;
    writer.abort();
}

impl Terminal {
    async fn say(&self, v: Value) {
        let _ = self.phone.send(Message::text(v.to_string())).await;
    }

    async fn trouble(&self, why: &str) {
        self.say(json!({"t": "term", "is": "error", "msg": why})).await;
    }

    async fn heard_phone(&mut self, text: &str) {
        let Ok(m) = serde_json::from_str::<Value>(text) else { return };
        match m["t"].as_str() {
            Some("ping") => return self.say(json!({"t": "pong", "ts": m.get("ts")})).await,
            Some("term") => {}
            _ => return,
        }
        let of = |v: &Value| v.as_str()?.split_once(':')?.0.parse::<u32>().ok();
        match m["do"].as_str().unwrap_or_default() {
            "open" => {
                let pid = of(&m["pane"]).filter(|p| self.windows.contains_key(p));
                if self.open != pid {
                    self.pass(self.open, r#"{"do":"close"}"#.into()).await;
                }
                self.open = pid;
                if pid.is_none() {
                    return self.say(json!({"t": "term", "is": "gone", "pane": m["pane"]})).await;
                }
                self.pass(pid, text.into()).await;
            }
            "close" => {
                self.pass(self.open, text.into()).await;
                self.open = None;
            }
            "answer" => self.pass(of(&m["pane"]), text.into()).await,
            "new" => self.new_pane(m).await,
            _ => self.pass(self.open, text.into()).await,
        }
    }

    /// Hands a line to a window. One that doesn't read any more is on its way out.
    async fn pass(&self, pid: Option<u32>, mut line: String) {
        let Some(w) = pid.and_then(|p| self.windows.get(&p)) else { return };
        line.retain(|c| c != '\n');
        line.push('\n');
        let _ = timeout(Duration::from_secs(2), w.to.send(line)).await;
    }

    async fn new_pane(&mut self, m: Value) {
        let ready = |p: &u32| self.windows.get(p).is_some_and(|w| w.state == State::Ready);
        let at = self.open.filter(ready).or_else(|| self.windows.keys().rev().copied().find(ready));
        if at.is_some() {
            return self.pass(at, m.to_string()).await;
        }
        let has = |s: State| self.windows.values().any(|w| w.state == s);
        if has(State::Off) {
            let why = "S-term on the PC doesn't share its panes: turn on \"Panes in S-viewer\" in its settings.";
            return self.trouble(why).await;
        }
        if has(State::Old) {
            return self.trouble("S-term on the PC is an older version. Restart it there to use this.").await;
        }
        if self.wanted.is_some() {
            return;
        }
        let dir = m["cwd"].as_str().map(PathBuf::from).filter(|d| d.is_dir());
        match start(dir.as_deref()).await {
            Ok(()) => self.wanted = Some((m, Instant::now())),
            Err(e) => self.trouble(&format!("{e:#}")).await,
        }
    }

    /// Finds the windows there are, and says so to the phone.
    async fn look(&mut self) {
        let mut there: Vec<u32> = vec![];
        for e in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let path = e.path();
            let pid = path.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse().ok());
            if let Some(pid) = pid.filter(|_| path.extension().is_some_and(|x| x == "sock")) {
                there.push(pid);
            }
        }
        let refused = |w: &Window| matches!(w.state, State::Off | State::Old | State::Dead);
        self.windows.retain(|pid, w| w.state != State::Dead || there.contains(pid));
        for pid in there {
            if self.windows.get(&pid).is_none_or(|w| refused(w) && w.since.elapsed() > AGAIN) {
                let (to, lines) = mpsc::channel(64);
                let was = self.windows.get(&pid).map(|w| w.state);
                let sock = self.dir.join(format!("{pid}.sock"));
                tokio::spawn(talk(sock, pid, lines, self.heard.clone()));
                let state = was.unwrap_or(State::Asking);
                let w = Window { state, to, since: Instant::now(), panes: vec![], folders: vec![] };
                self.windows.insert(pid, w);
            }
        }
        if let Some((_, since)) = &self.wanted
            && since.elapsed() > STARTS
        {
            self.wanted = None;
            self.trouble("S-term didn't start on the PC. Its screen may be off, or nobody is signed in there.").await;
        }
        self.tell().await;
    }

    async fn heard_window(&mut self, pid: u32, h: Heard) {
        let line = match h {
            Heard::Line(line) => line,
            Heard::Over { connected } => return self.over(pid, connected).await,
        };
        let Some(w) = self.windows.get_mut(&pid) else { return };
        match serde_json::from_str::<Head>(&line).map(|h| h.is.into_owned()).unwrap_or_default().as_str() {
            "ready" => w.state = State::Ready,
            "off" => (w.state, w.since) = (State::Off, Instant::now()),
            "panes" => {
                let Ok(mut m) = serde_json::from_str::<Value>(&line) else { return };
                let mut list = |k: &str| m[k].as_array_mut().map(std::mem::take).unwrap_or_default();
                (w.panes, w.folders) = (list("panes"), list("folders"));
                self.first_pane(pid).await;
                self.tell().await;
            }
            // Of the pane before: the phone shows another one already.
            "screen" | "back" if self.open != Some(pid) => {}
            _ => {
                let _ = self.phone.send(Message::text(line)).await;
            }
        }
    }

    async fn over(&mut self, pid: u32, connected: bool) {
        let Some(w) = self.windows.get_mut(&pid) else { return };
        match w.state {
            _ if !connected => w.state = State::Dead,
            State::Ready => drop(self.windows.remove(&pid)),
            // Nothing said and gone: a window from before S-term could do this. (Kept, so that the phone hears why.)
            State::Asking => w.state = State::Old,
            State::Off | State::Old | State::Dead => {}
        }
        if self.open == Some(pid) {
            self.open = None;
            self.say(json!({"t": "term", "is": "gone"})).await;
        }
        self.tell().await;
    }

    /// The S-term that was started for a new pane is there. It opens with a shell of its own: that one is it. If it came with
    /// the panes of an earlier window, one is added.
    async fn first_pane(&mut self, pid: u32) {
        if self.windows[&pid].panes.is_empty() {
            return;
        }
        let Some((m, _)) = self.wanted.take() else { return };
        let panes = &self.windows[&pid].panes;
        let fresh = panes.len() == 1 && panes[0]["ran"].is_null() && panes[0]["tool"].is_null();
        if !fresh {
            return self.pass(Some(pid), m.to_string()).await;
        }
        let pane = panes[0]["pane"].clone();
        if let Some(run) = m["run"].as_str().filter(|r| !r.is_empty()) {
            self.pass(Some(pid), json!({"do": "open", "pane": pane}).to_string()).await;
            self.pass(Some(pid), json!({"do": "say", "text": run}).to_string()).await;
            self.open = Some(pid);
        }
        self.say(json!({"t": "term", "is": "opened", "pane": pane})).await;
    }

    /// The panes of all windows, when something changed.
    async fn tell(&mut self) {
        let has = |s: State| self.windows.values().any(|w| w.state == s);
        let state = match () {
            // (Not "none" for the moment until the windows have answered.)
            _ if has(State::Ready) => "ok",
            _ if has(State::Asking) => return,
            _ if has(State::Off) => "off",
            _ if has(State::Old) => "old",
            _ if program().is_some() => "closed",
            _ => "missing",
        };
        let panes: Vec<&Value> = self.windows.values().flat_map(|w| &w.panes).collect();
        let mut folders: Vec<&Value> = vec![];
        for f in self.windows.values().flat_map(|w| &w.folders) {
            if !folders.iter().any(|o| o["dir"] == f["dir"]) {
                folders.push(f);
            }
        }
        let now = json!({"t": "term", "is": "panes", "state": state, "panes": panes, "folders": folders});
        if now != self.told {
            self.say(now.clone()).await;
            self.told = now;
        }
    }
}

/// One window's connection. It ends when the window hangs up, or when nobody has lines for it any more.
async fn talk(sock: PathBuf, pid: u32, mut lines: mpsc::Receiver<String>, heard: mpsc::Sender<(u32, Heard)>) {
    let mut connected = false;
    let _ = async {
        let mut s = UnixStream::connect(&sock).await?;
        connected = true;
        s.write_all(b"phone\n").await?;
        let (read, mut write) = s.split();
        let mut from = BufReader::new(read).lines();
        let first = timeout(FIRST_LINE, from.next_line()).await??.context("it hung up")?;
        let _ = heard.send((pid, Heard::Line(first))).await;
        loop {
            tokio::select! {
                line = from.next_line() => match line? {
                    Some(l) => heard.send((pid, Heard::Line(l))).await?,
                    None => break,
                },
                line = lines.recv() => match line {
                    Some(l) => write.write_all(l.as_bytes()).await?,
                    None => break,
                },
            }
        }
        anyhow::Ok(())
    }
    .await;
    let _ = heard.send((pid, Heard::Over { connected })).await;
}

/// Opens S-term on this PC's screen, as a program of its own.
async fn start(dir: Option<&Path>) -> Result<()> {
    let program = program().context("S-term isn't installed on this PC (github.com/SebParoc/s-term)")?;
    let home = crate::config::home();
    let spawn = |mut cmd: tokio::process::Command| {
        cmd.current_dir(dir.unwrap_or(&home)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        cmd.process_group(0); // it stays when this host is stopped with Ctrl+C
        cmd.spawn()
    };
    // In a scope of its own: systemd ends all that a service started when the service restarts, and this has the user's panes.
    let mut scope = tokio::process::Command::new("systemd-run");
    scope.args(["--user", "--scope", "--quiet", "--collect", "--slice=app.slice"]).arg(&program);
    if let Ok(mut child) = spawn(scope) {
        match timeout(Duration::from_millis(800), child.wait()).await {
            Ok(Ok(s)) if !s.success() => {} // no systemd here
            _ => return Ok(()),
        }
    }
    spawn(tokio::process::Command::new(&program)).context("S-term didn't start")?;
    Ok(())
}
