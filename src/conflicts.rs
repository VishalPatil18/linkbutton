//! Shortcut conflict detection: duplicates, Google Chrome, and macOS system shortcuts.

use crate::config::Snippet;
use crate::shortcut::{Modifiers, Shortcut, key_code_from_name};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Informational: nothing breaks.
    Info,
    /// Allowed, but another app's shortcut stops working while LinkButton runs.
    Warning,
    /// Cannot be saved.
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub severity: Severity,
    pub message: String,
}

/// Where a known shortcut comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Chrome,
    System,
}

const C: u8 = Modifiers::CMD.bits();
const S: u8 = Modifiers::SHIFT.bits();
const O: u8 = Modifiers::OPT.bits();
const T: u8 = Modifiers::CTRL.bits();
const F: u8 = Modifiers::FN.bits();

/// (modifier bits, key name, action, source). Standard Chrome on macOS shortcuts
/// plus the macOS system shortcuts that matter while typing.
const KNOWN: &[(u8, &str, &str, Source)] = &[
    // Chrome: tabs and windows
    (C, "N", "Open a new window", Source::Chrome),
    (C | S, "N", "Open a new Incognito window", Source::Chrome),
    (C, "T", "Open a new tab", Source::Chrome),
    (C | S, "T", "Reopen the last closed tab", Source::Chrome),
    (C, "W", "Close the current tab", Source::Chrome),
    (C | S, "W", "Close the current window", Source::Chrome),
    (C, "1", "Jump to tab 1", Source::Chrome),
    (C, "2", "Jump to tab 2", Source::Chrome),
    (C, "3", "Jump to tab 3", Source::Chrome),
    (C, "4", "Jump to tab 4", Source::Chrome),
    (C, "5", "Jump to tab 5", Source::Chrome),
    (C, "6", "Jump to tab 6", Source::Chrome),
    (C, "7", "Jump to tab 7", Source::Chrome),
    (C, "8", "Jump to tab 8", Source::Chrome),
    (C, "9", "Jump to the last tab", Source::Chrome),
    (C | O, "Right", "Next tab", Source::Chrome),
    (C | O, "Left", "Previous tab", Source::Chrome),
    (C | S, "A", "Search tabs", Source::Chrome),
    (C, "[", "Go back", Source::Chrome),
    (C, "]", "Go forward", Source::Chrome),
    (C | T, "F", "Toggle full screen", Source::Chrome),
    // Chrome: page
    (C, "L", "Focus the address bar", Source::Chrome),
    (C, "D", "Bookmark this page", Source::Chrome),
    (C | S, "D", "Bookmark all tabs", Source::Chrome),
    (C | S, "B", "Show/hide the bookmarks bar", Source::Chrome),
    (C | O, "B", "Open the Bookmark Manager", Source::Chrome),
    (C, "F", "Find in page", Source::Chrome),
    (C, "G", "Find next", Source::Chrome),
    (C | S, "G", "Find previous", Source::Chrome),
    (C, "E", "Use selection for Find", Source::Chrome),
    (C, "P", "Print", Source::Chrome),
    (C, "S", "Save page", Source::Chrome),
    (C, "O", "Open a file", Source::Chrome),
    (C, "R", "Reload the page", Source::Chrome),
    (C | S, "R", "Reload, ignoring cache", Source::Chrome),
    (C, "Y", "Open History", Source::Chrome),
    (C | S, "J", "Open Downloads", Source::Chrome),
    (C, ",", "Open Settings", Source::Chrome),
    (C | S, "Delete", "Clear browsing data", Source::Chrome),
    (C, "=", "Zoom in", Source::Chrome),
    (C, "-", "Zoom out", Source::Chrome),
    (C, "0", "Reset zoom", Source::Chrome),
    (C | O, "I", "Open Developer Tools", Source::Chrome),
    (C | O, "J", "Open the JavaScript console", Source::Chrome),
    (C | O, "C", "Inspect element", Source::Chrome),
    (C | O, "U", "View page source", Source::Chrome),
    // Editing (Chrome and every other app)
    (C, "C", "Copy", Source::Chrome),
    (C, "V", "Paste", Source::Chrome),
    (C | S | O, "V", "Paste and match style", Source::Chrome),
    (C, "X", "Cut", Source::Chrome),
    (C, "Z", "Undo", Source::Chrome),
    (C | S, "Z", "Redo", Source::Chrome),
    (C, "A", "Select all", Source::Chrome),
    // macOS system
    (C, "Q", "Quit the app", Source::System),
    (C, "H", "Hide the app", Source::System),
    (C | O, "H", "Hide other apps", Source::System),
    (C, "M", "Minimize the window", Source::System),
    (C, "Tab", "Switch apps", Source::System),
    (C, "`", "Switch windows", Source::System),
    (C, "Space", "Spotlight", Source::System),
    (C | T, "Q", "Lock screen", Source::System),
    (C | S, "3", "Screenshot", Source::System),
    (C | S, "4", "Screenshot selection", Source::System),
    (C | S, "5", "Screenshot toolbar", Source::System),
    (C | T, "Space", "Emoji & Symbols", Source::System),
    (T, "Space", "Switch input source", Source::System),
    // macOS Globe (fn) shortcuts
    (F, "E", "Emoji & Symbols", Source::System),
    (F, "F", "Full screen", Source::System),
    (F, "A", "Show the Dock", Source::System),
    (F, "C", "Control Center", Source::System),
    (F, "N", "Notification Center", Source::System),
    (F, "Q", "Quick Note", Source::System),
    (F, "H", "Show desktop", Source::System),
    (F, "M", "Focus the menu bar", Source::System),
    (F, "D", "Dictation", Source::System),
];

