//! Receives hook events and owns the agent state of every running Claude terminal.
//!
//! Events are processed on pipe threads, so attention keeps working while the window is minimized
//! and never waits for a frame.

use std::collections::HashMap;
use std::io;
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use windows_sys::Win32::Foundation::{ERROR_PIPE_CONNECTED, GetLastError, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FlushFileBuffers, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
};
use windows_sys::Win32::System::Pipes::*;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use super::bridge::{ENV_PIPE, ENV_TERMINAL, ENV_TOKEN, HookEvent, MAX_MESSAGE};
use super::feed::Feed;
use super::policy::{self, Locations};
use super::state::{AgentState, Change, Snapshot, Tracker};
use crate::platform::{Handle, filetime_now, random_hex, wide};
use crate::pty::OwnerCheck;
use crate::terminal::Waker;

const WORKERS: usize = 3;
/// Requests answered within this time (by a rule or another hook) never produce a toast.
const TOAST_DELAY_MS: u64 = 1500;
/// Time left to Claude Code to apply a settings change after announcing it.
const RELOAD_DELAY: Duration = Duration::from_millis(1500);
/// Tools start and end many times per second. Their activity is shown with durations in seconds.
const DETAIL_DELAY: Duration = Duration::from_secs(1);

struct Entry {
    token: String,
    name: String,
    owner: Option<OwnerCheck>,
    settings: Option<Locations>,
    /// Result of the last reading of the settings.
    verdict: Option<&'static str>,
    /// A reading is already scheduled.
    checking: bool,
    tracker: Tracker,
    acknowledged: u64,
    snoozed_until_ms: u64,
    notified: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentView {
    pub snapshot: Snapshot,
    pub acknowledged: bool,
    /// Time left before the alert comes back.
    pub snoozed: Option<Duration>,
}

/// Shows a notification: title, body, tag.
type Toaster = Box<dyn Fn(&str, &str, &str) + Send + Sync>;

pub struct Hub {
    entries: Mutex<HashMap<String, Entry>>,
    due: Mutex<Vec<(u64, String, u64)>>,
    due_ready: Condvar,
    start: Instant,
    pipe: String,
    waker: Arc<dyn Waker>,
    toaster: Toaster,
    /// What happened in every session, whether or not it changed what is shown.
    pub feed: Feed,
    pub notify_actions: AtomicBool,
    pub notify_finished: AtomicBool,
    pub window_focused: AtomicBool,
    pub accepted: AtomicU32,
    pub rejected: AtomicU32,
}

impl Hub {
    pub fn start(
        waker: Arc<dyn Waker>,
        toaster: impl Fn(&str, &str, &str) + Send + Sync + 'static,
    ) -> io::Result<Arc<Self>> {
        let hub = Arc::new(Self {
            entries: Mutex::default(),
            due: Mutex::default(),
            due_ready: Condvar::new(),
            start: Instant::now(),
            pipe: format!(r"\\.\pipe\orbit-{}-{}", std::process::id(), random_hex::<8>()),
            waker,
            toaster: Box::new(toaster),
            feed: Feed::default(),
            notify_actions: AtomicBool::new(true),
            notify_finished: AtomicBool::new(true),
            window_focused: AtomicBool::new(true),
            accepted: AtomicU32::new(0),
            rejected: AtomicU32::new(0),
        });
        for i in 0..WORKERS {
            let pipe = create_pipe(&hub.pipe, i == 0)?;
            let hub = hub.clone();
            std::thread::Builder::new()
                .name("orbit-hooks".into())
                .stack_size(128 * 1024)
                .spawn(move || hub.serve(&pipe))?;
        }
        let h = hub.clone();
        std::thread::Builder::new()
            .name("orbit-toasts".into())
            .stack_size(512 * 1024)
            .spawn(move || h.toast_loop())?;
        Ok(hub)
    }

