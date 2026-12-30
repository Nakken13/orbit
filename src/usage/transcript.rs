//! One line of a Claude Code transcript: its numbers and identifiers, never its text.
//!
//! The format is internal to Claude Code. What it was found to be: `docs/orbit-2/ARCHITECTURE_PLAN.md`,
//! section Token sources.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::error::Category;
use serde_json::value::RawValue;

use super::date;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "[u64; 4]", into = "[u64; 4]")]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_creation: u64,
}

impl From<[u64; 4]> for Tokens {
    fn from([input, output, cache_read, cache_creation]: [u64; 4]) -> Self {
        Self { input, output, cache_read, cache_creation }
    }
}

impl From<Tokens> for [u64; 4] {
    fn from(t: Tokens) -> Self {
        [t.input, t.output, t.cache_read, t.cache_creation]
    }
}

impl Tokens {
    pub fn add(&mut self, o: Self) {
        *self = self.zip(o, u64::saturating_add);
    }

    /// Lines of one answer may differ while it is written: the largest figures are the final ones.
    pub fn largest(self, o: Self) -> Self {
        self.zip(o, u64::max)
    }

    pub fn minus(self, o: Self) -> Self {
        self.zip(o, u64::saturating_sub)
    }

    /// What the next request sends again, as the hook documentation defines `context_tokens`.
    pub fn context(self) -> u64 {
        <[u64; 4]>::from(self).into_iter().fold(0, u64::saturating_add)
    }

    fn zip(self, o: Self, f: fn(u64, u64) -> u64) -> Self {
        let (a, b) = (<[u64; 4]>::from(self), <[u64; 4]>::from(o));
        std::array::from_fn::<_, 4, _>(|i| f(a[i], b[i])).into()
    }
}

/// One line about an answer of the model. An answer has several, and may be copied to other files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// Hash of the identifier of the message, the same for all its lines and copies.
    pub id: u64,
    /// Milliseconds since 1970.
    pub at: u64,
    pub model: String,
    /// Made by a subagent.
    pub side: bool,
    pub tokens: Tokens,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Answer(Answer),
    /// The conversation was replaced by a summary.
    Compaction,
    Other,
}

/// Why a line is not counted. The parser's own message is dropped, because it quotes the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotJson,
    /// Maybe an answer, in a form that Orbit does not know.
    UnknownShape,
}

/// What is read of a line. The parser steps over every other field without keeping it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line<'a> {
    #[serde(rename = "type")]
    kind: Option<String>,
    subtype: Option<String>,
    timestamp: Option<String>,
    cwd: Option<String>,
    is_sidechain: Option<bool>,
    /// Looked into for answers only.
    #[serde(borrow)]
    message: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    model: Option<String>,
    usage: Option<Usage>,
}

/// Every figure must be there: a missing one is unknown, not zero.
#[derive(Deserialize)]
struct Usage {
    input_tokens: u64,
    output_tokens: u64,
    cache_read_input_tokens: u64,
    cache_creation_input_tokens: u64,
}

/// The entry, and the name of the folder where Claude Code worked.
pub fn read(line: &[u8]) -> Result<(Entry, Option<String>), Refusal> {
    let line: Line = serde_json::from_slice(line).map_err(refusal)?;
    let entry = match line.kind.as_deref() {
        Some("assistant") => answer(&line)?,
        Some("system") if line.subtype.as_deref() == Some("compact_boundary") => Entry::Compaction,
        _ => Entry::Other,
    };
    let folder = line.cwd.as_deref().and_then(|c| Path::new(c).file_name()?.to_str());
    // Windows has no longer names.
    let folder = folder.filter(|f| f.chars().count() <= 255);
    Ok((entry, folder.map(str::to_owned)))
}

fn answer(line: &Line) -> Result<Entry, Refusal> {
    let message = line.message.ok_or(Refusal::UnknownShape)?;
    let m: Message = serde_json::from_str(message.get()).map_err(refusal)?;
    // An error of Claude Code itself, written in the name of the model.
    if m.model.as_deref() == Some("<synthetic>") {
        return Ok(Entry::Other);
    }
    let (Some(id), Some(u)) = (m.id, m.usage) else { return Err(Refusal::UnknownShape) };
    Ok(Entry::Answer(Answer {
        id: hash(id.as_bytes()),
        at: line.timestamp.as_deref().and_then(date::parse).ok_or(Refusal::UnknownShape)?,
        model: m.model.as_deref().and_then(name).unwrap_or("unknown model").to_owned(),
        side: line.is_sidechain == Some(true),
        tokens: [u.input_tokens, u.output_tokens, u.cache_read_input_tokens, u.cache_creation_input_tokens]
            .into(),
    }))
}

fn refusal(e: serde_json::Error) -> Refusal {
    if e.classify() == Category::Data { Refusal::UnknownShape } else { Refusal::NotJson }
}

/// A name made by a program, never a sentence, nor the path of a model on this computer.
fn name(text: &str) -> Option<&str> {
    let text = match text.strip_prefix("arn:") {
        // The account number of a cloud provider comes before the slash.
        Some(resource) => resource.rsplit_once('/')?.1,
        None => text,
    };
    let valid = |b: u8| b.is_ascii_alphanumeric() || b"-_.:@/[]".contains(&b);
    let is_name = text.len() <= 96
        && text.bytes().all(valid)
        && text.starts_with(|c: char| c.is_ascii_alphanumeric())
        && text.as_bytes().get(1) != Some(&b':');
    is_name.then_some(text)
}

