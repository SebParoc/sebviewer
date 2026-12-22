//! Lets Claude see and use the screen: a socket only this user can open, for `sebviewer-host --mcp`
//! (mcp.rs). One request and one answer for each connection, as lines of JSON. Closing the
//! connection stops what is under way, and so does touching the phone.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::watch;
use tokio::time::{Instant, sleep, timeout};

use crate::backend::Frame;
use crate::input::{Action, Owner};
use crate::keys;
use crate::link::Size;
use crate::server::Server;
use crate::stream::Encoder;

/// The width of the picture Claude gets, whose pixels are also the coordinates it answers with.
/// Larger ones are scaled down on the way to it, and then its clicks would miss.
const WIDTH: u32 = 1280;
const MAX_REQUEST: u64 = 1 << 20;
const MAX_STEPS: usize = 40;
const MAX_WAIT: f64 = 10.0;
/// The screen counts as settled when nothing changes for this long; a video never does.
const QUIET: Duration = Duration::from_millis(350);
const SETTLE_LIMIT: Duration = Duration::from_millis(2500);

type Frames = watch::Receiver<Option<Arc<Frame>>>;

pub fn socket_path(port: u16) -> Option<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty())?;
    Some(PathBuf::from(dir).join(format!("sebviewer-{port}.sock")))
}

/// Listens until the program ends.
pub async fn serve(server: Arc<Server>, port: u16) {
    let Some(path) = socket_path(port) else { return };
    // The TCP port is ours, so a socket with its number is a leftover.
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => return log::warn!("Claude can't use the screen: {}: {e}", path.display()),
    };
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    let one_at_a_time = Arc::new(tokio::sync::Mutex::new(()));
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                // SAFETY: getuid can't fail
                let me = unsafe { libc::getuid() };
                if stream.peer_cred().is_ok_and(|c| c.uid() == me) {
                    tokio::spawn(answer(server.clone(), stream, one_at_a_time.clone()));
                }
            }
            Err(_) => sleep(Duration::from_millis(100)).await,
        }
    }
}

async fn answer(server: Arc<Server>, stream: UnixStream, one_at_a_time: Arc<tokio::sync::Mutex<()>>) {
    let (read, mut write) = stream.into_split();
    let mut read = BufReader::new(read.take(MAX_REQUEST));
    let mut line = String::new();
    if !matches!(timeout(Duration::from_secs(5), read.read_line(&mut line)).await, Ok(Ok(1..))) {
        return;
    }
    let work = async {
        let _turn = one_at_a_time.lock().await;
        request(&server, &line).await
    };
    let reply = tokio::select! {
        r = work => r.unwrap_or_else(|e| json!({"error": format!("{e:#}")})),
        // Whoever asked has gone: dropping the work stops it between two steps.
        _ = async { while let Ok(1..) = read.read(&mut [0; 64]).await {} } => return log::info!("Claude was stopped"),
    };
    let _ = timeout(Duration::from_secs(5), write.write_all(format!("{reply}\n").as_bytes())).await;
}

