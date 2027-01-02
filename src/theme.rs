//! Colors, sizes, durations and egui styling. The values are those of `docs/orbit-2/DESIGN_SYSTEM.md`.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Stroke, TextStyle,
    epaint::Shadow, epaint::text::VariationCoords, style::ScrollAnimation, style::ScrollStyle,
};

const fn c(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub const CANVAS: Color32 = c(0x0b0b0c);
/// The canvas at 60%, over what a filter leaves out.
pub const VEIL: Color32 = Color32::from_rgba_premultiplied(7, 7, 7, 153);
pub const DOTS: Color32 = c(0x242426);
pub const TERMINAL: Color32 = c(0x111113);
pub const HEADER: Color32 = c(0x18181b);
pub const SURFACE: Color32 = c(0x151517);
pub const RAISED: Color32 = c(0x1d1d20);
pub const HOVER: Color32 = c(0x27272b);
pub const BORDER: Color32 = c(0x2a2a2e);
pub const BORDER_HOVER: Color32 = c(0x414147);
/// What is selected, open or switched on.
pub const SELECTED: Color32 = c(0x8a8a94);
/// Rail and tag of the terminal that has the keyboard, and nothing else.
pub const OWNER: Color32 = c(0xffffff);
/// Only the ring of the control that has the keyboard. Not white, which means typing in a terminal.
pub const FOCUS: Color32 = c(0xffffb8);
/// The main button of a dialog under the pointer, then pressed.
pub const MAIN_HOVER: Color32 = c(0xd6d6da);
pub const MAIN_PRESSED: Color32 = c(0xbdbdc4);
/// Icons and boxes of disabled controls. Their texts are `MUTED`.
pub const DISABLED: Color32 = c(0x6a6a72);
pub const TEXT: Color32 = c(0xededef);
/// Slightly lighter than first proposed so small text keeps a 4.5:1 contrast on every surface.
pub const SECONDARY: Color32 = c(0x9a9aa2);
/// Only on `CANVAS`, `TERMINAL` and `SURFACE`: the contrast is too low on the lighter ones.
pub const MUTED: Color32 = c(0x7f7f87);
pub const WORKING: Color32 = c(0x72b58b);
pub const WAITING: Color32 = c(0xeab76a);
/// Pink, so that it cannot be taken for `ERROR`.
pub const PERMISSION: Color32 = c(0xf6a5d8);
pub const FINISHED: Color32 = c(0x769ff5);
pub const LIMITED: Color32 = c(0xab91db);
pub const ERROR: Color32 = c(0xff5f5f);
/// Buttons that end or delete something. Not a state.
pub const DANGER: Color32 = c(0xf87171);
/// Behind selected text.
pub const SELECTION: Color32 = c(0x2f3b54);
/// Behind the matches of a search in a terminal, and behind the one that is selected.
pub const MATCH: Color32 = c(0x4d4326);
pub const MATCH_CURRENT: Color32 = c(0x7c5a16);

/// Muted group accents.
pub const ACCENTS: [Color32; 6] =
    [c(0x5f7fa8), c(0x6a9478), c(0xa08457), c(0x9a6a6a), c(0x8570a5), c(0x5d9296)];

/// Strength of the state color over the overview card of a session that alerts.
pub const TINT: f32 = 0.14;
/// Strength of the accent inside a group.
pub const GROUP_TINT: f32 = 0.05;
pub const COLLAPSED_TINT: f32 = 0.10;
/// Strength of the accent in the paper of a note, and in the block that stands for it from far away.
pub const NOTE_TINT: f32 = 0.22;
pub const NOTE_BLOCK: f32 = 0.45;

pub fn alpha(color: Color32, a: f32) -> Color32 {
    color.gamma_multiply(a.clamp(0.0, 1.0))
}

/// Contrast ratio of two opaque colors, as defined by WCAG.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let luminance = |c: Color32| {
        let c = egui::Rgba::from(c);
        0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b()
    };
    let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
    a.max(b) / a.min(b)
}

/// Font sizes. Only this module makes a `Size`, so the interface cannot use another number.
pub mod size {
    /// In logical pixels.
    #[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
    pub struct Size(f32);

