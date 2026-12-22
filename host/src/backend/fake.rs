//! The made-up backend of tests/protocol/README.md: it draws a small test picture, writes every
//! call to a log and takes commands from a FIFO. It touches no display, D-Bus or PipeWire.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use super::{Backend, Frame, OnClipboard, PixelFormat};

struct Screen {
    width: u32,
    height: u32,
    generation: u8,
    pointer: (f64, f64),
    alive: bool,
    fail_start: bool,
    animate: bool,
    drawn: Option<Arc<Frame>>,
    /// A real picture instead of the plain one (`SEBVIEWER_FAKE_RAW`: BGRx, `width` x `height`). While
    /// it is animated it scrolls, and its generation is the clock: 256 steps of 50 ms.
    raw: Option<Vec<u8>>,
}

struct Shared {
    screen: Mutex<Screen>,
    log: Mutex<File>,
    began: Instant,
    on_clipboard: Mutex<Option<OnClipboard>>,
}

pub struct FakeBackend(Arc<Shared>);

impl FakeBackend {
    pub fn new() -> Result<FakeBackend> {
        let path = std::env::var_os("SEBVIEWER_FAKE_LOG").context("SEBVIEWER_FAKE_LOG is not set")?;
        let raw = std::env::var_os("SEBVIEWER_FAKE_RAW").map(std::fs::read).transpose()?;
        let size = if raw.is_some() { (1920, 1200) } else { (1600, 1000) };
        let shared = Arc::new(Shared {
            screen: Mutex::new(Screen {
                width: size.0,
                height: size.1,
                generation: 0,
                pointer: (0.0, 0.0),
                alive: false,
                fail_start: false,
                animate: false,
                drawn: None,
                raw,
            }),
            log: Mutex::new(OpenOptions::new().create(true).append(true).open(path)?),
            began: Instant::now(),
            on_clipboard: Mutex::default(),
        });
        if let Some(ctl) = std::env::var_os("SEBVIEWER_FAKE_CTL") {
            // read and write: opening never blocks and there is never an end of file
            let fifo = OpenOptions::new().read(true).write(true).open(ctl)?;
            let s = shared.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(fifo).lines().map_while(Result::ok) {
                    if let Ok(cmd) = serde_json::from_str(&line) {
                        s.command(cmd);
                    }
                }
            });
        }
        Ok(FakeBackend(shared))
    }

    fn call(&self, entry: Value) {
        self.0.write(entry);
    }
}

impl Shared {
    fn write(&self, mut entry: Value) {
        entry["ts"] = json!(self.began.elapsed().as_secs_f64());
        let _ = writeln!(self.log.lock().unwrap(), "{entry}");
    }

    fn command(&self, cmd: Value) {
        let on = cmd["on"].as_bool().unwrap_or(false);
        let op = cmd["ctl"].as_str().unwrap_or_default().to_owned();
        {
            let mut s = self.screen.lock().unwrap();
            match op.as_str() {
                "paint" => s.generation = s.generation.wrapping_add(1),
                "animate" => s.animate = on,
                "die" => s.alive = false,
                "revive" => s.alive = true,
                "fail_start" => s.fail_start = on,
                "resize" => {
                    s.width = cmd["w"].as_u64().unwrap_or(1) as u32;
                    s.height = cmd["h"].as_u64().unwrap_or(1) as u32;
                }
                _ => {}
            }
            if matches!(op.as_str(), "paint" | "revive" | "resize") {
                s.drawn = None;
            }
        }
        let text = cmd["text"].as_str().map(str::to_owned);
        self.write(cmd);
        let callback = self.on_clipboard.lock().unwrap().clone();
        if op == "clipboard"
            && let (Some(f), Some(t)) = (callback, text)
        {
            f(t);
        }
    }
}

fn draw(s: &Screen) -> Frame {
    let (w, h) = (s.width as usize, s.height as usize);
    let mut data = match &s.raw {
        Some(raw) if raw.len() == w * h * 4 => {
            let from = usize::from(s.generation) * 12 % h * w * 4;
            [&raw[from..], &raw[..from]].concat()
        }
        _ => [96, 64, 32, 255].repeat(w * h), // BGRx
    };
    let mut fill = |x0: usize, y0: usize, size: usize, colour: [u8; 4]| {
        for y in y0..(y0 + size).min(h) {
            for x in x0..(x0 + size).min(w) {
                data[(y * w + x) * 4..][..4].copy_from_slice(&colour);
            }
        }
    };
    for i in 0..8 {
        let v = if s.generation >> (7 - i) & 1 == 1 { 255 } else { 0 };
        fill(i * 100, 0, 100, [v, v, v, 255]);
    }
    let at = |v: f64, size: usize| (v as usize).min(size - 1);
    fill(at(s.pointer.0, w), at(s.pointer.1, h), 10, [0, 0, 255, 255]);
    Frame { data, width: s.width, height: s.height, format: PixelFormat::Bgrx }
}

impl Backend for FakeBackend {
    fn start(&self) -> Result<()> {
        self.call(json!({"call": "start"}));
        let mut s = self.0.screen.lock().unwrap();
        if s.fail_start {
            bail!("fake capture refused to start");
        }
        s.alive = true;
        Ok(())
    }

    fn stop(&self) {
        self.call(json!({"call": "stop"}));
        self.0.screen.lock().unwrap().alive = false;
    }

    fn alive(&self) -> bool {
        self.0.screen.lock().unwrap().alive
    }

    fn size(&self) -> (u32, u32) {
        let s = self.0.screen.lock().unwrap();
        (s.width, s.height)
    }

    fn next_frame(&self, _limit: Duration) -> Option<Arc<Frame>> {
        let mut s = self.0.screen.lock().unwrap();
        if !s.alive {
            return None;
        }
        if s.animate {
            let clock = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_millis() / 50;
            s.generation = if s.raw.is_some() { clock as u8 } else { s.generation.wrapping_add(1) };
            s.drawn = None;
        }
        if s.drawn.is_none() {
            s.drawn = Some(Arc::new(draw(&s)));
        }
        s.drawn.clone()
    }

    fn pointer_move(&self, x: f64, y: f64) {
        self.call(json!({"call": "pointer_move", "x": x, "y": y}));
        let mut s = self.0.screen.lock().unwrap();
        s.pointer = (x, y);
        s.drawn = None;
    }

    fn pointer_button(&self, button: i64, down: bool) {
        self.call(json!({"call": "pointer_button", "b": button, "down": down}));
    }

    fn scroll(&self, dx: i64, dy: i64) {
        self.call(json!({"call": "scroll", "dx": dx, "dy": dy}));
    }

    fn key(&self, name: &str, down: bool) {
        self.call(json!({"call": "key", "name": name, "down": down}));
    }

    fn type_text(&self, text: &str, _cancelled: &dyn Fn() -> bool) {
        self.call(json!({"call": "type_text", "text": text}));
    }

    fn release_all(&self) {
        self.call(json!({"call": "release_all"}));
    }

    fn set_clipboard(&self, text: &str) {
        self.call(json!({"call": "set_clipboard", "text": text}));
    }

    fn on_clipboard(&self, callback: OnClipboard) {
        *self.0.on_clipboard.lock().unwrap() = Some(callback);
    }
}
