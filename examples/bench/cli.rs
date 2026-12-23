//! Command line, and the runs made one after the other.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::machine;
use crate::results::{BUSY, COMMIT, Results, Run, commit};
use crate::scenario::{SET, Scenario};

const USAGE: &str = "\
bench <scenario> <terminals> <seconds> [--runs N] [--json file] [--leak MB]
bench set [--runs N] [--json file] [--leak MB] [--allow-busy]
bench compare [results] [--budgets file] [--allow-busy]";

/// Used without `--budgets`.
pub const BUDGETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/bench/budgets.json");
/// Where the standard set goes without `--json`, and what `compare` reads.
pub const RESULTS: &str = "results.json";

#[derive(Debug, PartialEq)]
pub enum Command {
    /// One measurement in this process.
    Run {
        scenario: Scenario,
        json: Option<PathBuf>,
    },
    /// Several measurements, each in its own process. `file` is the name used without `--json`.
    Repeat {
        scenarios: Vec<Scenario>,
        runs: usize,
        allow_busy: bool,
        json: Option<PathBuf>,
        file: String,
    },
    Compare {
        results: Option<PathBuf>,
        budgets: PathBuf,
        allow_busy: bool,
    },
}

pub fn parse(args: &[&str]) -> Result<Command, String> {
    let mut words = Vec::new();
    let mut options: Vec<(&str, &str)> = Vec::new();
    let mut rest = args.iter().copied();
    while let Some(a) = rest.next() {
        match a {
            "--allow-busy" => options.push((a, "")),
            _ if a.starts_with("--") => {
                let value = rest.next().filter(|v| !v.starts_with("--"));
                options.push((a, value.ok_or_else(|| format!("{a} needs a value"))?));
            }
            _ => words.push(a),
        }
    }
    let known: &[&str] = match words.first() {
        Some(&"compare") => &["--budgets", "--allow-busy"],
        Some(_) => &["--json", "--runs", "--leak", "--allow-busy"],
        None => return Err(USAGE.into()),
    };
    if let Some((o, _)) = options.iter().find(|(o, _)| !known.contains(o)) {
        return Err(format!("{o} does not apply here\n{USAGE}"));
    }
    let option = |name: &str| options.iter().rev().find(|(o, _)| *o == name).map(|(_, v)| *v);
    let count = |name: &str, default: usize| match option(name) {
        Some(v) => v.parse().map_err(|_| format!("{name} needs a whole number, not {v}")),
        None => Ok(default),
    };
    let allow_busy = option("--allow-busy").is_some();
    let json = option("--json").map(PathBuf::from);
    let leak_mb = count("--leak", 0)?;
    let scenario =
        |name, terminals, seconds| Scenario::new(name, terminals, seconds).map(|s| Scenario { leak_mb, ..s });
    match words[..] {
        ["compare"] | ["compare", _] => Ok(Command::Compare {
            results: words.get(1).map(PathBuf::from),
            budgets: option("--budgets").unwrap_or(BUDGETS).into(),
            allow_busy,
        }),
        ["set"] => {
            let scenarios = SET.iter().map(|&(n, t, s)| scenario(n, t, s)).collect::<Result<_, _>>()?;
            let runs = at_least_one(count("--runs", 3)?)?;
            Ok(Command::Repeat { scenarios, runs, allow_busy, json, file: RESULTS.into() })
        }
        [name, terminals, seconds] => {
            let count_of =
                terminals.parse().map_err(|_| format!("{terminals} is not a number of terminals"))?;
            let time = seconds.parse().map_err(|_| format!("{seconds} is not a number of seconds"))?;
            let scenario = scenario(name, count_of, time)?;
            match at_least_one(count("--runs", 1)?)? {
                1 => Ok(Command::Run { scenario, json }),
                // Naming one scenario is a choice; only the long set refuses to start on a busy machine.
                runs => {
                    let file = format!("{name}-{count_of}.json");
                    Ok(Command::Repeat { scenarios: vec![scenario], runs, allow_busy: true, json, file })
                }
            }
        }
        _ => Err(USAGE.into()),
    }
}

fn at_least_one(runs: usize) -> Result<usize, String> {
    if runs > 0 { Ok(runs) } else { Err("--runs needs at least 1".into()) }
}