    /// Also the smallest size on screen.
    pub const CAPTION: Size = Size(11.0);
    pub const SMALL: Size = Size(12.0);
    pub const BODY: Size = Size(13.0);
    pub const STRONG: Size = Size(14.0);
    pub const TITLE: Size = Size(16.0);
    /// Where text that follows the zoom of the canvas stops growing.
    pub const LARGEST: Size = Size(20.0);

    impl Size {
        pub fn points(self) -> f32 {
            self.0
        }
    }

    /// Steps by half a point so zooming does not fill the glyph atlas.
    pub fn between(points: f32, min: Size, max: Size) -> Size {
        Size((points.clamp(min.0, max.0) * 2.0).round() / 2.0)
    }

    /// Size of text that follows the zoom of the canvas.
    pub fn zoomed(size: Size, zoom: f32) -> Size {
        between(size.0 * zoom, CAPTION, LARGEST)
    }
}

/// Gaps and margins, on a grid of 4.
pub mod space {
    pub const XS: f32 = 4.0;
    pub const S: f32 = 8.0;
    pub const M: f32 = 12.0;
    pub const L: f32 = 16.0;
    pub const XL: f32 = 24.0;
}

pub mod radius {
    /// Blocks of the minimap and other marks too small for a control's corner.
    pub const MARK: f32 = 2.0;
    pub const CONTROL: f32 = 4.0;
    /// Also terminals and bars.
    pub const PANEL: f32 = 6.0;
    pub const DIALOG: f32 = 8.0;

    /// Corner of a frame that follows the zoom of the canvas.
    pub fn zoomed(radius: f32, zoom: f32) -> f32 {
        (radius * zoom).clamp(CONTROL, DIALOG)
    }
}

pub mod border {
    pub const NORMAL: f32 = 1.0;
    /// States that alert, and selection.
    pub const STATE: f32 = 2.0;
    /// Rail of the terminal that has the keyboard.
    pub const OWNER: f32 = 4.0;

    /// Nearest width that covers whole physical pixels, at least one.
    pub fn whole(width: f32, pixels_per_point: f32) -> f32 {
        (width * pixels_per_point).round().max(1.0) / pixels_per_point
    }
}

/// Icon sizes and the area that reacts around them.
pub mod icon {
    pub const TEXT: f32 = 14.0;
    pub const BAR: f32 = 16.0;
    pub const HIT: f32 = 28.0;
}

/// Floating bars around the canvas.
pub mod bar {
    /// Distance to the edge of the window.
    pub const EDGE: f32 = super::space::M;
    pub const HEIGHT: f32 = super::icon::HIT + 2.0 * super::space::XS;
}

/// Durations in seconds. A state changes at once.
pub mod motion {
    use std::time::Duration;

    pub const PANEL: f32 = 0.12;
    /// Flights of the camera, from the shortest to the longest.
    pub const CAMERA: (f32, f32) = (0.12, 0.24);
    /// How long the pointer rests on a control before its tooltip appears.
    pub const TOOLTIP: f32 = 0.4;
    /// Ring that spreads once from a terminal that starts to alert.
    pub const PULSE: f32 = 0.9;

    /// Time of a flight over this distance: windows to cross, or the logarithm of the zoom.
    pub fn flight(distance: f64) -> f32 {
        let (short, long) = CAMERA;
        short + (long - short) * (distance / 3.0).min(1.0) as f32
    }

    /// Part of a movement that is done, from 0 to 1. Reduced motion goes straight to the end.
    pub fn progress(elapsed: Duration, seconds: f32, reduced: bool) -> f32 {
        if reduced { 1.0 } else { (elapsed.as_secs_f32() / seconds).min(1.0) }
    }
}

pub const MONO_BOLD: &str = "mono-bold";
pub const SEMIBOLD: &str = "semibold";

pub fn ui_font(size: size::Size) -> FontId {
    FontId::proportional(size.points())
}
/// For code, in `points`: it follows the size of the letters around it.
pub fn mono(points: f32) -> FontId {
    FontId::new(points, FontFamily::Monospace)
}

pub fn semibold(size: size::Size) -> FontId {
    FontId::new(size.points(), FontFamily::Name(SEMIBOLD.into()))
}

