//! Fits the pictures to the link. The phone acknowledges each picture, which says how many bytes
//! a second really arrive; from that comes the largest picture that still feels live. The phone's
//! own settings are the ceiling, so a fast link never changes anything.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// How long one picture may take on the link while the screen is changing, and once it is still.
const MOVING: f64 = 0.25;
const STILL: f64 = 0.8;
/// A wider picture must fit this much more easily, so that the width doesn't go back and forth.
const MARGIN: f64 = 0.7;
const REMEMBER: Duration = Duration::from_secs(4);
const MAX_EXTRA_IN_FLIGHT: f64 = 4.0;
const WIDTHS: &[u32] = &[1920, 1600, 1280, 1120, 960, 800, 640, 480];
const QUALITIES: &[i32] = &[65, 55, 45, 35, 25, LOWEST];
const LOWEST: i32 = 20;
/// The quality a width is chosen for: narrower and clean beats wider and blocky.
const GOOD_MOVING: i32 = 40;
const GOOD_STILL: i32 = 55;
/// The same for an old app, which has to read the still screen at that width too.
const GOOD_FIXED: i32 = 25;
const FIXED: f64 = 0.4;

/// A picture's width and JPEG quality.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub width: u32,
    pub quality: i32,
}

impl Size {
    /// About how many bytes it takes, against others (fitted on pictures of real desktops).
    pub fn cost(self) -> f64 {
        f64::from(self.width).powf(1.9) * f64::from(self.quality.max(1)).powf(0.6)
    }

    pub fn min(self, other: Size) -> Size {
        Size { width: self.width.min(other.width), quality: self.quality.min(other.quality) }
    }
}

/// The most a link carries: while the screen changes, and once it is still.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limit {
    pub moving: Size,
    pub still: Size,
}

const ANY: Size = Size { width: u32::MAX, quality: 100 };
pub const NO_LIMIT: Limit = Limit { moving: ANY, still: ANY };

struct Sent {
    at: Instant,
    bytes: usize,
}

struct Arrived {
    at: Instant,
    bytes: usize,
    took: Duration,
}

pub struct Link {
    /// Apps that don't say so may leave the user's zoom when the picture's size changes (up to 0.8).
    any_size: bool,
    in_flight: VecDeque<Sent>,
    arrived: VecDeque<Arrived>,
    ever_acked: bool,
    /// Bytes of a picture for each unit of [`Size::cost`]: a photo has more than a terminal.
    weight: f64,
    moving: Option<Size>,
    /// When the width last changed, and since when it has been too wide.
    resized: Option<Instant>,
    too_wide: Option<Instant>,
}

impl Link {
    pub fn new(any_size: bool) -> Link {
        Link {
            any_size,
            in_flight: VecDeque::new(),
            arrived: VecDeque::new(),
            ever_acked: false,
            weight: 0.0,
            moving: None,
            resized: None,
            too_wide: None,
        }
    }

    pub fn sent(&mut self, bytes: usize, size: Size, now: Instant) {
        self.in_flight.push_back(Sent { at: now, bytes });
        self.weight = bytes as f64 / size.cost();
    }

    /// `round_trip` is the shortest the connection has seen: what no smaller picture can save.
    pub fn acked(&mut self, now: Instant, round_trip: Duration) {
        self.ever_acked = true;
        let Some(sent) = self.in_flight.pop_front() else { return };
        // It either waited behind the picture before it, or had the link to itself.
        let start = match self.arrived.back() {
            Some(before) if before.at > sent.at + round_trip => before.at,
            _ => (sent.at + round_trip).min(now),
        };
        self.arrived.push_back(Arrived { at: now, bytes: sent.bytes, took: now - start });
        while self.arrived.len() > 1 && now - self.arrived[0].at > REMEMBER {
            self.arrived.pop_front();
        }
    }

    /// Whether this phone acknowledges pictures at all.
    pub fn acks(&self) -> bool {
        self.ever_acked
    }

