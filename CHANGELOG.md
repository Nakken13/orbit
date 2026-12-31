# Changelog

What changes for the user, newest first. Nothing has been released yet: Orbit is built from source, and every build says 0.1.0.

## Unreleased

### Added

- Double-click the name in the header of a terminal to change it.
- A bell in the header when a program rang while you were typing elsewhere.
- An inspector, with Ctrl+Shift+O, from the header or from the menu of a terminal: state and who reported it, last events, folder, branch, conversation, model and processes. A click copies a value.
- Up to three notices show at once. Errors stay until you dismiss them, and a failed save offers Try again.
- Deleting a template asks first.
- Several terminals start two at a time, with their progress, the reason of each failure, cancel and retry. Settings change both limits.
- The menu of a group starts its stopped terminals. A template that was just opened offers to start its terminals and shows their commands.
- When the settings of Claude Code turn hooks off, the session is Unknown and says why, instead of keeping a state that nothing updates.
- F2 renames the selected terminal or group, on the canvas.
- Settings can restore the default of one shortcut, and a conflict stays shown beside its action.
- A damaged file with a good backup opens a question that offers to restore it. The last three saves are kept.

### Changed

- The terminal that takes your typing has a white band on its left and a Typing tag. Selected terminals have grey corners, and both stay visible beside an alert.
- Zoomed-out cards show name, state, how long it has lasted, project, what the session is doing and branch. What needs you is tinted, working sessions stay quiet, and a state that Orbit concluded by itself is marked.
- Ready and idle sessions show for how long, so that a forgotten one is found.
- Headers keep a readable size at every zoom, and give up the branch, the project and the duration before the name.
- An ended program shows its exit code, in red when it is not zero.
- Questions before closing, ending or deleting name the terminal, workspace or template.
- Notices move away from the line where you type.
- Saved workspaces and templates use format 2. The first change keeps the original as `workspaces.v1.json`; Orbit 0.1.0 does not open the new format.
- Orbit's hook bridge also sends the names of the model and of its effort level to Orbit, on the same computer.
- Permission is pink. Error, Permission and Rate limited have shapes of their own in the minimap.
- Finished is now called Response ready. Blocked is now called Error, with its cause where there is room.
- A shortcut that you chose wins over a default.
- Reduced motion also stops menus, controls and scrolling lists.
- Muted text is easier to read where its contrast was low.

### Fixed

- Quitting while a terminal was opening left its program running.
- Closing Orbit while it was minimized, or while it was slow to draw, ended every session without a question.
- A settings or workspace file that could not be read was overwritten.
- After Windows set its clock back, permission requests stayed hidden and a finished session ignored the next prompts.
- An answered request of a subagent stayed open. A background session or a `/fork` copy could replace the conversation that Orbit follows, and `/resume` to an earlier conversation was not followed.
- Terminals mixed two letter sizes after moving to a monitor with another scale.
- Pressing Ctrl first while choosing a shortcut saved Ctrl alone, and Escape closed Settings.

## 0.1.0, 2026-12-23

First version: terminals and groups on a canvas, session states from Claude Code hooks, attention queue, notifications, templates, worktree creation, and a layout restored on opening.