/// Memory-mapped font file, so only the pages actually read are resident.
struct Mapped(memmap2::Mmap);
impl AsRef<[u8]> for Mapped {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

fn system_font(file: &str, index: u32) -> Option<FontData> {
    let dir = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let local = std::env::var_os("LOCALAPPDATA").unwrap_or_default();
    let candidates = [
        std::path::Path::new(&dir).join("Fonts").join(file),
        std::path::Path::new(&local).join(r"Microsoft\Windows\Fonts").join(file),
    ];
    let f = candidates.iter().find_map(|p| std::fs::File::open(p).ok())?;
    // SAFETY: installed font files are not modified in place while mapped.
    let map = unsafe { memmap2::Mmap::map(&f) }.ok()?;
    Some(FontData::from_blob(Arc::new(Mapped(map)), index))
}

/// Terminal fonts offered in settings: label, regular file, bold file (or same file when variable).
pub const MONO_FONTS: &[(&str, &str, &str)] = &[
    ("Cascadia Mono", "CascadiaMono.ttf", "CascadiaMono.ttf"),
    ("Cascadia Code", "CascadiaCode.ttf", "CascadiaCode.ttf"),
    ("JetBrains Mono", "JetBrainsMono-Regular.ttf", "JetBrainsMono-Bold.ttf"),
    ("Consolas", "consola.ttf", "consolab.ttf"),
];

/// Uses fonts installed with Windows; Orbit redistributes none.
pub fn fonts(mono: Option<&str>) -> FontDefinitions {
    let mut defs = FontDefinitions::empty();
    let weight = |w: f32| FontTweak { coords: VariationCoords::new([(b"wght", w)]), ..FontTweak::default() };
    let mut add = |name: &str, data: Option<FontData>| {
        data.map(|d| {
            defs.font_data.insert(name.to_owned(), Arc::new(d));
            name.to_owned()
        })
    };
    let choice = mono
        .and_then(|m| MONO_FONTS.iter().find(|f| f.0 == m))
        .into_iter()
        .chain(MONO_FONTS)
        .find(|f| system_font(f.1, 0).is_some());
    let (regular, bold) = choice.map_or((None, None), |f| {
        let variable = f.1 == f.2;
        (
            add("mono", system_font(f.1, 0)),
            add("mono-bold", system_font(f.2, 0).map(|d| if variable { d.tweak(weight(700.0)) } else { d })),
        )
    });
    let ui = add("ui", system_font("SegUIVar.ttf", 0).or_else(|| system_font("segoeui.ttf", 0)));
    let strong = add(
        "ui-strong",
        system_font("SegUIVar.ttf", 0)
            .map(|d| d.tweak(weight(600.0)))
            .or_else(|| system_font("seguisb.ttf", 0)),
    );
    let fallback: Vec<String> = [
        ("symbols", "seguisym.ttf"),
        ("emoji", "seguiemj.ttf"),
        ("cjk", "msyh.ttc"),
        ("japanese", "YuGothM.ttc"),
        ("korean", "malgun.ttf"),
    ]
    .into_iter()
    .filter_map(|(n, f)| add(n, system_font(f, 0)))
    .collect();
    let family = |first: [&Option<String>; 2]| {
        first.into_iter().flatten().chain(&fallback).cloned().collect::<Vec<_>>()
    };
    defs.families.insert(FontFamily::Monospace, family([&regular, &None]));
    defs.families.insert(FontFamily::Name(MONO_BOLD.into()), family([&bold, &regular]));
    defs.families.insert(FontFamily::Proportional, family([&ui, &regular]));
    defs.families.insert(FontFamily::Name(SEMIBOLD.into()), family([&strong, &ui]));
    defs
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.options_mut(|o| {
        o.zoom_with_keyboard = false;
        // Hinted, unbinned glyphs stay crisp at 100 % scaling.
        o.max_passes = std::num::NonZeroUsize::new(2).unwrap();
    });
    restyle(ctx, ctx.pixels_per_point(), false);
}

/// Style of what egui draws. To repeat when the window gets another scale, because borders cover
/// whole physical pixels, or when the choice of reduced motion changes.
pub fn restyle(ctx: &egui::Context, scale: f32, reduced: bool) {
    let edge = |color| Stroke::new(border::whole(border::NORMAL, scale), color);
    ctx.all_styles_mut(|s| {
        let v = &mut s.visuals;
        *v = egui::Visuals::dark();
        v.override_text_color = None;
        // Placeholders of text fields, which are as dark as the canvas.
        v.weak_text_color = Some(MUTED);
        v.panel_fill = CANVAS;
        v.window_fill = SURFACE;
        v.window_stroke = edge(BORDER);
        v.window_corner_radius = radius::DIALOG.into();
        v.menu_corner_radius = radius::PANEL.into();
        let shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(110) };
        v.window_shadow = shadow;
        v.popup_shadow = shadow;
        v.extreme_bg_color = CANVAS;
        v.text_edit_bg_color = Some(CANVAS);
        v.faint_bg_color = RAISED;
        v.selection.bg_fill = SELECTION;
        v.selection.stroke = edge(TEXT);
        v.hyperlink_color = FINISHED;
        // Disabled controls have colors of their own.
        v.disabled_alpha = 1.0;
        // A blinking cursor would draw the window twice a second.
        v.text_cursor.blink = false;
        let w = &mut v.widgets;
        for (state, fill, frame, text) in [
            (&mut w.noninteractive, SURFACE, BORDER, SECONDARY),
            (&mut w.inactive, RAISED, BORDER, TEXT),
            (&mut w.hovered, HOVER, BORDER_HOVER, TEXT),
            // Also what has the keyboard, which has a ring of its own.
            (&mut w.active, HOVER, BORDER_HOVER, TEXT),
            (&mut w.open, RAISED, BORDER_HOVER, TEXT),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = edge(frame);
            state.fg_stroke = Stroke::new(border::NORMAL, text);
            state.corner_radius = radius::CONTROL.into();
            state.expansion = 0.0;
        }
        s.spacing.item_spacing = egui::Vec2::splat(space::S);
        s.spacing.button_padding = egui::vec2(space::S, space::XS);
        s.spacing.interact_size = egui::vec2(32.0, icon::HIT);
        s.spacing.window_margin = space::L.into();
        s.spacing.menu_margin = space::XS.into();
        s.spacing.scroll = ScrollStyle {
            foreground_color: true,
            dormant_background_opacity: 0.0,
            dormant_handle_opacity: 0.4,
            ..ScrollStyle::thin()
        };
        s.interaction.tooltip_delay = motion::TOOLTIP;
        (s.animation_time, s.scroll_animation) = if reduced {
            (0.0, ScrollAnimation::none())
        } else {
            (motion::PANEL, ScrollAnimation::default())
        };
        s.text_styles = [
            (TextStyle::Small, ui_font(size::SMALL)),
            (TextStyle::Body, ui_font(size::BODY)),
            (TextStyle::Button, ui_font(size::BODY)),
            (TextStyle::Heading, semibold(size::TITLE)),
            (TextStyle::Monospace, FontId::monospace(size::BODY.points())),
        ]
        .into();
    });
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;

