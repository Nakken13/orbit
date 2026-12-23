//! Renders scenes with fixture terminals and saves real window captures. Made-up content, its own
//! data folder and clipboard, no Claude process.
//!
//! ```text
//! gallery <scene> <width> <height> <scale> <out.png>   one capture
//! gallery matrix <folder> [scene...]                   every size and scale, of all scenes or some
//! gallery batch <list.txt> <folder>                    lines of <scene> <width>x<height> <scale>
//! gallery compare <a> <b> <out> [tolerance]            two images, or two folders of images
//! gallery list                                         names of the scenes
//! ```
//!
//! Sizes are pixels of the image. At most four windows are open at once on the computer; set
//! `ORBIT_GALLERY_WINDOWS` for fewer. The gallery needs the programs of the same build:
//! `cargo build --release --bins`.
//!
//! `compare` writes both images side by side with the changed pixels marked, and ends with code 1
//! when a color channel differs by more than the tolerance. Waiting times and computer load
//! always show the same values.
//!
//! To add a scene, add an entry to a file in `scenes/`, or a file for a new family.

mod batch;
mod compare;
mod fixed;
mod private;
mod scenes;
mod stage;
mod window;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use batch::{Job, MOST_WINDOWS, View};

/// First arguments that are not scenes.
const COMMANDS: &[&str] = &["matrix", "batch", "compare", "list", "light-program", "window"];

const USAGE: &str = "gallery <scene> <width> <height> <scale> <out.png>
gallery matrix <folder> [scene...]
gallery batch <list.txt> <folder>
gallery compare <a> <b> <out> [tolerance]
gallery list";

fn folder() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    exe.parent().unwrap().parent().unwrap().to_owned()
}

fn fixture() -> String {
    folder().join("orbit-fixture.exe").display().to_string()
}

/// Without them no session could start or report its state.
fn check_programs() -> Result<(), String> {
    for name in ["orbit-fixture.exe", "orbit-hook.exe"] {
        if !folder().join(name).is_file() {
            let profile = if cfg!(debug_assertions) { "" } else { " --release" };
            return Err(format!("{name} is missing, run: cargo build{profile} --bins"));
        }
    }
    Ok(())
}

fn windows() -> usize {
    std::env::var("ORBIT_GALLERY_WINDOWS").ok().and_then(|n| n.parse().ok()).unwrap_or(MOST_WINDOWS)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match dispatch(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}

fn dispatch(args: &[String]) -> Result<bool, String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["list"] => scenes::all().for_each(|s| println!("{}", s.name)),
        ["light-program"] => scenes::programs::light(),
        ["matrix", out, ..] => return batch::run(batch::matrix(&args[2..], Path::new(out))?, windows()),
        ["batch", list, out] => {
            let text = std::fs::read_to_string(list).map_err(|e| format!("{list}: {e}"))?;
            return batch::run(batch::list(&text, Path::new(out))?, windows());
        }
        ["compare", a, b, out, rest @ ..] if rest.len() < 2 => {
            let tolerance = rest.first().map_or(Ok(compare::TOLERANCE), |t| t.parse());
            let tolerance = tolerance.map_err(|_| "the tolerance is a number from 0 to 255")?;
            return compare::run(Path::new(a), Path::new(b), Path::new(out), tolerance);
        }
        // Started by `batch::run`.
        ["window", scene, base, views @ ..] if !views.is_empty() && views.len() % 4 == 0 => {
            let views = views.chunks(4).map(|v| View::parse(v[0], v[1], v[2], v[3].into()));
            let scene = scenes::find(scene).ok_or(USAGE)?;
            window::run(scene, base.into(), views.collect::<Result<_, _>>()?);
        }
        [scene, w, h, scale, out] if !COMMANDS.contains(scene) => {
            return batch::run(vec![Job::new(scene, vec![View::parse(w, h, scale, out.into())?])?], 1);
        }
        _ => return Err(USAGE.into()),
    }
    Ok(true)
}