async fn request(server: &Arc<Server>, line: &str) -> Result<Value> {
    let m: Value = serde_json::from_str(line).context("not JSON")?;
    if locked().await {
        bail!("The PC is locked, so its screen can't be seen or used. Only the user can unlock it.");
    }
    server.ensure_capture_async().await.context("the screen can't be captured")?;
    let (_viewer, mut frames) = server.stream.watch_frames();
    let first = timeout(Duration::from_secs(5), frames.wait_for(Option::is_some)).await;
    let frame = first.ok().and_then(Result::ok).and_then(|f| f.clone()).context("the screen gave no picture")?;
    match m["op"].as_str() {
        Some("look") => {
            log::info!("Claude looks at the screen");
            let region = match &m["region"] {
                Value::Null => None,
                r => Some(region(r, &frame)?),
            };
            picture(&frame, region, "")
        }
        Some("act") => {
            let scale = Scale::of(&frame);
            let steps = m["steps"].as_array().filter(|s| !s.is_empty()).context("steps is empty")?;
            if steps.len() > MAX_STEPS {
                bail!("at most {MAX_STEPS} steps at once");
            }
            // All of them are read before the first is done: half a plan is worse than none.
            let parsed: Result<Vec<Step>> = steps
                .iter()
                .enumerate()
                .map(|(i, s)| step(s, &scale).with_context(|| format!("step {} is wrong and nothing was done", i + 1)))
                .collect();
            let parsed = parsed?;
            log::info!("Claude does {} steps", parsed.len());
            let done = run(server, &parsed).await;
            let frame = settled(&mut frames).await.unwrap_or(frame);
            let note = if done == parsed.len() {
                format!("Did {done} of {done} steps. ")
            } else {
                format!(
                    "Stopped after {done} of {} steps: the user is using the PC from their phone. Ask before going on. ",
                    parsed.len()
                )
            };
            picture(&frame, None, &note)
        }
        _ => bail!("unknown request"),
    }
}

// ------------------------------------------------------------------ looking
struct Scale {
    /// Screen pixels for each pixel of Claude's picture.
    by: f64,
    width: f64,
    height: f64,
}

impl Scale {
    fn of(f: &Frame) -> Scale {
        let by = f64::from(f.width.max(WIDTH)) / f64::from(WIDTH);
        Scale { by, width: f64::from(f.width), height: f64::from(f.height) }
    }

    fn point(&self, x: &Value, y: &Value) -> Result<(f64, f64)> {
        let (Some(x), Some(y)) = (x.as_f64(), y.as_f64()) else { bail!("x and y have to be numbers") };
        let (w, h) = ((self.width / self.by).round(), (self.height / self.by).round());
        if !(0.0..=w).contains(&x) || !(0.0..=h).contains(&y) {
            bail!("({x}, {y}) is outside the {w} x {h} picture");
        }
        // the middle of the pixel
        let px = |v: f64, size: f64| ((v + 0.5) * self.by - 0.5).clamp(0.0, size - 1.0);
        Ok((px(x, self.width), px(y, self.height)))
    }
}

fn region(r: &Value, f: &Frame) -> Result<[u32; 4]> {
    let scale = Scale::of(f);
    let (x0, y0) = scale.point(&r[0], &r[1]).context("region is [left, top, right, bottom]")?;
    let (x1, y1) = scale.point(&r[2], &r[3]).context("region is [left, top, right, bottom]")?;
    if x1 - x0 < 8.0 || y1 - y0 < 8.0 {
        bail!("the region is too small");
    }
    Ok([x0 as u32, y0 as u32, (x1.ceil() as u32 + 1).min(f.width), (y1.ceil() as u32 + 1).min(f.height)])
}

/// The part of the screen, or all of it, as a JPEG that Claude sees without further scaling.
fn picture(frame: &Arc<Frame>, region: Option<[u32; 4]>, note: &str) -> Result<Value> {
    let part = match region {
        None => frame.clone(),
        Some([x0, y0, x1, y1]) => {
            let (from, to) = (x0 as usize * 4, x1 as usize * 4);
            let rows = frame.data.chunks_exact(frame.width as usize * 4).take(y1 as usize).skip(y0 as usize);
            let data = rows.flat_map(|r| &r[from..to]).copied().collect();
            Arc::new(Frame { data, width: x1 - x0, height: y1 - y0, format: frame.format })
        }
    };
    let size = Size { width: WIDTH, quality: 80 };
    let jpeg = Encoder::new().encode(&part, size, true, true)?.context("no picture")?;
    let scale = Scale::of(frame);
    let (w, h) = ((scale.width / scale.by).round(), (scale.height / scale.by).round());
    let text = if region.is_some() {
        format!("{note}A closer look. Coordinates for act are still those of the whole {w} x {h} picture.")
    } else {
        format!("{note}The whole screen, {w} x {h}: coordinates for act are pixels of this picture.")
    };
    Ok(json!({"text": text, "jpeg": data_encoding::BASE64.encode(&jpeg)}))
}

