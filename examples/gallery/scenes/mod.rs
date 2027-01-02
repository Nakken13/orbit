//! What each capture shows. One file per family; a new family adds its file to `all`.

mod canvas;
mod composer;
mod controls;
mod dialogs;
mod files;
mod inspector;
mod launch;
mod menus;
mod messages;
mod mission;
mod objects;
pub mod programs;
mod shell;
mod start;
mod templates;
mod timeline;

use std::fs::File;
use std::path::Path;

use eframe::egui;
use orbit::app::Start;
use orbit::app::status::Kind as Status;
use orbit::geometry::{GAP, Rect, bounds};
use orbit::model::{Group, Kind, Session, Workspace};
use orbit::settings::Action;

use crate::stage::{Stage, Step};

pub struct Scene {
    pub name: &'static str,
    /// Prepares the data folder before the application opens it. A returned file is held open.
    pub files: fn(&Path) -> Option<File>,
    /// Adds sessions, once per window.
    pub build: fn(&mut Stage),
    /// Leads to the state to capture, once per size.
    pub show: fn(&Stage) -> Vec<Step>,
    /// Start of a text that every capture must contain, for what a click or an action opens.
    pub shows: &'static str,
    /// Undoes what Escape and an empty selection do not.
    pub undo: fn() -> Vec<Step>,
    /// The scene is a question that Escape does not close.
    pub stays: bool,
    /// Drawn over the window.
    pub draw: Option<fn(&mut egui::Ui)>,
    /// The window acts as the one that has the keyboard, which shows where the keyboard is.
    pub focused: bool,
}

/// Starting point for the entries of a family.
const SCENE: Scene = Scene {
    name: "",
    files: |_| None,
    build: |_| {},
    show: |_| fit(),
    shows: "",
    undo: Vec::new,
    stays: false,
    draw: None,
    focused: false,
};

pub fn all() -> impl Iterator<Item = &'static Scene> {
    let families = [
        start::SCENES,
        canvas::SCENES,
        shell::SCENES,
        objects::SCENES,
        inspector::SCENES,
        files::SCENES,
        launch::SCENES,
        composer::SCENES,
        templates::SCENES,
        mission::SCENES,
        timeline::SCENES,
        menus::SCENES,
        dialogs::SCENES,
        controls::SCENES,
        messages::SCENES,
    ];
    families.into_iter().flatten()
}

pub fn find(name: &str) -> Option<&'static Scene> {
    all().find(|s| s.name == name)
}

/// What the program of a session does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Does {
    Permission,
    Question,
    Work,
    /// Works, with a call that never ends.
    Edit,
    Finish,
    /// Finished, and the user has looked at it.
    Seen,
    Wait,
    Limit,
    Fail,
    Shell,
    /// A program that rang the bell.
    Ring,
    /// Draws on a light background.
    Light,
    /// Ends with code 3.
    Exit,
    /// Ends without an error.
    End,
    /// Does not exist.
    Missing,
    /// Opens and never says that it is ready.
    Silent,
    /// Its events do not reach Orbit any more.
    Unheard,
    /// Not started.
    Nothing,
}

impl Does {
    /// Name of the fixture screen.
    pub fn screen(self) -> &'static str {
        match self {
            Self::Permission => "permission",
            Self::Question => "question",
            Self::Finish | Self::Seen => "done",
            Self::Edit => "editing",
            Self::Wait => "ready",
            Self::Limit => "limit",
            Self::Fail => "error",
            Self::Shell => "shell",
            _ => "working",
        }
    }

    pub fn status(self) -> Status {
        match self {
            Self::Permission => Status::Permission,
            Self::Question => Status::Question,
            Self::Work | Self::Edit => Status::Working,
            Self::Finish => Status::Finished,
            Self::Seen => Status::Idle,
            Self::Wait => Status::Ready,
            Self::Limit => Status::Limited,
            Self::Fail => Status::Error,
            Self::Shell | Self::Ring | Self::Light => Status::Shell,
            Self::Exit | Self::End => Status::Exited,
            Self::Missing => Status::Failed,
            Self::Silent => Status::Starting,
            Self::Unheard => Status::Unknown,
            Self::Nothing => Status::Stopped,
        }
    }

    fn kind(self) -> Kind {
        let custom = |program: String, args: &[&str]| Kind::Custom {
            program,
            args: args.iter().map(|a| (*a).to_owned()).collect(),
        };
        match self {
            Self::Shell => custom(crate::fixture(), &["scene", "shell"]),
            Self::Ring => custom(crate::fixture(), &["echo", "\u{7}"]),
            Self::Exit => custom(crate::fixture(), &["exit", "3"]),
            Self::End => custom(crate::fixture(), &["exit", "0"]),
            Self::Light => custom(std::env::current_exe().unwrap().display().to_string(), &["light-program"]),
            Self::Missing => custom("missing-tool".into(), &[]),
            _ => Kind::Claude,
        }
    }
}

