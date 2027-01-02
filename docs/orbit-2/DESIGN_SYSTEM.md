# Design system

Direction for 2.0. The owner chose the shell, densities, signs and colors on 2026-12-23 from native renders (last section). The values are in `src/theme.rs`.

## Direction

Terminals are the content; everything else stays quiet. Near-black neutral surfaces, thin borders of low contrast, one bright button per dialog, color only for state. Controls are compact and appear in context. Movement explains a change of place and then stops.

Do not use: gradients, neon, blur, big headings, large cards, heavy rounding or shadows, permanent sidebars, emoji as icons, animations that never end.

Kept from 0.1: palette, dot grid, screen-space overview text, state shown by icon, word and color, floating bars in the corners.

## Color

Contrast measured with `design_lab contrast` on each surface. A dash means the pair is not allowed.

| Role | Value | Canvas `#0B0B0C` | Terminal `#111113` | Surface `#151517` | Header `#18181B` | Raised `#1D1D20` | Hover `#27272B` |
|---|---|---|---|---|---|---|---|
| Text | `#EDEDEF` | 16.8 | 16.1 | 15.6 | 15.2 | 14.4 | 12.7 |
| Secondary | `#9A9AA2` | 7.0 | 6.8 | 6.5 | 6.3 | 6.0 | 5.3 |
| Muted | `#7F7F87` | 5.0 | 4.7 | 4.6 | - | - | - |
| Working | `#72B58B` | 8.1 | 7.8 | 7.6 | 7.3 | 7.0 | 6.2 |
| Waiting | `#EAB76A` | 10.8 | 10.3 | 10.0 | 9.7 | 9.2 | 8.1 |
| Permission | `#F6A5D8` | 10.6 | 10.1 | 9.8 | 9.5 | 9.0 | 8.0 |
| Error | `#FF5F5F` | 6.6 | 6.3 | 6.1 | 6.0 | 5.6 | 5.0 |
| Response ready | `#769FF5` | 7.5 | 7.2 | 7.0 | 6.8 | 6.4 | 5.7 |
| Rate limited | `#AB91DB` | 7.3 | 7.0 | 6.8 | 6.6 | 6.2 | 5.5 |
| Keyboard owner | `#FFFFFF` | 19.7 | 18.9 | 18.2 | 17.7 | 16.8 | 14.9 |
| Selection | `#8A8A94` | 5.8 | 5.5 | 5.3 | 5.2 | 4.9 | 4.4 |
| Keyboard focus | `#FFFFB8` | 19.0 | 18.2 | 17.6 | 17.1 | 16.2 | 14.3 |
| Disabled icon or box | `#6A6A72` | - | - | 3.4 | - | - | - |

Muted gives 4.46 on header, 4.2 on raised and 3.7 on hover: use Secondary there.

| Tint of an overview card, 14% over terminal | Result | State color | Text | Secondary |
|---|---|---|---|---|
| Error | `#321C1E` | 5.3 | 13.6 | 5.7 |
| Permission | `#31262F` | 7.8 | 12.4 | 5.2 |
| Waiting | `#2F281F` | 7.9 | 12.4 | 5.2 |

Added by `e02-design-tokens`, confirmed by the owner on 2026-12-30: buttons that end or delete something keep the red of 0.1, `#F87171`, because the state color Permission became pink. It gives 5.4 or more on every surface, but looks like Error (contrast 1.08): only its place, on a button or a menu entry, tells them apart.

Tint of a group over the canvas: 5% of its accent, 10% when collapsed. Muted text is not allowed on the second.

Paper of a note: 22% of its accent over Raised, 45% for the block that stands for it from far away. A plain text lies on Canvas, and its block is Hover. Only Text is written on them; a test checks 4.5:1.

Other pairs: Typing tag, `#0B0B0C` on `#FFFFFF`, 19.7; keyboard owner against selection, 3.4. Decoration without a contrast target: grid `#242426`, border `#2A2A2E`, hover border `#414147`; a border is never the only sign of a control.

Text needs 4.5:1, controls and state marks 3:1. Color is never the only sign. White rail and tag mean typing, `#8A8A94` means selected, state colors mean state only. A pale yellow ring, `#FFFFB8`, means that a control has the keyboard, and nothing else.

## Scales

All sizes in this document are logical pixels.

