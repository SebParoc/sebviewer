//! The picture: one capture shared by every phone, sent only when it changes.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use fast_image_resize as fr;
use tokio::sync::watch;
use tokio_tungstenite::tungstenite::Bytes;

use crate::backend::{Backend, Frame, PixelFormat};
use crate::link::{Limit, NO_LIMIT, Size};

/// After this long without a change, a picture that was reduced for a slow link is sent again, better.
const STILL_AFTER: Duration = Duration::from_millis(1200);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub fps: f64,
    pub quality: i32,
    /// Wider screens are scaled down to this; 0 sends them as they are.
    pub max_width: u32,
}

impl Settings {
    /// The picture these settings give of a screen this wide.
    pub fn size(self, screen_width: u32) -> Size {
        let width = if self.max_width == 0 { screen_width } else { self.max_width.min(screen_width) };
        Size { width, quality: self.quality }
    }
}

/// One encoded picture, with the size of the screen it shows (not its own size).
pub struct Picture {
    pub seq: u64,
    pub jpeg: Bytes,
    pub screen: (u32, u32),
    pub size: Size,
}

pub type Pictures = watch::Receiver<Option<Arc<Picture>>>;

pub struct Stream {
    settings: Mutex<Settings>,
    /// Everyone watching, and what their link carries. The picture is made once, for the slowest.
    viewers: Mutex<HashMap<u64, Limit>>,
    viewers_changed: Condvar,
    next_viewer: AtomicU64,
    latest: watch::Sender<Option<Arc<Picture>>>,
    frames: watch::Sender<Option<Arc<Frame>>>,
}

/// Capturing goes on while at least one of these exists.
pub struct Viewer(Arc<Stream>, u64);

impl Viewer {
    pub fn set_limit(&self, limit: Limit) {
        self.0.viewers.lock().unwrap().insert(self.1, limit);
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        self.0.viewers.lock().unwrap().remove(&self.1);
    }
}

impl Stream {
    pub fn start(backend: Arc<dyn Backend>, settings: Settings) -> Arc<Stream> {
        let stream = Arc::new(Stream {
            settings: Mutex::new(settings),
            viewers: Mutex::default(),
            viewers_changed: Condvar::new(),
            next_viewer: AtomicU64::new(0),
            latest: watch::Sender::new(None),
            frames: watch::Sender::new(None),
        });
        let s = stream.clone();
        std::thread::Builder::new()
            .name("capture".into())
            .spawn(move || s.run(&*backend))
            .expect("could not start the capture thread");
        stream
    }

    pub fn settings(&self) -> Settings {
        *self.settings.lock().unwrap()
    }

    pub fn change(&self, f: impl FnOnce(&mut Settings)) {
        f(&mut self.settings.lock().unwrap());
    }

    pub fn watch(self: &Arc<Self>) -> (Viewer, Pictures) {
        (self.viewer(), self.latest.subscribe())
    }

    /// The screen itself, at full size, instead of the phones' pictures.
    pub fn watch_frames(self: &Arc<Self>) -> (Viewer, watch::Receiver<Option<Arc<Frame>>>) {
        (self.viewer(), self.frames.subscribe())
    }

    fn viewer(self: &Arc<Self>) -> Viewer {
        let id = self.next_viewer.fetch_add(1, Relaxed);
        self.viewers.lock().unwrap().insert(id, NO_LIMIT);
        self.viewers_changed.notify_all();
        Viewer(self.clone(), id)
    }

    fn limit(&self) -> Limit {
        let least = |a: Limit, b: &Limit| Limit { moving: a.moving.min(b.moving), still: a.still.min(b.still) };
        self.viewers.lock().unwrap().values().fold(NO_LIMIT, least)
    }

