# Contributing to Orbit

## Set up

Windows 10 1809 or later, Rust 1.95 or later (MSVC) and the Windows SDK. Build and test commands are in `README.md`. Code rules and the module map are in `AGENTS.md` and `ARCHITECTURE.md`.

## Before proposing a change

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass.
- Interface changes come with images made by the gallery example, with its made-up data.
- A performance claim comes with a measurement from the bench example.
- Tests use `orbit-fixture`, never the real Claude Code.
- Never include real paths, prompts, conversations or terminal content in a report or image.

## Branches and commits

Short branches from `main`, one subject each. Commit messages are a clear English sentence in the imperative; no other convention.

## Pull requests

Say what changes for the user, how it was checked and what was not. Larger ideas start with an issue; the scope is in `PRODUCT.md`.
