//! Where something is: a page of the web, or a file or folder of this computer. Nothing is fetched or run.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::Text;
use crate::platform::shell::is_network;

/// What the shell may open with the program that is set for it. Anything else could be a program, or be
/// run by one, and is only shown in its folder.
const OPENED: [&str; 39] = [
    "txt", "md", "markdown", "log", "csv", "tsv", "json", "toml", "yaml", "yml", "xml", "ini", "cfg", "conf",
    "pdf", "png", "jpg", "jpeg", "gif", "bmp", "webp", "mp3", "mp4", "wav", "docx", "xlsx", "pptx", "odt",
    "rs", "c", "h", "cpp", "hpp", "go", "java", "ts", "tsx", "jsx", "css",
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Link {
    /// A title and an address typed by the user.
    Web { title: Text, url: Text },
    /// Only its path is saved.
    File { path: PathBuf },
}

/// What was found at a path. For a worker thread: a disk can be slow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    File,
    Folder,
    Missing,
}

pub fn look(path: &Path) -> Found {
    match path.metadata() {
        Ok(m) if m.is_dir() => Found::Folder,
        Ok(_) => Found::File,
        Err(_) => Found::Missing,
    }
}

/// Whether a path is looked at without being asked: one of a server would send it the name of the user.
pub fn is_checked(path: &Path) -> bool {
    path.is_absolute() && !is_network(path)
}

/// Whether the file is of a kind that opening does not run.
pub fn is_document(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    // A colon names a stream inside the file, which may be of another kind.
    let kind = path.extension().and_then(|e| e.to_str()).unwrap_or_default();
    !name.contains(':') && OPENED.iter().any(|k| kind.eq_ignore_ascii_case(k))
}

/// Whether it is a server of this computer written without `http://`.
fn is_local(url: &str) -> bool {
    let authority = url.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.split(':').next().unwrap_or_default();
    // Before an `@` stands a name of a user, and the server is another one.
    !authority.contains('@') && (host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1")
}

/// Whether a single line of words is an address rather than a title.
pub fn is_address(line: &str) -> bool {
    let line = line.trim();
    let web = ["http://", "https://"].iter().any(|s| line.to_ascii_lowercase().starts_with(s));
    !line.contains(char::is_whitespace) && (web || is_local(line))
}

/// The address to open. A server of this computer is often written without `http://`.
pub fn address(url: &str) -> String {
    let url = url.trim();
    if is_local(url) { format!("http://{url}") } else { url.to_owned() }
}

impl Link {
    pub fn title(&self) -> &str {
        match self {
            Self::Web { title, url } => {
                let found = [title, url].into_iter().map(|t| t.as_str().trim()).find(|t| !t.is_empty());
                found.unwrap_or("Link")
            }
            Self::File { path } => path.file_name().and_then(|n| n.to_str()).unwrap_or("File"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objects::Content;

    #[test]
    fn a_link_and_a_path_are_saved() {
        let text = |t| Text::new(t).unwrap();
        for (link, json) in [
            (Link::Web { title: text("a"), url: text("b") }, r#"{"kind":"link","title":"a","url":"b"}"#),
            (Link::File { path: r"C:\a.txt".into() }, r#"{"kind":"link","path":"C:\\a.txt"}"#),
        ] {
            let content = Content::Link(link);
            assert_eq!(serde_json::to_string(&content).unwrap(), json);
            assert_eq!(serde_json::from_str::<Content>(json).unwrap(), content);
        }
    }

    #[test]
    fn a_name_of_user_never_passes_for_this_computer() {
        assert_eq!(address("localhost:80@example.com"), "localhost:80@example.com");
        assert_eq!(address("localhost/a@b"), "http://localhost/a@b");
        assert!(is_address("localhost:3000") && !is_address("localhost server"));
    }

    #[test]
    fn only_a_kind_that_cannot_run_is_opened() {
        for (name, opens) in [
            ("a.TXT", true),
            ("a.pdf", true),
            ("a.exe", false),
            ("a.bat", false),
            ("a.lnk", false),
            ("a.js", false),
            ("a.py", false),
            ("a.exe.", false),
            ("a.exe:b.txt", false),
            ("makefile", false),
        ] {
            assert_eq!(is_document(Path::new(name)), opens, "{name}");
        }
    }
}
