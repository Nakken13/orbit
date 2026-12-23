//! Renders a list of captures: one process per scene, a few at a time.

use std::collections::{HashSet, VecDeque};
use std::fs::File;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use crate::{scenes, window};

/// On the whole computer. More would slow each other down, and use much memory.
pub const MOST_WINDOWS: usize = 4;
const TRIES: usize = 3;
/// How long to wait for the windows of another gallery.
const PATIENCE: Duration = Duration::from_secs(600);

pub const SIZES: [(u32, u32); 3] = [(1366, 768), (1920, 1080), (2560, 1440)];
pub const SCALES: [f32; 3] = [1.0, 1.25, 1.5];

/// One capture of a scene. The size is that of the image, in pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub w: u32,
    pub h: u32,
    pub scale: f32,
    pub out: PathBuf,
}

impl View {
    pub fn parse(w: &str, h: &str, scale: &str, out: PathBuf) -> Result<Self, String> {
        let side = |t: &str| t.parse().ok().filter(|n| (100..=8000).contains(n));
        let (Some(w), Some(h)) = (side(w), side(h)) else { return Err(format!("not a size: {w}x{h}")) };
        let scale: Option<f32> = scale.parse().ok().filter(|s| (0.5..=4.0).contains(s));
        Ok(Self { w, h, scale: scale.ok_or("the scale is a number from 0.5 to 4")?, out })
    }

    fn named(self, scene: &str, dir: &Path) -> Self {
        let name = format!("{scene}-{}x{}-{:.0}.png", self.w, self.h, self.scale * 100.0);
        Self { out: dir.join(name), ..self }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub scene: String,
    pub views: Vec<View>,
    pub tries: usize,
}

impl Job {
    pub fn new(scene: &str, views: Vec<View>) -> Result<Self, String> {
        if scenes::find(scene).is_none() {
            return Err(format!("unknown scene {scene}. `gallery list` names them all"));
        }
        Ok(Self { scene: scene.to_owned(), views, tries: 0 })
    }
}

/// Every size and scale of the given scenes, or of all.
pub fn matrix(names: &[String], dir: &Path) -> Result<Vec<Job>, String> {
    let all: Vec<String> = scenes::all().map(|s| s.name.to_owned()).collect();
    let names = if names.is_empty() { &all } else { names };
    let job = |name: &String| {
        let mut views = Vec::new();
        for (w, h) in SIZES {
            for scale in SCALES {
                views.push(View { w, h, scale, out: PathBuf::new() }.named(name, dir));
            }
        }
        Job::new(name, views)
    };
    names.iter().map(job).collect()
}

/// Lines of `<scene> <width>x<height> <scale>`; empty ones and those starting with `#` are skipped.
pub fn list(text: &str, dir: &Path) -> Result<Vec<Job>, String> {
    let mut jobs: Vec<Job> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fail = |e: String| format!("line {}: {e}", i + 1);
        let words: Vec<_> = line.split_whitespace().collect();
        let &[scene, size, scale] = words.as_slice() else {
            return Err(fail("expected <scene> <width>x<height> <scale>".into()));
        };
        let (w, h) = size.split_once('x').ok_or_else(|| fail(format!("not a size: {size}")))?;
        let view = View::parse(w, h, scale, PathBuf::new()).map_err(fail)?.named(scene, dir);
        match jobs.iter_mut().find(|j| j.scene == scene) {
            Some(j) if j.views.contains(&view) => {}
            Some(j) => j.views.push(view),
            None => jobs.push(Job::new(scene, vec![view]).map_err(fail)?),
        }
    }
    Ok(jobs)
}

/// Two captures in one file would leave one of them, without a word.
fn check(jobs: &[Job]) -> Result<usize, String> {
    let mut files = HashSet::new();
    for v in jobs.iter().flat_map(|j| &j.views) {
        if !files.insert(&v.out) {
            return Err(format!("{}: two captures would write this file", v.out.display()));
        }
    }
    if files.is_empty() { Err("nothing to render".into()) } else { Ok(files.len()) }
}

