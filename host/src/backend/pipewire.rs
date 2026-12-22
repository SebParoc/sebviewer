//! Takes the screen's pictures from PipeWire, where Mutter and the desktop portals put them.

use std::os::fd::OwnedFd;
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use pipewire as pw;
use pw::spa;
use pw::stream::{StreamFlags, StreamRc, StreamState};
use spa::param::ParamType;
use spa::param::format::{FormatProperties as Key, MediaSubtype, MediaType};
use spa::param::video::{VideoFormat, VideoInfoRaw};
use spa::pod::{ChoiceValue, Object, Pod, Property, PropertyFlags, Value};
use spa::utils::{Choice, ChoiceEnum, ChoiceFlags, Fraction, Id, Rectangle, SpaTypes};

use super::{Frame, PixelFormat};

/// The app asks for at most 25 pictures a second; more would only cost the PC work.
const MAX_FPS: u32 = 30;
const FIRST_FRAME: Duration = Duration::from_secs(5);
/// How long a desktop has to send a new picture after a break, before the old one will do.
const REFRESH: Duration = Duration::from_millis(700);

enum Command {
    Active(bool),
    Quit,
}

#[derive(Default)]
struct State {
    frame: Option<Arc<Frame>>,
    /// `frame` was not handed out yet
    fresh: bool,
    /// `frame` is from before a break; it may be used from this moment on
    old_until: Option<Instant>,
    ended: Option<String>,
    active: bool,
}

#[derive(Default)]
struct Slot {
    state: Mutex<State>,
    changed: Condvar,
}

impl Slot {
    fn end(&self, why: String) {
        let mut s = self.state.lock().unwrap();
        s.ended.get_or_insert(why);
        self.changed.notify_all();
    }
}

pub struct Capture {
    commands: pw::channel::Sender<Command>,
    thread: Option<JoinHandle<()>>,
    slot: Arc<Slot>,
}

impl Capture {
    /// `remote` is the connection a portal opened for us; Mutter's streams are on the user's own.
    pub fn start(node: u32, remote: Option<OwnedFd>) -> Result<Capture> {
        let (commands, receiver) = pw::channel::channel();
        let (ready, started) = mpsc::channel();
        let slot = Arc::new(Slot { state: Mutex::new(State { active: true, ..State::default() }), ..Slot::default() });
        let s = slot.clone();
        let thread = std::thread::Builder::new().name("pipewire".into()).spawn(move || {
            if let Err(e) = run(node, remote, &s, receiver, &ready) {
                s.end(e.to_string());
                let _ = ready.send(Err(e));
            }
        })?;
        let capture = Capture { commands, thread: Some(thread), slot };
        started.recv().context("the PipeWire thread died")?.context("could not connect to PipeWire")?;
        let state = capture.slot.state.lock().unwrap();
        let (state, _) = capture
            .slot
            .changed
            .wait_timeout_while(state, FIRST_FRAME, |s| s.frame.is_none() && s.ended.is_none())
            .unwrap();
        if let Some(why) = &state.ended {
            bail!("PipeWire ended the stream: {why}");
        }
        if state.frame.is_none() {
            bail!("no video arrived from PipeWire");
        }
        drop(state);
        Ok(capture)
    }

    pub fn ended(&self) -> bool {
        self.slot.state.lock().unwrap().ended.is_some()
    }

    pub fn size(&self) -> (u32, u32) {
        self.slot.state.lock().unwrap().frame.as_ref().map_or((0, 0), |f| (f.width, f.height))
    }

    pub fn set_active(&self, active: bool) {
        let mut s = self.slot.state.lock().unwrap();
        if s.active != active {
            s.active = active;
            s.old_until = active.then(|| Instant::now() + REFRESH);
            s.fresh = true;
            let _ = self.commands.send(Command::Active(active));
        }
    }

