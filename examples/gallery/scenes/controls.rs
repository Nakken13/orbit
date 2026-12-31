//! Every shared control in every state, the pages of dialogs that show most of them, and the ring of
//! the keyboard.

use eframe::egui::{Align, Align2, Area, Id, Layout, Order, Rect, RichText, Ui, UiBuilder, pos2, vec2};
use orbit::app::controls::{
    Blank, Blocked, Button, Entry, Field, State, checkbox, dropdown, panel, posed, row, segmented, swatch,
    tabs,
};
use orbit::icons::Icon;
use orbit::settings::Action;
use orbit::theme::{self, size, space};

use super::{SCENE, Scene, fit_then, four, on_screen, one, two_workspaces};
use crate::stage::{Spot, Step};

pub const SCENES: &[Scene] = &[
    Scene { name: "controls", draw: Some(sheet), shows: "Keyboard", ..SCENE },
    Scene { name: "panels", build: one, draw: Some(blanks), shows: "Reading", ..SCENE },
    Scene {
        name: "keyboard-dialog",
        build: four,
        show: |_| super::dialogs::close(1),
        focused: true,
        shows: "Close Checkout flow?",
        ..SCENE
    },
    Scene {
        name: "keyboard-list",
        build: one,
        show: |_| {
            let mut steps = fit_then(Action::Settings);
            steps.push(Step::Rest(200));
            // Past the tabs, down to a row that was not in view in a low window.
            steps.extend((0..15).map(|_| Step::Press(eframe::egui::Key::Tab)));
            steps
        },
        focused: true,
        shows: "Location",
        ..SCENE
    },
    Scene {
        name: "disabled-reason",
        build: two_workspaces,
        show: |_| {
            let mut steps = on_screen(Step::Click(Spot::Text("Storefront")));
            steps.push(Step::Click(Spot::Text("New workspace")));
            // Right after a click egui shows no tooltip.
            steps.push(Step::Rest(200));
            steps.push(Step::Point(Spot::Text("Save")));
            steps
        },
        shows: "Enter a name",
        ..SCENE
    },
    Scene {
        name: "new-options",
        build: one,
        show: |_| {
            let mut steps = fit_then(Action::NewTerminal);
            steps.push(Step::Click(Spot::Text("More options")));
            steps
        },
        shows: "Default effort",
        ..SCENE
    },
    Scene {
        name: "settings-terminal",
        build: one,
        show: |_| page("Terminal"),
        shows: "Readable from",
        ..SCENE
    },
    Scene {
        name: "settings-attention",
        build: one,
        show: |_| page("Attention"),
        shows: "Responses ready",
        ..SCENE
    },
    Scene { name: "settings-shortcuts", build: one, show: |_| page("Shortcuts"), shows: "Fit all", ..SCENE },
    Scene {
        name: "settings-peek",
        build: one,
        show: |_| {
            let mut steps = page("Shortcuts");
            steps.extend([Step::Point(Spot::Text("New terminal")), Step::Wheel(-200.0), Step::Rest(800)]);
            steps
        },
        // The list keeps its place for the next capture, which looks for its first row.
        undo: || vec![Step::Wheel(200.0), Step::Rest(800)],
        shows: "Look while holding",
        ..SCENE
    },
    Scene {
        name: "dropdown",
        build: one,
        show: |_| {
            let mut steps = page("Terminal");
            steps.push(Step::Click(Spot::Text("Cascadia Mono")));
            steps
        },
        shows: "Consolas",
        ..SCENE
    },
];

fn page(name: &'static str) -> Vec<Step> {
    let mut steps = fit_then(Action::Settings);
    steps.push(Step::Click(Spot::Text(name)));
    steps
}

