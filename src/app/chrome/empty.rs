//! Empty workspace: what was found of Claude Code, three ways to start, and the first gestures.

use eframe::egui::{Align2, Color32, Context, RichText, Sense, Ui, Vec2, vec2};

use super::{compact, drawn, floating};
use crate::app::controls::Button;
use crate::app::dialogs::{Dialog, Tab};
use crate::app::widgets::{hint, panel, text};
use crate::app::{App, CLAUDE_MISSING, CliState};
use crate::claude::hooks::MIN_INTEGRATED;
use crate::icons::{self, Icon};
use crate::settings::Action;
use crate::theme::{self, size, space};

const WIDTH: f32 = 440.0;
const GESTURES: [(&str, &str); 3] = [
    ("Move around", "Wheel or middle-button drag"),
    ("Zoom at the pointer", "Ctrl+wheel"),
    ("Move a terminal", "Drag its header"),
];
/// Of one gesture, and where its second column starts.
const GESTURE: Vec2 = vec2(330.0, 18.0);
const KEYS: f32 = 150.0;

/// Never saved: the first start is the one that finds no saved workspaces, and it leaves some.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Gestures {
    /// Part of the first screen, until something is on the canvas.
    First,
    /// The user wants to see them again.
    Asked,
    Hidden,
}

/// What to do about Claude Code.
enum Remedy {
    Locate,
    Check,
}

impl App {
    /// The empty workspace, or only the gestures over the canvas.
    pub(super) fn start_screen(&mut self, ctx: &Context) {
        let empty = self.doc.current().is_empty();
        if !empty && self.gestures == Gestures::First {
            self.gestures = Gestures::Hidden;
        }
        if self.dialog.is_some() {
            return;
        }
        if empty {
            self.empty_state(ctx);
        } else if self.gestures == Gestures::Asked {
            floating("gestures", Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
                panel(ctx).inner_margin(space::L).show(ui, |ui| {
                    ui.set_width(GESTURE.x);
                    ui.vertical_centered(|ui| self.gesture_list(ui));
                });
            });
        }
    }

    fn empty_state(&mut self, ctx: &Context) {
        let last = drawn(ctx, "empty");
        let first = self.gestures == Gestures::First;
        let shown = floating("empty", Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.set_width(WIDTH);
                if !compact(ctx) {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                    icons::draw(ui.painter(), Icon::Orbit, r, theme::SECONDARY);
                    ui.add_space(space::S);
                }
                let title = if first { "Open your first terminal" } else { "Open a terminal" };
                ui.label(RichText::new(title).font(theme::semibold(size::TITLE)).color(theme::TEXT));
                if first {
                    ui.label(RichText::new("Place Claude Code sessions and shells side by side, then zoom out to see which ones need you.").color(theme::SECONDARY));
                }
                ui.add_space(space::XS);
                self.starts(ui);
                ui.add_space(space::XS);
                self.claude_found(ui);
                if self.gestures != Gestures::Hidden {
                    ui.add_space(space::S);
                    self.gesture_list(ui);
                }
            });
        });
        // Its place comes from its size in the last frame.
        if last.is_none_or(|r| (r.size() - shown.response.rect.size()).length() > 0.5) {
            ctx.request_repaint();
        }
    }

    fn starts(&mut self, ui: &mut Ui) {
        let missing = matches!(self.cli, CliState::Missing);
        let tips = [Action::NewClaude, Action::NewShell, Action::Compose].map(|a| self.tip(a));
        let bright = |main: bool, label| if main { Button::main(label) } else { Button::new(label) };
        let starts = [
            (
                bright(!missing, "Claude session").blocked(missing.then_some(CLAUDE_MISSING)),
                Action::NewClaude,
            ),
            (bright(missing, "Plain terminal"), Action::NewShell),
            (Button::new("Several sessions"), Action::Compose),
        ];
        let gaps = ui.spacing().item_spacing.x * (starts.len() - 1) as f32;
        let width: f32 = starts.iter().map(|(b, _)| b.measure(ui.painter()).x).sum::<f32>() + gaps;
        ui.horizontal(|ui| {
            // Before the first button, without a gap of its own.
            ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
            for ((button, action), tip) in starts.into_iter().zip(&tips) {
                if button.tip(tip).show(ui).clicked() {
                    self.actions.push(action);
                }
            }
        });
    }

    fn claude_found(&mut self, ui: &mut Ui) {
        let (words, ink, remedy): (String, Color32, _) = match &self.cli {
            CliState::Searching => ("Looking for Claude Code".into(), theme::SECONDARY, None),
            CliState::Missing => {
                (format!("{CLAUDE_MISSING}. Shells still work."), theme::WAITING, Some(Remedy::Locate))
            }
            CliState::Found(cli) => match cli.version {
                Some(v) if cli.integrated() => (format!("Claude Code {v} found"), theme::SECONDARY, None),
                Some(v) => (
                    format!(
                        "Claude Code {v} is too old to report its state. Run claude update to get {MIN_INTEGRATED} or later."
                    ),
                    theme::WAITING,
                    Some(Remedy::Check),
                ),
                None => (
                    "Claude Code did not tell its version. Its sessions run without a state.".into(),
                    theme::WAITING,
                    Some(Remedy::Check),
                ),
            },
        };
        ui.label(RichText::new(words).color(ink));
        match remedy {
            Some(Remedy::Locate) if Button::new("Set its location").show(ui).clicked() => {
                self.dialog = Some(Dialog::Settings(Tab::General));
                self.locating = true;
            }
            Some(Remedy::Check) if Button::new("Check again").show(ui).clicked() => self.find_cli(),
            _ => {}
        }
    }

    fn gesture_list(&mut self, ui: &mut Ui) {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = space::XS;
            for (what, how) in GESTURES {
                let (r, _) = ui.allocate_exact_size(GESTURE, Sense::hover());
                let (p, font) = (ui.painter(), theme::ui_font(size::BODY));
                text(p, r.left_center(), what, font.clone(), theme::SECONDARY, KEYS);
                let keys = r.left_center() + vec2(KEYS, 0.0);
                text(p, keys, how, font, theme::TEXT, GESTURE.x - KEYS);
            }
        });
        if self.gestures == Gestures::Asked {
            ui.add_space(space::XS);
            if Button::new("Got it").show(ui).clicked() {
                self.gestures = Gestures::Hidden;
            }
        }
    }

    /// In the settings.
    pub(in crate::app) fn gestures_block(&mut self, ui: &mut Ui) {
        ui.add_space(space::S);
        if Button::new("Show the first gestures").show(ui).clicked() {
            self.gestures = Gestures::Asked;
        }
        hint(ui, "How to move around, zoom and move a terminal.");
    }
}
