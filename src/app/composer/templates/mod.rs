//! The dialog of the templates: the list, saving one, and looking at a file before it is added.

mod browse;
mod details;
mod parts;
mod review;
mod save;

use std::path::{Path, PathBuf};

use eframe::egui::{Context, Key, Modifiers, Popup};

use crate::app::controls::{Blank, Button, actions, let_go};
use crate::app::dialogs::{Dialog, Outcome, clean, confirm, modal, title};
use crate::app::{App, Msg};
use crate::model::{Imported, MAX_FILE, Template, Workspace, numbered};
use crate::persist;
use browse::Browse;
pub(in crate::app) use browse::nothing_in;
use review::Review;
use save::Save;

pub(in crate::app) struct Templates {
    list: Browse,
    view: View,
}

enum View {
    List,
    Save(Box<Save>),
    /// A file whose content is not in the list yet.
    Review(Box<Review>),
    /// Why a file was refused.
    Refused(String),
}

/// What the dialog shows in the next frame.
enum Next {
    Stay,
    Close,
    Go(View),
}

impl Templates {
    /// A folder that was chosen in a window of Windows.
    pub(in crate::app) fn set_base(&mut self, dir: String) {
        self.list.set_base(dir);
    }
}

fn holds(t: &Template) -> String {
    confirm::contents(t.sessions.len(), t.objects.len())
}

/// Two names that differ only in their letters would look like one template.
fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn free_name(name: &str, all: &[Template]) -> String {
    numbered(name, |n| all.iter().any(|t| same_name(&t.name, n)))
}

fn pressed(ctx: &Context, modifiers: Modifiers, key: Key) -> bool {
    !Popup::is_any_open(ctx) && ctx.input_mut(|i| i.consume_key(modifiers, key))
}

impl App {
    /// Shows the list with this template, or with the example after the last one.
    pub(in crate::app) fn open_templates(&mut self, at: usize) {
        self.show_templates(at, View::List);
    }

    fn show_templates(&mut self, at: usize, view: View) {
        let list = Browse::new(at.min(self.doc.templates.len()));
        self.dialog = Some(Dialog::Templates(Box::new(Templates { list, view })));
    }

    pub(in crate::app) fn save_as_template(&mut self) {
        let w = self.doc.current().clone();
        let save = Save::new(free_name(&w.name, &self.doc.templates), w, false);
        self.show_templates(0, View::Save(Box::new(save)));
    }

    /// The entries of the composer, which come back afterwards.
    pub(super) fn save_entries(&mut self, w: Workspace) {
        let save = Save::new(free_name(&w.name, &self.doc.templates), w, true);
        self.show_templates(0, View::Save(Box::new(save)));
    }

    pub(in crate::app) fn templates_dialog(&mut self, ctx: &Context, t: &mut Templates) -> Outcome {
        if !matches!(t.view, View::List) {
            t.list.opening = false;
        }
        let next = match &mut t.view {
            View::List => self.browse_templates(ctx, &mut t.list),
            View::Save(s) => self.save_template(ctx, &mut t.list, s),
            View::Review(r) => self.review_template(ctx, &mut t.list, r),
            View::Refused(why) => self.refused_template(ctx, why),
        };
        match next {
            Next::Stay => {}
            Next::Close => return Outcome::Close,
            Next::Go(view) => {
                t.view = view;
                // No control of the view before keeps the keyboard.
                let_go(ctx);
                ctx.request_repaint();
            }
        }
        Outcome::Keep
    }

    fn refused_template(&mut self, ctx: &Context, why: &str) -> Next {
        let ((again, back), dismissed) = modal(ctx, 400.0, |ui| {
            title(ui, "Import a template");
            let again = Blank::error(why).button("Choose another file").show(ui);
            let mut back = false;
            actions(ui, |ui| back = Button::new("Back").show(ui).clicked());
            (again, back)
        });
        if again {
            self.read_template(None);
        }
        if back || dismissed { Next::Go(View::List) } else { Next::Stay }
    }

    /// Asks which file to read, unless a test tells.
    fn read_template(&self, from: Option<PathBuf>) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let ask = || rfd::FileDialog::new().add_filter("Orbit template", &["json"]).pick_file();
            if let Some(path) = from.or_else(ask) {
                let result = read(&path);
                let _ = tx.send(Msg::TemplateRead(path, result));
                ctx.request_repaint();
            }
        });
    }

    #[doc(hidden)]
    pub fn import_template(&self, path: PathBuf) {
        self.read_template(Some(path));
    }

    /// Asks where to write it, unless a test tells. Long notes take too much time for a frame.
    fn write_template(&self, t: Template, to: Option<PathBuf>) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let ask = || {
                let name = crate::prompts::file_stem(&t.name, "template");
                let dialog = rfd::FileDialog::new().add_filter("Orbit template", &["json"]);
                dialog.set_file_name(format!("{name}.json")).save_file()
            };
            let (path, result) = match t.export() {
                Err(why) => (PathBuf::new(), Err(why)),
                Ok(text) => {
                    let Some(path) = to.or_else(ask) else { return };
                    let written = persist::write_atomic(&path, text.as_bytes());
                    (path, written.map_err(|e| format!("The template could not be written: {e}")))
                }
            };
            let _ = tx.send(Msg::TemplateWritten(path, result));
            ctx.request_repaint();
        });
    }

    #[doc(hidden)]
    pub fn export_template(&self, i: usize, to: PathBuf) {
        self.write_template(self.doc.templates[i].clone(), Some(to));
    }

    pub(in crate::app) fn template_read(&mut self, path: PathBuf, result: Result<Imported, String>) {
        // The answer to a dialog that was closed meanwhile is of no use.
        let Some(Dialog::Templates(t)) = &mut self.dialog else { return };
        t.view = match result {
            Ok(read) => View::Review(Box::new(Review::new(path, read))),
            Err(why) => View::Refused(why),
        };
        let_go(&self.ctx);
    }

    pub(in crate::app) fn template_written(&mut self, path: &Path, result: Result<(), String>) {
        match (&mut self.dialog, result) {
            (Some(Dialog::Templates(t)), Ok(())) => {
                let words = "Exported. Read it before you share it".to_owned();
                t.list.said = Some((words, path.parent().map(Path::to_owned)));
            }
            (Some(Dialog::Templates(t)), Err(why)) => {
                t.list.said = Some((why, None));
            }
            (_, Ok(())) => self.info("Template exported"),
            (_, Err(why)) => self.error(why),
        }
    }

    /// Shows a workspace made from a template. Its terminals wait for the user.
    fn open_workspace(&mut self, w: Workspace) {
        self.doc.workspaces.push(w);
        self.switch_workspace(self.doc.workspaces.len() - 1);
        self.fit_all();
        self.offer_launch(self.doc.current().sessions.iter().map(|s| s.id.clone()).collect());
        self.touch();
    }
}

/// Waits for the disk.
fn read(path: &Path) -> Result<Imported, String> {
    use std::io::Read;
    let lost = |e: std::io::Error| format!("This file could not be read: {e}");
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).map_err(lost)?;
    // One more than allowed, so that a larger file is seen as such.
    file.take(MAX_FILE as u64 + 1).read_to_end(&mut bytes).map_err(lost)?;
    Template::import(&String::from_utf8_lossy(&bytes))
}

fn cleaned(name: &str, or: &str) -> String {
    Some(clean(name)).filter(|n| !n.is_empty()).unwrap_or_else(|| or.to_owned())
}
