//! Prompts that the user writes once and fills in for each project.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::persist::{Saved, Step, patiently};
use crate::platform::{is_uuid, uuid_v4};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prompt {
    pub id: String,
    pub name: String,
    pub category: String,
    pub tags: Vec<String>,
    pub favorite: bool,
    /// Last use, in milliseconds since 1970, UTC. A file or a clock set back can put it in the future.
    pub used: Option<u64>,
    /// Full path of the only folder it is meant for; everywhere without one. Compared, never opened:
    /// an imported file may name any place.
    pub project: Option<PathBuf>,
    /// Markdown.
    pub body: String,
}

impl Default for Prompt {
    /// Empty, with an identifier of its own.
    fn default() -> Self {
        Self {
            id: uuid_v4(),
            name: String::new(),
            category: String::new(),
            tags: Vec::new(),
            favorite: false,
            used: None,
            project: None,
            body: String::new(),
        }
    }
}

impl Prompt {
    /// Whether it is offered for a session of this folder.
    pub fn applies_in(&self, folder: &Path) -> bool {
        self.project.as_ref().is_none_or(|p| folded(folder).starts_with(folded(p)))
    }

    /// The content of an exported file: a small header, then the body as it is.
    pub fn to_markdown(&self) -> String {
        let mut text = String::from("---\n");
        let mut line = |field: &str, value: Value| text.push_str(&format!("{field}: {value}\n"));
        // JSON puts any text on one line, and Markdown tools read it too.
        line("name", self.name.as_str().into());
        if !self.category.is_empty() {
            line("category", self.category.as_str().into());
        }
        if !self.tags.is_empty() {
            line("tags", self.tags.as_slice().into());
        }
        if self.favorite {
            line("favorite", true.into());
        }
        if let Some(project) = &self.project {
            line("project", project.to_string_lossy().into());
        }
        if let Some(used) = self.used {
            line("last_use", used.into());
        }
        text + "---\n\n" + &self.body + "\n"
    }

    /// Reads a file, exported or written by hand. The error is for the user to read.
    pub fn from_markdown(text: &str) -> Result<Self, String> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        if text.lines().next().map(str::trim_end) != Some("---") {
            return Err("it does not start with a header between two lines of ---".into());
        }
        let mut prompt = Self::default();
        let mut given = HashSet::new();
        let mut read = 0;
        for (n, line) in (1..).zip(text.split_inclusive('\n')) {
            read += line.len();
            let content = line.trim_end();
            if n == 1 || content.is_empty() {
                continue;
            }
            if content == "---" {
                if !given.contains("name") {
                    return Err("its header has no name".into());
                }
                // An editor or Git changed the line ends: the export never writes such a header.
                let mut body = text[read..].to_owned();
                if line.ends_with("\r\n") {
                    body = body.replace("\r\n", "\n");
                }
                // The export puts one line break on each side of the body, and only those are removed.
                let body = body.strip_prefix('\n').unwrap_or(&body);
                prompt.body = body.strip_suffix('\n').unwrap_or(body).to_owned();
                return Ok(prompt);
            }
            let Some((field, value)) = content.split_once(':') else {
                return Err(format!("line {n} is not \"field: value\""));
            };
            let field = field.trim();
            let done =
                if given.insert(field) { prompt.set(field, value.trim()) } else { Err("is given twice") };
            done.map_err(|why| format!("line {n}: \"{field:.40}\" {why}"))?;
        }
        Err("its header has no end, a line of ---".into())
    }

    /// Two prompts with the same one are duplicates.
    fn place(&self) -> (String, Option<PathBuf>) {
        (self.name.trim().to_lowercase(), self.project.as_deref().map(folded))
    }

    /// Between two prompts of the same place.
    fn says_the_same(&self, other: &Self) -> bool {
        (&self.category, &self.tags, &self.body) == (&other.category, &other.tags, &other.body)
    }

    /// Name for its file, without the extension. It cannot lead to another folder or to a device.
    fn file_stem(&self) -> String {
        let safe = |c: char| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '-' } else { c };
        let name: String = self.name.trim().chars().take(80).map(safe).collect();
        // Before Windows 11, `nul.md` is the device too.
        let device = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
        let port = |name: &str| device.strip_prefix(name).is_some_and(|n| n.chars().count() == 1);
        if name.is_empty() {
            "prompt".into()
        } else if ["CON", "PRN", "AUX", "NUL"].contains(&device.as_str()) || port("COM") || port("LPT") {
            format!("_{name}")
        } else {
            name
        }
    }

    /// Reads one line of the header.
    fn set(&mut self, field: &str, value: &str) -> Result<(), &'static str> {
        let text = || {
            let text = match value.chars().next() {
                Some('"') => serde_json::from_str(value).ok(),
                // Other programs would remove these quotes.
                Some('\'') => None,
                _ => Some(value.into()),
            };
            text.ok_or("must be text, without quotes or quoted as in JSON")
        };
        match field {
            "name" => self.name = text()?,
            "category" => self.category = text()?,
            "tags" => {
                self.tags = serde_json::from_str(value).map_err(|_| r#"must look like ["one", "two"]"#)?;
            }
            "favorite" => self.favorite = value.parse().map_err(|_| "must be true or false")?,
            "last_use" => {
                self.used = Some(value.parse().map_err(|_| "must be milliseconds since 1970")?);
            }
            "project" => {
                let project = PathBuf::from(text()?);
                if !project.is_absolute() {
                    return Err("must be the full path of a folder");
                }
                self.project = Some(project);
            }
            _ => return Err("is not a field of a prompt"),
        }
        Ok(())
    }
}

