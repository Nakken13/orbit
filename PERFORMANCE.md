# Performance

Release build, 2026-12-23. i5-11300H, 23.7 GB, Windows 11 build 26300, 1600x900 window at 100%.
**Other programs kept the CPU at 100% throughout.** Memory and Orbit's own CPU time are usable;
frame rates and latency are pessimistic and must be measured again on a quiet machine.
Runs last 4-5 s. Terminals run a small fixture, not Claude Code, whose own memory comes on top.
**Memory with terminals is too high in these tables**: the bench opened them before Orbit knew the size
of a character, with 1000 x 1000 cells each. Corrected on 2026-12-24, figures to be measured again.

| Terminals, idle | Private | Working set | CPU | Target (private) |
|---|---|---|---|---|
| 0 | 79-80 MB (see below) | 70 MB | 0-0.4% | < 80 MB: borderline |
| 1 | 93 MB | 77 MB | 0.1% | |
| 4 | 120 MB | 99 MB | < 0.1% | < 130 MB: met |
| 10 | 164 MB | 124 MB | < 0.1% | < 220 MB: met |
| 20 | 213 MB | 150 MB | < 0.1% | < 350 MB: met |

The real `orbit.exe`, empty, used 114 MB in one launch and 59 MB in another. The first launch of a new
binary is the higher one each time; the OpenGL driver is the suspected cause, not confirmed.

| Scenario | Private | CPU | Frame CPU p50 / p99 |
|---|---|---|---|
| 10 with steady output | 167 MB | 0.5% | 1.5 / 2.4 ms |
| 4, one flooding | 110 MB | 0.6% | 1.6 / 2.3 ms |
| 10 all flooding, visible | 225 MB | 1.5% | 2.5 / 10.9 ms |
| 10 all flooding, off-screen | 194 MB | 0.7% | almost no frames |
| 20 in overview | 211 MB | < 0.1% | almost no frames |
| Camera moving over 10 | 175 MB | 1.1% | 2.1 / 5.4 ms |
| Opening and closing, 2 per second | 120 MB | 1.0% | 1.0 / 13.9 ms |
| 10 minimized | 150 MB | 0.1% | none |

- **60 FPS navigation**: not demonstrated. 130 fps in one run and 28 fps in another, both with p99 gaps
  above 70 ms. Orbit needs about 5 ms per frame at p99, so the rest is waiting for the CPU.
- **Input latency**: 71 ms median from key to drawn echo. A pseudoconsole echo with no window took
  115 ms median at the same time, so the machine load dominates and Orbit's share is unknown.
- **Not measured**: GPU memory, long runs (hours), Claude Code's own memory.

## Measuring

Release build only, with nothing else running. The programs that play the terminals are built first:

```
cargo build --release --bins
cargo run --release --example bench -- set
cargo run --release --example bench -- compare
```

| Command | Effect |
|---|---|
| `bench idle 10 8` | One run: scenario, terminals, seconds. `--json out.json` stores it |
| `bench idle 10 8 --runs 3` | Three runs, each in a new process, stored in `idle-10.json` |
| `bench set` | The standard scenarios, three runs each, about five minutes |
| `bench compare [results] [--budgets file]` | Applies `examples/bench/budgets.json` |

- Results go to `target/release/bench/results.json` unless `--json` says otherwise. Each run holds the
  commit, computer, window size, background load and every figure. The commit is read when the bench
  starts, so go through `cargo run`.
- **Valid runs**: a run is invalid when other programs use more than 10% of the processor, while the
  terminals start or during the measurement, or in a debug build. The result says so and `compare`
  ignores it. `set` does not start on a busy machine. `--allow-busy` overrides both, only to check the
  tool itself.
- **Noise**: the runs of one scenario are spread over the whole set, and runs spoiled by other programs
  are made once more, nine at most. A figure is a regression when it is above its budget in every valid
  run, and unsettled when only most runs are above.
- `compare` ends with 0 when every budget is met, 1 for a regression, 2 when the runs give no answer:
  too few, in disagreement, or from different commits or computers.
- `--leak 20` keeps 20 MB on purpose, to check that `compare` notices. Only a budget with less than
  20 MB of room can, such as `idle 0`.
- Not covered: load that other programs put on the graphics card. When the terminals fill the processor
  themselves (`floods`), other programs get less of it and the background load reads too low.
- After a change to the bench or its budgets: `cargo test --example bench`, which plain `cargo test`
  leaves out.
