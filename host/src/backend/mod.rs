//! Where the picture comes from and where the input goes.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, bail};

mod clipboard;
#[cfg(feature = "fake")]
mod fake;
mod keymap;
mod mutter;
mod pipewire;
mod portal;
mod x11;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PixelFormat {
    Bgrx,
    Rgbx,
}

/// One picture of the screen: 4 bytes per pixel, no padding between lines.
pub struct Frame {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
}

pub type OnClipboard = Arc<dyn Fn(String) + Send + Sync>;

/// Everything here may block, so it is never called from an async task. Input is called from one
/// thread only; positions are in screen pixels.
pub trait Backend: Send + Sync {
    /// Returns once the size of the screen is known.
    fn start(&self) -> Result<()>;
    fn stop(&self);
    fn alive(&self) -> bool;
    fn size(&self) -> (u32, u32);
    /// The newest picture, waiting up to `limit` for one that wasn't returned before.
    fn next_frame(&self, limit: Duration) -> Option<Arc<Frame>>;
    /// Whether anyone is watching.
    fn set_active(&self, _active: bool) {}
    fn pointer_move(&self, x: f64, y: f64);
    /// 1 left, 2 middle, 3 right; others are ignored.
    fn pointer_button(&self, button: i64, down: bool);
    /// Whole steps; positive is down and right.
    fn scroll(&self, dx: i64, dy: i64);
    fn key(&self, name: &str, down: bool);
    /// Stops early when `cancelled` says so.
    fn type_text(&self, text: &str, cancelled: &dyn Fn() -> bool);
    /// Lets go of every key and button this backend still holds down.
    fn release_all(&self);
    fn set_clipboard(&self, text: &str);
    /// Called with each text copied on the PC.
    fn on_clipboard(&self, _callback: OnClipboard) {}
}

#[derive(Debug, Clone, Copy, PartialEq, clap::ValueEnum)]
pub enum Kind {
    Auto,
    Wayland,
    X11,
    #[cfg(feature = "fake")]
    #[value(hide = true)]
    Fake,
}

pub fn create(kind: Kind, rt: &tokio::runtime::Handle) -> Result<Arc<dyn Backend>> {
    let env = |k| std::env::var(k).unwrap_or_default();
    let wayland = match kind {
        #[cfg(feature = "fake")]
        Kind::Fake => return Ok(Arc::new(fake::FakeBackend::new()?)),
        Kind::Wayland => true,
        Kind::X11 => false,
        Kind::Auto => match env("XDG_SESSION_TYPE").to_lowercase().as_str() {
            "wayland" => true,
            "" => !env("WAYLAND_DISPLAY").is_empty(),
            _ => false,
        },
    };
    if !wayland {
        if env("DISPLAY").is_empty() {
            bail!("no desktop found: run this inside your graphical session");
        }
        log::info!("Using the X11 backend");
        return Ok(Arc::new(x11::X11Backend::new()));
    }
    if env("SEBVIEWER_BACKEND") != "portal" && mutter::available(rt) {
        log::info!("GNOME detected: using Mutter's remote desktop API (no dialog)");
        return Ok(Arc::new(mutter::MutterBackend::new(rt.clone())));
    }
    log::info!("Using the desktop portal");
    Ok(Arc::new(portal::PortalBackend::new(rt.clone())))
}

/// Linux button codes, as the Wayland desktops take them.
fn evdev_button(button: i64) -> Option<i32> {
    Some(match button {
        1 => 0x110,
        2 => 0x112,
        3 => 0x111,
        _ => return None,
    })
}
