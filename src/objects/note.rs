//! Text written on the canvas: plain, or on the colored paper of a sticky note.

use serde::{Deserialize, Serialize};

use super::Text;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub text: Text,
    #[serde(default)]
    pub size: TextSize,
    /// Color of the paper, as an index into the accents of the theme. Plain text has none.
    #[serde(default)]
    pub accent: Option<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextSize {
    #[default]
    Small,
    Medium,
    Large,
}

impl TextSize {
    pub const ALL: [(Self, &str); 3] =
        [(Self::Small, "Small"), (Self::Medium, "Medium"), (Self::Large, "Large")];
}

impl From<Text> for Note {
    /// Plain and small, as texts saved before they had a size and a color.
    fn from(text: Text) -> Self {
        Self { text, size: TextSize::default(), accent: None }
    }
}

impl Note {
    /// The first line that is not blank.
    pub fn title(&self) -> &str {
        self.text.as_str().lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objects::Content;

    fn read(json: &str) -> Content {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn a_text_saved_before_sizes_and_colors_is_plain_and_small() {
        let plain = Content::Text(Text::new("a").unwrap().into());
        assert_eq!(read(r#"{"kind":"text","text":"a"}"#), plain);
    }

    #[test]
    fn size_and_color_are_saved() {
        let note = Note { size: TextSize::Large, accent: Some(4), ..Text::new("a").unwrap().into() };
        let json = serde_json::to_string(&Content::Text(note.clone())).unwrap();
        assert_eq!(json, r#"{"kind":"text","text":"a","size":"large","accent":4}"#);
        assert_eq!(read(&json), Content::Text(note));
    }

    #[test]
    fn a_size_of_a_later_build_is_kept_as_it_is() {
        let json = r#"{"kind":"text","text":"a","size":"huge"}"#;
        assert!(matches!(read(json), Content::Unknown(raw) if raw.json() == json));
    }

    #[test]
    fn the_title_is_the_first_line_with_words() {
        let title = |t: &str| Note::from(Text::new(t).unwrap()).title().to_owned();
        assert_eq!(title("\n  \n  Release plan \nMerge"), "Release plan");
        assert_eq!(title(" \n"), "");
    }
}
