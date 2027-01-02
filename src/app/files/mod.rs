//! Panel with the tree of a session's folder. It reads and watches only what is open, and only while it
//! shows.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use eframe::egui::{
    self, Align2, Context, Key, Modifiers, Rect, Response, ScrollArea, Sense, Ui, pos2, vec2,
};

use super::App;
use super::chrome::floating;
use super::controls::{Blank, Entry as Item, Field, checkbox, context_menu, icon_button, row};
use super::keyboard::PanelKeys;
use super::widgets::{hint, measure, panel, sign, text};
use crate::files::{Folder, Listing, Reader};
use crate::git::query::Kind as Change;
use crate::git::watch::{Answer, Queries, Query, Reading, View};
use crate::icons::Icon;
use crate::platform::shell;
use crate::theme::{self, bar, border, icon, size, space};
use typed::typed;

mod typed;

pub(super) const WIDTH: f32 = 320.0;
const ROW: f32 = 24.0;
/// Shift of one level.
const STEP: f32 = 14.0;

/// What the lines were built from: the version of the listings, Git's answer, the filter and whether
/// ignored files show.
#[derive(Clone)]
struct Source {
    version: u64,
    git: Option<Arc<Reading>>,
    filter: String,
    ignored: bool,
}

impl Source {
    fn same(&self, other: &Self) -> bool {
        let git = match (&self.git, &other.git) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        git && self.version == other.version && self.filter == other.filter && self.ignored == other.ignored
    }
}

/// One line of the list.
struct Line {
    /// Relative to the root. Empty for a line that only says something.
    path: PathBuf,
    words: String,
    level: usize,
    dir: bool,
    link: bool,
    ignored: bool,
    changed: bool,
    /// A remark, not a file.
    remark: bool,
}

pub(super) struct Tree {
    session: String,
    root: PathBuf,
    reader: Reader,
    /// Asks Git for what changed, once the folder is known to be in a repository.
    git: Option<(Queries, View)>,
    pub(super) keys: PanelKeys,
    /// The line whose menu was opened: the list may move under the menu.
    menu: Option<PathBuf>,
    /// Folders the user opened.
    open: BTreeSet<PathBuf>,
    /// The last listing of every folder read since the panel opened, for the filter.
    seen: HashMap<PathBuf, Listing>,
    filter: String,
    ignored: bool,
    selected: Option<PathBuf>,
    lines: Vec<Line>,
    built: Option<Source>,
}

impl Tree {
    /// Changed files, and the folders that hold one, relative to the root.
    fn changed(&self, reading: Option<&Reading>) -> HashSet<PathBuf> {
        let mut all = HashSet::new();
        let Some(Ok(Answer::Changes(changes))) = reading.map(|r| &r.result) else { return all };
        let Some(top) = self.reader.repository() else { return all };
        for file in changes.files.iter().filter(|f| f.kind != Change::Deleted) {
            let path: PathBuf = top.join(file.path.trim_end_matches('/')).components().collect();
            let Ok(relative) = path.strip_prefix(&self.root) else { continue };
            all.extend(relative.ancestors().filter(|a| !a.as_os_str().is_empty()).map(Path::to_owned));
        }
        all
    }

    /// Rebuilds the lines when something that they show changed.
    fn build(&mut self) {
        let now = Source {
            version: self.reader.version(),
            git: self.git.as_ref().and_then(|(_, view)| view.latest()),
            filter: self.filter.clone(),
            ignored: self.ignored,
        };
        if self.built.as_ref().is_some_and(|built| built.same(&now)) {
            return;
        }
        // Git only hears of its own folder: what changed in the working tree is asked for again here.
        if self.built.as_ref().is_some_and(|built| built.version != now.version)
            && let Some((_, view)) = &self.git
        {
            view.refresh();
        }
        self.seen.extend(self.reader.listings());
        let changed = self.changed(now.git.as_deref());
        let mut lines = Vec::new();
        if self.filter.is_empty() {
            self.level(Path::new(""), 0, &changed, &mut lines);
        } else {
            self.matching(&changed, &mut lines);
        }
        self.lines = lines;
        self.built = Some(now);
    }

