//! Key names. The app sends X11 keysym names ("Return", "Control_L") or a single character.

const NAMED: &[(&str, u32)] = &[
    ("space", 0x20),
    ("Return", 0xFF0D),
    ("BackSpace", 0xFF08),
    ("Tab", 0xFF09),
    ("Escape", 0xFF1B),
    ("Delete", 0xFFFF),
    ("Insert", 0xFF63),
    ("Home", 0xFF50),
    ("End", 0xFF57),
    ("Page_Up", 0xFF55),
    ("Page_Down", 0xFF56),
    ("Left", 0xFF51),
    ("Up", 0xFF52),
    ("Right", 0xFF53),
    ("Down", 0xFF54),
    ("Shift_L", 0xFFE1),
    ("Control_L", 0xFFE3),
    ("Alt_L", 0xFFE9),
    ("Super_L", 0xFFEB),
    ("Caps_Lock", 0xFFE5),
    ("Print", 0xFF61),
    ("Menu", 0xFF67),
    ("XF86AudioLowerVolume", 0x1008_FF11),
    ("XF86AudioMute", 0x1008_FF12),
    ("XF86AudioRaiseVolume", 0x1008_FF13),
    ("XF86AudioPlay", 0x1008_FF14),
    ("XF86AudioPrev", 0x1008_FF16),
    ("XF86AudioNext", 0x1008_FF17),
];

pub fn keysym_for_name(name: &str) -> Option<u32> {
    if let Some((_, ks)) = NAMED.iter().find(|(n, _)| *n == name) {
        return Some(*ks);
    }
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok())
        && (1..=12).contains(&n)
    {
        return Some(0xFFBE + n - 1);
    }
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Some(keysym_for_char(c)),
        _ => None,
    }
}

pub fn keysym_for_char(c: char) -> u32 {
    match (c, c as u32) {
        ('\n' | '\r', _) => 0xFF0D,
        ('\t', _) => 0xFF09,
        (_, cp @ 0x20..=0xFF) => cp,
        (_, cp) => 0x0100_0000 | cp,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_characters() {
        assert_eq!(keysym_for_name("Return"), Some(0xFF0D));
        assert_eq!(keysym_for_name("F1"), Some(0xFFBE));
        assert_eq!(keysym_for_name("F12"), Some(0xFFC9));
        assert_eq!(keysym_for_name("F13"), None);
        assert_eq!(keysym_for_name("F"), Some(0x46));
        assert_eq!(keysym_for_name("ñ"), Some(0xF1));
        assert_eq!(keysym_for_name("€"), Some(0x0100_20AC));
        assert_eq!(keysym_for_name("No_Such_Key"), None);
        assert_eq!(keysym_for_char('😀'), 0x0101_F600);
        assert_eq!(keysym_for_char('\n'), 0xFF0D);
    }
}
