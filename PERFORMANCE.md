# Performance

Release build, 2026-12-23. i5-11300H, 23.7 GB, Windows 11 build 26300, 1600x900 window at 100%.
**Other programs kept the CPU at 100% throughout.** Memory and Orbit's own CPU time are usable;
frame rates and latency are pessimistic and must be measured again on a quiet machine.
Runs last 4-5 s. Terminals run a small fixture, not Claude Code, whose own memory comes on top.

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
