//! The Orbit window: state, lifecycle and the frame loop.

mod camera;
pub(crate) mod canvas;
pub(crate) mod chrome;
mod clipboard;
mod composer;
#[doc(hidden)]
pub mod controls;
mod crash;
mod dialogs;
mod edit;
mod files;
mod insert;
pub(crate) mod inspector;
mod keyboard;
mod mission;
mod objects;
mod resources;
mod restore;
mod sessions;
pub mod status;
mod timeline;
mod widgets;

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Context, Vec2, ViewportCommand};

use crate::claude::hooks::Cli;
use crate::claude::server::Hub;
use crate::geometry::{self as geo, Detail, Direction};
use crate::git::GitCache;
use crate::model::{Document, History};
use crate::persist::{self, Saved, Writer};
use crate::platform::load::Monitor;
use crate::recovery::{self, Before, Memory};
use crate::settings::{Action, Settings};
use crate::terminal::render::{Glyphs, MeshCache, advance_ratio, cell_size};
use crate::terminal::{NEVER, Terminal, Waker};
use crate::theme;
use camera::{Flight, Trail, Way};
use canvas::Step;
use chrome::empty::Gestures;
use chrome::notices::{Notice, Notices};
use dialogs::Dialog;
use restore::{Offer, Opening, Restored};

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
    /// Whether a session of the launch queue has what it needs to start.
    Checked(crate::launch::Turn, Result<(), String>),
    /// Result of the search with this number; only the latest one counts.
    Cli(u64, Option<Cli>),
    Folder(Option<PathBuf>),
    /// For this entry of the composer, or for a new entry each.
    Folders(Option<u64>, Vec<PathBuf>),
    /// Favorites whose folder is not reachable right now.
    MissingFavorites(Vec<PathBuf>),
    Worktrees(Result<Vec<crate::git::Worktree>, String>),
    WorktreeCreated(Result<PathBuf, String>),
    TemplateRead(PathBuf, Result<crate::model::Imported, String>),
    TemplateWritten(PathBuf, Result<(), String>),
    /// A file chosen for a document, and where it goes.
    Document(PathBuf, crate::geometry::Point),
    /// A file or folder chosen for a reference: of this object, or of a new one there.
    Reference(Option<String>, PathBuf, crate::geometry::Point),
    /// What a thread found at a path to open, and whether only to show it.
    Found(PathBuf, crate::objects::link::Found, bool),
    /// The file, the copy to keep when that is what failed, and why.
    SaveFailed(&'static str, Option<PathBuf>, String),
}

const CLAUDE_MISSING: &str = "Claude Code was not found";
const NO_CLAUDE: &str = "Claude Code was not found. Set its location in Settings.";

enum CliState {
    Searching,
    Found(Cli),
    Missing,
}

/// Runtime side of a session.
struct Live {
    run: u64,
    term: Option<Box<Terminal>>,
    /// How it starts once nothing holds it back.
    waits: Option<Start>,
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

    /// Its program is being created.
    fn coming(&self) -> bool {
        self.term.is_none() && self.failure.is_none()
    }

    /// A session that did not even get to its start.
    fn failed(run: u64, why: String) -> Self {
        Self { failure: Some(why), ..Self::new(run) }
    }

    fn new(run: u64) -> Self {
        Self {
            run,
            term: None,
            waits: None,
            failure: None,
            mesh: MeshCache::default(),
            detail: None,
            epoch: 0,
            pulse: None,
            wheel: 0.0,
            last_resize: Instant::now(),
        }
    }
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
    reopen: restore::Reopen,
    /// `None` when the marker of a run is not ours to write.
    marker: Option<crash::Marked>,
    saver: Sender<Save>,
    save_thread: Option<std::thread::JoinHandle<()>>,
    dirty_since: Option<Instant>,

    live: HashMap<String, Live>,
    /// Programs taken from their sessions that have not ended yet. Quitting waits for them.
    closing: Vec<sessions::Ending>,
    /// Closed sessions with their workspace, from the oldest. Never saved: environment values may be secret.
    closed: Vec<(String, crate::model::Session)>,
    runs: u64,
    hub: Option<Arc<Hub>>,
    /// The history of events. `None` when the files are not ours to write.
    events: Option<crate::timeline::History>,
    away: timeline::Away,
    git: GitCache,
    /// Started the first time the load is shown.
    load: Option<Monitor>,
    cli: CliState,
    searches: u64,
    /// The location in the settings when the last search began.
    searched: Option<String>,
    /// The settings open for the location of Claude Code, whose field takes the keyboard.
    locating: bool,
    waiting_for_cli: Vec<(String, Start)>,
    launch: composer::Launch,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,

