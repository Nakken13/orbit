//! Counts the tokens recorded in Claude Code transcripts, to decide whether Orbit may rely on them.
//!
//! `usage_probe <file or folder>` prints totals, duplicates and refused lines, never a text or a path.
//! `usage_probe --make <MB> <file>` writes a made-up transcript of that size, to measure a long one.

use std::collections::hash_map::{DefaultHasher, Entry, HashMap};
use std::fmt;
use std::fs::File;
use std::hash::{Hash, Hasher};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::Path;
use std::time::Instant;

use memchr::memmem;
use orbit::claude::hooks::{Version, parse_version};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::error::Category;
use serde_json::value::RawValue;

/// What is read of a line. The parser steps over every other field without keeping it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line<'a> {
    #[serde(rename = "type")]
    kind: Option<String>,
    subtype: Option<String>,
    session_id: Option<String>,
    request_id: Option<String>,
    version: Option<String>,
    is_sidechain: Option<bool>,
    forked_from: Option<IgnoredAny>,
    compact_metadata: Option<Compaction>,
    /// Looked into for answers only.
    #[serde(borrow)]
    message: Option<&'a RawValue>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Compaction {
    pre_tokens: Option<u64>,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    model: Option<String>,
    stop_reason: Option<IgnoredAny>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Usage {
    input_tokens: u64,
    output_tokens: u64,
    cache_read_input_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Tokens {
    input: u64,
    output: u64,
    cache_read: u64,
    cache_creation: u64,
}

impl Tokens {
    fn add(&mut self, o: Self) {
        self.input += o.input;
        self.output += o.output;
        self.cache_read += o.cache_read;
        self.cache_creation += o.cache_creation;
    }

    fn largest(self, o: Self) -> Self {
        Self {
            input: self.input.max(o.input),
            output: self.output.max(o.output),
            cache_read: self.cache_read.max(o.cache_read),
            cache_creation: self.cache_creation.max(o.cache_creation),
        }
    }

    /// What the next request sends again.
    fn context(self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_creation
    }
}

/// One answer of the model. Identifiers are kept as hashes.
struct Answer {
    request: Option<u64>,
    model: usize,
    side: bool,
    /// A line says why the model stopped, so the figures are final.
    stopped: bool,
    tokens: Tokens,
}

impl Answer {
    /// The same answer, read on another line or in another file.
    fn merge(&mut self, o: &Self) {
        self.tokens = self.tokens.largest(o.tokens);
        self.stopped |= o.stopped;
        self.side &= o.side;
    }
}

/// Lines that could not be counted, by reason. The parser's own messages quote the text they refuse.
#[derive(Debug, Default, PartialEq, Eq)]
struct Refused {
    not_json: u64,
    other_shape: u64,
    no_usage: u64,
    no_identifier: u64,
    /// The last line of a file, still being written.
    unfinished: u64,
}

#[derive(Default)]
struct Survey {
    files: u64,
    unreadable: u64,
    bytes: u64,
    lines: u64,
    longest: usize,
    known: HashMap<u64, Answer>,
    models: Vec<String>,
    /// Lines with token counts, and what adding them all up would give.
    usage_lines: u64,
    every_line: Tokens,
    /// Other lines of the same answer in the same file.
    repeats: u64,
    repeats_grown: u64,
    repeats_shrunk: u64,
    /// Answers found again in another file.
    copies: u64,
    copies_differ: u64,
    /// Lines that say they come from another session.
    marked_copies: u64,
    other_request: u64,
    no_request: u64,
    no_cache_figures: u64,
    /// Messages written by Claude Code itself in the name of the model.
    automatic: u64,
    /// Files with lines of more than one session.
    mixed: u64,
    compactions: u64,
    compactions_sized: u64,
    /// The size given is within 5% of what the last answer of the main chain adds up to.
    compactions_near: u64,
    /// The size given is exactly that sum.
    compactions_exact: u64,
    /// Files whose name holds one of [`PURPOSES`].
    purposes: [u64; PURPOSES.len()],
    /// Files that repeat answers of another one.
    copying: u64,
    /// Files written by several versions, so by a session resumed after an update.
    several_versions: u64,
    /// Files that hold both the main chain and side chains.
    both_chains: u64,
    /// Lines with token counts that are not answers: results of tools, and any other.
    tool_figures: u64,
    other_figures: u64,
    refused: Refused,
    versions: Option<(Version, Version)>,
}

/// Requests that Claude Code makes for itself, as words looked for in file names.
const PURPOSES: [&str; 3] = ["compact", "suggestion", "recap"];

/// For this run only: the algorithm may change with the version of Rust.
fn hash(text: &str) -> u64 {
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// Larger numbers are something else, maybe private.
fn plausible(v: &Version) -> bool {
    v.0.max(v.1).max(v.2) < 10_000
}

/// Only names shaped like the public ones: others may hold a customer or an account number.
fn model_name(name: Option<&str>) -> &str {
    let family = |p: &str| ["opus", "sonnet", "haiku", "fable"].contains(&p);
    let number = |p: &str| p.len() <= 2 || p.len() == 8 && p.starts_with("20");
    let public = |name: &str| {
        let Some(rest) = name.strip_suffix("[1m]").unwrap_or(name).strip_prefix("claude-") else {
            return false;
        };
        let numbers: Vec<_> = rest.split('-').filter(|p| !family(p)).collect();
        rest.split('-').count() == numbers.len() + 1
            && numbers.len() <= 3
            && numbers.iter().all(|p| number(p) && p.bytes().all(|b| b.is_ascii_digit()))
    };
    name.filter(|n| public(n)).unwrap_or("other model")
}

/// What one file adds, before it is compared with the others.
#[derive(Default)]
struct Reading {
    answers: HashMap<u64, Answer>,
    session: Option<u64>,
    mixed: bool,
    version: Option<Version>,
    several_versions: bool,
    /// Last answer of the main chain.
    last: Option<u64>,
}

impl Survey {
    fn read(&mut self, mut file: impl BufRead) -> io::Result<()> {
        self.files += 1;
        let mut here = Reading::default();
        let mut line = Vec::new();
        let end = loop {
            line.clear();
            match file.read_until(b'\n', &mut line) {
                Ok(0) => break Ok(()),
                Ok(n) => {
                    self.bytes += n as u64;
                    self.longest = self.longest.max(n);
                }
                Err(e) => break Err(e),
            }
            self.lines += 1;
            if let Err(e) = self.line(&line, &mut here) {
                match e.classify() {
                    Category::Data => self.refused.other_shape += 1,
                    _ if !line.ends_with(b"\n") => self.refused.unfinished += 1,
                    _ => self.refused.not_json += 1,
                }
            }
        };
        self.mixed += u64::from(here.mixed);
        self.several_versions += u64::from(here.several_versions);
        let sides = here.answers.values().filter(|a| a.side).count();
        self.both_chains += u64::from(sides > 0 && sides < here.answers.len());
        let copies = self.copies;
        for (id, answer) in here.answers {
            match self.known.entry(id) {
                Entry::Vacant(e) => {
                    e.insert(answer);
                }
                Entry::Occupied(mut e) => {
                    let known = e.get_mut();
                    self.copies += 1;
                    self.copies_differ += u64::from(known.tokens != answer.tokens);
                    self.other_request += u64::from(known.request != answer.request);
                    known.merge(&answer);
                }
            }
        }
        self.copying += u64::from(self.copies > copies);
        end
    }

    fn line(&mut self, bytes: &[u8], here: &mut Reading) -> serde_json::Result<()> {
        let line: Line = serde_json::from_slice(bytes)?;
        if let Some(v) = line.version.as_deref().and_then(parse_version).filter(plausible) {
            let (low, high) = self.versions.unwrap_or((v, v));
            self.versions = Some((low.min(v), high.max(v)));
            here.several_versions |= *here.version.get_or_insert(v) != v;
        }
        if let Some(session) = line.session_id.as_deref().map(hash) {
            here.mixed |= *here.session.get_or_insert(session) != session;
        }
        let kind = line.kind.as_deref();
        if kind == Some("assistant") {
            return self.answer(&line, here);
        }
        // Inside a text the quotes are escaped, so only a real field is found.
        if memmem::find(bytes, br#""output_tokens":"#).is_some() {
            let tool = memmem::find(bytes, br#""toolUseResult":"#).is_some();
            self.tool_figures += u64::from(tool);
            self.other_figures += u64::from(!tool);
        }
        if kind == Some("system") && line.subtype.as_deref() == Some("compact_boundary") {
            self.compactions += 1;
            // What came before no longer tells the size of the context.
            let last = here.last.take().map(|id| here.answers[&id].tokens.context());
            if let Some(size) = line.compact_metadata.and_then(|c| c.pre_tokens) {
                self.compactions_sized += 1;
                let near = last.is_some_and(|l| l.abs_diff(size).saturating_mul(20) <= size);
                self.compactions_near += u64::from(near);
                self.compactions_exact += u64::from(last == Some(size));
            }
        }
        Ok(())
    }

    fn answer(&mut self, line: &Line, here: &mut Reading) -> serde_json::Result<()> {
        let Some(message) = line.message else {
            self.refused.no_usage += 1;
            return Ok(());
        };
        let message: Message = serde_json::from_str(message.get())?;
        if message.model.as_deref() == Some("<synthetic>") {
            self.automatic += 1;
            return Ok(());
        }
        let Some(usage) = message.usage else {
            self.refused.no_usage += 1;
            return Ok(());
        };
        let Some(id) = message.id.as_deref().map(hash) else {
            self.refused.no_identifier += 1;
            return Ok(());
        };
        let (read, creation) = (usage.cache_read_input_tokens, usage.cache_creation_input_tokens);
        let tokens = Tokens {
            input: usage.input_tokens,
            output: usage.output_tokens,
            cache_read: read.unwrap_or(0),
            cache_creation: creation.unwrap_or(0),
        };
        let request = line.request_id.as_deref().map(hash);
        let side = line.is_sidechain == Some(true);
        let stopped = message.stop_reason.is_some();
        self.usage_lines += 1;
        self.every_line.add(tokens);
        self.marked_copies += u64::from(line.forked_from.is_some());
        self.no_request += u64::from(request.is_none());
        self.no_cache_figures += u64::from(read.is_none() || creation.is_none());
        let name = model_name(message.model.as_deref());
        let model = self.models.iter().position(|m| m == name).unwrap_or_else(|| {
            self.models.push(name.to_owned());
            self.models.len() - 1
        });
        let answer = Answer { request, model, side, stopped, tokens };
        match here.answers.entry(id) {
            Entry::Vacant(e) => {
                e.insert(answer);
            }
            Entry::Occupied(mut e) => {
                let known = e.get_mut();
                let before = known.tokens;
                self.other_request += u64::from(known.request != request);
                known.merge(&answer);
                self.repeats += 1;
                self.repeats_shrunk += u64::from(known.tokens != tokens);
                self.repeats_grown += u64::from(known.tokens != before);
            }
        }
        if !side {
            here.last = Some(id);
        }
        Ok(())
    }

    fn sum(&self, keep: impl Fn(&Answer) -> bool) -> (u64, Tokens) {
        self.known.values().filter(|a| keep(a)).fold((0, Tokens::default()), |(n, mut sum), a| {
            sum.add(a.tokens);
            (n + 1, sum)
        })
    }
}

impl fmt::Display for Survey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let r = &self.refused;
        writeln!(f, "files {}, not readable {}", self.files, self.unreadable)?;
        writeln!(f, "lines {}, bytes {}, longest line {}", self.lines, self.bytes, self.longest)?;
        if let Some((low, high)) = self.versions {
            writeln!(f, "written by Claude Code {low} to {high}")?;
        }
        writeln!(
            f,
            "\n{:<26}{:>9}{:>14}{:>14}{:>16}{:>16}",
            "", "answers", "input", "output", "cache read", "cache creation"
        )?;
        let mut row = |name: &str, (n, t): (u64, Tokens)| {
            let Tokens { input, output, cache_read, cache_creation } = t;
            writeln!(f, "{name:<26}{n:>9}{input:>14}{output:>14}{cache_read:>16}{cache_creation:>16}")
        };
        row("main chain", self.sum(|a| !a.side))?;
        row("side chains", self.sum(|a| a.side))?;
        for (i, name) in self.models.iter().enumerate() {
            row(name, self.sum(|a| a.model == i))?;
        }
        row("every line added (wrong)", (self.usage_lines, self.every_line))?;
        writeln!(
            f,
            "\nrepeated lines in a file {}: larger {}, smaller {}",
            self.repeats, self.repeats_grown, self.repeats_shrunk
        )?;
        writeln!(
            f,
            "answers copied to another file {}, by {} files: other figures {}; lines marked as copied {}",
            self.copies, self.copying, self.copies_differ, self.marked_copies
        )?;
        writeln!(f, "same answer, other request {}; no request {}", self.other_request, self.no_request)?;
        writeln!(f, "answers that never say why they stopped {}", self.sum(|a| !a.stopped).0)?;
        writeln!(
            f,
            "files with several sessions {}, several versions {}, main and side chains {}",
            self.mixed, self.several_versions, self.both_chains
        )?;
        writeln!(
            f,
            "token counts outside answers: results of tools {}, other lines {}",
            self.tool_figures, self.other_figures
        )?;
        writeln!(
            f,
            "compactions {}: size given {}, within 5% of the last answer {}, equal {}",
            self.compactions, self.compactions_sized, self.compactions_near, self.compactions_exact
        )?;
        for (word, files) in PURPOSES.iter().zip(self.purposes) {
            writeln!(f, "files with \"{word}\" in their name {files}")?;
        }
        writeln!(f, "written by Claude Code itself {}", self.automatic)?;
        writeln!(f, "answers without cache figures {}", self.no_cache_figures)?;
        writeln!(
            f,
            "refused: not JSON {}, other shape {}, no usage {}, no identifier {}, unfinished last line {}",
            r.not_json, r.other_shape, r.no_usage, r.no_identifier, r.unfinished
        )
    }
}

/// Reads the transcripts under a path. One that cannot be read is counted, not named.
fn visit(survey: &mut Survey, path: &Path) -> io::Result<()> {
    if !path.is_dir() {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        for (word, files) in PURPOSES.iter().zip(&mut survey.purposes) {
            *files += u64::from(name.contains(word));
        }
        return survey.read(BufReader::with_capacity(256 << 10, File::open(path)?));
    }
    let mut entries = std::fs::read_dir(path)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        // Links are not followed.
        let kind = entry.file_type()?;
        let path = entry.path();
        let wanted = kind.is_dir() || kind.is_file() && path.extension().is_some_and(|e| e == "jsonl");
        if wanted && visit(survey, &path).is_err() {
            survey.unreadable += 1;
        }
    }
    Ok(())
}

