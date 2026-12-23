//! User preferences and configurable shortcuts.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use eframe::egui::{Key, Modifiers};
use serde::de::value::{self, StringDeserializer};
use serde::{Deserialize, Deserializer, Serialize};

use crate::model::Kind;
use crate::persist::{Saved, Step};

/// Where an action may act. Every action acts on the canvas, so two actions never share a combination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    /// Also while a terminal or a text field has the keyboard, if the combination allows it.
    Everywhere,
    /// Only while the canvas has the keyboard. May use a single key.
    Canvas,
}

/// What has the keyboard when a key is pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    /// A terminal or a text field.
    Typing,
    /// The window, with something other than the canvas in use: an open menu, or an active terminal
    /// that does not accept input.
    Window,
    Canvas,
}

macro_rules! actions {
    ($($name:ident $context:ident $label:literal $default:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Action { $($name),* }
        impl Action {
            pub const ALL: &[Self] = &[$(Self::$name),*];
            pub fn label(self) -> &'static str { match self { $(Self::$name => $label),* } }
            pub fn context(self) -> Context { match self { $(Self::$name => Context::$context),* } }
            pub fn default_shortcut(self) -> &'static str { match self { $(Self::$name => $default),* } }
        }
    };
}

actions! {
    NewTerminal Everywhere "New terminal" "Ctrl+Shift+N",
    Palette Everywhere "Command palette" "Ctrl+Shift+K",
    NextAttention Everywhere "Next session needing attention" "Ctrl+Shift+J",
    Queue Everywhere "Attention queue" "Ctrl+Shift+U",
    SearchSessions Everywhere "Search sessions" "Ctrl+Shift+F",
    FindInTerminal Everywhere "Find in terminal" "Ctrl+Shift+H",
    Back Everywhere "Return to previous view" "Ctrl+Shift+B",
    FitAll Everywhere "Fit all" "Ctrl+0",
    FocusTerminal Everywhere "Focus selected terminal" "Ctrl+Shift+Enter",
    ZoomIn Everywhere "Zoom in" "Ctrl+Shift+ArrowUp",
    ZoomOut Everywhere "Zoom out" "Ctrl+Shift+ArrowDown",
    Group Everywhere "Group selection" "Ctrl+Shift+G",
    Arrange Everywhere "Arrange selection" "Ctrl+Shift+A",
    Duplicate Everywhere "Duplicate terminal" "Ctrl+Shift+D",
    Rename Canvas "Rename" "F2",
    CloseTerminal Everywhere "Close terminal" "Ctrl+Shift+W",
    Copy Everywhere "Copy" "Ctrl+Shift+C",
    Paste Everywhere "Paste" "Ctrl+Shift+V",
    Minimap Everywhere "Toggle minimap" "Ctrl+Shift+M",
    Settings Everywhere "Settings" "Ctrl+Shift+Comma",
    Undo Everywhere "Undo layout change" "Ctrl+Z",
    Redo Everywhere "Redo layout change" "Ctrl+Y",
}

/// Defaults kept free for features that do not exist yet. A feature moves its line to the list above.
#[cfg(test)]
const RESERVED: &[(&str, Context, &str)] = &[
    ("Mission Control", Context::Everywhere, "Ctrl+Shift+E"),
    ("Handle interventions", Context::Everywhere, "Ctrl+Shift+I"),
    ("Next view", Context::Everywhere, "Ctrl+Shift+Y"),
    ("Fit selection", Context::Everywhere, "Ctrl+Shift+L"),
    ("Inspector", Context::Everywhere, "Ctrl+Shift+O"),
    ("Prompt library", Context::Everywhere, "Ctrl+Shift+P"),
    ("Timeline", Context::Everywhere, "Ctrl+Shift+T"),
    ("Distraction-free", Context::Everywhere, "Ctrl+Shift+X"),
    ("Neighbour left", Context::Everywhere, "Ctrl+Shift+Home"),
    ("Neighbour right", Context::Everywhere, "Ctrl+Shift+End"),
    ("Neighbour above", Context::Everywhere, "Ctrl+Shift+PageUp"),
    ("Neighbour below", Context::Everywhere, "Ctrl+Shift+PageDown"),
    ("Select", Context::Canvas, "V"),
    ("Pan", Context::Canvas, "H"),
    ("New shell", Context::Canvas, "T"),
    ("New Claude session", Context::Canvas, "C"),
    ("New note", Context::Canvas, "N"),
    ("Selection left", Context::Canvas, "ArrowLeft"),
    ("Selection right", Context::Canvas, "ArrowRight"),
    ("Selection up", Context::Canvas, "ArrowUp"),
    ("Selection down", Context::Canvas, "ArrowDown"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub modifiers: Modifiers,
    pub key: Key,
}

impl Shortcut {
    /// The combination of a key press, `None` for a modifier: it arrives as a key of its own.
    pub fn pressed(key: Key, m: Modifiers) -> Option<Self> {
        use Key::*;
        let modifier = matches!(
            key,
            ShiftLeft | ShiftRight | ControlLeft | ControlRight | AltLeft | AltRight | SuperLeft | SuperRight
        );
        let modifiers = Modifiers { ctrl: m.ctrl, shift: m.shift, alt: m.alt, ..Modifiers::NONE };
        (!modifier).then_some(Self { modifiers, key })
    }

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
        Self::pressed(key?, modifiers)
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

/// Windows paths ignore case, and separators may be mixed or trailing.
fn same_folder(a: &Path, b: &Path) -> bool {
    let key = |p: &Path| p.components().collect::<PathBuf>().to_string_lossy().to_lowercase();
    key(a) == key(b)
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
    pub notify_actions: bool,
    pub notify_finished: bool,
    pub terminal_clipboard: bool,
    pub git_dirty: bool,
    pub claude_path: Option<String>,
    pub default_kind: Kind,
    /// Reopen every session when Orbit starts. Off: sessions wait for an explicit click.
    pub reopen_sessions: bool,
    #[serde(deserialize_with = "known_actions")]
    pub shortcuts: BTreeMap<Action, String>,
    /// Project folders offered in the new terminal dialog, in the order they were added.
    pub favorites: Vec<PathBuf>,
    #[serde(flatten)]
    pub blocks: Blocks,
}

/// Preferences that features declare in their own modules, one line each. A block needs a default
/// for every value, `#[serde(default)]`, and must accept any value it can read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Blocks {
    // Flattened because 0.1 wrote its value among the general ones. A new block has its own name.
    #[serde(flatten)]
    pub load: crate::app::chrome::monitor::LoadBar,
}

/// Skips the actions of a later build: one unknown name must not make the whole file unreadable.
fn known_actions<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<Action, String>, D::Error> {
    let known = |name: String| Action::deserialize(StringDeserializer::<value::Error>::new(name)).ok();
    let all = BTreeMap::<String, String>::deserialize(d)?;
    Ok(all.into_iter().filter_map(|(name, s)| Some((known(name)?, s))).collect())
}

impl Saved for Settings {
    const FILE: &'static str = "settings.json";
    const STEPS: &'static [Step] = &[];

    fn sanitize(mut self) -> Self {
        let clean = |v: f32, d: f32, lo, hi| if v.is_finite() { v.clamp(lo, hi) } else { d };
        self.font_size = clean(self.font_size, 14.0, 8.0, 28.0);
        self.zoom_sensitivity = clean(self.zoom_sensitivity, 1.0, 0.2, 4.0);
        self.scrollback = self.scrollback.clamp(100, 50_000);
        self.shortcuts.retain(|_, s| s.is_empty() || Shortcut::parse(s).is_some());
        self.favorites.retain(|d| d.is_absolute());
        self
    }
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
            notify_actions: true,
            notify_finished: true,
            terminal_clipboard: true,
            git_dirty: false,
            claude_path: None,
            default_kind: Kind::Claude,
            reopen_sessions: false,
            shortcuts: BTreeMap::new(),
            favorites: Vec::new(),
            blocks: Blocks::default(),
        }
    }
}

