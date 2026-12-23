//! What one measurement produced, as stored in a results file.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const VERSION: u32 = 1;
/// Share of the whole processor, in percent, that other programs may use during a valid run.
pub const BUSY: f64 = 10.0;
/// Variable that gives a run its commit, set by the process that starts it.
pub const COMMIT: &str = "ORBIT_BENCH_COMMIT";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub scenario: String,
    pub terminals: usize,
    pub seconds: f32,
    pub date: String,
    pub commit: String,
    pub build: String,
    pub machine: Machine,
    /// Drawn area in pixels, and pixels per point.
    pub window: [u32; 2],
    pub scale: f32,
    /// Share of the whole processor that other programs used while the terminals started.
    pub preparation_cpu_percent: Option<f64>,
    /// The same during the measurement.
    pub background_cpu_percent: Option<f64>,
    pub background_limit_percent: f64,
    pub memory_load_percent: f64,
    /// Artificial leak requested to check the compare command.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub leak_mb: usize,
    pub valid: bool,
    pub problems: Vec<String>,
    pub metrics: Metrics,
}

pub type Metrics = BTreeMap<String, f64>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Machine {
    pub cpu: String,
    pub threads: usize,
    pub memory_gb: f64,
    pub windows: String,
    pub gpu: String,
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Results {
    pub version: u32,
    pub runs: Vec<Run>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

pub fn label(scenario: &str, terminals: usize) -> String {
    format!("{scenario} {terminals}")
}

/// Commit of the checkout, which `cargo run` has just built.
pub fn commit() -> String {
    if let Ok(given) = std::env::var(COMMIT) {
        return given;
    }
    let args = ["--no-optional-locks", "describe", "--always", "--exclude=*", "--dirty= modified"];
    let out = std::process::Command::new("git").args(args).current_dir(env!("CARGO_MANIFEST_DIR")).output();
    out.ok()
        .filter(|o| o.status.success())
        .map_or_else(|| "unknown".into(), |o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

impl Run {
    /// Scenario and number of terminals, as budgets name them.
    pub fn name(&self) -> String {
        label(&self.scenario, self.terminals)
    }

    /// Decides whether the figures may be used, and records why not.
    pub fn check(&mut self) {
        self.background_limit_percent = BUSY;
        self.problems.clear();
        // Memory is mostly taken while the terminals start, so that time counts too.
        for (when, load) in
            [("at the start", self.preparation_cpu_percent), ("during the run", self.background_cpu_percent)]
        {
            match load {
                Some(b) if b <= BUSY => {}
                Some(b) => self.problems.push(format!(
                    "the machine was busy {when}: other programs used {b:.0}% of the processor, limit {BUSY:.0}%"
                )),
                None => self.problems.push(format!("the background load {when} is unknown")),
            }
        }
        if !self.release() {
            self.problems.push("not a release build".into());
        }
        self.valid = self.problems.is_empty();
    }

    pub fn release(&self) -> bool {
        self.build == "release"
    }
}

impl fmt::Display for Run {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let get = |name: &str| self.metrics.get(name).copied().unwrap_or(f64::NAN);
        let spread = |name: &str| {
            if !self.metrics.contains_key(&format!("{name}_p50_ms")) {
                return "none".into();
            }
            let [a, b, c, d] = ["p50", "p95", "p99", "max"].map(|q| get(&format!("{name}_{q}_ms")));
            format!("p50 {a:.1} p95 {b:.1} p99 {c:.1} max {d:.1} ms")
        };
        writeln!(
            f,
            "{:<9} n={:<2} private {:>3.0} MB  ws {:>3.0} MB  cpu {:>5.2}%  {:>5.1} fps  {} frames  up in {:.1} s",
            self.scenario,
            self.terminals,
            get("private_mb"),
            get("working_set_mb"),
            get("cpu_percent"),
            get("fps"),
            get("frames"),
            get("start_seconds"),
        )?;
        writeln!(
            f,
            "          gpu {:.0} MB dedicated {:.0} MB shared | {} handles {} threads | children {} procs {:.0} MB cpu {:.2}% | out {:.1} MB/s",
            get("gpu_dedicated_mb"),
            get("gpu_shared_mb"),
            get("handles"),
            get("threads"),
            get("child_processes"),
            get("child_private_mb"),
            get("child_cpu_percent"),
            get("output_mb_s"),
        )?;
        writeln!(f, "          frame cpu {} | frame gap {}", spread("frame_cpu"), spread("frame_gap"))?;
        if self.metrics.contains_key("latency_p50_ms") {
            writeln!(f, "          key to drawn echo {}", spread("latency"))?;
        }
        if self.metrics.contains_key("churned") {
            writeln!(f, "          {} terminals opened and closed", get("churned"))?;
        }
        match self.background_cpu_percent {
            Some(b) if self.valid => {
                write!(f, "          valid, other programs used {b:.1}% of the processor")
            }
            _ => write!(f, "          NOT VALID: {}", self.problems.join("; ")),
        }
    }
}

impl Results {
    pub fn new(runs: Vec<Run>) -> Self {
        Self { version: VERSION, runs }
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let all: Self = read_json(path)?;
        if all.version != VERSION {
            return Err(format!("{}: version {} is not supported", path.display(), all.version));
        }
        Ok(all)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())? + "\n";
        orbit::persist::write_atomic(path, text.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// Adds `<name>_p50_ms`, p95, p99 and max. Adds nothing without samples.
pub fn add_percentiles(metrics: &mut Metrics, name: &str, samples: &mut [f32]) {
    if samples.is_empty() {
        return;
    }
    samples.sort_by(f32::total_cmp);
    for (label, q) in [("p50", 0.5), ("p95", 0.95), ("p99", 0.99), ("max", 1.0)] {
        let v = samples[((samples.len() - 1) as f64 * q) as usize];
        metrics.insert(format!("{name}_{label}_ms"), round(v.into()));
    }
}

/// Two decimals are enough for every figure and keep the files readable.
pub fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(background: Option<f64>, build: &str) -> Run {
        let mut r = Run {
            scenario: "idle".into(),
            terminals: 10,
            preparation_cpu_percent: Some(1.0),
            background_cpu_percent: background,
            build: build.into(),
            ..Default::default()
        };
        r.check();
        r
    }

    #[test]
    fn a_quiet_release_run_is_valid() {
        let r = run(Some(9.9), "release");
        assert!(r.valid && r.problems.is_empty(), "{r:?}");
        assert_eq!(r.name(), "idle 10");
    }

    #[test]
    fn a_busy_machine_makes_the_run_invalid_and_the_result_says_why() {
        let r = run(Some(43.2), "release");
        assert!(!r.valid);
        assert_eq!(r.problems.len(), 1);
        assert!(r.problems[0].contains("43"), "{:?}", r.problems);
        assert_eq!(r.background_limit_percent, BUSY);
    }

    #[test]
    fn a_debug_build_is_never_valid() {
        assert!(!run(Some(0.0), "debug").valid);
    }

    #[test]
    fn an_unknown_background_load_is_not_taken_for_a_quiet_machine() {
        assert!(!run(None, "release").valid);
    }

    #[test]
    fn a_busy_start_makes_the_run_invalid_because_memory_is_taken_then() {
        for start in [Some(60.0), None] {
            let mut r = run(Some(1.0), "release");
            r.preparation_cpu_percent = start;
            r.check();
            assert!(!r.valid && r.problems.len() == 1, "{r:?}");
        }
    }

    #[test]
    fn percentiles_come_from_the_sorted_samples() {
        let mut m = Metrics::new();
        let mut samples: Vec<f32> = (0..=100).rev().map(|i| i as f32).collect();
        add_percentiles(&mut m, "frame", &mut samples);
        let want = [("frame_max_ms", 100.0), ("frame_p50_ms", 50.0), ("frame_p95_ms", 95.0)];
        assert_eq!(m.len(), 4);
        for (name, v) in want.into_iter().chain([("frame_p99_ms", 99.0)]) {
            assert_eq!(m[name], v, "{name}");
        }
        let before = m.clone();
        add_percentiles(&mut m, "none", &mut []);
        assert_eq!(m, before);
    }

    #[test]
    fn results_survive_a_file_and_unknown_versions_are_refused() {
        let dir = std::env::temp_dir().join(format!("orbit-bench-test-{}", orbit::platform::uuid_v4()));
        let path = dir.join("deep/out.json");
        let mut r = run(Some(1.0), "release");
        r.metrics.insert("private_mb".into(), 164.25);
        let all = Results::new(vec![r, run(None, "release")]);
        all.save(&path).unwrap();
        assert_eq!(Results::load(&path).unwrap(), all);
        std::fs::write(&path, r#"{"version":99,"runs":[]}"#).unwrap();
        assert!(Results::load(&path).unwrap_err().contains("99"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
