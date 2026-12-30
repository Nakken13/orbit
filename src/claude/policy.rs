//! Finds out whether Claude Code settings turn off the hooks Orbit depends on.
//!
//! Without this a session with hooks disabled looks like one that never started. Only the keys that
//! decide it are read, and nothing is ever written. Policies delivered by a server cannot be seen
//! from here: those sessions become Unknown when no event arrives.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
};

use crate::platform::wide;

const MAX_FILE: u64 = 4 * 1024 * 1024;

/// Folders holding the settings files that apply to one session.
#[derive(Clone, Debug)]
pub struct Locations {
    project: PathBuf,
    user: PathBuf,
    policies: bool,
}

impl Locations {
    /// `env` holds the changes made to the inherited environment, as in `pty::Command`.
    pub fn new(cwd: Option<&Path>, env: &BTreeMap<String, Option<String>>) -> Option<Self> {
        // Windows ignores the case of variable names, and so does the launch.
        let var = |name: &str| match env.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)) {
            Some((_, changed)) => changed.clone().map(PathBuf::from),
            None => std::env::var_os(name).map(PathBuf::from),
        };
        let project = match cwd {
            Some(d) => d.to_owned(),
            None => std::env::current_dir().ok()?,
        };
        let user = var("CLAUDE_CONFIG_DIR")
            .filter(|p| !p.as_os_str().is_empty())
            .or_else(|| Some(var("USERPROFILE")?.join(".claude")))?;
        Some(Self { project: project.join(".claude"), user, policies: true })
    }

    /// Where Claude Code keeps the transcripts of its sessions, one folder per project.
    pub fn transcripts(&self) -> PathBuf {
        self.user.join("projects")
    }

    /// Leaves this computer's policies out, for tests whose result must not depend on them.
    pub fn without_policies(self) -> Self {
        Self { policies: false, ..self }
    }
}

/// Why Orbit's hooks will not run, or `None` when nothing readable turns them off. Reads files.
pub fn hooks_off(at: &Locations) -> Option<&'static str> {
    let (admin, fallback) = if at.policies {
        let files = std::env::var_os("ProgramFiles").unwrap_or_else(|| r"C:\Program Files".into());
        let files = managed_files(&Path::new(&files).join("ClaudeCode"));
        (vec![registry(HKEY_LOCAL_MACHINE), files], registry(HKEY_CURRENT_USER))
    } else {
        (Vec::new(), Value::Null)
    };
    decide(
        &admin,
        &fallback,
        [
            read(&at.project.join("settings.local.json")),
            read(&at.project.join("settings.json")),
            read(&at.user.join("settings.json")),
        ],
    )
}

/// Applies the documented precedence. `admin` is ranked highest first; `fallback` is the
/// user-writable policy, used only when no administrator source exists. `files` are the local,
/// project and user settings.
fn decide(admin: &[Value], fallback: &Value, files: [Value; 3]) -> Option<&'static str> {
    const MERGE: &str = "managedSourcesBehavior";
    let has_policy = |v: &Value| {
        v.as_object().is_some_and(|o| {
            o.iter().any(|(k, v)| k != MERGE && k != "wslInheritsWindowsSettings" && !v.is_null())
        })
    };
    let merge = admin
        .iter()
        .find(|v| has_policy(v) || v.get(MERGE).is_some())
        .is_some_and(|v| v[MERGE].as_str() == Some("merge"));
    let mut managed: Vec<&Value> = admin.iter().filter(|v| has_policy(v)).collect();
    if managed.is_empty() {
        managed.push(fallback);
    } else if !merge {
        managed.truncate(1);
    }
    let disabled = |v: &Value| v["disableAllHooks"].as_bool();
    let by_policy = managed.iter().find_map(|v| disabled(v));
    if by_policy == Some(true) {
        return Some("Hooks are turned off by your organization");
    }
    // Claude Code reads an invalid value of a restricting key as the restriction itself, but drops an
    // invalid `disableAllHooks`.
    let restricts = |v: &Value| !v.is_null() && *v != Value::Bool(false) && v != "false";
    if managed.iter().any(|v| restricts(&v["allowManagedHooksOnly"])) {
        return Some("Your organization allows only its own hooks");
    }
    if by_policy.is_some() {
        return None;
    }
    let reasons = [
        "Hooks are turned off in this project's local Claude settings",
        "Hooks are turned off in this project's Claude settings",
        "Hooks are turned off in your Claude settings",
    ];
    let (off, reason) = files.iter().zip(reasons).find_map(|(v, r)| Some((disabled(v)?, r)))?;
    off.then_some(reason)
}

