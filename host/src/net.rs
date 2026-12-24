//! This PC's addresses: on the local network and on Tailscale.

use std::io::Read;
use std::net::{IpAddr, Ipv4Addr};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const VIRTUAL: &[&str] = &["docker", "br-", "veth", "virbr", "tailscale", "tun", "wg"];

fn is_tailscale(a: Ipv4Addr) -> bool {
    let [first, second, ..] = a.octets();
    first == 100 && (64..=127).contains(&second)
}

/// Whether `mine`, the address of this PC a phone connected to, is the one on Tailscale: only the user's own devices, and those
/// they share the PC with, can reach it. (100.64.0.0/10 alone isn't proof: some providers give such addresses to their customers.)
pub fn on_tailscale(mine: IpAddr) -> bool {
    let mine = mine.to_canonical();
    let found = if_addrs::get_if_addrs().unwrap_or_default();
    found.iter().any(|i| i.ip() == mine && i.name.starts_with("tailscale"))
}

/// (interface, address), without Tailscale and virtual (Docker, VM, VPN) interfaces: a phone on
/// the Wi-Fi can't reach those.
pub fn lan_ipv4() -> Vec<(String, Ipv4Addr)> {
    let mut found: Vec<(String, Ipv4Addr)> = vec![];
    for i in if_addrs::get_if_addrs().unwrap_or_default() {
        if let IpAddr::V4(a) = i.ip()
            && !a.is_loopback()
            && !is_tailscale(a)
            && !VIRTUAL.iter().any(|v| i.name.starts_with(v))
            && !found.iter().any(|(n, _)| *n == i.name)
        {
            found.push((i.name, a));
        }
    }
    found
}

pub struct Tailscale {
    pub ip: String,
    pub dns: String,
}

/// `None` if Tailscale isn't installed or not connected.
pub fn tailscale() -> Option<Tailscale> {
    let mut child = Command::new("tailscale")
        .args(["status", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = stdout.read_to_end(&mut out);
        out
    });
    let began = Instant::now();
    while child.try_wait().ok()?.is_none() {
        if began.elapsed() > Duration::from_secs(3) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    parse_status(&reader.join().ok()?)
}

fn parse_status(json: &[u8]) -> Option<Tailscale> {
    let status: serde_json::Value = serde_json::from_slice(json).ok()?;
    let me = status.get("Self")?;
    if me.get("Online").and_then(|v| v.as_bool()) == Some(false) {
        return None;
    }
    let ip = me.get("TailscaleIPs")?.as_array()?.iter().filter_map(|v| v.as_str()).find(|a| a.contains('.'))?;
    let dns = me.get("DNSName").and_then(|v| v.as_str()).unwrap_or_default();
    Some(Tailscale { ip: ip.into(), dns: dns.trim_end_matches('.').into() })
}

/// The shortest round trip the kernel has seen on this connection in the last minutes.
pub fn round_trip(socket: std::os::fd::RawFd) -> std::time::Duration {
    // SAFETY: an all-zero tcp_info is valid, and the kernel writes at most `len` bytes into it.
    let micros = unsafe {
        let mut info: libc::tcp_info = std::mem::zeroed();
        let mut len = size_of::<libc::tcp_info>() as libc::socklen_t;
        let to = (&raw mut info).cast();
        match libc::getsockopt(socket, libc::IPPROTO_TCP, libc::TCP_INFO, to, &mut len) {
            0 => info.tcpi_min_rtt,
            _ => 0,
        }
    };
    // all ones: not measured yet
    std::time::Duration::from_micros(if micros > 10_000_000 { 0 } else { micros.into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tailscale_range() {
        assert!(is_tailscale(Ipv4Addr::new(100, 64, 0, 1)));
        assert!(is_tailscale(Ipv4Addr::new(100, 127, 255, 1)));
        assert!(!is_tailscale(Ipv4Addr::new(100, 128, 0, 1)));
        assert!(!is_tailscale(Ipv4Addr::new(192, 168, 1, 1)));
    }

    #[test]
    fn only_tailscales_own_interface_counts() {
        assert!(!on_tailscale(Ipv4Addr::LOCALHOST.into()));
        assert!(!on_tailscale(Ipv4Addr::new(100, 64, 0, 1).into()) || tailscale().is_some());
    }

    #[test]
    fn status() {
        let on = br#"{"Self":{"TailscaleIPs":["fd7a::1","100.70.0.1"],"DNSName":"pc.tail1.ts.net.","Online":true}}"#;
        let t = parse_status(on).unwrap();
        assert_eq!((t.ip.as_str(), t.dns.as_str()), ("100.70.0.1", "pc.tail1.ts.net"));
        assert!(parse_status(br#"{"Self":{"TailscaleIPs":["100.70.0.1"],"Online":false}}"#).is_none());
        assert!(parse_status(br#"{"Self":{"TailscaleIPs":null}}"#).is_none());
        assert!(parse_status(b"").is_none());
    }
}
