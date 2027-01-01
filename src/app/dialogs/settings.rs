//! Settings.

use eframe::egui::{self, Align, Event, Key, Layout, Rangef, RichText, Sense, Ui, Vec2, vec2};

use super::{Outcome, modal, title};
use crate::app::chrome::empty::Gestures;
use crate::app::controls::{
    Button, Entry, Field, actions, answer, dropdown, field, option, scroll, segmented, tabs,
};
use crate::app::status::Kind as StatusKind;
use crate::app::widgets::{hint, note};
use crate::app::{App, CliState};
use crate::geometry::Readable;
use crate::icons;
use crate::model::Kind;
use crate::settings::{Action, Context, Shortcut};
use crate::theme::{self, icon, space};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    General,
    Terminal,
    Attention,
    Shortcuts,
    Diagnostics,
}

type Block = fn(&mut App, &mut Ui);

/// What each tab shows, from top to bottom. A feature adds one line; its function is in its module.
const BLOCKS: &[(Tab, Block)] = &[
    (Tab::General, App::canvas_block),
    (Tab::General, App::load_block),
    (Tab::General, App::launch_block),
    (Tab::General, App::general_block),
    (Tab::Terminal, App::terminal_tab),
    (Tab::Attention, App::attention_tab),
    (Tab::Shortcuts, App::shortcuts_tab),
    (Tab::Shortcuts, App::peek_block),
    (Tab::Shortcuts, App::gestures_block),
    (Tab::Diagnostics, App::diagnostics_tab),
];

const TABS: &[(Tab, &str)] = &[
    (Tab::General, "General"),
    (Tab::Terminal, "Terminal"),
    (Tab::Attention, "Attention"),
    (Tab::Shortcuts, "Shortcuts"),
    (Tab::Diagnostics, "Diagnostics"),
];
/// Height of every page, so that the tabs do not move when another one opens. Enough for General.
const PAGE: f32 = 484.0;
/// Height of the dialog without its page, and the distance to the edges of the window.
const AROUND: f32 = 190.0;

/// Where the user is in changing a shortcut.
pub enum Choice {
    /// The next key pressed is for this action.
    Press(Action),
    /// The combination pressed for the first action belongs to the second.
    Refused(Action, Shortcut, Action),
}

impl App {
    pub(super) fn settings_dialog(&mut self, ctx: &egui::Context, tab: &mut Tab) -> Outcome {
        let before = self.settings.clone();
        // Only a click of this frame counts, also when they are on the canvas already.
        let gestures = std::mem::replace(&mut self.gestures, Gestures::Hidden);
        let (done, dismissed) = modal(ctx, 560.0, |ui| {
            title(ui, "Settings");
            tabs(ui, tab, TABS, None);
            let page = Rangef::point(PAGE.min(ui.ctx().content_rect().height() - AROUND));
            let name = TABS.iter().find(|t| t.0 == *tab).map_or("", |t| t.1);
            scroll(ui, name, page, |ui| {
                for (_, block) in BLOCKS.iter().filter(|(t, _)| t == tab) {
                    block(self, ui);
                }
            });
            let mut done = false;
            actions(ui, |ui| done = answer(ui, "Done", None));
            done
        });
        if *tab != Tab::Diagnostics {
            self.diagnostics = None;
        }
        if *tab != Tab::Shortcuts {
            self.choice = None;
        }
        if self.settings != before {
            if self.settings.font_family != before.font_family {
                self.ctx.set_fonts(theme::fonts(self.settings.font_family.as_deref()));
            }
            self.save_settings();
        }
        let asked = self.gestures == Gestures::Asked;
        if !asked {
            self.gestures = gestures;
        }
        // The settings would cover them.
        if done || dismissed || asked {
            if self.settings.claude_path != self.searched {
                self.find_cli();
            }
            self.diagnostics = None;
            return Outcome::Close;
        }
        Outcome::Keep
    }

    fn canvas_block(&mut self, ui: &mut Ui) {
        let blocked = (!self.animated).then_some("Windows animations are off");
        let mut reduced = self.reduced_motion();
        if option(ui, &mut reduced, "Reduce motion", "", blocked).changed() {
            self.settings.reduced_motion = reduced;
        }
        let s = &mut self.settings;
        option(ui, &mut s.snapping, "Snap to neighbours while moving (hold Alt to override)", "", None);
        option(ui, &mut s.show_grid, "Show the dot grid", "", None);
        option(ui, &mut s.show_minimap, "Show the minimap", "", None);
    }