    fn level(&self, folder: &Path, level: usize, changed: &HashSet<PathBuf>, lines: &mut Vec<Line>) {
        let remark = |words: String| Line {
            path: PathBuf::new(),
            words,
            level,
            dir: false,
            link: false,
            ignored: false,
            changed: false,
            remark: true,
        };
        let listing = match self.seen.get(folder) {
            None => return lines.push(remark("Reading…".into())),
            Some(Err(why)) => return lines.push(remark(why.clone())),
            Some(Ok(listing)) => listing,
        };
        for e in listing.entries.iter().filter(|e| self.ignored || !e.ignored) {
            let path = folder.join(&e.name);
            let open = e.dir && !e.link && self.open.contains(&path);
            lines.push(Line {
                changed: changed.contains(&path),
                words: e.name.clone(),
                level,
                dir: e.dir,
                link: e.link,
                ignored: e.ignored,
                remark: false,
                path: path.clone(),
            });
            if open {
                self.level(&path, level + 1, changed, lines);
            }
        }
        if listing.more > 0 {
            lines.push(remark(format!("{} more not shown", listing.more)));
        }
    }

    /// Every name with the filter's text, in the folders read so far, with the way to it.
    fn matching(&self, changed: &HashSet<PathBuf>, lines: &mut Vec<Line>) {
        let wanted = self.filter.to_lowercase();
        let mut folders: Vec<(&PathBuf, &Arc<Folder>)> =
            self.seen.iter().filter_map(|(path, l)| Some((path, l.as_ref().ok()?))).collect();
        folders.sort_by(|a, b| a.0.cmp(b.0));
        for (folder, listing) in folders {
            let shown = listing.entries.iter().filter(|e| self.ignored || !e.ignored);
            for e in shown.filter(|e| e.name.to_lowercase().contains(&wanted)) {
                let path = folder.join(&e.name);
                lines.push(Line {
                    changed: changed.contains(&path),
                    words: path.display().to_string(),
                    level: 0,
                    dir: e.dir,
                    link: e.link,
                    ignored: e.ignored,
                    remark: false,
                    path,
                });
            }
        }
    }

    /// Opens a folder or closes it, with everything opened below it.
    fn toggle(&mut self, path: &Path) {
        if self.open.contains(path) {
            self.open.retain(|p| !p.starts_with(path));
        } else {
            self.open.insert(path.to_owned());
        }
        self.built = None;
    }

    fn line(&self, ui: &mut Ui, i: usize) -> Response {
        let line = &self.lines[i];
        let on = !line.remark && self.selected.as_ref() == Some(&line.path);
        let said = || {
            let mut words = line.words.clone();
            if line.dir {
                words.push_str(if self.open.contains(&line.path) { ", open folder" } else { ", folder" });
            }
            if line.changed {
                words.push_str(", changed");
            }
            words
        };
        let r = row(ui, ROW, on, said, None);
        if !ui.is_rect_visible(r.rect) {
            return r;
        }
        let p = ui.painter();
        let y = r.rect.center().y;
        let mut left = r.rect.left() + space::S + line.level as f32 * STEP;
        let mut right = r.rect.right() - space::S;
        let font = theme::ui_font(size::SMALL);
        if line.dir && !line.link && self.filter.is_empty() {
            let open = self.open.contains(&line.path);
            let arrow = if open { Icon::ChevronDown } else { Icon::ChevronRight };
            sign(p, pos2(left, y), arrow, theme::SECONDARY);
        }
        left += icon::TEXT + space::XS;
        if line.dir {
            sign(p, pos2(left, y), Icon::Folder, theme::SECONDARY);
            left += icon::TEXT + space::XS;
        }
        let tag = if line.link { Some("link") } else { line.changed.then_some("changed") };
        if let Some(tag) = tag {
            let width = measure(p, tag, font.clone());
            right -= width;
            let ink = if line.changed { theme::TEXT } else { theme::MUTED };
            text(p, pos2(right, y), tag, font.clone(), ink, width + 1.0);
            right -= space::S;
        }
        let ink = if line.remark || line.ignored { theme::MUTED } else { theme::TEXT };
        text(p, pos2(left, y), &line.words, font, ink, right - left);
        r
    }
}

