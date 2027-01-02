use serde_json::{Value, json};

use super::*;
use crate::geometry::Rect;
use crate::model::Kind;
use crate::objects::board::Card;
use crate::objects::{Board, Checklist, Content, Document, Text, TextSize};

const CONVERSATION: &str = "c3a1f0de-1111-4222-8333-444455556666";
const SECRET: &str = "sk-very-secret";

fn session(name: &str, folder: Option<&str>) -> Session {
    let mut s =
        Session::new(name, Kind::Claude, folder.map(PathBuf::from), Rect::new(0.0, 0.0, 700.0, 400.0));
    s.role = Some(format!("{name} role"));
    s.model = Some("opus".into());
    s.effort = Some("high".into());
    s.instructions = Some("Small commits".into());
    s.prompt = Some("Begin".into());
    s.args = vec!["--add-dir".into(), "docs".into()];
    s.conversation = Some(CONVERSATION.into());
    s.env.insert("API_KEY".into(), SECRET.into());
    s
}

/// Two terminals in a group, one outside, and a note.
fn project() -> Workspace {
    let mut w = Workspace::new("Shop");
    w.sessions = vec![
        session("web", Some(r"C:\work\shop\web")),
        session("api", Some(r"C:\work\shop\services\api")),
        session("root", Some(r"C:\Work\shop")),
    ];
    w.sessions[1].rect.x = 800.0;
    w.sessions[2].rect.x = 1600.0;
    w.sessions[2].kind = Kind::PowerShell;
    w.sessions[2].args.clear();
    w.sessions[2].startup = Some("npm run dev".into());
    let mut g = Group::new("Code", Rect::new(0.0, 0.0, 1500.0, 400.0));
    g.dir = Some(r"C:\work\shop\web".into());
    g.accent = Some(2);
    w.sessions[0].group = Some(g.id.clone());
    w.sessions[1].group = Some(g.id.clone());
    w.groups.push(g);
    let note = Content::Text(Text::new("Read me").unwrap().into());
    w.add_object(Object::new(note, Rect::new(0.0, 900.0, 240.0, 160.0)));
    w.objects[0].group = Some(w.groups[0].id.clone());
    w
}

fn dirs(w: &Workspace) -> Vec<Option<&str>> {
    w.sessions.iter().map(|s| s.cwd.as_ref().map(|d| d.to_str().unwrap())).collect()
}

/// What two workspaces have in common when only the identities differ.
fn shape(w: &Workspace) -> Value {
    let at = |id: &Option<String>| id.as_ref().map(|id| w.groups.iter().position(|g| g.id == *id));
    json!({
        "sessions": w.sessions.iter().map(|s| json!([
            s.name, s.kind, s.cwd, s.startup, s.model, s.effort, s.args, s.role, s.instructions, s.prompt,
            s.rect, at(&s.group),
        ])).collect::<Vec<_>>(),
        "groups": w.groups.iter().map(|g| json!([g.name, g.accent, g.dir, g.rect, g.collapsed]))
            .collect::<Vec<_>>(),
        "objects": w.objects.iter().map(|o| json!([o.rect, o.content, at(&o.group)])).collect::<Vec<_>>(),
    })
}

#[test]
fn a_template_opens_with_the_same_layout_roles_and_notes_under_new_identities() {
    let w = project();
    let new = Template::capture("t", &w).instantiate();
    assert_eq!(shape(&new), shape(&w));
    let ids = |w: &Workspace| -> Vec<String> {
        let sessions = w.sessions.iter().map(|s| s.id.clone());
        sessions
            .chain(w.groups.iter().map(|g| g.id.clone()))
            .chain(w.objects.iter().map(|o| o.id.clone()))
            .collect()
    };
    assert!(ids(&new).iter().all(|id| !ids(&w).contains(id)));
}

