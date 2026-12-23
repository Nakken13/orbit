# Acceptance scenarios

Automated with scripted sessions (`orbit-fixture`) and isolated data in `tests/scenarios/` by the gate tasks. No scenario sends a prompt to Claude Code. The checks that need the real program or a person are in `e06-live-claude-validation`.

| Id | Situation | Must be true | Gate |
|---|---|---|---|
| A | Morning start: 12 stopped sessions in 3 projects | Nothing starts alone. The user picks 5 in under 6 interactions; they start in turn; the other 7 are untouched; resume is offered only with a known conversation | 1 |
| B | Four interventions: permission, question, response ready, error | Handled in sequence, moving on only after a reported resolution or a user action. No byte sent by Orbit. Original workspace and view restored | 1 |
| C | 15 sessions | Zoomed out, the ones that need action and the one idle longest are found without reading output; preview another without moving; focus a third | 1 |
| D | New project | 5 Claude sessions composed and started; note, checklist and Git card added; saved as template; reopened in another folder with the same layout and new identifiers | 2 |
| E | Two Claude in one working tree | One clear warning, safe actions, choice remembered; linked worktrees give no such warning; no claim about same files without proof | 2 |
| F | Prompt template | Found, filled, checked and inserted by keyboard; the text is identical to the preview and is not submitted | 2 |
| G | Back after 30 minutes | Requests, responses and errors since the departure found in under 20 seconds; one click to the session | 2 |
| H | Computer short of memory | Orbit, sessions and other programs shown apart; heaviest sessions named; nothing ended automatically | 2 |
| I | Orbit killed with 5 sessions running | Layout intact; the 5 are listed with resume or start new; leftover processes shown, never ended alone | 1 |
| J | Frontend work | Claude session, reference image, checklist and Git diff side by side; local page opened in the browser. Embedded preview only if E15 is accepted | 2 |
| K | Upgrade from 0.1 | Workspaces, groups, templates, settings, favorites, shortcuts and resume identifiers kept; copy of the old file kept; failure at any step loses nothing | 1, again at 3 |

## Evidence

For each scenario: test name and result, final image where there is something to see, commit. A timing with a person is noted with who did it and how many tries. A step that was not done is written Not done, never passed.

## Results

None yet.
