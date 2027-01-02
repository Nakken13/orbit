//! A template as a file for other people: only what is named here is written, and nothing that is read is
//! trusted.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Folders, Keep, Template};
use crate::claude::hooks::check_extra;
use crate::geometry::Rect;
use crate::letters::hidden;
use crate::model::{Group, Kind, Session};
use crate::objects::board::{Card, Column};
use crate::objects::{Board, Checklist, Content, Document, Link, MAX_TEXT, Note, Object, Snippet, Text};

/// Largest file that is read, in bytes.
pub const MAX_FILE: usize = 4 << 20;
const MOST_TERMINALS: usize = 200;
const MOST_GROUPS: usize = 200;
const MOST_OBJECTS: usize = 2000;
/// Windows starts nothing with a longer line.
const LONGEST_COMMAND: usize = 32_000;
const VERSION: u64 = 1;

const FOREIGN: &str = "This file is not a template of Orbit";
const NEWER: &str = "This template was made by a newer Orbit";
const DAMAGED: &str = "This template is damaged";
const HIDDEN: &str = "This template has a command with characters that cannot be seen";
const LONG: &str = "This template has a command or a text that is too long";
const ELSEWHERE: &str = "This template has a folder outside of the one that it is opened in";

/// A template read from a file.
#[derive(Debug, PartialEq)]
pub struct Imported {
    pub template: Template,
    /// Objects of kinds that this Orbit does not know. A later one could act on them unseen.
    pub left_out: usize,
    /// Characters that nobody could see were removed from texts.
    pub cleaned: bool,
}

#[derive(Serialize, Deserialize)]
struct File {
    orbit_template: u64,
    name: String,
    sessions: Vec<Terminal>,
    #[serde(default)]
    groups: Vec<Frame>,
    #[serde(default)]
    objects: Vec<Thing>,
}

/// Groups are numbers here, so that the file has no identifier at all.
#[derive(Serialize, Deserialize)]
struct Terminal {
    name: String,
    kind: Kind,
    /// Below the base folder.
    folder: Option<String>,
    startup: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    role: Option<String>,
    instructions: Option<String>,
    prompt: Option<String>,
    rect: Rect,
    group: Option<usize>,
    order: Option<i64>,
}

#[derive(Serialize, Deserialize)]
struct Frame {
    name: String,
    accent: Option<u8>,
    folder: Option<String>,
    rect: Rect,
    #[serde(default)]
    collapsed: bool,
    #[serde(default)]
    sized: bool,
    #[serde(default)]
    clear: bool,
}

#[derive(Serialize, Deserialize)]
struct Thing {
    rect: Rect,
    group: Option<usize>,
    #[serde(default)]
    order: i64,
    content: Content,
}

/// A text without what nobody could see. Tells whether there was some.
fn seen(text: &str, cleaned: &mut bool) -> String {
    let text = text.replace("\r\n", "\n");
    // These two join letters and give emoji their color, in what people write every day.
    let kept = |c: char| matches!(c, '\n' | '\t' | '\u{200d}' | '\u{fe0f}') || !hidden(c);
    *cleaned |= !text.chars().all(kept);
    text.chars().filter(|c| kept(*c)).collect()
}

/// One line without wide gaps, which could look like the end of the name.
fn named(name: &str, or: &str) -> String {
    let name: String = name.chars().filter(|c| !hidden(*c)).collect();
    let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
    if name.is_empty() { or.to_owned() } else { name }
}

/// A folder below the one that the user will choose, never beside or above it.
fn below(folder: &str) -> Result<PathBuf, String> {
    let path = Path::new(folder);
    // Windows forgets points and spaces at the end of a name, so that ".. " would lead above.
    let plain = |c: Component| match c {
        Component::Normal(name) => !name.to_string_lossy().ends_with(['.', ' ']),
        _ => false,
    };
    let inside = path.components().all(plain);
    if inside && !folder.contains([':', '\0']) && !folder.chars().any(hidden) {
        Ok(path.to_owned())
    } else {
        Err(ELSEWHERE.into())
    }
}