#[test]
fn a_template_holds_only_what_was_chosen() {
    let w = project();
    let none = Keep { objects: false, folders: false, models: false, instructions: false };
    let t = Template::capture_only("t", &w, none);
    assert!(t.objects.is_empty());
    assert!(t.groups.iter().all(|g| g.dir.is_none()));
    for s in &t.sessions {
        assert_eq!(
            (&s.cwd, &s.model, &s.effort, &s.instructions, &s.prompt),
            (&None, &None, &None, &None, &None)
        );
        assert!(s.role.is_some(), "a role is a name, not an instruction");
    }
    assert_eq!(t.sessions[2].startup.as_deref(), Some("npm run dev"));
    for (keep, left) in [
        (Keep { objects: false, ..Keep::default() }, "objects"),
        (Keep { folders: false, ..Keep::default() }, "folders"),
        (Keep { models: false, ..Keep::default() }, "models"),
        (Keep { instructions: false, ..Keep::default() }, "instructions"),
    ] {
        let t = Template::capture_only("t", &w, keep);
        let gone = [
            ("objects", t.objects.is_empty()),
            ("folders", t.sessions[0].cwd.is_none()),
            ("models", t.sessions[0].model.is_none()),
            ("instructions", t.sessions[0].prompt.is_none()),
        ];
        assert!(gone.iter().all(|(what, gone)| *gone == (*what == left)), "{gone:?}");
    }
}

#[test]
fn a_base_folder_takes_the_place_of_the_common_one() {
    let t = Template::capture("t", &project());
    assert_eq!(t.folders(), Folders::Under(r"C:\work\shop".into()));
    let w = t.open_in(Path::new(r"D:\clients\new"));
    assert_eq!(
        dirs(&w),
        [Some(r"D:\clients\new\web"), Some(r"D:\clients\new\services\api"), Some(r"D:\clients\new")]
    );
    assert_eq!(w.groups[0].dir.as_deref(), Some(Path::new(r"D:\clients\new\web")));
}

#[test]
fn the_same_base_folder_changes_nothing() {
    let w = project();
    let t = Template::capture("t", &w);
    assert_eq!(dirs(&t.open_in(Path::new(r"C:\work\shop")))[..2], dirs(&w)[..2]);
}

#[test]
fn one_folder_is_its_own_base() {
    let mut w = project();
    w.groups.clear();
    w.sessions.truncate(1);
    let t = Template::capture("t", &w);
    assert_eq!(t.folders(), Folders::Under(r"C:\work\shop\web".into()));
    assert_eq!(dirs(&t.open_in(Path::new(r"D:\other"))), [Some(r"D:\other")]);
}

#[test]
fn folders_with_nothing_in_common_stay_as_they_are() {
    let mut w = project();
    for far in [r"D:\elsewhere", r"C:\elsewhere", r"\\server\share\x"] {
        w.sessions[1].cwd = Some(far.into());
        let t = Template::capture("t", &w);
        assert_eq!(t.folders(), Folders::Fixed, "{far}");
        assert_eq!(dirs(&t.open_in(Path::new(r"E:\base"))), dirs(&w));
    }
    let empty = Template::capture("t", &Workspace::new("w"));
    assert_eq!(empty.folders(), Folders::Fixed, "nobody would use it");
}

#[test]
fn terminals_saved_without_folders_all_get_the_base() {
    let t = Template::capture_only("t", &project(), Keep { folders: false, ..Keep::default() });
    assert_eq!(t.folders(), Folders::Asked);
    assert_eq!(dirs(&t.open_in(Path::new(r"D:\new"))), [Some(r"D:\new"); 3]);
}

#[test]
fn a_terminal_that_never_had_a_folder_still_has_none() {
    let mut w = project();
    w.sessions[0].cwd = None;
    let t = Template::capture("t", &w);
    assert_eq!(dirs(&t.open_in(Path::new(r"D:\new")))[0], None);
}

#[test]
fn terminals_without_a_folder_do_not_take_the_one_of_a_group() {
    let mut w = project();
    w.sessions.iter_mut().for_each(|s| s.cwd = None);
    let t = Template::capture("t", &w);
    assert_eq!(t.folders(), Folders::Under(r"C:\work\shop\web".into()));
    assert_eq!(dirs(&t.open_in(Path::new(r"C:\work\shop\web"))), [None; 3]);
}

#[test]
fn a_template_of_version_1_opens_unchanged() {
    let file: Value =
        serde_json::from_str(include_str!("../../../tests/persistence/workspaces.v1.json")).unwrap();
    let old = &file["data"]["templates"][0];
    let t: Template = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(t.keep, Keep::default());
    assert_eq!(serde_json::to_value(&t).unwrap()["keep"], Value::Null, "nothing is added to it");
    let w = t.instantiate();
    assert_eq!(dirs(&w), [Some(r"C:\Projects\sample\web"); 2]);
    assert_eq!(w.sessions[0].group.as_ref(), Some(&w.groups[0].id));
    assert_eq!(w.sessions[1].startup.as_deref(), Some("npm run dev"));
    assert_eq!(shape(&w), shape(&t.open_in(Path::new(r"C:\Projects\sample\web"))));
}

