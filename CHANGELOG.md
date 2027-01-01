# Changelog

What changes for the user, newest first. Nothing has been released yet: Orbit is built from source, and every build says 0.1.0.

## Unreleased

### Added

- Templates in the workspace menu: a list with the places, folders and commands of each template, which opens in the folder you choose. Rename, duplicate, update from the workspace, delete. Save as template, also from Prepare several terminals, asks whether to keep notes and objects, folders, models, and instructions. An example with five roles is built in.
- Export a template to a file and import one. An import shows every command first, marks those that deserve a second look, and starts nothing. Conversations and environment values are never in the file.
- An empty workspace tells which Claude Code was found, or that it is too old or missing with one thing to do about it, and offers a Claude session, a plain terminal or several sessions. The first start also shows three gestures; the end of Settings, Shortcuts, shows them again.
- Prepare several terminals, with Ctrl+Shift+S: a list with type, name, role, folder or worktree, model, effort, arguments and place of each one, its exact command, and what would stop it. A value can be copied to the others. Instructions and prompts stay beside the session in the inspector; nothing is sent.
- Notes on the canvas. Double-click an empty place to add a note, a plain text, a terminal or Claude Code there, and double-click a note to write in it. N adds a note too, and a text pasted on the canvas becomes one.
- Notes have six colors and three text sizes, for all selected ones at once. Zoomed out, a note shows its first line, then a block of its color with a title.
- Checklists on the canvas, with a title, items that you check, and the progress, which stays in view when you zoom out. Enter adds an item, pasted lines become items, Ctrl+Enter checks and Alt+Up or Alt+Down moves one. The menu turns a note with `- [ ]` lines into a checklist and back.
- Notes are selected, moved, resized, duplicated, copied, pasted and deleted like terminals, also together with them, and undo takes one step back for the whole selection. Deleting asks first when a terminal in the selection is running; undo does not bring terminals back.
- Arrange by project or by state, with equal gaps across or down, or in one size. The canvas shows the result while the pointer is on an entry of the menu, before anything moves. An arrow at the window edge shows where a terminal went that an arrangement moved out of view.
- Resize a group by its edge, or make an empty one to reserve a place, with or without a background. While you drag something, a sign says which group it would join or leave. The command palette goes to any group.
- A collapsed group stays readable when you zoom out, with its number of terminals and the most urgent state.
- Equal gaps show their value while you move something, and it snaps to them.
- Double-click the name in the header of a terminal to change it.
- A bell in the header when a program rang while you were typing elsewhere.
- An inspector, with Ctrl+Shift+O, from the header or from the menu of a terminal: state and who reported it, last events, folder, branch, conversation, model and processes. A click copies a value.
- Mission Control, with Ctrl+Shift+E: every session of every workspace in one list, with its state, project, activity, waiting time and last event. Filter it, look at a terminal without leaving yours, go to it, acknowledge or snooze it.
- Up to three notices show at once. Errors stay until you dismiss them, and a failed save offers Try again.
- Deleting a template asks first.
- Several terminals start two at a time, with their progress, the reason of each failure, cancel and retry. Settings change both limits.
- The menu of a group starts its stopped terminals. A template that was just opened offers to start its terminals and shows their commands.
- When the settings of Claude Code turn hooks off, the session is Unknown and says why, instead of keeping a state that nothing updates.
- Hold Ctrl+Shift to look at the terminal under the pointer, also from the minimap, the queue and the marks at the window edge, without moving the view or the keyboard. The end of Settings, Shortcuts, has another key and can turn it off.
- F2 renames the selected terminal or group, on the canvas.
- With nothing selected, the bar at the bottom shows what can be made: a terminal, Claude, a note, and a plain text under More. It has the tools Select and Pan too. With Pan the left button moves the view from any place; Escape leaves it. On the canvas the keys are T, C, N, V and H.
- Restart in the menu of a running terminal. The new process starts only when the old one has ended, and Claude resumes its conversation.
- Duplicate with changes opens New terminal with the configuration of a terminal filled in.
- The menu of the canvas closes all terminals whose program has ended, after showing which, and reopens closed terminals until you quit Orbit, with a new process.
- Settings can restore the default of one shortcut, and a conflict stays shown beside its action.
- After opening Orbit, a bar offers the terminals that are not running. Its list shows them by project, with their last state, their last use and what reopening gives. The choice is remembered and offered in one click the next time.
- A damaged file with a good backup opens a question that offers to restore it. The last three saves are kept.