    fn run(&self, backend: &dyn Backend) {
        let mut encoder = Encoder::new();
        let mut frame: Option<Arc<Frame>> = None;
        let mut seq = 0;
        let mut asked_width = None;
        let mut last: Option<(Size, bool)> = None;
        let mut last_at = Instant::now();
        loop {
            {
                let mut viewers = self.viewers.lock().unwrap();
                if viewers.is_empty() {
                    // The next phone must not see what was on the screen when the last one left.
                    self.latest.send_replace(None);
                    self.frames.send_replace(None);
                    encoder.forget();
                    (frame, asked_width, last) = (None, None, None);
                    while viewers.is_empty() {
                        backend.set_active(false);
                        viewers = self.viewers_changed.wait_timeout(viewers, Duration::from_secs(5)).unwrap().0;
                    }
                    backend.set_active(true);
                }
            }
            let began = Instant::now();
            let settings = self.settings();
            let new = backend.next_frame(Duration::from_millis(100));
            let changed = match (&new, &frame) {
                (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
                (new, _) => new.is_some(),
            };
            frame = new.or(frame);
            if changed {
                self.frames.send_replace(frame.clone());
            }
            if self.latest.receiver_count() == 0 {
                // Only Claude is looking. A phone that comes now must not get an old picture.
                self.latest.send_if_modified(|p| p.take().is_some());
                encoder.forget();
                (asked_width, last) = (None, None);
            } else if let Some(f) = &frame {
                let asked = settings.size(f.width);
                let limit = self.limit();
                let (moving, still) = (asked.min(limit.moving), asked.min(limit.still));
                // Only what was reduced for the link gets better; new settings alone send nothing.
                let better = last.is_some_and(|(l, reduced)| reduced && l.cost() * 1.2 < still.cost())
                    && last_at.elapsed() >= STILL_AFTER;
                let size = if changed || asked_width != Some(settings.max_width) {
                    asked_width = Some(settings.max_width);
                    Some(moving)
                } else {
                    better.then_some(still)
                };
                if let Some(size) = size {
                    let reduced = size != asked;
                    match encoder.encode(f, size, reduced, better && !changed) {
                        Ok(Some(jpeg)) => {
                            seq += 1;
                            last = Some((size, reduced));
                            last_at = Instant::now();
                            let screen = (f.width, f.height);
                            self.latest.send_replace(Some(Arc::new(Picture { seq, jpeg, screen, size })));
                        }
                        Ok(None) => {}
                        Err(e) => log::error!("could not encode the screen: {e:#}"),
                    }
                }
            }
            let tick = Duration::from_secs_f64(1.0 / settings.fps.clamp(1.0, 60.0));
            std::thread::sleep(tick.saturating_sub(began.elapsed()));
        }
    }
}

enum Pixels {
    Screen(Arc<Frame>),
    Scaled(Vec<u8>),
}

impl Pixels {
    fn bytes(&self) -> &[u8] {
        match self {
            Pixels::Screen(f) => &f.data,
            Pixels::Scaled(v) => v,
        }
    }
}

pub struct Encoder {
    jpeg: Option<turbojpeg::Compressor>,
    out: turbojpeg::OutputBuf<'static>,
    resizer: fr::Resizer,
    last: Option<(Pixels, u32, u32)>,
    spare: Vec<u8>,
}

impl Encoder {
    pub fn new() -> Encoder {
        Encoder {
            jpeg: None,
            out: turbojpeg::OutputBuf::new_owned(),
            resizer: fr::Resizer::new(),
            last: None,
            spare: Vec::new(),
        }
    }

    fn forget(&mut self) {
        self.last = None;
    }