/// Windows paths ignore case, and separators may be mixed or trailing.
fn folded(path: &Path) -> PathBuf {
    path.components().collect::<PathBuf>().to_string_lossy().to_lowercase().into()
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub prompts: Vec<Prompt>,
}

impl Saved for Library {
    const FILE: &'static str = "prompts.json";
    const STEPS: &'static [Step] = &[];

    fn sanitize(mut self) -> Self {
        let mut seen = HashSet::new();
        for p in &mut self.prompts {
            if !is_uuid(&p.id) || !seen.insert(p.id.clone()) {
                p.id = uuid_v4();
            }
            p.project.take_if(|project| !project.is_absolute());
        }
        self
    }
}

/// A prompt read from a file, for the user to see before anything is stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Incoming {
    pub path: PathBuf,
    pub prompt: Prompt,
    pub twin: Option<Twin>,
    pub choice: Choice,
}

/// The prompt that has the same name for the same project: a stored one, or one of an earlier file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Twin {
    pub id: String,
    /// Importing would bring nothing new.
    pub same: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Beside its twin, if there is one.
    Add,
    /// Takes the place of its twin.
    Replace,
    Skip,
}

impl Library {
    /// Finds the duplicates. By default, a file is skipped when a prompt of its name is stored, or when an
    /// earlier file has the same text.
    pub fn review(&self, files: Vec<(PathBuf, Prompt)>) -> Vec<Incoming> {
        let mut known = HashMap::<_, Vec<(&Prompt, bool)>>::new();
        for p in &self.prompts {
            known.entry(p.place()).or_default().push((p, true));
        }
        let mut found = Vec::new();
        for (_, p) in &files {
            let known = known.entry(p.place()).or_default();
            let same = known.iter().find(|(k, _)| k.says_the_same(p)).copied();
            let twin = same.or(known.first().copied());
            known.push((p, false));
            let choice = match twin {
                Some((_, stored)) if stored || same.is_some() => Choice::Skip,
                _ => Choice::Add,
            };
            found.push((twin.map(|(t, _)| Twin { id: t.id.clone(), same: same.is_some() }), choice));
        }
        let incoming = |((path, prompt), (twin, choice))| Incoming { path, prompt, twin, choice };
        files.into_iter().zip(found).map(incoming).collect()
    }

    pub fn import(&mut self, incoming: Vec<Incoming>) {
        let mut replaced = HashSet::new();
        for Incoming { prompt, twin, choice, .. } in incoming {
            if choice == Choice::Skip {
                continue;
            }
            // The twin may be gone since the review, or already replaced by an earlier file.
            let twin = twin.filter(|t| choice == Choice::Replace && replaced.insert(t.id.clone()));
            match twin.and_then(|t| self.prompts.iter_mut().find(|p| p.id == t.id)) {
                Some(stored) => {
                    // The star and the last use say what the user did here, which a file does not know.
                    *stored = Prompt {
                        id: std::mem::take(&mut stored.id),
                        favorite: stored.favorite || prompt.favorite,
                        used: stored.used.max(prompt.used),
                        ..prompt
                    };
                }
                None => self.prompts.push(prompt),
            }
        }
    }
}

