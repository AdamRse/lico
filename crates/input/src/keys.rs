//! Keyboard key names (as written in `config.toml`) and modifiers, plus the conversion from
//! Slint key-event text. Main types: `Key`, `Modifiers`, `Shortcut`.
//! The Slint codes are plain Unicode values from Slint's `Key` namespace: no UI dependency.

use std::fmt;

/// A keyboard key lico can bind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Return,
    Space,
    Escape,
    Backspace,
    Tab,
    PageUp,
    PageDown,
    Home,
    End,
    Delete,
    Insert,
    /// F1 to F12.
    F(u8),
    /// Letter (stored uppercase) or digit.
    Char(char),
}

/// Named keys and their config names (first name is canonical) and Slint codes.
const NAMED: [(Key, &[&str], char); 15] = [
    (Key::Up, &["Up"], '\u{F700}'),
    (Key::Down, &["Down"], '\u{F701}'),
    (Key::Left, &["Left"], '\u{F702}'),
    (Key::Right, &["Right"], '\u{F703}'),
    (Key::Return, &["Return", "Enter"], '\u{000a}'),
    (Key::Space, &["Space"], ' '),
    (Key::Escape, &["Escape", "Esc"], '\u{001b}'),
    (Key::Backspace, &["Backspace"], '\u{0008}'),
    (Key::Tab, &["Tab"], '\u{0009}'),
    (Key::PageUp, &["PageUp"], '\u{F72C}'),
    (Key::PageDown, &["PageDown"], '\u{F72D}'),
    (Key::Home, &["Home"], '\u{F729}'),
    (Key::End, &["End"], '\u{F72B}'),
    (Key::Delete, &["Delete"], '\u{007f}'),
    (Key::Insert, &["Insert"], '\u{F727}'),
];
/// Slint code of F1; F2..F12 follow.
const SLINT_F1: u32 = 0xF704;

impl Key {
    /// Parses a config name (case-insensitive): `Up`, `Return`, `F5`, `A`, `7`...
    pub fn parse(name: &str) -> Option<Self> {
        let name = name.trim();
        if let Some((key, _, _)) = NAMED
            .iter()
            .find(|(_, names, _)| names.iter().any(|n| n.eq_ignore_ascii_case(name)))
        {
            return Some(*key);
        }
        if let Some(n) = name
            .strip_prefix(['F', 'f'])
            .and_then(|n| n.parse::<u8>().ok())
        {
            return (1..=12).contains(&n).then_some(Self::F(n));
        }
        let mut chars = name.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) if c.is_ascii_alphanumeric() => {
                Some(Self::Char(c.to_ascii_uppercase()))
            }
            _ => None,
        }
    }

    /// Converts the `text` of a Slint `KeyEvent`. Returns `None` for keys lico doesn't bind.
    pub fn from_slint_text(text: &str) -> Option<Self> {
        let mut chars = text.chars();
        let c = chars.next()?;
        if chars.next().is_some() {
            return None;
        }
        if let Some((key, _, _)) = NAMED.iter().find(|(_, _, code)| *code == c) {
            return Some(*key);
        }
        let code = u32::from(c);
        if (SLINT_F1..SLINT_F1 + 12).contains(&code) {
            // Proven in range 1..=12 by the check above.
            return u8::try_from(code - SLINT_F1 + 1).ok().map(Self::F);
        }
        c.is_ascii_alphanumeric()
            .then(|| Self::Char(c.to_ascii_uppercase()))
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::F(n) => write!(f, "F{n}"),
            Self::Char(c) => write!(f, "{c}"),
            named => {
                let name = NAMED
                    .iter()
                    .find(|(k, _, _)| k == named)
                    .map_or("?", |(_, names, _)| names[0]);
                f.write_str(name)
            }
        }
    }
}

/// Modifier keys held during a key press.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Super / Windows key.
    pub meta: bool,
}

impl Modifiers {
    /// True when a modifier that changes meaning (Ctrl, Alt, Super) is held. Shift is ignored
    /// so that navigation keys still work with Shift down.
    pub fn any_command(self) -> bool {
        self.ctrl || self.alt || self.meta
    }
}

/// A key with exact modifiers, e.g. `Ctrl+Alt+Escape`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    pub modifiers: Modifiers,
    pub key: Key,
}

impl Shortcut {
    /// Parses `Mod+Mod+Key` (modifiers `Ctrl`, `Alt`, `Shift`, `Super`).
    pub fn parse(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let (key, mods) = parts.split_last()?;
        let mut modifiers = Modifiers::default();
        for m in mods {
            let flag = match m.to_ascii_lowercase().as_str() {
                "ctrl" => &mut modifiers.ctrl,
                "alt" => &mut modifiers.alt,
                "shift" => &mut modifiers.shift,
                "super" => &mut modifiers.meta,
                _ => return None,
            };
            *flag = true;
        }
        Some(Self {
            modifiers,
            key: Key::parse(key)?,
        })
    }

    /// True when this exact combination is pressed.
    pub fn matches(&self, key: Key, modifiers: Modifiers) -> bool {
        self.key == key && self.modifiers == modifiers
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_config_names() {
        assert_eq!(Key::parse("Up"), Some(Key::Up));
        assert_eq!(Key::parse("enter"), Some(Key::Return));
        assert_eq!(Key::parse("ESC"), Some(Key::Escape));
        assert_eq!(Key::parse("f12"), Some(Key::F(12)));
        assert_eq!(Key::parse("o"), Some(Key::Char('O')));
        assert_eq!(Key::parse("7"), Some(Key::Char('7')));
        for bad in ["F13", "F0", "", "Hyper", "é", "AB"] {
            assert_eq!(Key::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn converts_slint_key_text() {
        assert_eq!(Key::from_slint_text("\u{F700}"), Some(Key::Up));
        assert_eq!(Key::from_slint_text("\n"), Some(Key::Return));
        assert_eq!(Key::from_slint_text("\u{1b}"), Some(Key::Escape));
        assert_eq!(Key::from_slint_text("\u{F70F}"), Some(Key::F(12)));
        assert_eq!(Key::from_slint_text("f"), Some(Key::Char('F')));
        assert_eq!(Key::from_slint_text("\u{0011}"), None); // Control alone
        assert_eq!(Key::from_slint_text("ab"), None);
        assert_eq!(Key::from_slint_text(""), None);
    }

    #[test]
    fn display_uses_canonical_names() {
        assert_eq!(Key::Return.to_string(), "Return");
        assert_eq!(Key::F(3).to_string(), "F3");
        assert_eq!(Key::Char('Q').to_string(), "Q");
    }

    #[test]
    fn shortcut_matching_is_exact() {
        let exit = Shortcut::parse("Ctrl+Alt+Escape").unwrap();
        let ctrl_alt = Modifiers {
            ctrl: true,
            alt: true,
            ..Modifiers::default()
        };
        assert!(exit.matches(Key::Escape, ctrl_alt));
        assert!(!exit.matches(Key::Escape, Modifiers::default()));
        assert!(!exit.matches(
            Key::Escape,
            Modifiers {
                shift: true,
                ..ctrl_alt
            }
        ));
        assert_eq!(Shortcut::parse("Super + Q").unwrap().key, Key::Char('Q'));
        assert_eq!(Shortcut::parse("Hyper+Q"), None);
    }
}
