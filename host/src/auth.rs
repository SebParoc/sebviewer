//! Who may sign in: the PIN check and the lockout after wrong ones.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr};
use std::time::{Duration, Instant};

const MAX_FAILURES: usize = 5;
const WINDOW: Duration = Duration::from_secs(30);
const MAX_LOCK_S: u64 = 15 * 60;
const FORGET: Duration = Duration::from_secs(60 * 60);
const MAX_ENTRIES: usize = 1024;

pub fn pin_matches(given: &str, pin: &str) -> bool {
    given.len() == pin.len() && given.bytes().zip(pin.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

struct Entry {
    failures: Vec<Instant>,
    lock: Option<(Instant, u64)>, // until when, and how many seconds it was set for
    level: u32,
    last: Instant,
}

/// Five wrong PINs within 30 s lock an address out for 30 s, then 60 s, and so on up to 15 min.
#[derive(Default)]
pub struct Lockout {
    table: HashMap<IpAddr, Entry>,
}

/// One IPv6 customer owns a whole /64, so it counts as one address.
fn key(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => {
            let s = v6.segments();
            IpAddr::V6(Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0))
        }
        v4 => v4,
    }
}

impl Lockout {
    /// The length of the lock in seconds, if this address is locked out.
    pub fn locked(&self, ip: IpAddr, now: Instant) -> Option<u64> {
        let (until, secs) = self.table.get(&key(ip))?.lock?;
        (now < until).then_some(secs)
    }

    pub fn failed(&mut self, ip: IpAddr, now: Instant) {
        let k = key(ip);
        if !self.table.contains_key(&k) && self.table.len() >= MAX_ENTRIES {
            let oldest = self.table.iter().min_by_key(|(_, e)| (e.lock.is_some_and(|l| now < l.0), e.last));
            if let Some(old) = oldest.map(|(k, _)| *k) {
                self.table.remove(&old);
            }
        }
        let e = self.table.entry(k).or_insert(Entry { failures: vec![], lock: None, level: 0, last: now });
        if now.duration_since(e.last) > FORGET {
            e.level = 0;
        }
        e.last = now;
        e.failures.retain(|t| now.duration_since(*t) < WINDOW);
        e.failures.push(now);
        if e.failures.len() >= MAX_FAILURES {
            let secs = (30u64 << e.level.min(10)).min(MAX_LOCK_S);
            e.lock = Some((now + Duration::from_secs(secs), secs));
            e.level += 1;
            e.failures.clear();
        }
    }

    pub fn succeeded(&mut self, ip: IpAddr) {
        self.table.remove(&key(ip));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t0: Instant, s: u64) -> Instant {
        t0 + Duration::from_secs(s)
    }

    #[test]
    fn compares_whole_pins() {
        assert!(pin_matches("1234", "1234"));
        for wrong in ["", "123", "12345", "1235", "12é4"] {
            assert!(!pin_matches(wrong, "1234"), "{wrong}");
        }
    }

    #[test]
    fn locks_after_five_and_doubles() {
        let (ip, t0) = ("192.168.1.9".parse().unwrap(), Instant::now());
        let mut l = Lockout::default();
        for _ in 0..4 {
            l.failed(ip, t0);
        }
        assert_eq!(l.locked(ip, t0), None);
        l.failed(ip, t0);
        assert_eq!(l.locked(ip, at(t0, 29)), Some(30));
        assert_eq!(l.locked(ip, at(t0, 30)), None);
        for _ in 0..5 {
            l.failed(ip, at(t0, 31));
        }
        assert_eq!(l.locked(ip, at(t0, 90)), Some(60));
        l.succeeded(ip);
        assert_eq!(l.locked(ip, at(t0, 90)), None);
    }

    #[test]
    fn slow_guesses_do_not_lock_but_a_v6_network_counts_as_one() {
        let t0 = Instant::now();
        let mut l = Lockout::default();
        let ip = "10.0.0.1".parse().unwrap();
        for i in 0..10 {
            l.failed(ip, at(t0, i * 10));
        }
        assert_eq!(l.locked(ip, at(t0, 91)), None);
        for i in 1..=5 {
            l.failed(format!("2001:db8:1:2::{i}").parse().unwrap(), t0);
        }
        assert!(l.locked("2001:db8:1:2::ffff".parse().unwrap(), t0).is_some());
        assert!(l.locked("2001:db8:1:3::1".parse().unwrap(), t0).is_none());
    }

    #[test]
    fn the_table_does_not_grow_without_end() {
        let t0 = Instant::now();
        let mut l = Lockout::default();
        let locked: IpAddr = "10.9.9.9".parse().unwrap();
        for _ in 0..5 {
            l.failed(locked, t0);
        }
        for i in 0..5000u32 {
            l.failed(IpAddr::V4((0x0b00_0000 + i).into()), t0);
        }
        assert!(l.table.len() <= MAX_ENTRIES);
        assert!(l.locked(locked, t0).is_some(), "flooding must not lift a lock");
    }
}
