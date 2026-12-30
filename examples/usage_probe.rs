//! Runs the token reader on a folder of transcripts, to check it against a version of Claude Code.
//!
//! `usage_probe <folder>`, such as `~/.claude/projects`, prints counts, never a text, a name or a path, and
//! saves nothing. `usage_probe --make <MB> <folder>` writes a made-up transcript of that size there.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use orbit::usage::index::{Index, Outcome};
use orbit::usage::{By, Missing, Query, Sum, date};

/// The report, and the number of bytes in the files.
fn count(projects: &Path) -> io::Result<(String, u64)> {
    let mut index = Index::new(date::local_day);
    let mut sessions = BTreeSet::new();
    let (mut files, mut bytes, mut unreadable, mut again) = (0, 0, 0, true);
    while std::mem::take(&mut again) {
        let (todo, error) = index.list(&[projects.to_owned()], |_| true);
        if let Some(e) = error {
            return Err(e);
        }
        files = todo.len();
        bytes = todo.iter().filter_map(|f| f.path.metadata().ok()).map(|m| m.len()).sum();
        unreadable = 0;
        for found in todo {
            match index.read(&found) {
                Ok(outcome) => again |= outcome == Outcome::Restart,
                Err(_) => unreadable += 1,
            }
            sessions.insert(found.session);
        }
    }
    let mut report = String::new();
    let usages: Vec<_> = sessions.iter().map(|s| index.usage(s)).collect();
    let missing = |why| usages.iter().filter(|u| **u == Err(why)).count();
    let skipped: u64 = usages.iter().flatten().map(|u| u.skipped).sum();
    let _ = writeln!(report, "files {files}, not readable {unreadable}, bytes {bytes}");
    let _ = writeln!(
        report,
        "sessions {}: no answer {}, unknown format {}, not readable {}",
        usages.len(),
        missing(Missing::NoAnswer),
        missing(Missing::UnknownFormat),
        missing(Missing::Unreadable)
    );
    let _ = writeln!(report, "lines skipped in the others {skipped}");
    let days = index.groups(&Query { by: By::Day, from: None, to: None });
    let _ = writeln!(report, "days {}", days.len());
    let total = |sum: fn(&orbit::usage::Group) -> Sum| {
        days.iter().map(sum).fold(Sum::default(), |mut all, s| {
            all.add(s);
            all
        })
    };
    for (name, Sum { answers, tokens: t }) in
        [("main chain", total(|g| g.main)), ("side chains", total(|g| g.side))]
    {
        let _ = writeln!(
            report,
            "{name}: answers {answers}, input {}, output {}, cache read {}, cache creation {}",
            t.input, t.output, t.cache_read, t.cache_creation
        );
    }
    let stored = index.encode().map_err(io::Error::from)?;
    let _ = writeln!(report, "the stored file would have {} bytes", stored.len());
    Ok((report, bytes))
}

/// Turns of a prompt, an answer in three lines and a tool result; one result in 100 is an image of 1 MB.
/// Returns the number of answers.
fn make(mut out: impl Write, bytes: u64) -> io::Result<u64> {
    let (words, image) = ("made up ".repeat(1 << 10), "A".repeat(1 << 20));
    let (mut written, mut n) = (0, 0);
    while written < bytes {
        let result = if n % 100 == 50 { &image } else { &words };
        let mut turn = format!("{{\"type\":\"user\",\"message\":{{\"content\":\"{}\"}}}}\n", &words[..400]);
        for output in [1, 100, 100] {
            turn += &format!(
                "{{\"type\":\"assistant\",\"timestamp\":\"2026-01-01T00:00:00.000Z\",\"message\":{{\
                 \"id\":\"m{n}\",\"model\":\"claude-opus-5-6\",\
                 \"content\":[{{\"type\":\"text\",\"text\":\"{}\"}}],\
                 \"usage\":{{\"input_tokens\":2,\"cache_read_input_tokens\":9000,\
                 \"cache_creation_input_tokens\":300,\"output_tokens\":{output}}}}}}}\n",
                &words[..1200]
            );
        }
        turn += &format!("{{\"type\":\"user\",\"message\":{{\"content\":\"{result}\"}}}}\n");
        out.write_all(turn.as_bytes())?;
        written += turn.len() as u64;
        n += 1;
    }
    out.flush()?;
    Ok(n)
}

/// Where a made-up transcript goes in a folder of projects.
fn made_up(projects: &Path) -> io::Result<PathBuf> {
    let project = projects.join("made-up");
    std::fs::create_dir_all(&project)?;
    Ok(project.join("00000000-0000-4000-8000-000000000000.jsonl"))
}

/// Most private memory this process ever had, in bytes.
fn peak_memory() -> usize {
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: the pseudo handle needs no closing; the structure is valid and its size is given.
    unsafe {
        let mut m: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        GetProcessMemoryInfo(GetCurrentProcess(), &mut m, size_of::<PROCESS_MEMORY_COUNTERS>() as u32);
        m.PeakPagefileUsage
    }
}

/// Failures show their kind only: the full message may hold the path.
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mb = |bytes: usize| bytes as f64 / (1 << 20) as f64;
    match args.as_slice() {
        [projects] if !projects.to_string_lossy().starts_with("--") => {
            let (before, start) = (peak_memory(), Instant::now());
            let (report, bytes) =
                count(Path::new(projects)).map_err(|e| format!("cannot read this folder: {}", e.kind()))?;
            let time = start.elapsed();
            print!("{report}");
            println!(
                "read in {time:.2?}, {:.0} MB/s; private memory {:.1} MB at start, {:.1} MB at most",
                bytes as f64 / 1e6 / time.as_secs_f64(),
                mb(before),
                mb(peak_memory())
            );
            Ok(())
        }
        [flag, size, projects] if flag == "--make" => {
            let size: u64 = size.to_string_lossy().parse().map_err(|_| "the size is a number of MB")?;
            let file = made_up(Path::new(projects)).and_then(File::create_new);
            let file = file.map_err(|e| format!("cannot create the file: {}", e.kind()))?;
            let answers = make(BufWriter::new(file), size * 1_000_000).map_err(|e| e.kind().to_string())?;
            println!("{answers} answers");
            Ok(())
        }
        _ => Err("usage_probe <folder>\nusage_probe --make <MB> <folder>".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_holds_counts_but_no_text_name_or_path() {
        let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/usage");
        let (report, _) = count(Path::new(fixtures)).unwrap();
        for line in [
            "sessions 3: no answer 0, unknown format 1, not readable 0",
            "main chain: answers 4, input 46, output 290, cache read 17200, cache creation 2200",
            "side chains: answers 2, input 9, output 90, cache read 100, cache creation 700",
        ] {
            assert!(report.contains(line), "{line} not in\n{report}");
        }
        for private in ["PRIVATE", "made-up", "1111", "claude", "folder", "C:", "\\"] {
            assert!(!report.contains(private), "{private} in\n{report}");
        }
    }

    #[test]
    fn a_made_up_transcript_has_the_size_and_the_answers_announced() {
        let projects = std::env::temp_dir().join(format!("orbit-probe-{}", orbit::platform::uuid_v4()));
        let answers = make(File::create(made_up(&projects).unwrap()).unwrap(), 3 << 20).unwrap();
        let (report, bytes) = count(&projects).unwrap();
        std::fs::remove_dir_all(&projects).unwrap();
        assert!((3 << 20..4 << 20).contains(&bytes), "{bytes}");
        assert!(report.contains(&format!(
            "answers {answers}, input {}, output {}",
            2 * answers,
            100 * answers
        )));
    }
}