    pub fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    /// Registers a terminal and returns the variables its process needs.
    pub fn register(
        &self,
        terminal: &str,
        name: &str,
        session: Option<String>,
        integrated: bool,
    ) -> Vec<(String, String)> {
        let token = random_hex::<16>();
        let env = [(ENV_PIPE, &self.pipe), (ENV_TERMINAL, &terminal.to_owned()), (ENV_TOKEN, &token)]
            .map(|(k, v)| (k.to_owned(), v.clone()))
            .to_vec();
        let entry = Entry {
            token,
            name: name.to_owned(),
            owner: None,
            settings: None,
            verdict: None,
            checking: false,
            tracker: Tracker::new(session, integrated, self.now_ms()),
            acknowledged: 0,
            snoozed_until_ms: 0,
            notified: 0,
        };
        let mut entries = self.entries.lock();
        if let Some(mut replaced) = entries.insert(terminal.to_owned(), entry) {
            self.end(terminal, &mut replaced.tracker);
        }
        env
    }

    pub fn set_owner(&self, terminal: &str, owner: OwnerCheck) {
        if let Some(e) = self.entries.lock().get_mut(terminal) {
            e.owner = Some(owner);
        }
    }

    /// Explains a session whose settings keep Orbit's hooks from running, instead of waiting for events
    /// that will never come. Returns at once.
    pub fn check_settings(self: &Arc<Self>, terminal: &str, at: Option<Locations>) {
        if let Some(e) = self.entries.lock().get_mut(terminal) {
            e.settings = at;
        }
        self.read_settings(terminal, false);
    }

    /// Reads the files on a thread of its own: a slow network folder must delay neither the window nor
    /// the hooks of other sessions.
    fn read_settings(self: &Arc<Self>, terminal: &str, changed: bool) {
        let (hub, terminal) = (self.clone(), terminal.to_owned());
        let _ = std::thread::Builder::new().name("orbit-settings".into()).spawn(move || {
            if changed {
                std::thread::sleep(RELOAD_DELAY);
            }
            let settings = hub.entries.lock().get_mut(&terminal).and_then(|e| {
                e.checking = false;
                e.settings.clone()
            });
            let Some(settings) = settings else { return };
            let verdict = policy::hooks_off(&settings);
            let (at, now) = (if changed { filetime_now() } else { 0 }, hub.now_ms());
            let shown = hub.entries.lock().get_mut(&terminal).is_some_and(|e| {
                // The event behind this check proves an unchanged verdict wrong.
                let known = std::mem::replace(&mut e.verdict, verdict) == verdict;
                verdict.is_some_and(|reason| {
                    !known && hub.change(&terminal, &mut e.tracker, |t| t.hooks_off(reason, at, now))
                })
            });
            if shown {
                hub.waker.wake(Duration::ZERO);
            }
        });
    }

    pub fn rename(&self, terminal: &str, name: &str) {
        if let Some(e) = self.entries.lock().get_mut(terminal) {
            name.clone_into(&mut e.name);
        }
    }

    pub fn remove(&self, terminal: &str) {
        let mut entries = self.entries.lock();
        if let Some(mut e) = entries.remove(terminal) {
            self.end(terminal, &mut e.tracker);
        }
    }

    /// Changes a tracker and publishes what it tells. Called under the lock of the entries, so that events
    /// of one session stay in order.
    fn change<R>(&self, terminal: &str, t: &mut Tracker, f: impl FnOnce(&mut Tracker) -> R) -> R {
        let result = f(t);
        self.feed.push(terminal, t.take_events());
        result
    }

    /// The run behind this tracker is over.
    fn end(&self, terminal: &str, t: &mut Tracker) {
        self.change(terminal, t, |t| t.exited(filetime_now(), self.now_ms()));
    }

