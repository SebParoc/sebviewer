//! Settings kept in `~/.config/s-viewer/config.json`: the PIN and the portal's restore token.

use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde_json::{Map, Value};

pub type Config = Map<String, Value>;

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into())
}

fn configs() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
}

pub fn file() -> PathBuf {
    configs().join("s-viewer/config.json")
}

/// Up to 0.10 the program was called SebViewer, and so was the folder with its PIN.
pub fn move_old() {
    move_from(&configs());
}

fn move_from(configs: &Path) {
    let (old, new) = (configs.join("sebviewer"), configs.join("s-viewer"));
    if old.is_dir() && !new.exists() {
        match fs::rename(&old, &new) {
            Ok(()) => log::info!("{} is now {}", old.display(), new.display()),
            Err(e) => log::warn!("{} could not be moved to {}: {e}", old.display(), new.display()),
        }
    }
}

pub fn load() -> Config {
    load_from(&file())
}

/// A file that can't be parsed is moved aside, not overwritten: it may still hold the PIN.
fn load_from(path: &Path) -> Config {
    let Ok(text) = fs::read_to_string(path) else {
        return Config::new();
    };
    if let Ok(Value::Object(map)) = serde_json::from_str(&text) {
        return map;
    }
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let bad = path.with_extension(format!("json.bad-{secs}"));
    match fs::rename(path, &bad) {
        Ok(()) => log::warn!("{} was damaged; kept as {}", path.display(), bad.display()),
        Err(e) => log::warn!("{} is damaged and could not be moved: {e}", path.display()),
    }
    Config::new()
}

pub fn save(cfg: &Config) -> Result<()> {
    save_to(&file(), cfg)
}

fn save_to(path: &Path, cfg: &Config) -> Result<()> {
    let dir = path.parent().context("config file has no folder")?;
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    let tmp = path.with_extension("tmp");
    let _ = fs::remove_file(&tmp); // a leftover may have wider permissions
    let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    f.write_all(serde_json::to_string_pretty(cfg)?.as_bytes())?;
    f.sync_all()?;
    fs::rename(&tmp, path).with_context(|| format!("could not write {}", path.display()))
}

/// The saved PIN; a number in the file works too.
fn saved_pin(cfg: &Config) -> Option<String> {
    match cfg.get("pin")? {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

pub fn get_or_create_pin() -> Result<String> {
    let mut cfg = load();
    if let Some(pin) = saved_pin(&cfg) {
        return Ok(pin);
    }
    let pin = random_pin()?;
    cfg.insert("pin".into(), pin.clone().into());
    save(&cfg)?;
    Ok(pin)
}

pub fn set_pin(pin: &str) -> Result<()> {
    let mut cfg = load();
    cfg.insert("pin".into(), pin.into());
    save(&cfg)
}

pub fn random_pin() -> Result<String> {
    loop {
        let mut b = [0u8; 4];
        getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("no random numbers: {e}"))?;
        let n = u32::from_le_bytes(b);
        // the largest multiple of 1,000,000 that fits, so every PIN is equally likely
        if n < 4_294_000_000 {
            return Ok(format!("{:06}", n % 1_000_000));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("s-viewer-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn keeps_unknown_keys_and_is_private() {
        let d = dir("config");
        let f = d.join("config.json");
        let mut cfg = Config::new();
        cfg.insert("zebra".into(), 1.into());
        cfg.insert("pin".into(), 4321.into());
        save_to(&f, &cfg).unwrap();
        let back = load_from(&f);
        assert_eq!(back, cfg);
        assert_eq!(saved_pin(&back).as_deref(), Some("4321"));
        assert_eq!(fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn the_old_folder_moves_once() {
        let d = dir("moved");
        fs::create_dir_all(d.join("sebviewer")).unwrap();
        fs::write(d.join("sebviewer/config.json"), r#"{"pin": "123456"}"#).unwrap();
        move_from(&d);
        assert_eq!(saved_pin(&load_from(&d.join("s-viewer/config.json"))).as_deref(), Some("123456"));
        assert!(!d.join("sebviewer").exists());
        // An older host ran again and made its folder anew: this one's stays.
        fs::create_dir_all(d.join("sebviewer")).unwrap();
        move_from(&d);
        assert!(d.join("sebviewer").exists() && d.join("s-viewer/config.json").exists());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_damaged_file_is_kept() {
        let d = dir("damaged");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("config.json"), r#"{"pin": "12"#).unwrap();
        assert!(load_from(&d.join("config.json")).is_empty());
        let kept: Vec<_> = fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(kept.len(), 1);
        assert!(kept[0].to_string_lossy().starts_with("config.json.bad-"));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn pins_have_six_digits() {
        for _ in 0..50 {
            let p = random_pin().unwrap();
            assert!(p.len() == 6 && p.bytes().all(|b| b.is_ascii_digit()));
        }
    }
}
