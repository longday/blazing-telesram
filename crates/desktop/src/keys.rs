//! The keystrokes that differ between platforms, as pure tables (design D5): macOS binds the
//! Cmd forms (and the Ctrl duplicates it always had), Linux and Windows bind the Ctrl forms.
//! `cmd` is the Windows key off macOS, so no table but the macOS one may contain it. Keystrokes
//! that are the same everywhere (Escape, the arrows, `secondary-c`/`secondary-a` of the text
//! selection) stay at their binding sites.

use gpui::{Action, KeyBinding};

/// A platform family: what decides the modifier of the shortcuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Mac,
    Linux,
    Windows,
}

/// The family this binary runs on.
pub const CURRENT: Family = if cfg!(target_os = "macos") {
    Family::Mac
} else if cfg!(windows) {
    Family::Windows
} else {
    Family::Linux
};

/// A shortcut whose keystrokes depend on the platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    Search,
    ToggleLog,
    Quit,
    SelectAll,
    Paste,
    Copy,
    Cut,
    Home,
    End,
    ShowCharacterPalette,
}

#[cfg(test)]
impl Shortcut {
    pub const ALL: [Shortcut; 10] = [
        Shortcut::Search,
        Shortcut::ToggleLog,
        Shortcut::Quit,
        Shortcut::SelectAll,
        Shortcut::Paste,
        Shortcut::Copy,
        Shortcut::Cut,
        Shortcut::Home,
        Shortcut::End,
        Shortcut::ShowCharacterPalette,
    ];
}

/// The keystrokes bound to `shortcut` on `family`, in binding order; empty when the platform
/// has none (Quit on Windows: the close button and Alt+F4 are the convention; the character
/// palette is macOS only).
pub fn keystrokes(family: Family, shortcut: Shortcut) -> &'static [&'static str] {
    use Family::*;
    use Shortcut::*;
    match (family, shortcut) {
        (Mac, Search) => &["cmd-f", "ctrl-f"],
        (Mac, ToggleLog) => &["cmd-shift-l"],
        (Mac, Quit) => &["cmd-q"],
        (Mac, SelectAll) => &["cmd-a", "ctrl-a"],
        (Mac, Paste) => &["cmd-v", "ctrl-v"],
        (Mac, Copy) => &["cmd-c", "ctrl-c"],
        (Mac, Cut) => &["cmd-x", "ctrl-x"],
        (Mac, Home) => &["home", "cmd-left"],
        (Mac, End) => &["end", "cmd-right"],
        (Mac, ShowCharacterPalette) => &["ctrl-cmd-space"],

        (Linux | Windows, Search) => &["ctrl-f"],
        (Linux | Windows, ToggleLog) => &["ctrl-shift-l"],
        (Linux, Quit) => &["ctrl-q"],
        (Windows, Quit) => &[],
        (Linux | Windows, SelectAll) => &["ctrl-a"],
        (Linux | Windows, Paste) => &["ctrl-v"],
        (Linux | Windows, Copy) => &["ctrl-c"],
        (Linux | Windows, Cut) => &["ctrl-x"],
        (Linux | Windows, Home) => &["home"],
        (Linux | Windows, End) => &["end"],
        (Linux | Windows, ShowCharacterPalette) => &[],
    }
}

