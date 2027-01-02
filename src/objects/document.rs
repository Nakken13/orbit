//! A Markdown text to read: written on the canvas and saved with it, or a file that is only read.

use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::Text;

/// Largest file that is read.
pub const MAX_FILE: u64 = 2 * 1024 * 1024;

const NOT_LOCAL: &str = "Only a file of this computer is read";
const NOT_FOUND: &str = "The file was not found";
const TOO_LARGE: &str = "The file is larger than 2 MB";
const NOT_TEXT: &str = "The file is not text";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Document {
    /// Written here, and saved with the workspace.
    Own { text: Text },
    /// Only its path is saved.
    File { file: PathBuf },
}

impl Document {
    /// The first line with words, without the marks of a heading, or the name of the file.
    pub fn title(&self) -> &str {
        let found = match self {
            Self::Own { text } => {
                text.as_str().lines().map(|l| l.trim_matches(['#', ' ', '\t'])).find(|l| !l.is_empty())
            }
            Self::File { file } => file.file_name().and_then(|n| n.to_str()),
        };
        found.unwrap_or("Document")
    }
}

/// The text of a file, or why it is not shown. For a worker thread: a disk can be slow.
pub fn read(path: &Path) -> Result<String, &'static str> {
    // A path of the network is refused before it is touched: asking the server sends it the name of the user.
    let start = path.as_os_str().as_encoded_bytes();
    let network = matches!(start, [b'\\' | b'/', b'\\' | b'/', ..]);
    if network || !path.is_absolute() {
        return Err(NOT_LOCAL);
    }
    if !path.metadata().is_ok_and(|m| m.is_file()) {
        return Err(NOT_FOUND);
    }
    let file = File::open(path).map_err(|_| NOT_FOUND)?;
    let mut bytes = Vec::new();
    // The limit is on what is read, as a file may grow meanwhile.
    file.take(MAX_FILE + 1).read_to_end(&mut bytes).map_err(|_| NOT_FOUND)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(TOO_LARGE);
    }
    if bytes.contains(&0) {
        return Err(NOT_TEXT);
    }
    let text = String::from_utf8_lossy(&bytes);
    Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objects::{Content, Text};

    fn own(text: &str) -> Document {
        Document::Own { text: Text::new(text).unwrap() }
    }

    fn linked(file: &str) -> Document {
        Document::File { file: file.into() }
    }

    #[test]
    fn a_text_and_the_path_of_a_file_are_saved() {
        for (doc, json) in [
            (own("# a"), r##"{"kind":"document","text":"# a"}"##),
            (linked(r"C:\a.md"), r#"{"kind":"document","file":"C:\\a.md"}"#),
        ] {
            let content = Content::Document(doc);
            assert_eq!(serde_json::to_string(&content).unwrap(), json);
            assert_eq!(serde_json::from_str::<Content>(json).unwrap(), content);
        }
    }

    #[test]
    fn the_title_is_the_first_heading_or_the_name_of_the_file() {
        assert_eq!(own("\n## Release plan ##\ntext").title(), "Release plan");
        assert_eq!(own("plain").title(), "plain");
        assert_eq!(own("").title(), "Document");
        assert_eq!(linked(r"C:\notes\handoff.md").title(), "handoff.md");
    }

    fn folder() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("orbit-doc-{}", crate::platform::uuid_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_file_is_read_without_its_mark_of_encoding() {
        let dir = folder();
        let path = dir.join("a.md");
        std::fs::write(&path, b"\xEF\xBB\xBF# a \xff b").unwrap();
        assert_eq!(read(&path).unwrap(), "# a \u{fffd} b");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_a_small_text_file_of_this_computer_is_read() {
        let dir = folder();
        let large = dir.join("large.md");
        std::fs::write(&large, vec![b'a'; MAX_FILE as usize + 1]).unwrap();
        let binary = dir.join("binary.md");
        std::fs::write(&binary, b"a\0b").unwrap();
        for (path, why) in [
            (large, TOO_LARGE),
            (binary, NOT_TEXT),
            (dir.clone(), NOT_FOUND),
            (dir.join("absent.md"), NOT_FOUND),
            ("a.md".into(), NOT_LOCAL),
            // Opening it would send the name of the user to that server.
            (r"\\server\share\a.md".into(), NOT_LOCAL),
            (r"\\?\UNC\server\share\a.md".into(), NOT_LOCAL),
            ("//server/share/a.md".into(), NOT_LOCAL),
        ] {
            assert_eq!(read(&path), Err(why), "{path:?}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