fn known_matches(mods: Modifiers, key_code: u16) -> impl Iterator<Item = (&'static str, Source)> {
    KNOWN.iter().filter_map(move |(bits, key, action, source)| {
        (key_code_from_name(key) == Some(key_code) && *bits == mods.bits()).then_some((*action, *source))
    })
}

/// Checks `shortcut` for the snippet `own_id` against every other snippet and the
/// known shortcut tables. Results are sorted with the most severe first.
pub fn check(shortcut: &Shortcut, own_id: &str, snippets: &[Snippet]) -> Vec<Conflict> {
    let mut out = Vec::new();
    let pretty = shortcut.display();

    for other in snippets.iter().filter(|s| s.id != own_id) {
        if other.shortcut.as_ref() == Some(shortcut) {
            out.push(Conflict {
                severity: Severity::Error,
                message: format!("{pretty} is already used by “{}”.", other.label),
            });
        }
    }

    // Exact match: LinkButton swallows it, so the app's action stops working.
    for (action, source) in known_matches(shortcut.mods, shortcut.key_code) {
        let who = match source {
            Source::Chrome => "Chrome",
            Source::System => "macOS",
        };
        out.push(Conflict {
            severity: Severity::Warning,
            message: format!("{pretty} is {who}’s “{action}”. It won’t work while LinkButton runs."),
        });
    }

    // Match except for fn: safe, because matching is exact, but worth knowing.
    if shortcut.mods.contains(Modifiers::FN) {
        let plain = shortcut.mods.without(Modifiers::FN);
        let plain_pretty = Shortcut {
            key_code: shortcut.key_code,
            mods: plain,
        }
        .display();
        for (action, source) in known_matches(plain, shortcut.key_code) {
            if source == Source::Chrome {
                out.push(Conflict {
                    severity: Severity::Info,
                    message: format!(
                        "Chrome uses {plain_pretty} for “{action}”. Your shortcut adds fn, so {plain_pretty} still works."
                    ),
                });
            }
        }
    }

    out.sort_by_key(|c| std::cmp::Reverse(c.severity));
    out
}

/// Highest severity in `conflicts`, if any.
pub fn worst(conflicts: &[Conflict]) -> Option<Severity> {
    conflicts.iter().map(|c| c.severity).max()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn sc(s: &str) -> Shortcut {
        s.parse().unwrap()
    }

    #[test]
    fn table_keys_all_resolve() {
        for (_, key, action, _) in KNOWN {
            assert!(
                key_code_from_name(key).is_some(),
                "unknown key {key} for {action}"
            );
        }
    }

    #[test]
    fn exact_chrome_match_is_a_warning() {
        let c = check(&sc("cmd+L"), "x", &[]);
        assert_eq!(worst(&c), Some(Severity::Warning));
        assert!(c[0].message.contains("Focus the address bar"));
    }

    #[test]
    fn fn_variant_of_chrome_shortcut_is_info() {
        let c = check(&sc("fn+cmd+L"), "x", &[]);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].severity, Severity::Info);
        assert!(c[0].message.contains("still works"));
    }

    #[test]
    fn duplicate_is_an_error_but_not_against_itself() {
        let cfg = Config::default();
        let c = check(&sc("fn+cmd+L"), "portfolio", &cfg.snippets);
        assert_eq!(worst(&c), Some(Severity::Error));
        assert_eq!(c[0].severity, Severity::Error);
        let c = check(&sc("fn+cmd+L"), "linkedin", &cfg.snippets);
        assert_eq!(worst(&c), Some(Severity::Info));
    }

    #[test]
    fn globe_shortcut_is_warned() {
        let c = check(&sc("fn+E"), "x", &[]);
        assert_eq!(worst(&c), Some(Severity::Warning));
    }

    #[test]
    fn unused_combo_is_clean() {
        assert!(check(&sc("ctrl+opt+cmd+K"), "x", &[]).is_empty());
    }
}