    pub fn view(&self, terminal: &str) -> Option<AgentView> {
        let now = self.now_ms();
        let mut entries = self.entries.lock();
        let e = entries.get_mut(terminal)?;
        e.tracker.startup_timeout(now);
        e.tracker.activity_timeout(now);
        let snapshot = e.tracker.snapshot();
        Some(AgentView {
            acknowledged: e.acknowledged >= snapshot.epoch,
            snoozed: e.snoozed_until_ms.checked_sub(now).filter(|left| *left > 0).map(Duration::from_millis),
            snapshot,
        })
    }

    /// Hides the current alert. The agent's state is untouched: a pending permission stays pending.
    pub fn acknowledge(&self, terminal: &str) {
        if let Some(e) = self.entries.lock().get_mut(terminal) {
            e.acknowledged = e.tracker.snapshot().epoch;
        }
    }

    pub fn snooze(&self, terminal: &str, for_ms: u64) {
        let until = self.now_ms() + for_ms;
        if let Some(e) = self.entries.lock().get_mut(terminal) {
            e.snoozed_until_ms = until;
        }
        self.waker.wake(Duration::from_millis(for_ms));
    }

    /// The user looked at this terminal.
    pub fn seen(&self, terminal: &str) {
        let now = self.now_ms();
        if let Some(e) = self.entries.lock().get_mut(terminal) {
            e.tracker.seen(now);
        }
    }

    pub fn user_answered(&self, terminal: &str) {
        let now = self.now_ms();
        if let Some(e) = self.entries.lock().get_mut(terminal) {
            self.change(terminal, &mut e.tracker, |t| t.user_answered(filetime_now(), now));
        }
    }

    /// The program of this terminal ended: after a crash, nothing else tells. `token` is the one it was
    /// given, because a program that was replaced may end after the next one started.
    pub fn exited(&self, terminal: &str, token: &str) {
        if let Some(e) = self.entries.lock().get_mut(terminal).filter(|e| e.token == token) {
            self.end(terminal, &mut e.tracker);
        }
    }

    /// Validates and applies one event. `pid` is the sender as reported by the kernel.
    pub fn accept(self: &Arc<Self>, event: &HookEvent, pid: Option<u32>) -> bool {
        let now = self.now_ms();
        let mut entries = self.entries.lock();
        let valid = entries.get_mut(&event.terminal).filter(|e| {
            constant_time_eq(e.token.as_bytes(), event.token.as_bytes())
                && match (&e.owner, pid) {
                    (Some(owner), Some(pid)) => owner.owns(pid),
                    // The process may report before `set_owner` ran; the token still authenticates.
                    _ => true,
                }
        });
        let Some(e) = valid else {
            self.rejected.fetch_add(1, Ordering::Relaxed);
            return false;
        };
        self.accepted.fetch_add(1, Ordering::Relaxed);
        if event.event == "ConfigChange" {
            // Sent before the change applies, so other hooks may still report for a moment.
            let scheduled = std::mem::replace(&mut e.checking, true);
            drop(entries);
            if !scheduled {
                self.read_settings(&event.terminal, true);
            }
            return true;
        }
        let change = self.change(&event.terminal, &mut e.tracker, |t| t.apply(event, now));
        if change != Change::State {
            drop(entries);
            if change == Change::Detail {
                self.waker.wake(DETAIL_DELAY);
            }
            return true;
        }
        let s = e.tracker.snapshot();
        if s.epoch > e.notified && self.wants_toast(s.state) {
            e.notified = s.epoch;
            self.due.lock().push((now + TOAST_DELAY_MS, event.terminal.clone(), s.epoch));
            self.due_ready.notify_one();
        }
        drop(entries);
        self.waker.wake(Duration::ZERO);
        true
    }

    fn wants_toast(&self, state: AgentState) -> bool {
        match state {
            AgentState::AwaitingPermission
            | AgentState::AwaitingUserInput
            | AgentState::BlockingError
            | AgentState::RateLimited => self.notify_actions.load(Ordering::Relaxed),
            AgentState::ResponseFinished => self.notify_finished.load(Ordering::Relaxed),
            _ => false,
        }
    }