/// The bindings of `shortcut` for the platform this runs on, all to `action` in `context`.
pub fn bindings<A: Action + Clone>(
    shortcut: Shortcut,
    action: A,
    context: Option<&str>,
) -> Vec<KeyBinding> {
    keystrokes(CURRENT, shortcut)
        .iter()
        .map(|keystroke| KeyBinding::new(keystroke, action.clone(), context))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `main.rs` and `input.rs` bound on macOS before the tables existed, flattened.
    #[test]
    fn the_macos_table_is_the_old_binding_list() {
        let flat: Vec<&str> = Shortcut::ALL
            .iter()
            .flat_map(|s| keystrokes(Family::Mac, *s).iter().copied())
            .collect();
        let mut old = vec![
            "cmd-f",
            "ctrl-f",
            "cmd-shift-l",
            "cmd-q",
            "cmd-a",
            "cmd-v",
            "cmd-c",
            "cmd-x",
            "ctrl-a",
            "ctrl-v",
            "ctrl-c",
            "ctrl-x",
            "home",
            "end",
            "cmd-left",
            "cmd-right",
            "ctrl-cmd-space",
        ];
        let mut flat_sorted = flat.clone();
        flat_sorted.sort_unstable();
        old.sort_unstable();
        assert_eq!(flat_sorted, old);
        assert_eq!(
            keystrokes(Family::Mac, Shortcut::Search),
            ["cmd-f", "ctrl-f"]
        );
        assert_eq!(keystrokes(Family::Mac, Shortcut::Quit), ["cmd-q"]);
    }

    #[test]
    fn linux_and_windows_have_the_ctrl_form_of_every_cmd_form() {
        for family in [Family::Linux, Family::Windows] {
            for shortcut in [
                Shortcut::Search,
                Shortcut::ToggleLog,
                Shortcut::SelectAll,
                Shortcut::Paste,
                Shortcut::Copy,
                Shortcut::Cut,
            ] {
                let table = keystrokes(family, shortcut);
                for cmd in keystrokes(Family::Mac, shortcut)
                    .iter()
                    .filter(|k| k.starts_with("cmd-"))
                {
                    let ctrl = cmd.replacen("cmd-", "ctrl-", 1);
                    assert!(
                        table.contains(&ctrl.as_str()),
                        "{family:?} {shortcut:?} {cmd}"
                    );
                }
            }
        }
        // The line start and end keep their plain keys; Cmd+Left/Right has no Ctrl form (that
        // is the word move).
        for family in [Family::Linux, Family::Windows] {
            assert_eq!(keystrokes(family, Shortcut::Home), ["home"]);
            assert_eq!(keystrokes(family, Shortcut::End), ["end"]);
        }
    }

    #[test]
    fn no_binding_off_macos_uses_cmd_or_the_windows_key() {
        for family in [Family::Linux, Family::Windows] {
            for shortcut in Shortcut::ALL {
                for keystroke in keystrokes(family, shortcut) {
                    for word in keystroke.split('-') {
                        assert!(
                            !["cmd", "super", "win", "meta"].contains(&word),
                            "{family:?} {shortcut:?} {keystroke}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn quit_is_ctrl_q_on_linux_only_and_the_palette_is_macos_only() {
        assert_eq!(keystrokes(Family::Linux, Shortcut::Quit), ["ctrl-q"]);
        assert!(keystrokes(Family::Windows, Shortcut::Quit).is_empty());
        assert_eq!(keystrokes(Family::Mac, Shortcut::Quit), ["cmd-q"]);
        for family in [Family::Linux, Family::Windows] {
            assert!(keystrokes(family, Shortcut::ShowCharacterPalette).is_empty());
        }
        assert_eq!(
            keystrokes(Family::Mac, Shortcut::ShowCharacterPalette),
            ["ctrl-cmd-space"]
        );
    }

    #[test]
    fn every_keystroke_parses_and_no_table_binds_one_keystroke_twice() {
        for family in [Family::Mac, Family::Linux, Family::Windows] {
            let mut seen = std::collections::HashSet::new();
            for shortcut in Shortcut::ALL {
                for keystroke in keystrokes(family, shortcut) {
                    assert!(
                        gpui::Keystroke::parse(keystroke).is_ok(),
                        "{family:?} {keystroke}"
                    );
                    assert!(seen.insert(*keystroke), "{family:?} {keystroke} twice");
                }
            }
        }
    }

    #[test]
    fn the_current_family_matches_the_target() {
        assert_eq!(CURRENT == Family::Mac, cfg!(target_os = "macos"));
        assert_eq!(CURRENT == Family::Windows, cfg!(windows));
    }
}