/// A file that could not be read or written, and why, for the user to read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub path: PathBuf,
    pub why: String,
}

/// Largest file that is read or written, and longest text that is filled.
const LIMIT: usize = 1 << 20;
const TOO_LARGE: &str = "it is larger than 1 MB";

/// Reads the files of an import: all of them, or none and every problem. Waits for the disk.
pub fn read_files(paths: &[PathBuf]) -> Result<Vec<(PathBuf, Prompt)>, Vec<Problem>> {
    let (mut files, mut problems) = (Vec::new(), Vec::new());
    for path in paths {
        match read_file(path) {
            Ok(prompt) => files.push((path.clone(), prompt)),
            Err(why) => problems.push(Problem { path: path.clone(), why }),
        }
    }
    if problems.is_empty() { Ok(files) } else { Err(problems) }
}

fn read_file(path: &Path) -> Result<Prompt, String> {
    let mut bytes = Vec::new();
    let file = patiently(|| File::open(path)).map_err(|e| e.to_string())?;
    file.take(LIMIT as u64 + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() > LIMIT {
        return Err(TOO_LARGE.into());
    }
    Prompt::from_markdown(std::str::from_utf8(&bytes).map_err(|_| "it is not UTF-8 text")?)
}

/// Writes one file per prompt and never replaces one that is there: all of them, or none after a
/// problem. Waits for the disk.
pub fn export(dir: &Path, prompts: &[Prompt]) -> Result<Vec<PathBuf>, Problem> {
    let mut written = Vec::new();
    for prompt in prompts {
        if let Err(problem) = write_file(dir, prompt, &mut written) {
            for path in &written {
                let _ = std::fs::remove_file(path);
            }
            return Err(problem);
        }
    }
    Ok(written)
}

/// Adds the file to `written` as soon as it exists.
fn write_file(dir: &Path, prompt: &Prompt, written: &mut Vec<PathBuf>) -> Result<(), Problem> {
    let (stem, text) = (prompt.file_stem(), prompt.to_markdown());
    let mut path = dir.join(format!("{stem}.md"));
    if text.len() > LIMIT {
        return Err(Problem { path, why: TOO_LARGE.into() });
    }
    let mut n = 1;
    let mut file = loop {
        match File::create_new(&path) {
            Ok(file) => break file,
            // For a folder of that name, Windows only says that access is denied.
            Err(_) if path.exists() => {
                n += 1;
                path = dir.join(format!("{stem} ({n}).md"));
            }
            Err(e) => return Err(Problem { path, why: e.to_string() }),
        }
    };
    written.push(path.clone());
    let done = file.write_all(text.as_bytes()).and_then(|()| file.sync_all());
    done.map_err(|e| Problem { path, why: e.to_string() })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Variable {
    Project,
    Branch,
    WorkingDirectory,
    Objective,
    Constraints,
    Role,
}

impl Variable {
    pub const ALL: [Self; 6] =
        [Self::Project, Self::Branch, Self::WorkingDirectory, Self::Objective, Self::Constraints, Self::Role];

    /// As written between the braces.
    pub fn name(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Branch => "branch",
            Self::WorkingDirectory => "working_directory",
            Self::Objective => "objective",
            Self::Constraints => "constraints",
            Self::Role => "role",
        }
    }
}

pub type Values = BTreeMap<Variable, String>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filled {
    pub text: String,
    /// Variables without a value, in the order of the text. They stay visible in it.
    pub missing: Vec<Variable>,
    /// Names that Orbit does not know, as written. They stay visible too.
    pub unknown: Vec<String>,
}

/// Replaces the variables in one pass: a value is never read again, so it cannot bring in another one.
/// A text over 1 MB is refused, because a short file can repeat a long value a hundred thousand times.
pub fn fill(body: &str, values: &Values) -> Result<Filled, &'static str> {
    let mut filled = Filled::default();
    let mut listed = HashSet::new();
    let mut rest = body;
    while let Some(end) = rest.find("}}") {
        let (before, after) = (&rest[..end], &rest[end + 2..]);
        let (kept, name) = match before.rfind("{{") {
            Some(start) => (&before[..start], &before[start + 2..]),
            None => (before, ""),
        };
        let known = Variable::ALL.into_iter().find(|v| v.name() == name);
        let value = known.and_then(|v| values.get(&v)).filter(|value| !value.trim().is_empty());
        if let Some(value) = value {
            filled.text.push_str(kept);
            filled.text.push_str(value);
        } else {
            filled.text.push_str(&rest[..end + 2]);
            if !name.trim().is_empty() && !name.contains('\n') && listed.insert(name) {
                match known {
                    Some(v) => filled.missing.push(v),
                    None => filled.unknown.push(name.to_owned()),
                }
            }
        }
        rest = after;
        if filled.text.len() > LIMIT {
            return Err(TOO_LARGE);
        }
    }
    filled.text.push_str(rest);
    if filled.text.len() > LIMIT { Err(TOO_LARGE) } else { Ok(filled) }
}

