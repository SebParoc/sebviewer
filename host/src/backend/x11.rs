//! X11 desktops: pictures of the root window, input through the XTEST extension.

use std::collections::BTreeSet;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xfixes::ConnectionExt as _;
use x11rb::protocol::xproto::{
    BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, ConnectionExt as _, ImageFormat, ImageOrder, KEY_PRESS_EVENT,
    KEY_RELEASE_EVENT, MOTION_NOTIFY_EVENT, Window,
};
use x11rb::protocol::{xfixes, xtest};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use super::{Backend, Frame, PixelFormat};
use crate::keys::{keysym_for_char, keysym_for_name};

const SHIFT: u32 = 0xFFE1;
const NO_SYMBOL: u32 = 0;
const KEEP_MEANING: Duration = Duration::from_millis(150);

/// Which key types which symbols.
struct Keyboard {
    first: u8,
    per_key: usize,
    symbols: Vec<u32>,
    /// Keys without a symbol, and when each was last lent to a character that isn't on the layout.
    spare: Vec<(u8, Option<Instant>)>,
    next_spare: usize,
}

impl Keyboard {
    fn symbols_of(&self, code: u8) -> &[u32] {
        let i = usize::from(code - self.first) * self.per_key;
        &self.symbols[i..i + self.per_key]
    }

    /// The key for a symbol, and whether it takes Shift.
    fn find(&self, keysym: u32) -> Option<(u8, bool)> {
        let codes = self.first..=u8::MAX;
        for shifted in [false, true] {
            let mut codes = codes.clone().take(self.symbols.len() / self.per_key);
            if let Some(c) = codes.find(|c| self.symbols_of(*c).get(usize::from(shifted)) == Some(&keysym)) {
                return Some((c, shifted));
            }
        }
        None
    }
}

struct Display {
    conn: RustConnection,
    root: Window,
    keyboard: Mutex<Keyboard>,
}

pub struct X11Backend {
    display: Mutex<Option<Arc<Display>>>,
    size: Mutex<(u32, u32)>,
    lost: AtomicBool,
    keys: Mutex<BTreeSet<u8>>,
    buttons: Mutex<BTreeSet<u8>>,
}

impl Display {
    fn open() -> Result<Display> {
        let (conn, screen) = x11rb::connect(None).context("could not connect to the X server")?;
        for (name, what) in [(xtest::X11_EXTENSION_NAME, "input"), (xfixes::X11_EXTENSION_NAME, "the mouse pointer")] {
            if conn.extension_information(name)?.is_none() {
                bail!("the X server has no {name} extension, needed for {what}");
            }
        }
        conn.xfixes_query_version(5, 0)?.reply()?;
        let setup = conn.setup();
        let root = &setup.roots[screen];
        let pixmap = setup.pixmap_formats.iter().find(|f| f.depth == root.root_depth);
        if setup.image_byte_order != ImageOrder::LSB_FIRST || pixmap.is_none_or(|f| f.bits_per_pixel != 32) {
            bail!("only 24-bit colour screens are supported (this one has {} bits)", root.root_depth);
        }
        let root = root.root;
        let keyboard = Mutex::new(read_keyboard(&conn)?);
        Ok(Display { conn, root, keyboard })
    }

    fn picture(&self) -> Result<Frame> {
        let g = self.conn.get_geometry(self.root)?.reply()?;
        let image =
            self.conn.get_image(ImageFormat::Z_PIXMAP, self.root, 0, 0, g.width, g.height, u32::MAX)?.reply()?;
        let (width, height) = (u32::from(g.width), u32::from(g.height));
        let mut data = image.data;
        if data.len() != width as usize * height as usize * 4 {
            bail!("the X server sent {} bytes for {width}x{height}", data.len());
        }
        if let Ok(c) = self.conn.xfixes_get_cursor_image()?.reply() {
            let (left, top) = (i32::from(c.x) - i32::from(c.xhot), i32::from(c.y) - i32::from(c.yhot));
            for (i, argb) in c.cursor_image.iter().enumerate() {
                let x = left + (i % usize::from(c.width)) as i32;
                let y = top + (i / usize::from(c.width)) as i32;
                if (0..width as i32).contains(&x) && (0..height as i32).contains(&y) {
                    blend(&mut data[(y as usize * width as usize + x as usize) * 4..][..4], *argb);
                }
            }
        }
        Ok(Frame { data, width, height, format: PixelFormat::Bgrx })
    }

