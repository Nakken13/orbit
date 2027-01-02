//! The resource center: what Orbit, its sessions and the other programs take.

use std::process::Command;
use std::time::Duration;

use super::*;

/// Three processes below the session's own: two children, and one whose parent has ended.
fn family(ui: &mut Ui, name: &str) -> (String, Vec<u32>) {
    let id = ui.add(name, &["family"], 0.0);
    ui.wait(&id, "family ready");
    let screen = ui.screen(&id);
    let pids = screen.lines().filter_map(|l| l.trim().strip_prefix("child ")?.parse().ok()).collect();
    (id, pids)
}

/// Private memory as Windows tells it to another program.
fn windows_private_bytes(pids: &[u32]) -> u64 {
    let ids = pids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
    let script = format!("(Get-Process -Id {ids} | Measure-Object PrivateMemorySize64 -Sum).Sum");
    let out = Command::new("powershell").args(["-NoProfile", "-Command", &script]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().parse().expect("a sum from PowerShell")
}

#[test]
fn a_session_counts_all_its_processes() {
    let mut ui = Ui::new();
    let (id, children) = family(&mut ui, "alpha");
    assert_eq!(children.len(), 3, "{}", ui.screen(&id));
    // A console host may be in the job too: it is not in the list that Windows is asked about.
    let mut all = children;
    all.push(ui.app.session_pid(&id).unwrap());
    let told = windows_private_bytes(&all) as f64;
    // A sample asked for while the family was starting is not the one to judge.
    ui.until_drawn("a sum within 10% of what Windows tells", |ui| {
        ui.app.session_load(&id).is_some_and(|m| {
            m.processes >= all.len() && (0.9..=1.1).contains(&(m.private_bytes as f64 / told))
        })
    });
}

#[test]
fn the_bar_opens_a_list_of_sessions() {
    let mut ui = Ui::new();
    let (_, _) = family(&mut ui, "alpha");
    ui.wait_text("RAM");
    ui.click_text("RAM");
    for words in ["This computer", "Orbit", "Sessions", "Other programs", "GPU", "alpha ("] {
        ui.wait_text(words);
    }
}

#[test]
fn a_session_is_reached_and_closed_from_the_list() {
    let mut ui = Ui::new();
    let (id, _) = family(&mut ui, "alpha");
    ui.wait_text("RAM");
    ui.click_text("RAM");
    ui.wait_text("Go to");
    ui.click_text("Go to");
    ui.settle();
    assert!(ui.texts("Other programs").is_empty());
    assert_eq!(ui.app.active_session(), Some(id.as_str()));

    ui.click_text("RAM");
    ui.wait_text("Go to");
    ui.click_text("Close");
    ui.wait_text("Cancel");
    assert!(ui.app.session_pid(&id).is_some(), "nothing ends without an answer");
}

#[test]
fn a_full_memory_is_said_once_with_the_heaviest_sessions() {
    let mut ui = Ui::new();
    let (id, _) = family(&mut ui, "alpha");
    let load = &mut ui.app.settings.blocks.load;
    (load.warn_memory, load.warn_at) = (true, 1);
    ui.until_drawn("a warning", |ui| ui.app.notices().iter().any(|n| n.contains("alpha")));
    let said = ui.app.notices();
    assert!(said.iter().any(|n| n.starts_with("Computer memory is at ")), "{said:?}");
    std::thread::sleep(Duration::from_millis(2500));
    ui.frame(vec![]);
    assert_eq!(ui.app.notices().len(), 1, "once, not at every sample");
    assert!(ui.app.session_pid(&id).is_some(), "a warning ends nothing");

    // Turned off and on again, it speaks again.
    ui.app.settings.blocks.load.warn_memory = false;
    ui.settle();
    ui.app.dismiss_all();
    ui.app.settings.blocks.load.warn_memory = true;
    ui.until_drawn("a new warning", |ui| ui.app.notices().iter().any(|n| n.contains("alpha")));
}

#[test]
fn the_bar_shows_the_fields_that_were_chosen() {
    let mut ui = Ui::new();
    ui.wait_text("CPU");
    assert!(!ui.texts("Sess.").is_empty() && ui.texts("GPU").is_empty());
    let load = &mut ui.app.settings.blocks.load;
    (load.sessions, load.gpu) = (false, true);
    ui.settle();
    assert!(ui.texts("Sess.").is_empty() && !ui.texts("GPU").is_empty());
}

#[test]
fn a_session_of_another_workspace_can_be_reopened_once_closed() {
    let mut ui = Ui::new();
    let (id, _) = family(&mut ui, "alpha");
    ui.app.doc.workspaces.push(orbit::model::Workspace::new("Other"));
    ui.app.doc.active = 1;
    ui.settle();
    ui.wait_text("RAM");
    ui.click_text("RAM");
    ui.wait_text("alpha (");
    ui.click_text("Close");
    ui.wait_text("Cancel");
    let button = *ui.texts("Close").last().unwrap();
    ui.click(button);
    ui.settle();
    assert!(ui.app.doc.locate(&id).is_none());
    let said = ui.app.notices();
    assert!(said.iter().any(|n| n.starts_with("Closed alpha")), "{said:?}");
}