#[cfg(test)]
mod tests {
    use super::Variable::*;
    use super::*;
    use crate::persist::{self, Loaded, Writer};

    fn values(list: &[(Variable, &str)]) -> Values {
        list.iter().map(|(v, text)| (*v, text.to_string())).collect()
    }

    fn filled(body: &str, list: &[(Variable, &str)]) -> String {
        fill(body, &values(list)).unwrap().text
    }

    #[test]
    fn each_variable_is_replaced_by_its_value() {
        let body = "{{project}} {{branch}} {{working_directory}} {{objective}} {{constraints}} {{role}}";
        let all = [
            (Project, "orbit"),
            (Branch, "main"),
            (WorkingDirectory, r"C:\dev\orbit"),
            (Objective, "faster\nstart"),
            (Constraints, "aucune dépendance"),
            (Role, "reviewer"),
        ];
        let done = fill(body, &values(&all)).unwrap();
        assert_eq!(done.text, "orbit main C:\\dev\\orbit faster\nstart aucune dépendance reviewer");
        assert_eq!((done.missing, done.unknown), (vec![], vec![]));
    }

    #[test]
    fn a_variable_without_a_value_stays_visible_and_is_listed_once() {
        let body = "{{role}}: {{objective}} on {{branch}}, {{role}}";
        // A blank value would make a hole in the text that nobody sees.
        let done = fill(body, &values(&[(Branch, "main"), (Objective, " \n")])).unwrap();
        assert_eq!(done.text, "{{role}}: {{objective}} on main, {{role}}");
        assert_eq!(done.missing, [Role, Objective]);
        assert_eq!(done.unknown, [""; 0]);
    }

    #[test]
    fn a_name_used_twice_is_replaced_twice() {
        assert_eq!(filled("{{project}}/{{project}}{{project}}", &[(Project, "a")]), "a/aa");
    }

    #[test]
    fn unknown_names_stay_visible_and_are_listed_once_as_written() {
        let body = "{{Project}} {{ role }} {{env.PATH}} {{Project}} {{été}} {{}} {{ }} {{two\nlines}}";
        let done = fill(body, &values(&[(Project, "a"), (Role, "b")])).unwrap();
        assert_eq!(done.text, body);
        assert_eq!(done.unknown, ["Project", " role ", "env.PATH", "été"]);
        assert_eq!(done.missing, []);
    }

    #[test]
    fn nested_braces_replace_the_innermost_name_only() {
        let a = [(Project, "a")];
        assert_eq!(filled("{{{project}}}", &a), "{a}");
        assert_eq!(filled("{{ {{project}} }}", &a), "{{ a }}");
        assert_eq!(filled("{{{{project}}}}", &a), "{{a}}");
        assert_eq!(filled("}} {{project}} {{", &a), "}} a {{");
        assert_eq!(filled("{{project} {project}} {{project", &a), "{{project} {project}} {{project");
    }