    pub fn in_flight(&self) -> usize {
        self.in_flight.len()
    }

    pub fn forget_in_flight(&mut self) {
        self.in_flight.clear();
    }

    /// The phone asked for another picture: its size changes anyway, so nothing has to be kept.
    pub fn start_over(&mut self) {
        (self.moving, self.resized, self.too_wide) = (None, None, None);
    }

    /// Bytes a second, over a few seconds: single acknowledgements arrive in bunches.
    pub fn speed(&self) -> Option<f64> {
        let took: f64 = self.arrived.iter().map(|a| a.took.as_secs_f64()).sum();
        let bytes: usize = self.arrived.iter().map(|a| a.bytes).sum();
        (bytes > 0).then(|| bytes as f64 / took.max(0.001))
    }

    /// `ceiling` is what the phone asked for, in pixels that exist.
    pub fn limit(&mut self, ceiling: Size, now: Instant) -> Limit {
        let Some(speed) = self.speed() else { return Limit { moving: ceiling, still: ceiling } };
        let weight = self.weight;
        let fits = |width, quality, seconds: f64| weight * Size { width, quality }.cost() <= speed * seconds;
        let quality = |width, seconds| {
            let mut all = std::iter::once(ceiling.quality).chain(QUALITIES.iter().copied());
            all.find(|q| *q <= ceiling.quality && fits(width, *q, seconds)).unwrap_or(LOWEST.min(ceiling.quality))
        };
        let widest = |good: i32, seconds| {
            let mut all = std::iter::once(ceiling.width).chain(WIDTHS.iter().copied());
            all.find(|w| *w <= ceiling.width && fits(*w, good.min(ceiling.quality), seconds))
                .unwrap_or(ceiling.width.min(WIDTHS[WIDTHS.len() - 1]))
        };

        let sure_from_the_start = self.moving.is_none() && self.arrived.len() >= 3;
        let mut width = self.moving.map_or(ceiling.width, |m| m.width).min(ceiling.width);
        // The old apps get a lower quality first, and another width rarely.
        let (good, seconds, hold_down, hold_up) =
            if self.any_size { (GOOD_MOVING, MOVING, 0, 2_000) } else { (GOOD_FIXED, FIXED, 3_000, 20_000) };
        let [hold_down, hold_up] = [hold_down, hold_up].map(Duration::from_millis);
        if fits(width, good.min(ceiling.quality), seconds) {
            self.too_wide = None;
            let wider = widest(good, seconds * MARGIN);
            if wider > width && self.resized.is_none_or(|t| now - t >= hold_up) {
                width = wider;
                self.resized = Some(now);
            }
        } else if sure_from_the_start || now - *self.too_wide.get_or_insert(now) >= hold_down {
            width = widest(good, seconds);
            self.too_wide = None;
            self.resized = Some(now);
        }
        let moving = Size { width, quality: quality(width, MOVING) };
        self.moving = Some(moving);

        let width = if self.any_size { widest(GOOD_STILL, STILL).max(width) } else { width };
        Limit { moving, still: Size { width, quality: quality(width, STILL).max(moving.quality) } }
    }

