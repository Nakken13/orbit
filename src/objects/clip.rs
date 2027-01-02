//! Objects as text on the clipboard. Any program can write there, so nothing in it is trusted.

use serde::{Deserialize, Serialize};

use super::{Content, MAX_TEXT, Object};
use crate::geometry::Rect;

/// Most objects of one copy.
pub const MAX_COPIED: usize = 2000;
/// Longest text that is read, in bytes.
const MAX_BYTES: usize = 32 * 1024 * 1024;
const VERSION: u32 = 1;
/// How a text of Orbit begins, so that others are not parsed.
const MARK: &str = "{\"orbit_objects\":";

/// The mark is the name of the first field.
#[derive(Serialize, Deserialize)]
struct Clip {
    orbit_objects: u32,
    objects: Vec<Copied>,
}

/// What a copy keeps: neither the identity nor the group.
#[derive(Serialize, Deserialize)]
struct Copied {
    rect: Rect,
    content: Content,
}

impl Clip {
    /// What this build cannot read is no longer than a text may be. A text over the limit is such a content.
    fn fits(&self) -> bool {
        let fits = |o: &Copied| match &o.content {
            Content::Unknown(raw) => raw.json().len() <= MAX_TEXT,
            Content::Text(_) | Content::Checklist(_) | Content::Document(_) => true,
            Content::Snippet(_) | Content::Link(_) | Content::Board(_) => true,
        };
        self.objects.len() <= MAX_COPIED && self.objects.iter().all(fits)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Not a text of Orbit.
    Foreign,
    Damaged,
    Newer,
    TooLarge,
}

/// `None` when the objects are too many or too long to be read again.
pub fn encode<'a>(objects: impl Iterator<Item = &'a Object>) -> Option<String> {
    let copy = |o: &Object| Copied { rect: o.rect, content: o.content.clone() };
    let clip = Clip { orbit_objects: VERSION, objects: objects.map(copy).collect() };
    if !clip.fits() {
        return None;
    }
    serde_json::to_string(&clip).ok().filter(|t| t.len() <= MAX_BYTES)
}

/// Objects with an identity of their own, in the order of the copy.
pub fn decode(text: &str) -> Result<Vec<Object>, Refusal> {
    #[derive(Deserialize)]
    struct Head {
        orbit_objects: u32,
    }
    if !text.starts_with(MARK) {
        return Err(Refusal::Foreign);
    }
    if text.len() > MAX_BYTES {
        return Err(Refusal::TooLarge);
    }
    let head: Head = serde_json::from_str(text).map_err(|_| Refusal::Damaged)?;
    if head.orbit_objects > VERSION {
        return Err(Refusal::Newer);
    }
    let clip: Clip = serde_json::from_str(text).map_err(|_| Refusal::Damaged)?;
    if !clip.fits() {
        return Err(Refusal::TooLarge);
    }
    if clip.objects.is_empty() || clip.objects.iter().any(|o| !o.rect.is_valid()) {
        return Err(Refusal::Damaged);
    }
    Ok(clip.objects.into_iter().map(|o| Object::new(o.content, o.rect)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objects::Text;

    fn note(text: &str) -> Object {
        let content = Content::Text(Text::new(text).unwrap().into());
        Object { group: Some("g".into()), ..Object::new(content, Rect::new(1.0, 2.0, 30.0, 40.0)) }
    }

    #[test]
    fn a_copy_keeps_content_and_place_only() {
        let o = note("héllo\n\"x\"");
        let text = encode([&o].into_iter()).unwrap();
        assert!(!text.contains(&o.id));
        let [copy] = &decode(&text).unwrap()[..] else { panic!() };
        assert_eq!((&copy.content, copy.rect, &copy.group), (&o.content, o.rect, &None));
        assert_ne!(copy.id, o.id);
    }

    #[test]
    fn refusals_say_why() {
        let good = encode([&note("a")].into_iter()).unwrap();
        assert_eq!(decode("plain text"), Err(Refusal::Foreign));
        assert_eq!(decode(&good[..good.len() - 1]), Err(Refusal::Damaged));
        assert_eq!(decode("{\"orbit_objects\":1,\"objects\":[]}"), Err(Refusal::Damaged));
        assert_eq!(decode("{\"orbit_objects\":7,\"things\":0}"), Err(Refusal::Newer));
        let one = note("a");
        assert!(encode(std::iter::repeat_n(&one, MAX_COPIED)).is_some());
        assert_eq!(encode(std::iter::repeat_n(&one, MAX_COPIED + 1)), None);
        let long = note(&"x".repeat(MAX_TEXT));
        assert_eq!(encode(std::iter::repeat_n(&long, 600)), None, "over 32 MB");
        // A text over the limit is not a text to this build, and would be kept as it is.
        let longer = encode([&long].into_iter()).unwrap().replacen("xx", "xxx", 1);
        assert!(decode(&longer) == Err(Refusal::TooLarge));
    }
}