    const SURFACES: [Color32; 6] = [CANVAS, TERMINAL, SURFACE, HEADER, RAISED, HOVER];
    const STATES: [Color32; 6] = [WORKING, WAITING, PERMISSION, ERROR, FINISHED, LIMITED];

    fn readable(text: Color32, surface: Color32) {
        let ratio = contrast(text, surface);
        assert!(ratio >= 4.5, "{text:?} on {surface:?}: {ratio:.2}");
    }

    #[test]
    fn text_is_readable_on_every_surface_it_may_use() {
        for surface in SURFACES {
            for text in [TEXT, SECONDARY, DANGER].into_iter().chain(STATES) {
                readable(text, surface);
            }
        }
        // Muted is only for the three darkest surfaces. `tests/ui` checks what is drawn.
        for surface in [CANVAS, TERMINAL, SURFACE] {
            readable(MUTED, surface);
        }
        readable(CANVAS, TEXT);
        readable(TEXT, SELECTION);
        readable(TEXT, MATCH);
        readable(TEXT, MATCH_CURRENT);
    }

    #[test]
    fn signs_of_controls_stand_out_on_every_surface() {
        for surface in SURFACES {
            assert!(contrast(FOCUS, surface) >= 3.0 && contrast(SELECTED, surface) >= 3.0, "{surface:?}");
        }
        assert!(contrast(DISABLED, SURFACE) >= 3.0);
        // The line inside the ring separates it from the light main button.
        assert!(contrast(CANVAS, FOCUS) >= 3.0);
    }