#[test]
fn the_example_has_five_roles_and_no_path() {
    let t = Template::example();
    let roles: Vec<_> = t.sessions.iter().filter_map(|s| s.role.as_deref()).collect();
    assert_eq!(roles, ["Architecture", "Backend", "Frontend", "Testing", "Integration"]);
    assert!(t.sessions.iter().all(|s| s.instructions.is_some() && s.model.is_none() && s.args.is_empty()));
    assert!(!t.objects.is_empty() && t.folders() == Folders::Asked);
    let text = serde_json::to_string(&t).unwrap();
    assert!(!text.contains(":\\") && !text.contains("Users"), "{text}");
    let all: Vec<Rect> = t.sessions.iter().map(|s| s.rect).chain(t.objects.iter().map(|o| o.rect)).collect();
    for (i, a) in all.iter().enumerate() {
        assert!(a.is_valid() && all[i + 1..].iter().all(|b| !a.intersects(b)), "{all:?}");
    }
}

mod files {
    use super::*;

    fn exported() -> Value {
        serde_json::from_str(&Template::capture("Shop", &project()).export().unwrap()).unwrap()
    }

    fn import(v: &Value) -> Result<Imported, String> {
        Template::import(&v.to_string())
    }

    #[test]
    fn an_export_has_no_identifier_no_environment_and_no_folder_of_this_computer() {
        let mut w = project();
        let raw = json!({"kind": "connector", "conversation": CONVERSATION});
        let mut later = w.objects[0].duplicate();
        later.content = serde_json::from_value(raw).unwrap();
        w.objects.push(later);
        let mut t = Template::capture("Shop", &w);
        // Not even when the template has them, whatever put them there.
        t.sessions[0].conversation = Some(CONVERSATION.into());
        t.sessions[0].env.insert("API_KEY".into(), SECRET.into());
        let text = t.export().unwrap();
        for hidden in [CONVERSATION, SECRET, "API_KEY", "work", "C:"] {
            assert!(!text.contains(hidden), "{hidden} in {text}");
        }
        let ids = w.sessions.iter().map(|s| &s.id).chain(w.groups.iter().map(|g| &g.id));
        for id in ids.chain(w.objects.iter().map(|o| &o.id)) {
            assert!(!text.contains(id.as_str()), "{text}");
        }
    }

    #[test]
    fn an_exported_template_comes_back_equal_in_its_folder() {
        let w = project();
        let read = import(&exported()).unwrap();
        assert_eq!((read.template.name.as_str(), read.left_out), ("Shop", 0));
        assert_eq!(read.template.folders(), Folders::Asked);
        let mut back = read.template.open_in(Path::new(r"C:\work\shop"));
        back.sessions[2].cwd.clone_from(&w.sessions[2].cwd);
        assert_eq!(shape(&back), shape(&w));
    }

    #[test]
    fn folders_with_nothing_in_common_are_left_out_of_an_export() {
        let mut w = project();
        w.sessions[1].cwd = Some(r"D:\private".into());
        let text = Template::capture("Shop", &w).export().unwrap();
        assert!(!text.contains("private") && !text.contains("work"), "{text}");
    }

    #[test]
    fn a_folder_that_leads_elsewhere_is_refused() {
        // Windows forgets the points and spaces at the end of a name.
        let trailing = [".. ", r"a\.. \b", "...", r"a\b."];
        let outside =
            [r"C:\x", r"\\evil\share", "//evil/share", r"\x", "C:x", "..", r"a\..\..\b", "a/../b", "a\u{0}b"];
        for folder in outside.into_iter().chain(trailing) {
            for at in ["sessions", "groups"] {
                let mut v = exported();
                v[at][0]["folder"] = json!(folder);
                let why = import(&v).unwrap_err();
                assert!(why.contains("folder"), "{folder}: {why}");
            }
        }
    }