### Changed

- New terminal suggests the folder of the terminal in use, a recent one or a favorite, and no longer your user folder. A Claude session needs a folder; other terminals start in your user folder without one.
- Arrange all fits groups to the shape of the window. A group changes its columns only when everything can then be shown clearly larger.
- An arrangement that would cover other terminals goes to the nearest free place.
- A second press on the name of a terminal moves the card when the pointer leaves, instead of doing nothing.
- The bars have two corners instead of three: previous and next view are beside the workspace name, and minimap, zoom and computer load are one panel at the bottom right. New terminal is at the bottom centre, also while something is selected.
- The bar at the bottom shows the actions of what is selected, and the first one has a word: Focus, Edit, Fit, or Arrange with its list. It moves up when you type under it.
- A click on an attention count highlights its sessions and dims the others, without moving the view or the keyboard. Escape or a second click ends it. A right-click visits the sessions in turn, as a click did before.
- Escape also closes the attention queue when no terminal is in use.
- Rate limited sessions have a count of their own, and the most urgent counts come first.
- Marks at the window edge are smaller, stay clear of the bars, and show only errors, permissions and questions.
- The terminal that takes your typing has a white band on its left and a Typing tag. Selected terminals have grey corners, and both stay visible beside an alert.
- Zoomed-out cards show name, state, how long it has lasted, project, what the session is doing and branch. What needs you is tinted, working sessions stay quiet, and a state that Orbit concluded by itself is marked.
- Small terminals show their last useful lines: empty rows, frames and an empty prompt leave their place to text. Under the pointer they have one button: Focus, Answer, Resume or Restart. Answer only goes to the terminal, Orbit sends nothing.
- A small terminal whose program ended no longer hides its last lines behind a bar.
- Ready and idle sessions show for how long, so that a forgotten one is found.
- Headers keep a readable size at every zoom, and give up the branch, the project and the duration before the name.
- Copying a selection leaves its terminals out, and says so: their folders and commands would be readable by every program.
- Resizing one of several selected frames moves the same edge of all of them by the same distance.
- Nothing is pasted into a terminal that is out of view or too small to read, except from its own menu.
- What is added, pasted or duplicated inside the frame of a group joins the group.
- An ended program shows its exit code, in red when it is not zero.
- Questions before closing, ending or deleting name the terminal, workspace or template.
- Questions about running terminals say what is lost: a command that is running, or a conversation and whether it can be resumed.
- Notices move away from the line where you type.
- Saved workspaces and templates use format 2. The first change keeps the original as `workspaces.v1.json`; Orbit 0.1.0 does not open the new format.
- Orbit's hook bridge also sends the names of the model and of its effort level to Orbit, on the same computer.
- Permission is pink. Error, Permission and Rate limited have shapes of their own in the minimap.
- Finished is now called Response ready. Blocked is now called Error, with its cause where there is room.
- A shortcut that you chose wins over a default.
- Reduced motion also stops menus, controls and scrolling lists.
- Muted text is easier to read where its contrast was low.

### Fixed

- Another location of Claude Code in Settings is used as soon as Settings closes, also without Check.
- A `.cmd` or `.bat` program in a folder with a space in its name starts when one of its arguments has a space as well.
- A word still being composed with an input method could end up in the terminal that was clicked next.
- Quitting while a terminal was opening left its program running.
- Closing Orbit while it was minimized, or while it was slow to draw, ended every session without a question.
- A settings or workspace file that could not be read was overwritten.
- After Windows set its clock back, permission requests stayed hidden and a finished session ignored the next prompts.
- An answered request of a subagent stayed open. A background session or a `/fork` copy could replace the conversation that Orbit follows, and `/resume` to an earlier conversation was not followed.
- Terminals mixed two letter sizes after moving to a monitor with another scale.
- Pressing Ctrl first while choosing a shortcut saved Ctrl alone, and Escape closed Settings.

## 0.1.0, 2026-12-23

First version: terminals and groups on a canvas, session states from Claude Code hooks, attention queue, notifications, templates, worktree creation, and a layout restored on opening.
