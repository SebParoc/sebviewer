//! Log lines on stderr: `2026-12-22 14:03:07,412 INFO server: …`

use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

use log::{LevelFilter, Log, Metadata, Record};

struct Stderr {
    verbose: bool,
}

impl Log for Stderr {
    fn enabled(&self, m: &Metadata<'_>) -> bool {
        let limit = match (m.target().starts_with("sebviewer_host"), self.verbose) {
            (true, true) => LevelFilter::Debug,
            (true, false) | (false, true) => LevelFilter::Info,
            (false, false) => LevelFilter::Error,
        };
        m.level() <= limit
    }

    fn log(&self, r: &Record<'_>) {
        if self.enabled(r.metadata()) {
            let target = r.target().rsplit("::").next().unwrap_or_default();
            let _ = writeln!(std::io::stderr().lock(), "{} {} {target}: {}", now(), r.level(), r.args());
        }
    }

    fn flush(&self) {}
}

fn now() -> String {
    let t = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = t.as_secs() as libc::time_t;
    // SAFETY: both pointers are valid for the call, and an all-zero `tm` is a valid value.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&secs, &mut tm);
        tm
    };
    format!(
        "{}-{:02}-{:02} {:02}:{:02}:{:02},{:03}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec,
        t.subsec_millis()
    )
}

pub fn init(verbose: bool) {
    if log::set_boxed_logger(Box::new(Stderr { verbose })).is_ok() {
        log::set_max_level(LevelFilter::Debug);
    }
}
