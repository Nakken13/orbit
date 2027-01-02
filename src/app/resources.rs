//! What the computer, Orbit and each session take, and the list that shows it.

use std::cmp::Ordering;
use std::sync::Arc;
use std::sync::atomic::{self, AtomicBool};
use std::time::{Duration, Instant};

use eframe::egui::{Color32, Context, Rangef, Sense, Ui, pos2, vec2};
use parking_lot::Mutex;

use super::chrome::notices::Notice;
use super::controls::{Button, actions, answer, scroll, segmented};
use super::dialogs::{Dialog, Outcome, Tab, modal, title};
use super::widgets::{hint, text};
use super::{App, Live};
use crate::platform::load::{Load, Monitor};
use crate::platform::process::{Measure, amount};
use crate::theme::{self, icon, size, space};

/// Between samples while a figure is on screen.
const SHOWN: Duration = Duration::from_secs(2);
/// And while only a warning needs them.
const UNSEEN: Duration = Duration::from_secs(10);
/// The warning comes back only after memory has fallen this far below its level.
const REARM: u8 = 3;
/// Sessions named in a warning.
const NAMED: usize = 3;
/// Height of the page of the list, and of the dialog without it with the distance to the window edges.
const PAGE: f32 = 460.0;
const AROUND: f32 = 170.0;

/// A session and which of its starts.
type Run = (String, u64);

/// Orbit and its sessions, read together on a thread.
#[derive(Clone)]
pub(super) struct Reading {
    at: Instant,
    pub orbit: Measure,
    sessions: Vec<(Run, Measure)>,
}

impl Reading {
    fn take(asked: &[(Run, Vec<u32>)], before: Option<&Self>) -> Self {
        let at = Instant::now();
        let span = before.map_or(Duration::ZERO, |b| at.duration_since(b.at));
        let orbit = Measure::take(&[std::process::id()]).since(before.map(|b| &b.orbit), span);
        let sessions = asked.iter().map(|(run, pids)| {
            let old = before.and_then(|b| b.sessions.iter().find(|s| s.0 == *run)).map(|s| &s.1);
            (run.clone(), Measure::take(pids).since(old, span))
        });
        Self { at, orbit, sessions: sessions.collect() }
    }
}

#[derive(Default)]
pub(super) struct Resources {
    latest: Arc<Mutex<Option<Arc<Reading>>>>,
    asked: Option<Instant>,
    measuring: Arc<AtomicBool>,
    /// The warning was given and memory has not fallen since.
    warned: bool,
    /// The list is ordered by processor instead of memory.
    by_cpu: bool,
}

/// One session in the list and in a warning.
struct Row {
    id: String,
    name: String,
    measure: Measure,
}

/// Order of the list: the heaviest first.
fn heavier(a: &Measure, b: &Measure, by_cpu: bool) -> Ordering {
    let memory = b.private_bytes.cmp(&a.private_bytes);
    let cpu = b.cpu.unwrap_or(0.0).total_cmp(&a.cpu.unwrap_or(0.0));
    if by_cpu { cpu.then(memory) } else { memory }
}

/// How long until the next sample. `None` when nothing needs one.
fn cadence(bar: bool, open: bool, warn: bool, hidden: bool) -> Option<Duration> {
    if open || (bar && !hidden) { Some(SHOWN) } else { (bar || warn).then_some(UNSEEN) }
}

/// Whether to warn now, and whether the warning counts as given.
fn crossed(memory: Option<u8>, level: u8, warned: bool) -> (bool, bool) {
    match memory {
        Some(m) if m >= level => (!warned, true),
        Some(m) => (false, warned && m.saturating_add(REARM) >= level),
        None => (false, warned),
    }
}

fn percent(v: Option<f32>) -> String {
    v.map_or("–".to_owned(), |v| format!("{v:.1}%"))
}

impl App {
    /// Samples what is due and warns. Runs also while the window is minimized.
    pub(super) fn watch_resources(&mut self, ctx: &Context) {
        let bar = &self.settings.blocks.load;
        let (shown, warn) = (bar.show_load, bar.warn_memory);
        let open = matches!(self.dialog, Some(Dialog::Resources | Dialog::Settings(Tab::Diagnostics)));
        let hidden = ctx.input(|i| {
            let v = i.viewport();
            v.minimized == Some(true) || v.visible() == Some(false)
        });
        // Turned on again, it speaks again.
        self.resources.warned &= warn;
        let Some(every) = cadence(shown, open, warn, hidden) else { return };
        let monitor = self.load.get_or_insert_with(|| {
            let ctx = ctx.clone();
            Monitor::start(move || ctx.request_repaint())
        });
        monitor.ask(every);
        let age = self.resources.asked.map(|t| t.elapsed());
        let due = age.is_none_or(|a| a >= every);
        if due && !self.resources.measuring.swap(true, atomic::Ordering::AcqRel) {
            self.resources.asked = Some(Instant::now());
            self.sample_resources(ctx);
        }
        let next = age.filter(|_| !due).map_or(every, |a| every - a);
        ctx.request_repaint_after(next);
        if warn {
            self.warn_of_memory();
        }
    }