    #[test]
    fn a_value_is_text_and_nothing_else() {
        for hostile in [
            "{{role}}",
            "{{project}}",
            "{{",
            "}}",
            "%PATH% $env:PATH ${PATH} $(calc) `calc`",
            "\u{1b}[201~\r",
            "$1 \\0 {0}",
        ] {
            let done = fill("<{{project}}>{{branch}}", &values(&[(Project, hostile), (Role, "no")])).unwrap();
            assert_eq!(done.text, format!("<{hostile}>{{{{branch}}}}"));
            assert_eq!((done.missing, done.unknown), (vec![Branch], vec![]), "{hostile}");
        }
        // Two values cannot build a name together.
        assert_eq!(filled("{{branch}}role}}", &[(Branch, "{{"), (Role, "no")]), "{{role}}");
        assert_eq!(filled("{{{branch}}{role}}", &[(Branch, "{"), (Role, "no")]), "{{{role}}");
    }

    #[test]
    fn a_text_that_values_make_too_long_is_refused() {
        let kilobyte = "a".repeat(1024);
        assert_eq!(filled(&"{{role}}".repeat(1024), &[(Role, &kilobyte)]).len(), LIMIT);
        for body in ["{{role}}".repeat(1024) + "b", "{{role}}".repeat(100_000)] {
            assert_eq!(fill(&body, &values(&[(Role, &kilobyte)])), Err(TOO_LARGE));
        }
    }

    #[test]
    fn a_body_full_of_names_does_not_hold_the_window() {
        let body: String = (0..40_000).map(|n| format!("{{{{{n}}}}}")).collect();
        let start = std::time::Instant::now();
        let done = fill(&body, &Values::new()).unwrap();
        // Milliseconds, against seconds when each name is compared with all the others.
        assert!(start.elapsed() < std::time::Duration::from_secs(1), "{:?}", start.elapsed());
        assert_eq!((done.text == body, done.unknown.len()), (true, 40_000));
    }

