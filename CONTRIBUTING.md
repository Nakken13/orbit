# Contributing to Orbit

## Set up

Windows 10 1809 or later, Rust 1.95 or later (MSVC) and the Windows SDK. Build and test commands are in `README.md`. Code rules and the module map are in `AGENTS.md` and `ARCHITECTURE.md`.

## Before proposing a change

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test --all-targets` pass. Without `--all-targets`, the tests of the examples do not run.
- Interface changes come with images made by the gallery example, with its made-up data.
- A performance claim comes with a measurement from the bench example.
- Tests use `orbit-fixture`, never the real Claude Code.
- Never include real paths, prompts, conversations or terminal content in a report or image.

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

Say what changes for the user, how it was checked and what was not. Larger ideas start with an issue; the scope is in `PRODUCT.md`.
