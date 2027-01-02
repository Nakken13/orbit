//! What is saved about each object. Painting and editing live elsewhere.

use std::sync::Arc;
use std::time::SystemTime;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_json::value::RawValue;

use super::{Board, Checklist, Document, Link, Note, Snippet};
use crate::geometry::Rect;
use crate::platform::uuid_v4;

/// Longest text of one object, in UTF-8 bytes.
pub const MAX_TEXT: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Object {
    pub id: String,
    pub rect: Rect,
    #[serde(default)]
    pub group: Option<String>,
    /// Position in the pile shared with sessions, see [`crate::model::Workspace::stack`].
    #[serde(default)]
    pub order: i64,
    /// Milliseconds since 1970.
    #[serde(default)]
    pub created: u64,
    /// Last change of the content. Moving an object does not count.
    #[serde(default)]
    pub changed: u64,
    pub content: Content,
}

impl Object {
    pub fn new(content: Content, rect: Rect) -> Self {
        let now = now();
        Self { id: uuid_v4(), rect, group: None, order: 0, created: now, changed: now, content }
    }

    /// Same content and place under a new identity.
    pub fn duplicate(&self) -> Self {
        let now = now();
        Self { id: uuid_v4(), created: now, changed: now, ..self.clone() }
    }

    pub fn set_content(&mut self, content: Content) {
        self.content = content;
        self.changed = now();
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// One variant per kind, with its data in the file of that kind. Binary data never goes in here:
/// it is a file of its own, referenced by hash.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(remote = "Self", tag = "kind", rename_all = "snake_case")]
pub enum Content {
    Text(Note),
    Checklist(Checklist),
    Document(Document),
    Snippet(Snippet),
    Link(Link),
    Board(Board),
    /// A kind of a later Orbit, or a form of a known kind that this one cannot read.
    #[serde(skip)]
    Unknown(Raw),
}

impl Content {
    /// It names a file of this computer: it neither travels nor comes from outside.
    pub fn is_linked_file(&self) -> bool {
        matches!(self, Self::Document(Document::File { .. }) | Self::Link(Link::File { .. }))
    }
}

impl Serialize for Content {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Unknown(raw) => raw.0.serialize(s),
            // The derived function, not this one: `remote` makes it an inherent function.
            known => Self::serialize(known, s),
        }
    }
}

impl<'de> Deserialize<'de> for Content {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = Box::<RawValue>::deserialize(d)?;
        let known = Self::deserialize(&mut serde_json::Deserializer::from_str(raw.get()));
        Ok(known.unwrap_or_else(|_| Self::Unknown(Raw(raw.into()))))
    }
}

/// Text of at most [`MAX_TEXT`] bytes. Shared, because the undo history holds copies.
#[derive(Clone, Debug, Eq)]
pub struct Text(Arc<str>);

impl PartialEq for Text {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

impl Text {
    /// `None` when the text is too long.
    pub fn new(text: &str) -> Option<Self> {
        (text.len() <= MAX_TEXT).then(|| Self(text.into()))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Serialize for Text {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Text {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::new(&String::deserialize(d)?).ok_or_else(|| de::Error::custom("text too long"))
    }
}

/// JSON kept exactly as it was read.
#[derive(Clone, Debug)]
pub struct Raw(Arc<RawValue>);

impl Raw {
    pub fn json(&self) -> &str {
        self.0.get()
    }
}

impl PartialEq for Raw {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.json() == other.json()
    }
}
