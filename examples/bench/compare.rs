//! Compares stored runs with budgets.
//!
//! One run above its budget proves nothing: the driver, Windows and other programs move every
//! figure. Only a figure above its budget in every valid run is a regression.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use serde::Deserialize;

use crate::results::{Results, Run, read_json};

#[derive(Debug, Deserialize)]
pub struct Budgets {
    /// Valid runs needed before anything is decided.
    pub runs: usize,
    /// Highest accepted value by scenario ("idle 10") and metric.
    pub max: BTreeMap<String, BTreeMap<String, f64>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    Met,
    /// Above the budget in every run.
    Over,
    /// The runs disagree and the median is above the budget.
    Unsettled,
    /// Too few valid runs hold this figure.
    Missing,
}

struct Line {
    scenario: String,
    metric: String,
    max: f64,
    values: Vec<f64>,
    verdict: Verdict,
}

pub struct Report {
    /// What the runs have in common, empty without any.
    origin: String,
    /// The runs come from different commits, computers, scales or leaks.
    mixed: bool,
    lines: Vec<Line>,
    ignored: usize,
    busy: usize,
}

impl Budgets {
    pub fn load(path: &Path) -> Result<Self, String> {
        let budgets: Self = read_json(path)?;
        match budgets.max.iter().find(|(_, limits)| limits.is_empty()) {
            Some((scenario, _)) => Err(format!("{}: {scenario} has no budget", path.display())),
            None => Ok(budgets),
        }
    }
}

