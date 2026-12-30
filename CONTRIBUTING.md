# Contributing to Orbit

## Set up

Windows 10 1809 or later, Rust 1.95 or later (MSVC) and the Windows SDK. Build and test commands are in `README.md`. Code rules and the module map are in `AGENTS.md` and `ARCHITECTURE.md`.

## Before proposing a change

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` and `cargo test --examples` pass. The last one runs the tests of the bench and the gallery, which `cargo test` only builds.
- Interface changes come with images made by the gallery example, with its made-up data.
- A performance claim comes with a measurement from the bench example.
- Tests use `orbit-fixture`, never the real Claude Code.
- Never include real paths, prompts, conversations or terminal content in a report or image.

## Checks on GitHub

Every push and pull request runs `.github/workflows/checks.yml` on a hosted Windows machine: format, clippy on all targets, all tests, and a release build of `orbit` and `orbit-hook`. The Rust version is fixed there, and actions are fixed to a commit.

Tests start real pseudoconsoles (ConPTY), PowerShell and Git, but open no window and need no OpenGL. These are only compiled there, so check them on your computer:

- the application in a real window: display scale, focus, notifications, clipboard;
- the gallery images, which need an OpenGL driver that hosted machines do not have;
- the benchmarks and latency probes, because hosted machines vary too much;
- anything with the real Claude Code.

## Branches and commits

Short branches from `main`, one subject each. Commit messages are a clear English sentence in the imperative; no other convention.

## Pull requests

Say what changes for the user, how it was checked and what was not. Larger ideas start with an issue; the scope is in `PRODUCT.md`.