/// `Null` for anything missing or unreadable, which then decides nothing.
fn read(path: &Path) -> Value {
    let mut text = Vec::new();
    let read = std::fs::File::open(path).and_then(|f| f.take(MAX_FILE).read_to_end(&mut text));
    if read.is_err() {
        return Value::Null;
    }
    serde_json::from_slice(text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&text)).unwrap_or_default()
}

/// `managed-settings.json`, then `managed-settings.d/*.json` by name; later values win.
fn managed_files(dir: &Path) -> Value {
    let mut parts: Vec<PathBuf> = std::fs::read_dir(dir.join("managed-settings.d"))
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    parts.retain(|p| {
        p.extension().is_some_and(|e| e == "json")
            && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))
    });
    parts.sort();
    parts.insert(0, dir.join("managed-settings.json"));
    let mut all = serde_json::Map::new();
    for part in parts {
        if let Value::Object(o) = read(&part) {
            all.extend(o);
        }
    }
    Value::Object(all)
}

fn registry(root: HKEY) -> Value {
    let (key, name) = (wide(r"SOFTWARE\Policies\ClaudeCode"), wide("Settings"));
    let mut buf: Vec<u16> = Vec::new();
    // The value can grow between the two calls; one more round is enough in practice.
    for _ in 0..3 {
        let mut size = (buf.len() * 2) as u32;
        let out = if buf.is_empty() { std::ptr::null_mut() } else { buf.as_mut_ptr().cast() };
        // SAFETY: null-terminated names; `size` is the byte length of `buf`, updated by the call.
        let status = unsafe {
            let kind = std::ptr::null_mut();
            RegGetValueW(root, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, kind, out, &mut size)
        };
        if u64::from(size) > MAX_FILE {
            break;
        }
        match status {
            0 if !buf.is_empty() => {
                let text = String::from_utf16_lossy(&buf[..size as usize / 2]);
                return serde_json::from_str(text.trim_end_matches('\0')).unwrap_or_default();
            }
            // Success without a buffer, or ERROR_MORE_DATA: `size` says what is needed.
            0 | 234 => buf.resize((size as usize).div_ceil(2).max(1), 0),
            _ => break,
        }
    }
    Value::Null
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn files(local: Value, project: Value, user: Value) -> Option<&'static str> {
        decide(&[], &Value::Null, [local, project, user])
    }

    #[test]
    fn the_closest_settings_file_decides() {
        let (on, off, unset) =
            (json!({"disableAllHooks": false}), json!({"disableAllHooks": true}), json!({"model": "opus"}));
        assert_eq!(files(Value::Null, Value::Null, Value::Null), None);
        assert_eq!(files(unset.clone(), unset.clone(), unset.clone()), None);
        assert!(files(unset.clone(), unset.clone(), off.clone()).unwrap().contains("in your Claude"));
        assert!(files(unset.clone(), off.clone(), on.clone()).unwrap().contains("this project's Claude"));
        assert!(files(off.clone(), on.clone(), on.clone()).unwrap().contains("local"));
        assert_eq!(files(unset, on, off), None, "a project may turn hooks back on");
        assert_eq!(files(json!({"disableAllHooks": "true"}), json!([1]), json!(3)), None, "wrong types");
    }

    #[test]
    fn managed_settings_win_over_every_file() {
        let none = || [Value::Null, Value::Null, Value::Null];
        let user_off = || [Value::Null, Value::Null, json!({"disableAllHooks": true})];
        let (off, only) = (json!({"disableAllHooks": true}), json!({"allowManagedHooksOnly": true}));
        assert!(decide(&[off], &Value::Null, none()).unwrap().contains("turned off by"));
        assert!(decide(std::slice::from_ref(&only), &Value::Null, none()).unwrap().contains("only its own"));
        assert_eq!(decide(&[json!({"disableAllHooks": false})], &Value::Null, user_off()), None);

        for (value, blocked) in [(json!("true"), true), (json!(1), true), (json!("false"), false)] {
            let policy = [json!({"allowManagedHooksOnly": value})];
            assert_eq!(decide(&policy, &Value::Null, none()).is_some(), blocked, "{policy:?}");
        }
        assert_eq!(decide(&[json!({"disableAllHooks": "true"})], &Value::Null, none()), None);

        // The first source with a policy key hides the others, unless it asks for a merge.
        let other = json!({"model": "opus"});
        assert_eq!(decide(&[other.clone(), only.clone()], &Value::Null, none()), None);
        let merge = json!({"managedSourcesBehavior": "merge", "model": "opus"});
        assert!(decide(&[merge, only.clone()], &Value::Null, none()).is_some());
        let control_only = json!({"managedSourcesBehavior": "first-wins"});
        assert!(decide(&[control_only, only.clone()], &Value::Null, none()).is_some());

        // The user-writable policy counts only when no administrator source exists.
        assert!(decide(&[Value::Null, json!({})], &only, none()).is_some());
        assert_eq!(decide(&[other], &only, none()), None);
    }

    #[test]
    fn managed_drop_ins_apply_in_order() {
        let dir = std::env::temp_dir().join(format!("orbit-policy-{}", crate::platform::uuid_v4()));
        let parts = dir.join("managed-settings.d");
        std::fs::create_dir_all(&parts).unwrap();
        std::fs::write(dir.join("managed-settings.json"), "\u{feff}{\"disableAllHooks\": true}").unwrap();
        assert_eq!(managed_files(&dir)["disableAllHooks"], true);
        std::fs::write(parts.join("20-b.json"), r#"{"disableAllHooks": false}"#).unwrap();
        std::fs::write(parts.join("10-a.json"), r#"{"disableAllHooks": true, "a": 1}"#).unwrap();
        std::fs::write(parts.join("30-broken.json"), "{").unwrap();
        std::fs::write(parts.join(".40-hidden.json"), r#"{"disableAllHooks": true}"#).unwrap();
        std::fs::write(parts.join("50-note.txt"), r#"{"disableAllHooks": true}"#).unwrap();
        let all = managed_files(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((&all["disableAllHooks"], &all["a"]), (&json!(false), &json!(1)));
    }

    #[test]
    fn the_session_environment_moves_the_user_folder() {
        let env = |v: Option<&str>| BTreeMap::from([("CLAUDE_CONFIG_DIR".into(), v.map(Into::into))]);
        let at = Locations::new(Some(Path::new(r"C:\p")), &env(Some(r"D:\cfg"))).unwrap();
        assert_eq!(at.transcripts(), PathBuf::from(r"D:\cfg\projects"));
        assert_eq!((at.project, at.user), (r"C:\p\.claude".into(), PathBuf::from(r"D:\cfg")));
        let lower = BTreeMap::from([("claude_config_dir".into(), Some(r"D:\cfg".into()))]);
        assert_eq!(Locations::new(None, &lower).unwrap().user, PathBuf::from(r"D:\cfg"));
        let at = Locations::new(Some(Path::new(r"C:\p")), &env(None)).unwrap();
        assert!(at.user.ends_with(".claude"));
    }
}
