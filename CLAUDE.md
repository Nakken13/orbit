# Orbit

Native Windows workspace for many terminals and Claude Code sessions. Rust, egui, OpenGL. Read `AGENTS.md` for the map, commands and code rules. `README.md`, `ARCHITECTURE.md`, `DECISIONS.md` and `PERFORMANCE.md` describe what exists; `docs/orbit-2/` describes release 2.0.

## Rules that always apply

- Never send a prompt to the real Claude Code, from Orbit, tests, examples or scripts. Use `orbit-fixture`. Paid calls: 0 EUR allowed.
- Never open or change `%APPDATA%\Orbit`: set `ORBIT_DATA_DIR`. Never close the owner's running `orbit.exe`.
- Never push, publish, tag or change GitHub settings without a request.
- Saved data, terminal input, ending processes, hook pipe, permissions and Git trust are risky zones: test at once, deep review at closure.
- Full test suites, release builds and benches: `python ~/.claude/heavy.py <command>`, in the background. Targeted tests run directly.
- Do not claim a performance result without a measurement.

## graphify

If `graphify-out/graph.json` exists, use `graphify query "<question>"` before reading files in bulk. Otherwise ignore this line.

## Skill routing

- Undecided interface or flow: `designer` persona, then a native render from the gallery. Web component skills do not apply.
- Bug or failing test: `systematic-debugging` first. Feature or fix: `test-driven-development`.
- Interface change: gallery images at 1366x768, 1920x1080 and 150% before saying it is done.
- Pipe, tokens, Git execution, imported templates: `security-review` before merging.
- Before saying done or tested: `verification-before-completion`.
- Closing a task: `/crew-close-task`, which sizes the reviews.

## Personas

`ceo` scope and priority, `manager` task breakdown, `architect` structuring technical choice, `designer` interface decision, `comms` texts for the public. Only when there are two real options or more. They never implement.

## Crew Mates

- `/crew-start` starts or resumes work, `/crew-status` and `/crew-count` report, `/crew-new-task` adds a task, `/crew-close-task` closes one. `/crew-dashboard`, `/crew-collab`, `/crew-update` and `/crew-version` also exist.
- `crew/` is the only source of truth for tasks. It is ignored by Git and exists only in the main checkout: resolve the root before writing there.
- Read `crew/CLAUDE_CONTEXT/LIFECYCLE.md` before moving a task or editing `crew/CLAUDE_BATCH.md` by hand.
- One batch, one session. Wiring files and tasks that must not run together: `docs/orbit-2/EXECUTION_WAVES.md`.

## Context

- Read the task, the section of the specification it names, and the files of its zone. Bound reads of files over 100 lines with a search.
- Never print the full output of a long command. Suggest a new session around 150k tokens.
