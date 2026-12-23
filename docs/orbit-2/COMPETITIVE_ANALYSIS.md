# Competitive analysis

Main reference: SymVibe (symvibe.com), read on 2026-12-23: home page, part of the documentation and the changelog. Its videos could not be viewed and the application was not run (macOS only).

**Documented** = described with behaviour in its documentation. **Claim** = marketing text only. **Orbit** = our own recommendation.

## SymVibe facts

- macOS 14 or later on Apple Silicon. No Windows build.
- Pro plan 19 USD per month. Account required; it locks after 15 minutes offline.
- Planner and voice data go to outside services.
- No published memory or processor figures.

## Comparison

| Area | SymVibe | Source | Orbit today | Orbit 2.0 decision |
|---|---|---|---|---|
| Live state | Opt-in for Claude Code and Codex, by editing their settings files; otherwise recent output means Working | Documented | Hooks per session, reported or inferred | Keep, add activity (E06) |
| Global view | Mission map with filters and inspector | Documented | Attention queue | Mission Control plus one-by-one handling (E06) |
| Handoff | Summary written by AI, typed and submitted | Documented | None | Document made without AI, inserted by the user, never submitted (E13) |
| Restore | Layout saved, processes and history lost | Documented | Same, with conversation resume | Choice of sessions, crash recovery (E12) |
| Canvas | 20-300% zoom, 80 undo steps, nothing snaps | Documented | 5-300%, 100 steps, snapping | Equal spacing, frames (E03) |
| Presets | 18; saved layouts lose groups, links and contents | Documented | Sessions and groups | Templates with notes and links (E07) |
| Notes, boards, files, Git, web tiles, usage | Present | Partly documented, otherwise claims | Mostly absent | E08, E10, E11, E14; web only after measurement (E15) |
| Voice, planner, drawing | Present | Claim | Absent | Not planned |

## Where Orbit can be better

1. Windows native, small, and its cost is measured in public.
2. States that say how they are known.
3. No account, no data sent out, free.
4. Handling several interventions without losing one's place.
5. Clear conflict warnings between sessions and worktrees.

## Interaction references

General ideas only, from our own knowledge of these products; nothing is copied.

| Product | Idea kept | Task |
|---|---|---|
| Figma | Contextual toolbar, equal-gap guides, one selection model for all objects | `e02-contextual-toolbar`, `e03-layout-tools`, `e08-object-editing` |
| Linear | Dense lists worked by keyboard, quiet status colors | `e06-mission-control` |
| Raycast | One field to find and act, second step for a target | `e03-command-palette` |
| Arc | Looking at something without leaving the current place | `e03-peek` |
| Native terminals | Exact input, search with count, stable scrolling | `e04-terminal-search-scroll` |

SymVibe's name, look, texts, icons, presets and exact layouts must not be reused.