| Token | Values |
|---|---|
| Type | 11 caption, 12 small, 13 body, 14 strong, 16 title of a dialog or a roomy card. Minimum on screen: 11 logical px. Text that follows the zoom stops at 20 |
| Fonts | Segoe UI Variable for the interface; the user's font for terminals and code |
| Space | 4, 8, 12, 16, 24. The density tables below have their own values: they are tokens of the card |
| Radius | 2 minimap block and scroll mark, 4 control and tag, 6 terminal, bar and panel, 8 dialog |
| Border | 1 normal, 2 state and selection, 4 keyboard owner rail; whole physical pixels |
| Bar | 36 high, 12 from the window edge, inner space 4 |
| Icon | 14 in text, 16 in bars; hit area 28 at least |
| Motion | 0 for state, 120 ms for panels, 250 ms at most for the camera; 0 when motion is reduced. Kept from 0.1, an exception to the 250 ms confirmed by the owner on 2026-12-30: a ring that spreads once, 900 ms, from a terminal that starts to alert |

## Components

Button (main, normal, destructive), icon button with tooltip and shortcut, segmented control, text field, checkbox row, menu, dropdown, list row, panel, tab strip, notice, confirmation, tooltip, state badge, empty, loading, error and unavailable states.

Each interactive component has: rest, hover, pressed, keyboard focus, selected, disabled with a reason. They are in `src/app/controls/`; interface code uses them and not the widgets of egui, except the slider. The gallery scene `controls` shows every one in every state.

| Fill, border, text | Rest | Hover | Pressed | Selected, open or on | Disabled |
|---|---|---|---|---|---|
| Main button | Text, none, Canvas | `#D6D6DA` | `#BDBDC4` | - | none, Border, Muted |
| Button, dropdown | Raised, Border, Text | Hover, Hover border, Text | Canvas, Hover border, Text | as hover | none, Border, Muted |
| Destructive button | Raised, red at 60%, red | Hover, red, red | Canvas, red, red | - | none, Border, Muted |
| Icon button, segment | none, none, Secondary | Hover, none, Text | Canvas, none, Text | Hover, Selection, Text | none, none, Muted |
| Tab: the border is a line below | none, none, Secondary | none, Hover border, Text | none, Selection, Text | none, Selection, Text | none, none, Muted |
| Text field | Canvas, Border, Text | Canvas, Hover border, Text | as hover | - | none, Border, Muted |
| Checkbox with label, menu entry | none, none, Text | Hover, none, Text | Canvas, none, Text | a check mark | none, none, Muted |
| List row | none, none, Text | Hover, none, Text | Canvas, none, Text | Hover, Selection, Text | none, none, Muted |

Keyboard focus adds a ring to any of these: 2 wide in `#FFFFB8`, wholly inside the control, then a line of 1 in Canvas that separates it from a light button. A control keeps 4 px free inside for it. Nothing else changes, so a selected and a focused row can be told apart. A click does not give a button the ring.

Keyboard:

- Tab goes through the controls, not through the canvas and the minimap. In a list the row that gets the focus comes into view.
- Enter and Space press the control with the ring. When no control has it and no list is open, Enter presses the main button; a one-line field gives the focus up at Enter, so there Enter confirms.
- A key that stays down belongs to what it was pressed for. It never answers a dialog that has just opened, and never reaches a terminal that has just got the keyboard. A shortcut acts once for each press, except zoom and paste.
- Escape closes what is on top: a menu, then the dialog.
- A choice with the keyboard closes its menu and gives the ring back to the button that opened it.
- When something could be lost, on closing, ending, deleting or pasting several lines, the safe answer has the ring from the start.
- One exception: the question to restore workspaces has no default answer and Escape does not close it, because it appears by itself, maybe while the user types. "New terminal" after a new worktree also appears by itself: Enter does nothing there until the user has typed, clicked or pressed Tab.
- Another exception: "Prepare several terminals" starts programs only with Ctrl+Enter or a click on Launch. Enter after the name of one entry would start all of them.
- "Templates" opens with the keyboard in the base folder, so Enter opens the workspace, which starts nothing. Up and Down change the template from there too. "Check this template", for a file, has Cancel as its safe answer, its arrows scroll, and Add waits until the last command was on screen.
- While a control has the ring, the single keys of the canvas do not act. A terminal that gets the keyboard takes the ring away, and gets nothing while a control has it. Tab does nothing while the active terminal cannot take it yet, or has just ended.

Lists show whole rows or none. Each thing put in a list is a row; a control and the text that explains it go in one `Ui::scope`. A line at the bottom means that more follows. The scroll bar is in the margin, so rows are as wide as what is above them.

