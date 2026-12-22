//! A keyboard layout made for one piece of text. A desktop can only type characters that are on
//! the current layout, and ñ, € or 😀 aren't on a US one. So the text's own characters are put on
//! the letter keys for as long as it takes to type them.

use std::fs::File;
use std::io::Write;
use std::os::fd::{FromRawFd, OwnedFd};

use anyhow::{Result, bail};

pub const ENTER: u32 = 28;
pub const TAB: u32 = 15;

/// XKB names and Linux key codes of the keys that carry the characters: those that print
/// something on every keyboard.
fn keys() -> impl Iterator<Item = (String, u32)> {
    let row =
        |name: &'static str, count: u32, code: u32| (1..=count).map(move |i| (format!("{name}{i:02}"), code + i - 1));
    row("AE", 12, 2).chain(row("AD", 12, 16)).chain(row("AC", 11, 30)).chain(row("AB", 10, 44))
}

const KEYS: usize = 45;

/// Letters, digits and the punctuation that every Latin layout has as a plain or shifted key.
pub fn on_any_latin_layout(c: char) -> bool {
    c.is_ascii_alphanumeric() || " .,;:-_!?()/\n\t".contains(c)
}

/// The names XKB gives to layouts where the letters above can be typed.
pub fn is_latin(layout: &str) -> bool {
    const LATIN: &[&str] = &[
        "English",
        "Spanish",
        "Italian",
        "French",
        "German",
        "Portuguese",
        "Catalan",
        "Dutch",
        "Belgian",
        "Swedish",
        "Norwegian",
        "Danish",
        "Finnish",
        "Icelandic",
        "Irish",
        "Polish",
        "Austria",
        "Switzerland",
    ];
    LATIN.iter().any(|l| layout.starts_with(l))
}

/// Characters that have a key symbol. Anything else would make the desktop reject the layout.
fn typeable(c: char) -> bool {
    !c.is_control() && c != '\u{feff}'
}

/// The layout, and what to press for each character.
pub struct Keymap {
    pub text: String,
    pub presses: Vec<u32>,
}

/// Cuts a text into pieces that each fit on one keyboard.
pub fn split(text: &str) -> Vec<Keymap> {
    let mut maps = vec![];
    let mut chars: Vec<char> = vec![];
    let mut presses = vec![];
    let codes: Vec<u32> = keys().map(|k| k.1).collect();
    for c in text.chars() {
        let code = match c {
            '\n' => ENTER,
            '\t' => TAB,
            c if !typeable(c) => continue,
            c => {
                let i = chars.iter().position(|k| *k == c).unwrap_or(chars.len());
                if i == KEYS {
                    maps.push(Keymap { text: layout(&chars), presses: std::mem::take(&mut presses) });
                    chars.clear();
                }
                let i = i % KEYS;
                if i == chars.len() {
                    chars.push(c);
                }
                codes[i]
            }
        };
        presses.push(code);
    }
    if !presses.is_empty() {
        maps.push(Keymap { text: layout(&chars), presses });
    }
    maps
}

fn layout(chars: &[char]) -> String {
    let mut s = String::from(
        "xkb_keymap {\n\
         xkb_keycodes { include \"evdev+aliases(qwerty)\" };\n\
         xkb_types { include \"complete\" };\n\
         xkb_compat { include \"complete\" };\n\
         xkb_symbols {\n\
         include \"pc+us+inet(evdev)\"\n\
         name[Group1] = \"SebViewer\";\n",
    );
    for ((key, _), c) in keys().zip(chars) {
        let cp = u32::from(*c);
        s += &format!("replace key <{key}> {{ type[Group1] = \"ONE_LEVEL\", symbols[Group1] = [ U{cp:04X} ] }};\n");
    }
    s + "};\n};\n"
}

/// The desktop takes the layout as a memory file that nobody can change any more.
pub fn to_fd(text: &str) -> Result<OwnedFd> {
    // SAFETY: a plain system call with a valid name; the descriptor is checked and owned at once.
    let fd = unsafe {
        let fd = libc::memfd_create(c"sebviewer-keymap".as_ptr(), libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING);
        if fd < 0 {
            bail!("memfd_create: {}", std::io::Error::last_os_error());
        }
        OwnedFd::from_raw_fd(fd)
    };
    let mut file = File::from(fd);
    file.write_all(text.as_bytes())?;
    file.write_all(&[0])?;
    let seals = libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_WRITE;
    // SAFETY: the descriptor is open for the whole call.
    if unsafe { libc::fcntl(std::os::fd::AsRawFd::as_raw_fd(&file), libc::F_ADD_SEALS, seals) } != 0 {
        bail!("sealing the keymap: {}", std::io::Error::last_os_error());
    }
    Ok(file.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;

    #[test]
    fn one_key_per_character() {
        assert_eq!(keys().count(), KEYS);
        let maps = split("año\nñ");
        assert_eq!(maps.len(), 1);
        assert_eq!(maps[0].presses, [2, 3, 4, ENTER, 3]);
        assert!(maps[0].text.contains("<AE02> { type[Group1] = \"ONE_LEVEL\", symbols[Group1] = [ U00F1 ] }"));
    }

    #[test]
    fn long_alphabets_take_several_layouts() {
        let text: String = ('一'..).take(100).collect();
        let maps = split(&text);
        assert_eq!(maps.iter().map(|m| m.presses.len()).collect::<Vec<_>>(), [45, 45, 10]);
        assert!(maps[1].text.contains(&format!("U{:04X}", '一' as u32 + 45)));
        assert_eq!(maps[1].presses[0], 2);
    }

    #[test]
    fn characters_without_a_symbol_are_left_out() {
        assert!(split("\u{1b}\u{85}\u{feff}\r").is_empty());
        assert_eq!(split("a\u{7f}b")[0].presses, [2, 3]);
    }

    /// The desktop uses this same parser. If it rejects a layout, nothing can be typed.
    #[test]
    fn libxkbcommon_accepts_them() {
        let xkbcli = |args: &[&str]| {
            let mut c = std::process::Command::new("xkbcli");
            c.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
            c
        };
        let Ok(help) = xkbcli(&["compile-keymap", "--help"]).output() else {
            return eprintln!("xkbcli is not installed, skipped");
        };
        let help = [help.stdout, help.stderr].concat();
        let new = String::from_utf8_lossy(&help).contains("--keymap");
        let option = if new { "--keymap" } else { "--from-xkb" };
        for map in split("Señor café ñandú €—“”😀日本\\\"'<>{}[]|") {
            let mut child = xkbcli(&["compile-keymap", option]).spawn().unwrap();
            child.stdin.take().unwrap().write_all(map.text.as_bytes()).unwrap();
            let out = child.wait_with_output().unwrap();
            // Not the exit status: xkbcli 1.6 gives 1 for a good layout. A bad one prints nothing.
            let made = String::from_utf8_lossy(&out.stdout);
            let why = String::from_utf8_lossy(&out.stderr);
            assert!(made.contains("ntilde") && made.contains("1F600"), "{why}\n{}", map.text);
        }
    }
}
