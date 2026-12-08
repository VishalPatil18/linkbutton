//! Keyboard shortcut model: a hardware virtual keycode plus an exact modifier set.
//!
//! Serialized as a human-readable string such as `"fn+cmd+L"`.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Modifier bitset. Matching against events is exact.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Modifiers(u8);

impl Modifiers {
    pub const NONE: Self = Self(0);
    pub const FN: Self = Self(1 << 0);
    pub const CTRL: Self = Self(1 << 1);
    pub const OPT: Self = Self(1 << 2);
    pub const SHIFT: Self = Self(1 << 3);
    pub const CMD: Self = Self(1 << 4);

    /// Canonical order used for display and serialization.
    const ORDER: [(Self, &'static str, &'static str); 5] = [
        (Self::FN, "fn", "fn"),
        (Self::CTRL, "ctrl", "⌃"),
        (Self::OPT, "opt", "⌥"),
        (Self::SHIFT, "shift", "⇧"),
        (Self::CMD, "cmd", "⌘"),
    ];

    pub const fn bits(self) -> u8 {
        self.0
    }

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[must_use]
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

impl std::ops::BitOr for Modifiers {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        self.union(rhs)
    }
}

/// A key plus modifiers. `key_code` is a macOS virtual keycode (`kVK_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shortcut {
    pub key_code: u16,
    pub mods: Modifiers,
}

impl Shortcut {
    pub fn new(key_code: u16, mods: Modifiers) -> Self {
        Self { key_code, mods }.normalized()
    }

    /// Keys like arrows and F-keys always report `fn` from hardware, so `fn` is
    /// dropped for them to keep matching predictable.
    #[must_use]
    pub fn normalized(self) -> Self {
        if implies_fn(self.key_code) {
            Self {
                key_code: self.key_code,
                mods: self.mods.without(Modifiers::FN),
            }
        } else {
            self
        }
    }

    /// A shortcut needs a non-modifier key and at least one modifier.
    /// F-keys are the exception and may stand alone.
    pub fn is_valid(&self) -> bool {
        if is_modifier_key(self.key_code) || key_name(self.key_code).is_none() {
            return false;
        }
        !self.mods.is_empty() || is_function_key(self.key_code)
    }

    /// Display form, e.g. `fn ⌘ L`.
    pub fn display(&self) -> String {
        let mut parts: Vec<&str> = Modifiers::ORDER
            .iter()
            .filter(|(m, _, _)| self.mods.contains(*m))
            .map(|(_, _, sym)| *sym)
            .collect();
        let key = key_symbol(self.key_code);
        parts.push(key);
        parts.join(" ")
    }
}

impl fmt::Display for Shortcut {
    /// Serialized form, e.g. `fn+cmd+L`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (m, name, _) in Modifiers::ORDER {
            if self.mods.contains(m) {
                write!(f, "{name}+")?;
            }
        }
        f.write_str(key_name(self.key_code).unwrap_or("?"))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ParseShortcutError(pub String);

impl fmt::Display for ParseShortcutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid shortcut: {}", self.0)
    }
}

impl std::error::Error for ParseShortcutError {}

impl FromStr for Shortcut {
    type Err = ParseShortcutError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = || ParseShortcutError(s.to_string());
        let parts: Vec<&str> = s.split('+').map(str::trim).collect();
        let (key, mod_parts) = parts.split_last().ok_or_else(err)?;
        let mut mods = Modifiers::NONE;
        for part in mod_parts {
            let m = match part.to_ascii_lowercase().as_str() {
                "fn" | "globe" => Modifiers::FN,
                "ctrl" | "control" | "⌃" => Modifiers::CTRL,
                "opt" | "option" | "alt" | "⌥" => Modifiers::OPT,
                "shift" | "⇧" => Modifiers::SHIFT,
                "cmd" | "command" | "⌘" => Modifiers::CMD,
                _ => return Err(err()),
            };
            mods.insert(m);
        }
        let key_code = key_code_from_name(key).ok_or_else(err)?;
        let shortcut = Shortcut::new(key_code, mods);
        if shortcut.is_valid() {
            Ok(shortcut)
        } else {
            Err(err())
        }
    }
}

