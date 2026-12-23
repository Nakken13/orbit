//! User preferences and configurable shortcuts.

use std::collections::BTreeMap;

use eframe::egui::{Key, Modifiers};
use serde::{Deserialize, Serialize};

use crate::model::Kind;

pub const VERSION: u32 = 1;

macro_rules! actions {
    ($($name:ident $label:literal $default:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Action { $($name),* }
        impl Action {
            pub const ALL: &[Self] = &[$(Self::$name),*];
            pub fn label(self) -> &'static str { match self { $(Self::$name => $label),* } }
            pub fn default_shortcut(self) -> &'static str { match self { $(Self::$name => $default),* } }
        }
    };
}

actions! {
    NewTerminal "New terminal" "Ctrl+Shift+N",
    Palette "Command palette" "Ctrl+Shift+K",
    NextAttention "Next session needing attention" "Ctrl+Shift+J",
    Queue "Attention queue" "Ctrl+Shift+U",
    SearchSessions "Search sessions" "Ctrl+Shift+F",
    FindInTerminal "Find in terminal" "Ctrl+Shift+H",
    Back "Return to previous view" "Ctrl+Shift+B",
    FitAll "Fit all" "Ctrl+0",
    FocusTerminal "Focus selected terminal" "Ctrl+Shift+Enter",
    ZoomIn "Zoom in" "Ctrl+Shift+ArrowUp",
    ZoomOut "Zoom out" "Ctrl+Shift+ArrowDown",
    Group "Group selection" "Ctrl+Shift+G",
    Arrange "Arrange selection" "Ctrl+Shift+A",
    Duplicate "Duplicate terminal" "Ctrl+Shift+D",
    CloseTerminal "Close terminal" "Ctrl+Shift+W",
    Copy "Copy" "Ctrl+Shift+C",
    Paste "Paste" "Ctrl+Shift+V",
    Minimap "Toggle minimap" "Ctrl+Shift+M",
    Settings "Settings" "Ctrl+Shift+Comma",
    Undo "Undo layout change" "Ctrl+Z",
    Redo "Redo layout change" "Ctrl+Y",
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub modifiers: Modifiers,
    pub key: Key,
}

impl Shortcut {
    pub fn parse(s: &str) -> Option<Self> {
        let mut modifiers = Modifiers::NONE;
        let mut key = None;
        for part in s.split('+').map(str::trim) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" => modifiers.ctrl = true,
                "shift" => modifiers.shift = true,
                "alt" => modifiers.alt = true,
                _ if key.is_none() => key = Some(parse_key(part)?),
                _ => return None,
            }
        }
        key.map(|key| Self { modifiers, key })
    }

    pub fn matches(&self, key: Key, m: Modifiers) -> bool {
        self.key == key
            && (m.ctrl, m.shift, m.alt) == (self.modifiers.ctrl, self.modifiers.shift, self.modifiers.alt)
    }

    /// Form written to the settings file, accepted by [`Self::parse`].
    pub fn stored(&self) -> String {
        let mut s = String::new();
        for (on, name) in
            [(self.modifiers.ctrl, "Ctrl+"), (self.modifiers.alt, "Alt+"), (self.modifiers.shift, "Shift+")]
        {
            if on {
                s.push_str(name);
            }
        }
        s + self.key.name()
    }

    /// Whether the shortcut may act while a terminal owns the keyboard. Combinations that shells
    /// and Claude Code use (plain keys, Ctrl+letter, Alt+letter) always go to the terminal.
    pub fn works_in_terminal(&self) -> bool {
        let m = self.modifiers;
        (m.ctrl && m.shift) || (m.ctrl && m.alt) || (m.ctrl && self.key == Key::Num0)
    }
}

fn parse_key(s: &str) -> Option<Key> {
    Key::from_name(s).or_else(|| {
        let mut c = s.chars();
        let first = c.next()?.to_ascii_uppercase();
        Key::from_name(&format!("{first}{}", c.as_str()))
    })
}