    view: geo::Rect,
    flight: Option<Flight>,
    camera_moved: Instant,
    /// Views to go back and forward to, per workspace.
    trails: HashMap<String, Trail>,
    way_back: Option<camera::WayBack>,
    intervention: Option<Box<mission::Intervention>>,
    corner: chrome::minimap::Corner,
    focus_mode: Option<chrome::focus_mode::FocusMode>,
    active: Option<String>,
    selection: Vec<String>,
    selected_group: Option<String>,
    editing: Option<objects::Editing>,
    history: HashMap<String, History>,
    canvas: canvas::State,

    glyphs: Glyphs,
    ratio: f32,
    cell: Vec2,

    actions: Vec<Action>,
    dialog: Option<Dialog>,
    find: Option<dialogs::Find>,
    queue_open: bool,
    /// The state whose sessions stand out while the others are dimmed.
    #[doc(hidden)]
    pub filter: Option<status::Kind>,
    /// Stands in for every attention count in tests, which cannot run that many sessions.
    #[doc(hidden)]
    pub test_counts: Option<usize>,
    resources: resources::Resources,
    inspector: inspector::Inspector,
    files: Option<Box<files::Tree>>,
    choice: Option<dialogs::Choice>,
    notices: Notices,
    gestures: Gestures,
    allow_close: bool,
    clipboard: Option<arboard::Clipboard>,
    /// Stands in for the system clipboard in tests, which must not touch the user's own.
    #[doc(hidden)]
    pub test_clipboard: Option<String>,
    /// Records the links that would open in the browser, in tests.
    #[doc(hidden)]
    pub test_links: Option<Vec<String>>,
    /// Asks Windows whether it allows animations. Tests answer in its place.
    #[doc(hidden)]
    pub animations: fn() -> bool,
    /// The last answer. The setting can only change while another window has the focus.
    animated: bool,
    focused: bool,
    /// Keys that are down.
    keys_down: HashMap<egui::Key, keyboard::Taker>,
    word: Option<keyboard::Word>,
    /// Input that waits for the next frame.
    later: Vec<egui::Event>,
    /// Events of the next frame that `route_keyboard` has already seen.
    routed: usize,
    /// The kind of dialog drawn in the last frame.
    drawn_dialog: Option<std::mem::Discriminant<Dialog>>,
    /// Scale and reduced motion of the style in use.
    style: Option<(f32, bool)>,
    frame_times: Vec<f32>,
    pub frames: u64,
}

struct Save {
    file: &'static str,
    change: Change,
}