    pub fn next_frame(&self, limit: Duration) -> Option<Arc<Frame>> {
        let until = Instant::now() + limit;
        let mut s = self.slot.state.lock().unwrap();
        loop {
            let now = Instant::now();
            if s.fresh && s.old_until.is_none_or(|t| now >= t) {
                s.fresh = false;
                s.old_until = None;
                return s.frame.clone();
            }
            if now >= until || s.ended.is_some() {
                return None;
            }
            s = self.slot.changed.wait_timeout(s, until - now).unwrap().0;
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(
    node: u32,
    remote: Option<OwnedFd>,
    slot: &Arc<Slot>,
    commands: pw::channel::Receiver<Command>,
    ready: &mpsc::Sender<Result<()>>,
) -> Result<()> {
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&mainloop, None)?;
    let core = match remote {
        Some(fd) => context.connect_fd_rc(fd, None)?,
        None => context.connect_rc(None)?,
    };
    let (s, ml) = (slot.clone(), mainloop.clone());
    let _core_events = core
        .add_listener_local()
        .error(move |id, _seq, _res, message| {
            log::debug!("PipeWire error on object {id}: {message}");
            if id == pw::core::PW_ID_CORE {
                s.end(message.to_owned());
                ml.quit();
            }
        })
        .register();

    let stream = StreamRc::new(
        core,
        "sebviewer",
        pw::properties::properties! {
            *pw::keys::MEDIA_TYPE => "Video",
            *pw::keys::MEDIA_CATEGORY => "Capture",
            *pw::keys::MEDIA_ROLE => "Screen",
        },
    )?;
    let (st, ml) = (stream.clone(), mainloop.clone());
    let _commands = commands.attach(mainloop.loop_(), move |c| match c {
        Command::Active(on) => {
            if let Err(e) = st.set_active(on) {
                log::warn!("could not {} the capture: {e}", if on { "resume" } else { "pause" });
            }
        }
        Command::Quit => ml.quit(),
    });
    let (s1, s2) = (slot.clone(), slot.clone());
    let _stream_events = stream
        .add_local_listener_with_user_data(VideoInfoRaw::default())
        .state_changed(move |_, _, old, new| {
            log::debug!("PipeWire stream: {old:?} -> {new:?}");
            match new {
                StreamState::Error(e) => s1.end(e),
                StreamState::Unconnected => s1.end("the stream was closed".into()),
                _ => {}
            }
        })
        .param_changed(|stream, info, id, param| {
            let Some(param) = param.filter(|_| id == ParamType::Format.as_raw()) else { return };
            if info.parse(param).is_err() {
                return log::warn!("PipeWire offered a video format that can't be read");
            }
            log::debug!("PipeWire video: {:?} {}x{}", info.format(), info.size().width, info.size().height);
            let buffers = buffer_params();
            if let Some(pod) = Pod::from_bytes(&buffers)
                && let Err(e) = stream.update_params(&mut [pod])
            {
                log::warn!("could not set up the PipeWire buffers: {e}");
            }
        })
        .process(move |stream, info| {
            // Only the newest buffer counts; dropping the others gives them back.
            let mut newest = None;
            while let Some(b) = stream.dequeue_buffer() {
                newest = Some(b);
            }
            let Some(mut buffer) = newest else { return };
            if let Some(d) = buffer.datas_mut().first_mut() {
                let chunk = d.chunk();
                let (offset, size, stride) = (chunk.offset() as usize, chunk.size() as usize, chunk.stride());
                if let Some(memory) = d.data() {
                    let end = memory.len().min(offset.saturating_add(size));
                    take(&s2, info, memory.get(offset..end).unwrap_or_default(), stride);
                }
            }
        })
        .register()?;

    let format = format_params();
    let pod = Pod::from_bytes(&format).ok_or_else(|| anyhow!("bad format description"))?;
    stream.connect(
        spa::utils::Direction::Input,
        Some(node),
        StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS,
        &mut [pod],
    )?;
    let _ = ready.send(Ok(()));
    mainloop.run();
    let _ = stream.disconnect();
    Ok(())
}

/// Copies a picture out of PipeWire's memory. An empty one only says that the pointer moved.
fn take(slot: &Slot, info: &VideoInfoRaw, data: &[u8], stride: i32) {
    let (width, height) = (info.size().width, info.size().height);
    let row = width as usize * 4;
    let stride = if stride > 0 { stride as usize } else { row };
    if row == 0 || height == 0 || stride < row || data.len() < stride * (height as usize - 1) + row {
        return;
    }
    let format = match info.format() {
        VideoFormat::RGBx | VideoFormat::RGBA => PixelFormat::Rgbx,
        _ => PixelFormat::Bgrx,
    };
    // Reuse the old picture's memory unless someone still looks at it.
    let old = {
        let mut s = slot.state.lock().unwrap();
        if s.fresh && s.old_until.is_none() { s.frame.take() } else { None }
    };
    let size = old.as_ref().map(|f| (f.width, f.height));
    let mut copy = old.and_then(Arc::into_inner).map(|f| f.data).unwrap_or_default();
    copy.clear();
    copy.reserve_exact(row * height as usize);
    if stride == row {
        copy.extend_from_slice(&data[..row * height as usize]);
    } else {
        data.chunks(stride).take(height as usize).for_each(|line| copy.extend_from_slice(&line[..row]));
    }
    if size.is_some_and(|s| s != (width, height)) {
        log::info!("The screen is now {width}x{height}");
    }
    let mut s = slot.state.lock().unwrap();
    s.frame = Some(Arc::new(Frame { data: copy, width, height, format }));
    s.fresh = true;
    s.old_until = None;
    slot.changed.notify_all();
}

// ------------------------------------------------------- what we ask PipeWire for
fn to_bytes(object: Object) -> Vec<u8> {
    let out = std::io::Cursor::new(Vec::new());
    spa::pod::serialize::PodSerializer::serialize(out, &Value::Object(object))
        .map(|(c, _)| c.into_inner())
        .unwrap_or_default()
}

fn property(key: u32, value: Value) -> Property {
    Property { key, flags: PropertyFlags::empty(), value }
}

fn choice<T: spa::pod::CanonicalFixedSizedPod>(c: ChoiceEnum<T>) -> Choice<T> {
    Choice(ChoiceFlags::empty(), c)
}

fn format_params() -> Vec<u8> {
    let formats = [VideoFormat::BGRx, VideoFormat::BGRA, VideoFormat::RGBx, VideoFormat::RGBA];
    let ids: Vec<Id> = formats.iter().map(|f| Id(f.as_raw())).collect();
    let fps = |num| Fraction { num, denom: 1 };
    to_bytes(Object {
        type_: SpaTypes::ObjectParamFormat.as_raw(),
        id: ParamType::EnumFormat.as_raw(),
        properties: vec![
            property(Key::MediaType.as_raw(), Value::Id(Id(MediaType::Video.as_raw()))),
            property(Key::MediaSubtype.as_raw(), Value::Id(Id(MediaSubtype::Raw.as_raw()))),
            property(
                Key::VideoFormat.as_raw(),
                Value::Choice(ChoiceValue::Id(choice(ChoiceEnum::Enum { default: ids[0], alternatives: ids }))),
            ),
            property(
                Key::VideoSize.as_raw(),
                Value::Choice(ChoiceValue::Rectangle(choice(ChoiceEnum::Range {
                    default: Rectangle { width: 1920, height: 1080 },
                    min: Rectangle { width: 1, height: 1 },
                    max: Rectangle { width: 16384, height: 16384 },
                }))),
            ),
            // 0/1: pictures come when something changes, not at a fixed pace
            property(
                Key::VideoFramerate.as_raw(),
                Value::Choice(ChoiceValue::Fraction(choice(ChoiceEnum::Range {
                    default: fps(0),
                    min: fps(0),
                    max: fps(1000),
                }))),
            ),
            property(
                Key::VideoMaxFramerate.as_raw(),
                Value::Choice(ChoiceValue::Fraction(choice(ChoiceEnum::Range {
                    default: fps(MAX_FPS),
                    min: fps(1),
                    max: fps(MAX_FPS),
                }))),
            ),
        ],
    })
}

/// Pictures in ordinary memory, not in the graphics card's.
fn buffer_params() -> Vec<u8> {
    use spa::sys::{SPA_DATA_MemFd, SPA_DATA_MemPtr, SPA_PARAM_BUFFERS_dataType};
    let types = (1 << SPA_DATA_MemFd) | (1 << SPA_DATA_MemPtr);
    to_bytes(Object {
        type_: SpaTypes::ObjectParamBuffers.as_raw(),
        id: ParamType::Buffers.as_raw(),
        properties: vec![property(
            SPA_PARAM_BUFFERS_dataType,
            Value::Choice(ChoiceValue::Int(choice(ChoiceEnum::Flags { default: types, flags: vec![] }))),
        )],
    })
}
