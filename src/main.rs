#![windows_subsystem = "windows"]

use orbit::app::{App, native_options};
use orbit::persist::data_dir;

fn main() {
    orbit::platform::notify::set_app_identity();
    let dir = data_dir();
    // Two windows writing the same workspace file would overwrite each other's changes.
    let Some(_lock) = lock(&dir) else {
        message("Orbit is already running.");
        return;
    };
    orbit::recovery::note_crashes(dir.clone());
    let run = eframe::run_native(
        "Orbit",
        native_options([1440.0, 900.0]),
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    );
    if let Err(e) = run {
        message(&format!(
            "Orbit could not open its window.\n\n{e}\n\nA graphics driver with OpenGL 2.1 or later is required."
        ));
    }
}

/// Held for the lifetime of the process; Windows releases it even after a crash.
fn lock(dir: &std::path::Path) -> Option<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::create_dir_all(dir).ok()?;
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(dir.join("orbit.lock"))
        .ok()
}

fn message(text: &str) {
    rfd::MessageDialog::new().set_title("Orbit").set_description(text).show();
}
