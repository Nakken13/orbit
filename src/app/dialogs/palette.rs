//! Command palette.

use eframe::egui::{self, Align2, Context, FocusDirection, Id, Key, Rangef, vec2};

use super::Outcome;
use crate::app::App;
use crate::app::canvas::frames::contents;
use crate::app::controls::{Field, autofocus, refocus, row, scroll, was_enter};
use crate::app::widgets::{elided, hint, panel, text};
use crate::icons::{self, Icon};
use crate::settings::Action;
use crate::theme::{self, icon, radius, size, space};

const ROW: f32 = 32.0;
const GAP: f32 = 1.0;
/// Most rows in view. Fewer when the window is low, but always whole ones.
const ROWS: f32 = 12.0;
/// Between the top of the window and the palette.
const TOP: f32 = 90.0;

pub struct Palette {
    pub(super) query: String,
    pub(super) cursor: usize,
    pub(super) sessions_only: bool,
}

impl App {
    pub(super) fn palette(&mut self, ctx: &Context, p: &mut Palette) -> Outcome {
        enum Go {
            Session(String),
            Action(Action),
            Workspace(usize),
            Group(usize, String),
            Template(usize),
        }
        struct Item {
            icon: Icon,
            color: egui::Color32,
            label: String,
            detail: String,
            go: Go,
        }
        let mut items: Vec<Item> = Vec::new();
        for (i, w) in self.doc.workspaces.iter().enumerate() {
            for s in &w.sessions {
                let st = self.status(s);
                let branch = s.cwd.as_ref().and_then(|d| self.git.get(d)).map(|g| g.branch);
                let place: Vec<String> =
                    [s.project(), branch, (i != self.doc.active).then(|| w.name.clone()), Some(st.words())]
                        .into_iter()
                        .flatten()
                        .collect();
                items.push(Item {
                    icon: st.kind.icon(),
                    color: st.color(),
                    label: s.name.clone(),
                    detail: place.join(" · "),
                    go: Go::Session(s.id.clone()),
                });
            }
        }
        if !p.sessions_only {
            for a in Action::ALL.iter().filter(|a| !matches!(a, Action::Palette)) {
                items.push(Item {
                    icon: Icon::ChevronRight,
                    color: theme::SECONDARY,
                    label: self.label(*a).into(),
                    detail: self.settings.shortcut(*a).map(|s| s.to_string()).unwrap_or_default(),
                    go: Go::Action(*a),
                });
            }
            for (i, w) in self.doc.workspaces.iter().enumerate().filter(|(i, _)| *i != self.doc.active) {
                items.push(Item {
                    icon: Icon::Orbit,
                    color: theme::SECONDARY,
                    label: format!("Go to {}", w.name),
                    detail: "Workspace".into(),
                    go: Go::Workspace(i),
                });
            }
            for (i, w) in self.doc.workspaces.iter().enumerate() {
                let place = if i == self.doc.active { String::new() } else { format!(" · {}", w.name) };
                items.extend(w.groups.iter().map(|g| Item {
                    icon: Icon::Group,
                    color: theme::SECONDARY,
                    label: format!("Go to {}", g.name),
                    detail: format!("Group · {}{place}", contents(w, g)),
                    go: Go::Group(i, g.id.clone()),
                }));
            }
            for (i, t) in self.doc.templates.iter().enumerate() {
                items.push(Item {
                    icon: Icon::Grid,
                    color: theme::SECONDARY,
                    label: format!("Open {}", t.name),
                    detail: "Template".into(),
                    go: Go::Template(i),
                });
            }
        }
        let mut ranked: Vec<(i32, usize)> = items
            .iter()
            .enumerate()
            .filter_map(|(i, it)| {
                Some((
                    score(&p.query, &it.label).or_else(|| score(&p.query, &it.detail).map(|s| s + 100))?,
                    i,
                ))
            })
            .collect();
        ranked.sort();
        let (up, down, enter) = ctx.input_mut(|i| {
            let enter = was_enter(i);
            i.consume_key(egui::Modifiers::NONE, Key::Enter);
            (
                i.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                enter,
            )
        });
        if !ranked.is_empty() {
            p.cursor = p.cursor.min(ranked.len() - 1);
            if down {
                p.cursor = (p.cursor + 1) % ranked.len();
            }
            if up {
                p.cursor = (p.cursor + ranked.len() - 1) % ranked.len();
            }
            if up || down {
                refocus(ctx);
                // egui has already read the arrow, and would go to another row after this frame.
                ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
            }
        }
        let mut chosen = enter.then(|| ranked.get(p.cursor).map(|r| r.1)).flatten();
        let r = egui::Modal::new(Id::unique("palette"))
            .area(egui::Modal::default_area(Id::unique("palette")).anchor(Align2::CENTER_TOP, vec2(0.0, TOP)))
            .backdrop_color(egui::Color32::from_black_alpha(90))
            .frame(panel(ctx).inner_margin(space::S).corner_radius(radius::DIALOG))
            .show(ctx, |ui| {
                ui.set_width(520.0);
                let words = if p.sessions_only { "Search sessions" } else { "Search sessions and commands" };
                if autofocus(ui, Field::new(&mut p.query).hint(words)).changed() {
                    p.cursor = 0;
                }
                let room = ui.ctx().content_rect().bottom() - ui.cursor().top() - space::XL;
                let rows = ((room + GAP) / (ROW + GAP)).floor().clamp(1.0, ROWS);
                let height = rows * (ROW + GAP) - GAP;
                scroll(ui, "palette", Rangef::new(0.0, height), |ui| {
                    ui.spacing_mut().item_spacing.y = GAP;
                    if ranked.is_empty() {
                        ui.add_space(space::S);
                        ui.vertical_centered(|ui| hint(ui, "Nothing matches"));
                    }
                    for (n, (_, i)) in ranked.iter().enumerate() {
                        let it = &items[*i];
                        let r = row(ui, ROW, n == p.cursor, || it.label.clone(), None);
                        if n == p.cursor && (up || down) {
                            r.scroll_to_me(None);
                        }
                        // Enter opens the row that Tab reached.
                        if r.gained_focus() {
                            p.cursor = n;
                        }
                        if r.clicked() {
                            chosen = Some(*i);
                        }
                        let rect = r.rect;
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
                        let c = rect.left_center();
                        icons::draw(
                            ui.painter(),
                            it.icon,
                            egui::Rect::from_center_size(
                                c + vec2(space::L, 0.0),
                                egui::Vec2::splat(icon::BAR),
                            ),
                            it.color,
                        );
                        let used = text(
                            ui.painter(),
                            c + vec2(space::L + icon::BAR / 2.0 + space::M, 0.0),
                            &it.label,
                            theme::ui_font(size::BODY),
                            theme::TEXT,
                            280.0,
                        );
                        let g = elided(
                            ui.painter(),
                            &it.detail,
                            theme::ui_font(size::SMALL),
                            theme::SECONDARY,
                            rect.width() - used - 60.0,
                        );
                        let at = rect.right_center() - vec2(space::M + g.size().x, g.size().y / 2.0);
                        ui.painter().galley(at, g, theme::SECONDARY);
                    }
                });
            });
        let dismissed = r.should_close();
        if let Some(i) = chosen {
            match &items[i].go {
                Go::Session(id) => self.focus_session(id),
                Go::Action(a) => self.actions.push(*a),
                Go::Workspace(i) => self.switch_workspace(*i),
                Go::Group(i, id) => {
                    self.switch_workspace(*i);
                    self.select_group(id);
                    self.fit_group(id);
                }
                Go::Template(i) => self.open_template(*i),
            }
            return Outcome::Close;
        }
        if dismissed { Outcome::Close } else { Outcome::Keep }
    }
}

/// Fuzzy rank, lower is better: prefix, word start, substring, then scattered letters.
fn score(query: &str, text: &str) -> Option<i32> {
    let (q, t) = (query.trim().to_lowercase(), text.to_lowercase());
    if q.is_empty() || t.starts_with(&q) {
        return Some(0);
    }
    if let Some(i) = t.find(&q) {
        return Some(if t[..i].ends_with([' ', '-', '_', '/']) { 5 } else { 10 });
    }
    let mut rest = t.chars();
    let mut gaps = 0;
    for c in q.chars().filter(|c| !c.is_whitespace()) {
        gaps += rest.position(|x| x == c)? as i32;
    }
    Some(20 + gaps)
}

#[cfg(test)]
mod tests {
    use super::score;

    #[test]
    fn palette_ranking() {
        let rank = |q, t| score(q, t).unwrap_or(i32::MAX);
        assert!(rank("fit", "Fit all") < rank("fit", "Outfit"));
        assert!(rank("all", "Fit all") < rank("all", "Install"));
        assert!(rank("nt", "New terminal") < i32::MAX);
        assert_eq!(score("xyz", "New terminal"), None);
        assert_eq!(score("lanimret", "terminal"), None);
    }
}