impl Settings {
    pub fn is_favorite(&self, dir: &Path) -> bool {
        self.favorites.iter().any(|f| same_folder(f, dir))
    }

    /// Adds `dir` to the favorites, or removes it when it is already one.
    pub fn toggle_favorite(&mut self, dir: &Path) {
        if self.is_favorite(dir) {
            self.favorites.retain(|f| !same_folder(f, dir));
        } else {
            // Collecting the components drops trailing and mixed separators.
            self.favorites.push(dir.components().collect());
        }
    }

    /// Folder name, preceded by its parent when another favorite has the same name.
    pub fn favorite_label(&self, dir: &Path) -> String {
        let Some(name) = dir.file_name() else { return dir.display().to_string() };
        let twin = |f: &&PathBuf| f.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name));
        let parent = dir.parent().and_then(Path::file_name);
        match parent.filter(|_| self.favorites.iter().filter(twin).count() > 1) {
            Some(p) => Path::new(p).join(name).display().to_string(),
            None => name.to_string_lossy().into_owned(),
        }
    }

    /// Effective shortcut, `None` when the user removed it or when another action has it.
    pub fn shortcut(&self, action: Action) -> Option<Shortcut> {
        self.wanted(action).filter(|_| self.taken_by(action).is_none())
    }

    /// The user's choice for this action, else its default.
    pub fn wanted(&self, action: Action) -> Option<Shortcut> {
        let custom = self.shortcuts.get(&action).map(String::as_str);
        Shortcut::parse(custom.unwrap_or(action.default_shortcut()))
    }

    /// The action that has the combination this one wants. A choice of the user wins over a default,
    /// so a new default never takes a key already in use. Between two choices the first action wins.
    pub fn taken_by(&self, action: Action) -> Option<Action> {
        let wanted = self.wanted(action)?;
        let chosen = self.shortcuts.contains_key(&action);
        let wins = |o: &Action| *o != action && (!chosen || *o < action) && self.wanted(*o) == Some(wanted);
        self.shortcuts.keys().copied().find(wins)
    }

    /// The action, other than `except`, that has this combination now.
    pub fn holder(&self, s: Shortcut, except: Action) -> Option<Action> {
        Action::ALL.iter().copied().find(|o| *o != except && self.shortcut(*o) == Some(s))
    }

    pub fn action_for(&self, key: Key, m: Modifiers, owner: Owner) -> Option<Action> {
        let acts = |a: Action, s: Shortcut| match (a.context(), owner) {
            (_, Owner::Canvas) | (Context::Everywhere, Owner::Window) => true,
            (Context::Everywhere, Owner::Typing) => s.works_in_terminal(),
            (Context::Canvas, _) => false,
        };
        let pressed = |a: &Action| self.shortcut(*a).is_some_and(|s| s.matches(key, m) && acts(*a, s));
        Action::ALL.iter().copied().find(pressed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWNERS: [Owner; 3] = [Owner::Typing, Owner::Window, Owner::Canvas];

    /// Keys that programs use by default. Sources: `Get-PSReadLineKeyHandler` and `KeyBindings.cs` of
    /// PSReadLine in Windows mode, the doskey page, the key binding pages of Claude Code.
    const PROGRAM_KEYS: [(&str, &str); 3] = [
        (
            "PowerShell",
            "Enter Shift+Enter Ctrl+Enter Ctrl+Shift+Enter Escape Tab Shift+Tab Backspace Ctrl+Backspace \
             Delete Ctrl+Delete Shift+Insert Ctrl+Space Ctrl+Shift+2 Alt+? Ctrl+Alt+? Ctrl+] Alt+. Alt+- \
             Up Down Left Right Shift+Left Shift+Right Ctrl+Left Ctrl+Right Ctrl+Shift+Left \
             Ctrl+Shift+Right Home End Shift+Home Shift+End Ctrl+Home Ctrl+End PageUp PageDown \
             Ctrl+PageUp Ctrl+PageDown F1 F2 F3 Shift+F3 F4 F8 Shift+F8 Alt+F7 Ctrl+A Ctrl+C Ctrl+Shift+C \
             Ctrl+H Ctrl+L Ctrl+R Ctrl+S Ctrl+V Ctrl+W Ctrl+X Ctrl+Y Ctrl+Z Alt+A Alt+D Alt+H \
             Alt+0 Alt+1 Alt+2 Alt+3 Alt+4 Alt+5 Alt+6 Alt+7 Alt+8 Alt+9",
        ),
        (
            "cmd",
            "Enter Escape Tab Shift+Tab Backspace Insert Delete Up Down Left Right Ctrl+Left Ctrl+Right \
             Home End Ctrl+Home Ctrl+End PageUp PageDown F1 F2 F3 F4 F5 F6 F7 Alt+F7 F8 F9 Alt+F10 \
             Ctrl+C Ctrl+D Ctrl+F Ctrl+S Ctrl+Z",
        ),
        (
            "Claude Code",
            "Enter Shift+Enter Ctrl+Enter Alt+Enter Escape Tab Shift+Tab Space Shift+Space Backspace \
             Ctrl+Backspace Alt+Backspace Delete Up Down Left Right Shift+Up Shift+Down Shift+Left \
             Shift+Right Ctrl+Up Ctrl+Down Alt+Up Alt+Down Home End Shift+Home Shift+End Ctrl+Home \
             Ctrl+End PageUp PageDown Ctrl+Shift+- Ctrl+] Ctrl+[ Ctrl+A Ctrl+B Ctrl+C Ctrl+Shift+C Ctrl+D \
             Ctrl+E Ctrl+F Ctrl+G Ctrl+H Ctrl+I Ctrl+J Ctrl+K Ctrl+L Ctrl+M Ctrl+N Ctrl+O Ctrl+P Ctrl+R \
             Ctrl+S Ctrl+T Ctrl+U Ctrl+V Ctrl+W Ctrl+X Ctrl+Y Ctrl+Z Alt+B Alt+D Alt+F Alt+M Alt+O Alt+P \
             Alt+T Alt+V Alt+W Alt+Y",
        ),
    ];

    fn defaults() -> impl Iterator<Item = (String, Context, Shortcut)> {
        let now = Action::ALL.iter().map(|a| (a.label(), a.context(), a.default_shortcut()));
        now.chain(RESERVED.iter().copied())
            .map(|(l, c, k)| (l.to_owned(), c, Shortcut::parse(k).unwrap_or_else(|| panic!("{l}"))))
    }

    #[test]
    fn default_shortcuts_parse_and_are_unique() {
        let mut seen = Vec::new();
        for (label, _, k) in defaults() {
            assert!(!seen.contains(&k), "{label} duplicates {k}");
            assert_eq!(Shortcut::parse(&k.stored()), Some(k));
            seen.push(k);
        }
    }

    #[test]
    fn no_default_takes_a_key_from_a_program() {
        let mut taken = Vec::new();
        for (program, keys) in PROGRAM_KEYS {
            for name in keys.split_whitespace() {
                let key = Shortcut::parse(name).unwrap_or_else(|| panic!("{name}"));
                let acts = |c: Context, k: Shortcut| c == Context::Everywhere && k.works_in_terminal();
                let mut orbit = defaults().filter(|(_, c, k)| *k == key && acts(*c, *k));
                taken.extend(orbit.next().map(|(label, ..)| (label, program)));
            }
        }
        // In use since 0.1: focus hides "insert a line below", and copy means copy on both sides.
        let known =
            [("Focus selected terminal", "PowerShell"), ("Copy", "PowerShell"), ("Copy", "Claude Code")];
        assert_eq!(taken, known.map(|(l, p)| (l.to_owned(), p)));
    }

    #[test]
    fn altgr_characters_on_azerty_are_never_a_default() {
        // AltGr with these keys writes ~ # { [ | ` \ ^ @ ] } and the euro sign. Windows reports Ctrl+Alt,
        // which the window library removes when it knows the layout: the key then looks unmodified.
        use Key::*;
        let row = [Num0, Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9, Equals, E];
        let symbols =
            [OpenCurlyBracket, OpenBracket, Pipe, Backtick, Backslash, CloseBracket, CloseCurlyBracket];
        for key in row.into_iter().chain(symbols) {
            for m in [Modifiers::CTRL | Modifiers::ALT, Modifiers::NONE] {
                for (label, _, k) in defaults() {
                    assert!(!k.matches(key, m), "{label} takes AltGr+{key:?}");
                }
            }
        }
        assert!(defaults().all(|(.., k)| !k.modifiers.alt), "Ctrl+Alt is AltGr, Alt belongs to programs");
    }

    #[test]
    fn canvas_actions_act_only_on_the_canvas() {
        let mut s = Settings::default();
        let acts = |s: &Settings, key, m| OWNERS.map(|o| s.action_for(key, m, o) == Some(Action::Rename));
        assert_eq!(acts(&s, Key::F2, Modifiers::NONE), [false, false, true]);
        s.shortcuts.insert(Action::Rename, "R".into());
        assert_eq!(acts(&s, Key::R, Modifiers::NONE), [false, false, true]);
        // Not even with a combination that terminals leave to Orbit.
        s.shortcuts.insert(Action::Rename, "Ctrl+Shift+R".into());
        assert_eq!(acts(&s, Key::R, Modifiers::CTRL | Modifiers::SHIFT), [false, false, true]);
        for o in OWNERS {
            let undo = s.action_for(Key::Z, Modifiers::CTRL, o);
            assert_eq!(undo, (o != Owner::Typing).then_some(Action::Undo), "{o:?}");
        }
    }

    #[test]
    fn a_combination_chosen_by_the_user_wins_over_a_default() {
        let mut s = Settings::default();
        assert_eq!(Action::ALL.iter().find(|a| s.taken_by(**a).is_some()), None);
        // Before Rename existed, F2 was free.
        s.shortcuts.insert(Action::Undo, "F2".into());
        assert_eq!(s.action_for(Key::F2, Modifiers::NONE, Owner::Canvas), Some(Action::Undo));
        assert_eq!((s.shortcut(Action::Rename), s.taken_by(Action::Rename)), (None, Some(Action::Undo)));
        assert_eq!(s.taken_by(Action::Undo), None);
        // Another choice settles it, and so does giving the other action its default back.
        s.shortcuts.insert(Action::Rename, "F6".into());
        assert_eq!((s.shortcut(Action::Rename), s.taken_by(Action::Rename)), (Shortcut::parse("F6"), None));
        s.shortcuts.clear();
        assert_eq!(s.shortcut(Action::Rename), Shortcut::parse("F2"));
    }

    #[test]
    fn a_modifier_alone_is_not_a_shortcut() {
        // 0.1 could save one while the user was reaching for a combination.
        for s in ["Ctrl+ControlLeft", "Shift+ShiftRight", "AltLeft", "SuperLeft"] {
            assert_eq!(Shortcut::parse(s), None, "{s}");
        }
    }

    #[test]
    fn a_shortcut_for_an_action_of_a_later_build_is_skipped() {
        let file = r#"{ "font_size": 17.0, "shortcuts": { "palette": "F6", "time_travel": "F9" } }"#;
        let s: Settings = serde_json::from_str(file).unwrap();
        assert_eq!((s.font_size, s.shortcuts.len()), (17.0, 1));
        assert_eq!(s.shortcut(Action::Palette), Shortcut::parse("F6"));
    }

    #[test]
    fn two_choices_of_one_combination_leave_the_later_action_without() {
        let mut s = Settings::default();
        s.shortcuts.insert(Action::Palette, "F6".into());
        s.shortcuts.insert(Action::Minimap, "f6".into());
        assert_eq!(s.shortcut(Action::Palette), Shortcut::parse("F6"));
        assert_eq!((s.shortcut(Action::Minimap), s.taken_by(Action::Minimap)), (None, Some(Action::Palette)));
        assert_eq!(s.taken_by(Action::Palette), None);
        // A removed shortcut takes nothing and wants nothing.
        s.shortcuts.insert(Action::Palette, String::new());
        assert_eq!((s.shortcut(Action::Palette), s.taken_by(Action::Palette)), (None, None));
        assert_eq!(s.shortcut(Action::Minimap), Shortcut::parse("F6"));
    }

    #[test]
    fn favorites_ignore_path_spelling_and_tell_twins_apart() {
        let mut s = Settings::default();
        s.toggle_favorite(Path::new(r"C:\client\api\"));
        assert!(s.is_favorite(Path::new("c:/Client/API")));
        assert_eq!(s.favorite_label(&s.favorites[0]), "api");
        s.toggle_favorite(Path::new(r"C:\perso\api"));
        assert_eq!(s.favorite_label(&s.favorites[0]), r"client\api");
        assert_eq!(s.favorite_label(Path::new(r"C:\")), r"C:\");
        s.toggle_favorite(Path::new("c:/client/api"));
        assert_eq!(s.favorites, [PathBuf::from(r"C:\perso\api")]);
    }

    #[test]
    fn terminals_keep_their_own_keys() {
        let s = Settings::default();
        for k in [Key::C, Key::D, Key::R, Key::L, Key::Z, Key::Y, Key::J, Key::O, Key::V, Key::ArrowUp] {
            assert_eq!(s.action_for(k, Modifiers::CTRL, Owner::Typing), None, "{k:?}");
            assert_eq!(s.action_for(k, Modifiers::NONE, Owner::Typing), None);
            assert_eq!(s.action_for(k, Modifiers::ALT, Owner::Typing), None);
        }
        for k in [Key::Escape, Key::Tab, Key::Enter] {
            assert_eq!(s.action_for(k, Modifiers::SHIFT, Owner::Typing), None);
        }
        assert_eq!(s.action_for(Key::Z, Modifiers::CTRL, Owner::Canvas), Some(Action::Undo));
        assert_eq!(
            s.action_for(Key::J, Modifiers::CTRL | Modifiers::SHIFT, Owner::Typing),
            Some(Action::NextAttention)
        );
    }

    #[test]
    fn custom_shortcuts_even_unsafe_ones_never_steal_ctrl_c() {
        let mut s = Settings::default();
        s.shortcuts.insert(Action::Palette, "ctrl+c".into());
        assert_eq!(s.action_for(Key::C, Modifiers::CTRL, Owner::Typing), None);
        s.shortcuts.insert(Action::Palette, String::new());
        assert_eq!(s.shortcut(Action::Palette), None);
        s.shortcuts.insert(Action::Palette, "nonsense+x+y".into());
        assert!(s.sanitize().shortcuts.is_empty());
    }
}