    fn sample_resources(&self, ctx: &Context) {
        // Also those whose own program has ended: what it started may remain in its job.
        let asked: Vec<_> = self
            .live
            .iter()
            .filter_map(|(id, l)| Some(((id.clone(), l.run), l.term.as_ref()?.pty().process_ids())))
            .filter(|(_, pids)| !pids.is_empty())
            .collect();
        let (slot, measuring) = (self.resources.latest.clone(), self.resources.measuring.clone());
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let before = slot.lock().clone();
            let new = Reading::take(&asked, before.as_deref());
            *slot.lock() = Some(Arc::new(new));
            measuring.store(false, atomic::Ordering::Release);
            ctx.request_repaint();
        });
    }

    pub(super) fn computer_load(&self) -> Load {
        self.load.as_ref().map_or_else(Load::default, Monitor::latest)
    }

    /// Private memory of all sessions, once they have been read.
    pub(super) fn sessions_memory(&self) -> Option<u64> {
        let reading = self.resources.latest.lock();
        reading.as_ref().map(|r| r.sessions.iter().map(|s| s.1.private_bytes).sum())
    }

    /// Running sessions of the last reading, heaviest first.
    fn session_rows(&self, by_cpu: bool) -> Vec<Row> {
        let Some(reading) = self.resources.latest.lock().clone() else { return Vec::new() };
        let mut rows: Vec<Row> = reading
            .sessions
            .iter()
            .filter(|((id, run), _)| self.live.get(id).is_some_and(|l| l.run == *run))
            .filter_map(|((id, _), measure)| {
                let name = self.doc.locate(&id)?.1.name.clone();
                Some(Row { id: id.clone(), name, measure: measure.clone() })
            })
            .collect();
        rows.sort_by(|a, b| heavier(&a.measure, &b.measure, by_cpu).then_with(|| a.name.cmp(&b.name)));
        rows
    }

    fn warn_of_memory(&mut self) {
        let level = self.settings.blocks.load.warn_at;
        let memory = self.computer_load().memory;
        let (say, warned) = crossed(memory, level, self.resources.warned);
        if !say {
            self.resources.warned = warned;
            return;
        }
        let rows = self.session_rows(false);
        // It names the heaviest sessions, so it waits for them to be read.
        if rows.is_empty() && self.live.values().any(Live::running) {
            return;
        }
        self.resources.warned = warned;
        let mut words = format!("Computer memory is at {}%.", memory.unwrap_or_default());
        if !rows.is_empty() {
            let named = rows.iter().take(NAMED);
            let named: Vec<_> =
                named.map(|r| format!("{} {}", r.name, amount(r.measure.private_bytes))).collect();
            words = format!("{words} Heaviest sessions: {}", named.join(", "));
        }
        self.notify(Notice::error(words).offer("Show", |app| app.dialog = Some(Dialog::Resources)));
    }

    pub(super) fn resources_dialog(&mut self, ctx: &Context) -> Outcome {
        let load = self.computer_load();
        let reading = self.resources.latest.lock().clone();
        let mut by_cpu = self.resources.by_cpu;
        let rows = self.session_rows(by_cpu);
        let (mut go, mut end) = (None, None);
        let (done, dismissed) = modal(ctx, 520.0, |ui| {
            title(ui, "Resources");
            let page = PAGE.min(ui.ctx().content_rect().height() - AROUND);
            scroll(ui, "resources", Rangef::point(page), |ui| {
                totals(ui, load, reading.as_deref());
                ui.separator();
                segmented(ui, &mut by_cpu, &[(false, "By memory"), (true, "By processor")], None);
                if rows.is_empty() {
                    hint(ui, if reading.is_none() { "Being measured" } else { "No session is running" });
                }
                for row in &rows {
                    ui.horizontal(|ui| {
                        let m = &row.measure;
                        let memory = m.memory().unwrap_or("Not available".to_owned());
                        let name = format!("{} ({})", row.name, m.processes);
                        cells(ui, &name, theme::SECONDARY, [&memory, &percent(m.cpu)]);
                        if Button::quiet("Go to").show(ui).clicked() {
                            go = Some(row.id.clone());
                        }
                        if Button::quiet("Close").show(ui).clicked() {
                            end = Some(row.id.clone());
                        }
                    });
                }
                ui.separator();
                self.load_choices(ui);
            });
            let mut done = false;
            actions(ui, |ui| done = answer(ui, "Done", None));
            done
        });
        self.resources.by_cpu = by_cpu;
        if let Some(id) = go {
            self.focus_session(&id);
            return Outcome::Close;
        }
        if let Some(id) = end {
            self.request_close(vec![id]);
        }
        if done || dismissed { Outcome::Close } else { Outcome::Keep }
    }

    #[doc(hidden)]
    pub fn session_load(&self, id: &str) -> Option<Measure> {
        let reading = self.resources.latest.lock();
        reading.as_ref()?.sessions.iter().find(|s| s.0.0 == id).map(|s| s.1.clone())
    }

    #[doc(hidden)]
    pub fn session_pid(&self, id: &str) -> Option<u32> {
        self.terminal(id).filter(|t| t.pty().is_running()).map(|t| t.pty().pid())
    }

    #[doc(hidden)]
    pub fn active_session(&self) -> Option<&str> {
        self.active.as_deref()
    }

    /// The last reading, for the diagnostics page.
    pub(super) fn reading(&self) -> Option<Arc<Reading>> {
        self.resources.latest.lock().clone()
    }

    /// Name and measure of each session in the last reading, by name.
    pub(super) fn session_measures(&self) -> Vec<(String, Measure)> {
        let mut rows: Vec<_> = self.session_rows(false).into_iter().map(|r| (r.name, r.measure)).collect();
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        rows
    }
}