    fn general_block(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        field(ui, "Zoom speed", |ui| {
            ui.add(egui::Slider::new(&mut s.zoom_sensitivity, 0.2..=4.0).logarithmic(true).show_value(true));
        });
        option(
            ui,
            &mut s.git_dirty,
            "Show uncommitted changes",
            "Runs git status in the background for your session folders. Repositories whose configuration can start programs are skipped.",
            None,
        );
        ui.add_space(space::S);
        ui.label(RichText::new("Claude Code").color(theme::TEXT));
        self.cli_state(ui);
        let mut path = self.settings.claude_path.clone().unwrap_or_default();
        let mut retry = false;
        field(ui, "Location", |ui| {
            let r = Field::new(&mut path).hint("Found automatically").path().width(300.0).show(ui);
            if std::mem::take(&mut self.locating) {
                r.request_focus();
            }
            retry = Button::new("Check").show(ui).clicked();
        });
        self.settings.claude_path = Some(path).filter(|p| !p.trim().is_empty());
        if retry {
            self.find_cli();
        }
        let own = "Orbit adds its own hooks to each session it starts. Your Claude settings files are never changed.";
        hint(ui, own);
    }

    fn cli_state(&self, ui: &mut Ui) {
        match &self.cli {
            CliState::Searching => hint(ui, "Looking for Claude Code"),
            CliState::Missing => {
                ui.label(RichText::new("Not found").color(theme::WAITING));
            }
            CliState::Found(c) => {
                let v = c.version.map_or("unknown version".into(), |v| v.to_string());
                ui.label(format!("{v} at {}", c.launch.program.display()));
                if !c.integrated() {
                    ui.label(
                        RichText::new(format!(
                            "Update to {} or later to see session state.",
                            crate::claude::hooks::MIN_INTEGRATED
                        ))
                        .color(theme::WAITING),
                    );
                }
            }
        }
    }

    fn terminal_tab(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        field(ui, "Font", |ui| {
            let current = s.font_family.clone().unwrap_or_else(|| theme::MONO_FONTS[0].0.to_owned());
            dropdown(ui, &current, 180.0, None, |ui| {
                for (name, ..) in theme::MONO_FONTS {
                    if Entry::new(name).chosen(current == *name).show(ui).clicked() {
                        s.font_family = Some((*name).to_owned());
                    }
                }
            });
        });
        ui.scope(|ui| {
            field(ui, "Size", |ui| {
                ui.add(egui::Slider::new(&mut s.font_size, 8.0..=28.0).step_by(1.0));
            });
            hint(ui, "Changing the font changes how many columns fit, so running programs redraw.");
        });
        ui.scope(|ui| {
            field(ui, "Readable from", |ui| {
                let cell = &mut s.blocks.readable.cell;
                ui.add(egui::Slider::new(cell, Readable::RANGE).step_by(1.0).suffix(" px"));
            });
            hint(ui, "With lower rows on screen, a terminal shows a summary, unless you are using it.");
        });
        field(ui, "Scrollback", |ui| {
            ui.add(egui::Slider::new(&mut s.scrollback, 100..=50_000).logarithmic(true).suffix(" lines"));
        });
        option(
            ui,
            &mut s.terminal_clipboard,
            "Let the active terminal copy to the clipboard",
            "Programs can never read the clipboard.",
            None,
        );
        field(ui, "New terminals", |ui| {
            let kinds = [Kind::Claude, Kind::PowerShell, Kind::Cmd];
            let kinds: Vec<_> = kinds.iter().map(|k| (k.clone(), k.label())).collect();
            segmented(ui, &mut s.default_kind, &kinds, None);
        });
    }