    fn fake(&self, kind: u8, detail: u8, x: i16, y: i16) -> Result<()> {
        xtest::fake_input(&self.conn, kind, detail, x11rb::CURRENT_TIME, self.root, x, y, 0)?;
        self.conn.flush()?;
        Ok(())
    }

    fn press(&self, code: u8, down: bool) -> Result<()> {
        self.fake(if down { KEY_PRESS_EVENT } else { KEY_RELEASE_EVENT }, code, 0, 0)
    }

    /// The key for a symbol; if it's on none, it is put on a spare one.
    fn key_for(&self, keysym: u32) -> Result<(u8, bool)> {
        let mut kb = self.keyboard.lock().unwrap();
        if let Some(found) = kb.find(keysym) {
            return Ok(found);
        }
        if kb.spare.is_empty() {
            bail!("no free key for symbol {keysym:#x}");
        }
        // A program looks up what a key means when it gets to the key press, not when it happened.
        // So they take turns, and none changes its meaning too soon.
        let turn = kb.next_spare % kb.spare.len();
        let (code, lent) = kb.spare[turn];
        if let Some(t) = lent {
            std::thread::sleep(KEEP_MEANING.saturating_sub(t.elapsed()));
        }
        kb.spare[turn].1 = Some(Instant::now());
        kb.next_spare += 1;
        let per_key = kb.per_key;
        self.conn.change_keyboard_mapping(1, code, per_key as u8, &vec![keysym; per_key])?;
        self.conn.sync()?;
        let i = usize::from(code - kb.first) * per_key;
        kb.symbols[i..i + per_key].fill(keysym);
        Ok((code, false))
    }

    fn type_char(&self, c: char) -> Result<()> {
        let (code, shift) = self.key_for(keysym_for_char(c))?;
        let shift = if shift { Some(self.key_for(SHIFT)?.0) } else { None };
        if let Some(s) = shift {
            self.press(s, true)?;
        }
        self.press(code, true)?;
        self.press(code, false)?;
        if let Some(s) = shift {
            self.press(s, false)?;
        }
        self.conn.sync()?;
        Ok(())
    }

    /// Gives the borrowed keys back.
    fn restore_keys(&self) {
        let kb = self.keyboard.lock().unwrap();
        for (code, _) in kb.spare.iter().take(kb.next_spare) {
            let _ = self.conn.change_keyboard_mapping(1, *code, 1, &[NO_SYMBOL]);
        }
        let _ = self.conn.sync();
    }
}

fn read_keyboard(conn: &RustConnection) -> Result<Keyboard> {
    let (first, last) = (conn.setup().min_keycode, conn.setup().max_keycode);
    let map = conn.get_keyboard_mapping(first, last - first + 1)?.reply()?;
    let per_key = usize::from(map.keysyms_per_keycode).max(1);
    let spare = map
        .keysyms
        .chunks(per_key)
        .zip(first..=last)
        .filter(|(symbols, _)| symbols.iter().all(|s| *s == NO_SYMBOL))
        .map(|(_, code)| (code, None))
        .collect();
    Ok(Keyboard { first, per_key, symbols: map.keysyms, spare, next_spare: 0 })
}

/// The pointer's colours are already multiplied by their opacity.
fn blend(pixel: &mut [u8], argb: u32) {
    let [b, g, r, a] = argb.to_le_bytes();
    for (p, c) in pixel.iter_mut().zip([b, g, r]) {
        *p = c.saturating_add((u16::from(*p) * u16::from(255 - a) / 255) as u8);
    }
}

impl X11Backend {
    pub fn new() -> X11Backend {
        X11Backend {
            display: Mutex::default(),
            size: Mutex::default(),
            lost: AtomicBool::new(false),
            keys: Mutex::default(),
            buttons: Mutex::default(),
        }
    }

    fn with<T>(&self, what: &str, f: impl FnOnce(&Display) -> Result<T>) -> Option<T> {
        let display = self.display.lock().unwrap().clone()?;
        f(&display)
            .inspect_err(|e| {
                log::warn!("{what} failed: {e:#}");
                if e.downcast_ref::<x11rb::errors::ConnectionError>().is_some() {
                    self.lost.store(true, Relaxed);
                }
            })
            .ok()
    }

    fn button(&self, detail: u8, down: bool) {
        let kind = if down { BUTTON_PRESS_EVENT } else { BUTTON_RELEASE_EVENT };
        self.with("input", |d| d.fake(kind, detail, 0, 0));
    }
}

