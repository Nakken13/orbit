//! The marker of a run, and what is said after one that did not close.

use std::time::{Duration, Instant};

use super::{App, Change, Live, Save};
use crate::model::Document;
use crate::persist::Saved;
use crate::recovery::{self, Process, Running, Stopped};

/// How many terminals a notice names, and how many processes of each.
const NAMED: usize = 4;
/// A program can start another one in a shell without any change of state. Their processes are asked for
/// again with what is drawn next, and no more often than this: an idle window asks for nothing.
const SCAN: Duration = Duration::from_secs(3);

/// What the marker of this run says, and what it was made from.
#[derive(Default)]
pub(super) struct Marked {
    roots: Vec<(String, u32)>,
    processes: Vec<(String, Vec<u32>)>,
    undecided: Vec<Running>,
    scanned: Option<Instant>,
}

/// `process 12`, or `processes 12, 13`.
pub(super) fn numbers(processes: &[Process]) -> String {
    let named: Vec<String> = processes.iter().take(NAMED).map(|p| p.pid.to_string()).collect();
    let more = match processes.len().saturating_sub(NAMED) {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    format!("process{} {}{more}", if processes.len() > 1 { "es" } else { "" }, named.join(", "))
}

impl App {
    /// Says once what is known of a run that did not close.
    pub(super) fn tell_of_stop(&mut self, before: Stopped) {
        let ran = match before.sessions.len() {
            0 => String::new(),
            1 => ". 1 terminal was running".into(),
            n => format!(". {n} terminals were running"),
        };
        self.error(format!("Orbit did not close properly last time{ran}"));
        if before.leftovers.is_empty() {
            return;
        }
        let name = |id: &str| {
            let saved = self.doc.locate(id).map(|(_, s)| s.name.clone());
            let saved = saved.or_else(|| self.offers.iter().find_map(|o| o.name_of(id)));
            saved.unwrap_or_else(|| "a terminal".into())
        };
        let mut all: Vec<String> = before
            .leftovers
            .iter()
            .take(NAMED)
            .map(|r| format!("{} ({})", name(&r.id), numbers(&r.processes)))
            .collect();
        if before.leftovers.len() > NAMED {
            all.push(format!("and {} more", before.leftovers.len() - NAMED));
        }
        self.error(format!("Still running from last time: {}. Orbit ends none of them", all.join(", ")));
    }

    /// Writes the marker again when it no longer says what runs.
    pub(super) fn mark_running(&mut self, news: bool) {
        if self.marker.is_none() {
            return;
        }
        let running = |l: &Live| l.term.as_ref().filter(|t| t.pty().is_running()).map(|t| t.pty().pid());
        let mut roots: Vec<(String, u32)> =
            self.live.iter().filter_map(|(id, l)| Some((id.clone(), running(l)?))).collect();
        roots.sort_unstable();
        self.reopen.ran(roots.iter().map(|r| &r.0));
        let undecided = self.undecided();
        let Some(marker) = &self.marker else { return };
        let asked = marker.scanned.is_some_and(|t| t.elapsed() < SCAN);
        if !news && roots == marker.roots && undecided == marker.undecided && (roots.is_empty() || asked) {
            return;
        }
        let processes = |(id, root): &(String, u32)| {
            let mut pids = self.terminal(id).map_or_else(Vec::new, |t| t.pty().process_ids());
            if !pids.contains(root) {
                pids.push(*root);
            }
            pids.sort_unstable();
            (id.clone(), pids)
        };
        let processes: Vec<_> = roots.iter().map(processes).collect();
        if processes != marker.processes || undecided != marker.undecided {
            self.send_marker(processes.clone(), undecided.clone());
        }
        self.marker = Some(Marked { roots, processes, undecided, scanned: Some(Instant::now()) });
    }

    /// What the marker must keep of a run that stopped.
    pub(super) fn undecided(&self) -> Vec<Running> {
        let unknown = self.read_only
            || self.held.contains(&Document::FILE)
            || self.offers.iter().any(|o| o.file == Document::FILE);
        let queued = self.launches();
        self.reopen.undecided(unknown, |id| queued.iter().any(|(q, _)| q == id))
    }

    pub(super) fn send_marker(&self, running: Vec<(String, Vec<u32>)>, undecided: Vec<Running>) {
        if self.marker.is_some() {
            let change = Change::Mark(running, undecided);
            let _ = self.saver.send(Save { file: recovery::MARKER, change });
        }
    }
}
