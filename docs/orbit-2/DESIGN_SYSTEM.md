# Design system

Direction for 2.0. Values marked *to choose* are fixed by `e02-shell-prototypes` from native renders and the owner's decision, then used by `e02-design-tokens`.

## Direction

Terminals are the content; everything else stays quiet. Near-black neutral surfaces, thin borders of low contrast, one bright button per dialog, color only for state. Controls are compact and appear in context. Movement explains a change of place and then stops.

Do not use: gradients, neon, blur, big headings, large cards, heavy rounding or shadows, permanent sidebars, emoji as icons, animations that never end.

Kept from 0.1: palette, dot grid, screen-space overview text, state shown by icon, word and color, floating bars in the corners.

## Color

Current values in `src/theme.rs`. Contrast is measured on canvas, terminal, header, raised and hover surfaces.

| Role | Value | Contrast | Note |
|---|---|---|---|
| Canvas / grid | `#0B0B0C` / `#242426` | grid 1.3 | decoration only |
| Terminal / header | `#111113` / `#18181B` | - | |
| Surface / raised / hover | `#151517` / `#1D1D20` / `#27272B` | - | |
| Border / hover border | `#2A2A2E` / `#414147` | 1.2-1.9 | never the only sign of a control |
| Text | `#EDEDEF` | 12.7-16.8 | |
| Secondary | `#9A9AA2` | 5.3-7.0 | the brief's `#898990` gives 4.3 on hover |
| Muted | `#7F7F87` | 3.7-5.0 | only on canvas, terminal and header, or lighten |
| Working | `#72B58B` | 6.2-8.1 | |
| Waiting | `#EAB76A` | 8.1-10.8 | |
| Permission | `#F87171` | 5.4-7.1 | too close to Error (1.08) |
| Error | `#FF5F5F` | 5.0-6.6 | change hue or add a shape: *to choose* |
| Response ready | `#769FF5` | 5.7-7.5 | |
| Rate limited | `#AB91DB` | 5.5-7.3 | |
| Keyboard owner | *to choose* | 3:1 at least | must differ from selection `#8A8A94` and from states |

Text needs 4.5:1, controls and state marks 3:1. Color is never the only sign.

## Scales (starting point for the prototypes)

| Token | Values |
|---|---|
| Type | 11 caption, 12 small, 13 body, 14 strong, 16 dialog title. Minimum on screen: 11 logical px |
| Fonts | Segoe UI Variable for the interface; the user's font for terminals and code |
| Space | 4, 8, 12, 16, 24 |
| Radius | 4 control, 6 terminal and panel, 8 dialog |
| Border | 1 normal, 2 state or keyboard owner; whole physical pixels |
| Icon | 14 in text, 16 in bars; hit area 28 at least |
| Motion | 0 for state, 120 ms for panels, 250 ms at most for the camera; 0 when motion is reduced |

## Components

Button (main, normal, destructive), icon button with tooltip and shortcut, segmented control, text field, checkbox row, menu, dropdown, list row, panel, tab strip, notice, confirmation, tooltip, state badge, empty, loading, error and unavailable states.

Each interactive component has: rest, hover, pressed, keyboard focus, selected, disabled with a reason.

Rules: one main button per dialog; the safe answer has the focus in a destructive confirmation; Escape closes the topmost surface; a tooltip appears after 400 ms with the shortcut; menus use the same words as the palette.

## Session states

| State | Word | Sign | Strength in overview |
|---|---|---|---|
| Error | Error: cause | triangle | strong |
| Permission | Permission | lock | strong |
| Question | Waiting for you | question mark | strong |
| Rate limited | Rate limited | clock | medium |
| Response ready | Response ready | check | medium |
| Working | Working, activity | dot in circle | quiet |
| Ready, Running | Ready / Running | circle | quiet |
| Stopped, Exited | Not running / Exited, code | square | faint, strong if the code is not zero |
| Unknown | Unknown, reason | dashed circle | quiet |

Inferred states add the word inferred on hover and in lists.

## Decisions of `e02-shell-prototypes`

None yet.
