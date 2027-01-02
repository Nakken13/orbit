//! A file name as text for a terminal.

use std::path::Path;

use crate::model::Kind;

/// A path as it is typed in this kind of terminal, quoted so that no part of a file name is read as a
/// command: names come from repositories that anyone may have written. None when that cannot be promised.
pub(super) fn typed(kind: &Kind, path: &Path) -> Option<String> {
    let path = path.display().to_string();
    // Cmd expands `%NAME%` also between quotes.
    let plain = path.chars().all(|c| c.is_alphanumeric() || r"\/:._-".contains(c));
    match kind {
        Kind::Custom { program, .. } => custom(program, path),
        _ if plain => Some(path),
        Kind::Cmd => (!path.contains('%')).then(|| format!("\"{path}\"")),
        Kind::PowerShell => Some(single_quoted(&path)),
        // Not a shell.
        Kind::Claude => Some(format!("\"{path}\"")),
    }
}

/// Nothing is expanded between single quotes. PowerShell takes the typographic ones for them too.
fn single_quoted(path: &str) -> String {
    let mut quoted = String::from("'");
    for c in path.chars() {
        if matches!(c, '\'' | '\u{2018}'..='\u{201b}') {
            quoted.push(c);
        }
        quoted.push(c);
    }
    quoted.push('\'');
    quoted
}

/// A program of the user's may be any shell. Those known by name get their own quoting.
fn custom(program: &str, path: String) -> Option<String> {
    let name = Path::new(program).file_stem().map(|n| n.to_string_lossy().to_lowercase());
    match name.as_deref() {
        Some("pwsh" | "powershell") => Some(single_quoted(&path)),
        Some("cmd") => (!path.contains('%')).then(|| format!("\"{path}\"")),
        // Between double quotes, a shell of another family expands these, and PowerShell also ends the
        // text at a typographic quote.
        _ => (!path.contains(['$', '`', '!', '%', '\u{201c}', '\u{201d}', '\u{201e}']))
            .then(|| format!("\"{path}\"")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_file_name_becomes_a_command() {
        let typed = |kind, name: &str| super::typed(&kind, Path::new(name));
        assert_eq!(typed(Kind::PowerShell, r"C:\a\b.rs").unwrap(), r"C:\a\b.rs");
        assert_eq!(typed(Kind::PowerShell, "a$(calc).txt").unwrap(), "'a$(calc).txt'");
        assert_eq!(typed(Kind::PowerShell, "it's\u{2019}; calc").unwrap(), "'it''s\u{2019}\u{2019}; calc'");
        assert_eq!(typed(Kind::Claude, "my file").unwrap(), "\"my file\"");
        assert_eq!(typed(Kind::Cmd, "a %TEMP% b"), None);
        let pwsh = Kind::Custom { program: r"C:\tools\pwsh.exe".into(), args: Vec::new() };
        assert_eq!(typed(pwsh, "a\u{201d};calc;#").unwrap(), "'a\u{201d};calc;#'");
        let bash = Kind::Custom { program: "bash".into(), args: Vec::new() };
        assert_eq!(typed(bash.clone(), "a\u{201d};calc"), None);
        assert_eq!(typed(bash.clone(), "a$(calc)"), None);
        assert_eq!(typed(bash, "a & b").unwrap(), "\"a & b\"");
    }
}