    #[test]
    fn text_is_readable_on_tinted_cards_and_groups() {
        for state in STATES {
            let card = TERMINAL.blend(alpha(state, TINT));
            for text in [TEXT, SECONDARY, state] {
                readable(text, card);
            }
        }
        for accent in ACCENTS.into_iter().chain([SECONDARY]) {
            let (open, collapsed) =
                (CANVAS.blend(alpha(accent, GROUP_TINT)), CANVAS.blend(alpha(accent, COLLAPSED_TINT)));
            readable(MUTED, open);
            for text in [TEXT, SECONDARY].into_iter().chain(STATES) {
                readable(text, open);
                readable(text, collapsed);
            }
        }
        for strength in [NOTE_TINT, NOTE_BLOCK] {
            for accent in ACCENTS {
                readable(TEXT, RAISED.blend(alpha(accent, strength)));
            }
        }
        readable(TEXT, HOVER);
    }

    #[test]
    fn permission_and_error_differ_in_lightness_and_hue() {
        assert!(contrast(PERMISSION, ERROR) >= 1.5, "{:.2}", contrast(PERMISSION, ERROR));
        assert!(PERMISSION.b() > PERMISSION.g() && ERROR.b() == ERROR.g(), "pink against red");
    }

    #[test]
    fn borders_cover_whole_physical_pixels() {
        assert_eq!(border::whole(border::NORMAL, 1.0), 1.0);
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            for width in [border::NORMAL, border::STATE, border::OWNER] {
                let pixels = border::whole(width, scale) * scale;
                assert!((pixels - pixels.round()).abs() < 1e-3 && pixels >= 1.0, "{width} at {scale}");
            }
        }
    }

    #[test]
    fn text_on_the_canvas_never_gets_smaller_than_a_caption() {
        assert_eq!(size::zoomed(size::BODY, 1.0), size::BODY);
        assert_eq!(size::zoomed(size::SMALL, 0.1), size::CAPTION);
        assert_eq!(size::zoomed(size::BODY, 100.0), size::LARGEST);
    }

    #[test]
    fn movements_end_on_time_or_at_once() {
        let progress =
            |ms, reduced| motion::progress(std::time::Duration::from_millis(ms), motion::PANEL, reduced);
        assert_eq!((progress(0, false), progress(60, false), progress(9000, false)), (0.0, 0.5, 1.0));
        assert_eq!(progress(0, true), 1.0);
    }

    #[test]
    fn a_longer_flight_takes_more_time_but_never_a_quarter_of_a_second() {
        let times = [0.0, 0.5, 1.5, 3.0].map(motion::flight);
        assert!(times.is_sorted_by(|a, b| a < b), "{times:?}");
        assert_eq!((times[0], times[3], motion::flight(1e6)), (0.12, 0.24, 0.24));
        const { assert!(motion::PANEL <= motion::CAMERA.0 && motion::CAMERA.1 < 0.25) };
    }

    /// Calls that take a corner radius or a border width, and which argument it is. The type `Size`
    /// already keeps numbers out of `ui_font` and `semibold`.
    const SIZED: &[(&str, usize)] = &[
        ("corner_radius(", 0),
        ("CornerRadius::same(", 0),
        ("rect_filled(", 1),
        ("rect_stroke(", 1),
        (".rect(", 1),
        ("line(", 1),
        (".size(", 0),
    ];
    /// Ways around the fonts of this module and the whole pixels of `widgets::line`.
    const BANNED: &[&str] = &["FontId::", "Stroke::new("];

    /// Arguments of a call, from just after its opening bracket.
    fn arguments(source: &str) -> Vec<&str> {
        let (mut depth, mut start, mut found) = (0, 0, Vec::new());
        for (i, c) in source.char_indices() {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' if depth == 0 => {
                    found.push(&source[start..i]);
                    break;
                }
                ')' | ']' | '}' => depth -= 1,
                ',' if depth == 0 => {
                    found.push(&source[start..i]);
                    start = i + 1;
                }
                _ => {}
            }
        }
        found
    }

    /// A number other than zero, which means a square corner.
    fn has_number(expression: &str) -> bool {
        expression
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
            .filter(|w| w.starts_with(|c: char| c.is_ascii_digit()))
            .any(|w| w.trim_end_matches('.').parse::<f32>() != Ok(0.0))
    }

    fn literals(source: &str) -> Vec<String> {
        let mut found = Vec::new();
        for (call, position) in SIZED {
            for (at, _) in source.match_indices(call) {
                // `outline(` is not `line(`.
                let within = source[..at].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
                if within && !call.starts_with('.') {
                    continue;
                }
                let value = arguments(&source[at + call.len()..]).get(*position).copied().unwrap_or("");
                if has_number(value) {
                    found.push(format!("{call}..{}", value.trim()));
                }
            }
        }
        found.extend(BANNED.iter().filter(|b| source.contains(**b)).map(|b| (*b).to_owned()));
        for (at, _) in source.match_indices("let radius =") {
            let value = source[at..].split(';').next().unwrap_or_default();
            if has_number(value) {
                found.push(value.to_owned());
            }
        }
        found
    }

    #[test]
    fn the_search_for_literals_finds_them() {
        assert_eq!(literals("egui::FontId::proportional(x); a.size().x; t.size(9.0)").len(), 2);
        assert_eq!(literals("p.rect_filled(r.shrink(1.0), 0.0, c); p.rect_stroke(r, 6.0, s)").len(), 1);
        assert_eq!(
            literals("let radius = (9.0 * z).clamp(a, b); p.rect_filled(r, radius::PANEL, c)").len(),
            1
        );
        assert_eq!(literals("line(p.ctx(), 1.5, c); line(ctx, border::STATE, c); outline(a, 2.0)").len(), 1);
        assert_eq!(literals("Stroke::new(border::NORMAL, c); Stroke::NONE").len(), 1);
    }

    /// Code of the interface without its tests, by file.
    fn interface() -> Vec<(PathBuf, String)> {
        fn visit(dir: &Path, all: &mut Vec<(PathBuf, String)>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let path = e.unwrap().path();
                if path.is_dir() {
                    visit(&path, all);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let source = std::fs::read_to_string(&path).unwrap();
                    let code = source.split("#[cfg(test)]").next().unwrap_or_default();
                    all.push((path, code.to_owned()));
                }
            }
        }
        let mut all = Vec::new();
        visit(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app"), &mut all);
        assert!(all.len() > 30, "{} files", all.len());
        all
    }

    #[test]
    fn the_interface_takes_its_sizes_from_the_tokens() {
        let found: Vec<String> = interface()
            .into_iter()
            .flat_map(|(path, code)| {
                // The one place that makes strokes.
                let code = code.replace("Stroke::new(border::whole(", "");
                literals(&code).into_iter().map(move |l| format!("{}: {l}", path.display()))
            })
            .collect();
        assert!(found.is_empty(), "{} literals\n{}", found.len(), found.join("\n"));
    }

    #[test]
    fn the_interface_uses_the_shared_controls() {
        const OWN: &[&str] = &[
            "egui::Button",
            "ui.button(",
            "ui.checkbox(",
            "ui.radio",
            "selectable_label(",
            "selectable_value(",
            "ComboBox",
            "TextEdit::",
            "menu_button(",
            "Popup::menu(",
            ".context_menu(|",
        ];
        let others = interface().into_iter().filter(|(p, _)| !p.parent().unwrap().ends_with("app/controls"));
        let found: Vec<String> = others
            .flat_map(|(path, code)| {
                let used = OWN.iter().filter(move |w| code.contains(**w));
                used.map(move |w| format!("{}: {w}", path.display()))
            })
            .collect();
        assert!(found.is_empty(), "widgets of egui without the states of Orbit\n{}", found.join("\n"));
    }
}