/// Name and pose of each column.
fn poses() -> [(&'static str, State); 6] {
    let rest = State::default();
    [
        ("Rest", rest),
        ("Hover", State { hovered: true, ..rest }),
        ("Pressed", State { hovered: true, pressed: true, ..rest }),
        ("Keyboard", State { focused: true, ..rest }),
        ("On", State { on: true, ..rest }),
        ("Disabled", State { disabled: true, ..rest }),
    ]
}

type Control = fn(&mut Ui, bool, Blocked<'_>);

/// Name of each row, whether the control can be on, and how to draw it.
const CONTROLS: [(&str, bool, Control); 13] = [
    ("Main button", false, |ui, _, b| drop(Button::main("Create").blocked(b).show(ui))),
    ("Button", false, |ui, _, b| drop(Button::new("Cancel").blocked(b).show(ui))),
    ("Destructive", false, |ui, _, b| drop(Button::danger("Close").blocked(b).show(ui))),
    ("Icon button", true, |ui, on, b| drop(Button::icon(Icon::Bell, "Alerts").on(on).blocked(b).show(ui))),
    ("Segment", true, |ui, on, b| segmented(ui, &mut on.then_some(()), &[(Some(()), "PowerShell")], b)),
    ("Tab", true, |ui, on, b| tabs(ui, &mut on.then_some(()), &[(Some(()), "Terminal")], b)),
    ("Text field", false, |ui, _, b| {
        drop(Field::new(&mut "feat/checkout".to_owned()).width(108.0).blocked(b).show(ui));
    }),
    ("Checkbox", true, |ui, on, b| drop(checkbox(ui, &mut { on }, "Show grid", b))),
    ("Color", true, |ui, on, _| drop(swatch(ui, theme::ACCENTS[0], on, "Accent 1"))),
    ("Dropdown", true, |ui, _, b| drop(dropdown(ui, "Consolas", 108.0, b, |_| {}))),
    ("Menu entry", true, |ui, on, b| {
        let entry = if on { Entry::new("Balanced").chosen(true) } else { Entry::new("Rename") };
        let shortcut = (!on).then(|| "F2".to_owned());
        entry.shortcut(shortcut).blocked(b).show(ui);
    }),
    ("Destructive entry", false, |ui, _, b| drop(Entry::new("End processes").danger().blocked(b).show(ui))),
    ("List row", true, |ui, on, b| {
        ui.set_width(108.0);
        let r = row(ui, 28.0, on, || "Fit all".into(), b);
        let at = r.rect.left_center() + vec2(space::S, 0.0);
        let ink = if b.is_some() { theme::MUTED } else { theme::TEXT };
        ui.painter().text(at, Align2::LEFT_CENTER, "Fit all", theme::ui_font(size::BODY), ink);
    }),
];

fn sheet(ui: &mut Ui) {
    const NAME: f32 = 116.0;
    const CELL: (f32, f32) = (120.0, 34.0);
    let area =
        Area::new(Id::unique("sheet")).order(Order::Foreground).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0));
    area.show(ui.ctx(), |ui| {
        panel(ui.ctx()).inner_margin(space::M).show(ui, |ui| {
            let wanted = vec2(NAME + 6.0 * CELL.0, (CONTROLS.len() + 1) as f32 * CELL.1);
            let (all, _) = ui.allocate_exact_size(wanted, eframe::egui::Sense::hover());
            let place = |ui: &mut Ui, x: f32, line: usize, width: f32, draw: &mut dyn FnMut(&mut Ui)| {
                let at = pos2(all.left() + x, all.top() + line as f32 * CELL.1);
                let rect = Rect::from_min_size(at, vec2(width, CELL.1));
                let layout = Layout::left_to_right(Align::Center);
                draw(&mut ui.new_child(UiBuilder::new().max_rect(rect).layout(layout)));
            };
            let caption = |text: &str| RichText::new(text).color(theme::SECONDARY);
            for (c, (state, _)) in poses().into_iter().enumerate() {
                place(ui, NAME + c as f32 * CELL.0, 0, CELL.0, &mut |ui| drop(ui.label(caption(state))));
            }
            for (i, (name, turns_on, draw)) in CONTROLS.into_iter().enumerate() {
                place(ui, 0.0, i + 1, NAME, &mut |ui| drop(ui.label(caption(name))));
                for (c, (_, pose)) in poses().into_iter().enumerate() {
                    // No color is ever disabled.
                    if (pose.on && !turns_on) || (pose.disabled && name == "Color") {
                        continue;
                    }
                    let blocked = pose.disabled.then_some("The reason");
                    place(ui, NAME + c as f32 * CELL.0, i + 1, CELL.0 - space::M, &mut |ui| {
                        posed(ui, pose, |ui| draw(ui, pose.on, blocked));
                    });
                }
            }
        });
    });
}

/// A panel without content, for each reason.
fn blanks(ui: &mut Ui) {
    let area = Area::new(Id::unique("blanks"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0));
    area.show(ui.ctx(), |ui| {
        ui.spacing_mut().item_spacing.y = space::M;
        for blank in [
            Blank::empty("No session needs your attention"),
            Blank::empty("No prompt saved yet").button("New prompt"),
            Blank::loading("Reading the worktrees of storefront"),
            Blank::error("Git did not answer in ten seconds. Another program may hold the repository")
                .button("Try again"),
            Blank::unavailable("This folder is not in a Git repository"),
        ] {
            panel(ui.ctx()).inner_margin(space::S).show(ui, |ui| {
                ui.set_width(340.0);
                blank.show(ui);
            });
        }
    });
}