/// Turns of a prompt, an answer in three lines and a tool result; one result in 100 is an image of 1 MB.
/// Returns the number of answers.
fn make(mut out: impl Write, bytes: u64) -> io::Result<u64> {
    let (words, image) = ("made up ".repeat(1 << 10), "A".repeat(1 << 20));
    let (mut written, mut n) = (0, 0);
    while written < bytes {
        let result = if n % 100 == 50 { &image } else { &words };
        let mut turn = format!(
            "{{\"type\":\"user\",\"sessionId\":\"made-up\",\"message\":{{\"role\":\"user\",\
             \"content\":\"{}\"}}}}\n",
            &words[..400]
        );
        for output in [1, 100, 100] {
            turn += &format!(
                "{{\"type\":\"assistant\",\"sessionId\":\"made-up\",\"requestId\":\"r{n}\",\"message\":{{\
                 \"id\":\"m{n}\",\"model\":\"claude-opus-5-6\",\
                 \"content\":[{{\"type\":\"text\",\"text\":\"{}\"}}],\
                 \"usage\":{{\"input_tokens\":2,\"cache_read_input_tokens\":9000,\
                 \"cache_creation_input_tokens\":300,\"output_tokens\":{output}}}}}}}\n",
                &words[..1200]
            );
        }
        turn += &format!(
            "{{\"type\":\"user\",\"sessionId\":\"made-up\",\"message\":{{\"role\":\"user\",\"content\":[{{\
             \"type\":\"tool_result\",\"content\":\"{result}\"}}]}}}}\n"
        );
        out.write_all(turn.as_bytes())?;
        written += turn.len() as u64;
        n += 1;
    }
    out.flush()?;
    Ok(n)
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

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [path] if !path.to_string_lossy().starts_with("--") => {
            let (before, start) = (peak_memory(), Instant::now());
            let mut survey = Survey::default();
            // The kind only: the full message may hold the path.
            visit(&mut survey, Path::new(path))
                .map_err(|e| format!("cannot read this path: {}", e.kind()))?;
            let time = start.elapsed();
            print!("{survey}");
            println!(
                "\nread in {time:.2?}, {:.0} MB/s; private memory {:.1} MB at start, {:.1} MB at most",
                survey.bytes as f64 / 1e6 / time.as_secs_f64(),
                before as f64 / (1 << 20) as f64,
                peak_memory() as f64 / (1 << 20) as f64
            );
            Ok(())
        }
        [flag, size, path] if flag == "--make" => {
            let size: u64 = size.to_string_lossy().parse().map_err(|_| "the size is a number of MB")?;
            let file = File::create_new(path).map_err(|e| format!("cannot create the file: {}", e.kind()))?;
            let answers = make(BufWriter::new(file), size * 1_000_000).map_err(|e| e.kind().to_string())?;
            println!("{answers} answers");
            Ok(())
        }
        _ => Err("usage_probe <file or folder>\nusage_probe --make <MB> <file>".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/usage");

    fn tokens(input: u64, output: u64, cache_read: u64, cache_creation: u64) -> Tokens {
        Tokens { input, output, cache_read, cache_creation }
    }

    fn fixtures() -> Survey {
        let mut survey = Survey::default();
        visit(&mut survey, Path::new(FIXTURES)).unwrap();
        survey
    }

    /// One survey of several files, given as text.
    fn survey(files: &[&str]) -> Survey {
        let mut survey = Survey::default();
        for file in files {
            survey.read(file.as_bytes()).unwrap();
        }
        survey
    }

    fn answer(id: &str, request: &str, output: u64) -> String {
        format!(
            r#"{{"type":"assistant","sessionId":"s","requestId":"{request}","message":{{"id":"{id}","model":"claude-opus-5-6","usage":{{"input_tokens":1,"output_tokens":{output}}}}}}}"#
        ) + "\n"
    }

    #[test]
    fn totals_equal_the_count_made_by_hand() {
        let s = fixtures();
        assert_eq!((s.lines, s.known.len()), (30, 7));
        assert_eq!(s.sum(|a| !a.side).1, tokens(47, 292, 17_200, 2_200));
        assert_eq!(s.sum(|a| a.side).1, tokens(9, 90, 100, 700));
        assert_eq!(s.every_line, tokens(130, 829, 48_400, 8_500));
    }

    #[test]
    fn repeated_and_copied_answers_are_told_apart() {
        let s = fixtures();
        assert_eq!((s.repeats, s.repeats_grown, s.repeats_shrunk), (5, 3, 0));
        assert_eq!((s.copies, s.copies_differ, s.marked_copies), (2, 0, 3));
    }

    #[test]
    fn refused_lines_are_counted_by_reason() {
        let want = Refused { not_json: 1, other_shape: 1, no_usage: 1, no_identifier: 1, unfinished: 1 };
        assert_eq!(fixtures().refused, want);
        assert_eq!(fixtures().automatic, 1);
    }

    #[test]
    fn the_report_holds_no_text_name_or_path_of_a_transcript() {
        let report = fixtures().to_string();
        assert!(report.contains("claude-opus-5-6") && report.contains("292"), "{report}");
        for private in ["PRIVATE", "made-up", "1111", "msg_", "req_", "toolu", "agent-", "C:", "\\"] {
            assert!(!report.contains(private), "{private} in\n{report}");
        }
    }

    #[test]
    fn a_model_with_an_unknown_name_is_not_named() {
        for name in [
            "claude-opus of PRIVATE",
            "arn:aws:bedrock:PRIVATE",
            "claude-\\nPRIVATE",
            "claude-PRIVATE-prod",
            "claude-opus-PRIVATE",
        ] {
            let report = survey(&[&answer("m", "r", 5).replace("claude-opus-5-6", name)]).to_string();
            assert!(report.contains("other model") && !report.contains("PRIVATE"), "{report}");
        }
    }

    #[test]
    fn an_answer_that_shrinks_keeps_its_largest_figures() {
        let s = survey(&[&(answer("m", "r", 9) + &answer("m", "r", 4))]);
        assert_eq!((s.sum(|a| !a.side).1.output, s.repeats_shrunk), (9, 1));
    }

    #[test]
    fn a_copy_with_other_figures_is_reported_and_counted_once() {
        let s = survey(&[&answer("m", "r", 4), &answer("m", "r", 9)]);
        assert_eq!((s.known.len(), s.sum(|a| !a.side).1.output), (1, 9));
        assert_eq!((s.copies, s.copies_differ, s.marked_copies), (1, 1, 0));
    }

    #[test]
    fn one_answer_under_two_requests_is_reported() {
        let s = survey(&[&(answer("m", "r", 4) + &answer("m", "other", 4))]);
        assert_eq!((s.known.len(), s.other_request), (1, 1));
    }

    #[test]
    fn a_file_with_lines_of_two_sessions_is_reported() {
        let other = answer("n", "q", 1).replace(r#""sessionId":"s""#, r#""sessionId":"t""#);
        assert_eq!(survey(&[&(answer("m", "r", 1) + &other)]).mixed, 1);
        assert_eq!(survey(&[&answer("m", "r", 1), &other]).mixed, 0);
    }

    #[test]
    fn the_size_before_a_compaction_is_compared_with_the_last_answer() {
        let s = fixtures();
        assert_eq!((s.compactions, s.compactions_sized, s.compactions_near), (1, 1, 1));
        let far = answer("m", "r", 4)
            + r#"{"type":"system","subtype":"compact_boundary","compactMetadata":{"preTokens":900}}"#
            + "\n"
            + r#"{"type":"system","subtype":"compact_boundary"}"#;
        let s = survey(&[&far]);
        assert_eq!((s.compactions, s.compactions_sized, s.compactions_near), (2, 1, 0));
    }

    #[test]
    fn a_last_line_without_line_end_counts_when_it_is_whole() {
        let s = survey(&[answer("m", "r", 4).trim_end()]);
        assert_eq!((s.known.len(), s.refused), (1, Refused::default()));
    }

    #[test]
    fn the_versions_that_wrote_the_lines_are_a_range() {
        let line = |v: &str| format!("{{\"type\":\"user\",\"version\":\"{v}\"}}\n");
        let s = survey(&[&(line("2.1.99") + &line("2.1.357") + &line("PRIVATE") + &line("2.1.100"))]);
        assert_eq!(s.versions, Some((Version(2, 1, 99), Version(2, 1, 357))));
    }

    #[test]
    fn a_made_up_transcript_has_the_size_and_the_answers_announced() {
        let mut file = Vec::new();
        let answers = make(&mut file, 3 << 20).unwrap();
        assert!((3 << 20..4 << 20).contains(&file.len()), "{}", file.len());
        let mut s = Survey::default();
        s.read(file.as_slice()).unwrap();
        assert_eq!((s.known.len() as u64, s.repeats), (answers, 2 * answers));
        assert_eq!((s.sum(|a| !a.side).1.output, s.refused), (100 * answers, Refused::default()));
    }

    #[test]
    fn an_answer_has_final_figures_when_one_of_its_lines_says_why_it_stopped() {
        let stopped = answer("m", "r", 9).replace(r#""usage""#, r#""stop_reason":"end_turn","usage""#);
        let null = answer("n", "q", 9).replace(r#""usage""#, r#""stop_reason":null,"usage""#);
        assert_eq!(survey(&[&(answer("m", "r", 1) + &stopped + &null)]).sum(|a| !a.stopped).0, 1);
        assert_eq!(survey(&[&(stopped + &answer("m", "r", 1))]).sum(|a| !a.stopped).0, 0);
        assert_eq!(survey(&[&answer("m", "r", 1), &answer("m", "r", 1)]).sum(|a| !a.stopped).0, 1);
    }

    #[test]
    fn files_are_counted_by_what_they_mix() {
        let side = answer("x", "y", 1).replace(r#""type""#, r#""isSidechain":true,"type""#);
        let main = answer("m", "r", 1) + &answer("n", "q", 1);
        let s = survey(&[&(main.clone() + &side), &main, &side.replace("\"x\"", "\"z\"")]);
        assert_eq!((s.both_chains, s.copying, s.copies), (1, 1, 2));
        let line = |v: &str| format!("{{\"type\":\"user\",\"version\":\"{v}\"}}\n");
        let s = survey(&[&(line("2.1.1") + &line("2.1.2") + &line("2.1.1")), &line("2.1.3")]);
        assert_eq!(s.several_versions, 1);
    }

    #[test]
    fn figures_outside_answers_are_reported_but_not_quotes_of_them() {
        let s = survey(&[concat!(
            r#"{"type":"user","toolUseResult":{"usage":{"output_tokens":5}}}"#,
            "\n",
            r#"{"type":"request","anything":{"usage":{"output_tokens":5}}}"#,
            "\n",
            r#"{"type":"user","message":{"content":"{\"output_tokens\":5}"}}"#,
        )]);
        assert_eq!((s.tool_figures, s.other_figures, s.known.len()), (1, 1, 0));
    }

    #[test]
    fn only_the_shape_of_a_public_model_name_is_shown() {
        for name in ["claude-opus-5-6", "claude-3-5-sonnet-20241022", "claude-opus-4-6[1m]"] {
            assert_eq!(model_name(Some(name)), name);
        }
        for name in ["claude-123456789012", "claude-20260101", "claude-opus-12345678", "claude-5-5-5-5-opus"]
        {
            assert_eq!(model_name(Some(name)), "other model");
        }
        assert_eq!(model_name(None), "other model");
    }

    #[test]
    fn a_number_too_large_for_a_version_is_not_shown() {
        for version in ["4111111111.1.1", "2.123456789.1", "2.1.123456789"] {
            assert_eq!(survey(&[&format!(r#"{{"type":"user","version":"{version}"}}"#)]).versions, None);
        }
    }

    #[test]
    fn an_answer_found_in_both_chains_belongs_to_the_main_one() {
        let main = answer("m", "r", 4);
        let side = main.replace(r#""type""#, r#""isSidechain":true,"type""#);
        for files in [[side.as_str(), &main], [&main, &side]] {
            let s = survey(&files);
            assert_eq!((s.sum(|a| !a.side).0, s.sum(|a| a.side).0), (1, 0));
        }
    }

    #[test]
    fn every_figure_counts_in_the_size_before_a_compaction() {
        let last = answer("m", "r", 100).replace(
            r#""input_tokens":1,"#,
            r#""input_tokens":100,"cache_read_input_tokens":100,"cache_creation_input_tokens":100,"#,
        );
        let compaction = |size: u64| {
            format!(
                r#"{{"type":"system","subtype":"compact_boundary","compactMetadata":{{"preTokens":{size}}}}}"#
            ) + "\n"
        };
        let s = survey(&[&(last.clone() + &compaction(400))]);
        assert_eq!((s.compactions_near, s.compactions_exact), (1, 1));
        let s = survey(&[&(last.clone() + &compaction(410))]);
        assert_eq!((s.compactions_near, s.compactions_exact), (1, 0));
        // Until the next answer, nothing says how large the context is.
        let s = survey(&[&(last + &compaction(400) + &compaction(400))]);
        assert_eq!((s.compactions_sized, s.compactions_near), (2, 1));
    }

    #[test]
    fn what_was_read_before_an_error_is_kept() {
        struct Broken;
        impl io::Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::ErrorKind::PermissionDenied.into())
            }
        }
        let text = answer("m", "r", 4);
        let mut s = Survey::default();
        assert!(s.read(BufReader::new(io::Read::chain(text.as_bytes(), Broken))).is_err());
        assert_eq!((s.known.len(), s.refused), (1, Refused::default()));
    }

    #[test]
    fn files_named_for_a_purpose_of_claude_code_are_counted() {
        assert_eq!(fixtures().purposes, [1, 0, 0]);
    }
}
