<!-- This page is public: no terminal content, prompt, conversation, real path or name. -->

## What changes for the user

<!-- One or two sentences that could go into CHANGELOG.md. "Nothing" is a valid answer. -->

## How it was checked

<!-- Commands and results. Gallery images for the interface, bench figures for a performance claim. -->

## What was not checked

<!-- For example a real window, another display scale, or the real Claude Code. -->

## Before asking for a review

- [ ] `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test --all-targets` pass.
- [ ] Changed behavior has a test, with `orbit-fixture` and never the real Claude Code.
- [ ] Changed saved data has an upgrade step and a test with old data, or saved data did not change.
- [ ] A new dependency is in `DECISIONS.md` with its size and license, or there is none.