    fn toast_loop(&self) {
        loop {
            let (terminal, epoch) = {
                let mut due = self.due.lock();
                loop {
                    let now = self.now_ms();
                    if let Some(i) = due.iter().position(|d| d.0 <= now) {
                        let d = due.swap_remove(i);
                        break (d.1, d.2);
                    }
                    match due.iter().map(|d| d.0).min() {
                        Some(next) => {
                            self.due_ready.wait_for(&mut due, Duration::from_millis(next - now));
                        }
                        None => self.due_ready.wait(&mut due),
                    }
                }
            };
            let message = self.entries.lock().get(&terminal).and_then(|e| {
                let s = e.tracker.snapshot();
                (s.epoch == epoch && self.wants_toast(s.state) && e.acknowledged < epoch)
                    .then(|| (e.name.clone(), s.reason))
            });
            if let Some((name, reason)) = message
                && !self.window_focused.load(Ordering::Relaxed)
            {
                (self.toaster)(&name, &reason, &terminal);
            }
        }
    }

    fn serve(self: &Arc<Self>, pipe: &Handle) {
        let mut buf = vec![0u8; MAX_MESSAGE];
        loop {
            // SAFETY: the pipe handle is owned by this thread; buffers are valid for their length.
            unsafe {
                if ConnectNamedPipe(pipe.raw(), null_mut()) == 0 && GetLastError() != ERROR_PIPE_CONNECTED {
                    std::thread::sleep(Duration::from_millis(50));
                    DisconnectNamedPipe(pipe.raw());
                    continue;
                }
                let mut n = 0;
                let ok = ReadFile(pipe.raw(), buf.as_mut_ptr(), buf.len() as u32, &mut n, null_mut());
                if ok != 0 {
                    let mut pid = 0;
                    let pid = (GetNamedPipeClientProcessId(pipe.raw(), &mut pid) != 0).then_some(pid);
                    match serde_json::from_slice::<HookEvent>(&buf[..n as usize]) {
                        Ok(event) => {
                            self.accept(&event, pid);
                        }
                        Err(_) => {
                            self.rejected.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    let mut written = 0;
                    if WriteFile(pipe.raw(), [1u8].as_ptr(), 1, &mut written, null_mut()) != 0 {
                        FlushFileBuffers(pipe.raw());
                    }
                }
                DisconnectNamedPipe(pipe.raw());
            }
        }
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Security descriptor string granting access to the current user only.
fn user_only_sddl() -> io::Result<String> {
    // SAFETY: buffers are sized by the API; the SID string is copied before being freed.
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = Handle::new(token).ok_or_else(io::Error::last_os_error)?;
        let mut size = 0;
        GetTokenInformation(token.raw(), TokenUser, null_mut(), 0, &mut size);
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        if GetTokenInformation(token.raw(), TokenUser, buf.as_mut_ptr().cast(), size, &mut size) == 0 {
            return Err(io::Error::last_os_error());
        }
        let sid = (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let mut text = null_mut();
        if ConvertSidToStringSidW(sid, &mut text) == 0 {
            return Err(io::Error::last_os_error());
        }
        let len = (0..).take_while(|&i| *text.add(i) != 0).count();
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        LocalFree(text.cast());
        Ok(format!("D:P(A;;GA;;;{s})"))
    }
}

fn create_pipe(name: &str, first: bool) -> io::Result<Handle> {
    let sddl = wide(user_only_sddl()?);
    // SAFETY: the descriptor outlives pipe creation and is freed afterwards.
    unsafe {
        let mut descriptor = null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let h = CreateNamedPipeW(
            wide(name).as_ptr(),
            PIPE_ACCESS_DUPLEX | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 },
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            WORKERS as u32,
            64,
            MAX_MESSAGE as u32,
            0,
            &attributes,
        );
        let result = Handle::new(h).ok_or_else(io::Error::last_os_error);
        LocalFree(descriptor);
        result
    }
}
