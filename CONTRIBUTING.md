# Contributing to Orbit

The scope is in `PRODUCT.md`. A bug or an idea starts with an issue, a security problem with the private form in `SECURITY.md`.

## Set up

- Windows 10 1809 or later, on a 64-bit Intel or AMD processor, and a graphics driver with OpenGL 2.1 or later.
- Rust 1.95 or later from [rustup](https://rustup.rs), MSVC toolchain, with `rustfmt` and `clippy` (part of the default installation).
- Visual Studio Build Tools with "Desktop development with C++", which brings the linker and the Windows SDK.
- Git for Windows. The tests run it.

Claude Code is not needed to build or test.

```
git clone https://github.com/Nakken13/orbit.git
cd orbit
cargo test --all-targets
```

## Commands

| Command | For |
|---|---|
| `cargo fmt --check` | Format |
| `cargo clippy --all-targets -- -D warnings` | Lints |
| `cargo test --all-targets` | All tests. Without `--all-targets`, those of the examples do not run |
| `cargo test --test ui`, `cargo test --lib claude::` | One area |
| `cargo build --bins` | The three programs, in `target\debug` |
| `cargo run --example gallery -- four 1920 1080 1 out.png` | An image of the interface. Needs `cargo build --bins` first; `gallery list` names the scenes |
| `cargo run --release --example bench -- idle 10 8` | A measurement. Needs `cargo build --release --bins` first |
| `powershell -ExecutionPolicy Bypass -File package.ps1` | The programs to use, in `dist\`. By default, Windows refuses to run scripts |

To try your build beside the Orbit you use, give it a data folder of its own. In PowerShell:

```
cargo build --bins
$env:ORBIT_DATA_DIR = "$env:TEMP\orbit-dev"
target\debug\orbit.exe
```

## Where to look

| To change | Start in | Tests |
|---|---|---|
| Canvas, bars, dialogs, keyboard | `src/app/`, `src/geometry/`, `src/settings/shortcuts.rs` | `tests/ui/` |
| Emulation, drawing of text, processes | `src/terminal/`, `src/pty.rs` | `tests/terminal.rs` |
| States of Claude Code sessions | `src/claude/`, with the decision for each event in `EVENTS.md` | `tests/hooks.rs` |
| Saved data, preferences | `src/persist.rs`, `src/model.rs`, `src/objects/`, `src/settings.rs` | `tests/persistence/` |
| Git | `src/git.rs` | with the code |
| Load, notifications, Windows calls | `src/platform/` | with the code |

`ARCHITECTURE.md` describes every part and how data flows, `AGENTS.md` has the code rules, `DECISIONS.md` the reasons.

## Tests without Claude Code

Tests, images and measurements never start the real Claude Code. `orbit-fixture` takes its place: it accepts the options that Orbit passes, runs the real hooks and calls no model. Only `examples/claude_probe.rs`, started by hand, opens the real program; it sends no prompt.

- Its scripts play a whole session: a permission, a question, subagents, a limit, a crash. The format and the variables are at the top of `src/bin/orbit-fixture.rs`.
- Data in tests is made up. Files go to a temporary folder, never to `%APPDATA%\Orbit`.
- To change saved data, add an upgrade step and a test that opens the old format, as in `tests/persistence/`.
- Interface changes come with images from the gallery, at 1366x768, 1920x1080 and a scale of 1.5.

## Performance

- Nothing slow during a frame: files, Git and processes go to worker threads.
- An idle window draws nothing, so no timer without something visible to update.
- A performance claim comes with figures from the bench, before and after: release build, same computer, nothing else running. `PERFORMANCE.md` § Measuring explains how, and `examples/bench/budgets.json` holds the budgets.

## Privacy

- No real path, name, prompt, conversation or terminal content in code, tests, images, issues or pull requests.
- Orbit opens no network connection and has no telemetry.
- What the hook bridge sends to Orbit is a closed list, checked by a test. A new field needs a reason, and a change in `SECURITY.md`.

## Checks on GitHub

Every push and pull request runs `.github/workflows/checks.yml` on a hosted Windows machine: the commands above and a release build of `orbit` and `orbit-hook`. A first pull request waits for approval, and a newer push replaces the run of an older one. The Rust version is fixed in that file: if clippy disagrees with yours, use `cargo +<that version> clippy`.

Tests start real pseudoconsoles (ConPTY), PowerShell and Git, but open no window. These are not checked there:

- the application in a real window: display scale, focus, notifications, clipboard;
- the gallery images, which need OpenGL and were not tried on a hosted machine;
- the benchmarks, the latency probes and one 20-second measurement among the tests, because hosted machines vary too much;
- the oldest supported versions, Windows 10 1809 and Rust 1.95;
- anything with the real Claude Code.

## Branches and commits

Short branches from `main`, one subject each. Commit messages are a clear English sentence in the imperative; no other convention.

## Pull requests

The form asks what changes for the user, how it was checked and what was not. The first answer goes to `CHANGELOG.md` when the change is merged. A larger change starts with an issue.
