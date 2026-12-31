# Performance

Baseline of 2026-12-24, commit `fe27c05`, release build, before the interface changes of 2.0.
i5-11300H, 23.7 GB, RTX 3050 Laptop, Windows 11 build 26300, display at 180 Hz, 1600x900 window at 100%.
**Quiet machine**: other programs used 2.0-8.1% of the processor while the terminals started and 1.4-5.6%
during the measurement. Three valid runs per scenario, each in a new process, 4-7 s long. A 28th run was
spoiled by other programs, made again and is not counted.
Terminals run a small fixture, not Claude Code, whose own memory comes on top.

| Scenario | Private memory, 3 runs | Median | Budget | Brief's target |
|---|---|---|---|---|
| Empty | 89.2, 88.0, 88.1 MB | 88 MB | 80 MB | < 80 MB: **not reached** |
| 4 idle | 122.2, 123.3, 121.7 MB | 122 MB | 130 MB | < 130 MB: met |
| 10 idle | 153.1, 152.9, 156.1 MB | 153 MB | 168 MB | < 220 MB: met |
| 20 idle | 207.7, 208.6, 211.1 MB | 209 MB | 229 MB | < 350 MB: met |
| 15 fake Claude sessions | 181.1, 180.8, 180.4 MB | 181 MB | 198 MB | |
| 10 all flooding, visible | 214.8, 216.2, 218.7 MB | 216 MB | 220 MB | |
| Camera moving over 10 | 161.8, 167.5, 163.5 MB | 163 MB | 179 MB | |
| 1, typing | 98.9, 104.3, 100.0 MB | 100 MB | 110 MB | |
| 10 minimized | 153.4, 153.1, 153.2 MB | 153 MB | 168 MB | |

| Figure | 3 runs | Budget | Brief's target |
|---|---|---|---|
| Processor, empty | 0.12, 0.12, 0.12% | 0.16% | < 1%: met |
| Processor, 4 idle | 0.08, 0.12, 0.00% | 0.16% | < 1%: met |
| Processor, 10 idle | 0.00, 0.12, 0.00% | 0.16% | < 1%: met |
| Processor, 20 idle | 0.00, 0.00, 0.04% | 0.16% | < 1%: met |
| 10 flooding: frame processor time p99 | 4.56, 4.60, 4.40 ms | 5.01 ms | |
| 10 flooding: time between frames p99 | 8.06, 7.98, 8.00 ms | 8.80 ms | 60 images per second (16.7 ms): met |
| Camera over 10: frame processor time p99 | 1.94, 1.81, 1.81 ms | 1.99 ms | |
| Camera over 10: time between frames p99 | 6.05, 5.94, 5.99 ms | 6.58 ms | 60 images per second (16.7 ms): met |
| Key to drawn echo p50 | 5.11, 5.15, 5.09 ms | 5.62 ms | |
| Key to drawn echo p95 | 5.43, 5.46, 5.45 ms | 5.99 ms | |

## What is reached and what is not

- **Empty window under 80 MB: not reached.** 88 MB in every run. The budget stays at the target, so
  `bench compare` ends with 1 until the memory goes down or the owner accepts another figure.
- **60 images per second: reached in the two scenarios measured**, 10 terminals flooding (171-173 per
  second) and the camera moving over 10 (173-174). Each camera run holds one gap of 245 ms: the bench
  waits that long for its first measured frame, before the camera moves. Two later runs, on a busy
  machine, placed it there.
  The bench window is outside the visible screen, so these are the frames Orbit draws, not images seen.
  Not measured: 20 terminals in motion, a larger window, 150% scale, battery power.
- **Key to drawn echo**: p99 is 13.1, 20.0 and 17.4 ms, too spread for a budget. The share of the
  pseudoconsole (`examples/echo_latency.rs`) has not been measured on a quiet machine.
- **Graphics memory**: 24-29 MB dedicated and 13-24 MB shared, without a budget.
- **Not measured**: long runs (hours), Claude Code's own memory, the real `orbit.exe` on a quiet machine.
  On 2026-12-23, on a busy one, it used 114 MB empty in one launch and 59 MB in another.

## Moving objects, no valid run yet

`bench drag 4 6 --runs 3` moves 200 selected objects out of 1000, beside 4 terminals. Measured on 2026-12-31,
commit `f929357`, while other programs used 44-87% of the processor: the bench calls all six runs invalid, and
no budget uses them. Other programs can only make these figures worse.

| Other programs | Frame processor time p99 | Time between frames p99 | Longest gap |
|---|---|---|---|
| 44-52%, five runs | 8.7-11.1 ms | 9.0-12.9 ms | 12-219 ms |
| 87%, one run | 25.6 ms | 56.8 ms | 146 ms |

- The five runs keep the 16.7 ms of 60 images per second at p99; the sixth does not. To be measured again on a
  quiet machine.
- **Finding what is under the pointer** among 1000 objects: 18-43 microseconds on average over 1000 searches
  that cannot end early. The limit of 200 is met, whatever the load.
- Turning a document into JSON took 1.2 ms for 1000 short notes and 51 ms for 500 notes of 64 KB, also on a
  busy machine. The thread that writes does it, not a frame.

## Budgets

`examples/bench/budgets.json` holds the median of the three runs plus 10%, rounded down, and never more
than the brief's target. Two choices:

- Idle processor time is counted in steps of 0.04%, and several runs show 0. All idle scenarios share the
  highest median, 0.12%, plus 10%, rounded up to the next step.
- The 220 MB asked for 10 terminals also limits the flooding scenario, which leaves it 4 MB of room.

Time between frames and echo depend on the display rate: on a 60 Hz display they go over these budgets
without any regression.

## Older figures, not valid

Scenarios outside the standard set, last measured on 2026-12-23 with the processor at 100% and with
terminals of 1000 x 1000 cells, a fault of the bench corrected since. Memory is too high, frame times are
pessimistic, no budget uses them.

| Scenario | Private | CPU | Frame CPU p50 / p99 |
|---|---|---|---|
| 10 with steady output | 167 MB | 0.5% | 1.5 / 2.4 ms |
| 4, one flooding | 110 MB | 0.6% | 1.6 / 2.3 ms |
| 10 all flooding, off-screen | 194 MB | 0.7% | almost no frames |
| 20 in overview | 211 MB | < 0.1% | almost no frames |
| Opening and closing, 2 per second | 120 MB | 1.0% | 1.0 / 13.9 ms |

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
| `bench drag 4 6` | Moves 200 of 1000 objects beside 4 terminals. `hit_us`, in the stored file only, is the time to find what is under the pointer |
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
