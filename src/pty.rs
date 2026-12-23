//! Windows pseudoconsole (ConPTY) and the process attached to it.
//!
//! Each PTY uses three small threads: one blocks on output, one drains the input queue and one
//! waits for the process to exit. None of them ever blocks the UI.

use std::collections::{BTreeMap, VecDeque};
use std::ffi::{OsStr, OsString};
use std::io;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use windows_sys::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows_sys::Win32::System::Console::{
    COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole,
};
use windows_sys::Win32::System::Pipes::{CreatePipe, PeekNamedPipe};
use windows_sys::Win32::System::Threading::*;

use crate::platform::process::Job;
use crate::platform::shell::quote_arg;
use crate::platform::{Handle, wide};

/// Input that a stalled program may leave queued before Orbit refuses more.
const MAX_QUEUED_INPUT: usize = 16 * 1024 * 1024;
const IO_STACK: usize = 128 * 1024;
const PARSE_STACK: usize = 512 * 1024;

#[derive(Clone, Debug, Default)]
pub struct Command {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub cwd: Option<PathBuf>,
    /// Added to (or, with `None`, removed from) the inherited environment.
    pub env: BTreeMap<String, Option<String>>,
}

/// Receives output and lifecycle events. Called on PTY threads.
pub trait PtySink: Send + 'static {
    fn output(&mut self, bytes: &[u8]);
    /// Deadline after which `flush` must run even without new output.
    fn deadline(&self) -> Option<Instant> {
        None
    }
    fn flush(&mut self) {}
    /// All output has been delivered.
    fn closed(&mut self) {}
}

struct Input {
    queue: VecDeque<u8>,
    closed: bool,
}

struct Shared {
    console: Mutex<Option<HPCON>>,
    input: Mutex<Input>,
    input_ready: Condvar,
    exit_code: Mutex<Option<u32>>,
    process: Handle,
    pid: u32,
    job: Job,
}

/// Handle to a running pseudoconsole. Dropping it closes the console gracefully.
pub struct Pty {
    shared: Arc<Shared>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct InputRejected;

impl Pty {
    pub fn spawn(
        command: &Command,
        cols: u16,
        rows: u16,
        sink: impl PtySink,
        on_exit: impl FnOnce(u32) + Send + 'static,
    ) -> io::Result<Self> {
        if let Some(cwd) = &command.cwd
            && !cwd.is_dir()
        {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("Folder not found: {}", cwd.display()),
            ));
        }
        restore_ctrl_c();
        let (in_read, in_write) = pipe()?;
        let (out_read, out_write) = pipe()?;
        let mut console: HPCON = 0;
        // SAFETY: valid pipe handles; the console handle is owned by `Shared`.
        let hr = unsafe {
            CreatePseudoConsole(
                coord(cols, rows),
                in_read.raw(),
                out_write.raw(),
                0,
                &mut console,
            )
        };
        if hr < 0 {
            return Err(io::Error::from_raw_os_error(hr));
        }
        // The console duplicated these ends.
        drop((in_read, out_write));

        let job = Job::new()?;
        let (process, pid) = match create_process(command, console, &job) {
            Ok(p) => p,
            Err(e) => {
                // SAFETY: closing the console we just created. Nothing is attached to it.
                unsafe { ClosePseudoConsole(console) };
                return Err(e);
            }
        };
        let shared = Arc::new(Shared {
            console: Mutex::new(Some(console)),
            input: Mutex::new(Input {
                queue: VecDeque::new(),
                closed: false,
            }),
            input_ready: Condvar::new(),
            exit_code: Mutex::new(None),
            process,
            pid,
            job,
        });
        thread("orbit-pty-read", PARSE_STACK, move || {
            read_loop(&out_read, sink)
        })?;
        let s = shared.clone();
        thread("orbit-pty-write", IO_STACK, move || write_loop(&s, &in_write))?;
        let s = shared.clone();
        thread("orbit-pty-wait", IO_STACK, move || {
            // SAFETY: the process handle lives in `s`.
            let code = unsafe {
                WaitForSingleObject(s.process.raw(), INFINITE);
                let mut code = 0;
                GetExitCodeProcess(s.process.raw(), &mut code);
                code
            };
            *s.exit_code.lock() = Some(code);
            s.close_input();
            // Flushes remaining output, then breaks the output pipe so the reader ends.
            s.close_console();
            on_exit(code);
        })?;
        Ok(Self { shared })
    }

    /// Queues input without ever blocking.
    pub fn write(&self, bytes: &[u8]) -> Result<(), InputRejected> {
        let mut input = self.shared.input.lock();
        if input.closed || input.queue.len() + bytes.len() > MAX_QUEUED_INPUT {
            return Err(InputRejected);
        }
        input.queue.extend(bytes);
        self.shared.input_ready.notify_one();
        Ok(())
    }

    pub fn writer(&self) -> PtyWriter {
        PtyWriter(Arc::downgrade(&self.shared))
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        if let Some(console) = *self.shared.console.lock() {
            // SAFETY: the console is open while we hold the lock.
            unsafe { ResizePseudoConsole(console, coord(cols, rows)) };
        }
    }

    pub fn pid(&self) -> u32 {
        self.shared.pid
    }

    pub fn exit_code(&self) -> Option<u32> {
        *self.shared.exit_code.lock()
    }

    pub fn is_running(&self) -> bool {
        self.exit_code().is_none()
    }

    pub fn process_ids(&self) -> Vec<u32> {
        self.shared.job.pids()
    }

    /// Whether `pid` descends from this terminal.
    pub fn owns_process(&self, pid: u32) -> bool {
        self.shared.job.contains(pid)
    }

    pub fn owner_check(&self) -> OwnerCheck {
        OwnerCheck(Arc::downgrade(&self.shared))
    }

    /// Closes the console: attached programs get `CTRL_CLOSE_EVENT` and may clean up. If the
    /// terminal's own process is still alive after `grace`, only that process is terminated.
    pub fn close(&self, grace: Duration) {
        let s = self.shared.clone();
        if s.exit_code.lock().is_some() {
            return;
        }
        let _ = thread("orbit-pty-close", IO_STACK, move || {
            s.close_input();
            s.close_console();
            // SAFETY: the handle is owned by `s`; termination targets only our direct child.
            unsafe {
                if WaitForSingleObject(s.process.raw(), grace.as_millis() as u32) == WAIT_TIMEOUT {
                    TerminateProcess(s.process.raw(), 1);
                }
            }
        });
    }

    /// Terminates the complete process tree. Requires explicit user confirmation.
    pub fn kill_tree(&self) {
        self.shared.job.terminate();
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.close(Duration::from_secs(5));
    }
}