Movement is reduced when Windows has its animation effects off or when the switch in the settings is on.

Rules: one main button per dialog; the safe answer has the focus in a destructive confirmation; Escape closes the topmost surface; a tooltip appears after 400 ms with the shortcut; menus use the same words as the palette.

Messages:

- Notices are one bar above the toolbar, with up to three rows. The newest is the farthest from the edge of the window, so it moves none of the others. An identical one is counted and not repeated. An error stays until it is dismissed; without room, the oldest waits behind "1 more". A long one is cut after six lines. Any other notice leaves after 5 s, waits while the pointer or the keyboard is on the bar, and gives its place to an error.
- A notice has Dismiss and at most one other button, such as Undo, Open folder or Try again. It never takes the keyboard. When it would cover the cursor line of the active terminal, the bar goes under the top bars and stays there until it is empty.
- Questions before something is lost have one form: a title that names the object, the terminals that run, the consequence, then the action in red and Cancel, which has the keyboard.
- A panel without content shows a `Blank`: empty, loading, error or unavailable, with its reason and at most one button. Loading does not move, because an animation would draw frames.

## Shell

Two corners. A bar shows only what exists; planned features get no control.

| Place | Content |
|---|---|
| Top left | Workspace menu, then Back and Forward |
| Under the workspace name | While several terminals start: how many, Cancel, and a list on click. Gone by itself unless one failed. Also the offer to start a template, and after opening Orbit the terminals that are not running: how many, Reopen with the number of the last choice or Choose, and a list by project. A launch comes before it |
| Top center | Error, Permission, Waiting, Limited, Response, then Working, total, queue. Zero counts are hidden. The bar leaves the middle when the corners need the place, and loses the word of the total, then all words, when they do not fit |
| Top right | Search, History, Settings. History is left out under 800 wide, where the counts need the place |
| Bottom center | Nothing selected, also in an empty workspace: Select and Pan, then Terminal, Claude, Note and More with the other kinds. With a selection: New, so that a new terminal stays one click away, then the selection toolbar. The bar moves left when the panel needs the place |
| Center | Only in an empty workspace: Claude session, Plain terminal and Several sessions, then what was found of Claude Code with at most one thing to do about it. Without Claude Code, Plain terminal is the main button. The first start adds a sentence and three gestures, which go for good when something is on the canvas; Settings, Shortcuts shows them again until Got it. Nothing about it is saved: the first start is the one that finds no `workspaces.json` |
| Bottom right | One panel 200 wide: minimap 188x112 (188x92 when the window is narrower than 1600), zoom out, value, zoom in, fit, then the load line in 11 px |

