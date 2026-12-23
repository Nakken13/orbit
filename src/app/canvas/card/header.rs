//! Header of a terminal frame and its buttons.

use eframe::egui::{self, Painter, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};

use crate::app::canvas::Menu;
use crate::app::canvas::input::Hit;
use crate::app::status::Status;
use crate::app::widgets::{quantize, status_pill, text};
use crate::app::{App, HEADER};
use crate::icons::{self, Icon};
use crate::model::Session;
use crate::theme;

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
        let radius = (9.0 * self.zoom()).clamp(3.0, 10.0) as u8;
        let corners = egui::CornerRadius { nw: radius, ne: radius, sw: 0, se: 0 };
        p.rect_filled(header, corners, if active { theme::RAISED } else { theme::HEADER });
        p.hline(header.x_range(), header.bottom(), Stroke::new(1.0, theme::BORDER));
        let p = p.with_clip_rect(header.intersect(p.clip_rect()));
        let y = header.center().y;
        let mut right = header.right() - 10.0 * scale;
        if hovered {
            let size = 22.0 * scale;
            for (icon, tip) in [(Icon::Close, "Close terminal"), (Icon::More, "More actions")] {
                let b = Rect::from_center_size(pos2(right - size / 2.0 + 4.0, y), Vec2::splat(size));
                let resp = self.frame_button(ui, b, &s.id, tip);
                let tint = if resp.hovered() { theme::TEXT } else { theme::SECONDARY };
                if resp.hovered() {
                    p.rect_filled(b, 5.0, theme::HOVER);
                }
                icons::draw(&p, icon, b.shrink(4.0 * scale), tint);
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
            right -= 4.0;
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
        right -= used + 12.0;
        if shared {
            let b = Rect::from_center_size(pos2(right - 7.0, y), Vec2::splat(14.0 * scale));
            icons::draw(&p, Icon::Layers, b, theme::WAITING);
            ui.interact(b, ui.scope_id().with(("shared", &s.id)), Sense::hover()).on_hover_text(
                "Another agent is working in the same Git working tree. Their edits can collide.",
            );
            right -= 24.0;
        }
        let mut x = header.left() + 10.0 * scale;
        let icon = if s.kind.is_claude() { Icon::Claude } else { Icon::Shell };
        icons::draw(
            &p,
            icon,
            Rect::from_center_size(pos2(x + 7.0 * scale, y), Vec2::splat(14.0 * scale)),
            theme::SECONDARY,
        );
        x += 21.0 * scale;
        let size = quantize(13.0 * scale);
        x += text(&p, pos2(x, y), &s.name, theme::semibold(size), theme::TEXT, right - x) + 8.0;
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
            text(&p, pos2(x, y), &detail, theme::ui_font(quantize(12.0 * scale)), theme::MUTED, right - x);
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
