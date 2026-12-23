use std::time::{Duration, Instant, SystemTime};

use orbit::geometry::Rect;
use orbit::model::{Document, Kind, Session, Workspace};
use orbit::persist::{self, Loaded, Saved, Step, Writer};
use orbit::settings::{Action, Settings, Shortcut};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Dir, SETTINGS, WORKSPACES, lock, save};

/// The workspace file as a later Orbit could store it.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Later {
    workspaces: Vec<Value>,
    upgraded: Vec<u32>,
}

fn first(mut v: Value) -> Option<Value> {
    v.as_object_mut()?.insert("upgraded".into(), json!([1]));
    Some(v)
}

fn second(mut v: Value) -> Option<Value> {
    v.get_mut("upgraded")?.as_array_mut()?.push(json!(2));
    Some(v)
}

impl Saved for Later {
    const FILE: &'static str = "workspaces.json";
    const STEPS: &'static [Step] = &[first, second];
}

fn named(name: &str) -> Document {
    Document { workspaces: vec![Workspace::new(name)], ..Document::default() }
}

#[test]
fn version_1_files_open_with_everything_they_hold() {
    let dir = Dir::new();
    dir.write("workspaces.json", WORKSPACES);
    dir.write("settings.json", SETTINGS);
    let Loaded::Ok(doc) = persist::load::<Document>(&dir.0) else { panic!() };
    let Loaded::Ok(settings) = persist::load::<Settings>(&dir.0) else { panic!() };

    let api = &doc.workspaces[0].sessions[0];
    assert_eq!(api.conversation.as_deref(), Some("c3a1f0de-1111-4222-8333-444455556666"));
    assert_eq!(api.group.as_ref(), Some(&doc.workspaces[0].groups[0].id));
    assert!(doc.workspaces[1].groups[0].collapsed && doc.active == 1);
    assert_eq!(doc.templates[0].sessions[1].startup.as_deref(), Some("npm run dev"));
    assert_eq!(settings.favorites.len(), 2);
    assert_eq!(settings.shortcut(Action::Minimap), None);
    assert_eq!(settings.shortcut(Action::Palette), Shortcut::parse("Ctrl+Shift+P"));
    assert!(!settings.blocks.load.show_load, "a value that its feature now declares");

    // Every field of the old file is still there with the same value; new ones may be added.
    let kept = |old: &str, new: Vec<u8>| {
        let (old, new): (Value, Value) =
            (serde_json::from_str(old).unwrap(), serde_json::from_slice(&new).unwrap());
        assert_contains(&new["data"], &old["data"], "data");
    };
    kept(WORKSPACES, persist::encode(&doc).unwrap());
    kept(SETTINGS, persist::encode(&settings).unwrap());
}

fn assert_contains(new: &Value, old: &Value, at: &str) {
    match (new, old) {
        (Value::Object(n), Value::Object(o)) => {
            for (k, v) in o {
                assert_contains(n.get(k).unwrap_or(&Value::Null), v, &format!("{at}.{k}"));
            }
        }
        (Value::Array(n), Value::Array(o)) if n.len() == o.len() => {
            for (i, (n, o)) in n.iter().zip(o).enumerate() {
                assert_contains(n, o, &format!("{at}[{i}]"));
            }
        }
        _ => assert_eq!(new, old, "{at}"),
    }
}

#[test]
fn an_upgrade_runs_every_step_and_keeps_the_original() {
    let dir = Dir::new();
    dir.write("workspaces.json", WORKSPACES);
    let Loaded::Ok(later) = persist::load::<Later>(&dir.0) else { panic!() };
    assert_eq!((later.workspaces.len(), later.upgraded.as_slice()), (2, [1, 2].as_slice()));
    assert_eq!(dir.names(), ["workspaces.json"], "opening writes nothing");

    save(&dir, &later);
    assert_eq!(dir.read("workspaces.v1.json"), WORKSPACES);
    assert_eq!(persist::load::<Later>(&dir.0), Loaded::Ok(later));
    assert_eq!(persist::load::<Document>(&dir.0), Loaded::TooNew(3), "the older Orbit refuses it");
}

