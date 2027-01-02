//! Web links, and references to files and folders. A disk is only asked on a thread, about what is in view,
//! and an address or a path leaves this computer only when the user opens it.

use std::collections::HashMap;
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use eframe::egui::{Color32, Context, Id, Painter, Rect, Ui, pos2};

use super::note::{Draft, Level, level, sheet, title};
use super::zoomed::{line, plain};
use super::{Editor, Face, corner, full};
use crate::app::controls::{Button, Entry};
use crate::app::{App, Msg};
use crate::geometry::Point;
use crate::icons::Icon;
use crate::objects::link::{Found, address, is_address, is_checked, is_document, look};
use crate::objects::{Content, Link, Object, Text, TextSize};
use crate::theme::{self, size, space};

/// World size of a new one.
const NEW: (f64, f64) = (280.0, 96.0);
/// World height of one row of a card.
const ROW: f32 = 22.0;
/// Seconds before a path in view is looked at again.
const AGAIN: f64 = 10.0;
const NOT_FOUND: &str = "The file was not found";

#[derive(Clone, Default)]
struct Seen {
    asked: Option<f64>,
    found: Option<Found>,
    /// What the thread that looks has found.
    next: Option<Arc<OnceLock<Found>>>,
}

/// What was last found at `path`. Lives in the memory of egui. Nothing asks for a frame to look again.
fn found(ctx: &Context, path: &Path) -> Option<Found> {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| {
        let all = d.get_temp_mut_or_default::<HashMap<PathBuf, Seen>>(Id::unique("referenced paths"));
        let seen = all.entry(path.to_owned()).or_default();
        if let Some(found) = seen.next.as_ref().and_then(|n| n.get()) {
            // Counted from the answer: a disk slower than the pause would else be asked without end.
            (seen.asked, seen.found, seen.next) = (Some(now), Some(*found), None);
        }
        // One thread at most for a path: a disk that does not answer holds it for a long time.
        if seen.next.is_none() && seen.asked.is_none_or(|t| now - t >= AGAIN) {
            let next = Arc::new(OnceLock::new());
            (seen.asked, seen.next) = (Some(now), Some(next.clone()));
            let (path, ctx) = (path.to_owned(), ctx.clone());
            std::thread::spawn(move || {
                let _ = next.set(look(&path));
                ctx.request_repaint();
            });
        }
        seen.found
    })
}

fn status(ctx: &Context, path: &Path) -> (&'static str, Color32) {
    if !is_checked(path) {
        return ("Network path, not checked", theme::SECONDARY);
    }
    match found(ctx, path) {
        None => ("Checking…", theme::SECONDARY),
        Some(Found::Missing) => ("Not found", theme::ERROR),
        Some(Found::Folder) => ("Folder", theme::SECONDARY),
        Some(Found::File) => ("File", theme::SECONDARY),
    }
}

impl Face for Link {
    fn min_size(&self) -> (f64, f64) {
        (160.0, 64.0)
    }

    fn paint(&self, p: &Painter, r: Rect, zoom: f32) {
        sheet(p, r, zoom, theme::RAISED);
        if !full(r, zoom) {
            let near = level(TextSize::Small, r.width(), zoom) != Level::Block;
            title(p, r.shrink(space::XS), near, self.title());
            return;
        }
        let inner = r.shrink(space::S * zoom);
        let clip = p.with_clip_rect(inner.intersect(p.clip_rect()));
        let body = size::zoomed(size::BODY, zoom);
        let small = theme::ui_font(size::zoomed(size::CAPTION, zoom));
        let row = |n: f32| pos2(inner.left(), inner.top() + (n + 0.5) * ROW * zoom);
        let [first, second, third] = [0.0, 1.0, 2.0].map(row);
        let width = inner.width();
        line(&clip, first, self.title(), theme::semibold(body), theme::TEXT, width);
        let below = match self {
            Self::Web { url, .. } => url.as_str().to_owned(),
            Self::File { path } => path.display().to_string(),
        };
        line(&clip, second, &below, small.clone(), theme::SECONDARY, width);
        if let Self::File { path } = self {
            let (words, color) = status(p.ctx(), path);
            line(&clip, third, words, small, color, width);
        }
    }

    fn editable(&self) -> bool {
        matches!(self, Self::Web { .. })
    }

    fn editor(&self) -> Option<Box<dyn Editor>> {
        let Self::Web { title, url } = self else { return None };
        let (title, url) = (title.as_str(), url.as_str());
        let lines = if url.is_empty() { title.to_owned() } else { format!("{title}\n{url}") };
        let make = |written: Text| {
            let (title, rest) = written.as_str().split_once('\n').unwrap_or((written.as_str(), ""));
            let mut url: String = rest.lines().map(str::trim).collect();
            let title = if url.is_empty() && is_address(title) {
                url = title.trim().to_owned();
                ""
            } else {
                title
            };
            // Parts of a text that is not too long are not either.
            let part = |t: &str| Text::new(t).unwrap_or_else(|| written.clone());
            Content::Link(Self::Web { title: part(title), url: part(&url) })
        };
        let draft = Draft::of(&Text::new(&lines)?, theme::RAISED, size::BODY, Box::new(make));
        Some(draft.with(plain, "Title, then the address on the next line"))
    }
}

