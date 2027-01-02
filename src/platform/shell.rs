//! Executable discovery and user-initiated "open with" actions.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::wide;

/// A program resolved to something `CreateProcessW` can start directly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub program: PathBuf,
    /// Arguments that must precede the caller's (used for `.cmd`/`.bat` shims).
    pub prefix: Vec<OsString>,
    pub is_batch: bool,
}

/// Finds `name` on PATH (or validates an explicit path), honouring Windows command shims.
pub fn resolve(name: &str) -> Option<Resolved> {
    resolve_in(name, &std::env::var_os("PATH").unwrap_or_default())
}

pub fn resolve_in(name: &str, path_var: &std::ffi::OsStr) -> Option<Resolved> {
    let given = Path::new(name);
    let explicit = given.components().count() > 1;
    let dirs: Vec<PathBuf> = if explicit {
        vec![PathBuf::new()]
    } else {
        std::env::split_paths(path_var).filter(|p| p.is_absolute()).collect()
    };
    let has_ext = given
        .extension()
        .is_some_and(|e| ["exe", "com", "cmd", "bat"].iter().any(|x| e.eq_ignore_ascii_case(x)));
    let exts: &[&str] = if has_ext { &[""] } else { &[".exe", ".com", ".cmd", ".bat"] };
    for dir in dirs {
        for ext in exts {
            let mut file = dir.join(given).into_os_string();
            file.push(ext);
            let file = PathBuf::from(file);
            if file.is_file() {
                return Some(launchable(file));
            }
        }
    }
    None
}

fn launchable(file: PathBuf) -> Resolved {
    let is_batch =
        file.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    if is_batch {
        let comspec = std::env::var_os("ComSpec")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32\cmd.exe"));
        // A line that begins with a quote loses its first and its last one when there are more than two.
        // The sign only turns off the echo. `call` would read the arguments a second time.
        let first = file.as_os_str().to_string_lossy().contains(' ').then(|| "@".into());
        let prefix = ["/d".into(), "/c".into()].into_iter().chain(first).chain([file.into_os_string()]);
        Resolved { program: comspec, prefix: prefix.collect(), is_batch }
    } else {
        Resolved { program: file, prefix: Vec::new(), is_batch }
    }
}

/// Whether cmd.exe, which reads the line of a `.cmd` or `.bat` file, leaves this argument as it is.
pub fn is_safe_for_scripts(arg: &str) -> bool {
    !arg.contains(|c: char| c.is_control() || "\"%&|<>^".contains(c))
}

/// Quotes one argument following the MSVCRT / `CommandLineToArgvW` rules.
pub fn quote_arg(arg: &str, out: &mut String) {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '"']) {
        out.push_str(arg);
        return;
    }
    out.push('"');
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                backslashes = 0;
                out.push('"');
                continue;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                backslashes = 0;
            }
        }
        if c != '\\' {
            out.push(c);
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
}

/// Arguments of a typed line, by the rules that [`quote_arg`] writes for.
pub fn split_args(line: &str) -> Vec<String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::UI::Shell::CommandLineToArgvW;
    // The first word is read by other rules, those of the name of a program.
    let line = wide(format!("x {}", line.replace(['\r', '\n'], " ")));
    let mut count = 0;
    // SAFETY: the line ends with a zero. The result holds `count` texts that also do, and is freed once.
    unsafe {
        let all = CommandLineToArgvW(line.as_ptr(), &mut count);
        if all.is_null() {
            return Vec::new();
        }
        let read = |i: usize| {
            let text = *all.add(i);
            let len = (0..).take_while(|n| *text.add(*n) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(text, len))
        };
        let args = (1..count as usize).map(read).collect();
        LocalFree(all.cast());
        args
    }
}

/// The line that [`split_args`] reads as these arguments.
pub fn join_args<'a>(args: impl IntoIterator<Item = &'a str>) -> String {
    let mut line = String::new();
    for a in args {
        if !line.is_empty() {
            line.push(' ');
        }
        quote_arg(a, &mut line);
    }
    line
}

fn shell_open(file: &std::ffi::OsStr) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let (verb, file) = (wide("open"), wide(file));
    // SAFETY: all strings are null-terminated and outlive the call.
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    r as isize > 32
}

/// Opens a directory in Explorer. Refuses anything that is not an existing directory.
pub fn open_directory(dir: &Path) -> bool {
    if !dir.is_absolute() || !dir.is_dir() {
        return false;
    }
    // With the trailing separator `tool` can never be completed to a sibling `tool.exe`.
    let mut folder = dir.as_os_str().to_owned();
    folder.push("\\");
    shell_open(&folder)
}

