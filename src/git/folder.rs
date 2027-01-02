//! The folder that a path really leads to, where the search for its repository starts.

use std::path::{Component, Path, PathBuf, Prefix};

use super::trust::{is_exact, prefix};

/// The folder that `dir` really is, where the search for its repository starts: `..` is taken as Windows takes
/// it, links are followed, and names are those of the disk. A folder that is gone counts as the nearest one that
/// is left. One that Windows cannot resolve, as on some virtual drives, stays as written, without `..`: a link
/// there is not followed, so the repository around it is still found. `None` when nothing on the way is left.
///
/// This follows every link on the way, as the shell of a session did to get there: never give it a path that
/// was read from a repository.
pub(super) fn real_folder(dir: &Path) -> Option<PathBuf> {
    let written = std::path::absolute(dir).unwrap_or_else(|_| dir.to_owned());
    let left = written.ancestors().find(|folder| folder.exists())?;
    let Ok(real) = left.canonicalize() else { return Some(left.to_owned()) };
    Some(plain(&on_its_drive(left, real, |drive| drive.canonicalize().ok())))
}

/// `real`, with the drive letter of `written` when that letter stands for a share: programs such as `cmd.exe`
/// do not start in a folder written as a share. `resolve` is asked where the drive leads.
fn on_its_drive(written: &Path, real: PathBuf, resolve: impl FnOnce(&Path) -> Option<PathBuf>) -> PathBuf {
    let Some(Prefix::Disk(drive) | Prefix::VerbatimDisk(drive)) = prefix(written) else { return real };
    // Without `\\?\`, a name with a final space or dot would be read as another one.
    let shared = matches!(prefix(&real), Some(Prefix::VerbatimUNC(..)));
    if !shared || !real.iter().all(|part| is_exact(&part.to_string_lossy())) {
        return real;
    }
    let root = PathBuf::from(format!(r"{}:\", drive as char));
    let rest = resolve(&root).and_then(|share| Some(root.join(real.strip_prefix(share).ok()?)));
    rest.unwrap_or(real)
}

/// A path without the `\\?\` that Windows adds to resolved ones: links inside a repository are compared with it.
/// It stays where Windows would read another name without it.
pub(super) fn plain(path: &Path) -> PathBuf {
    if !path.iter().all(|part| is_exact(&part.to_string_lossy())) {
        return path.to_owned();
    }
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else { return path.to_owned() };
    let mut plain = match prefix.kind() {
        Prefix::VerbatimDisk(drive) => PathBuf::from(format!("{}:", drive as char)),
        Prefix::VerbatimUNC(server, share) => Path::new(r"\\").join(server).join(share),
        _ => return path.to_owned(),
    };
    plain.push(parts.as_path());
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resolved_path_is_written_as_usual() {
        for (resolved, usual) in [
            (r"\\?\C:\a b\c", r"C:\a b\c"),
            (r"\\?\C:\", r"C:\"),
            (r"\\?\UNC\host\share\a", r"\\host\share\a"),
            (r"D:\a", r"D:\a"),
            // Without the prefix, Windows would drop the end of these names and find another folder.
            (r"\\?\C:\a.\b", r"\\?\C:\a.\b"),
            (r"\\?\UNC\host\share\a ", r"\\?\UNC\host\share\a "),
        ] {
            assert_eq!(plain(Path::new(resolved)).to_str(), Some(usual));
        }
    }

    #[test]
    fn a_folder_of_a_mapped_drive_keeps_its_letter() {
        let share = Some(PathBuf::from(r"\\?\UNC\host\share\"));
        let kept = |written: &str, real: &str, drive: &Option<PathBuf>| {
            on_its_drive(Path::new(written), PathBuf::from(real), |_| drive.clone())
        };
        let real = r"\\?\UNC\host\share\repo";
        assert_eq!(kept(r"Z:\repo", real, &share), PathBuf::from(r"Z:\repo"));
        // A link that leads to another share, or away from a local drive.
        let other = r"\\?\UNC\host\other\repo";
        assert_eq!(kept(r"Z:\link", other, &share), PathBuf::from(other));
        let local = Some(PathBuf::from(r"\\?\C:\"));
        assert_eq!(kept(r"C:\link", real, &local), PathBuf::from(real));
        // Written as a share already.
        assert_eq!(kept(r"\\host\share\repo", real, &share), PathBuf::from(real));
    }
}
