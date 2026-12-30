//! Runs Git with a bound on time and output.

use std::fmt;
use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, sync_channel};
use std::time::Instant;

use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::{CREATE_NO_WINDOW, WaitForSingleObject};

use super::trust::git_dirs;
use crate::platform::process::Job;

/// Bytes kept of what a program writes to its error output.
const MAX_MESSAGE: usize = 4096;

/// Why a question to Git has no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The folder is not inside a repository.
    NoRepository,
    /// Its settings or layout could start programs or lead outside it, so Git was not asked.
    Untrusted,
    TimedOut,
    /// Git's own message.
    Git(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoRepository => f.write_str("No Git repository here"),
            Self::Untrusted => f.write_str("Orbit does not trust the settings or links of this repository"),
            Self::TimedOut => f.write_str("Git took too long to answer"),
            Self::Git(message) => f.write_str(message),
        }
    }
}

#[derive(Debug)]
pub(super) struct Output {
    pub bytes: Vec<u8>,
    /// Output went past the limit: the rest was dropped and the program ended.
    pub truncated: bool,
    /// Exit code, or `None` when the program was ended.
    pub code: Option<i32>,
    pub message: String,
}

impl Output {
    /// Turns any exit code but 0 into an error. An answer that was cut is still one.
    pub fn success(self) -> Result<Self, Error> {
        match self.code {
            _ if self.truncated => Ok(self),
            Some(0) => Ok(self),
            Some(code) if self.message.is_empty() => Err(Error::Git(format!("Git failed with code {code}"))),
            _ => Err(Error::Git(self.message)),
        }
    }
}

/// Git without the programs that settings can name, looking for a repository from `root`.
pub(super) fn command(root: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(root)
        .args(["--no-pager", "-c", "core.fsmonitor=false", "-c", "core.hooksPath=NUL"])
        .args(["-c", "safe.bareRepository=explicit", "-c", "credential.helper="])
        .args(["-c", "protocol.allow=never", "-c", "log.showSignature=false"])
        // `git diff` would otherwise write to the index, whatever GIT_OPTIONAL_LOCKS says.
        .args(["-c", "diff.autoRefreshIndex=false"])
        .env("GIT_NO_LAZY_FETCH", "1")
        // Never contend for the index lock with the user's own commands.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .creation_flags(CREATE_NO_WINDOW);
    // Set when Orbit was itself started by Git. They would replace parts of the repository, or hide the
    // user's settings from the check.
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_NAMESPACE",
        "GIT_PREFIX",
        "GIT_CONFIG",
        "GIT_SHALLOW_FILE",
        "GIT_GRAFT_FILE",
        "GIT_REPLACE_REF_BASE",
    ] {
        cmd.env_remove(name);
    }
    cmd
}

/// Git on the repository of `root` as [`git_dirs`] reads it, never on one found elsewhere.
pub(super) fn pinned(root: &Path) -> Result<Command, Error> {
    let (dir, _) = git_dirs(root).ok_or(Error::Untrusted)?;
    let absolute = |p: &Path| std::path::absolute(p).map_err(|e| Error::Git(e.to_string()));
    let mut cmd = command(root);
    cmd.env("GIT_DIR", absolute(&dir)?).env("GIT_WORK_TREE", absolute(root)?);
    Ok(cmd)
}

/// A program and everything it started, ended together. `git.exe` is often a launcher whose child does
/// the work, so ending the first process alone would leave the second running.
struct Tree {
    child: Child,
    job: Option<Job>,
}

impl Tree {
    fn start(cmd: &mut Command) -> std::io::Result<Self> {
        let job = Job::new().ok();
        if let Some(job) = &job {
            // SAFETY: the structure is valid for its size, and zero means no limit.
            unsafe {
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                // If Orbit itself ends, so does the program.
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                SetInformationJobObject(
                    job.raw(),
                    JobObjectExtendedLimitInformation,
                    (&raw const info).cast(),
                    size_of_val(&info) as u32,
                );
            }
        }
        let child = cmd.spawn()?;
        if let Some(job) = &job {
            // A child started before this line would outlive the time limit. Its launcher needs far longer
            // to load, and nobody waits for that child: `limited` returns all the same.
            // SAFETY: both handles are owned and open.
            unsafe { AssignProcessToJobObject(job.raw(), child.as_raw_handle()) };
        }
        Ok(Self { child, job })
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        if let Some(job) = &self.job {
            job.terminate();
        }
        let _ = self.child.kill();
    }
}

/// Reads up to `max` bytes away from the caller, who can then stop waiting. With `drain`, the rest is
/// read and dropped so that the program never blocks on a full pipe.
fn collect(source: Option<impl Read + Send + 'static>, max: usize, drain: bool) -> Receiver<Vec<u8>> {
    let (tx, rx) = sync_channel(1);
    let _ =
        std::thread::Builder::new().name("orbit-git-read".into()).stack_size(128 * 1024).spawn(move || {
            let Some(mut source) = source else { return };
            let mut bytes = Vec::new();
            let _ = source.by_ref().take(max as u64).read_to_end(&mut bytes);
            let _ = tx.send(bytes);
            if drain {
                let _ = std::io::copy(&mut source, &mut std::io::sink());
            }
        });
    rx
}

