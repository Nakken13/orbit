//! The Orbit window: state, session lifecycle and the frame loop.

mod canvas;
mod chrome;
mod dialogs;
mod keyboard;
pub mod status;
mod widgets;

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Context, Vec2, ViewportCommand};

use crate::claude::hooks::{self, Cli, Conversation};
use crate::claude::server::Hub;
use crate::claude::state::AgentState;
use crate::geometry::{self as geo, Camera, Detail, bounds, free_slot, point};
use crate::git::GitCache;
use crate::model::{self, Document, History, Kind, Session};
use crate::persist::{self, Loaded, Saved, Writer};
use crate::platform::load::Monitor;
use crate::platform::shell::resolve;
use crate::pty;
use crate::settings::{Action, Settings};
use crate::terminal::render::{Glyphs, MeshCache, advance_ratio, cell_size};
use crate::terminal::{GridSize, NEVER, Terminal, Waker};
use crate::theme;
use dialogs::Dialog;
use status::{Attention, Kind as StatusKind, Status};

/// World-space chrome around the terminal grid.
pub const HEADER: f64 = 32.0;
pub const PAD: f64 = 8.0;
/// Time a program gets to exit by itself after its terminal was closed.
const CLOSE_GRACE: Duration = Duration::from_secs(5);
const DEFAULT_GRID: (f64, f64) = (100.0, 30.0);
const MIN_SIZE: (f64, f64) = (260.0, 150.0);

/// Window configuration shared by the application and its test harnesses.
pub fn native_options(size: [f32; 2]) -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Orbit")
            .with_inner_size(size)
            .with_min_inner_size([640.0, 420.0])
            .with_icon(crate::icons::app_icon(64)),
        multisampling: 0,
        depth_buffer: 0,
        stencil_buffer: 0,
        // Ctrl+C, Ctrl+V and Ctrl+X must reach terminals as keys.
        clipboard_shortcuts: false,
        ..Default::default()
    }
}

struct UiWaker(Context);
impl Waker for UiWaker {
    fn wake(&self, delay: Duration) {
        self.0.request_repaint_after(delay);
    }
}

pub enum Start {
    Fresh,
    Resume,
    Pick,
}

enum Msg {
    Launched(String, u64, Result<Box<Terminal>, String>),
    /// Result of the search with this number; only the latest one counts.
    Cli(u64, Option<Cli>),
    Folder(Option<PathBuf>),
    /// Favorites whose folder is not reachable right now.
    MissingFavorites(Vec<PathBuf>),
    Worktrees(Result<Vec<crate::git::Worktree>, String>),
    WorktreeCreated(Result<PathBuf, String>),
    SaveFailed(String),
}

enum CliState {
    Searching,
    Found(Cli),
    Missing,
}

/// Runtime side of a session.
struct Live {
    run: u64,
    term: Option<Box<Terminal>>,
    failure: Option<String>,
    mesh: MeshCache,
    detail: Option<Detail>,
    epoch: u64,
    pulse: Option<Instant>,
    /// Remainder of fractional wheel movement.
    wheel: f32,
    last_resize: Instant,
}

impl Live {
    fn running(&self) -> bool {
        self.term.as_ref().is_some_and(|t| t.pty().is_running())
    }
}

struct Flight {
    from: Camera,
    to: Camera,
    start: Instant,
}

#[derive(Clone, Debug, PartialEq)]
enum Notice {
    Info(String),
    Error(String),
}

pub struct App {
    ctx: Context,
    waker: Arc<UiWaker>,
    pub doc: Document,
    pub settings: Settings,
    dir: PathBuf,
    /// A newer Orbit wrote in this folder; never overwrite its files.
    read_only: bool,
    /// Files that could not be opened, so never written in this session.
    held: Vec<&'static str>,
    /// Damaged files, not written before the user has answered.
    offers: Vec<Offer>,
    saver: Sender<Save>,
    save_thread: Option<std::thread::JoinHandle<()>>,
    dirty_since: Option<Instant>,

    live: HashMap<String, Live>,
    /// Closed terminals whose process has not ended yet. Quitting waits for them.
    closing: Vec<Box<Terminal>>,
    runs: u64,
    hub: Option<Arc<Hub>>,
    git: GitCache,
    /// Started the first time the load bar is shown.
    load: Option<Monitor>,
    cli: CliState,
    searches: u64,
    waiting_for_cli: Vec<(String, Start)>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,

    view: geo::Rect,
    flight: Option<Flight>,
    zoom_goal: Option<(egui::Pos2, f64)>,
    camera_moved: Instant,
    back: Vec<(String, Camera)>,
    /// Scale of the minimap while the pointer holds it.
    minimap_hold: Option<Camera>,
    active: Option<String>,
    selection: Vec<String>,
    selected_group: Option<String>,
    history: HashMap<String, History>,
    canvas: canvas::State,

    glyphs: Glyphs,
    ratio: f32,
    cell: Vec2,

    actions: Vec<Action>,
    dialog: Option<Dialog>,
    find: Option<dialogs::Find>,
    queue_open: bool,
    diagnostics: Option<dialogs::Diagnostics>,
    notice: Option<(Notice, Instant)>,
    /// Problems found while starting. Each stays until dismissed: unsaved work may depend on it.
    problems: Vec<String>,
    allow_close: bool,
    clipboard: Option<arboard::Clipboard>,
    /// Stands in for the system clipboard in tests, which must not touch the user's own.
    #[doc(hidden)]
    pub test_clipboard: Option<String>,
    frame_times: Vec<f32>,
    pub frames: u64,
}

struct Save {
    file: &'static str,
    change: Change,
}

enum Change {
    Write(Vec<u8>),
    /// The user did not want this backup.
    Declined(PathBuf),
}