impl Terminal {
    fn check(&self) -> Result<(), String> {
        let (program, args) = match &self.kind {
            Kind::Custom { program, args } => (Some(program), args.as_slice()),
            _ => (None, &[][..]),
        };
        let words = || program.into_iter().chain(args).chain(&self.args);
        let values = || words().chain(&self.model).chain(&self.effort);
        let lines = self.startup.iter().flat_map(|s| s.chars()).filter(|c| !matches!(c, '\n' | '\t'));
        if values().flat_map(|v| v.chars()).chain(lines).any(hidden) {
            return Err(HIDDEN.into());
        }
        let command: usize = values().chain(&self.startup).map(|v| v.len() + 3).sum();
        let texts = [&self.role, &self.instructions, &self.prompt];
        if command > LONGEST_COMMAND || texts.into_iter().flatten().any(|t| t.len() > MAX_TEXT) {
            return Err(LONG.into());
        }
        if self.kind.is_claude() {
            check_extra(&self.args).map_err(|why| format!("{}: {why}", named(&self.name, "Terminal")))?;
        }
        Ok(())
    }
}

impl Template {
    /// Text of a file for other people. Folders are written as they lie below their common one, or not at
    /// all when they have none.
    pub fn export(&self) -> Result<String, String> {
        // Opened in no folder, they are what comes after it.
        let placed = match self.folders() {
            Folders::Fixed => None,
            _ => Some(self.open_in(Path::new(""))),
        };
        let folder = |dir: Option<&PathBuf>| {
            let dir = dir.filter(|d| d.is_relative())?;
            Some(dir.to_string_lossy().into_owned())
        };
        let at = |id: &Option<String>| self.groups.iter().position(|g| Some(&g.id) == id.as_ref());
        let sessions = self.sessions.iter().enumerate().map(|(i, s)| Terminal {
            name: s.name.clone(),
            kind: s.kind.clone(),
            folder: folder(placed.as_ref().and_then(|w| w.sessions[i].cwd.as_ref())),
            startup: s.startup.clone(),
            model: s.model.clone(),
            effort: s.effort.clone(),
            args: s.args.clone(),
            role: s.role.clone(),
            instructions: s.instructions.clone(),
            prompt: s.prompt.clone(),
            rect: s.rect,
            group: at(&s.group),
            order: s.order,
        });
        let groups = self.groups.iter().enumerate().map(|(i, g)| Frame {
            name: g.name.clone(),
            accent: g.accent,
            folder: folder(placed.as_ref().and_then(|w| w.groups[i].dir.as_ref())),
            rect: g.rect,
            collapsed: g.collapsed,
            sized: g.sized,
            clear: g.clear,
        });
        // Nobody can tell what an unknown kind holds, and the path of a linked file says who saved it.
        let local = |c: &Content| matches!(c, Content::Unknown(_)) || c.is_linked_file();
        let known = self.objects.iter().filter(|o| !local(&o.content));
        let objects = known.map(|o| Thing {
            rect: o.rect,
            group: at(&o.group),
            order: o.order,
            content: o.content.clone(),
        });
        let file = File {
            orbit_template: VERSION,
            name: self.name.clone(),
            sessions: sessions.collect(),
            groups: groups.collect(),
            objects: objects.collect(),
        };
        let text = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
        // What could not be read again is of no use to anybody.
        Self::import(&text).map(|_| text)
    }