/// Opens a web link. Only http(s) is accepted so terminal output cannot launch programs.
pub fn open_url(url: &str) -> bool {
    is_safe_url(url) && shell_open(std::ffi::OsStr::new(url))
}

/// Whether a path names a server. Windows takes both signs, also mixed.
pub fn is_network(path: &Path) -> bool {
    matches!(path.as_os_str().as_encoded_bytes(), [b'\\' | b'/', b'\\' | b'/', ..])
}

pub fn is_safe_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://"))
        && url.len() < 2048
        && !url.chars().any(|c| c.is_control() || c.is_whitespace() || c == '"')
}

pub fn vscode() -> Option<PathBuf> {
    // `code` on PATH is a .cmd shim in `<install>/bin`; the real executable sits next to `bin`.
    let shim = resolve("code")?;
    let file = shim.prefix.last().map(PathBuf::from).unwrap_or(shim.program);
    let exe = file.parent()?.parent()?.join("Code.exe");
    exe.is_file().then_some(exe)
}

pub fn open_in_vscode(dir: &Path) -> bool {
    let Some(exe) = vscode() else { return false };
    dir.is_dir()
        && std::process::Command::new(exe)
            .arg(dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(s: &str) -> String {
        let mut o = String::new();
        quote_arg(s, &mut o);
        o
    }

    #[test]
    fn quoting_follows_windows_rules() {
        assert_eq!(q("simple"), "simple");
        assert_eq!(q(""), "\"\"");
        assert_eq!(q(r"C:\a b\"), r#""C:\a b\\""#);
        assert_eq!(q(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(q(r#"a\"b c"#), r#""a\\\"b c""#);
    }

    #[test]
    fn resolves_shims_through_cmd() {
        let dir = std::env::temp_dir().join(format!("orbit-shim-{}", super::super::uuid_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("tool.cmd"), "@echo off").unwrap();
        let r = resolve_in("tool", dir.as_os_str()).unwrap();
        assert!(r.is_batch && r.prefix.last().unwrap().to_str().unwrap().ends_with("tool.cmd"));
        std::fs::write(dir.join("tool.exe"), "").unwrap();
        assert!(!resolve_in("tool", dir.as_os_str()).unwrap().is_batch);
        assert!(resolve_in("absent", dir.as_os_str()).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_script_in_a_folder_with_a_space_gets_its_arguments() {
        use std::os::windows::process::CommandExt;
        let dir = std::env::temp_dir().join(format!("orbit shim {}", super::super::uuid_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("tool.cmd"), "@echo [%*]").unwrap();
        let r = resolve_in("tool", dir.as_os_str()).unwrap();
        let prefix: Vec<_> = r.prefix.iter().map(|a| a.to_str().unwrap()).collect();
        let run = |args: [&'static str; 2]| {
            let line = join_args(prefix.iter().copied().chain(args));
            let out = std::process::Command::new(&r.program).raw_arg(line).output().unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        };
        let all = [run(["--add-dir", r"C:\my docs"]), run(["/?", "a ^b"])];
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(all, [r#"[--add-dir "C:\my docs"]"#, r#"[/? "a ^b"]"#]);
    }

    #[test]
    fn only_web_urls_open() {
        assert!(is_safe_url("https://example.com/a?b=c"));
        for bad in ["file:///c:/x.exe", "calc.exe", "https://a b", "javascript:1", "HTTP:"] {
            assert!(!is_safe_url(bad), "{bad}");
        }
    }

    #[test]
    fn a_typed_line_and_its_arguments_are_the_same_thing() {
        let split = |line: &str| split_args(line);
        assert_eq!(split(""), [""; 0]);
        assert_eq!(split("  "), [""; 0]);
        assert_eq!(split(" run  dev "), ["run", "dev"]);
        assert_eq!(split(r#"--add-dir "C:\my files" --ide"#), ["--add-dir", r"C:\my files", "--ide"]);
        assert_eq!(split(r#"--tools "" x"#), ["--tools", "", "x"]);
        assert_eq!(split("one\ntwo"), ["one", "two"]);
        for args in [&["a b", r"C:\dir\", r"C:\my dir\", "say \"hi\"", ""][..], &["-c", "print('x')"]] {
            assert_eq!(split(&join_args(args.iter().copied())), args);
        }
    }
}
