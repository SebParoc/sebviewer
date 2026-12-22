//! The picture: one capture shared by every phone, sent only when it changes.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use fast_image_resize as fr;
use tokio::sync::watch;
use tokio_tungstenite::tungstenite::Bytes;

use crate::backend::{Backend, Frame, PixelFormat};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub fps: f64,
    pub quality: i32,
    /// Wider screens are scaled down to this; 0 sends them as they are.
    pub max_width: u32,
}

/// One encoded picture, with the size of the screen it shows (not its own size).
pub struct Picture {
    pub seq: u64,
    pub jpeg: Bytes,
    pub screen: (u32, u32),
}

pub type Pictures = watch::Receiver<Option<Arc<Picture>>>;

pub struct Stream {
    settings: Mutex<Settings>,
    viewers: Mutex<usize>,
    viewers_changed: Condvar,
    latest: watch::Sender<Option<Arc<Picture>>>,
}

/// Capturing goes on while at least one of these exists.
pub struct Viewer(Arc<Stream>);

impl Drop for Viewer {
    fn drop(&mut self) {
        *self.0.viewers.lock().unwrap() -= 1;
    }
}

impl Stream {
    pub fn start(backend: Arc<dyn Backend>, settings: Settings) -> Arc<Stream> {
        let stream = Arc::new(Stream {
            settings: Mutex::new(settings),
            viewers: Mutex::new(0),
            viewers_changed: Condvar::new(),
            latest: watch::Sender::new(None),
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
        *self.viewers.lock().unwrap() += 1;
        self.viewers_changed.notify_all();
        (Viewer(self.clone()), self.latest.subscribe())
    }

    fn run(&self, backend: &dyn Backend) {
        let mut encoder = Encoder::new();
        let mut frame: Option<Arc<Frame>> = None;
        let mut seq = 0;
        loop {
            {
                let mut n = self.viewers.lock().unwrap();
                if *n == 0 {
                    // The next phone must not see what was on the screen when the last one left.
                    self.latest.send_replace(None);
                    encoder.forget();
                    frame = None;
                    while *n == 0 {
                        backend.set_active(false);
                        n = self.viewers_changed.wait_timeout(n, Duration::from_secs(5)).unwrap().0;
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
            if let Some(f) = &frame
                && (changed || encoder.max_width != Some(settings.max_width))
            {
                match encoder.encode(f, settings) {
                    Ok(Some(jpeg)) => {
                        seq += 1;
                        let screen = (f.width, f.height);
                        self.latest.send_replace(Some(Arc::new(Picture { seq, jpeg, screen })));
                    }
                    Ok(None) => {}
                    Err(e) => log::error!("could not encode the screen: {e:#}"),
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

struct Encoder {
    jpeg: Option<turbojpeg::Compressor>,
    out: turbojpeg::OutputBuf<'static>,
    resizer: fr::Resizer,
    last: Option<(Pixels, u32, u32)>,
    spare: Vec<u8>,
    max_width: Option<u32>,
}

impl Encoder {
    fn new() -> Encoder {
        Encoder {
            jpeg: None,
            out: turbojpeg::OutputBuf::new_owned(),
            resizer: fr::Resizer::new(),
            last: None,
            spare: Vec::new(),
            max_width: None,
        }
    }

    fn forget(&mut self) {
        self.last = None;
        self.max_width = None;
    }

    /// `None` if it would look exactly like the picture before.
    fn encode(&mut self, frame: &Arc<Frame>, s: Settings) -> Result<Option<Bytes>> {
        self.max_width = Some(s.max_width);
        let (w, h) = target_size(frame.width, frame.height, s.max_width);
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
        if same {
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
        jpeg.set_quality(s.quality.clamp(1, 100))?;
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
    if max_width == 0 || w <= max_width {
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
        assert_eq!(target_size(1600, 1000, 0), (1600, 1000));
        assert_eq!(target_size(10_000, 1, 320), (320, 1));
    }

    #[test]
    fn sends_only_what_changed() {
        let frame =
            |v: u8| Arc::new(Frame { data: vec![v; 64 * 40 * 4], width: 64, height: 40, format: PixelFormat::Bgrx });
        let s = Settings { fps: 20.0, quality: 60, max_width: 32 };
        let mut e = Encoder::new();
        let first = e.encode(&frame(10), s).unwrap().expect("the first picture is always sent");
        assert_eq!(&first[..2], b"\xff\xd8");
        assert!(e.encode(&frame(10), s).unwrap().is_none());
        assert!(e.encode(&frame(10), Settings { quality: 90, ..s }).unwrap().is_none());
        assert!(e.encode(&frame(10), Settings { max_width: 0, ..s }).unwrap().is_some());
        assert!(e.encode(&frame(200), s).unwrap().is_some());
        e.forget();
        assert!(e.encode(&frame(200), s).unwrap().is_some());
    }
}