/// Weak input handle for terminal replies (device attributes, cursor reports).
#[derive(Clone)]
pub struct PtyWriter(std::sync::Weak<Shared>);

impl PtyWriter {
    pub fn write(&self, bytes: &[u8]) {
        if let Some(s) = self.0.upgrade() {
            let mut input = s.input.lock();
            if !input.closed && input.queue.len() + bytes.len() <= MAX_QUEUED_INPUT {
                input.queue.extend(bytes);
                s.input_ready.notify_one();
            }
        }
    }
}

/// Weak handle used to authenticate hook processes.
#[derive(Clone)]
pub struct OwnerCheck(std::sync::Weak<Shared>);

impl OwnerCheck {
    pub fn owns(&self, pid: u32) -> bool {
        self.0.upgrade().is_some_and(|s| s.job.contains(pid))
    }
}

impl Shared {
    fn close_console(&self) {
        let console = self.console.lock().take();
        if let Some(console) = console {
            // SAFETY: `take` guarantees a single close.
            unsafe { ClosePseudoConsole(console) };
        }
    }

    fn close_input(&self) {
        self.input.lock().closed = true;
        self.input_ready.notify_all();
    }
}

/// "Ignore Ctrl+C" is inherited by child processes. If whatever launched Orbit had it set, Ctrl+C
/// would be dead in every terminal, so clear it before the first spawn.
fn restore_ctrl_c() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    // SAFETY: a null handler with FALSE only restores default processing.
    ONCE.call_once(|| unsafe {
        windows_sys::Win32::System::Console::SetConsoleCtrlHandler(None, 0);
    });
}

fn thread(name: &str, stack: usize, f: impl FnOnce() + Send + 'static) -> io::Result<()> {
    std::thread::Builder::new()
        .name(name.into())
        .stack_size(stack)
        .spawn(f)
        .map(drop)
}

fn coord(cols: u16, rows: u16) -> COORD {
    COORD {
        X: cols.clamp(2, 1000) as i16,
        Y: rows.clamp(1, 1000) as i16,
    }
}

