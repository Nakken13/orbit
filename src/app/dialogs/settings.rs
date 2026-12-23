//! Settings.

use eframe::egui::{self, Align, Context, Id, Key, Layout, RichText, ScrollArea, Sense, Ui, vec2};

use super::{Outcome, actions, field, input, modal, title};
use crate::app::status::Kind as StatusKind;
use crate::app::widgets::{hint, primary};
use crate::app::{App, CliState};
use crate::icons;
use crate::model::Kind;
use crate::settings::{Action, Settings, Shortcut};
use crate::theme;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    General,
    Terminal,
    Attention,
    Shortcuts,
    Diagnostics,
}

impl App {
    pub(super) fn settings_dialog(&mut self, ctx: &Context, tab: &mut Tab) -> Outcome {
        let before = self.settings.clone();
        let (done, dismissed) = modal(ctx, 560.0, |ui| {
            title(ui, "Settings");
            ui.horizontal(|ui| {
                for (t, l) in [
                    (Tab::General, "General"),
                    (Tab::Terminal, "Terminal"),
                    (Tab::Attention, "Attention"),
                    (Tab::Shortcuts, "Shortcuts"),
                    (Tab::Diagnostics, "Diagnostics"),
                ] {
                    ui.selectable_value(tab, t, l);
                }
            });
            ui.separator();
            ScrollArea::vertical().max_height(400.0).min_scrolled_height(300.0).show(ui, |ui| {
                ui.set_min_height(300.0);
                ui.set_width(ui.available_width());
                match tab {
                    Tab::General => self.general_tab(ui),
                    Tab::Terminal => self.terminal_tab(ui),
                    Tab::Attention => self.attention_tab(ui),
                    Tab::Shortcuts => self.shortcuts_tab(ui),
                    Tab::Diagnostics => self.diagnostics_tab(ui),
                }
            });
            let mut done = false;
            actions(ui, |ui| done = primary(ui, true, "Done").clicked());
            done
        });
        if *tab != Tab::Diagnostics {
            self.diagnostics = None;
        }
        if self.settings != before {
            if self.settings.font_family != before.font_family {
                self.ctx.set_fonts(theme::fonts(self.settings.font_family.as_deref()));
            }
            self.save_settings();
        }
        if done || dismissed {
            self.diagnostics = None;
            return Outcome::Close;
        }
        Outcome::Keep
    }

    fn general_tab(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        ui.checkbox(&mut s.reduced_motion, "Reduce motion");
        ui.checkbox(&mut s.snapping, "Snap to neighbours while moving (hold Alt to override)");
        ui.checkbox(&mut s.show_grid, "Show the dot grid");
        ui.checkbox(&mut s.show_minimap, "Show the minimap");
        ui.checkbox(&mut s.show_load, "Show CPU, memory and GPU load");
        ui.checkbox(&mut s.reopen_sessions, "Start every terminal when Orbit opens");
        if s.reopen_sessions {
            hint(ui, "Each Claude session is a separate process. Many at once can slow this computer.");
        }
        field(ui, "Zoom speed", |ui| {
            ui.add(egui::Slider::new(&mut s.zoom_sensitivity, 0.2..=4.0).logarithmic(true).show_value(true));
        });
        ui.checkbox(&mut s.git_dirty, "Show uncommitted changes");
        hint(
            ui,
            "Runs git status in the background for your session folders. Repositories whose configuration can start programs are skipped.",
        );
        ui.add_space(8.0);
        ui.label(RichText::new("Claude Code").color(theme::TEXT));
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
        let mut path = self.settings.claude_path.clone().unwrap_or_default();
        let mut retry = false;
        field(ui, "Location", |ui| {
            ui.add(input(&mut path).hint_text("Found automatically").desired_width(300.0));
            retry = ui.button("Check").clicked();
        });
        self.settings.claude_path = Some(path).filter(|p| !p.trim().is_empty());
        if retry {
            self.find_cli();
        }
        hint(
            ui,
            "Orbit adds its own hooks to each session it starts. Your Claude settings files are never changed.",
        );
    }