/// What the user chose in the menu of a line.
enum Chosen {
    Copy,
    Show,
    Code,
    Insert,
}

/// Selects the file in a new Explorer window. Nothing is opened or started by it.
fn show_in_folder(path: &Path) -> bool {
    let Some(windows) = std::env::var_os("SystemRoot") else { return false };
    // A Windows file name has no quote, so the path stays one argument.
    Command::new(Path::new(&windows).join("explorer.exe"))
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn()
        .is_ok()
}

fn open_in_vscode(path: &Path) -> bool {
    let Some(exe) = shell::vscode() else { return false };
    let quiet = Stdio::null;
    Command::new(exe).arg(path).stdin(quiet()).stdout(quiet()).stderr(quiet()).spawn().is_ok()
}

impl App {
    /// Shows the tree of this session's folder, in place of the one shown before.
    pub fn open_files(&mut self, id: &str) {
        let Some(root) = self.doc.current().session(id).and_then(|s| s.cwd.clone()) else { return };
        let reader = match Reader::new(root.clone(), self.waker.clone()) {
            Ok(reader) => reader,
            Err(e) => return self.error(format!("The files cannot be shown: {e}")),
        };
        reader.open([PathBuf::new()]);
        self.files = Some(Box::new(Tree {
            session: id.to_owned(),
            root,
            reader,
            git: None,
            keys: PanelKeys::default(),
            menu: None,
            open: BTreeSet::new(),
            seen: HashMap::new(),
            filter: String::new(),
            ignored: false,
            selected: None,
            lines: Vec::new(),
            built: None,
        }));
        self.ctx.request_repaint();
    }

    /// Ends the reading and the watching.
    pub fn close_files(&mut self) {
        let keys = self.files.take().map(|t| t.keys).unwrap_or_default();
        self.give_back(keys);
        self.ctx.request_repaint();
    }

    /// How many folders the file tree watches now, if it shows.
    pub fn watched_folders(&self) -> Option<Arc<AtomicUsize>> {
        self.files.as_ref().map(|t| t.reader.watched())
    }