/// Hands a path to Explorer, which opens a folder, opens a file with its program, or shows where it is.
fn explorer(path: &Path, show: bool, folder: bool) -> bool {
    // A path holds no quote. Explorer does not read its line as other programs do.
    let select = if show { "/select," } else { "" };
    let mut path = path.as_os_str().to_string_lossy().into_owned();
    // With the separator `tool` can never be completed to a sibling `tool.exe`.
    if folder && !path.ends_with('\\') {
        path.push('\\');
    }
    let line = format!("{select}\"{path}\"");
    std::process::Command::new("explorer.exe").raw_arg(line).spawn().is_ok()
}

impl App {
    /// An empty one at a free place near `at`, ready to be written.
    pub(in crate::app) fn create_link(&mut self, at: Point) {
        let Some(empty) = Text::new("") else { return };
        let link = Link::Web { title: empty.clone(), url: empty };
        let id = self.place_new(Content::Link(link), NEW, at);
        self.begin_edit(&id);
    }

    pub(in crate::app) fn pick_file_reference(&mut self, at: Point) {
        self.pick_reference(None, false, at);
    }

    pub(in crate::app) fn pick_folder_reference(&mut self, at: Point) {
        self.pick_reference(None, true, at);
    }

    /// Asks for a file or a folder: for the object `id`, or for a new one near `at`.
    fn pick_reference(&mut self, id: Option<String>, folder: bool, at: Point) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let dialog = rfd::FileDialog::new();
            if let Some(path) = if folder { dialog.pick_folder() } else { dialog.pick_file() } {
                let _ = tx.send(Msg::Reference(id, path, at));
                ctx.request_repaint();
            }
        });
    }

    /// What the dialog of files has answered.
    pub(in crate::app) fn reference_picked(&mut self, id: Option<String>, path: PathBuf, at: Point) {
        if let Some(id) = id {
            self.point_reference(&id, path);
            return;
        }
        let id = self.place_new(Content::Link(Link::File { path }), NEW, at);
        self.select_only(&id);
        self.reveal(&id);
    }

    /// Gives a reference another place.
    #[doc(hidden)]
    pub fn point_reference(&mut self, id: &str, path: PathBuf) {
        let file = |c: &Content| matches!(c, Content::Link(Link::File { .. }));
        if self.doc.current().object(id).is_some_and(|o| file(&o.content)) {
            self.set_contents(vec![(id.to_owned(), Content::Link(Link::File { path }))]);
        }
    }

    /// Opens a path, or shows it in its folder, once a thread has seen what is there.
    fn open_reference(&mut self, path: PathBuf, show: bool) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let found = look(&path);
            let _ = tx.send(Msg::Found(path, found, show));
            ctx.request_repaint();
        });
    }

    pub(in crate::app) fn reference_found(&mut self, path: PathBuf, found: Found, show: bool) {
        let (what, show) = match found {
            Found::Missing => return self.error(NOT_FOUND),
            Found::Folder if !show => ("folder", false),
            Found::File if !show && is_document(&path) => ("open", false),
            _ => ("show", true),
        };
        if let Some(opened) = &mut self.test_links {
            opened.push(format!("{what} {}", path.display()));
        } else if !explorer(&path, show, what == "folder") {
            self.error("Explorer could not be started");
        }
    }

    pub(super) fn link_card_pointed(&mut self, ui: &mut Ui, o: &Object, r: Rect, zoom: f32) {
        let Content::Link(link) = &o.content else { return };
        if !full(r, zoom) {
            return;
        }
        match link {
            Link::Web { url, .. } => {
                if corner(ui, self, r, 0, Button::icon(Icon::Arrow, "Open link")) {
                    self.open_web(&address(url.as_str()));
                }
            }
            Link::File { path } => {
                // There is nothing to open at a place that is gone: its buttons choose another one.
                if is_checked(path) && found(ui.ctx(), path) == Some(Found::Missing) {
                    if corner(ui, self, r, 0, Button::icon(Icon::Folder, "Choose another folder")) {
                        self.pick_reference(Some(o.id.clone()), true, Point::default());
                    }
                    if corner(ui, self, r, 1, Button::icon(Icon::Search, "Choose another file")) {
                        self.pick_reference(Some(o.id.clone()), false, Point::default());
                    }
                    return;
                }
                if corner(ui, self, r, 0, Button::icon(Icon::Folder, "Show in folder")) {
                    self.open_reference(path.clone(), true);
                }
                if corner(ui, self, r, 1, Button::icon(Icon::Arrow, "Open")) {
                    self.open_reference(path.clone(), false);
                }
            }
        }
    }

    pub(in crate::app) fn link_menu(&mut self, ui: &mut Ui, id: &str) {
        let Some(Content::Link(link)) = self.doc.current().object(id).map(|o| o.content.clone()) else {
            return;
        };
        match link {
            Link::Web { url, .. } => {
                if Entry::new("Open link").show(ui).clicked() {
                    self.open_web(&address(url.as_str()));
                }
            }
            Link::File { path } => {
                if Entry::new("Open").show(ui).clicked() {
                    self.open_reference(path.clone(), false);
                }
                if Entry::new("Show in folder").show(ui).clicked() {
                    self.open_reference(path.clone(), true);
                }
                if Entry::new("Copy path").show(ui).clicked() {
                    self.set_clipboard(path.display().to_string());
                }
                if Entry::new("Choose another file…").show(ui).clicked() {
                    self.pick_reference(Some(id.to_owned()), false, Point::default());
                }
                if Entry::new("Choose another folder…").show(ui).clicked() {
                    self.pick_reference(Some(id.to_owned()), true, Point::default());
                }
            }
        }
    }
}