/// The same for every version of Orbit, because it is saved (FNV-1a).
pub fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = r#"{"type":"assistant","timestamp":"2026-01-01T00:00:01.000Z","cwd":"C:\\work\\orbit",
        "isSidechain":false,"requestId":"r","message":{"id":"m","model":"claude-opus-5-6","content":"PRIVATE",
        "usage":{"input_tokens":1,"output_tokens":2,"cache_read_input_tokens":3,"cache_creation_input_tokens":4}}}"#;

    fn entry(line: &str) -> Entry {
        read(line.as_bytes()).unwrap().0
    }

    /// `ANSWER` with a part replaced, which must be there.
    fn with(from: &str, to: &str) -> String {
        assert!(ANSWER.contains(from), "{from}");
        ANSWER.replace(from, to)
    }

    #[test]
    fn an_answer_gives_its_figures_and_identifiers() {
        let want = Answer {
            id: hash(b"m"),
            at: 1_767_225_601_000,
            model: "claude-opus-5-6".into(),
            side: false,
            tokens: [1, 2, 3, 4].into(),
        };
        assert_eq!(read(ANSWER.as_bytes()), Ok((Entry::Answer(want.clone()), Some("orbit".into()))));
        let side = with(r#""isSidechain":false"#, r#""isSidechain":true"#);
        assert_eq!(entry(&side), Entry::Answer(Answer { side: true, ..want }));
    }

    #[test]
    fn an_answer_in_another_form_is_refused_instead_of_counted_as_zero() {
        for line in [
            with(r#""input_tokens":1"#, r#""input_tokens":"PRIVATE""#),
            with(r#""input_tokens":1"#, r#""tokens_in":1"#),
            with(r#","cache_read_input_tokens":3"#, ""),
            with(r#""cache_creation_input_tokens":4"#, r#""cache_creation_input_tokens":null"#),
            with(r#""usage""#, r#""used""#),
            with(r#""id":"m","#, ""),
            with("2026-01-01T00:00:01.000Z", "PRIVATE"),
            r#"{"type":"assistant"}"#.into(),
            r#"{"type":5}"#.into(),
            "[]".into(),
        ] {
            assert_eq!(read(line.as_bytes()), Err(Refusal::UnknownShape), "{line}");
        }
        for line in [r#"{"type":"assistant","mess"#, "PRIVATE", "", "{\"type\":\"\u{0}\"}"] {
            assert_eq!(read(line.as_bytes()), Err(Refusal::NotJson), "{line}");
        }
    }

    #[test]
    fn other_lines_are_neither_answers_nor_refused() {
        for line in [
            r#"{"type":"user","message":{"role":"user","content":"PRIVATE"}}"#,
            r#"{"type":"system","subtype":"something"}"#,
            r#"{"type":"user","toolUseResult":{"usage":{"output_tokens":5}}}"#,
            r#"{"type":"a new kind","message":"PRIVATE"}"#,
        ] {
            assert_eq!(entry(line), Entry::Other, "{line}");
        }
        // Claude Code writes its own errors in the name of the model.
        assert_eq!(entry(&with("claude-opus-5-6", "<synthetic>")), Entry::Other);
        let boundary = r#"{"type":"system","subtype":"compact_boundary","compactMetadata":{"preTokens":9}}"#;
        assert_eq!(entry(boundary), Entry::Compaction);
    }

    #[test]
    fn a_model_name_that_is_a_text_is_not_kept() {
        for name in [
            "PRIVATE words",
            "",
            &"x".repeat(97),
            "a\\nb",
            "/home/PRIVATE/x.gguf",
            "C:/PRIVATE/x",
            "../PRIVATE",
        ] {
            let Entry::Answer(a) = entry(&with("claude-opus-5-6", name)) else { panic!("{name}") };
            assert_eq!(a.model, "unknown model");
        }
        for name in
            ["us.anthropic.claude-opus-4-6-v1:0[1m]", "anthropic/claude-opus-5-6", "claude-opus-4-6@20260101"]
        {
            let Entry::Answer(a) = entry(&with("claude-opus-5-6", name)) else { panic!("{name}") };
            assert_eq!(a.model, name);
        }
        // The account number of a cloud provider comes before the slash.
        for (arn, want) in [
            (
                "arn:aws:bedrock:us-east-1:123456789012:inference-profile/us.anthropic.claude-opus-5-v1:0",
                "us.anthropic.claude-opus-5-v1:0",
            ),
            ("arn:aws:bedrock:us-east-1:123456789012", "unknown model"),
        ] {
            let Entry::Answer(a) = entry(&with("claude-opus-5-6", arn)) else { panic!("{arn}") };
            assert_eq!(a.model, want);
        }
    }

    #[test]
    fn only_the_name_of_the_folder_is_kept() {
        let folder = |cwd: &str| read(with("C:\\\\work\\\\orbit", cwd).as_bytes()).unwrap().1;
        assert_eq!(folder("/home/someone/site"), Some("site".into()));
        assert_eq!(folder("C:\\\\"), None);
        assert_eq!(folder(""), None);
        assert_eq!(folder(&"é".repeat(255)), Some("é".repeat(255)));
        assert_eq!(folder(&"x".repeat(256)), None);
    }

    #[test]
    fn hashes_never_change_between_versions() {
        // Published values of FNV-1a, 64 bits.
        assert_eq!(hash(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(hash(b"foobar"), 0x8594_4171_f739_67e8);
    }
}
