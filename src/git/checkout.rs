//! What runs while Git fills a new worktree.
//!
//! The user's filters run, so that Git LFS files arrive whole, unless the repository could send Git LFS
//! elsewhere: then none runs.

use std::path::Path;
use std::time::Instant;

use super::checked::{FILTER_NAMES, MAX_NAMES, TIME_LIMIT, filters_off};
use super::run::{Error, Output, limited, pinned};
use super::trust::{has_lfs_link, is_link};

/// Every setting of the repository's own files.
const OWN: &[&str] = &["config", "--local", "--includes", "-z", "--list"];
/// The settings that can tell Git LFS where its server is.
const SERVERS: &[&str] =
    &["config", "-z", "--get-regexp", r"^(remote\..*\..*|lfs\.url|branch\..*\.(remote|pushremote))$"];

/// Settings for the checkout of a new worktree from `HEAD`.
pub(super) fn checkout_filters(root: &Path, common: &Path) -> Result<Vec<String>, Error> {
    let deadline = Instant::now() + TIME_LIMIT;
    let ask = |args: &[&str]| limited(pinned(root)?.args(args), Vec::new(), MAX_NAMES, deadline);
    // A list that could not be read in full counts against the repository.
    let tree = ask(&["ls-tree", "--name-only", "-z", "HEAD"])?;
    let is_setting = |name: &[u8]| name.eq_ignore_ascii_case(b".lfsconfig");
    let committed = tree.code != Some(0) || tree.truncated || tree.bytes.split(|&b| b == 0).any(is_setting);
    // Git also reads remotes from files of these two folders. A link there is not opened.
    let holds = |name: &str| {
        let folder = common.join(name);
        is_link(&folder) || std::fs::read_dir(folder).is_ok_and(|mut d| d.next().is_some())
    };
    let refused = committed
        || holds("remotes")
        || holds("branches")
        || has_redirect(ask(OWN)?)
        || !has_network_remotes(ask(SERVERS)?)
        // Last: a large store of Git LFS takes long to search.
        || has_lfs_link(common);
    if refused { filters_off(ask(FILTER_NAMES)?) } else { Ok(Vec::new()) }
}

/// Names and values of an answer to `git config -z`.
fn settings(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.split_terminator('\0').map(|entry| entry.split_once('\n').unwrap_or((entry, "")))
}

/// Whether a setting of the repository itself could send Git LFS elsewhere: a rewrite of addresses, another
/// default remote or place for its files, or a line break or `=` that a program reading the settings line
/// by line, as older versions of Git LFS may, takes for the start of another setting or of a value.
fn has_redirect(out: Output) -> bool {
    let text = String::from_utf8_lossy(&out.bytes);
    let redirects = |(key, value): (&str, &str)| {
        key.starts_with("url.")
            || matches!(key, "lfs.storage" | "remote.lfsdefault" | "remote.lfspushdefault")
            || key.contains(['=', '\r', '\n'])
            || value.contains(['\r', '\n'])
    };
    out.truncated || out.code != Some(0) || settings(&text).any(redirects)
}

/// Whether every server in the answer to [`SERVERS`] is reached over HTTP, SSH or Git's own protocol. A
/// share would receive the user's credentials, and a path could lead to one through a link.
fn has_network_remotes(out: Output) -> bool {
    // Code 1 means that none is set.
    if out.truncated || out.code.is_none_or(|c| c > 1) {
        return false;
    }
    let text = String::from_utf8_lossy(&out.bytes);
    let all: Vec<(&str, &str)> = settings(&text).collect();
    let has_url = |name: &str| {
        let key = format!("remote.{name}.url");
        all.iter().any(|(k, _)| *k == key)
    };
    all.iter().all(|&(key, value)| {
        if let Some((name, variable)) = key.strip_prefix("remote.").and_then(|k| k.rsplit_once('.')) {
            // Git LFS takes the name of a remote without URL for its address.
            has_url(name) && (!matches!(variable, "url" | "lfsurl") || is_network(value))
        } else {
            let names_remote = key.starts_with("branch.") && (value == "." || has_url(value));
            names_remote || is_network(value)
        }
    })
}

/// Whether `url` is an address of a network protocol, and not a path.
fn is_network(url: &str) -> bool {
    if let Some((scheme, _)) = url.split_once("://") {
        return ["https", "http", "ssh", "git"].iter().any(|s| scheme.eq_ignore_ascii_case(s));
    }
    // `[user@]host:path` for SSH. A single letter is a drive, `file` a scheme, and `x::y` starts a helper.
    url.split_once(':').is_some_and(|(host, path)| {
        let plain = host.chars().all(|c| c.is_ascii_alphanumeric() || "._-@".contains(c));
        plain
            && host.len() > 1
            && !host.starts_with('-')
            && !host.eq_ignore_ascii_case("file")
            && !path.starts_with([':', '\\'])
            && !path.starts_with("//")
            && !path.contains('\\')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_addresses_of_a_network_are_told_from_paths() {
        for url in ["https://host/x", "SSH://host/x", "git://host/x", "git@host:a/b.git", "host:/srv/x"] {
            assert!(is_network(url), "{url}");
        }
        for url in [
            "",
            "x",
            "../x",
            "/x",
            "//host/share",
            r"\\host\share",
            "C:/x",
            r"C:\x",
            "file://host/x",
            "file:../x",
            r"file:/\\host\share",
            r"file:\\host\share",
            "helper::x",
            "../a:b",
            "-o:x",
            "host://share",
        ] {
            assert!(!is_network(url), "{url}");
        }
    }
}
