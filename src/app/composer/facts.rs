//! What threads find out for the entries: folders, programs, and the memory of running sessions.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::Context;
use parking_lot::Mutex;

use super::entry::{Entry, Folder, Type};
use crate::app::status::count;
use crate::git::conflicts::Place;
use crate::platform::shell::{Resolved, resolve};

/// How long a text stays the same before it is looked for: each letter of a path would be a folder.
const PAUSE: Duration = Duration::from_millis(200);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Question {
    Folder(PathBuf),
    Program(String),
}

#[derive(Clone, Debug)]
pub enum Answer {
    Folder(Folder),
    Program(Option<Resolved>),
}

impl Question {
    /// Can take seconds on a network drive.
    fn answer(&self) -> Answer {
        match self {
            Self::Folder(dir) => Answer::Folder(look(dir)),
            Self::Program(name) => Answer::Program(resolve(name)),
        }
    }
}

fn look(dir: &Path) -> Folder {
    if !dir.is_dir() {
        return Folder::Missing;
    }
    match Place::of(dir) {
        Some(place) => Folder::Found { tree: place.root, git: true },
        None => Folder::Found { tree: dir.canonicalize().unwrap_or_else(|_| dir.to_owned()), git: false },
    }
}

struct Slot {
    answer: Option<Answer>,
    /// Since when it waits for a thread. `None` once one has it.
    waits: Option<Instant>,
    used: bool,
}

/// Answers by question. Each question has a thread of its own, so that a slow drive holds up no other.
#[derive(Clone, Default)]
pub struct Facts(Arc<Mutex<HashMap<Question, Slot>>>);

impl Facts {
    /// The last answer. Asks for one when there is none.
    pub fn get(&self, ctx: &Context, question: Question) -> Option<Answer> {
        let mut slots = self.0.lock();
        let new = || Slot { answer: None, waits: Some(Instant::now()), used: true };
        let slot = slots.entry(question.clone()).or_insert_with(new);
        slot.used = true;
        if let Some(since) = slot.waits {
            let left = PAUSE.saturating_sub(since.elapsed());
            if left.is_zero() {
                slot.waits = None;
                let (slots, ctx) = (self.0.clone(), ctx.clone());
                std::thread::spawn(move || {
                    let answer = question.answer();
                    if let Some(slot) = slots.lock().get_mut(&question) {
                        slot.answer = Some(answer);
                    }
                    ctx.request_repaint();
                });
            } else {
                ctx.request_repaint_after(left);
            }
        }
        slot.answer.clone()
    }

    /// Looks again for everything: the user may have changed it in another window.
    pub fn again(&self) {
        for slot in self.0.lock().values_mut() {
            slot.waits.get_or_insert_with(Instant::now);
        }
    }

    /// Forgets what was not asked for since the last call.
    pub fn sweep(&self) {
        self.0.lock().retain(|_, slot| std::mem::take(&mut slot.used));
    }
}

/// Memory of one running session, with all its processes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    pub kind: Type,
    pub bytes: u64,
}

/// Words about the memory that these entries will need, from sessions of the same type that run now.
/// Nothing without any, because a figure from another computer would mislead.
pub fn estimate(entries: &[Entry], samples: &[Sample]) -> Option<String> {
    let alike = |kind: Type| samples.iter().filter(move |s| s.kind == kind && kind != Type::Other);
    let usual = |kind| {
        let count = alike(kind).count() as u64;
        (count > 0).then(|| alike(kind).map(|s| s.bytes).sum::<u64>() / count)
    };
    let known: Vec<u64> = entries.iter().filter_map(|e| usual(e.kind)).collect();
    if known.is_empty() {
        return None;
    }
    let mb = known.iter().sum::<u64>() as f64 / 1_048_576.0;
    let size = if mb < 1000.0 { format!("{mb:.0} MB") } else { format!("{:.1} GB", mb / 1024.0) };
    let part = match known.len() {
        n if n < entries.len() => format!(" for {n} of {}", entries.len()),
        _ => String::new(),
    };
    let from = samples.iter().filter(|s| s.kind != Type::Other && entries.iter().any(|e| e.kind == s.kind));
    let from = count(from.count(), "running terminal");
    Some(format!("Estimate: about {size} of memory{part}, from {from}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1024 * 1024;

    fn entries(kinds: &[Type]) -> Vec<Entry> {
        kinds.iter().map(|kind| Entry { kind: *kind, ..Entry::default() }).collect()
    }

    #[test]
    fn an_estimate_comes_from_what_runs_here_and_says_so() {
        use Type::{Claude, Cmd, Other, PowerShell};
        let sample = |kind, mb: u64| Sample { kind, bytes: mb * MB };
        let samples = [sample(Claude, 300), sample(Claude, 500), sample(PowerShell, 80), sample(Other, 9000)];
        let say = |kinds: &[Type], samples: &[Sample]| estimate(&entries(kinds), samples);
        assert_eq!(say(&[Claude, Claude], &[]), None);
        assert_eq!(say(&[Cmd, Other], &samples), None, "another program says nothing about this one");
        assert_eq!(
            say(&[Claude; 5], &samples).as_deref(),
            Some("Estimate: about 2.0 GB of memory, from 2 running terminals")
        );
        assert_eq!(
            say(&[Claude, PowerShell, Cmd], &samples).as_deref(),
            Some("Estimate: about 480 MB of memory for 2 of 3, from 3 running terminals")
        );
        assert_eq!(
            say(&[Claude], &samples[..1]).as_deref(),
            Some("Estimate: about 300 MB of memory, from 1 running terminal")
        );
    }
}