/// The screen once it has stopped changing, or after a while if it doesn't.
async fn settled(frames: &mut Frames) -> Option<Arc<Frame>> {
    let until = Instant::now() + SETTLE_LIMIT;
    while Instant::now() < until {
        frames.mark_unchanged();
        if timeout(QUIET, frames.changed()).await.is_err() {
            break;
        }
    }
    frames.borrow().clone()
}

/// Whether the lock screen is up, on desktops that say so.
async fn locked() -> bool {
    let ask = async {
        let bus = zbus::Connection::session().await.ok()?;
        for (name, path) in [
            ("org.gnome.ScreenSaver", "/org/gnome/ScreenSaver"),
            ("org.freedesktop.ScreenSaver", "/org/freedesktop/ScreenSaver"),
        ] {
            let reply = bus.call_method(Some(name), path, Some(name), "GetActive", &()).await;
            if let Ok(active) = reply.and_then(|r| r.body().deserialize::<bool>()) {
                return Some(active);
            }
        }
        None
    };
    timeout(Duration::from_secs(1), ask).await.ok().flatten().unwrap_or(false)
}

// ------------------------------------------------------------------- acting
#[derive(Debug, PartialEq)]
enum Step {
    Move(f64, f64),
    Click { at: Option<(f64, f64)>, button: i64, times: u32, with: Vec<String> },
    Drag { from: (f64, f64), to: (f64, f64) },
    Scroll { at: Option<(f64, f64)>, dx: i64, dy: i64 },
    Type(String),
    Key { keys: Vec<String>, times: u32 },
    Wait(Duration),
}

fn step(s: &Value, scale: &Scale) -> Result<Step> {
    let at = || match (&s["x"], &s["y"]) {
        (Value::Null, Value::Null) => Ok(None),
        (x, y) => scale.point(x, y).map(Some),
    };
    let must = |p: Option<(f64, f64)>| p.context("x and y are missing");
    let times = s["times"].as_u64().unwrap_or(1).clamp(1, 50) as u32;
    Ok(match s["do"].as_str().context("\"do\" is missing")? {
        "move" => {
            let (x, y) = must(at()?)?;
            Step::Move(x, y)
        }
        "click" => Step::Click {
            at: at()?,
            button: match s["button"].as_str().unwrap_or("left") {
                "left" => 1,
                "middle" => 2,
                "right" => 3,
                other => bail!("there is no {other} button"),
            },
            times: times.min(3),
            with: s["with"].as_str().map(chord).transpose()?.unwrap_or_default(),
        },
        "drag" => Step::Drag { from: must(at()?)?, to: scale.point(&s["to_x"], &s["to_y"]).context("to_x, to_y")? },
        "scroll" => {
            let by = |k: &str| s[k].as_i64().unwrap_or(0).clamp(-50, 50);
            let (dx, dy) = (by("dx"), by("dy"));
            if (dx, dy) == (0, 0) {
                bail!("scroll needs dy (down is positive) or dx, in wheel steps");
            }
            Step::Scroll { at: at()?, dx, dy }
        }
        "type" => Step::Type(s["text"].as_str().filter(|t| !t.is_empty()).context("text is missing")?.to_owned()),
        "key" => Step::Key { keys: chord(s["keys"].as_str().context("keys is missing")?)?, times },
        "wait" => Step::Wait(Duration::from_secs_f64(s["seconds"].as_f64().unwrap_or(1.0).clamp(0.05, MAX_WAIT))),
        other => bail!("there is no step {other:?}"),
    })
}