/// A good backup of a damaged file, waiting for the user's decision.
struct Offer {
    file: &'static str,
    saved: std::time::SystemTime,
    copy: PathBuf,
    data: Restored,
}

enum Restored {
    Document(Document),
    Settings(Settings),
}

/// What opening the saved files found besides their data.
#[derive(Default)]
struct Opening {
    notices: Vec<String>,
    offers: Vec<Offer>,
    held: Vec<&'static str>,
    read_only: bool,
}

impl Opening {
    fn load<T: Saved>(&mut self, dir: &std::path::Path, restored: fn(T) -> Restored) -> Option<T> {
        match persist::load(dir) {
            Loaded::Ok(v) => return Some(v),
            Loaded::Missing => {}
            Loaded::Damaged(b) => {
                let data = restored(b.data);
                self.offers.push(Offer { file: T::FILE, saved: b.saved, copy: b.path, data });
            }
            Loaded::Recovered(aside) => {
                let name = aside.file_name().unwrap_or_default().to_string_lossy().into_owned();
                self.notices.push(format!("A damaged file was set aside as {name}"));
            }
            Loaded::TooNew(_) => {
                self.read_only = true;
                self.notices.push("Saved by a newer Orbit. Changes will not be saved".into());
            }
            Loaded::Unreadable(why) => {
                self.held.push(T::FILE);
                self.notices
                    .push(format!("Changes to {} will not be saved, it could not be opened: {why}", T::FILE));
            }
        }
        None
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::with_dir(&cc.egui_ctx, persist::data_dir())
    }

    pub fn with_dir(ctx: &Context, dir: PathBuf) -> Self {
        let mut opening = Opening::default();
        let settings: Settings = opening.load(&dir, Restored::Settings).unwrap_or_default();
        let doc: Document = opening.load(&dir, Restored::Document).unwrap_or_default();
        let Opening { mut notices, offers, held, read_only } = opening;
        ctx.set_fonts(theme::fonts(settings.font_family.as_deref()));
        theme::apply(ctx);
        let waker = Arc::new(UiWaker(ctx.clone()));
        let hub = Hub::start(waker.clone(), |title, body, id| {
            let _ = crate::platform::notify::toast(title, body, id);
        })
        .ok();
        if hub.is_none() {
            notices.push("Claude state detection is unavailable".into());
        }
        let (tx, rx) = channel();
        let (saver, save_thread) = start_saver(dir.clone(), tx.clone(), ctx.clone());
        let mut app = Self {
            git: GitCache::new(waker.clone()),
            load: None,
            ctx: ctx.clone(),
            waker,
            doc,
            settings,
            dir,
            read_only,
            held,
            saver,
            save_thread: Some(save_thread),
            dirty_since: None,
            live: HashMap::new(),
            closing: Vec::new(),
            runs: 0,
            hub,
            cli: CliState::Searching,
            searches: 0,
            waiting_for_cli: Vec::new(),
            tx,
            rx,
            view: geo::Rect::new(0.0, 0.0, 1280.0, 800.0),
            flight: None,
            zoom_goal: None,
            camera_moved: Instant::now(),
            back: Vec::new(),
            minimap_hold: None,
            active: None,
            selection: Vec::new(),
            selected_group: None,
            history: HashMap::new(),
            canvas: canvas::State::default(),
            glyphs: Glyphs::default(),
            ratio: 0.0,
            cell: Vec2::ZERO,
            actions: Vec::new(),
            dialog: (!offers.is_empty()).then_some(Dialog::Restore),
            offers,
            find: None,
            queue_open: false,
            diagnostics: None,
            notice: None,
            problems: notices,
            allow_close: false,
            clipboard: None,
            test_clipboard: None,
            frame_times: Vec::new(),
            frames: 0,
        };
        app.apply_settings();
        app.find_cli();
        app
    }

    #[doc(hidden)]
    pub fn hub(&self) -> Option<&Arc<Hub>> {
        self.hub.as_ref()
    }

    #[doc(hidden)]
    pub fn camera_flying(&self) -> bool {
        self.moving()
    }

    #[doc(hidden)]
    pub fn terminal(&self, id: &str) -> Option<&Terminal> {
        self.live.get(id)?.term.as_deref()
    }

    #[doc(hidden)]
    pub fn discard(&mut self, id: &str) {
        self.remove_session(id);
    }

    #[doc(hidden)]
    pub fn dialog_open(&self) -> bool {
        self.dialog.is_some()
    }

    /// The passing notice and the lasting ones.
    #[doc(hidden)]
    pub fn notices(&self) -> Vec<String> {
        let shown = self.notice.iter().map(|(Notice::Info(t) | Notice::Error(t), _)| t);
        shown.chain(&self.problems).cloned().collect()
    }

    #[doc(hidden)]
    pub fn trigger(&mut self, action: Action) {
        self.actions.push(action);
    }

    #[doc(hidden)]
    pub fn select(&mut self, ids: Vec<String>) {
        self.selection = ids;
        self.active = None;
    }

    #[doc(hidden)]
    pub fn activate(&mut self, id: Option<&str>) {
        self.active = id.map(Into::into);
        self.selection = id.map(Into::into).into_iter().collect();
    }