/// Runs a program on `input`, ending it and its children at `deadline` or after `max` bytes.
pub(super) fn limited(
    cmd: &mut Command,
    input: Vec<u8>,
    max: usize,
    deadline: Instant,
) -> Result<Output, Error> {
    let left = || deadline.saturating_duration_since(Instant::now());
    cmd.stdin(if input.is_empty() { Stdio::null() } else { Stdio::piped() });
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut tree = Tree::start(cmd).map_err(|e| Error::Git(format!("Git could not start: {e}")))?;
    if let Some(mut stdin) = tree.child.stdin.take() {
        // Away from the caller: a program that answers before it has read everything would block both.
        let writer = std::thread::Builder::new().name("orbit-git-write".into()).stack_size(128 * 1024);
        let _ = writer.spawn(move || stdin.write_all(&input));
    }
    let messages = collect(tree.child.stderr.take(), MAX_MESSAGE, true);
    // One byte more than allowed tells a full answer from a cut one.
    let answer = collect(tree.child.stdout.take(), max + 1, false);

    let mut bytes = answer.recv_timeout(left()).map_err(|_| Error::TimedOut)?;
    if bytes.len() > max {
        bytes.truncate(max);
        return Ok(Output { bytes, truncated: true, code: None, message: String::new() });
    }
    // SAFETY: the process handle is owned by `tree`.
    let ended = unsafe { WaitForSingleObject(tree.child.as_raw_handle(), left().as_millis() as u32) };
    if ended != WAIT_OBJECT_0 {
        return Err(Error::TimedOut);
    }
    let code = tree.child.wait().ok().and_then(|s| s.code());
    let message = messages.recv_timeout(left()).unwrap_or_default();
    let message = String::from_utf8_lossy(&message).trim().to_owned();
    Ok(Output { bytes, truncated: false, code, message })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn cmd(script: &str) -> Command {
        let mut c = Command::new("cmd");
        c.args(["/d", "/c", script]);
        c
    }

    fn soon() -> Instant {
        Instant::now() + Duration::from_secs(60)
    }

    #[test]
    fn output_and_exit_code_are_returned() {
        let out = limited(&mut cmd("echo hello& echo oops>&2& exit 3"), Vec::new(), 100, soon()).unwrap();
        assert_eq!(String::from_utf8_lossy(&out.bytes).trim(), "hello");
        assert_eq!((out.truncated, out.code, out.message.as_str()), (false, Some(3), "oops"));
    }

    #[test]
    fn a_program_that_never_ends_is_stopped_with_its_children() {
        let dir = std::env::temp_dir().join(format!("orbit-slow-{}", crate::platform::uuid_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        // The work happens in a child that keeps the pipe open, as with Git behind its launcher.
        let work = "@for /l %%i in (0,0,1) do @(echo x>>beats & ping -n 1 127.0.0.1 >nul)";
        std::fs::write(dir.join("work.cmd"), work).unwrap();
        let beats = || std::fs::metadata(dir.join("beats")).map_or(0, |m| m.len());
        let mut launcher = cmd(r"cmd /d /c .\work.cmd");
        let result =
            limited(launcher.current_dir(&dir), Vec::new(), 100, Instant::now() + Duration::from_secs(3));
        assert_eq!(result.err(), Some(Error::TimedOut));
        let before = beats();
        assert!(before > 0, "the child never started");
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!(beats(), before, "the child went on after the time limit");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn endless_output_is_cut_at_the_limit() {
        let out = limited(&mut cmd("for /l %i in (0,0,1) do @echo line"), Vec::new(), 1000, soon()).unwrap();
        assert_eq!((out.bytes.len(), out.truncated, out.code), (1000, true, None));
    }

    #[test]
    fn a_flood_of_messages_does_not_block_the_program() {
        let file = std::env::temp_dir().join(format!("orbit-flood-{}", crate::platform::uuid_v4()));
        std::fs::write(&file, "warning\n".repeat(100_000)).unwrap();
        let out =
            limited(&mut cmd(&format!("type {}>&2& echo done", file.display())), Vec::new(), 100, soon())
                .unwrap();
        assert_eq!(String::from_utf8_lossy(&out.bytes).trim(), "done");
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn input_larger_than_a_pipe_goes_through() {
        let input = "line\r\n".repeat(100_000).into_bytes();
        let out = limited(&mut cmd("findstr /r ^^"), input.clone(), input.len(), soon()).unwrap();
        assert!(out.bytes == input, "{} bytes, code {:?}, {}", out.bytes.len(), out.code, out.message);
    }

    #[test]
    fn a_missing_program_is_reported() {
        let result = limited(&mut Command::new("orbit-no-such-program"), Vec::new(), 100, soon());
        assert!(matches!(result, Err(Error::Git(m)) if m.starts_with("Git could not start")));
    }
}