    fn attention_tab(&mut self, ui: &mut Ui) {
        ui.label("Windows notifications, only while Orbit is in the background:");
        option(ui, &mut self.settings.notify_actions, "Permissions, questions and errors", "", None);
        let content = "Notifications contain the session name and the reason, never terminal content.";
        option(ui, &mut self.settings.notify_finished, "Responses ready", content, None);
        ui.add_space(space::S);
        for k in [
            StatusKind::Error,
            StatusKind::Permission,
            StatusKind::Question,
            StatusKind::Limited,
            StatusKind::Finished,
            StatusKind::Working,
            StatusKind::Idle,
            StatusKind::Unknown,
        ] {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(icon::BAR), Sense::hover());
                icons::draw(ui.painter(), k.icon(), r, k.color());
                ui.label(RichText::new(k.label()).color(theme::TEXT));
            });
        }
        hint(ui, "Acknowledging hides the alert. The session keeps waiting until you answer it.");
    }

    fn shortcuts_tab(&mut self, ui: &mut Ui) {
        hint(ui, "Click a shortcut, then press the new combination. Backspace removes it, Escape cancels.");
        if let Some(Choice::Press(a)) = self.choice
            && let Some(pressed) = take_shortcut(ui)
        {
            self.choice = self.choose_shortcut(a, pressed);
        }
        for a in Action::ALL.iter().copied() {
            ui.scope(|ui| self.shortcut_row(ui, a));
        }
        if Button::new("Restore defaults").show(ui).clicked() {
            self.settings.shortcuts.clear();
            self.choice = None;
        }
    }

    fn shortcut_row(&mut self, ui: &mut Ui, a: Action) {
        let shortcut = self.settings.shortcut(a);
        let default = Shortcut::parse(a.default_shortcut());
        ui.horizontal(|ui| {
            let name = vec2(210.0, icon::HIT);
            ui.allocate_ui_with_layout(name, Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_width(name.x);
                ui.label(RichText::new(a.label()).color(theme::TEXT));
            });
            let label = if matches!(self.choice, Some(Choice::Press(b)) if b == a) {
                "Press keys".into()
            } else {
                shortcut.map_or("None".into(), |s| s.to_string())
            };
            if Button::new(&label).at_least(vec2(150.0, icon::HIT)).show(ui).clicked() {
                self.choice = Some(Choice::Press(a));
            }
            if self.settings.shortcuts.contains_key(&a) {
                let tip = default.map(|s| match self.settings.holder(s, a) {
                    Some(o) => belongs(s, o),
                    None => format!("Back to {s}"),
                });
                let tip = tip.unwrap_or_default();
                if Button::new("Restore").at_least(vec2(0.0, icon::HIT)).tip(&tip).show(ui).clicked() {
                    self.settings.shortcuts.remove(&a);
                    self.choice = None;
                }
            }
            let limited = |s: Option<Shortcut>| s.is_some_and(|s| !s.works_in_terminal());
            if a.context() == Context::Canvas {
                note(ui, "Canvas only", theme::MUTED)
                    .on_hover_text("Acts when you are not typing in a terminal or a field.");
            } else if limited(shortcut) && !limited(default) {
                note(ui, "Not while typing", theme::WAITING)
                    .on_hover_text("Terminals keep plain Ctrl and Alt combinations. Use Ctrl+Shift.");
            }
        });
        let conflict = match self.choice {
            Some(Choice::Refused(b, s, owner)) if b == a => Some((s, owner)),
            _ => self.settings.wanted(a).zip(self.settings.taken_by(a)),
        };
        if let Some((s, owner)) = conflict {
            note(ui, belongs(s, owner), theme::WAITING);
        }
    }

    /// Applies the combination pressed for `a`, unless another action has it.
    fn choose_shortcut(&mut self, a: Action, pressed: Shortcut) -> Option<Choice> {
        match pressed.key {
            Key::Escape => {}
            Key::Backspace => {
                self.settings.shortcuts.insert(a, String::new());
            }
            _ => {
                if let Some(o) = self.settings.holder(pressed, a) {
                    return Some(Choice::Refused(a, pressed, o));
                }
                if Shortcut::parse(a.default_shortcut()) == Some(pressed) {
                    self.settings.shortcuts.remove(&a);
                } else {
                    self.settings.shortcuts.insert(a, pressed.stored());
                }
            }
        }
        None
    }
}

fn belongs(s: Shortcut, owner: Action) -> String {
    format!("{s} belongs to {}", owner.label())
}

/// Takes the combination pressed in this frame, so that Escape does not close the dialog as well.
fn take_shortcut(ui: &Ui) -> Option<Shortcut> {
    ui.input_mut(|i| {
        let (at, pressed) = i.events.iter().enumerate().find_map(|(at, e)| match e {
            // The Enter that started this may still be down.
            Event::Key { key, pressed: true, repeat: false, modifiers, .. } => {
                Some((at, Shortcut::pressed(*key, *modifiers)?))
            }
            _ => None,
        })?;
        i.events.remove(at);
        Some(pressed)
    })
}