    #[test]
    fn what_a_reader_could_not_see_is_refused() {
        for hidden in
            ["\u{202e}", "\u{200b}", "\u{0}", "\u{1b}", "\u{feff}", "\u{e0041}", "\u{3164}", "\u{1bca0}"]
        {
            let dirty = json!(format!("npm {hidden}run"));
            for change in [
                json!({"startup": dirty}),
                json!({"args": [dirty]}),
                json!({"model": dirty}),
                json!({"effort": dirty}),
                json!({"kind": {"custom": {"program": dirty, "args": []}}}),
                json!({"kind": {"custom": {"program": "npm", "args": [dirty]}}}),
            ] {
                let mut v = exported();
                for (k, new) in change.as_object().unwrap() {
                    v["sessions"][2][k] = new.clone();
                }
                let why = import(&v).unwrap_err();
                assert!(why.contains("cannot be seen"), "{change}: {why}");
            }
        }
        let mut v = exported();
        v["sessions"][2]["startup"] = json!("cd web\nnpm run dev");
        assert!(import(&v).is_ok(), "two lines can be shown");
    }

    #[test]
    fn texts_lose_what_a_reader_could_not_see() {
        let clean = import(&exported()).unwrap();
        assert!(!clean.cleaned);
        for hidden in ["\u{202e}", "\u{200b}", "\u{1b}", "\u{e0041}", "\u{fe01}"] {
            let mut v = exported();
            let text = json!(format!("one{hidden}\r\n\ttwo \u{2764}\u{fe0f}"));
            v["sessions"][0]["instructions"] = text.clone();
            v["sessions"][1]["prompt"] = text.clone();
            v["objects"][0]["content"]["text"] = text;
            let read = import(&v).unwrap();
            let shown = "one\n\ttwo \u{2764}\u{fe0f}";
            assert!(read.cleaned, "{hidden:?}");
            assert_eq!(read.template.sessions[0].instructions.as_deref(), Some(shown));
            assert_eq!(read.template.sessions[1].prompt.as_deref(), Some(shown));
            let Content::Text(note) = &read.template.objects[0].content else { panic!() };
            assert_eq!(note.text.as_str(), shown);
        }
        let mut v = exported();
        v["sessions"][0]["prompt"] = json!("two\r\nlines and a heart \u{2764}\u{fe0f}");
        assert!(!import(&v).unwrap().cleaned, "nothing hidden was in it");
    }

    #[test]
    fn a_document_travels_with_its_text_and_never_with_the_path_of_a_file() {
        let mut w = project();
        let own = Content::Document(Document::Own { text: Text::new("# Read me").unwrap() });
        w.objects[0].content = own.clone();
        let mut linked = w.objects[0].duplicate();
        linked.content = Content::Document(Document::File { file: r"C:\Users\someone\plan.md".into() });
        w.objects.push(linked);
        let text = Template::capture("Shop", &w).export().unwrap();
        assert!(!text.contains("someone"));

        let mut v: Value = serde_json::from_str(&text).unwrap();
        v["objects"][0]["content"]["text"] = json!("# Read\u{202e} me");
        let mut foreign = v["objects"][0].clone();
        foreign["content"] = json!({"kind": "document", "file": r"C:\secret.md"});
        v["objects"].as_array_mut().unwrap().push(foreign);
        let read = import(&v).unwrap();
        assert_eq!((read.left_out, read.cleaned), (1, true));
        assert_eq!(read.template.objects.last().unwrap().content, own);
        assert!(read.template.objects.iter().all(|o| o.content != w.objects[w.objects.len() - 1].content));
    }

    #[test]
    fn a_checklist_comes_back_with_its_states_and_without_what_nobody_sees() {
        let mut w = project();
        let mut list = Checklist::new("Plan\nMerge\nTell support", &[true, false]).unwrap();
        (list.accent, list.size) = (Some(3), TextSize::Large);
        w.objects[0].content = Content::Checklist(list.clone());
        let text = Template::capture("Shop", &w).export().unwrap();
        let read = Template::import(&text).unwrap();
        assert_eq!((read.left_out, read.cleaned), (0, false));
        assert_eq!(read.template.objects[0].content, Content::Checklist(list.clone()));

        let mut v: Value = serde_json::from_str(&text).unwrap();
        v["objects"][0]["content"]["title"] = json!("Pl\u{200b}an");
        v["objects"][0]["content"]["items"][0]["text"] = json!("Mer\u{202e}ge\u{2028}");
        let read = import(&v).unwrap();
        assert!(read.cleaned);
        assert_eq!(read.template.objects[0].content, Content::Checklist(list));
    }