fn pipe() -> io::Result<(Handle, Handle)> {
    let (mut r, mut w) = (null_mut(), null_mut());
    // SAFETY: valid out-parameters. Handles are not inheritable.
    if unsafe { CreatePipe(&mut r, &mut w, null(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((Handle::new(r).unwrap(), Handle::new(w).unwrap()))
}

fn read_loop(pipe: &Handle, mut sink: impl PtySink) {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        // A synchronized update may be open: wait for more bytes only until its deadline.
        while let Some(deadline) = sink.deadline() {
            let mut available = 0;
            // SAFETY: only the byte count is requested.
            let ok = unsafe {
                PeekNamedPipe(
                    pipe.raw(),
                    null_mut(),
                    0,
                    null_mut(),
                    &mut available,
                    null_mut(),
                )
            };
            if ok == 0 || available > 0 {
                break;
            }
            if Instant::now() >= deadline {
                sink.flush();
                break;
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        let mut n = 0;
        // SAFETY: the buffer is valid for its length.
        let ok = unsafe {
            ReadFile(
                pipe.raw(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut n,
                null_mut(),
            )
        };
        if ok == 0 {
            break;
        }
        if n > 0 {
            sink.output(&buf[..n as usize]);
        }
    }
    sink.flush();
    sink.closed();
}

fn write_loop(shared: &Shared, pipe: &Handle) {
    let mut chunk = Vec::with_capacity(4096);
    loop {
        {
            let mut input = shared.input.lock();
            while input.queue.is_empty() {
                if input.closed {
                    return;
                }
                shared.input_ready.wait(&mut input);
            }
            let n = input.queue.len().min(4096);
            chunk.clear();
            chunk.extend(input.queue.drain(..n));
        }
        let mut rest = &chunk[..];
        while !rest.is_empty() {
            let mut n = 0;
            // SAFETY: `rest` is valid for its length.
            let ok = unsafe {
                WriteFile(
                    pipe.raw(),
                    rest.as_ptr(),
                    rest.len() as u32,
                    &mut n,
                    null_mut(),
                )
            };
            if ok == 0 {
                return;
            }
            rest = &rest[n as usize..];
        }
    }
}

fn command_line(command: &Command) -> Vec<u16> {
    let mut line = String::new();
    quote_arg(&command.program.to_string_lossy(), &mut line);
    for a in &command.args {
        line.push(' ');
        quote_arg(&a.to_string_lossy(), &mut line);
    }
    wide(line)
}

/// Builds a sorted, case-insensitive environment block with overrides applied.
fn environment(overrides: &BTreeMap<String, Option<String>>) -> Vec<u16> {
    let mut vars: BTreeMap<String, (OsString, OsString)> = std::env::vars_os()
        .map(|(k, v)| (k.to_string_lossy().to_uppercase(), (k, v)))
        .collect();
    for (k, v) in overrides {
        let key = k.to_uppercase();
        match v {
            Some(v) => vars.insert(key, (k.into(), v.into())),
            None => vars.remove(&key),
        };
    }
    let mut block = Vec::new();
    for (k, v) in vars.values() {
        block.extend(k.encode_wide());
        block.extend(OsStr::new("=").encode_wide());
        block.extend(v.encode_wide());
        block.push(0);
    }
    block.push(0);
    block
}

fn create_process(command: &Command, console: HPCON, job: &Job) -> io::Result<(Handle, u32)> {
    let mut line = command_line(command);
    let env = environment(&command.env);
    let cwd = command.cwd.as_deref().map(|p: &Path| wide(p));
    // SAFETY: the attribute list buffer is sized by the API and outlives CreateProcessW, as do all
    // strings and the job handle array.
    unsafe {
        let mut size = 0;
        InitializeProcThreadAttributeList(null_mut(), 2, 0, &mut size);
        let mut storage = vec![0usize; size.div_ceil(size_of::<usize>())];
        let list: LPPROC_THREAD_ATTRIBUTE_LIST = storage.as_mut_ptr().cast();
        if InitializeProcThreadAttributeList(list, 2, 0, &mut size) == 0 {
            return Err(io::Error::last_os_error());
        }
        let jobs = [job.raw()];
        let ok = UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
            console as *const _,
            size_of::<HPCON>(),
            null_mut(),
            null(),
        ) != 0
            && UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_JOB_LIST as usize,
                jobs.as_ptr().cast(),
                size_of_val(&jobs),
                null_mut(),
                null(),
            ) != 0;
        let mut result = Err(io::Error::last_os_error());
        if ok {
            let mut si: STARTUPINFOEXW = zeroed();
            si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
            // Null standard handles: never leak Orbit's own redirected streams to the child.
            si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            si.lpAttributeList = list;
            let mut pi: PROCESS_INFORMATION = zeroed();
            let created = CreateProcessW(
                null(),
                line.as_mut_ptr(),
                null(),
                null(),
                0,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
                env.as_ptr().cast(),
                cwd.as_ref().map_or(null(), |c| c.as_ptr()),
                &si.StartupInfo,
                &mut pi,
            );
            result = if created == 0 {
                Err(io::Error::last_os_error())
            } else {
                drop(Handle::new(pi.hThread));
                Ok((Handle::new(pi.hProcess).unwrap(), pi.dwProcessId))
            };
        }
        DeleteProcThreadAttributeList(list);
        result
    }
}

/// Waits until `pid` is gone, for tests and shutdown.
pub fn wait_for_exit(pty: &Pty, timeout: Duration) -> bool {
    // SAFETY: the handle is owned by the PTY.
    unsafe {
        WaitForSingleObject(pty.shared.process.raw(), timeout.as_millis() as u32) == WAIT_OBJECT_0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_overrides_are_case_insensitive() {
        let mut o = BTreeMap::new();
        o.insert("path".to_string(), Some("X".to_string()));
        o.insert("SystemRoot".to_string(), None);
        let block = String::from_utf16(&environment(&o)).unwrap();
        let vars: Vec<&str> = block.split('\0').filter(|s| !s.is_empty()).collect();
        assert_eq!(
            vars.iter()
                .filter(|v| v.to_uppercase().starts_with("PATH="))
                .collect::<Vec<_>>(),
            [&"path=X"]
        );
        assert!(!vars.iter().any(|v| v.to_uppercase().starts_with("SYSTEMROOT=")));
        assert!(block.ends_with("\0\0"));
    }
}
