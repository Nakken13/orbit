//! What scenes work with: the application, its made-up sessions, and scripted pointer and keyboard.

use std::path::{Path, PathBuf};

use eframe::egui::{Key, Modifiers, Pos2, pos2, vec2};
use orbit::app::App;
use orbit::geometry::{Rect, point};
use orbit::model::Session;

use crate::fixed::Label;
use crate::scenes::Does;

pub struct Stage {
    pub app: App,
    /// Sessions of the scene in the order they were added.
    pub ids: Vec<String>,
    /// What each of them does.
    pub does: Vec<Does>,
    pub started: Vec<String>,
    /// Sessions that a scene has taken out for a moment.
    pub kept: Vec<Session>,
    base: PathBuf,
}

/// One thing at a time, each in its own frame or longer.
pub enum Step {
    Run(Box<dyn FnOnce(&mut Stage)>),
    /// Waits until the camera has arrived.
    Still,
    /// Waits this many milliseconds.
    Rest(u64),
    /// Moves the pointer there and leaves it.
    Point(Spot),
    /// Clicks, then takes the pointer away.
    Click(Spot),
    /// Same, twice in a row.
    Twice(Spot),
    /// Same with Ctrl held, which adds to the selection or takes away.
    Toggle(Spot),
    /// Same with the secondary button.
    Menu(Spot),
    /// Takes hold there, moves this many points to the right and down, and does not let go.
    Drag(Spot, f32, f32),
    /// Lets go.
    Release,
    Type(&'static str),
    Press(Key),
    /// Keeps these modifiers down until the next one of these steps.
    Hold(Modifiers),
    /// Turns the wheel this many lines where the pointer is.
    Wheel(f32),
    /// What the close button of the window asks for.
    CloseWindow,
}

impl Step {
    pub fn run(f: impl FnOnce(&mut Stage) + 'static) -> Self {
        Self::Run(Box::new(f))
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Spot {
    /// Fractions of the frame of a session.
    Session(usize, f64, f64),
    World(f64, f64),
    /// Points from the top left corner of the window.
    Window(f32, f32),
    /// The topmost text that reads exactly like this.
    Text(&'static str),
    /// This many points to the right of the middle of such a text, for a control without words.
    RightOf(&'static str, f32),
}

impl Stage {
    pub fn new(app: App, base: &Path) -> Self {
        Self { app, ids: vec![], does: vec![], started: vec![], kept: vec![], base: base.to_owned() }
    }

    /// Folder of the saved files.
    pub fn data(&self) -> &Path {
        &self.base
    }

    /// Folder that looks like a Git repository.
    pub fn repo(&self, name: &str, branch: &str) -> PathBuf {
        let dir = self.base.join(name);
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::write(dir.join(".git/HEAD"), format!("ref: refs/heads/{branch}\n")).unwrap();
        dir
    }

    /// The window starts it once the scene is built.
    pub fn add(&mut self, session: Session, does: Does) {
        self.ids.push(session.id.clone());
        self.does.push(does);
        self.app.doc.current_mut().sessions.push(session);
    }

    /// Whether this session is in the state that the scene gave it.
    pub fn as_told(&self, i: usize) -> bool {
        let session = self.app.doc.locate(&self.ids[i]).expect("the scene added it").1;
        self.app.status(session).kind == self.does[i].status()
    }

    pub fn activate(&mut self, i: usize) {
        let id = self.ids[i].clone();
        self.app.activate(Some(&id));
    }

    pub fn focus(&mut self, i: usize) {
        let id = self.ids[i].clone();
        self.app.focus_session(&id);
    }

    pub fn find(&self, spot: Spot, labels: &[Label]) -> Option<Pos2> {
        let (x, y) = match spot {
            Spot::World(x, y) => (x, y),
            Spot::Window(x, y) => return Some(pos2(x, y)),
            Spot::Session(i, fx, fy) => {
                let Rect { x, y, w, h } = self.app.doc.current().session(&self.ids[i])?.rect;
                (x + w * fx, y + h * fy)
            }
            Spot::Text(text) => {
                let found = labels.iter().rev().find(|l| l.text == text && l.rect.is_positive());
                return found.map(|l| l.rect.center());
            }
            Spot::RightOf(text, dx) => return self.find(Spot::Text(text), labels).map(|p| p + vec2(dx, 0.0)),
        };
        let p = self.app.doc.current().camera.to_screen(point(x, y));
        Some(pos2(p.x as f32, p.y as f32))
    }

    /// Waiting times on screen, in milliseconds.
    pub fn ages(&self) -> Vec<u64> {
        let now = self.app.hub().map_or(0, |h| h.now_ms());
        self.app.doc.current().sessions.iter().filter_map(|s| self.app.status(s).age_ms(now)).collect()
    }
}
