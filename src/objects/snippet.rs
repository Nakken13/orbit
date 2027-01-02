//! A piece of code to keep at hand, with the name of its language.

use serde::{Deserialize, Deserializer, Serialize, de};

use super::Text;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snippet {
    pub code: Text,
    /// A label only: nothing is colored or run.
    #[serde(default, skip_serializing_if = "String::is_empty", deserialize_with = "label")]
    pub language: String,
}

/// A label that is too long makes the object one that this Orbit cannot read.
fn label<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let label = String::deserialize(d)?;
    let fits = label.chars().count() <= Snippet::MAX_LANGUAGE;
    fits.then_some(label).ok_or_else(|| de::Error::custom("label too long"))
}

impl Snippet {
    /// Offered in the menu. A name that is not here, from a later build, shows as it is.
    pub const LANGUAGES: [&str; 12] = [
        "Rust",
        "Python",
        "JavaScript",
        "TypeScript",
        "PowerShell",
        "Shell",
        "JSON",
        "TOML",
        "SQL",
        "HTML",
        "CSS",
        "C++",
    ];
    /// Longest label that an imported file may give.
    pub const MAX_LANGUAGE: usize = 32;

    /// The first line that is not blank.
    pub fn title(&self) -> &str {
        self.code.as_str().lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("Snippet")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objects::Content;

    #[test]
    fn code_and_language_are_saved() {
        let snippet = Snippet { code: Text::new("ls").unwrap(), language: "Shell".into() };
        let content = Content::Snippet(snippet);
        let json = serde_json::to_string(&content).unwrap();
        assert_eq!(json, r#"{"kind":"snippet","code":"ls","language":"Shell"}"#);
        assert_eq!(serde_json::from_str::<Content>(&json).unwrap(), content);
    }
}