- Inspector: a panel 320 wide at the right edge, between the tools and the minimap, open or closed by the user and never by itself. Lines of 24: label, value, and at the end its age, replaced on hover by the copy sign. A click copies the value. What is not known reads Not available in Muted, with the reason in the tooltip. A path loses its beginning first. The canvas ends at the panel while at least 660 remain beside it; in a narrower window the panel lies over the canvas. When it opens over the active terminal the camera moves to show both, unless all of the terminal would then be too small to type in.
- Mission Control: a dialog at the top of the window, up to 1160 wide, over the canvas, which does not move. Rows of 30, one line each: state, name, project, activity, last event, waiting time. Narrower than 900 it loses the last event, than 620 the project and the activity; the two lines under the list say them for the row under the pointer, or else the chosen one. Rows keep their place until the user changes the filter or asks for a new order; the line above the list, always there, announces what is new. Peek shows the newest lines of the chosen terminal beside the rows.
- Selection toolbar, one terminal: Focus, Group, Duplicate, Folder if it has one, More, then Close. One object: Edit if its kind can be edited, Group, Duplicate, More, then Delete. Several, of any kind: count, Arrange with a menu of the four layouts, Group, Duplicate, then Close with the count. A group: Fit, Collapse, Arrange members, New, More. Close is last and neutral. The first action has a word at every size of the window, the others have a tooltip with their name and shortcut.
- A kind of object adds one line to `OFFERS` in `src/app/objects/mod.rs`: its name, what makes it, and its icon and action when it has a place in the bar. The others are in More. A feature that does not exist, or Claude Code when it was not found, has no entry in the bar.
- Pan: the main button moves the view wherever it is pressed, and buttons still work. Select and Pan stay in the bar while it is on, also with a selection. Escape or V leaves it, and so does giving a terminal the keyboard.
- The toolbar never covers the line where the user types: it goes above that line, to one other place, and comes back when the line is elsewhere. Notices then use their place at the top, marks go above it, and it stays left of an open inspector.
- With `show_minimap` or `show_load` off, the panel loses that part and keeps the zoom row.
- The workspace name takes up to 140 px, 120 in a compact window and 64 under 960 wide, then an ellipsis. Under 760 only the logo is left.
- A click on a count is a filter: cards, notes, collapsed groups without a match and minimap blocks are dimmed, all but the last by the canvas color at 60%. The camera and the keyboard stay where they are. A second click or Escape ends it, and so does the end of its last session. Escape closes what is above first, and a program gets only the next one. A right-click on a count visits its sessions in turn.
- Fit, Focus and bringing into view use the free rectangle: 12 left, 56 top, 56 bottom, 220 right, or 12 right in a compact window. The line of starts takes 48 more at the top while it shows, and the minimap opened in a compact window its own width at the right.
- Compact window, under 1100 wide or 700 high: counts lose their words; the panel becomes one bar with Map, zoom and CPU; the toolbar keeps the word of its first action only, moves Duplicate to More, and with several terminals keeps the number and Close with the number. More does not exist yet for several terminals, so Duplicate stays there. Map, or the shortcut of the minimap, opens the minimap above the bar until a press outside the panel.
- The panel also becomes that bar when it would touch the active terminal. It keeps its form while the pointer is on it, so that no button moves away.
- Any other bar over the line where the user types is drawn at 25% and becomes solid again under the pointer. The attention bar never fades.
- Sessions out of view: a 22x22 mark on the window edge, with a hit area of 28, for Error, Permission and Waiting only. Merging of near marks, the count and the name on hover stay as today. Marks keep clear of the top and bottom bars.
- Moved out of view by an arrangement: a mark of 28x28 in Raised with an edge in `#8A8A94`, 36 further inside than the marks above, with an arrow towards it and the number of several. It stays until it was seen or is no longer selected. A click shows the selection.
- Result of an arrangement, while the pointer or the keyboard is on its entry: frames in Raised with an edge in `#8A8A94` and the name of the terminal, over the canvas color at 60%, or at 100% when everything moves.
- Groups: the edge resizes, and stops at the members and at 200x120. Without a background only the edge and the title are drawn. An empty one says Empty after its name.
- Collapsed group: 280x76 at full size and never under 168x44 on screen. Then it is drawn over its neighbours, on the canvas color, and pressed first. Two of them never overlap: the lower one goes down, 4 apart. Name and number of terminals on the first line, the most urgent state in words and the numbers of the others on the second. Without such a state, the number of terminals is on the second line.
- What a drop would change: each group that gains something or grows has an edge of 2 in `#8A8A94`, with the frame that it will have. A sign 30 high in Raised, 8 above what moves, says Joins or Leaves with the name of the group, and how many when there are several. Nothing changes before the drop.
- Equal gaps during a move: a line of 2 in `#769FF5` with ends of 8, and the value in canvas units on a tag of the same color beside it.

## Notes

- Text sizes 13, 16 and 20. They follow the zoom like all text of the canvas, between 11 and 20.
- All of the text while its letters would be at least 6.5 high at their true size. Then the first line with words, in 11, at the top. Under 72 wide on screen, a block with the title in its middle, and under 36 wide or 23 high the block alone.
- New notes are 240x160 in the third accent. A pasted text becomes a note that is selected, not edited.

## Checklists

- New ones are 240x200 on Raised, without a color. Title in semibold, then items beside boxes as large as their letters, with a border and a check in Text. The pointer fills the box that it would press.
- The row at the bottom says how many are done, with a line of 3 for the part. Items without words do not count. During an edit the keys go in place of the line.
- From further away: title at the top, number and line at the bottom. Then a block with the title and the line, and at last the line alone.
- Without a title, "Checklist" in Text at 75% stands in its place; a test checks 4.5:1 on every paper.

## Density

Sizes do not shrink with zoom. Headers use Regular. An overview card uses the largest density whose five lines fit.

| Header | Compact | Regular (used) | Roomy |
|---|---|---|---|
| Height, side space | 28, 8 | 34, 10 | 40, 12 |
| Name, other text, icon | 12, 11, 12 | 13, 12, 14 | 14, 12, 16 |

