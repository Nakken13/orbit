//! What a template holds, drawn the same way before it is opened and before it is added.

use std::path::PathBuf;

use eframe::egui::{Label, RichText, Role, Sense, StrokeKind, Ui, WidgetInfo, vec2};

use super::super::entry::{Type, risks};
use crate::app::widgets::{line, note};
use crate::geometry::{Camera, Rect, bounds};
use crate::launch;
use crate::model::{Session, Template};
use crate::theme::{self, border, radius, size, space};

/// Of a text to insert, before the user asks for all of it.
const LINES: usize = 3;
const CHARS: usize = 300;

fn is_long(text: &str) -> bool {
    text.lines().count() > LINES || text.chars().count() > CHARS
}

/// Where a terminal starts.
pub(super) fn place(dir: Option<&PathBuf>) -> String {
    match dir {
        None => "No folder".into(),
        Some(d) if d.as_os_str().is_empty() => "Base folder".into(),
        Some(d) if d.is_relative() => format!("Folder {} in the base folder", d.display()),
        Some(d) => d.display().to_string(),
    }
}

pub(super) fn warnings(s: &Session) -> Vec<&'static str> {
    risks(&s.kind, &s.args)
}

/// Every row is a widget of its own: a command can be higher than the list.
pub(super) fn terminal(ui: &mut Ui, s: &Session, folder: &str, whole: bool) {
    let kind = match Type::of(&s.kind) {
        Type::Other => "Program",
        _ => s.kind.label(),
    };
    let role = s.role.as_deref().filter(|r| *r != s.name);
    let about: Vec<&str> = [Some(kind), role].into_iter().flatten().collect();
    ui.add_space(space::S);
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S;
        // A row that is wider than the list would take the end of the command out of view.
        let most = ui.available_width() * 0.6;
        ui.scope(|ui| {
            ui.set_max_width(most);
            let name = RichText::new(&s.name).font(theme::semibold(size::BODY)).color(theme::TEXT);
            ui.add(Label::new(name).truncate());
        });
        let about = RichText::new(about.join(" · ")).font(theme::ui_font(size::SMALL));
        ui.add(Label::new(about.color(theme::SECONDARY)).truncate());
    });
    note(ui, folder, theme::SECONDARY);
    if let Some(command) = launch::shown_command(s) {
        let words = RichText::new(command).monospace().size(size::SMALL.points()).color(theme::TEXT);
        ui.add(Label::new(words).wrap());
    }
    for words in warnings(s) {
        note(ui, words, theme::WAITING);
    }
    for (what, text) in [("Instructions", &s.instructions), ("Prompt", &s.prompt)] {
        let Some(text) = text else { continue };
        let shown = if whole || !is_long(text) {
            text.clone()
        } else {
            let start: String = text.lines().take(LINES).collect::<Vec<_>>().join("\n");
            format!("{} …", start.chars().take(CHARS).collect::<String>())
        };
        note(ui, format!("{what}: {shown}"), theme::MUTED);
    }
}

/// Whether some text is longer than what [`terminal`] shows at first.
pub(super) fn has_long_texts(t: &Template) -> bool {
    let texts = t.sessions.iter().flat_map(|s| [&s.instructions, &s.prompt]).flatten();
    texts.into_iter().any(|t| is_long(t))
}

/// Where everything lies, without names.
pub(super) fn places(ui: &mut Ui, t: &Template, height: f32) {
    let (view, r) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(Role::Image, true, "Positions of the terminals and objects"));
    let p = ui.painter().with_clip_rect(view.intersect(ui.clip_rect()));
    p.rect_filled(view, radius::CONTROL, theme::CANVAS);
    let groups = t.groups.iter().map(|g| g.rect);
    let all = groups.chain(t.sessions.iter().map(|s| s.rect)).chain(t.objects.iter().map(|o| o.rect));
    if let Some(around) = bounds(all) {
        let inside = view.shrink(space::S);
        let room = Rect::new(0.0, 0.0, inside.width().into(), inside.height().into());
        let camera = Camera::fitting_free(around, room);
        let to_view = |r: &Rect| {
            let r = camera.rect_to_screen(*r);
            let at = inside.min + vec2(r.x as f32, r.y as f32);
            eframe::egui::Rect::from_min_size(at, vec2(r.w as f32, r.h as f32))
        };
        let edge = line(ui.ctx(), border::NORMAL, theme::BORDER_HOVER);
        for g in &t.groups {
            p.rect_stroke(to_view(&g.rect), radius::MARK, edge, StrokeKind::Inside);
        }
        for o in &t.objects {
            p.rect_filled(to_view(&o.rect), radius::MARK, theme::HOVER);
        }
        for s in &t.sessions {
            p.rect(to_view(&s.rect), radius::MARK, theme::RAISED, edge, StrokeKind::Inside);
        }
    }
    let edge = line(ui.ctx(), border::NORMAL, theme::BORDER);
    ui.painter().rect_stroke(view, radius::CONTROL, edge, StrokeKind::Inside);
}