/// Name, project, branch and behavior of a made-up session.
type Demo = (&'static str, &'static str, &'static str, Does);

const TEN: [Demo; 10] = [
    ("Checkout flow", "storefront", "feat/checkout", Does::Permission),
    ("Search index", "storefront", "main", Does::Work),
    ("Dev server", "storefront", "main", Does::Shell),
    ("Session expiry", "auth-service", "fix/expiry", Does::Finish),
    ("Cache strategy", "listing-api", "perf/cache", Does::Question),
    ("Type cleanup", "listing-api", "main", Does::Work),
    ("Release notes", "docs", "main", Does::Wait),
    ("Billing webhooks", "billing", "feat/webhooks", Does::Limit),
    ("Token refresh", "auth-service", "fix/expiry", Does::Fail),
    ("Migration", "billing", "feat/invites", Does::Permission),
];

const SIZE: (f64, f64) = (816.0, 558.0);

fn grid(stage: &mut Stage, demos: &[Demo], cols: usize) {
    for (i, (name, project, branch, does)) in demos.iter().enumerate() {
        let (x, y) = ((i % cols) as f64 * (SIZE.0 + GAP), (i / cols) as f64 * (SIZE.1 + GAP));
        let dir = stage.repo(project, branch);
        let mut session = Session::new(*name, does.kind(), Some(dir), Rect::new(x, y, SIZE.0, SIZE.1));
        session.env.insert("ORBIT_FIXTURE_SCENE".into(), does.screen().into());
        stage.add(session, *does);
    }
    stage.app.doc.current_mut().name = "Storefront".into();
}

fn one(stage: &mut Stage) {
    grid(stage, &TEN[..1], 1);
}

/// A single session that is not Claude.
fn checkout(stage: &mut Stage, does: Does) {
    grid(stage, &[("Checkout flow", "storefront", "feat/checkout", does)], 1);
}

fn four(stage: &mut Stage) {
    grid(stage, &TEN[..4], 2);
}

/// The first `n` of the ten, not running.
fn stopped(stage: &mut Stage, n: usize, cols: usize) {
    let demos: Vec<Demo> = TEN[..n].iter().map(|d| (d.0, d.1, d.2, Does::Nothing)).collect();
    grid(stage, &demos, cols);
}

fn two_workspaces(stage: &mut Stage) {
    four(stage);
    stage.app.doc.workspaces.push(Workspace::new("Personal"));
}

fn ten(stage: &mut Stage) {
    grid(stage, &TEN, 4);
}

fn grouped(stage: &mut Stage) {
    ten(stage);
    let ids = stage.ids.clone();
    let w = stage.app.doc.current_mut();
    let groups = [("Storefront", 0..3), ("Services", 3..6), ("Platform", 6..10)];
    for (g, (name, members)) in groups.into_iter().enumerate() {
        let members = &ids[members];
        for (k, id) in members.iter().enumerate() {
            let (x, y) =
                (g as f64 * 1790.0 + (k % 2) as f64 * (SIZE.0 + GAP), (k / 2) as f64 * (SIZE.1 + GAP));
            w.session_mut(id).unwrap().rect = Rect::new(x, y, SIZE.0, SIZE.1);
        }
        let mut group = Group::new(name, bounds(members.iter().map(|i| w.session(i).unwrap().rect)).unwrap());
        group.accent = Some(g as u8);
        for id in members {
            w.session_mut(id).unwrap().group = Some(group.id.clone());
        }
        w.groups.push(group);
    }
}

fn fit() -> Vec<Step> {
    vec![Step::run(|s| s.app.fit_all())]
}

/// Everything in view, then this step.
fn on_screen(step: Step) -> Vec<Step> {
    vec![Step::run(|s| s.app.fit_all()), Step::Still, step]
}

fn fit_then(action: Action) -> Vec<Step> {
    on_screen(Step::run(move |s| s.app.trigger(action)))
}

/// Starts everything that was added, two sessions in the same state one after the other: the
/// attention queue sorts them by waiting time, which must not depend on chance.
pub fn settle(stage: &mut Stage) -> bool {
    let mut busy: Vec<Does> = Vec::new();
    for i in 0..stage.ids.len() {
        let (id, does) = (stage.ids[i].clone(), stage.does[i]);
        let drawn = |s: &Stage| s.app.terminal(&id).is_none_or(|t| !t.screen_text().trim().is_empty());
        let started = stage.started.contains(&id);
        let settled = started && stage.as_told(i) && (does.status() == Status::Exited || drawn(stage));
        if does == Does::Nothing || settled {
            continue;
        }
        if !started && !busy.contains(&does) {
            stage.app.start(&id, Start::Fresh);
            stage.started.push(id);
        }
        busy.push(does);
    }
    busy.is_empty()
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_are_unique_and_usable_as_file_names() {
        let mut names: Vec<_> = super::all().map(|s| s.name).collect();
        assert!(
            names
                .iter()
                .all(|n| n.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
        );
        assert!(names.iter().all(|n| !crate::COMMANDS.contains(n)));
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
    }

    #[test]
    fn what_a_scene_opens_is_checked() {
        let canvas: Vec<_> = super::canvas::SCENES.iter().map(|s| s.name).collect();
        for s in super::all().filter(|s| !canvas.contains(&s.name)) {
            assert!(!s.shows.is_empty(), "{}", s.name);
        }
    }
}