| Overview card | Compact | Regular | Roomy |
|---|---|---|---|
| Used when the card is at least | - | 113 high | 134 high |
| Inner space, line gap | 8, 2 | 10, 4 | 12, 6 |
| Name, state, other text | 12, 11, 11 | 13, 12, 11 | 16, 13, 12 |
| Line heights | 16, 14, 14 | 18, 16, 15 | 22, 18, 16 |

- Overview card, from top to bottom: name, state with duration, project, description, branch. A lower card loses its last line first. Under 46 high one line is left, the sign of the state and the name; under 64 by 24 only the sign.
- The description is what an event told: the running call of a working session (Reading, Editing, Running a command, Searching, Using subagents, Using a tool), the request, or the cause of an error that does not fit beside its state. A working session that only waits for background agents says so. Without an event there is none, with two exceptions where Orbit gives its own reason: an Unknown state, and a program that could not start. A working session keeps the place of this line between two calls, so that the branch does not jump.
- Duration: also for Ready and Idle, to find a forgotten session. When width is short, the cause goes first, then the duration. All durations on screen change in the same frame, at most once per second.
- Header at rest: kind, name, Typing tag, project and branch; at the right, the marks, state sign, state word, duration. Hover replaces the duration with Inspector, More and Close; Inspector goes when the name would be left with less than 120 px, and all three when the kind and the state sign need their place: the menu of the card has them too. The owner chose this over hiding project, branch and duration at rest.
- Marks, only when there is a reason: a bell in Text when the program rang while something else had the keyboard, until the terminal gets it; layers in Waiting when another running agent has the same working tree. Neither is a state.
- When width is short, fields go in this order: branch, project, cause of an error or exit code, duration, Typing tag, state word, marks. A field without room also removes those before it in this list. A project or branch is cut down to 56 px, and only beside a whole name. The state sign and up to 120 px of the name always stay, as far as the card has them.
- The header must not cover terminal rows: 40 px times the zoom are free above the text, one of them for its line. From 85% zoom: Regular, 34 high, or 32 times the zoom when that is more, and then its sizes grow with it up to 1.6 times. Under 85%, and in a preview, where rows start under the header: Compact, 28 high, or as high as the strip when that is less (25 at 65%, 17 at 44%). Under 18 the Typing tag has no room; the rail stays.
- Preview, under its header: the last rows with text, 11 high, 8 from the edges, cut at the right. Rows that are empty, only a part of a frame, or a prompt where nothing is typed go when not everything fits.
- Action of a preview: one button, 30 high, 8 from the right and bottom edges, only under the pointer and not while the camera or a gesture moves. It covers the ends of the last rows and moves none. Answer for a permission or a question, Resume or Restart for a program that ended, Focus for the rest, as in the palette. Answer is the only main button, and only while the session alerts. Its tooltip says that nothing is sent. Not chosen: a bar at the bottom, which hides the choices of a permission, and a button in place of the header fields.
- A preview without a terminal shows its button at rest: Resume, Start or Try again. Under 92 of free height it loses its title, which the header has, and under 62 all but the button.
- A preview that becomes a terminal fades into it in 120 ms, and no text moves. At once when motion is reduced.
- Double click on the name changes it in place. Enter or a click elsewhere accepts, Escape does not. Another window leaves the field open. The field is 28 high and at least 180 wide, so in a small card it reaches over the first row or the edge while it is open.
- The header of the keyboard owner is `#1D1D20` instead of `#18181B`.
- Card order: name, state with duration, project, activity, branch. When height is short, lines go from the last. Activity is absent until an event gives it (`e06-activity-events`).
- Error, Permission and Waiting: border 2 and tint. Limited and Response ready: border 1, no tint. Others: normal border. Error also has a filled corner of 11 px at top right.

## Selection and keyboard owner

- Keyboard owner: white rail, 4 wide, on the whole left edge inside the card, over any alert border, and a white Typing tag after the name (18 high, 11 semibold). The tag goes when there is no room, the rail stays. In an overview card the tag needs 146 px of inner width.
- Selected: four corner brackets `#8A8A94`, 2 thick, 14 long, 5 outside the card. When cards are less than 12 apart on screen, which is below 50% zoom with the 24 of the product, they go 4 inside.
- Both can show together, and with an alert border.
- A terminal that is selected only because it has the keyboard shows no corners.
- Both follow the keyboard itself: while a dialog, a menu, a field or a control has it, or while the terminal is too small to be typed in, there is no rail and no tag.
- The rail takes 4 of the 8 px beside the terminal text at 100% zoom. Under 63% it keeps its width and 1 px from the text, and reaches out of the card instead.