/// Returns whether every capture was saved.
pub fn run(jobs: Vec<Job>, windows: usize) -> Result<bool, String> {
    crate::check_programs()?;
    let total = check(&jobs)?;
    for v in jobs.iter().flat_map(|j| &j.views) {
        if let Some(dir) = v.out.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        // An older image must not pass for a new one.
        match std::fs::remove_file(&v.out) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("{}: {e}", v.out.display()));
            }
            _ => {}
        }
    }
    tie_windows().map_err(|e| format!("the windows cannot be tied to this process: {e}"))?;
    let start = Instant::now();
    let saved = AtomicUsize::new(0);
    let queue = Mutex::new(VecDeque::from(jobs));
    let next = || queue.lock().unwrap().pop_front();
    std::thread::scope(|s| {
        for _ in 0..windows.clamp(1, MOST_WINDOWS) {
            s.spawn(|| {
                while let Some(job) = next() {
                    saved.fetch_add(finish(job), Ordering::Relaxed);
                }
            });
        }
    });
    let saved = saved.into_inner();
    println!("{saved} of {total} captures in {:.0} s", start.elapsed().as_secs_f32());
    Ok(saved == total)
}

/// Returns the number of captures saved. The halves of a slow job share a folder: one at a time.
fn finish(job: Job) -> usize {
    let mut saved = 0;
    let mut parts = vec![job];
    while let Some(job) = parts.pop() {
        match render(&job) {
            Ok(true) => {
                saved += job.views.len();
                println!("{}: {} saved", job.scene, job.views.len());
            }
            Ok(false) => parts.extend(split(&job)),
            Err(e) => eprintln!("FAIL {}: {e}", job.scene),
        }
    }
    saved
}

/// Windows, and the programs in them, end with this process, however it ends.
fn tie_windows() -> std::io::Result<()> {
    let job = orbit::platform::process::Job::new()?;
    // SAFETY: documented calls with a valid handle, pointer and size.
    let tied = unsafe {
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
        let info = (&raw const info).cast();
        SetInformationJobObject(job.raw(), JobObjectExtendedLimitInformation, info, size) != 0
            && AssignProcessToJobObject(job.raw(), GetCurrentProcess()) != 0
    };
    if !tied {
        return Err(std::io::Error::last_os_error());
    }
    // Closing it would end this process too; Windows closes it at the end.
    std::mem::forget(job);
    Ok(())
}

/// Fewer captures per window when the sessions became too old for all of them.
fn split(job: &Job) -> Vec<Job> {
    if job.tries + 1 >= TRIES {
        eprintln!("FAIL {}: the waiting times passed a minute before the capture", job.scene);
        return vec![];
    }
    let half = job.views.len().div_ceil(2);
    let part = |v: &[View]| Job { views: v.to_vec(), tries: job.tries + 1, ..job.clone() };
    job.views.chunks(half).map(part).collect()
}

/// `false` when the window gave up because its sessions became too old.
fn render(job: &Job) -> Result<bool, String> {
    let folder = Folder::new(&job.scene)?;
    let slots: Vec<_> = (1..=MOST_WINDOWS).map(|i| root().join(format!("window {i}.lock"))).collect();
    let _slot = Lock::wait(&slots, PATIENCE)?;
    let mut command = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    command.arg("window").arg(&job.scene).arg(&folder.dir);
    // The application is given its folder; this covers anything that would look for it by itself.
    command.env("ORBIT_DATA_DIR", &folder.dir);
    for v in &job.views {
        command.args([v.w.to_string(), v.h.to_string(), v.scale.to_string()]).arg(&v.out);
    }
    let child = command.spawn().map_err(|e| e.to_string())?;
    let limit = Duration::from_secs(90 + 5 * job.views.len() as u64);
    let status = wait(child, limit)?;
    match status.code() {
        Some(0) => Ok(true),
        Some(window::TOO_OLD) => Ok(false),
        _ => Err(format!("the window ended with {status}")),
    }
}