    fn terminal_tab(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        field(ui, "Font", |ui| {
            let current = s.font_family.clone().unwrap_or_else(|| theme::MONO_FONTS[0].0.to_owned());
            egui::ComboBox::from_id_salt("font").selected_text(&current).show_ui(ui, |ui| {
                for (name, ..) in theme::MONO_FONTS {
                    if ui.selectable_label(current == *name, *name).clicked() {
                        s.font_family = Some((*name).to_owned());
                    }
                }
            });
        });
        field(ui, "Size", |ui| {
            ui.add(egui::Slider::new(&mut s.font_size, 8.0..=28.0).step_by(1.0));
        });
        hint(ui, "Changing the font changes how many columns fit, so running programs redraw.");
        field(ui, "Scrollback", |ui| {
            ui.add(egui::Slider::new(&mut s.scrollback, 100..=50_000).logarithmic(true).suffix(" lines"));
        });
        ui.checkbox(&mut s.terminal_clipboard, "Let the active terminal copy to the clipboard");
        hint(ui, "Programs can never read the clipboard.");
        field(ui, "New terminals", |ui| {
            for (k, l) in [
                (Kind::Claude, "Claude Code"),
                (Kind::PowerShell, "PowerShell"),
                (Kind::Cmd, "Command Prompt"),
            ] {
                ui.selectable_value(&mut s.default_kind, k, l);
            }
        });
    }

    fn attention_tab(&mut self, ui: &mut Ui) {
        ui.label("Windows notifications, only while Orbit is in the background:");
        ui.checkbox(&mut self.settings.notify_actions, "Permissions, questions and errors");
        ui.checkbox(&mut self.settings.notify_finished, "Finished responses");
        hint(ui, "Notifications contain the session name and the reason, never terminal content.");
        ui.add_space(8.0);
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
                let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                icons::draw(ui.painter(), k.icon(), r.shrink(1.0), k.color());
                ui.label(RichText::new(k.label()).color(theme::TEXT));
            });
        }
        hint(ui, "Acknowledging hides the alert. The session keeps waiting until you answer it.");
    }

    fn shortcuts_tab(&mut self, ui: &mut Ui) {
        hint(ui, "Click a shortcut, then press the new combination. Backspace removes it, Escape cancels.");
        let editing = Id::unique("shortcut-edit");
        let current: Option<Action> = ui.data(|d| d.get_temp(editing));
        if let Some(a) = current {
            let pressed = ui.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                    _ => None,
                })
            });
            if let Some((key, m)) = pressed {
                let shortcut =
                    Shortcut { modifiers: egui::Modifiers { command: false, mac_cmd: false, ..m }, key };
                match key {
                    Key::Escape => {}
                    Key::Backspace => {
                        self.settings.shortcuts.insert(a, String::new());
                    }
                    _ => {
                        let stored = shortcut.stored();
                        let taken = Action::ALL
                            .iter()
                            .find(|o| **o != a && self.settings.shortcut(**o) == Some(shortcut));
                        if let Some(o) = taken {
                            let words = format!("{shortcut} already belongs to {}", o.label());
                            self.error(words);
                        } else {
                            self.settings.shortcuts.insert(a, stored);
                        }
                    }
                }
                ui.data_mut(|d| d.remove::<Action>(editing));
            }
        }
        for a in Action::ALL {
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(vec2(280.0, 26.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_min_width(280.0);
                    ui.label(RichText::new(a.label()).color(theme::TEXT));
                });
                let label = if current == Some(*a) {
                    "Press keys".into()
                } else {
                    self.settings.shortcut(*a).map_or("None".into(), |s| s.to_string())
                };
                if ui.add_sized(vec2(150.0, 26.0), egui::Button::new(label)).clicked() {
                    ui.data_mut(|d| d.insert_temp(editing, *a));
                }
                let limited = self.settings.shortcut(*a).is_some_and(|s| !s.works_in_terminal());
                if limited && !matches!(a, Action::Undo | Action::Redo) {
                    ui.label(RichText::new("Not while typing").color(theme::WAITING).size(12.0))
                        .on_hover_text(
                            "Terminals keep plain Ctrl and Alt combinations. Use Ctrl+Shift or Ctrl+Alt.",
                        );
                }
            });
        }
        if ui.button("Restore defaults").clicked() {
            self.settings.shortcuts = Settings::default().shortcuts;
        }
    }
}
