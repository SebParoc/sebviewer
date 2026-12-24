//! Announces the host with mDNS, so the app lists it without anyone typing an address.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::Result;
use mdns_sd::{IfKind, ServiceDaemon, ServiceInfo};

use crate::net::lan_ipv4;

/// The name from before the app was called S-viewer: the phone apps look for it, and nobody sees it.
const SERVICE_TYPE: &str = "_sebviewer._tcp.local.";
/// DHCP and Wi-Fi changes happen while the host runs.
const REFRESH: Duration = Duration::from_secs(10);

pub struct Advertiser {
    stop: mpsc::Sender<()>,
    thread: JoinHandle<()>,
}

impl Advertiser {
    pub fn start(port: u16, hostname: String) -> Advertiser {
        let (stop, stopped) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("mdns".into())
            .spawn(move || {
                if let Err(e) = run(port, &hostname, &stopped) {
                    log::warn!("discovery disabled: {e:#}");
                }
            })
            .expect("could not start the mDNS thread");
        Advertiser { stop, thread }
    }

    pub fn stop(self) {
        drop(self.stop);
        let _ = self.thread.join();
    }
}

fn run(port: u16, hostname: &str, stopped: &mpsc::Receiver<()>) -> Result<()> {
    let daemon = ServiceDaemon::new()?;
    daemon.disable_interface(IfKind::All)?;
    let mut announced: Vec<(String, Ipv4Addr)> = vec![];
    let mut fullname: Option<String> = None;
    loop {
        let now = lan_ipv4();
        if now != announced || (now.is_empty() && fullname.is_none() && announced.is_empty()) {
            if let Some(old) = fullname.take() {
                goodbye(&daemon, &old);
            }
            for (name, _) in &announced {
                daemon.disable_interface(name.as_str())?;
            }
            if now.is_empty() {
                log::debug!("no LAN address, not advertising until there is one");
            } else {
                for (name, _) in &now {
                    daemon.enable_interface(name.as_str())?;
                }
                daemon.disable_interface(IfKind::IPv6)?;
                let info = service(port, hostname, &now)?;
                let list: Vec<_> = now.iter().map(|(_, a)| a.to_string()).collect();
                log::info!("Advertising {} on the LAN at {}", info.get_fullname(), list.join(", "));
                fullname = Some(info.get_fullname().to_owned());
                daemon.register(info)?;
            }
            announced = now;
        }
        match stopped.recv_timeout(REFRESH) {
            Err(RecvTimeoutError::Timeout) => {}
            _ => break,
        }
    }
    if let Some(name) = fullname {
        goodbye(&daemon, &name);
    }
    if let Ok(done) = daemon.shutdown() {
        let _ = done.recv_timeout(Duration::from_secs(1));
    }
    Ok(())
}

fn goodbye(daemon: &ServiceDaemon, fullname: &str) {
    if let Ok(done) = daemon.unregister(fullname) {
        let _ = done.recv_timeout(Duration::from_secs(1));
    }
}

/// What the app shows if it can't read the full name: letters, digits, `-`, `_` and spaces.
fn safe_name(hostname: &str) -> String {
    let s: String = hostname.chars().filter(|c| c.is_alphanumeric() || "-_ ".contains(*c)).take(40).collect();
    if s.is_empty() { "s-viewer".into() } else { s }
}

fn service(port: u16, hostname: &str, addrs: &[(String, Ipv4Addr)]) -> Result<ServiceInfo> {
    let safe = safe_name(hostname);
    // Not the PC's own `<hostname>.local`: that name is Avahi's to answer for.
    let target = format!("s-viewer-{}.local.", safe.replace(' ', "-"));
    let ips: Vec<IpAddr> = addrs.iter().map(|(_, a)| IpAddr::V4(*a)).collect();
    let txt = [("name", hostname), ("ver", "1")];
    Ok(ServiceInfo::new(SERVICE_TYPE, &safe, &target, &ips[..], port, &txt[..])?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(safe_name("fedora-1"), "fedora-1");
        assert_eq!(safe_name("Señor's PC (2)"), "Señors PC 2");
        assert_eq!(safe_name("..."), "s-viewer");
        assert_eq!(safe_name(&"x".repeat(60)).len(), 40);
    }

    #[test]
    fn what_the_app_reads() {
        let addrs = [("wlan0".to_owned(), Ipv4Addr::new(192, 168, 1, 7))];
        let s = service(7788, "my pc", &addrs).unwrap();
        assert_eq!(s.get_fullname(), "my pc._sebviewer._tcp.local.");
        assert_eq!(s.get_port(), 7788);
        assert_eq!(s.get_property_val_str("name"), Some("my pc"));
        assert_eq!(s.get_property_val_str("ver"), Some("1"));
        assert_eq!(s.get_hostname(), "s-viewer-my-pc.local.");
    }
}