impl std::fmt::Display for Shortcut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (on, name) in
            [(self.modifiers.ctrl, "Ctrl+"), (self.modifiers.alt, "Alt+"), (self.modifiers.shift, "Shift+")]
        {
            if on {
                f.write_str(name)?;
            }
        }
        f.write_str(match self.key {
            Key::ArrowUp => "Up",
            Key::ArrowDown => "Down",
            Key::ArrowLeft => "Left",
            Key::ArrowRight => "Right",
            Key::Comma => ",",
            k => k.name(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub font_size: f32,
    pub font_family: Option<String>,
    pub scrollback: usize,
    pub zoom_sensitivity: f32,
    pub reduced_motion: bool,
    pub snapping: bool,
    pub show_grid: bool,
    pub show_minimap: bool,
    /// Processor, memory and graphics load of the computer.
    pub show_load: bool,
    pub notify_actions: bool,
    pub notify_finished: bool,
    pub terminal_clipboard: bool,
    pub git_dirty: bool,
    pub claude_path: Option<String>,
    pub default_kind: Kind,
    /// Reopen every session when Orbit starts. Off: sessions wait for an explicit click.
    pub reopen_sessions: bool,
    pub shortcuts: BTreeMap<Action, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            font_size: 14.0,
            font_family: None,
            scrollback: 3000,
            zoom_sensitivity: 1.0,
            reduced_motion: false,
            snapping: true,
            show_grid: true,
            show_minimap: true,
            show_load: true,
            notify_actions: true,
            notify_finished: true,
            terminal_clipboard: true,
            git_dirty: false,
            claude_path: None,
            default_kind: Kind::Claude,
            reopen_sessions: false,
            shortcuts: BTreeMap::new(),
        }
    }
}

impl Settings {
    pub fn sanitize(mut self) -> Self {
        let clean = |v: f32, d: f32, lo, hi| if v.is_finite() { v.clamp(lo, hi) } else { d };
        self.font_size = clean(self.font_size, 14.0, 8.0, 28.0);
        self.zoom_sensitivity = clean(self.zoom_sensitivity, 1.0, 0.2, 4.0);
        self.scrollback = self.scrollback.clamp(100, 50_000);
        self.shortcuts.retain(|_, s| s.is_empty() || Shortcut::parse(s).is_some());
        self
    }

    /// Effective shortcut, `None` when the user removed it.
    pub fn shortcut(&self, action: Action) -> Option<Shortcut> {
        let custom = self.shortcuts.get(&action).map(String::as_str);
        Shortcut::parse(custom.unwrap_or(action.default_shortcut()))
    }

    pub fn action_for(&self, key: Key, m: Modifiers, in_terminal: bool) -> Option<Action> {
        Action::ALL.iter().copied().find(|a| {
            self.shortcut(*a).is_some_and(|s| s.matches(key, m) && (!in_terminal || s.works_in_terminal()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_shortcuts_parse_and_are_unique() {
        let s = Settings::default();
        let mut seen = Vec::new();
        for a in Action::ALL {
            let k = s.shortcut(*a).unwrap_or_else(|| panic!("{a:?}"));
            assert!(!seen.contains(&k), "{a:?} duplicates {k}");
            assert_eq!(Shortcut::parse(&k.stored()), Some(k));
            seen.push(k);
        }
    }

    #[test]
    fn terminals_keep_their_own_keys() {
        let s = Settings::default();
        for k in [Key::C, Key::D, Key::R, Key::L, Key::Z, Key::Y, Key::J, Key::O, Key::V, Key::ArrowUp] {
            assert_eq!(s.action_for(k, Modifiers::CTRL, true), None, "{k:?}");
            assert_eq!(s.action_for(k, Modifiers::NONE, true), None);
            assert_eq!(s.action_for(k, Modifiers::ALT, true), None);
        }
        for k in [Key::Escape, Key::Tab, Key::Enter] {
            assert_eq!(s.action_for(k, Modifiers::SHIFT, true), None);
        }
        assert_eq!(s.action_for(Key::Z, Modifiers::CTRL, false), Some(Action::Undo));
        assert_eq!(
            s.action_for(Key::J, Modifiers::CTRL | Modifiers::SHIFT, true),
            Some(Action::NextAttention)
        );
    }

    #[test]
    fn custom_shortcuts_even_unsafe_ones_never_steal_ctrl_c() {
        let mut s = Settings::default();
        s.shortcuts.insert(Action::Palette, "ctrl+c".into());
        assert_eq!(s.action_for(Key::C, Modifiers::CTRL, true), None);
        s.shortcuts.insert(Action::Palette, String::new());
        assert_eq!(s.shortcut(Action::Palette), None);
        s.shortcuts.insert(Action::Palette, "nonsense+x+y".into());
        assert!(s.sanitize().shortcuts.is_empty());
    }
}