enum Change {
    /// Encodes its copy of the data on the thread that saves: large notes take longer than a frame.
    Write(Box<dyn Fn() -> io::Result<Vec<u8>> + Send>),
    /// The user did not want this backup.
    Declined(PathBuf),
    /// The marker of a run: the terminals that run, with the numbers of their processes.
    Mark(Vec<(String, Vec<u32>)>, Vec<recovery::Running>),
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::with_dir(&cc.egui_ctx, persist::data_dir())
    }

    pub fn with_dir(ctx: &Context, dir: PathBuf) -> Self {
        let previous = recovery::before(&dir);
        let mut opening = Opening::default();
        // The lock of `main` keeps a second window away; this holds for whatever comes around it.
        if previous == Before::Open {
            opening.read_only = true;
            opening.problems.push("Another Orbit uses these files. Changes will not be saved".into());
        }
        let settings: Settings = opening.load(&dir, Restored::Settings).unwrap_or_default();
        let saved: Option<Document> = opening.load(&dir, Restored::Document);
        let first = saved.is_none() && opening.is_clean();
        let doc = saved.unwrap_or_default();
        let mut reopen = restore::Reopen::new(opening.load_memory(&dir), &doc);
        // Not the same as read only: the marker of an Orbit that is gone is ours to replace.
        let ours = previous != Before::Open;
        let stopped = match previous {
            Before::Stopped(s) => Some(s),
            _ => None,
        };
        if let Some(s) = &stopped {
            reopen.stopped(s, &doc);
        }
        let Opening { mut problems, offers, held, read_only } = opening;
        ctx.set_fonts(theme::fonts(settings.font_family.as_deref()));
        theme::apply(ctx);
        let waker = Arc::new(UiWaker(ctx.clone()));
        let hub = Hub::start(waker.clone(), |title, body, id| {
            let _ = crate::platform::notify::toast(title, status::wording(body), id);
        })
        .ok();
        if hub.is_none() {
            problems.push("Claude state detection is unavailable".into());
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
            closed: Vec::new(),
            runs: 0,
            hub,
            events: None,
            away: timeline::Away::new(),
            cli: CliState::Searching,
            searches: 0,
            searched: None,
            locating: false,
            waiting_for_cli: Vec::new(),
            launch: composer::Launch::default(),
            tx,
            rx,
            view: geo::Rect::new(0.0, 0.0, 1280.0, 800.0),
            flight: None,
            camera_moved: Instant::now(),
            trails: HashMap::new(),
            way_back: None,
            intervention: None,
            corner: chrome::minimap::Corner::default(),
            focus_mode: None,
            active: None,
            selection: Vec::new(),
            selected_group: None,
            editing: None,
            history: HashMap::new(),
            canvas: canvas::State::default(),
            glyphs: Glyphs::default(),
            ratio: 0.0,
            cell: Vec2::ZERO,
            actions: Vec::new(),
            dialog: (!offers.is_empty()).then_some(Dialog::Restore),
            offers,
            reopen,
            marker: ours.then(Default::default),
            find: None,
            queue_open: false,
            filter: None,
            test_counts: None,
            resources: Default::default(),
            inspector: inspector::Inspector::default(),
            files: None,
            choice: None,
            notices: Notices::default(),
            gestures: if first { Gestures::First } else { Gestures::Hidden },
            allow_close: false,
            clipboard: None,
            test_clipboard: None,
            test_links: None,
            animations: crate::platform::animations_enabled,
            animated: true,
            focused: false,
            keys_down: HashMap::new(),
            word: None,
            later: Vec::new(),
            routed: 0,
            drawn_dialog: None,
            style: None,
            frame_times: Vec::new(),
            frames: 0,
        };
        problems.into_iter().for_each(|p| app.error(p));
        if let Some(s) = stopped {
            app.tell_of_stop(s);
        }
        if ours && let Some(note) = recovery::new_note(&app.dir) {
            app.error(format!("A crash note was written: {}", note.display()));
        }
        let undecided = app.undecided();
        app.send_marker(Vec::new(), undecided);
        app.start_history();
        app.apply_settings();
        app.find_cli();
        app
    }

    #[doc(hidden)]
    pub fn hub(&self) -> Option<&Arc<Hub>> {
        self.hub.as_ref()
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

    #[doc(hidden)]
    pub fn trigger(&mut self, action: Action) {
        self.actions.push(action);
    }

    #[doc(hidden)]
    pub fn select(&mut self, ids: Vec<String>) {
        self.selection = ids;
        self.active = None;
    }

    /// Of the canvas on the screen, for the gallery.
    #[doc(hidden)]
    pub fn view_height(&self) -> f64 {
        self.view.h
    }

    /// The session or object under a point of the window.
    #[doc(hidden)]
    pub fn under(&self, at: egui::Pos2) -> Option<String> {
        self.item_under(at)
    }

    #[doc(hidden)]
    pub fn edited(&self) -> Option<&str> {
        self.editing.as_ref().map(|e| e.id.as_str())
    }

    #[doc(hidden)]
    pub fn selected(&self) -> &[String] {
        &self.selection
    }

    /// What the last arrangement moved out of view.
    #[doc(hidden)]
    pub fn marked(&self) -> &[String] {
        &self.canvas.arranging.away
    }

    #[doc(hidden)]
    pub fn activate(&mut self, id: Option<&str>) {
        self.active = None;
        if let Some(id) = id {
            self.give_keyboard(id);
        }
        self.selection = id.map(Into::into).into_iter().collect();
    }

    fn find_cli(&mut self) {
        self.cli = CliState::Searching;
        self.searches += 1;
        let search = self.searches;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        let custom = self.settings.claude_path.clone();
        self.searched.clone_from(&custom);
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
        // Measured again before anything is drawn; grids follow the new cell size.
        self.ratio = 0.0;
    }

    /// By the switch in the settings, or because Windows has its animations off.
    fn reduced_motion(&self) -> bool {
        self.settings.reduced_motion || !self.animated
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
        match &self.focus_mode {
            // The mode does not survive a restart, nor do its views.
            Some(mode) => {
                let mut doc = self.doc.clone();
                mode.restore(&mut doc, None);
                self.save(&doc);
            }
            None => self.save(&self.doc),
        }
    }

    fn save<T: Saved + Clone + Send + 'static>(&self, data: &T) {
        let held = self.held.contains(&T::FILE) || self.offers.iter().any(|o| o.file == T::FILE);
        if !self.read_only && !held {
            let data = data.clone();
            let change = Change::Write(Box::new(move || persist::encode(&data)));
            let _ = self.saver.send(Save { file: T::FILE, change });
        }
    }

    /// Writes what is in memory now, which may be newer than what failed.
    fn save_again(&mut self, file: &'static str, declined: Option<PathBuf>) {
        match declined {
            Some(copy) => drop(self.saver.send(Save { file, change: Change::Declined(copy) })),
            None if file == Document::FILE => self.save_document(),
            None if file == Memory::FILE => self.save_memory(),
            None => self.save(&self.settings),
        }
    }

    fn now_ms(&self) -> u64 {
        self.hub.as_ref().map_or(0, |h| h.now_ms())
    }

    fn run(&mut self, action: Action) {
        if matches!(action, Action::Redo | Action::Undo) {
            // What was typed in an object is the newest step.
            self.end_edit();
        }
        if self.focus_mode.is_some() && matches!(action, Action::Inspector | Action::Minimap) {
            // What they show is hidden in the mode: asking for it leaves, and never switches it off.
            self.leave_focus_mode(true);
            let on = match action {
                Action::Inspector => self.settings.blocks.inspector.open,
                _ => self.settings.show_minimap,
            };
            if on {
                return;
            }
        }
        match action {
            Action::NewTerminal => self.open_new(None),
            Action::Compose => self.compose(None),
            Action::NewShell => self.new_shell(self.view_middle()),
            Action::NewClaude => self.new_claude(self.view_middle()),
            Action::Select => self.canvas.tool = canvas::Tool::Select,
            Action::Pan => {
                self.active = None;
                self.canvas.tool = canvas::Tool::Pan;
            }
            Action::NewNote => self.create_note(self.view_middle()),
            Action::Palette => self.dialog = Some(Dialog::palette(false)),
            Action::Timeline => self.open_timeline(None),
            Action::SearchSessions => self.dialog = Some(Dialog::palette(true)),
            Action::NextAttention => {
                let queue = self.queue();
                match status::next_alert(&queue, self.active.as_deref()).map(|a| a.id.clone()) {
                    Some(id) => self.focus_session(&id),
                    None => self.info("Nothing needs your attention"),
                }
            }
            Action::Queue => self.queue_open = !self.queue_open,
            Action::MissionControl => self.open_mission(),
            Action::Intervene => self.intervene(),
            Action::FindInTerminal => {
                if let Some(id) = self.chosen_terminal() {
                    dialogs::Find::open(&mut self.find, id);
                }
            }
            Action::Back => self.travel(Way::Back),
            Action::Forward => self.travel(Way::Forward),
            Action::FitAll => self.fit_all(),
            Action::FitSelection => self.fit_selection(),
            Action::FocusTerminal => {
                if let Some(id) = self.chosen_terminal() {
                    self.focus_session(&id);
                }
            }
            Action::GoLeft => self.go(Step::To(Direction::Left)),
            Action::GoRight => self.go(Step::To(Direction::Right)),
            Action::GoUp => self.go(Step::To(Direction::Up)),
            Action::GoDown => self.go(Step::To(Direction::Down)),
            Action::GoNext => self.go(Step::Next),
            Action::GoPrevious => self.go(Step::Previous),
            Action::SelectLeft => self.select_toward(Direction::Left, false),
            Action::SelectRight => self.select_toward(Direction::Right, false),
            Action::SelectUp => self.select_toward(Direction::Up, false),
            Action::SelectDown => self.select_toward(Direction::Down, false),
            Action::AddLeft => self.select_toward(Direction::Left, true),
            Action::AddRight => self.select_toward(Direction::Right, true),
            Action::AddUp => self.select_toward(Direction::Up, true),
            Action::AddDown => self.select_toward(Direction::Down, true),
            Action::OpenSelected => self.open_selected(),
            Action::ZoomIn => self.zoom_by(1.25),
            Action::ZoomOut => self.zoom_by(0.8),
            Action::Group => self.group_selection(),
            Action::Arrange => self.arrange(geo::Arrange::Balanced),
            Action::Duplicate => self.duplicate(&self.selection.clone()),
            Action::Rename => self.rename_selected(),
            Action::CloseTerminal => self.request_close(self.selection.clone()),
            Action::Copy => self.copy(),
            Action::Paste => self.paste(),
            Action::Inspector => self.toggle_inspector(),
            Action::Minimap => self.toggle_minimap(),
            Action::Settings => self.dialog = Some(Dialog::Settings(dialogs::Tab::General)),
            Action::FocusMode => self.toggle_focus_mode(),
            Action::Undo | Action::Redo => {
                let w = self.doc.current_mut();
                let h = self.history.entry(w.id.clone()).or_default();
                let changed = if action == Action::Undo { h.undo(w) } else { h.redo(w) };
                if changed {
                    let there: HashSet<&str> = w.items().map(|i| i.id()).collect();
                    self.selection.retain(|id| there.contains(id.as_str()));
                    self.sync_grids();
                    self.touch();
                }
            }
        }
    }

    fn receive(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Launched(id, run, result) => {
                    let wanted = self.doc.locate(&id).map(|(_, s)| self.grid_for(&s.rect));
                    let Some(l) = self.live.get_mut(&id).filter(|l| l.run == run) else {
                        // Closed while it was opening. Quitting waits for its program too.
                        self.came_late(id, run, result.ok());
                        continue;
                    };
                    match result {
                        Ok(t) => {
                            if let Some(g) = wanted {
                                t.resize(g);
                            }
                            l.term = Some(t);
                            self.reopen.launched(&id);
                        }
                        Err(e) => l.failure = Some(e),
                    }
                }
                Msg::Checked(turn, result) => self.launch_checked(&turn, result),
                Msg::Cli(search, _) if search != self.searches => {}
                Msg::Cli(_, found) => {
                    self.cli = found.map_or(CliState::Missing, CliState::Found);
                }
                Msg::SaveFailed(file, declined, why) => {
                    let what = if declined.is_some() { "keep the copy of" } else { "save" };
                    let notice = Notice::error(format!("Could not {what} {file}: {why}"));
                    self.notify(notice.offer("Try again", move |app| app.save_again(file, declined)));
                }
                other => self.dialog_message(other),
            }
        }
    }

    /// Keeps a window that is being closed, for the question, when programs still run. Tells whether it did.
    fn ask_to_quit(&mut self, ctx: &Context) -> bool {
        let closing = ctx.input(|i| i.viewport().close_requested());
        let ask = closing && !self.allow_close && self.running_count() > 0;
        if ask {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.dialog = Some(Dialog::Quit);
        }
        ask
    }

    /// What goes on whether the window is drawn or not.
    fn advance(&mut self, focused: bool) {
        self.receive();
        self.track_sessions(focused);
        self.step_waiting();
        self.step_launch();
        self.remember_sessions(focused);
        self.closing.retain(sessions::Ending::stays);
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
        // When eframe cannot draw, it keeps its input and brings it here again with what came since.
        let mut new = input.events.split_off(self.routed.min(input.events.len()));
        self.keep_order(ctx, &input.events, &mut new);
        self.note_use(&new);
        let seen = std::mem::replace(&mut input.events, new);
        self.watch_peek(input);
        self.route_keyboard(ctx, input);
        input.events.splice(0..0, seen);
        self.routed = input.events.len();
    }

    /// The only call that eframe makes while the window is minimized or covered, or when a frame is late.
    /// It also comes before every `ui`.
    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        // The first frame measures the letters, and the size of a terminal depends on them.
        if self.frames == 0 {
            return;
        }
        self.watch_resources(ctx);
        let hidden = ctx.input(|i| i.viewport().visible()) == Some(false);
        if hidden {
            self.advance(false);
            for t in self.live.values().filter_map(|l| l.term.as_ref()) {
                t.set_cadence(NEVER);
            }
        }
        self.history_problem();
        if self.ask_to_quit(ctx) && hidden {
            // The question is in the window.
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let started = Instant::now();
        let ctx = ui.ctx().clone();
        self.routed = 0;
        let focused = ctx.input(|i| i.focused);
        self.measure_font();
        if self.frames == 0 || (focused && !self.focused) {
            self.animated = (self.animations)();
        }
        self.focused = focused;
        if self.frames == 0 {
            self.reopen_sessions();
        }
        self.advance(focused);
        self.collect_clipboard(focused);
        for a in std::mem::take(&mut self.actions) {
            self.run(a);
        }
        // After what the user asked for, which is meant for the terminal in view until then.
        self.step_intervention(focused);
        // An action may have changed the settings, and nothing can be drawn before.
        self.measure_font();
        self.ask_to_quit(&ctx);
        let style = (ctx.pixels_per_point(), self.reduced_motion());
        if self.style != Some(style) {
            theme::restyle(&ctx, style.0, style.1);
            self.style = Some(style);
        }
        self.glyphs.begin_frame(&ctx);
        let area = ui.max_rect();
        self.place_view(&ctx, area);
        self.follow_focus_mode();
        self.step_camera();
        self.draw_canvas(ui);
        self.draw_chrome(&ctx);
        self.end_arranging();
        self.draw_dialogs(&ctx);
        self.draw_peek(&ctx);
        controls::ring_focused(&ctx);
        self.end_word(&ctx);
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
        if matches!(self.dialog, Some(Dialog::Settings(dialogs::Tab::Diagnostics))) {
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
        // A first answer may have come since the last frame: its conversation can be resumed.
        self.track_sessions(false);
        self.save_document();
        // Before the programs end: their last state is the one that the user left.
        self.remember_sessions(false);
        self.save_memory();
        self.live.retain(|_, l| l.waits.is_none());
        self.end_launch();
        // Closing the channel ends the saver after its last write.
        self.saver = channel().0;
        let live: Vec<_> = self.live.drain().filter_map(|(_, l)| l.term).collect();
        for t in &live {
            t.pty().close(Duration::from_millis(2500));
        }
        let wait = |terms: Vec<&Terminal>, limit: Duration| {
            let start = Instant::now();
            while terms.iter().any(|t| t.pty().is_running()) && start.elapsed() < limit {
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        wait(live.iter().map(|t| &**t).collect(), Duration::from_secs(3));
        self.receive_late(Duration::from_secs(3));
        // Their grace period is longer, and began when each was closed.
        let closing = self.closing.iter().filter_map(|e| e.term.as_deref()).collect();
        wait(closing, CLOSE_GRACE + Duration::from_millis(500));
        self.closing.clear();
        // After the sessions ended: this writes the rest of their events.
        self.events = None;
        if let Some(t) = self.save_thread.take() {
            let _ = t.join();
        }
        // Last: until here, a stop would be one to tell about.
        if self.marker.take().is_some() {
            let _ = recovery::unmark(&self.dir);
        }
    }
}

fn start_saver(dir: PathBuf, tx: Sender<Msg>, ctx: Context) -> (Sender<Save>, std::thread::JoinHandle<()>) {
    let (saver, requests) = channel::<Save>();
    let thread = std::thread::spawn(move || {
        let mut writers =
            [Writer::new::<Document>(&dir), Writer::new::<Settings>(&dir), Writer::new::<Memory>(&dir)];
        let orbit = recovery::Process::own();
        while let Ok(first) = requests.recv() {
            let batch: Vec<_> = std::iter::once(first).chain(requests.try_iter()).collect();
            for (i, Save { file, change }) in batch.iter().enumerate() {
                if let Change::Mark(running, undecided) = change {
                    // Without it only the next start knows less; there is nothing for the user to do.
                    if !batch[i + 1..].iter().any(|s| matches!(s.change, Change::Mark(..))) {
                        let _ = recovery::mark(&dir, orbit, running, undecided);
                    }
                    continue;
                }
                let Some(writer) = writers.iter_mut().find(|w| w.file == *file) else { continue };
                let newer = |s: &Save| s.file == *file && matches!(s.change, Change::Write(_));
                let result = match change {
                    // A slider asks for a save in every frame; only the last one matters.
                    Change::Write(_) if batch[i + 1..].iter().any(newer) => continue,
                    Change::Write(encode) => encode().and_then(|bytes| writer.write(&bytes)),
                    Change::Declined(copy) => writer.keep_declined(copy),
                    Change::Mark(..) => continue,
                };
                if let Err(e) = result {
                    let declined = match change {
                        Change::Write(_) | Change::Mark(..) => None,
                        Change::Declined(copy) => Some(copy.clone()),
                    };
                    let _ = tx.send(Msg::SaveFailed(file, declined, e.to_string()));
                    ctx.request_repaint();
                }
            }
        }
    });
    (saver, thread)
}