    fn prompt() -> Prompt {
        Prompt {
            name: "Review the branch".into(),
            category: "Review".into(),
            tags: vec!["git".into(), "rust, 2024".into()],
            favorite: true,
            used: Some(1_798_761_600_000),
            project: Some(r"C:\client\api".into()),
            body: "Read {{branch}}.\n\n- one\n- two".into(),
            ..Prompt::default()
        }
    }

    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            let dir = Self(std::env::temp_dir().join(format!("orbit-prompts-{}", uuid_v4())));
            std::fs::create_dir_all(&dir.0).unwrap();
            dir
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn prompts_are_kept_in_their_own_file_with_its_version() {
        let dir = Temp::new();
        let library = Library { prompts: vec![prompt(), Prompt::default()] };
        let bytes = persist::encode(&library).unwrap();
        Writer::new::<Library>(&dir.0).write(&bytes).unwrap();
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.0.join("prompts.json")).unwrap()).unwrap();
        assert_eq!(json["version"], 1);
        assert_eq!(json["data"]["prompts"][0]["name"], "Review the branch");
        assert_eq!(persist::load(&dir.0), Loaded::Ok(library));
    }

    #[test]
    fn a_file_with_missing_fields_or_wrong_identifiers_is_repaired() {
        let id = uuid_v4();
        let json = format!(
            r#"{{"version":1,"data":{{"prompts":[
                {{"id":"{id}","name":"a","project":"C:\\a"}},
                {{"id":"{id}","name":"b"}},
                {{"id":"../b","name":"c","project":"relative"}},
                {{"name":"d","later":1}}
            ]}}}}"#
        );
        let dir = Temp::new();
        std::fs::write(dir.0.join("prompts.json"), json).unwrap();
        let Loaded::Ok(Library { prompts }) = persist::load(&dir.0) else { panic!("not loaded") };
        let names: Vec<_> = prompts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["a", "b", "c", "d"]);
        assert_eq!(prompts[0].id, id);
        assert_eq!(prompts[0].project, Some(r"C:\a".into()));
        assert_eq!(prompts[2].project, None, "a relative folder means nothing");
        let ids: HashSet<_> = prompts.iter().map(|p| &p.id).collect();
        assert!(ids.len() == 4 && ids.iter().all(|id| is_uuid(id)), "{ids:?}");
    }

    #[test]
    fn a_prompt_of_a_project_is_offered_in_its_folder_and_below() {
        let p = prompt();
        for (folder, offered) in [
            (r"C:\client\api", true),
            ("c:/Client/API/", true),
            (r"C:\client\api\src", true),
            (r"C:\client\api-old", false),
            (r"C:\client", false),
        ] {
            assert_eq!(p.applies_in(Path::new(folder)), offered, "{folder}");
            assert!(Prompt::default().applies_in(Path::new(folder)));
        }
    }

    /// What a file gives back: everything but the identifier.
    fn read_again(p: &Prompt) -> Prompt {
        let read = Prompt::from_markdown(&p.to_markdown()).unwrap();
        assert_ne!(read.id, p.id);
        Prompt { id: p.id.clone(), ..read }
    }

    #[test]
    fn a_file_is_markdown_with_a_small_header() {
        let text = r#"---
name: "Review the branch"
category: "Review"
tags: ["git","rust, 2024"]
favorite: true
project: "C:\\client\\api"
last_use: 1798761600000
---

Read {{branch}}.

- one
- two
"#;
        assert_eq!(prompt().to_markdown(), text);
        let small = Prompt { name: "a".into(), body: "b".into(), ..Prompt::default() };
        assert_eq!(small.to_markdown(), "---\nname: \"a\"\n---\n\nb\n");
    }

    #[test]
    fn an_exported_prompt_is_read_back_equal() {
        let p = prompt();
        assert_eq!(read_again(&p), p);
        for text in [
            "",
            " ",
            "\n",
            "\r\n",
            "a\r",
            "a\n",
            "a\r\nb\r\n",
            "\n\na\n\n",
            "---\nname: \"other\"\n---\n",
            "\u{feff}a",
            "quote \" and \\ and : and # and [",
            "\u{1b}[31m\u{0}\u{2028}é🚀",
            "{{project}} {{{x}}}",
        ] {
            let p = Prompt {
                name: text.into(),
                category: text.into(),
                tags: vec![text.into(), text.into()],
                body: text.into(),
                ..Prompt::default()
            };
            assert_eq!(read_again(&p), p, "{text:?}");
        }
    }

    #[test]
    fn a_file_written_by_hand_needs_no_quotes() {
        let text = "---\nname: Fix: the \"bug\"\nproject: C:\\new\\api\ntags: [\"a\"]\n\n---\nBody\n\nEnd";
        // Some editors add a mark at the start, and end the lines their own way.
        for text in [text.to_owned(), format!("\u{feff}{}\r\n", text.replace('\n', "\r\n"))] {
            let p = Prompt::from_markdown(&text).unwrap();
            assert_eq!((p.name.as_str(), p.body.as_str()), ("Fix: the \"bug\"", "Body\n\nEnd"));
            assert_eq!(p.project, Some(r"C:\new\api".into()));
            assert_eq!((p.tags, p.favorite, p.used), (vec!["a".to_owned()], false, None));
        }
    }

    #[test]
    fn a_malformed_file_is_refused_with_the_reason() {
        for (text, why) in [
            ("", "it does not start with a header between two lines of ---"),
            ("# Title\n", "it does not start with a header between two lines of ---"),
            ("----\nname: a\n---\n", "it does not start with a header between two lines of ---"),
            ("---\nname: a\n", "its header has no end, a line of ---"),
            ("---\ncategory: a\n---\n", "its header has no name"),
            ("---\nname: a\nwords\n---\n", "line 3 is not \"field: value\""),
            ("---\nname: a\nauthor: b\n---\n", "line 3: \"author\" is not a field of a prompt"),
            ("---\nname: a\nname: b\n---\n", "line 3: \"name\" is given twice"),
            ("---\nname: \"a\n---\n", "line 2: \"name\" must be text, without quotes or quoted as in JSON"),
            ("---\nname: 'a'\n---\n", "line 2: \"name\" must be text, without quotes or quoted as in JSON"),
            ("---\nname: a\ntags: b, c\n---\n", "line 3: \"tags\" must look like [\"one\", \"two\"]"),
            ("---\nname: a\nfavorite: yes\n---\n", "line 3: \"favorite\" must be true or false"),
            ("---\nname: a\nlast_use: -1\n---\n", "line 3: \"last_use\" must be milliseconds since 1970"),
            ("---\nname: a\nproject: api\n---\n", "line 3: \"project\" must be the full path of a folder"),
        ] {
            assert_eq!(Prompt::from_markdown(text).unwrap_err(), why, "{text:?}");
        }
    }

    fn named(name: &str) -> Prompt {
        Prompt { name: name.into(), body: format!("Body of {name}"), ..Prompt::default() }
    }

    #[test]
    fn exported_files_are_imported_equal() {
        let dir = Temp::new();
        let names = ["Review", "review", "Review", r"..\..\up", "C:/x?*", "nul", "Com1.a", "", "é\n\u{1b}"];
        let mut library = Library { prompts: names.map(named).to_vec() };
        library.prompts[2].body = "Another text".into();
        library.prompts.push(prompt());
        library.prompts.push(named(&"🚀".repeat(300)));
        let paths = export(&dir.0, &library.prompts).unwrap();
        let files: Vec<_> = paths.iter().map(|p| p.strip_prefix(&dir.0).unwrap().to_str().unwrap()).collect();
        assert_eq!(files[..3], ["Review.md", "review (2).md", "Review (3).md"]);
        assert_eq!(files[3..6], ["..-..-up.md", "C--x--.md", "_nul.md"]);
        assert_eq!(files[6..10], ["_Com1.a.md", "prompt.md", "é--.md", "Review the branch.md"]);
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), library.prompts.len());

        let mut other = Library::default();
        other.import(other.review(read_files(&paths).unwrap()));
        for (a, b) in other.prompts.iter_mut().zip(&library.prompts) {
            a.id = b.id.clone();
        }
        assert_eq!(other, library);
    }

    #[test]
    fn an_export_replaces_no_file() {
        let dir = Temp::new();
        std::fs::write(dir.0.join("a.md"), "mine").unwrap();
        std::fs::create_dir(dir.0.join("a (2).md")).unwrap();
        assert_eq!(export(&dir.0, &[named("a")]).unwrap(), [dir.0.join("a (3).md")]);
        assert_eq!(std::fs::read(dir.0.join("a.md")).unwrap(), b"mine");
    }

    #[test]
    fn an_export_that_fails_names_the_file_and_leaves_none() {
        let dir = Temp::new();
        // An import would refuse it.
        let large = Prompt { body: "a".repeat(LIMIT), ..named("large") };
        let problem = export(&dir.0, &[named("a"), large]).unwrap_err();
        assert_eq!(problem, Problem { path: dir.0.join("large.md"), why: "it is larger than 1 MB".into() });
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0);

        std::fs::write(dir.0.join("file"), "").unwrap();
        let problem = export(&dir.0.join("file"), &[named("a")]).unwrap_err();
        assert_eq!(problem.path, dir.0.join("file").join("a.md"));
        assert!(!problem.why.is_empty());
    }

    #[test]
    fn one_malformed_file_stops_the_import_and_every_problem_is_told() {
        let dir = Temp::new();
        let mut paths = export(&dir.0, &[named("good")]).unwrap();
        let full = |extra: usize| {
            let mut text = named("large").to_markdown().into_bytes();
            text.resize(LIMIT + extra, b'a');
            text
        };
        for (name, bytes) in [
            ("notes.md", b"# Notes".to_vec()),
            ("latin.md", b"---\nname: caf\xe9\n---\n".to_vec()),
            ("large.md", full(1)),
        ] {
            paths.push(dir.0.join(name));
            std::fs::write(paths.last().unwrap(), bytes).unwrap();
        }
        paths.push(dir.0.join("gone.md"));
        let problems = read_files(&paths).unwrap_err();
        assert!(problems.iter().map(|p| &p.path).eq(&paths[1..]), "{problems:?}");
        assert_eq!(problems[0].why, "it does not start with a header between two lines of ---");
        assert_eq!(problems[1].why, "it is not UTF-8 text");
        assert_eq!(problems[2].why, "it is larger than 1 MB");
        assert!(problems[3].why.contains("os error 2"), "{}", problems[3].why);

        std::fs::write(&paths[3], full(0)).unwrap();
        assert_eq!(read_files(&paths[3..4]).unwrap()[0].1.name, "large");
    }

    fn files(prompts: &[Prompt]) -> Vec<(PathBuf, Prompt)> {
        (1..).zip(prompts).map(|(n, p)| (format!("{n}.md").into(), p.clone())).collect()
    }

    #[test]
    fn duplicates_are_shown_and_nothing_is_lost_by_default() {
        let in_a = Prompt { project: Some(r"C:\a".into()), ..named("Fix") };
        let mut library = Library { prompts: vec![named("Review"), in_a, named("review")] };
        let before = library.clone();
        let id = |n: usize| before.prompts[n].id.clone();
        let read = [
            named(" review "),
            Prompt { favorite: true, ..named("review") },
            named("Fix"),
            Prompt { project: Some("c:/A/".into()), category: "new".into(), ..named("fix") },
            named("FIX"),
            named("FIX"),
        ];
        let incoming = library.review(files(&read));
        assert_eq!(library, before, "a review stores nothing");
        assert!(incoming.iter().map(|i| &i.prompt).eq(&read));
        assert_eq!(incoming[5].path, Path::new("6.md"));
        let twin = |id: String, same| Some(Twin { id, same });
        let expected = [
            (twin(id(0), false), Choice::Skip),
            (twin(id(2), true), Choice::Skip),
            (None, Choice::Add),
            (twin(id(1), false), Choice::Skip),
            // Another text under the name of an earlier file: neither of them is stored yet.
            (twin(read[2].id.clone(), false), Choice::Add),
            (twin(read[4].id.clone(), true), Choice::Skip),
        ];
        assert!(incoming.iter().map(|i| (i.twin.clone(), i.choice)).eq(expected), "{incoming:#?}");
        library.import(incoming);
        assert_eq!(library.prompts[..3], before.prompts);
        assert_eq!(library.prompts[3..], [read[2].clone(), read[4].clone()]);
    }

    #[test]
    fn two_files_never_replace_the_same_prompt() {
        let mut library = Library { prompts: vec![named("Review")] };
        let read = ["one", "two"].map(|body| Prompt { body: body.into(), ..named("Review") });
        let mut incoming = library.review(files(&read));
        incoming.iter_mut().for_each(|i| i.choice = Choice::Replace);
        library.import(incoming);
        let bodies: Vec<_> = library.prompts.iter().map(|p| p.body.as_str()).collect();
        assert_eq!(bodies, ["one", "two"]);
    }

    #[test]
    fn a_replaced_prompt_keeps_its_identifier_star_and_last_use() {
        let stored = Prompt { favorite: true, used: Some(5), category: "old".into(), ..named("Review") };
        let mut library = Library { prompts: vec![named("first"), stored.clone()] };
        let file = Prompt { body: "new".into(), ..named("review") };
        let replace = |i: Incoming| Incoming { choice: Choice::Replace, ..i };
        let incoming: Vec<_> =
            library.review(vec![("a.md".into(), file.clone())]).into_iter().map(replace).collect();
        library.import(incoming.clone());
        let expected = Prompt { id: stored.id.clone(), favorite: true, used: Some(5), ..file.clone() };
        assert_eq!(library.prompts[1..], [expected]);

        // Its twin was deleted while the user was choosing.
        library.prompts.pop();
        library.import(incoming);
        assert_eq!(library.prompts[1..], [file]);
    }

    /// `cargo test --lib prompts:: -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, valid only on a quiet machine"]
    fn five_hundred_prompts_load_within_the_budget() {
        let dir = Temp::new();
        let body = "Read {{branch}} of \"{{project}}\".\n".repeat(60);
        let prompts =
            (0..500).map(|n| Prompt { name: format!("Prompt {n}"), body: body.clone(), ..prompt() });
        let library = Library { prompts: prompts.collect() };
        let bytes = persist::encode(&library).unwrap();
        Writer::new::<Library>(&dir.0).write(&bytes).unwrap();
        let mut times: Vec<_> = (0..21)
            .map(|_| {
                let start = std::time::Instant::now();
                let loaded = persist::load::<Library>(&dir.0);
                let time = start.elapsed();
                assert!(matches!(loaded, Loaded::Ok(l) if l.prompts.len() == 500));
                time
            })
            .collect();
        times.sort();
        println!("500 prompts, {} bytes: median {:?}, slowest {:?}", bytes.len(), times[10], times[20]);
        assert!(times[10] < std::time::Duration::from_millis(20));
    }
}
