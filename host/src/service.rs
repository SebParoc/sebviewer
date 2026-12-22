//! Starting with the desktop: a systemd unit for the user.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use anyhow::{Context, Result};

use crate::config;

const NAME: &str = "sebviewer-host.service";

fn unit_file() -> PathBuf {
    config::home().join(".config/systemd/user").join(NAME)
}

fn systemctl(args: &[&str]) {
    match Command::new("systemctl").arg("--user").args(args).status() {
        Ok(s) if s.success() => {}
        Ok(s) => log::warn!("systemctl --user {} ended with {s}", args.join(" ")),
        Err(e) => log::warn!("could not run systemctl: {e}"),
    }
}

/// systemd's quoting: `%` starts a placeholder and `$` a variable.
fn quote(arg: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || "/._-:=+,@".contains(c);
    let doubled = arg.replace('%', "%%").replace('$', "$$");
    if !arg.is_empty() && arg.chars().all(safe) {
        return doubled;
    }
    format!("\"{}\"", doubled.replace('\\', "\\\\").replace('"', "\\\""))
}

fn unit(exe: &str, args: &[String]) -> String {
    let command: Vec<String> = std::iter::once(exe).chain(args.iter().map(String::as_str)).map(quote).collect();
    format!(
        "[Unit]\n\
         Description=SebViewer host (remote control from the SebViewer app)\n\
         After=graphical-session.target\n\
         PartOf=graphical-session.target\n\n\
         [Service]\n\
         ExecStart={}\n\
         Restart=on-failure\n\
         RestartSec=5\n\n\
         [Install]\n\
         WantedBy=graphical-session.target\n",
        command.join(" ")
    )
}

/// `args` are the options the service will run with.
pub fn install(args: &[String]) -> Result<()> {
    let exe = std::env::current_exe().context("where is this program?")?;
    let file = unit_file();
    fs::create_dir_all(file.parent().context("no folder for the unit")?)?;
    fs::write(&file, unit(&exe.to_string_lossy(), args))?;
    systemctl(&["daemon-reload"]);
    systemctl(&["enable", NAME]);
    // restart, not start: an older one may be running with other options
    systemctl(&["restart", NAME]);
    println!("Installed {}\nCheck it with: systemctl --user status {NAME}", file.display());
    Ok(())
}

pub fn uninstall() -> Result<()> {
    systemctl(&["disable", "--now", NAME]);
    let file = unit_file();
    if file.exists() {
        fs::remove_file(file)?;
    }
    systemctl(&["daemon-reload"]);
    println!("Service removed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_options() {
        let u = unit("/home/me/.local/bin/sebviewer-host", &["--port".into(), "7788".into(), "--require-pin".into()]);
        assert!(u.contains("\nExecStart=/home/me/.local/bin/sebviewer-host --port 7788 --require-pin\n"), "{u}");
    }

    #[test]
    fn quotes_odd_paths() {
        assert_eq!(quote("/opt/my apps/50%/$x"), "\"/opt/my apps/50%%/$$x\"");
        assert_eq!(quote("a\"b"), "\"a\\\"b\"");
        assert_eq!(quote(""), "\"\"");
    }
}