impl Serialize for Shortcut {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Shortcut {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// macOS virtual keycodes (`Carbon/HIToolbox/Events.h`): (code, name, display symbol).
const KEYS: &[(u16, &str, &str)] = &[
    (0x00, "A", "A"),
    (0x01, "S", "S"),
    (0x02, "D", "D"),
    (0x03, "F", "F"),
    (0x04, "H", "H"),
    (0x05, "G", "G"),
    (0x06, "Z", "Z"),
    (0x07, "X", "X"),
    (0x08, "C", "C"),
    (0x09, "V", "V"),
    (0x0B, "B", "B"),
    (0x0C, "Q", "Q"),
    (0x0D, "W", "W"),
    (0x0E, "E", "E"),
    (0x0F, "R", "R"),
    (0x10, "Y", "Y"),
    (0x11, "T", "T"),
    (0x12, "1", "1"),
    (0x13, "2", "2"),
    (0x14, "3", "3"),
    (0x15, "4", "4"),
    (0x16, "6", "6"),
    (0x17, "5", "5"),
    (0x18, "=", "="),
    (0x19, "9", "9"),
    (0x1A, "7", "7"),
    (0x1B, "-", "-"),
    (0x1C, "8", "8"),
    (0x1D, "0", "0"),
    (0x1E, "]", "]"),
    (0x1F, "O", "O"),
    (0x20, "U", "U"),
    (0x21, "[", "["),
    (0x22, "I", "I"),
    (0x23, "P", "P"),
    (0x24, "Return", "↩"),
    (0x25, "L", "L"),
    (0x26, "J", "J"),
    (0x27, "'", "'"),
    (0x28, "K", "K"),
    (0x29, ";", ";"),
    (0x2A, "\\", "\\"),
    (0x2B, ",", ","),
    (0x2C, "/", "/"),
    (0x2D, "N", "N"),
    (0x2E, "M", "M"),
    (0x2F, ".", "."),
    (0x30, "Tab", "⇥"),
    (0x31, "Space", "Space"),
    (0x32, "`", "`"),
    (0x33, "Delete", "⌫"),
    (0x35, "Escape", "⎋"),
    (0x40, "F17", "F17"),
    (0x4F, "F18", "F18"),
    (0x50, "F19", "F19"),
    (0x5A, "F20", "F20"),
    (0x60, "F5", "F5"),
    (0x61, "F6", "F6"),
    (0x62, "F7", "F7"),
    (0x63, "F3", "F3"),
    (0x64, "F8", "F8"),
    (0x65, "F9", "F9"),
    (0x67, "F11", "F11"),
    (0x69, "F13", "F13"),
    (0x6A, "F16", "F16"),
    (0x6B, "F14", "F14"),
    (0x6D, "F10", "F10"),
    (0x6F, "F12", "F12"),
    (0x71, "F15", "F15"),
    (0x72, "Help", "Help"),
    (0x73, "Home", "↖"),
    (0x74, "PageUp", "⇞"),
    (0x75, "ForwardDelete", "⌦"),
    (0x76, "F4", "F4"),
    (0x77, "End", "↘"),
    (0x78, "F2", "F2"),
    (0x79, "PageDown", "⇟"),
    (0x7A, "F1", "F1"),
    (0x7B, "Left", "←"),
    (0x7C, "Right", "→"),
    (0x7D, "Down", "↓"),
    (0x7E, "Up", "↑"),
];

pub const KEY_ESCAPE: u16 = 0x35;

pub fn key_name(code: u16) -> Option<&'static str> {
    KEYS.iter().find(|(c, _, _)| *c == code).map(|(_, n, _)| *n)
}

fn key_symbol(code: u16) -> &'static str {
    KEYS.iter()
        .find(|(c, _, _)| *c == code)
        .map(|(_, _, s)| *s)
        .unwrap_or("?")
}

pub fn key_code_from_name(name: &str) -> Option<u16> {
    KEYS.iter()
        .find(|(_, n, _)| n.eq_ignore_ascii_case(name))
        .map(|(c, _, _)| *c)
}

/// Keycodes of the modifier keys themselves (never a shortcut's main key).
pub fn is_modifier_key(code: u16) -> bool {
    (0x36..=0x3F).contains(&code)
}

fn is_function_key(code: u16) -> bool {
    key_name(code).is_some_and(|n| n.starts_with('F') && n.len() > 1 && n[1..].parse::<u8>().is_ok())
}

/// Keys whose hardware events always carry the `fn` flag.
pub fn implies_fn(code: u16) -> bool {
    is_function_key(code) || matches!(code, 0x72..=0x7E)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_format_round_trip() {
        for s in [
            "fn+cmd+L",
            "ctrl+opt+shift+cmd+P",
            "cmd+=",
            "opt+Space",
            "F5",
            "cmd+Up",
        ] {
            let sc: Shortcut = s.parse().unwrap();
            assert_eq!(sc.to_string(), s, "round trip of {s}");
        }
    }

    #[test]
    fn parse_is_case_and_alias_tolerant() {
        let a: Shortcut = "Command+FN+l".parse().unwrap();
        let b: Shortcut = "fn+cmd+L".parse().unwrap();
        assert_eq!(a, b);
        assert_eq!(a.key_code, 0x25);
        assert_eq!(a.mods, Modifiers::FN | Modifiers::CMD);
    }

    #[test]
    fn display_uses_symbols_in_canonical_order() {
        let sc: Shortcut = "cmd+shift+fn+G".parse().unwrap();
        assert_eq!(sc.display(), "fn ⇧ ⌘ G");
    }

    #[test]
    fn rejects_invalid() {
        assert!("L".parse::<Shortcut>().is_err(), "needs a modifier");
        assert!("cmd+".parse::<Shortcut>().is_err());
        assert!("hyper+L".parse::<Shortcut>().is_err());
        assert!("cmd+NoSuchKey".parse::<Shortcut>().is_err());
        assert!(
            !Shortcut {
                key_code: 0x37,
                mods: Modifiers::CMD
            }
            .is_valid()
        );
    }

    #[test]
    fn fn_is_dropped_for_keys_that_imply_it() {
        let sc = Shortcut::new(0x7E, Modifiers::FN | Modifiers::CMD);
        assert_eq!(sc.mods, Modifiers::CMD);
        let sc = Shortcut::new(0x25, Modifiers::FN | Modifiers::CMD);
        assert_eq!(sc.mods, Modifiers::FN | Modifiers::CMD);
    }

    #[test]
    fn serde_as_string() {
        let sc: Shortcut = "fn+cmd+M".parse().unwrap();
        let json = serde_json::to_string(&sc).unwrap();
        assert_eq!(json, "\"fn+cmd+M\"");
        let back: Shortcut = serde_json::from_str(&json).unwrap();
        assert_eq!(back, sc);
    }
}