    /// How many pictures may be under way. Two keep a short link busy; one with a long round trip
    /// (a relay on another continent) carries more at once, without any waiting longer for it.
    pub fn window(&self, round_trip: Duration, fps: f64) -> usize {
        let (Some(speed), Some(size)) = (self.speed(), self.moving) else { return 2 };
        let each = (self.weight * size.cost() / speed).max(1.0 / fps.max(1.0));
        2 + (round_trip.as_secs_f64() / each).min(MAX_EXTRA_IN_FLIGHT) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHARP: Size = Size { width: 1920, quality: 75 };

    struct Played {
        limit: Limit,
        /// How old a picture was on arrival, at worst, once settled.
        oldest: f64,
        count: usize,
        widths: Vec<u32>,
    }

    /// A screen that keeps changing, over a link of `speed` bytes a second.
    fn play(link: &mut Link, start: Instant, speed: f64, trip: u64, seconds: f64) -> Played {
        let trip = Duration::from_millis(trip);
        let (mut t, mut free) = (start, start);
        let mut acks: VecDeque<(Instant, Instant)> = VecDeque::new();
        let mut p = Played { limit: link.limit(SHARP, t), oldest: 0.0, count: 0, widths: vec![] };
        while (t - start).as_secs_f64() < seconds {
            while acks.front().is_some_and(|(at, _)| *at <= t) {
                let (at, sent) = acks.pop_front().unwrap();
                link.acked(at, trip);
                p.limit = link.limit(SHARP, at);
                p.count += 1;
                if p.widths.last() != Some(&p.limit.moving.width) {
                    p.widths.push(p.limit.moving.width);
                }
                if (t - start).as_secs_f64() > seconds / 2.0 {
                    p.oldest = p.oldest.max((at - sent).as_secs_f64());
                }
            }
            if link.in_flight() < link.window(trip, 15.0) {
                let size = p.limit.moving;
                let bytes = (241_000.0 * size.cost() / SHARP.cost()) as usize;
                link.sent(bytes, size, t);
                free = free.max(t) + Duration::from_secs_f64(bytes as f64 / speed);
                acks.push_back((free + trip, t));
            }
            t += Duration::from_millis(66);
        }
        p
    }

    #[test]
    fn a_fast_link_changes_nothing() {
        for any_size in [false, true] {
            let p = play(&mut Link::new(any_size), Instant::now(), 20e6, 5, 10.0);
            assert_eq!(p.limit, Limit { moving: SHARP, still: SHARP });
            assert_eq!(p.widths, [1920]);
        }
    }

    #[test]
    fn a_slow_link_gets_pictures_that_arrive_soon() {
        // the owner's phone had 290 KB/s through a relay, 0.4 s there and back
        for any_size in [false, true] {
            let p = play(&mut Link::new(any_size), Instant::now(), 290e3, 400, 20.0);
            assert!(p.limit.moving.cost() < SHARP.cost() / 2.5, "{:?}", p.limit);
            assert!(p.limit.still.cost() > p.limit.moving.cost(), "{:?}", p.limit);
            assert!(p.oldest < 1.4, "{}", p.oldest);
            assert!(p.count > 50, "{} pictures in 20 s", p.count);
        }
    }

    #[test]
    fn an_old_app_keeps_its_zoom() {
        // lower quality is enough here, so the size stays
        let p = play(&mut Link::new(false), Instant::now(), 600e3, 50, 20.0);
        assert_eq!(p.widths, [1920]);
        assert_eq!(p.limit.still.width, 1920);
        assert!(p.limit.moving.quality < 75);
        // and here it changes once, not back and forth
        let p = play(&mut Link::new(false), Instant::now(), 290e3, 400, 60.0);
        assert!(p.widths.len() <= 2, "{:?}", p.widths);
        assert_eq!(p.limit.still.width, p.limit.moving.width);
    }

    #[test]
    fn it_recovers_when_the_link_does() {
        for any_size in [false, true] {
            let (mut link, t) = (Link::new(any_size), Instant::now());
            let slow = play(&mut link, t, 100e3, 50, 10.0);
            assert!(slow.limit.moving.width <= 960, "{:?}", slow.limit);
            link.forget_in_flight();
            let fast = play(&mut link, t + Duration::from_secs(11), 20e6, 50, 30.0);
            assert_eq!(fast.limit.moving, SHARP);
        }
    }

    #[test]
    fn never_above_what_the_phone_asked_for() {
        let mut link = Link::new(true);
        let saver = Size { width: 960, quality: 40 };
        let t = Instant::now();
        link.sent(400_000, saver, t);
        link.acked(t + Duration::from_secs(2), Duration::ZERO);
        let limit = link.limit(saver, t + Duration::from_secs(2));
        assert_eq!(limit.still.min(saver), limit.still);
        assert!(limit.moving.cost() < saver.cost(), "{limit:?}");
    }
}