/// Reads the run that a child process has just stored, once.
fn take_run(part: &Path, wanted: &Scenario) -> Result<Run, String> {
    let mut runs = Results::load(part)?.runs;
    std::fs::remove_file(part).map_err(|e| format!("{}: {e}", part.display()))?;
    let run = runs.pop().filter(|r| r.name() == wanted.label());
    run.ok_or_else(|| format!("{} stored something else", wanted.label()))
}

/// Makes `runs` rounds and stores the results after each run. A passing load then does not touch every
/// run of a scenario. With `again`, runs spoiled by the load are made once more, at most one round.
fn rounds(
    scenarios: &[Scenario],
    runs: usize,
    again: bool,
    json: &Path,
    mut measure: impl FnMut(&Scenario) -> Result<Run, String>,
) -> Result<Results, String> {
    let mut all = Results::new(Vec::new());
    let mut make = |s: &Scenario, all: &mut Results| {
        all.runs.push(measure(s)?);
        all.save(json)
    };
    for round in 1..=runs {
        println!("\nRound {round} of {runs}");
        for s in scenarios {
            make(s, &mut all)?;
        }
    }
    if again {
        let spoiled = all.runs.iter().zip(scenarios.iter().cycle()).filter(|(r, _)| !r.valid && r.release());
        let spoiled: Vec<&Scenario> = spoiled.map(|(_, s)| s).take(scenarios.len()).collect();
        if !spoiled.is_empty() {
            println!("\nOnce more: {} runs spoiled by other programs", spoiled.len());
        }
        for s in spoiled {
            make(s, &mut all)?;
        }
    }
    Ok(all)
}