fn wait(mut child: Child, limit: Duration) -> Result<ExitStatus, String> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok(status);
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err("the window took too long and was ended".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Only `Lock` creates it, see `private`.
fn root() -> PathBuf {
    std::env::var_os("PUBLIC").map_or_else(std::env::temp_dir, PathBuf::from).join("orbit-gallery")
}

/// A file held open, so that several galleries can run at once.
struct Lock {
    file: Option<File>,
    path: PathBuf,
}

impl Lock {
    /// Takes the first of these files in `root` that is free, and waits while there is none.
    fn wait(files: &[PathBuf], patience: Duration) -> Result<Self, String> {
        let start = Instant::now();
        loop {
            let mut why = String::new();
            for path in files {
                // The last gallery to end removes the folder.
                let made = crate::private::create(&root());
                let mut options = File::options();
                options.write(true).create(true).truncate(true).share_mode(0);
                match made.and_then(|()| options.open(path)) {
                    Ok(file) => return Ok(Self { file: Some(file), path: path.clone() }),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                        return Err(format!("{}: {e}", root().display()));
                    }
                    Err(e) => why = format!("{}: {e}", path.display()),
                }
            }
            if start.elapsed() > patience {
                return Err(why);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        self.file = None;
        let _ = std::fs::remove_file(&self.path);
        // Succeeds for the last one only.
        let _ = self.path.parent().map(std::fs::remove_dir);
    }
}

/// Data folder of a window. Its path can be seen in captures, so it is always the same and says
/// nothing about the person using the computer.
struct Folder {
    dir: PathBuf,
    _lock: Lock,
}

impl Folder {
    fn new(scene: &str) -> Result<Self, String> {
        let dir = root().join(scene);
        let folder = Self { _lock: Lock::wait(&[dir.with_extension("lock")], PATIENCE)?, dir };
        // Left behind by a run that was interrupted.
        folder.clear().map_err(|e| format!("{}: {e}", folder.dir.display()))?;
        Ok(folder)
    }

    /// The programs of the terminals end a moment after the window.
    fn clear(&self) -> std::io::Result<()> {
        let start = Instant::now();
        loop {
            match std::fs::remove_dir_all(&self.dir) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(e) if start.elapsed() > Duration::from_secs(5) => return Err(e),
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
                Ok(()) => return Ok(()),
            }
        }
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        if let Err(e) = self.clear() {
            eprintln!("{} could not be removed: {e}", self.dir.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_grouped_by_scene() {
        let text = "# before\nfour 1366x768 1\n\nten 1920x1080 1.5\n four  1920x1080 1.25\nfour 1366x768 1\n";
        let jobs = list(text, Path::new("out")).unwrap();
        assert_eq!(
            jobs.iter().map(|j| (j.scene.as_str(), j.views.len())).collect::<Vec<_>>(),
            [("four", 2), ("ten", 1)]
        );
        assert_eq!(jobs[0].views[1].out, Path::new("out").join("four-1920x1080-125.png"));
    }

    #[test]
    fn mistakes_name_their_line() {
        for (text, line) in
            [("four 1366x768", 1), ("four 1x1 1\n", 1), ("\nnope 1366x768 1", 2), ("four 1366 1", 1)]
        {
            let e = list(text, Path::new("out")).unwrap_err();
            assert!(e.starts_with(&format!("line {line}: ")), "{e}");
        }
    }

    #[test]
    fn the_matrix_covers_every_size_and_scale() {
        let jobs = matrix(&[], Path::new("out")).unwrap();
        assert_eq!(jobs.len(), scenes::all().count());
        assert!(jobs.iter().all(|j| j.views.len() == SIZES.len() * SCALES.len()));
        let mut files: Vec<_> = jobs.iter().flat_map(|j| &j.views).map(|v| &v.out).collect();
        let count = files.len();
        files.sort();
        files.dedup();
        assert_eq!(files.len(), count);
    }

    #[test]
    fn slow_jobs_are_split_and_then_given_up() {
        let job = matrix(&["four".into()], Path::new("out")).unwrap().remove(0);
        let parts = split(&job);
        assert_eq!(parts.iter().map(|j| j.views.len()).collect::<Vec<_>>(), [5, 4]);
        let last = Job { tries: TRIES - 1, ..job };
        assert!(split(&last).is_empty());
    }

    #[test]
    fn captures_that_share_a_file_are_refused() {
        let jobs = matrix(&["four".into(), "four".into()], Path::new("out")).unwrap();
        assert!(check(&jobs).unwrap_err().contains("four-1366x768-100.png"));
        let close = list("four 1366x768 1.25\nfour 1366x768 1.251", Path::new("out")).unwrap();
        assert!(check(&close).is_err());
        assert!(check(&list("# nothing\n", Path::new("out")).unwrap()).is_err());
        assert_eq!(check(&jobs[..1]), Ok(9));
    }

    #[test]
    fn a_scene_is_played_by_one_window_at_a_time() {
        let first = Folder::new("test folder").unwrap();
        std::fs::create_dir_all(first.dir.join("x")).unwrap();
        let lock = [first.dir.with_extension("lock")];
        assert!(Lock::wait(&lock, Duration::ZERO).is_err());
        let second = std::thread::spawn(|| Folder::new("test folder").map(|f| f.dir.exists()));
        std::thread::sleep(Duration::from_millis(200));
        assert!(first.dir.exists() && !second.is_finished());
        drop(first);
        assert_eq!(second.join().unwrap(), Ok(false));
        assert!(!lock[0].exists());
    }
}
