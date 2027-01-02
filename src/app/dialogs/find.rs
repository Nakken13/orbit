//! Search in a terminal.

use eframe::egui::{self, Align2, Context, Id, Key, RichText, vec2};

use crate::app::App;
use crate::app::controls::{Button, Field, by_key, icon_button};
use crate::app::widgets::panel;
use crate::icons::Icon;
use crate::terminal::search::{MOST, Matches, Search};
use crate::theme::{self, bar, space};

pub struct Find {
    id: String,
    query: String,
    match_case: bool,
    /// The query in the terminal. Its matches stay marked until the bar is closed.
    search: Option<Search>,
    fresh: bool,
}

impl Find {
    pub fn new(id: String) -> Self {
        Self { id, query: String::new(), match_case: false, search: None, fresh: true }
    }

    /// Opens the bar for terminal `id`. Asked again for the same one, it keeps its query.
    pub fn open(bar: &mut Option<Self>, id: String) {
        match bar {
            Some(f) if f.id == id => f.fresh = true,
            _ => *bar = Some(Self::new(id)),
        }
    }
}

/// What the bar says of the matches. Nothing while the first count is under way.
fn summary(Matches { current, total, capped, counted }: Matches) -> Option<String> {
    if !counted {
        return None;
    }
    let total_said = if capped { format!("{MOST}+") } else { total.to_string() };
    Some(match current {
        _ if total == 0 => "No match".into(),
        Some(current) => format!("{current} of {total_said}"),
        None if total == 1 => "1 match".into(),
        None => format!("{total_said} matches"),
    })
}

impl App {
    pub(super) fn find_bar(&mut self, ctx: &Context) {
        let Some(mut f) = self.find.take() else { return };
        if self.terminal(&f.id).is_none() || self.dialog.is_some() {
            return;
        }
        let matches = f.search.as_ref().map(Search::matches);
        let said = matches.and_then(summary);
        let mut step = None;
        let mut changed = false;
        let mut close = false;
        egui::Area::new(Id::unique("find"))
            .anchor(Align2::RIGHT_TOP, vec2(-bar::EDGE, bar::EDGE + bar::HEIGHT + space::M))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                panel(ui.ctx()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let r = Field::new(&mut f.query).hint("Find in terminal").width(210.0).show(ui);
                        if std::mem::take(&mut f.fresh) {
                            r.request_focus();
                        }
                        let (enter, shift) = ui.input(|i| (i.key_pressed(Key::Enter), i.modifiers.shift));
                        changed = r.changed();
                        if r.lost_focus() && enter {
                            step = Some(!shift);
                            r.request_focus();
                        }
                        // Always there: without it, the controls after it change identity and lose the ring.
                        let none = matches.is_some_and(|m| m.counted && m.total == 0);
                        let color = if none { theme::WAITING } else { theme::SECONDARY };
                        ui.label(RichText::new(said.unwrap_or_default()).color(color));
                        let case = Button::quiet("Aa").tip("Match case").on(f.match_case);
                        let case = case.show(ui);
                        if case.clicked() {
                            f.match_case = !f.match_case;
                            changed = true;
                            // With the pointer, typing goes on. With a key, the ring stays here.
                            if !by_key(&case) {
                                r.request_focus();
                            }
                        }
                        if icon_button(ui, Icon::ChevronDown, "Next match (Enter)").clicked() {
                            step = Some(true);
                        }
                        close = icon_button(ui, Icon::Close, "Close (Esc)").clicked()
                            || ui.input(|i| i.key_pressed(Key::Escape));
                    });
                });
            });
        if close {
            // The next key is for the terminal again.
            ctx.memory_mut(|m| m.stop_text_input());
            return;
        }
        if let Some(t) = self.live.get_mut(&f.id).and_then(|l| l.term.as_mut()) {
            // A restarted program has a new terminal, which knows nothing of the query.
            let stale = f.search.as_ref().is_some_and(|s| !t.holds(s));
            if changed || stale {
                if f.search.take().is_some() {
                    t.clear_selection();
                }
                f.search = t.search(&f.query, f.match_case);
                step = step.or(Some(true));
            }
            if let (Some(forward), Some(search)) = (step, &mut f.search) {
                search.step(forward);
            }
        }
        if let Some(wait) = f.search.as_mut().and_then(Search::refresh) {
            ctx.request_repaint_after(wait);
        }
        if changed {
            ctx.request_repaint();
        }
        self.find = Some(f);
    }
}