impl Backend for X11Backend {
    fn start(&self) -> Result<()> {
        let display = Display::open()?;
        let frame = display.picture()?;
        *self.size.lock().unwrap() = (frame.width, frame.height);
        *self.display.lock().unwrap() = Some(Arc::new(display));
        self.lost.store(false, Relaxed);
        log::info!("X11 screen {}x{}", frame.width, frame.height);
        Ok(())
    }

    fn stop(&self) {
        if self.alive() {
            self.release_all();
        }
        if let Some(d) = self.display.lock().unwrap().take() {
            d.restore_keys();
        }
    }

    fn alive(&self) -> bool {
        self.display.lock().unwrap().is_some() && !self.lost.load(Relaxed)
    }

    fn size(&self) -> (u32, u32) {
        *self.size.lock().unwrap()
    }

    fn next_frame(&self, _limit: Duration) -> Option<Arc<Frame>> {
        if !self.alive() {
            return None;
        }
        let frame = self.with("screen capture", Display::picture)?;
        *self.size.lock().unwrap() = (frame.width, frame.height);
        Some(Arc::new(frame))
    }

    fn pointer_move(&self, x: f64, y: f64) {
        self.with("input", |d| d.fake(MOTION_NOTIFY_EVENT, 0, x as i16, y as i16));
    }

    fn pointer_button(&self, button: i64, down: bool) {
        // X11 numbers them like the app does
        let Some(b) = u8::try_from(button).ok().filter(|b| (1..=3).contains(b)) else { return };
        self.button(b, down);
        let mut held = self.buttons.lock().unwrap();
        if down {
            held.insert(b)
        } else {
            held.remove(&b)
        };
    }

    fn scroll(&self, dx: i64, dy: i64) {
        for (steps, forward, back) in [(dy, 5, 4), (dx, 7, 6)] {
            for _ in 0..steps.abs() {
                let b = if steps > 0 { forward } else { back };
                self.button(b, true);
                self.button(b, false);
            }
        }
    }

    fn key(&self, name: &str, down: bool) {
        let Some(ks) = keysym_for_name(name) else { return log::debug!("unknown key {name:?}") };
        self.with("input", |d| {
            let (code, _) = d.key_for(ks)?;
            let mut held = self.keys.lock().unwrap();
            if down {
                held.insert(code)
            } else {
                held.remove(&code)
            };
            d.press(code, down)
        });
    }

    fn type_text(&self, text: &str, cancelled: &dyn Fn() -> bool) {
        for c in text.chars() {
            if cancelled() || !self.alive() {
                return;
            }
            self.with("typing", |d| d.type_char(c));
        }
    }

    fn release_all(&self) {
        for code in std::mem::take(&mut *self.keys.lock().unwrap()) {
            self.with("input", |d| d.press(code, false));
        }
        for b in std::mem::take(&mut *self.buttons.lock().unwrap()) {
            self.button(b, false);
        }
    }

    fn set_clipboard(&self, text: &str) {
        for (program, args) in [("xclip", &["-selection", "clipboard"][..]), ("xsel", &["--clipboard", "--input"])] {
            let child = Command::new(program).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).spawn();
            if let Ok(mut child) = child {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(text.as_bytes());
                }
                let _ = child.wait(); // both go to the background by themselves
                return;
            }
        }
        log::warn!("no xclip or xsel installed, can't set the clipboard");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_keys() {
        // keys 8, 9, 10: "a A", "1 !", nothing
        let kb = Keyboard {
            first: 8,
            per_key: 2,
            symbols: vec![0x61, 0x41, 0x31, 0x21, 0, 0],
            spare: vec![(10, None)],
            next_spare: 0,
        };
        assert_eq!(kb.find(0x61), Some((8, false)));
        assert_eq!(kb.find(0x41), Some((8, true)));
        assert_eq!(kb.find(0x21), Some((9, true)));
        assert_eq!(kb.find(0xF1), None);
    }

    #[test]
    fn blends_the_pointer() {
        let mut p = [100, 100, 100, 0];
        blend(&mut p, 0);
        assert_eq!(p[..3], [100, 100, 100]);
        blend(&mut p, 0xFF11_2233);
        assert_eq!(p[..3], [0x33, 0x22, 0x11]);
        blend(&mut p, 0x8080_8080);
        assert!(p[0] > 0x80 && p[0] < 0xA0);
    }
}