    fn find_cli(&mut self) {
        self.cli = CliState::Searching;
        self.searches += 1;
        let search = self.searches;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        let custom = self.settings.claude_path.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Cli(search, Cli::discover(custom.as_deref())));
            ctx.request_repaint();
        });
    }

    /// Pushes settings to the parts that keep their own copy.
    fn apply_settings(&mut self) {
        if let Some(h) = &self.hub {
            h.notify_actions.store(self.settings.notify_actions, Ordering::Relaxed);
            h.notify_finished.store(self.settings.notify_finished, Ordering::Relaxed);
        }
        self.git.check_dirty.store(self.settings.git_dirty, Ordering::Relaxed);
        for l in self.live.values() {
            if let Some(t) = &l.term {
                t.set_scrollback(self.settings.scrollback);
            }
        }
        // Re-measured on the next frame; grids follow the new cell size.
        self.ratio = 0.0;
    }

    fn save_settings(&mut self) {
        self.apply_settings();
        self.save(&self.settings);
    }

    fn touch(&mut self) {
        self.dirty_since.get_or_insert_with(Instant::now);
    }

    fn save_document(&mut self) {
        self.dirty_since = None;
        self.save(&self.doc);
    }

    fn save<T: Saved>(&self, data: &T) {
        let held = self.held.contains(&T::FILE) || self.offers.iter().any(|o| o.file == T::FILE);
        if !self.read_only
            && !held
            && let Ok(bytes) = persist::encode(data)
        {
            let _ = self.saver.send(Save { file: T::FILE, change: Change::Write(bytes) });
        }
    }

    /// Uses the first offered backup, or keeps the empty start. The writer sets the damaged file aside.
    fn answer_offer(&mut self, restore: bool) {
        let offer = self.offers.remove(0);
        match offer.data {
            Restored::Document(d) if restore => self.doc = d,
            Restored::Settings(s) if restore => {
                self.settings = s;
                self.ctx.set_fonts(theme::fonts(self.settings.font_family.as_deref()));
                self.find_cli();
            }
            _ => {
                let _ = self.saver.send(Save { file: offer.file, change: Change::Declined(offer.copy) });
            }
        }
        if offer.file == Document::FILE {
            self.save_document();
        } else {
            self.save_settings();
        }
        if restore && self.offers.is_empty() {
            self.reopen_sessions();
        }
    }

    /// Starts the sessions of the current workspace when the user wants that at each opening.
    fn reopen_sessions(&mut self) {
        if !self.settings.reopen_sessions {
            return;
        }
        for id in self.doc.current().sessions.iter().map(|s| s.id.clone()).collect::<Vec<_>>() {
            if !self.live.contains_key(&id) {
                self.start(&id, Start::Resume);
            }
        }
    }

    fn info(&mut self, text: impl Into<String>) {
        self.notice = Some((Notice::Info(text.into()), Instant::now()));
    }
    fn error(&mut self, text: impl Into<String>) {
        self.notice = Some((Notice::Error(text.into()), Instant::now()));
    }

    // ---- Sessions -----------------------------------------------------------------------------

    /// Logical grid for a frame of this world size. Independent of camera and display scale.
    fn grid_for(&self, r: &geo::Rect) -> GridSize {
        let cells = |space: f64, cell: f32, min: f64| {
            ((space + 0.01) / f64::from(cell)).floor().clamp(min, 1000.0) as u16
        };
        GridSize {
            cols: cells(r.w - 2.0 * PAD, self.cell.x, 10.0),
            rows: cells(r.h - HEADER - 2.0 * PAD, self.cell.y, 3.0),
        }
    }

    fn default_size(&self) -> (f64, f64) {
        (
            DEFAULT_GRID.0 * f64::from(self.cell.x) + 2.0 * PAD,
            DEFAULT_GRID.1 * f64::from(self.cell.y) + 2.0 * PAD + HEADER,
        )
    }

    /// Adds a session to the current workspace, starts it and brings it into view.
    pub fn add_session(&mut self, mut s: Session, start: Start) -> String {
        let camera = self.doc.current().camera;
        let center = camera.visible(self.view.w, self.view.h).center();
        if !s.rect.is_valid() {
            let w = self.doc.current();
            let taken: Vec<_> =
                w.sessions.iter().map(|s| s.rect).chain(w.groups.iter().map(model::Group::shown)).collect();
            s.rect = free_slot(self.default_size(), center, &taken);
        }
        let id = s.id.clone();
        self.doc.current_mut().sessions.push(s);
        self.select_only(&id);
        self.active = Some(id.clone());
        self.start(&id, start);
        self.reveal(&id);
        self.touch();
        id
    }

    pub fn start(&mut self, id: &str, how: Start) {
        if self.live.get(id).is_some_and(Live::running) {
            return;
        }
        let Some((_, session)) = self.doc.locate(id) else { return };
        let session = session.clone();
        let grid = self.grid_for(&session.rect);
        self.runs += 1;
        let run = self.runs;
        self.live.insert(
            id.to_owned(),
            Live {
                run,
                term: None,
                failure: None,
                mesh: MeshCache::default(),
                detail: None,
                epoch: 0,
                pulse: None,
                wheel: 0.0,
                last_resize: Instant::now(),
            },
        );
        if session.kind.is_claude() && matches!(self.cli, CliState::Searching) {
            self.waiting_for_cli.push((id.to_owned(), how));
            return;
        }
        let command = match self.command(&session, &how) {
            Ok(c) => c,
            Err(e) => {
                if let Some(l) = self.live.get_mut(id) {
                    l.failure = Some(e);
                }
                return;
            }
        };
        let (tx, ctx, waker) = (self.tx.clone(), self.ctx.clone(), self.waker.clone());
        let (id, scrollback, hub) = (id.to_owned(), self.settings.scrollback, self.hub.clone());
        // Process creation can take long on a busy machine; the window must not wait for it.
        std::thread::spawn(move || {
            let exit = waker.clone();
            let result = Terminal::spawn(&command, grid, scrollback, waker, move |_| {
                exit.wake(Duration::ZERO);
            })
            .map(Box::new)
            .map_err(|e| start_error(&command, &e));
            if let (Ok(t), Some(h)) = (&result, &hub) {
                h.set_owner(&id, t.pty().owner_check());
            }
            let _ = tx.send(Msg::Launched(id, run, result));
            ctx.request_repaint();
        });
    }

    fn command(&mut self, s: &Session, how: &Start) -> Result<pty::Command, String> {
        if let Some(d) = &s.cwd
            && !d.is_dir()
        {
            return Err(format!("The folder {} does not exist", d.display()));
        }
        // A session started from inside Claude Code must not look like its child.
        let mut env: BTreeMap<String, Option<String>> =
            hooks::inherited_session_vars().into_iter().map(|k| (k, None)).collect();
        env.extend(
            [("COLORTERM", "truecolor"), ("TERM_PROGRAM", "Orbit")]
                .map(|(k, v)| (k.to_owned(), Some(v.to_owned()))),
        );
        env.extend(s.env.iter().map(|(k, v)| (k.clone(), Some(v.clone()))));
        let not_found = |n: &str| format!("{n} was not found on this computer");
        let startup = s.startup.as_deref().map(str::trim).filter(|c| !c.is_empty());
        let (program, args) = match &s.kind {
            Kind::Claude => {
                let CliState::Found(cli) = &self.cli else {
                    return Err("Claude Code was not found. Set its location in Settings".into());
                };
                let conversation = match (how, &s.conversation) {
                    (Start::Pick, _) => Conversation::Pick,
                    (Start::Resume, Some(id)) => Conversation::Resume(id.clone()),
                    _ => Conversation::New(crate::platform::uuid_v4()),
                };
                let mut settings = None;
                if let Some(hub) = &self.hub {
                    let expected = match &conversation {
                        Conversation::New(id) | Conversation::Resume(id) => Some(id.clone()),
                        Conversation::Pick => None,
                    };
                    let bridge = bridge_path();
                    if let (true, Some(v), Some(bridge)) = (cli.integrated(), cli.version, &bridge) {
                        settings = hooks::write_settings(&self.dir.join("runtime"), bridge, v).ok();
                    }
                    env.extend(
                        hub.register(&s.id, &s.name, expected, settings.is_some())
                            .into_iter()
                            .map(|(k, v)| (k, Some(v))),
                    );
                }
                let args = hooks::arguments(&hooks::Launch {
                    settings: settings.as_deref(),
                    conversation: &conversation,
                    model: s.model.as_deref(),
                    effort: s.effort.as_deref(),
                })?;
                (cli.launch.clone(), args)
            }
            Kind::PowerShell => {
                let shell = resolve("pwsh")
                    .or_else(|| resolve("powershell"))
                    .ok_or_else(|| not_found("PowerShell"))?;
                let mut args: Vec<OsString> = vec!["-NoLogo".into()];
                if let Some(c) = startup {
                    args.extend(["-NoExit".into(), "-Command".into(), c.into()]);
                }
                (shell, args)
            }
            Kind::Cmd => {
                let mut args: Vec<OsString> = Vec::new();
                if let Some(c) = startup {
                    // Passed through the environment, so no quoting rules can alter it.
                    env.insert("ORBIT_STARTUP".into(), Some(c.into()));
                    args.extend(["/K".into(), "%ORBIT_STARTUP%".into()]);
                }
                (resolve("cmd").ok_or_else(|| not_found("cmd.exe"))?, args)
            }
            Kind::Custom { program, args } => {
                (resolve(program).ok_or_else(|| not_found(program))?, args.iter().map(Into::into).collect())
            }
        };
        let mut full = program.prefix;
        full.extend(args);
        Ok(pty::Command { program: program.program, args: full, cwd: s.cwd.clone(), env })
    }

    /// Removes a session. A running program gets a close request first and is only ended after a
    /// grace period.
    fn remove_session(&mut self, id: &str) {
        if let Some(t) = self.live.remove(id).and_then(|l| l.term) {
            t.pty().close(CLOSE_GRACE);
            self.closing.push(t);
        }
        if let Some(h) = &self.hub {
            h.remove(id);
        }
        for w in &mut self.doc.workspaces {
            w.sessions.retain(|s| s.id != id);
        }
        self.selection.retain(|s| s != id);
        if self.active.as_deref() == Some(id) {
            self.active = None;
        }
        self.touch();
    }

    fn running_count(&self) -> usize {
        self.live.values().filter(|l| l.running()).count()
    }

    pub fn status(&self, s: &Session) -> Status {
        let Some(live) = self.live.get(&s.id) else {
            return Status::plain(StatusKind::Stopped, "");
        };
        if let Some(f) = &live.failure {
            return Status::plain(StatusKind::Failed, f.clone());
        }
        let Some(term) = &live.term else {
            return Status::plain(StatusKind::Launching, "");
        };
        if let Some(code) = term.pty().exit_code() {
            let reason = if code == 0 { "Finished normally".into() } else { format!("code {}", code as i32) };
            return Status::plain(StatusKind::Exited, reason);
        }
        match self.hub.as_ref().and_then(|h| h.view(&s.id)) {
            Some(v) => Status::from_agent(&v),
            None if s.kind.is_claude() => {
                Status::plain(StatusKind::Unknown, "State detection is unavailable")
            }
            None => Status::plain(StatusKind::Shell, ""),
        }
    }

    pub fn queue(&self) -> Vec<Attention> {
        let mut q: Vec<_> = self
            .doc
            .workspaces
            .iter()
            .enumerate()
            .flat_map(|(workspace, w)| w.sessions.iter().map(move |s| (workspace, s)))
            .filter(|(_, s)| self.live.contains_key(&s.id))
            .filter_map(|(workspace, s)| {
                let status = self.status(s);
                status.needs_attention().then(|| Attention {
                    id: s.id.clone(),
                    workspace,
                    name: s.name.clone(),
                    project: s.project(),
                    status,
                })
            })
            .collect();
        status::sort_queue(&mut q);
        q
    }

    fn now_ms(&self) -> u64 {
        self.hub.as_ref().map_or(0, |h| h.now_ms())
    }

    // ---- Camera -------------------------------------------------------------------------------

    fn moving(&self) -> bool {
        self.flight.is_some()
            || self.zoom_goal.is_some()
            || self.camera_moved.elapsed() < Duration::from_millis(90)
    }

    /// Area not covered by the floating bars.
    fn free_view(&self) -> geo::Rect {
        geo::Rect::new(24.0, 64.0, (self.view.w - 48.0).max(100.0), (self.view.h - 64.0 - 60.0).max(100.0))
    }

    fn fly_to(&mut self, to: Camera) {
        let from = self.doc.current().camera;
        if from == to {
            return;
        }
        let ws = self.doc.current().id.clone();
        self.back.push((ws, from));
        if self.back.len() > 50 {
            self.back.remove(0);
        }
        self.animate_to(to);
    }

    fn animate_to(&mut self, to: Camera) {
        self.zoom_goal = None;
        self.flight = Some(Flight { from: self.doc.current().camera, to, start: Instant::now() });
        self.touch();
        self.ctx.request_repaint();
    }

    fn go_back(&mut self) {
        let ws = self.doc.current().id.clone();
        if let Some(i) = self.back.iter().rposition(|(w, _)| *w == ws) {
            let (_, camera) = self.back.remove(i);
            self.animate_to(camera);
        }
    }

    pub fn fit_all(&mut self) {
        if let Some(b) = self.doc.current().content() {
            self.fly_to(Camera::fitting(b.expanded(24.0), self.free_view(), 1.0));
        }
    }

    /// Fills the window with one terminal. Its grid is unchanged, so the program is undisturbed.
    pub fn focus_session(&mut self, id: &str) {
        let Some((ws, s)) = self.doc.locate(id) else { return };
        let (rect, group) = (s.rect, s.group.clone());
        self.switch_workspace(ws);
        if let Some(g) = group.and_then(|g| self.doc.current_mut().group_mut(&g).map(|g| &mut g.collapsed)) {
            *g = false;
        }
        self.select_only(id);
        self.active = Some(id.to_owned());
        self.doc.current_mut().raise(id);
        self.fly_to(Camera::fitting(rect, self.free_view(), 1.25));
    }

    fn focus_group(&mut self, id: &str) {
        if let Some(r) = self.doc.current().group(id).map(model::Group::shown) {
            self.fly_to(Camera::fitting(r.expanded(16.0), self.free_view(), 1.0));
        }
    }

    /// Moves the camera only when the session is not comfortably visible.
    fn reveal(&mut self, id: &str) {
        let Some(r) = self.doc.current().session(id).map(|s| s.rect) else { return };
        let camera = self.doc.current().camera;
        let s = camera.rect_to_screen(r);
        let f = self.free_view();
        let inside = s.x >= f.x - 1.0
            && s.y >= f.y - 1.0
            && s.right() <= f.right() + 1.0
            && s.bottom() <= f.bottom() + 1.0;
        if !inside || camera.zoom < 0.75 {
            self.fly_to(Camera::fitting(r, f, 1.0));
        }
    }

    fn switch_workspace(&mut self, index: usize) {
        if index != self.doc.active && index < self.doc.workspaces.len() {
            self.doc.active = index;
            self.flight = None;
            self.zoom_goal = None;
            self.selection.clear();
            self.selected_group = None;
            self.active = None;
            self.find = None;
            self.canvas = canvas::State::default();
            self.touch();
        }
    }

    fn step_camera(&mut self, dt: f32) {
        let view = point(self.view.w, self.view.h);
        if let Some(f) = &self.flight {
            let duration = if self.settings.reduced_motion { 0.0 } else { 0.22 };
            let t = if duration == 0.0 { 1.0 } else { f.start.elapsed().as_secs_f64() / duration };
            let eased = 1.0 - (1.0 - t.min(1.0)).powi(3);
            self.doc.current_mut().camera = Camera::lerp(f.from, f.to, eased, view);
            if t >= 1.0 {
                self.flight = None;
            }
            self.camera_moved = Instant::now();
            self.ctx.request_repaint();
        }
        if let Some((at, goal)) = self.zoom_goal {
            let camera = &mut self.doc.current_mut().camera;
            let left = (goal / camera.zoom).ln();
            let done = left.abs() < 0.002;
            let k = if done { 1.0 } else { 1.0 - (-f64::from(dt.min(0.05)) * 26.0).exp() };
            camera.zoom_at(point(at.x.into(), at.y.into()), (left * k).exp());
            if done {
                self.zoom_goal = None;
            }
            self.camera_moved = Instant::now();
            self.touch();
            self.ctx.request_repaint();
        }
        let settle = Duration::from_millis(95);
        if self.camera_moved.elapsed() < settle {
            // One more frame to redraw text sharply at the final scale.
            self.ctx.request_repaint_after(settle);
        }
    }

    // ---- Selection and layout -------------------------------------------------------------------

    fn select_only(&mut self, id: &str) {
        self.selection = vec![id.to_owned()];
        self.selected_group = None;
    }

    /// Applies a layout edit and records it for undo.
    fn edit_layout(&mut self, f: impl FnOnce(&mut model::Workspace)) {
        let before = self.doc.current().layout();
        f(self.doc.current_mut());
        self.record(before);
    }

    fn record(&mut self, before: model::Layout) {
        let w = self.doc.current();
        let (id, after) = (w.id.clone(), w.layout());
        self.history.entry(id).or_default().record(before, &after);
        self.touch();
    }

    fn arrange(&mut self, how: geo::Arrange) {
        let aspect = self.view.w / self.view.h.max(1.0);
        let (selection, group) = (self.selection.clone(), self.selected_group.clone());
        self.edit_layout(|w| {
            let mut ids: Vec<String> = match &group {
                Some(g) => w.members(g).map(|s| s.id.clone()).collect(),
                None if selection.len() > 1 => selection,
                // Whole workspace: groups move as blocks, everything else individually.
                None => Vec::new(),
            };
            if ids.is_empty() {
                arrange_workspace(w, how, aspect);
                return;
            }
            // Reading order keeps the arrangement predictable.
            ids.sort_by(|a, b| {
                let key =
                    |i: &String| w.session(i).map_or((0.0, 0.0), |s| ((s.rect.y / 80.0).round(), s.rect.x));
                key(a).partial_cmp(&key(b)).unwrap_or(std::cmp::Ordering::Equal)
            });
            let rects: Vec<_> = ids.iter().filter_map(|i| w.session(i)).map(|s| s.rect).collect();
            for (id, r) in ids.iter().zip(geo::arrange(&rects, how, aspect)) {
                if let Some(s) = w.session_mut(id) {
                    s.rect = r;
                }
            }
            if let Some(g) = &group {
                w.fit_group(g);
            }
        });
        if self.selection.len() < 2 && self.selected_group.is_none() {
            self.fit_all();
        }
    }

    fn align(&mut self, f: impl Fn(&mut geo::Rect, &geo::Rect)) {
        let ids = self.selection.clone();
        self.edit_layout(|w| {
            let Some(b) = bounds(ids.iter().filter_map(|i| w.session(i)).map(|s| s.rect)) else { return };
            for i in &ids {
                if let Some(s) = w.session_mut(i) {
                    f(&mut s.rect, &b);
                }
            }
        });
    }

    fn group_selection(&mut self) {
        let ids = self.selection.clone();
        let mut created = None;
        self.edit_layout(|w| {
            let members = ids.iter().filter_map(|i| w.session(i));
            let project = members.clone().find_map(Session::project);
            if let Some(b) = bounds(members.map(|s| s.rect)) {
                let g = model::Group::new(project.unwrap_or_else(|| "Group".into()), b);
                for i in &ids {
                    if let Some(s) = w.session_mut(i) {
                        s.group = Some(g.id.clone());
                    }
                }
                created = Some(g.id.clone());
                w.groups.push(g);
                let used: Vec<String> = w.sessions.iter().filter_map(|s| s.group.clone()).collect();
                w.groups.retain(|g| used.contains(&g.id));
            }
        });
        if created.is_some() {
            self.selection.clear();
            self.selected_group = created;
        }
    }

    fn duplicate(&mut self, ids: &[String]) {
        for id in ids {
            let Some(s) = self.doc.current().session(id) else { continue };
            let mut copy = s.duplicate();
            let base = copy.name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end().to_owned();
            copy.name = self.doc.current().unique_name(if base.is_empty() { "Terminal" } else { &base });
            let taken: Vec<_> = self.doc.current().sessions.iter().map(|s| s.rect).collect();
            copy.rect = free_slot((s.rect.w, s.rect.h), s.rect.center(), &taken);
            let group = copy.group.clone();
            self.add_session(copy, Start::Fresh);
            if let Some(g) = group {
                self.doc.current_mut().fit_group(&g);
            }
        }
    }

    // ---- Actions --------------------------------------------------------------------------------

    fn run(&mut self, action: Action) {
        match action {
            Action::NewTerminal => self.open_new(None),
            Action::Palette => self.dialog = Some(Dialog::palette(false)),
            Action::SearchSessions => self.dialog = Some(Dialog::palette(true)),
            Action::NextAttention => {
                let queue = self.queue();
                match status::next_alert(&queue, self.active.as_deref()).map(|a| a.id.clone()) {
                    Some(id) => self.focus_session(&id),
                    None => self.info("Nothing needs your attention"),
                }
            }
            Action::Queue => self.queue_open = !self.queue_open,
            Action::FindInTerminal => {
                if let Some(id) = self.active.clone().or_else(|| self.selection.first().cloned()) {
                    self.find = Some(dialogs::Find::new(id));
                }
            }
            Action::Back => self.go_back(),
            Action::FitAll => self.fit_all(),
            Action::FocusTerminal => {
                if let Some(id) = self.active.clone().or_else(|| self.selection.first().cloned()) {
                    self.focus_session(&id);
                }
            }
            Action::ZoomIn => self.zoom_by(1.25),
            Action::ZoomOut => self.zoom_by(0.8),
            Action::Group => self.group_selection(),
            Action::Arrange => self.arrange(geo::Arrange::Balanced),
            Action::Duplicate => self.duplicate(&self.selection.clone()),
            Action::CloseTerminal => self.request_close(self.selection.clone()),
            Action::Copy => self.copy(),
            Action::Paste => self.paste(),
            Action::Minimap => {
                self.settings.show_minimap = !self.settings.show_minimap;
                self.save_settings();
            }
            Action::Settings => self.dialog = Some(Dialog::Settings(dialogs::Tab::General)),
            Action::Undo | Action::Redo => {
                let w = self.doc.current_mut();
                let h = self.history.entry(w.id.clone()).or_default();
                let changed = if action == Action::Undo { h.undo(w) } else { h.redo(w) };
                if changed {
                    self.sync_grids();
                    self.touch();
                }
            }
        }
    }

    fn zoom_by(&mut self, factor: f64) {
        let center = egui::pos2(self.view.w as f32 / 2.0, self.view.h as f32 / 2.0);
        self.zoom_toward(center, factor);
    }

    fn zoom_toward(&mut self, at: egui::Pos2, factor: f64) {
        let current = self.zoom_goal.map_or(self.doc.current().camera.zoom, |g| g.1);
        let goal = (current * factor).clamp(geo::MIN_ZOOM, geo::MAX_ZOOM);
        self.flight = None;
        if self.settings.reduced_motion {
            let c = &mut self.doc.current_mut().camera;
            c.zoom_at(point(at.x.into(), at.y.into()), goal / c.zoom);
            self.camera_moved = Instant::now();
            self.touch();
        } else {
            self.zoom_goal = Some((at, goal));
        }
        self.ctx.request_repaint();
    }

    fn request_close(&mut self, ids: Vec<String>) {
        if ids.is_empty() {
            return;
        }
        if ids.iter().any(|i| self.live.get(i).is_some_and(Live::running)) {
            self.dialog = Some(Dialog::Close(ids));
        } else {
            for id in ids {
                self.remove_session(&id);
            }
        }
    }

    /// Grids follow frame sizes after undo, arrangement or a font change.
    fn sync_grids(&mut self) {
        for w in &self.doc.workspaces {
            for s in &w.sessions {
                if let Some(t) = self.live.get(&s.id).and_then(|l| l.term.as_ref()) {
                    t.resize(self.grid_for(&s.rect));
                }
            }
        }
    }

    fn copy(&mut self) {
        let text = self.active.as_ref().and_then(|id| self.live.get(id)?.term.as_ref()?.selected_text());
        if let Some(t) = text {
            self.set_clipboard(t);
        }
    }

    fn set_clipboard(&mut self, text: String) {
        if self.test_clipboard.is_some() {
            self.test_clipboard = Some(text);
            return;
        }
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        let ok = self.clipboard.as_mut().is_some_and(|c| c.set_text(text).is_ok());
        if !ok {
            self.error("The clipboard is in use by another program");
        }
    }

    fn clipboard_text(&mut self) -> Option<String> {
        if self.test_clipboard.is_some() {
            return self.test_clipboard.clone();
        }
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        self.clipboard.as_mut()?.get_text().ok().filter(|t| !t.is_empty())
    }

    /// Pastes into the active terminal. Text that a shell would run line by line asks first.
    fn paste(&mut self) {
        let Some(id) = self.active.clone() else { return };
        let Some(text) = self.clipboard_text() else { return };
        let Some(t) = self.terminal(&id) else { return };
        let mode = t.mode();
        if crate::terminal::input::paste_needs_confirmation(&text, mode) {
            self.dialog = Some(Dialog::Paste { id, text });
        } else if mode.contains(alacritty_terminal::term::TermMode::BRACKETED_PASTE) {
            self.paste_now(&id, &text);
        } else {
            // A trailing line break would run the command before the user has seen it.
            self.paste_now(&id, text.trim_end_matches(['\r', '\n']));
        }
    }

    fn paste_now(&mut self, id: &str, text: &str) {
        let sent = self.terminal(id).map(|t| t.send(&crate::terminal::input::encode_paste(text, t.mode())));
        if matches!(sent, Some(Err(_))) {
            self.error("The terminal did not accept the text");
        }
    }

    // ---- Frame ----------------------------------------------------------------------------------

    fn receive(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Launched(id, run, result) => {
                    let wanted = self.doc.locate(&id).map(|(_, s)| self.grid_for(&s.rect));
                    // Dropping an unwanted terminal closes its process.
                    let Some(l) = self.live.get_mut(&id).filter(|l| l.run == run) else { continue };
                    match result {
                        Ok(t) => {
                            if let Some(g) = wanted {
                                t.resize(g);
                            }
                            l.term = Some(t);
                        }
                        Err(e) => l.failure = Some(e),
                    }
                }
                Msg::Cli(search, _) if search != self.searches => {}
                Msg::Cli(_, found) => {
                    self.cli = found.map_or(CliState::Missing, CliState::Found);
                    for (id, how) in std::mem::take(&mut self.waiting_for_cli) {
                        if self.live.remove(&id).is_some() {
                            self.start(&id, how);
                        }
                    }
                }
                Msg::SaveFailed(e) => self.error(format!("Could not save {e}")),
                other => self.dialog_message(other),
            }
        }
    }

    /// Per-session bookkeeping that does not depend on what is visible.
    fn track_sessions(&mut self, focused: bool) {
        let Some(hub) = self.hub.clone() else { return };
        hub.window_focused.store(focused, Ordering::Relaxed);
        let mut changed = false;
        for w in &mut self.doc.workspaces {
            for s in w.sessions.iter_mut().filter(|s| s.kind.is_claude()) {
                let Some(live) = self.live.get_mut(&s.id).filter(|l| l.term.is_some()) else { continue };
                let Some(v) = hub.view(&s.id) else { continue };
                // Only a conversation with at least one turn can be resumed.
                let started = !matches!(
                    v.snapshot.state,
                    AgentState::Starting | AgentState::Ready | AgentState::Unknown | AgentState::Disconnected
                );
                if started && v.snapshot.session.is_some() && s.conversation != v.snapshot.session {
                    s.conversation.clone_from(&v.snapshot.session);
                    changed = true;
                }
                if v.snapshot.epoch != live.epoch {
                    live.epoch = v.snapshot.epoch;
                    live.pulse = Some(Instant::now());
                }
            }
        }
        if focused
            && let Some(id) = &self.active
            && self.live.get(id).is_some_and(|l| l.detail == Some(Detail::Interactive))
        {
            hub.seen(id);
        }
        if changed {
            self.touch();
        }
    }

    /// Applies clipboard writes of the terminal in use and discards everyone else's. Runs before
    /// input, so clicking a terminal cannot release a write it made earlier.
    fn collect_clipboard(&mut self, focused: bool) {
        let mut accepted = None;
        for (id, l) in &self.live {
            if let Some(text) = l.term.as_ref().and_then(|t| t.take_clipboard())
                && focused
                && self.active.as_ref() == Some(id)
            {
                accepted = Some(text);
            }
        }
        if let Some(text) = accepted.filter(|_| self.settings.terminal_clipboard) {
            self.set_clipboard(text);
            self.info("Copied from the terminal");
        }
    }

    fn measure_font(&mut self) {
        if self.ratio == 0.0 {
            self.ratio = advance_ratio(&self.ctx);
            self.cell = cell_size(self.settings.font_size, self.ratio);
            self.sync_grids();
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &Context, input: &mut egui::RawInput) {
        self.route_keyboard(ctx, input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let started = Instant::now();
        let ctx = ui.ctx().clone();
        let (focused, minimized, closing, dt) = ctx.input(|i| {
            let v = i.viewport();
            (i.focused, v.minimized == Some(true), v.close_requested(), i.stable_dt)
        });
        self.measure_font();
        if self.frames == 0 {
            self.reopen_sessions();
        }
        self.receive();
        self.track_sessions(focused);
        self.closing.retain(|t| t.pty().is_running());
        self.collect_clipboard(focused);
        for a in std::mem::take(&mut self.actions) {
            self.run(a);
        }
        if closing && !self.allow_close && self.running_count() > 0 {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.dialog = Some(Dialog::Quit);
        }
        if minimized {
            for l in self.live.values() {
                if let Some(t) = &l.term {
                    t.set_cadence(NEVER);
                }
            }
            return;
        }
        self.glyphs.begin_frame(&ctx);
        let area = ui.max_rect();
        self.view = geo::Rect::new(0.0, 0.0, area.width().into(), area.height().into());
        self.step_camera(dt);
        self.draw_canvas(ui);
        self.draw_chrome(&ctx);
        self.draw_dialogs(&ctx);
        if self.glyphs.atlas_changed(&ctx) {
            ctx.request_discard("glyph atlas grew");
        }
        if let Some(t) = self.dirty_since {
            if t.elapsed() > Duration::from_millis(1200) {
                self.save_document();
            } else {
                ctx.request_repaint_after(Duration::from_millis(1300));
            }
        }
        self.frames += 1;
        if self.diagnostics.is_some() {
            if self.frame_times.len() >= 240 {
                self.frame_times.remove(0);
            }
            self.frame_times.push(started.elapsed().as_secs_f32() * 1000.0);
        }
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        theme::CANVAS.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.save_document();
        // Closing the channel ends the saver after its last write.
        self.saver = channel().0;
        let live: Vec<_> = self.live.drain().filter_map(|(_, l)| l.term).collect();
        for t in &live {
            t.pty().close(Duration::from_millis(2500));
        }
        // The grace period of terminals closed a moment ago is longer and already running.
        let start = Instant::now();
        let wait = |terms: &[Box<Terminal>], limit: Duration| {
            while terms.iter().any(|t| t.pty().is_running()) && start.elapsed() < limit {
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        wait(&live, Duration::from_secs(3));
        wait(&self.closing, CLOSE_GRACE + Duration::from_millis(500));
        self.closing.clear();
        if let Some(t) = self.save_thread.take() {
            let _ = t.join();
        }
    }
}

fn start_saver(dir: PathBuf, tx: Sender<Msg>, ctx: Context) -> (Sender<Save>, std::thread::JoinHandle<()>) {
    let (saver, requests) = channel::<Save>();
    let thread = std::thread::spawn(move || {
        let mut writers = [Writer::new::<Document>(&dir), Writer::new::<Settings>(&dir)];
        while let Ok(first) = requests.recv() {
            let batch: Vec<_> = std::iter::once(first).chain(requests.try_iter()).collect();
            for (i, Save { file, change }) in batch.iter().enumerate() {
                let Some(writer) = writers.iter_mut().find(|w| w.file == *file) else { continue };
                let newer = |s: &Save| s.file == *file && matches!(s.change, Change::Write(_));
                let result = match change {
                    // A slider asks for a save in every frame; only the last one matters.
                    Change::Write(_) if batch[i + 1..].iter().any(newer) => continue,
                    Change::Write(bytes) => writer.write(bytes),
                    Change::Declined(copy) => writer.keep_declined(copy),
                };
                if let Err(e) = result {
                    let _ = tx.send(Msg::SaveFailed(format!("{file}: {e}")));
                    ctx.request_repaint();
                }
            }
        }
    });
    (saver, thread)
}

/// The hook bridge ships next to the application.
fn bridge_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    [dir.join("orbit-hook.exe"), dir.parent()?.join("orbit-hook.exe")].into_iter().find(|p| p.is_file())
}

fn start_error(c: &pty::Command, e: &std::io::Error) -> String {
    let name = c.program.file_name().unwrap_or_default().to_string_lossy();
    match e.raw_os_error() {
        Some(2 | 3) => format!("{name} was not found"),
        Some(5) => format!("Windows denied access to {name}"),
        _ => format!("{name} could not start: {e}"),
    }
}

fn arrange_workspace(w: &mut model::Workspace, how: geo::Arrange, aspect: f64) {
    let groups: Vec<_> = w.groups.iter().map(|g| (g.id.clone(), g.shown())).collect();
    let loose: Vec<_> =
        w.sessions.iter().filter(|s| s.group.is_none()).map(|s| (s.id.clone(), s.rect)).collect();
    let rects: Vec<_> = groups.iter().chain(&loose).map(|x| x.1).collect();
    let placed = geo::arrange(&rects, how, aspect);
    for (i, (id, old)) in groups.iter().chain(&loose).enumerate() {
        let (dx, dy) = (placed[i].x - old.x, placed[i].y - old.y);
        if i < groups.len() {
            w.move_group(id, dx, dy);
        } else if let Some(s) = w.session_mut(id) {
            s.rect = s.rect.translated(dx, dy);
        }
    }
}