    /// `None` if it would look exactly like the picture before, unless it `must` be sent.
    /// `tight` spends a few milliseconds more to save a tenth of the bytes.
    pub fn encode(&mut self, frame: &Arc<Frame>, size: Size, tight: bool, must: bool) -> Result<Option<Bytes>> {
        let (w, h) = target_size(frame.width, frame.height, size.width);
        let pixels = if (w, h) == (frame.width, frame.height) {
            Pixels::Screen(frame.clone())
        } else {
            let mut buf = std::mem::take(&mut self.spare);
            buf.resize(w as usize * h as usize * 4, 0);
            let src = fr::images::ImageRef::new(frame.width, frame.height, &frame.data, fr::PixelType::U8x4)?;
            let mut dst = fr::images::Image::from_slice_u8(w, h, &mut buf, fr::PixelType::U8x4)?;
            // the fourth byte is padding, not transparency
            let how = fr::ResizeOptions::new()
                .resize_alg(fr::ResizeAlg::Convolution(fr::FilterType::Bilinear))
                .use_alpha(false);
            self.resizer.resize(&src, &mut dst, &how)?;
            Pixels::Scaled(buf)
        };
        let same = self.last.as_ref().is_some_and(|(p, lw, lh)| (*lw, *lh) == (w, h) && p.bytes() == pixels.bytes());
        let old = self.last.replace((pixels, w, h));
        if let Some((Pixels::Scaled(v), ..)) = old {
            self.spare = v;
        }
        if same && !must {
            return Ok(None);
        }
        let jpeg = match &mut self.jpeg {
            Some(j) => j,
            none => {
                let mut j = turbojpeg::Compressor::new()?;
                j.set_subsamp(turbojpeg::Subsamp::Sub2x2)?;
                none.insert(j)
            }
        };
        jpeg.set_quality(size.quality.clamp(1, 100))?;
        jpeg.set_optimize(tight)?;
        let image = turbojpeg::Image {
            pixels: self.last.as_ref().map(|l| l.0.bytes()).unwrap_or_default(),
            width: w as usize,
            pitch: w as usize * 4,
            height: h as usize,
            format: match frame.format {
                PixelFormat::Bgrx => turbojpeg::PixelFormat::BGRX,
                PixelFormat::Rgbx => turbojpeg::PixelFormat::RGBX,
            },
        };
        jpeg.compress(image, &mut self.out)?;
        Ok(Some(Bytes::copy_from_slice(&self.out)))
    }
}

fn target_size(w: u32, h: u32, max_width: u32) -> (u32, u32) {
    if w <= max_width {
        return (w, h);
    }
    let nh = (f64::from(h) * f64::from(max_width) / f64::from(w)).round_ties_even();
    (max_width, (nh as u32).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(target_size(1600, 1000, 1280), (1280, 800));
        assert_eq!(target_size(1600, 1000, 4096), (1600, 1000));
        let all = Settings { fps: 20.0, quality: 60, max_width: 0 };
        assert_eq!(all.size(1600), Size { width: 1600, quality: 60 });
        assert_eq!(Settings { max_width: 1280, ..all }.size(1600).width, 1280);
        assert_eq!(Settings { max_width: 1280, ..all }.size(800).width, 800);
        assert_eq!(target_size(10_000, 1, 320), (320, 1));
    }

    #[test]
    fn sends_only_what_changed() {
        let frame =
            |v: u8| Arc::new(Frame { data: vec![v; 64 * 40 * 4], width: 64, height: 40, format: PixelFormat::Bgrx });
        let s = Size { width: 32, quality: 60 };
        let mut e = Encoder::new();
        let first = e.encode(&frame(10), s, false, false).unwrap().expect("the first picture is always sent");
        assert_eq!(&first[..2], b"\xff\xd8");
        assert!(e.encode(&frame(10), s, false, false).unwrap().is_none());
        assert!(e.encode(&frame(10), Size { quality: 90, ..s }, false, false).unwrap().is_none());
        assert!(e.encode(&frame(10), Size { quality: 90, ..s }, false, true).unwrap().is_some());
        assert!(e.encode(&frame(10), Size { width: 64, ..s }, false, false).unwrap().is_some());
        assert!(e.encode(&frame(200), s, true, false).unwrap().is_some());
        e.forget();
        assert!(e.encode(&frame(200), s, true, false).unwrap().is_some());
    }
}