/// A name and two figures, in columns of fixed width.
fn cells(ui: &mut Ui, name: &str, ink: Color32, values: [&str; 2]) {
    const NAME: f32 = 150.0;
    const MEMORY: f32 = 140.0;
    const CPU: f32 = 80.0;
    let (rect, _) = ui.allocate_exact_size(vec2(NAME + MEMORY + CPU, icon::TEXT + space::XS), Sense::hover());
    let columns = [
        (0.0, NAME, name, theme::TEXT),
        (NAME, MEMORY, values[0], ink),
        (NAME + MEMORY, CPU, values[1], ink),
    ];
    for (x, width, words, ink) in columns {
        let at = pos2(rect.left() + x, rect.center().y);
        text(ui.painter(), at, words, theme::ui_font(size::BODY), ink, width - space::M);
    }
}

/// The four figures. What other programs take is what is left of the computer.
fn totals(ui: &mut Ui, load: Load, reading: Option<&Reading>) {
    let orbit = reading.map(|r| (r.orbit.private_bytes, r.orbit.cpu));
    // Private memory may be paged out, so it is not what leaves the memory in use.
    let resident =
        reading.map(|r| r.orbit.working_set + r.sessions.iter().map(|s| s.1.working_set).sum::<u64>());
    let sessions = reading.map(|r| {
        let memory = r.sessions.iter().map(|s| s.1.private_bytes).sum::<u64>();
        (memory, r.sessions.iter().try_fold(0.0, |sum, s| Some(sum + s.1.cpu?)))
    });
    let computer = (load.memory_total > 0).then_some(load.memory_used);
    let others = computer.zip(resident).map(|(all, ours)| all.saturating_sub(ours));
    let other_cpu = load.cpu.zip(orbit.and_then(|o| o.1)).zip(sessions.and_then(|s| s.1));
    let other_cpu = other_cpu.map(|((all, o), s)| (f32::from(all) - o - s).max(0.0));
    let shown = |bytes: Option<u64>| bytes.map_or("Not available".to_owned(), amount);
    cells(ui, "", theme::MUTED, ["Memory", "Processor"]);
    let whole = computer.map_or("Not available".to_owned(), |used| {
        format!("{} of {}", amount(used), amount(load.memory_total))
    });
    cells(ui, "This computer", theme::SECONDARY, [&whole, &percent(load.cpu.map(f32::from))]);
    for (name, memory, cpu) in [
        ("Orbit", orbit.map(|o| o.0), orbit.and_then(|o| o.1)),
        ("Sessions", sessions.map(|s| s.0), sessions.and_then(|s| s.1)),
        ("Other programs", others, other_cpu),
    ] {
        cells(ui, name, theme::SECONDARY, [&shown(memory), &percent(cpu)]);
    }
    let gpu = load.gpu.map_or("Not available".to_owned(), |v| format!("{v}%"));
    cells(ui, "GPU", theme::SECONDARY, [&gpu, ""]);
    hint(ui, "Private memory. Other programs: memory in use less what Orbit and its sessions hold of it.");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_follow_what_is_shown() {
        assert_eq!(cadence(true, false, false, false), Some(SHOWN));
        assert_eq!(cadence(true, false, false, true), Some(UNSEEN), "minimized");
        assert_eq!(cadence(false, false, true, false), Some(UNSEEN), "only the warning");
        assert_eq!(cadence(false, true, false, false), Some(SHOWN), "the list is open");
        assert_eq!(cadence(false, false, false, false), None);
    }

    #[test]
    fn a_warning_is_given_once_until_memory_falls() {
        assert_eq!(crossed(Some(89), 90, false), (false, false));
        assert_eq!(crossed(Some(90), 90, false), (true, true));
        assert_eq!(crossed(Some(95), 90, true), (false, true));
        assert_eq!(crossed(Some(88), 90, true), (false, true), "just below: the same episode");
        assert_eq!(crossed(Some(86), 90, true), (false, false));
        assert_eq!(crossed(None, 90, true), (false, true));
    }

    #[test]
    fn the_list_puts_the_heaviest_first() {
        let of = |private_bytes, cpu| {
            let mut m = Measure::default();
            (m.private_bytes, m.cpu) = (private_bytes, Some(cpu));
            m
        };
        let (large, busy) = (of(200, 1.0), of(100, 9.0));
        assert_eq!(heavier(&large, &busy, false), Ordering::Less);
        assert_eq!(heavier(&large, &busy, true), Ordering::Greater);
    }
}