    pub(super) fn files_panel(&mut self, ctx: &Context) {
        let Some(mut tree) = self.files.take() else { return };
        if tree.git.is_none()
            && let Some(top) = tree.reader.repository()
            && let Ok(queries) = Queries::new(self.waker.clone())
        {
            let view = queries.view(Query::Changes(top));
            tree.git = Some((queries, view));
        }
        // Taken, so that it does not close the find bar as well.
        let mine = tree.keys.holds && self.dialog.is_none() && !egui::Popup::is_any_open(ctx);
        let escaped = mine && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if self.doc.current().session(&tree.session).is_none() {
            return;
        }
        let window = ctx.content_rect();
        let top = bar::EDGE + bar::HEIGHT + space::M;
        let offset = vec2(bar::EDGE, top);
        let height = window.height() - 2.0 * top - space::S;
        let mut close = false;
        let mut chosen = None;
        if escaped {
            if tree.filter.is_empty() {
                close = true;
            } else {
                tree.filter.clear();
            }
        }
        let shown = floating("files", Align2::LEFT_TOP, offset).show(ctx, |ui| {
            panel(ui.ctx()).inner_margin(space::S).show(ui, |ui| {
                ui.set_width(WIDTH - 2.0 * (space::S + border::NORMAL));
                ui.set_height(height);
                close |= files_title(ui, &tree.root);
                Field::new(&mut tree.filter).hint("Filter names read so far").show(ui);
                checkbox(ui, &mut tree.ignored, "Show ignored files", None);
                tree.build();
                if tree.lines.is_empty() {
                    let words =
                        if tree.filter.is_empty() { "This folder is empty" } else { "No name matches" };
                    Blank::empty(words).show(ui);
                    return;
                }
                let mut clicked = None;
                ui.spacing_mut().item_spacing.y = 0.0;
                // Only the rows in sight are drawn.
                let area = ScrollArea::vertical().id_salt("files").auto_shrink(false);
                area.show_rows(ui, ROW, tree.lines.len(), |ui, rows| {
                    for i in rows {
                        let r = tree.line(ui, i);
                        if tree.lines[i].remark {
                            continue;
                        }
                        if r.clicked() {
                            clicked = Some(i);
                        }
                        if r.secondary_clicked() {
                            tree.menu = Some(tree.lines[i].path.clone());
                        }
                        context_menu(&r, |ui| {
                            let Some(path) = &tree.menu else { return };
                            let full = tree.root.join(path);
                            let running = self.live.get(&tree.session).is_some_and(|l| l.running());
                            let kind = self.doc.current().session(&tree.session).map(|s| &s.kind);
                            let words = kind.and_then(|kind| typed(kind, &full));
                            let refused = if !running {
                                Some("The program of this session is not running")
                            } else {
                                words
                                    .is_none()
                                    .then_some("This name could run a command here. Copy it instead")
                            };
                            let mut item = |ui: &mut Ui, label, blocked, what| {
                                if Item::new(label).blocked(blocked).show(ui).clicked() {
                                    chosen = Some((what, full.clone(), words.clone()));
                                }
                            };
                            item(ui, "Insert path in terminal", refused, Chosen::Insert);
                            item(ui, "Copy path", None, Chosen::Copy);
                            item(ui, "Show in folder", None, Chosen::Show);
                            item(ui, "Open in VS Code", None, Chosen::Code);
                        });
                    }
                });
                if let Some(i) = clicked {
                    let line = &tree.lines[i];
                    let (path, folder) = (line.path.clone(), line.dir && !line.link);
                    tree.selected = Some(path.clone());
                    if folder && tree.filter.is_empty() {
                        tree.toggle(&path);
                        ui.ctx().request_repaint();
                    }
                }
            });
        });
        self.follow_panel(ctx, &shown.response, &mut tree.keys);
        match chosen {
            Some((Chosen::Copy, path, _)) => self.set_clipboard(path.display().to_string()),
            Some((Chosen::Show, path, _)) => {
                if !show_in_folder(&path) {
                    self.error("Explorer could not be started");
                }
            }
            Some((Chosen::Code, path, _)) => {
                if !open_in_vscode(&path) {
                    self.error("VS Code was not found");
                }
            }
            Some((Chosen::Insert, _, Some(words))) => {
                self.insert(&tree.session.clone(), &words, "From the file tree");
            }
            Some((Chosen::Insert, _, None)) => {}
            None => {}
        }
        if close {
            self.give_back(tree.keys);
            ctx.request_repaint();
        } else {
            // The folders in view: those opened under folders that are all open.
            tree.reader.open(std::iter::once(PathBuf::new()).chain(tree.open.iter().cloned()));
            self.files = Some(tree);
        }
    }
}

/// Name of the folder and the button that closes. Returns whether it was pressed.
fn files_title(ui: &mut Ui, root: &Path) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), icon::HIT), Sense::hover());
    let y = rect.center().y;
    let left = rect.left() + space::S;
    let name = root.file_name().map_or_else(|| root.display().to_string(), |n| n.to_string_lossy().into());
    sign(ui.painter(), pos2(left, y), Icon::Folder, theme::SECONDARY);
    let after = left + icon::TEXT + space::XS;
    let room = rect.right() - icon::HIT - space::S - after;
    text(ui.painter(), pos2(after, y), &name, theme::semibold(size::BODY), theme::TEXT, room);
    let at = Rect::from_min_size(pos2(rect.right() - icon::HIT, rect.top()), vec2(icon::HIT, icon::HIT));
    let mut closed = false;
    ui.scope_builder(eframe::egui::UiBuilder::new().max_rect(at), |ui| {
        closed = icon_button(ui, Icon::Close, "Close the file tree").clicked();
    });
    hint(ui, root.display().to_string());
    closed
}