#[test]
fn a_second_upgrade_never_replaces_the_first_original() {
    let dir = Dir::new();
    dir.write("workspaces.v1.json", "someone kept this");
    dir.write("workspaces.json", WORKSPACES);
    let Loaded::Ok(later) = persist::load::<Later>(&dir.0) else { panic!() };
    save(&dir, &later);
    assert_eq!(dir.read("workspaces.v1.json"), "someone kept this");
    assert_eq!(dir.read_starting("workspaces.v1-").as_deref(), Some(WORKSPACES));
}

#[test]
fn an_upgrade_stops_when_the_original_cannot_be_kept() {
    let dir = Dir::new();
    dir.write("workspaces.json", WORKSPACES);
    // A folder with the name of the copy: it can be neither read nor replaced.
    std::fs::create_dir(dir.path("workspaces.v1.json")).unwrap();
    let Loaded::Ok(later) = persist::load::<Later>(&dir.0) else { panic!() };
    assert!(Writer::new::<Later>(&dir.0).write(&persist::encode(&later).unwrap()).is_err());
    assert_eq!(dir.read("workspaces.json"), WORKSPACES);
}

#[test]
fn three_backups_rotate_once_per_session() {
    let dir = Dir::new();
    for session in 0..6 {
        let mut w = Writer::new::<Document>(&dir.0);
        for save in 0..3 {
            w.write(&persist::encode(&named(&format!("{session}.{save}"))).unwrap()).unwrap();
        }
    }
    assert_eq!(
        dir.names(),
        ["workspaces.bak1.json", "workspaces.bak2.json", "workspaces.bak3.json", "workspaces.json"]
    );
    for (n, name) in [(1, "4.2"), (2, "3.2"), (3, "2.2")] {
        assert!(dir.read(&format!("workspaces.bak{n}.json")).contains(&format!("\"{name}\"")), "{n}");
    }
}

#[test]
fn sessions_without_a_change_do_not_push_backups_out() {
    let dir = Dir::new();
    save(&dir, &named("old"));
    let last = named("new");
    for _ in 0..5 {
        save(&dir, &last);
    }
    assert_eq!(dir.names(), ["workspaces.bak1.json", "workspaces.json"]);
    assert!(dir.read("workspaces.bak1.json").contains("\"old\""));
}

#[test]
fn a_damaged_file_offers_the_newest_good_backup() {
    let dir = Dir::new();
    dir.write("workspaces.json", "{ cut");
    dir.write("workspaces.bak1.json", "also damaged");
    dir.write("workspaces.bak2.json", WORKSPACES);
    dir.write("workspaces.bak3.json", persist::encode(&named("oldest")).unwrap());
    let week_ago = SystemTime::now() - Duration::from_secs(7 * 86_400);
    dir.set_modified("workspaces.bak2.json", week_ago);

    let Loaded::Damaged(backup) = persist::load::<Document>(&dir.0) else { panic!() };
    assert_eq!(backup.data.workspaces[1].name, "Client");
    assert_eq!(backup.saved, week_ago);
    assert_eq!(dir.read("workspaces.json"), "{ cut", "still there until the user has answered");

    // Whatever the answer, the damaged file is copied before it is replaced, and is no backup.
    save(&dir, &backup.data);
    assert_eq!(dir.read_starting("workspaces.corrupt-").as_deref(), Some("{ cut"));
    assert_eq!(dir.read("workspaces.bak2.json"), WORKSPACES);
    assert_eq!(persist::load::<Document>(&dir.0), Loaded::Ok(backup.data));
}

#[test]
fn a_backup_keeps_the_time_of_its_content() {
    let dir = Dir::new();
    save(&dir, &named("a"));
    let then = SystemTime::now() - Duration::from_secs(3600);
    dir.set_modified("workspaces.json", then);
    save(&dir, &named("b"));
    assert_eq!(std::fs::metadata(dir.path("workspaces.bak1.json")).unwrap().modified().unwrap(), then);
}