/// "ctrl+shift+t" as the names the backends know.
fn chord(text: &str) -> Result<Vec<String>> {
    let parts: Vec<&str> = match text.strip_suffix("++") {
        Some(before) => before.split('+').chain(["+"]).collect(),
        None if text == "+" => vec!["+"],
        None => text.split('+').map(str::trim).collect(),
    };
    let several = parts.len() > 1;
    parts
        .into_iter()
        .map(|p| {
            let name = match p.to_lowercase().as_str() {
                "ctrl" | "control" => "Control_L",
                "alt" | "option" => "Alt_L",
                "shift" => "Shift_L",
                "super" | "win" | "meta" | "cmd" => "Super_L",
                "enter" | "return" => "Return",
                "esc" | "escape" => "Escape",
                "tab" => "Tab",
                "space" => "space",
                "backspace" => "BackSpace",
                "delete" | "del" => "Delete",
                "insert" => "Insert",
                "home" => "Home",
                "end" => "End",
                "pageup" | "page_up" | "pgup" => "Page_Up",
                "pagedown" | "page_down" | "pgdn" => "Page_Down",
                "up" => "Up",
                "down" => "Down",
                "left" => "Left",
                "right" => "Right",
                "print" | "printscreen" => "Print",
                "menu" => "Menu",
                "volumeup" => "XF86AudioRaiseVolume",
                "volumedown" => "XF86AudioLowerVolume",
                "mute" => "XF86AudioMute",
                "playpause" => "XF86AudioPlay",
                // "Ctrl+C" means the c key, not Shift and c
                l if several && l.chars().count() == 1 => return Ok(l.to_owned()),
                l if l.len() > 1 && l.starts_with('f') => &l.to_uppercase(),
                _ => p,
            };
            keys::keysym_for_name(name).map(|_| name.to_owned()).with_context(|| format!("there is no key {p:?}"))
        })
        .collect()
}

/// When the work is dropped, a long text still being typed stops too.
struct Turn(Arc<Owner>);

impl Drop for Turn {
    fn drop(&mut self) {
        self.0.leave();
    }
}

/// Lets go of what a stopped drag still holds.
struct Holding<'a>(&'a Server);

impl Drop for Holding<'_> {
    fn drop(&mut self) {
        self.0.input.push(Action::Button(1, false), None);
    }
}