/// Makes the runs one after the other, each in a new process.
pub fn repeat(scenarios: &[Scenario], runs: usize, allow_busy: bool, json: &Path) -> Result<(), String> {
    if !allow_busy {
        let before = machine::sample();
        std::thread::sleep(Duration::from_secs(2));
        let load = machine::shares(&before, &machine::sample()).map_or(100.0, |s| s.background);
        if load > BUSY {
            return Err(format!(
                "The machine is busy: other programs use {load:.0}% of the processor, limit {BUSY:.0}%. \
                 No run would be valid. Close them, or pass --allow-busy."
            ));
        }
    }
    let part = json.with_extension("part");
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // Read once: a change of the checkout during the set does not change what is measured.
    let commit = commit();
    let measure = |s: &Scenario| {
        let status = std::process::Command::new(&exe)
            .args([s.plan.name, &s.terminals.to_string(), &s.seconds.to_string()])
            .args(["--leak", &s.leak_mb.to_string(), "--json"])
            .arg(&part)
            .env(COMMIT, &commit)
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("{} failed", s.label()));
        }
        take_run(&part, s)
    };
    println!("First launch, not recorded: a new build uses more memory the first time.");
    measure(&Scenario::new("idle", 0, 1.0)?)?;
    let all = rounds(scenarios, runs, !allow_busy, json, measure)?;
    let valid = all.runs.iter().filter(|r| r.valid).count();
    println!("\n{valid} of {} runs are valid. Stored in {}", all.runs.len(), json.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scenario(name: &str, terminals: usize, seconds: f32) -> Scenario {
        Scenario::new(name, terminals, seconds).unwrap()
    }

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("orbit-{name}-{}.json", orbit::platform::uuid_v4()))
    }

    #[test]
    fn the_command_line_of_version_1_still_means_one_run() {
        let want = Command::Run { scenario: scenario("idle", 10, 5.0), json: None };
        assert_eq!(parse(&["idle", "10", "5"]), Ok(want));
    }

    #[test]
    fn options_may_follow_a_scenario() {
        let leaking = Scenario { leak_mb: 20, ..scenario("claude", 15, 8.5) };
        let want = Command::Run { scenario: leaking, json: Some("out.json".into()) };
        assert_eq!(parse(&["claude", "15", "8.5", "--json", "out.json", "--leak", "20"]), Ok(want));
    }

    #[test]
    fn several_runs_of_one_scenario_do_not_replace_the_stored_set() {
        let want = Command::Repeat {
            scenarios: vec![scenario("idle", 10, 8.0)],
            runs: 3,
            allow_busy: true,
            json: None,
            file: "idle-10.json".into(),
        };
        assert_eq!(parse(&["idle", "10", "8", "--runs", "3"]), Ok(want));
    }

    #[test]
    fn the_set_makes_three_runs_of_every_standard_scenario() {
        let Ok(Command::Repeat { scenarios, runs, allow_busy, file, .. }) = parse(&["set"]) else { panic!() };
        assert_eq!((scenarios.len(), runs, allow_busy), (SET.len(), 3, false));
        assert_eq!(file, "results.json");
        let Ok(Command::Repeat { scenarios, runs, allow_busy, .. }) =
            parse(&["set", "--runs", "1", "--allow-busy", "--leak", "20"])
        else {
            panic!()
        };
        assert_eq!((runs, allow_busy), (1, true));
        assert!(scenarios.iter().all(|s| s.leak_mb == 20));
    }

    #[test]
    fn compare_has_defaults_for_both_files() {
        let want = Command::Compare { results: None, budgets: BUDGETS.into(), allow_busy: false };
        assert_eq!(parse(&["compare"]), Ok(want));
        let want = Command::Compare { results: Some("a".into()), budgets: "b".into(), allow_busy: true };
        assert_eq!(parse(&["compare", "a", "--budgets", "b", "--allow-busy"]), Ok(want));
    }

    #[test]
    fn a_run_is_taken_once_and_only_under_its_own_name() {
        let part = temp("part");
        let idle = Run { scenario: "idle".into(), terminals: 4, ..Default::default() };
        let store = || Results::new(vec![idle.clone()]).save(&part).unwrap();
        store();
        assert_eq!(take_run(&part, &scenario("idle", 4, 5.0)), Ok(idle.clone()));
        // A child that stored nothing must not leave the previous run to be counted again.
        assert!(take_run(&part, &scenario("idle", 4, 5.0)).is_err());
        store();
        assert!(take_run(&part, &scenario("idle", 10, 5.0)).is_err());
    }

    /// Runs two scenarios twice; the runs at `busy` positions are spoiled. Returns the order of the runs.
    fn order(again: bool, build: &str, busy: &[usize]) -> Vec<String> {
        let json = temp("rounds");
        let mut made = 0;
        let all = rounds(&[scenario("idle", 0, 1.0), scenario("camera", 10, 1.0)], 2, again, &json, |s| {
            let load = if busy.contains(&made) { 80.0 } else { 1.0 };
            made += 1;
            let mut r = Run {
                scenario: s.plan.name.into(),
                terminals: s.terminals,
                build: build.into(),
                preparation_cpu_percent: Some(1.0),
                background_cpu_percent: Some(load),
                ..Default::default()
            };
            r.check();
            Ok(r)
        })
        .unwrap();
        assert_eq!(Results::load(&json).unwrap(), all);
        std::fs::remove_file(&json).unwrap();
        all.runs.iter().map(Run::name).collect()
    }

    #[test]
    fn rounds_alternate_and_spoiled_runs_are_made_once_more() {
        let two_rounds = ["idle 0", "camera 10", "idle 0", "camera 10"];
        assert_eq!(order(true, "release", &[]), two_rounds);
        // The fifth run replaces the second and is spoiled too: it is not made again.
        assert_eq!(order(true, "release", &[1, 4]), [&two_rounds[..], &["camera 10"]].concat());
        assert_eq!(order(false, "release", &[1]), two_rounds);
        // On a machine that stays busy, the set ends after one more round.
        assert_eq!(order(true, "release", &[0, 1, 2, 3]).len(), 6);
        // Another run does not make a debug build valid.
        assert_eq!(order(true, "debug", &[]), two_rounds);
    }

    #[test]
    fn mistakes_are_refused_instead_of_measured() {
        for bad in [
            &[][..],
            &["idel", "10", "5"],
            &["idle", "10"],
            &["idle", "ten", "5"],
            &["idle", "10", "0"],
            &["idle", "10", "5", "6"],
            &["idle", "10", "5", "--jsn", "x"],
            &["idle", "10", "5", "--json"],
            &["set", "--json", "--allow-busy"],
            &["latency", "0", "5"],
            &["set", "--runs", "0"],
            &["compare", "--runs", "3"],
            &["compare", "a", "b"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