    /// Reads a file that anybody may have written. Nothing in it is trusted.
    pub fn import(text: &str) -> Result<Imported, String> {
        if text.len() > MAX_FILE {
            return Err("This file is larger than 4 MB".into());
        }
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let v: Value = serde_json::from_str(text).map_err(|_| FOREIGN)?;
        let version = v.get("orbit_template").and_then(Value::as_u64).ok_or(FOREIGN)?;
        if version > VERSION {
            return Err(NEWER.into());
        }
        // From the text: a tree of values would reorder and round what is kept as is.
        let file: File = serde_json::from_str(text).map_err(|_| DAMAGED)?;
        for (n, most, what) in [
            (file.sessions.len(), MOST_TERMINALS, "terminals"),
            (file.groups.len(), MOST_GROUPS, "groups"),
            (file.objects.len(), MOST_OBJECTS, "objects"),
        ] {
            if n > most {
                return Err(format!("This template has more than {most} {what}"));
            }
        }
        let rects = file.sessions.iter().map(|s| s.rect).chain(file.groups.iter().map(|g| g.rect));
        if !rects.chain(file.objects.iter().map(|o| o.rect)).all(|r| r.is_valid()) {
            return Err(DAMAGED.into());
        }
        let folder = |f: Option<String>| f.map(|f| below(&f)).transpose();
        let mut groups = Vec::new();
        for g in file.groups {
            let (dir, name) = (folder(g.folder)?, named(&g.name, "Group"));
            let (accent, collapsed, sized, clear) = (g.accent, g.collapsed, g.sized, g.clear);
            groups.push(Group { accent, dir, collapsed, sized, clear, ..Group::empty(name, g.rect) });
        }
        let group = |i: Option<usize>| match i.map(|i| groups.get(i)) {
            None => Ok(None),
            Some(Some(g)) => Ok(Some(g.id.clone())),
            Some(None) => Err(DAMAGED),
        };
        let mut cleaned = false;
        let mut sessions = Vec::new();
        for t in file.sessions {
            t.check()?;
            let new = Session::new(named(&t.name, "Terminal"), t.kind, folder(t.folder)?, t.rect);
            sessions.push(Session {
                startup: t.startup,
                model: t.model,
                effort: t.effort,
                args: t.args,
                role: t.role.map(|r| named(&r, "")).filter(|r| !r.is_empty()),
                instructions: t.instructions.map(|t| seen(&t, &mut cleaned)),
                prompt: t.prompt.map(|t| seen(&t, &mut cleaned)),
                group: group(t.group)?,
                order: t.order,
                ..new
            });
        }
        let mut objects = Vec::new();
        let mut left_out = 0;
        for o in file.objects {
            let group = group(o.group)?;
            // A template from elsewhere must not choose which files of this computer are read.
            let content = match o.content {
                Content::Unknown(_)
                | Content::Document(Document::File { .. })
                | Content::Link(Link::File { .. }) => {
                    left_out += 1;
                    continue;
                }
                Content::Document(Document::Own { text }) => {
                    let text = Text::new(&seen(text.as_str(), &mut cleaned)).ok_or(LONG)?;
                    Content::Document(Document::Own { text })
                }
                Content::Text(note) => {
                    let text = Text::new(&seen(note.text.as_str(), &mut cleaned)).ok_or(LONG)?;
                    Content::Text(Note { text, ..note })
                }
                Content::Snippet(snippet) => {
                    let code = Text::new(&seen(snippet.code.as_str(), &mut cleaned)).ok_or(LONG)?;
                    let language = seen(&snippet.language, &mut cleaned);
                    Content::Snippet(Snippet { code, language })
                }
                Content::Link(Link::Web { title, url }) => {
                    let title = Text::new(&seen(title.as_str(), &mut cleaned)).ok_or(LONG)?;
                    let url = Text::new(&seen(url.as_str(), &mut cleaned)).ok_or(LONG)?;
                    Content::Link(Link::Web { title, url })
                }
                Content::Board(board) => {
                    let mut text = |t: &Text| Text::new(&seen(t.as_str(), &mut cleaned)).ok_or(LONG);
                    let mut columns = Vec::new();
                    for c in board.columns() {
                        let cards: Result<Vec<_>, _> =
                            c.cards.iter().map(|c| text(&c.text).map(|text| Card { text })).collect();
                        columns.push(Column { name: text(&c.name)?, cards: cards? });
                    }
                    Content::Board(Board::from_columns(columns).ok_or(DAMAGED)?)
                }
                Content::Checklist(list) => {
                    let done: Vec<bool> = list.items().map(|(_, done)| done).collect();
                    let text = seen(list.text().as_str(), &mut cleaned);
                    let mut shown = Checklist::new(&text, &done).ok_or(LONG)?;
                    (shown.size, shown.accent) = (list.size, list.accent);
                    Content::Checklist(shown)
                }
            };
            objects.push(Object { group, order: o.order, ..Object::new(content, o.rect) });
        }
        let name = named(&file.name, "Template");
        let template = Self { name, sessions, groups, objects, keep: Keep::default() };
        Ok(Imported { template, left_out, cleaned })
    }
}
