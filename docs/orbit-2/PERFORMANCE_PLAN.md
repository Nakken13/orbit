# Performance plan

The measured figures are in `PERFORMANCE.md`. Orbit already beats the memory targets with 4, 10 and 20 terminals, so 2.0 must protect them rather than aim at the looser targets.

## Budgets

Measured on a quiet machine on 2026-12-24, commit `fe27c05`: median of three runs plus 10%, never above the brief's target. `examples/bench/budgets.json` holds every budget, `PERFORMANCE.md` the runs.

| Scenario | Baseline | Brief's target | Budget |
|---|---|---|---|
| Empty, private memory | 88 MB | under 80 MB | 80 MB, not reached |
| 4 terminals | 122 MB | under 130 MB | 130 MB |
| 10 terminals | 153 MB | under 220 MB | 168 MB |
| 20 terminals | 209 MB | under 350 MB | 229 MB |
| Idle processor | 0.12% | under 1% | 0.16% |
| Frame processor time, 10 flooding | p99 4.6 ms | 60 images per second | p99 5.01 ms |
| Camera over 10 terminals | p99 1.8 ms | 60 images per second | p99 1.99 ms |
| Key to drawn echo | p50 5.1, p95 5.5 ms | - | p50 5.62, p95 5.99 ms |

Not measured yet: 60 images per second beyond these two scenarios, hours of use, children of Claude Code.

## Cost allowed per feature

| Feature | Off or unused | In use |
|---|---|---|
| Notes and text (500) | 0 | 10 MB, within frame budget |
| Images | 0 | 64 MB cache, limit enforced |
| Previews | 0 | 16 MB cache |
| Git | no process | one worker, refresh at most every 2 s |
| Usage | no file opened | 1% processor, 30 MB while reading for the first time |
| Timeline | 0 | 0.1% processor |
| Resource center | 0 when hidden and warnings are off | sample under 5 ms every 2 s |
| Web preview | no process, no memory | counted apart from Orbit |

## Already in place, do not rebuild

Event-driven painting, wake delay by visibility, no work for hidden terminals, shared glyph cache, bounded meshes and scrollback, system fonts mapped in memory.

## When to measure

- During development: a targeted bench only if the task lists a cost.
- At each gate: all scenarios, three runs, alone on the machine, compared with budgets.
- After milestone 2: content benches and an 8-hour run.

An overrun is corrected, or accepted by the owner in writing with a reason. Benches, full test suites and release builds go through `python ~/.claude/heavy.py`, one at a time.
