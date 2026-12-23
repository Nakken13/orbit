# Performance plan

The measured figures are in `PERFORMANCE.md`. Orbit already beats the memory targets with 4, 10 and 20 terminals, so 2.0 must protect them rather than aim at the looser targets.

## Budgets

Provisional until `e17-baseline-budgets` replaces them with a quiet-machine baseline plus 10%.

| Scenario | Measured (busy machine) | Brief's target | Provisional budget |
|---|---|---|---|
| Empty, private memory | 79-80 MB (59-114 for the real program) | under 80 MB | 80 MB, not reached reliably today |
| 4 terminals | 120 MB | under 130 MB | 130 MB |
| 10 terminals | 164 MB | under 220 MB | 180 MB |
| 20 terminals | 213 MB | under 350 MB | 235 MB |
| Idle processor | under 0.4% | under 1% | 0.5% |
| Frame processor time, 10 flooding | p50 2.5, p99 10.9 ms | 60 images per second | p99 8 ms |
| Camera over 10 terminals | p99 5.4 ms | 60 images per second | p99 6 ms |
| Key to drawn echo | 71 ms, not meaningful | - | after the baseline |

Not measured yet: GPU memory, 60 images per second, hours of use, children of Claude Code.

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