## Session states

| State | Word | Sign | Strength in overview |
|---|---|---|---|
| Error | Error: cause | triangle, and a filled corner at top right of the card | strong |
| Permission | Permission | lock | strong |
| Question | Waiting for you | question mark | strong |
| Rate limited | Rate limited | clock | medium |
| Response ready | Response ready | check | medium |
| Working | Working, activity | dot in circle | quiet |
| Ready, Running | Ready / Running | circle | quiet |
| Stopped, Exited | Not running / Exited, code | square, in Error when the code is not zero | faint, strong if the code is not zero |
| Unknown | Unknown, reason | dashed circle | quiet |

Strong is a tint of 14% and a border of 2 in the color of the state; medium only a border of 1 in that color; quiet the normal border; faint also has its name in Secondary and its other text in Muted. A strong or medium state that was acknowledged or snoozed has a border of 1 at half strength. In larger cards every alert has the border of 2.

Inferred states add the word inferred on hover, in lists and in overview cards. A card too narrow for the word has a question mark after the state.

Minimap blocks from 8x6: Error has a dark diagonal, Permission a dark 4x4 center, Limited is an outline. Smaller blocks have color only. Working is filled at 45%, Ready and Running with `#414147`.

## Decisions of `e02-shell-prototypes`

Chosen by the owner on 2026-12-23 from native renders. Make them again with `cargo run --release --example design_lab -- all out/`. "150" is a window of 1280x720 pixels at 150%, so 853x480 logical: a stress case below the 960x600 minimum.

| Question | Choice | Reason | Not chosen |
|---|---|---|---|
| Shell | [B, two corners](screenshots/lab-shell-b-1366.png), [typing](screenshots/lab-shell-b-active-1366.png), [at 150%](screenshots/lab-shell-b-active-150.png) | One place per job, for nearly the same free area as today | [A, current refined](screenshots/lab-shell-a-1366.png): navigation stays in three corners. [C, minimal](screenshots/lab-shell-c-1366.png): most space, but controls are hard to find |
| Density | [Headers Regular](screenshots/lab-headers-1366.png); cards adapt: [Roomy](screenshots/lab-density-roomy-1366.png) to [Compact](screenshots/lab-density-compact-150.png) | One fixed size leaves large cards half empty or drops lines from small ones | One density everywhere |
| Typing and selected | [S1, rail and corners](screenshots/lab-focus-1366.png), [in overview](screenshots/lab-shell-b-several-1366.png), [at 150%](screenshots/lab-shell-b-several-150.png) | Two different shapes; the typing sign stays inside the card and an alert keeps three sides | S2, rings: heavy with an alert, needs wider gaps. S3, tab: can cover a group title |
| Header at rest | Everything, as in the images | Waiting time is seen without the mouse | Name, state and one action only (first version of the specification) |
| Permission and Error | [P2, pink and shapes](screenshots/lab-alerts-1366.png) | Readable in normal and simulated color-blind vision | P1, shapes only: small blocks stay identical. P3, orange: too near Waiting |

Color difference of Permission from its neighbours (CIEDE2000 in normal, protan and deutan vision, simulated with the matrices of Machado 2009; computed twice with separate scripts, not kept). Our judgement: under about 10 is hard to see in small marks.

| Permission | Error | Waiting | Rate limited | Response ready |
|---|---|---|---|---|
| Before, `#F87171` | 4, 5, 3 | 32, 19, 10 | 31, 35, 41 | 41, 38, 47 |
| Pink, `#F6A5D8` | 26, 34, 33 | 43, 39, 33 | 17, 10, 16 | 31, 11, 20 |
| Orange, `#FF8A3D` | 20, 15, 8 | 17, 10, 6 | 44, 49, 51 | 48, 53, 56 |

Known limits, for later tasks:

- In protan vision pink is near Rate limited and Response ready: keep the minimap shapes.
- The panel can cover part of a neighbour card, also just after Focus; marks out of view can cover text of neighbour cards (`e02-shell-layout`, `e02-compact-scaling`).
- The corners inside a card are grey on the alert border: check them with real sessions.

Not rendered or not tested: the minimap opened from Map, the panel that becomes a bar near the active terminal at normal size, minimap or load turned off, a long workspace name, movement, real terminals under the new header. Regular overview cards were drawn only as a fixed choice, since the three sizes give Roomy and Compact. No color-blind person has tried the colors. The images of this section have a reduced palette: do not sample colors from them.
