//! Header of a terminal frame and its buttons.

use eframe::egui::{self, Painter, Rect, Sense, Ui, Vec2, pos2, vec2};

use crate::app::canvas::Menu;
use crate::app::canvas::input::Hit;
use crate::app::status::Status;
use crate::app::widgets::{line, status_pill, text};
use crate::app::{App, HEADER};
use crate::icons::{self, Icon};
use crate::model::Session;
use crate::theme::{self, border, icon, radius, size, space};

impl App {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_header(
        &mut self,
        ui: &mut Ui,
        p: &Painter,
        s: &Session,
        r: Rect,
        h: f32,
        status: &Status,
        now: u64,
        hovered: bool,
        active: bool,
        shared: bool,
    ) {
        let scale = (h / HEADER as f32).clamp(0.8, 1.6);
        let header = Rect::from_min_size(r.min, vec2(r.width(), h));
        let corners =
            egui::CornerRadius { sw: 0, se: 0, ..radius::zoomed(radius::PANEL, self.zoom()).into() };
        p.rect_filled(header, corners, if active { theme::RAISED } else { theme::HEADER });
        p.hline(header.x_range(), header.bottom(), line(p.ctx(), border::NORMAL, theme::BORDER));
        let p = p.with_clip_rect(header.intersect(p.clip_rect()));
        let y = header.center().y;
        let mut right = header.right() - space::S * scale;
        if hovered {
            let size = 22.0 * scale;
            for (icon, tip) in [(Icon::Close, "Close terminal"), (Icon::More, "More actions")] {
                let b = Rect::from_center_size(pos2(right - size / 2.0 + space::XS, y), Vec2::splat(size));
                let resp = self.frame_button(ui, b, &s.id, tip);
                let tint = if resp.hovered() { theme::TEXT } else { theme::SECONDARY };
                if resp.hovered() {
                    p.rect_filled(b, radius::CONTROL, theme::HOVER);
                }
                icons::draw(&p, icon, b.shrink(space::XS * scale), tint);
                if resp.clicked() {
                    if icon == Icon::Close {
                        self.request_close(vec![s.id.clone()]);
                    } else {
                        self.canvas.menu = Menu::Session(s.id.clone());
                        self.select_only(&s.id);
                    }
                }
                if icon == Icon::More {
                    egui::Popup::menu(&resp).show(|ui| self.context_menu(ui));
                }
                resp.on_hover_text(tip);
                right -= size + 2.0;
            }
            right -= space::XS;
        }
        let used = status_pill(
            &p,
            pos2(right, y),
            status,
            now,
            scale,
            (header.width() * 0.45).min(right - header.left() - 60.0),
        );
        let pill =
            Rect::from_min_max(pos2(right - used, header.top() + 2.0), pos2(right, header.bottom() - 2.0));
        if used > 0.0 {
            let id = ui.scope_id().with(("status", &s.id));
            ui.interact(pill.intersect(p.clip_rect()), id, Sense::hover()).on_hover_text(status.describe());
        }
        right -= used + space::M;
        if shared {
            let b =
                Rect::from_center_size(pos2(right - icon::TEXT / 2.0, y), Vec2::splat(icon::TEXT * scale));
            icons::draw(&p, Icon::Layers, b, theme::WAITING);
            ui.interact(b, ui.scope_id().with(("shared", &s.id)), Sense::hover()).on_hover_text(
                "Another agent is working in the same Git working tree. Their edits can collide.",
            );
            right -= 24.0;
        }
        let mut x = header.left() + space::S * scale;
        let icon = if s.kind.is_claude() { Icon::Claude } else { Icon::Shell };
        icons::draw(
            &p,
            icon,
            Rect::from_center_size(pos2(x + icon::TEXT / 2.0 * scale, y), Vec2::splat(icon::TEXT * scale)),
            theme::SECONDARY,
        );
        x += (icon::TEXT + space::S) * scale;
        let name = theme::semibold(size::zoomed(size::BODY, scale));
        x += text(&p, pos2(x, y), &s.name, name, theme::TEXT, right - x) + space::S;
        let git = s.cwd.as_ref().and_then(|d| self.git.get(d));
        let mut detail = s.project().filter(|p| *p != s.name).unwrap_or_default();
        if let Some(g) = git {
            if !detail.is_empty() {
                detail.push_str(" · ");
            }
            detail.push_str(&g.branch);
            if g.dirty == Some(true) {
                detail.push_str(" *");
            }
        }
        if right - x > 40.0 {
            let font = theme::ui_font(size::zoomed(size::SMALL, scale));
            text(&p, pos2(x, y), &detail, font, theme::SECONDARY, right - x);
        }
    }

    /// Clickable area inside a frame, inactive while another frame covers it.
    pub(super) fn frame_button(&mut self, ui: &Ui, rect: Rect, session: &str, name: &str) -> egui::Response {
        let covered = !matches!(self.hit(rect.center()), Hit::Header(id) | Hit::Body(id) | Hit::Edge(id, _) if id == session);
        let sense = if covered { Sense::hover() } else { Sense::click() };
        if !covered {
            self.canvas.buttons.push(rect);
        }
        let r = ui.interact(rect, ui.scope_id().with((session, name)), sense);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !covered, name));
        r
    }
}