pub fn judge(values: &[f64], max: f64, runs: usize) -> Verdict {
    if values.len() < runs.max(1) {
        return Verdict::Missing;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len();
    let median = (sorted[(n - 1) / 2] + sorted[n / 2]) / 2.0;
    if sorted[0] > max {
        Verdict::Over
    } else if median > max {
        Verdict::Unsettled
    } else {
        Verdict::Met
    }
}

/// `allow_busy` also uses release runs made on a busy machine.
pub fn compare(results: &Results, budgets: &Budgets, allow_busy: bool) -> Report {
    let used: Vec<&Run> = results.runs.iter().filter(|r| r.valid || (allow_busy && r.release())).collect();
    let mut lines = Vec::new();
    for (scenario, limits) in &budgets.max {
        for (metric, &max) in limits {
            let runs = used.iter().filter(|r| r.name() == *scenario);
            let values: Vec<f64> = runs.filter_map(|r| r.metrics.get(metric).copied()).collect();
            let verdict = judge(&values, max, budgets.runs);
            lines.push(Line { scenario: scenario.clone(), metric: metric.clone(), max, values, verdict });
        }
    }
    let same = |a: &Run, b: &Run| {
        (&a.commit, &a.machine, a.scale, a.leak_mb) == (&b.commit, &b.machine, b.scale, b.leak_mb)
    };
    Report {
        origin: origin(&used),
        mixed: used.windows(2).any(|w| !same(w[0], w[1])),
        lines,
        ignored: results.runs.len() - used.len(),
        busy: used.iter().filter(|r| !r.valid).count(),
    }
}

fn origin(runs: &[&Run]) -> String {
    let dates = || runs.iter().map(|r| r.date.as_str());
    let (Some(run), Some(from), Some(to)) = (runs.first(), dates().min(), dates().max()) else {
        return String::new();
    };
    let leak =
        if run.leak_mb > 0 { format!(", {} MB leaked on purpose", run.leak_mb) } else { String::new() };
    format!("Commit {}, {from} to {to}, {}{leak}", run.commit, run.machine.gpu)
}

impl Report {
    /// 0: every budget met. 1: at least one regression. 2: the runs do not allow an answer.
    pub fn exit_code(&self) -> i32 {
        self.outcome().0
    }

    fn outcome(&self) -> (i32, &'static str) {
        let any = |v: Verdict| self.lines.iter().any(|l| l.verdict == v);
        if self.mixed {
            (2, "No answer: the runs differ in commit, computer, scale or leak")
        } else if any(Verdict::Over) {
            (1, "At least one figure is above its budget")
        } else if any(Verdict::Unsettled) {
            (2, "No answer yet: some runs are above a budget and some are not")
        } else if self.lines.is_empty() || any(Verdict::Missing) {
            (2, "No regression found, but not every budget could be checked")
        } else {
            (0, "Every budget is met")
        }
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.origin.is_empty() {
            writeln!(f, "{}", self.origin)?;
        }
        for l in &self.lines {
            let values: Vec<String> = l.values.iter().map(|v| format!("{v:.2}")).collect();
            let above = l.values.iter().filter(|v| **v > l.max).count();
            let verdict = match l.verdict {
                Verdict::Met if above > 0 => format!("met, {above} of {} runs above", l.values.len()),
                Verdict::Met => "met".into(),
                Verdict::Over => "REGRESSION, above in every run".into(),
                Verdict::Unsettled => "unsettled, the runs disagree: measure again".into(),
                Verdict::Missing => format!("unknown, {} usable runs", l.values.len()),
            };
            writeln!(
                f,
                "{:<12} {:<18} budget {:>7.2} | {:<28} {verdict}",
                l.scenario,
                l.metric,
                l.max,
                values.join("  ")
            )?;
        }
        if self.ignored > 0 {
            writeln!(f, "{} runs were not valid and are ignored", self.ignored)?;
        }
        if self.busy > 0 {
            writeln!(f, "{} runs made on a busy machine are included", self.busy)?;
        }
        f.write_str(self.outcome().1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::results::label;
    use crate::scenario::SET;

    fn run(private: f64, background: f64) -> Run {
        let mut r = Run {
            scenario: "idle".into(),
            terminals: 10,
            build: "release".into(),
            preparation_cpu_percent: Some(background),
            background_cpu_percent: Some(background),
            ..Default::default()
        };
        r.metrics.insert("private_mb".into(), private);
        r.check();
        r
    }

    fn budgets(json: &str) -> Budgets {
        serde_json::from_str(json).unwrap()
    }

    fn report(runs: Vec<Run>, allow_busy: bool) -> Report {
        let b = budgets(r#"{"runs":3,"max":{"idle 10":{"private_mb":180}}}"#);
        compare(&Results::new(runs), &b, allow_busy)
    }

    fn code(runs: Vec<Run>, allow_busy: bool) -> i32 {
        report(runs, allow_busy).exit_code()
    }

    #[test]
    fn a_figure_above_its_budget_in_every_run_is_a_regression() {
        assert_eq!(judge(&[184.0, 183.0, 185.0], 180.0, 3), Verdict::Over);
    }

    #[test]
    fn one_run_above_the_budget_is_noise() {
        assert_eq!(judge(&[164.0, 190.0, 165.0], 180.0, 3), Verdict::Met);
        assert_eq!(judge(&[180.0, 180.0, 180.0], 180.0, 3), Verdict::Met);
    }

    #[test]
    fn most_runs_above_the_budget_is_neither_met_nor_a_regression() {
        assert_eq!(judge(&[179.0, 183.0, 184.0], 180.0, 3), Verdict::Unsettled);
        assert_eq!(judge(&[179.0, 179.0, 184.0, 184.0], 180.0, 3), Verdict::Unsettled);
    }

    #[test]
    fn two_runs_out_of_three_decide_nothing() {
        assert_eq!(judge(&[500.0, 500.0], 180.0, 3), Verdict::Missing);
        assert_eq!(judge(&[], 180.0, 0), Verdict::Missing);
    }

    #[test]
    fn a_twenty_megabyte_leak_fails_the_comparison() {
        let quiet = [164.0, 165.0, 163.0];
        assert_eq!(code(quiet.map(|p| run(p, 2.0)).to_vec(), false), 0);
        assert_eq!(code(quiet.map(|p| run(p + 20.0, 2.0)).to_vec(), false), 1);
    }

    #[test]
    fn busy_runs_count_only_when_asked() {
        let busy = vec![run(184.0, 80.0); 3];
        assert_eq!(code(busy.clone(), false), 2);
        assert_eq!(code(busy, true), 1);
    }

    #[test]
    fn debug_runs_never_count() {
        let mut r = run(100.0, 2.0);
        r.build = "debug".into();
        r.check();
        assert_eq!(code(vec![r; 3], true), 2);
    }

    #[test]
    fn a_budget_without_figures_is_reported_and_does_not_pass() {
        let b =
            budgets(r#"{"runs":1,"max":{"idle 10":{"private_mb":180,"typo_mb":1},"camera 10":{"fps":1}}}"#);
        let r = compare(&Results::new(vec![run(100.0, 2.0)]), &b, false);
        assert_eq!(r.exit_code(), 2);
        let text = r.to_string();
        assert!(text.contains("typo_mb") && text.contains("camera 10"), "{text}");
    }

    #[test]
    fn the_report_says_which_runs_it_judged() {
        let mut r = run(100.0, 2.0);
        r.commit = "abc1234".into();
        r.date = "2026-12-24T00:12:04Z".into();
        r.leak_mb = 20;
        let text = report(vec![r; 3], false).to_string();
        for part in ["abc1234", "2026-12-24T00:12:04Z", "20 MB"] {
            assert!(text.contains(part), "{part} is missing in {text}");
        }
    }

    #[test]
    fn runs_of_different_commits_computers_or_scales_are_not_judged_together() {
        let same = || vec![run(100.0, 2.0); 3];
        assert_eq!(code(same(), false), 0);
        let changes: [fn(&mut Run); 4] = [
            |r| r.commit = "other".into(),
            |r| r.machine.gpu = "other".into(),
            |r| r.scale = 1.5,
            |r| r.leak_mb = 20,
        ];
        for change in changes {
            let mut runs = same();
            change(&mut runs[1]);
            assert_eq!(code(runs, false), 2);
        }
        // An unused run does not matter.
        let mut runs = same();
        let mut busy = run(100.0, 80.0);
        busy.commit = "other".into();
        runs.push(busy);
        assert_eq!(code(runs, false), 0);
    }

    #[test]
    fn disagreeing_runs_are_not_summed_up_as_no_regression() {
        let r = report([179.0, 183.0, 184.0].map(|p| run(p, 2.0)).to_vec(), false);
        assert_eq!(r.exit_code(), 2);
        assert!(!r.to_string().contains("No regression"), "{r}");
    }

    #[test]
    fn a_scenario_without_any_limit_is_a_mistake() {
        let path = std::env::temp_dir().join(format!("orbit-budgets-{}.json", orbit::platform::uuid_v4()));
        std::fs::write(&path, r#"{"runs":3,"max":{"idle 10":{}}}"#).unwrap();
        let loaded = Budgets::load(&path);
        std::fs::remove_file(&path).unwrap();
        assert!(loaded.unwrap_err().contains("idle 10"));
    }

    #[test]
    fn the_stored_budgets_only_name_scenarios_of_the_standard_set() {
        let b = Budgets::load(Path::new(crate::cli::BUDGETS)).unwrap();
        assert!(b.runs >= 3 && !b.max.is_empty());
        for scenario in b.max.keys() {
            assert!(SET.iter().any(|&(s, n, _)| label(s, n) == *scenario), "{scenario}");
        }
    }

    /// The baseline may only make a budget stricter than what the owner asked for.
    #[test]
    fn the_stored_budgets_are_never_looser_than_the_targets() {
        let b = Budgets::load(Path::new(crate::cli::BUDGETS)).unwrap();
        for (scenario, limits) in &b.max {
            let memory = match scenario.rsplit(' ').next().unwrap() {
                "0" => 80.0,
                "4" => 130.0,
                "10" => 220.0,
                "20" => 350.0,
                // The brief names no target for the other counts.
                _ => f64::INFINITY,
            };
            for (metric, &max) in limits {
                let target = match metric.as_str() {
                    "private_mb" => memory,
                    "cpu_percent" => 1.0,
                    "frame_cpu_p99_ms" | "frame_gap_p99_ms" => 1000.0 / 60.0,
                    _ => continue,
                };
                assert!(max <= target, "{scenario} {metric}: {max} for a target of {target}");
            }
        }
        for scenario in ["idle 0", "idle 4", "idle 10", "idle 20"] {
            assert!(b.max[scenario].contains_key("private_mb"), "{scenario}");
        }
        for scenario in ["floods 10", "camera 10"] {
            assert!(b.max[scenario].contains_key("frame_gap_p99_ms"), "{scenario}");
        }
    }
}