#[test]
fn an_unreadable_file_is_neither_missing_nor_replaced() {
    let dir = Dir::new();
    assert_eq!(persist::load::<Document>(&dir.0), Loaded::Missing);
    dir.write("workspaces.json", WORKSPACES);
    let held = lock(&dir.path("workspaces.json"));
    let Loaded::Unreadable(why) = persist::load::<Document>(&dir.0) else { panic!() };
    assert!(!why.is_empty());
    assert!(
        Writer::new::<Document>(&dir.0).write(&persist::encode(&named("empty")).unwrap()).is_err(),
        "a file that cannot be checked is not replaced"
    );
    drop(held);
    assert_eq!(dir.read("workspaces.json"), WORKSPACES);
    assert_eq!(dir.names(), ["workspaces.json"]);
}

#[test]
fn a_file_locked_for_a_moment_still_opens() {
    let dir = Dir::new();
    dir.write("workspaces.json", WORKSPACES);
    let held = lock(&dir.path("workspaces.json"));
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        drop(held);
    });
    assert!(matches!(persist::load::<Document>(&dir.0), Loaded::Ok(_)));
    release.join().unwrap();
}

#[test]
fn a_backup_that_cannot_be_used_now_is_not_forgotten() {
    let dir = Dir::new();
    dir.write("workspaces.json", "{ cut");
    dir.write("workspaces.bak2.json", WORKSPACES);
    let held = lock(&dir.path("workspaces.bak2.json"));
    assert!(matches!(persist::load::<Document>(&dir.0), Loaded::Unreadable(_)));
    drop(held);
    assert!(matches!(persist::load::<Document>(&dir.0), Loaded::Damaged(_)), "offered at the next start");

    dir.write("workspaces.bak2.json", r#"{"version":9,"data":{}}"#);
    assert!(matches!(persist::load::<Document>(&dir.0), Loaded::Unreadable(_)));
    assert_eq!(dir.names(), ["workspaces.bak2.json", "workspaces.json"]);
}

/// Stands for a mistake in a later step: good old data must not be called damaged.
#[test]
fn data_that_a_step_refuses_stays_in_place() {
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Broken(Value);
    impl Saved for Broken {
        const FILE: &'static str = "workspaces.json";
        const STEPS: &'static [Step] = &[|_| None];
    }
    let dir = Dir::new();
    dir.write("workspaces.json", WORKSPACES);
    assert!(matches!(persist::load::<Broken>(&dir.0), Loaded::Unreadable(_)));
    assert!(Writer::new::<Broken>(&dir.0).write(b"{}").is_err());
    assert_eq!(dir.names(), ["workspaces.json"]);
}

#[test]
fn a_file_from_a_newer_orbit_is_left_alone() {
    let dir = Dir::new();
    let newer = json!({ "version": 9, "data": { "anything": true } }).to_string();
    dir.write("workspaces.json", &newer);
    assert_eq!(persist::load::<Document>(&dir.0), Loaded::TooNew(9));
    assert!(Writer::new::<Document>(&dir.0).write(&persist::encode(&named("x")).unwrap()).is_err());
    assert_eq!(dir.read("workspaces.json"), newer);
    assert_eq!(dir.names(), ["workspaces.json"]);
}

#[test]
fn two_hundred_sessions_load_in_under_50_ms() {
    let dir = Dir::new();
    let mut doc = named("large");
    for i in 0..200 {
        let rect = Rect::new(f64::from(i) * 900.0, 0.0, 860.0, 560.0);
        let cwd = Some(format!(r"C:\Projects\sample\{i}").into());
        doc.workspaces[0].sessions.push(Session::new(format!("terminal {i}"), Kind::Claude, cwd, rect));
    }
    save(&dir, &doc);
    let best = (0..5)
        .map(|_| {
            let start = Instant::now();
            assert!(matches!(persist::load::<Document>(&dir.0), Loaded::Ok(_)));
            start.elapsed()
        })
        .min()
        .unwrap();
    println!("200 sessions: {best:?}");
    assert!(best < Duration::from_millis(50), "{best:?}");
}