/// How many steps were done; fewer than all if the user touched the phone meanwhile.
async fn run(server: &Arc<Server>, steps: &[Step]) -> usize {
    let touched = server.touches.load(Relaxed);
    let turn = Turn(Arc::default());
    let push = |a| server.input.push(a, Some(&turn.0));
    for (i, step) in steps.iter().enumerate() {
        if server.touches.load(Relaxed) != touched {
            return i;
        }
        let press = |keys: &[String]| keys.iter().for_each(|k| push(Action::Key(k.clone(), true)));
        let release = |keys: &[String]| keys.iter().rev().for_each(|k| push(Action::Key(k.clone(), false)));
        let go = |at: &Option<(f64, f64)>| {
            if let Some((x, y)) = at {
                push(Action::Move(*x, *y));
            }
        };
        match step {
            Step::Move(x, y) => push(Action::Move(*x, *y)),
            Step::Click { at, button, times, with } => {
                go(at);
                press(with);
                for _ in 0..*times {
                    push(Action::Button(*button, true));
                    push(Action::Button(*button, false));
                }
                release(with);
            }
            Step::Drag { from, to } => {
                push(Action::Move(from.0, from.1));
                push(Action::Button(1, true));
                let _held = Holding(server);
                // apps start a drag only after some movement, and need time to notice it
                for n in 1..=12 {
                    sleep(Duration::from_millis(25)).await;
                    let part = f64::from(n) / 12.0;
                    push(Action::Move(from.0 + (to.0 - from.0) * part, from.1 + (to.1 - from.1) * part));
                }
                sleep(Duration::from_millis(80)).await;
            }
            Step::Scroll { at, dx, dy } => {
                go(at);
                push(Action::Scroll(*dx, *dy));
            }
            Step::Type(text) => push(Action::Text(text.clone())),
            Step::Key { keys, times } => {
                for _ in 0..*times {
                    press(keys);
                    release(keys);
                }
            }
            Step::Wait(d) => sleep(*d).await,
        }
        let s = server.clone();
        let _ = tokio::task::spawn_blocking(move || s.input.flush(Duration::from_secs(20))).await;
        sleep(Duration::from_millis(60)).await;
    }
    steps.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::PixelFormat;

    fn frame(width: u32, height: u32) -> Arc<Frame> {
        let data = vec![90; width as usize * height as usize * 4];
        Arc::new(Frame { data, width, height, format: PixelFormat::Bgrx })
    }

    #[test]
    fn coordinates_are_those_of_the_picture() {
        let scale = Scale::of(&frame(1920, 1200));
        assert_eq!(scale.point(&json!(0), &json!(0)).unwrap(), (0.25, 0.25));
        assert_eq!(scale.point(&json!(1280), &json!(800)).unwrap(), (1919.0, 1199.0));
        assert_eq!(scale.point(&json!(640), &json!(400)).unwrap(), (960.25, 600.25));
        assert!(scale.point(&json!(1400), &json!(10)).is_err());
        assert!(scale.point(&Value::Null, &json!(10)).is_err());
        // a small screen isn't enlarged
        assert_eq!(Scale::of(&frame(800, 600)).point(&json!(10), &json!(20)).unwrap(), (10.0, 20.0));
    }

    #[test]
    fn a_closer_look_has_the_screens_own_pixels() {
        let f = frame(1920, 1200);
        let r = region(&json!([0, 0, 640, 400]), &f).unwrap();
        assert_eq!((r[2] - r[0], r[3] - r[1]), (962, 602));
        assert!(picture(&f, Some(r), "").unwrap()["jpeg"].as_str().unwrap().starts_with("/9j/"));
        assert!(region(&json!([10, 10, 12, 12]), &f).is_err());
        assert!(region(&json!([10, 10]), &f).is_err());
    }

    #[test]
    fn chords() {
        assert_eq!(chord("ctrl+shift+T").unwrap(), ["Control_L", "Shift_L", "t"]);
        assert_eq!(chord("Super").unwrap(), ["Super_L"]);
        assert_eq!(chord("ctrl++").unwrap(), ["Control_L", "+"]);
        assert_eq!(chord("+").unwrap(), ["+"]);
        assert_eq!(chord("alt+f4").unwrap(), ["Alt_L", "F4"]);
        assert_eq!(chord("ñ").unwrap(), ["ñ"]);
        assert_eq!(chord("A").unwrap(), ["A"]);
        assert!(chord("ctrl+nothing").is_err());
        assert!(chord("").is_err());
        assert!(chord("f13").is_err());
    }

    #[test]
    fn steps() {
        let scale = Scale::of(&frame(1280, 800));
        let read = |v: Value| step(&v, &scale);
        assert_eq!(
            read(json!({"do": "click", "x": 5, "y": 6, "button": "right", "with": "ctrl"})).unwrap(),
            Step::Click { at: Some((5.0, 6.0)), button: 3, times: 1, with: vec!["Control_L".into()] }
        );
        assert_eq!(read(json!({"do": "wait", "seconds": 900})).unwrap(), Step::Wait(Duration::from_secs(10)));
        for bad in [
            json!({"do": "click", "x": 5}),
            json!({"do": "move"}),
            json!({"do": "scroll"}),
            json!({"do": "type"}),
            json!({"do": "drag", "x": 1, "y": 1}),
            json!({"do": "dance"}),
            json!({"x": 1}),
        ] {
            assert!(read(bad.clone()).is_err(), "{bad}");
        }
    }
}