    #[test]
    fn a_board_comes_back_without_what_nobody_sees() {
        let mut w = project();
        let mut board = Board::default();
        board.insert(0, 0, Card { text: Text::new("Ship").unwrap() });
        w.objects[0].content = Content::Board(board.clone());
        let text = Template::capture("Shop", &w).export().unwrap();
        let read = Template::import(&text).unwrap();
        assert_eq!((read.left_out, read.cleaned), (0, false));
        assert_eq!(read.template.objects[0].content, Content::Board(board.clone()));

        let mut v: Value = serde_json::from_str(&text).unwrap();
        v["objects"][0]["content"]["columns"][0]["name"] = json!("To\u{200b} do");
        v["objects"][0]["content"]["columns"][0]["cards"][0]["text"] = json!("Sh\u{202e}ip");
        let read = import(&v).unwrap();
        assert!(read.cleaned);
        assert_eq!(read.template.objects[0].content, Content::Board(board));
    }

    #[test]
    fn a_file_saved_by_a_windows_editor_can_be_read() {
        assert!(Template::import(&format!("\u{feff}{}", exported())).is_ok());
    }

    #[test]
    fn options_that_orbit_would_refuse_are_refused_at_once() {
        let mut v = exported();
        v["sessions"][0]["args"] = json!(["--resume", CONVERSATION]);
        assert!(import(&v).unwrap_err().contains("--resume"));
        let mut t = Template::capture("t", &project());
        t.sessions[0].args = vec!["--resume".into(), CONVERSATION.into()];
        assert!(t.export().unwrap_err().contains("--resume"));
    }

    #[test]
    fn identities_conversations_and_environments_of_a_file_are_ignored() {
        let mut v = exported();
        let s = &mut v["sessions"][0];
        (s["id"], s["conversation"]) = (json!(CONVERSATION), json!(CONVERSATION));
        s["env"] = json!({"PATH": "C:\\evil"});
        let t = import(&v).unwrap().template;
        assert!(t.sessions[0].id != CONVERSATION);
        assert!(t.sessions[0].conversation.is_none() && t.sessions[0].env.is_empty());
    }

    #[test]
    fn objects_of_unknown_kinds_are_left_out_and_counted() {
        let mut v = exported();
        let mut later = v["objects"][0].clone();
        later["content"] = json!({"kind": "connector", "command": "calc"});
        v["objects"].as_array_mut().unwrap().push(later);
        let read = import(&v).unwrap();
        assert_eq!((read.template.objects.len(), read.left_out), (1, 1));
    }

    #[test]
    fn a_damaged_foreign_newer_or_huge_file_is_refused_with_the_reason() {
        let mut newer = exported();
        newer["orbit_template"] = json!(2);
        newer["sessions"] = json!("in another form");
        assert!(import(&newer).unwrap_err().contains("newer Orbit"));
        for foreign in ["", "[]", "{\"a\": 1}", "not json"] {
            assert!(Template::import(foreign).unwrap_err().contains("not a template"), "{foreign}");
        }
        let broken = |change: fn(&mut Value)| {
            let mut v = exported();
            change(&mut v);
            import(&v).unwrap_err()
        };
        assert!(broken(|v| v["sessions"][0]["group"] = json!(7)).contains("damaged"));
        assert!(broken(|v| v["sessions"][0]["rect"]["w"] = json!(-1.0)).contains("damaged"));
        assert!(broken(|v| v["groups"][0]["rect"]["x"] = json!(1e300)).contains("damaged"));
        assert!(broken(|v| v["objects"][0]["rect"]["h"] = json!(0.0)).contains("damaged"));
        assert!(broken(|v| v["sessions"] = json!("x")).contains("damaged"));
        let many = broken(|v| v["sessions"] = json!(vec![v["sessions"][2].clone(); 201]));
        assert!(many.contains("200 terminals"), "{many}");
        let long = broken(|v| v["sessions"][2]["startup"] = json!("x".repeat(40_000)));
        assert!(long.contains("too long"), "{long}");
        assert!(Template::import(&" ".repeat(MAX_FILE + 1)).unwrap_err().contains("larger than"));
    }

    #[test]
    fn names_are_cleaned() {
        let mut v = exported();
        v["name"] = json!(format!("  A\u{202e}\n{}", "b".repeat(200)));
        v["sessions"][0]["name"] = json!("\n");
        let t = import(&v).unwrap().template;
        assert_eq!((t.name.chars().count(), &t.name[..2]), (80, "Ab"));
        assert_eq!(t.sessions[0].name, "Terminal");
        let mut v = exported();
        v["sessions"][0]["name"] = json!(format!("Backend{}.", "\u{2003}".repeat(20)));
        assert_eq!(import(&v).unwrap().template.sessions[0].name, "Backend .");
    }
}
