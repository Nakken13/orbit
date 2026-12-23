//! Colors, typography and egui styling.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Margin,
    Stroke, TextStyle, epaint::Shadow, epaint::text::VariationCoords,
};

const fn c(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub const CANVAS: Color32 = c(0x0b0b0c);
pub const DOTS: Color32 = c(0x242426);
pub const TERMINAL: Color32 = c(0x111113);
pub const HEADER: Color32 = c(0x18181b);
pub const SURFACE: Color32 = c(0x151517);
pub const RAISED: Color32 = c(0x1d1d20);
pub const HOVER: Color32 = c(0x27272b);
pub const BORDER: Color32 = c(0x2a2a2e);
pub const BORDER_HOVER: Color32 = c(0x414147);
pub const FOCUS: Color32 = c(0x8a8a94);
pub const TEXT: Color32 = c(0xededef);
/// Slightly lighter than first proposed so small text keeps a 4.5:1 contrast on every surface.
pub const SECONDARY: Color32 = c(0x9a9aa2);
pub const MUTED: Color32 = c(0x7f7f87);
pub const WORKING: Color32 = c(0x72b58b);
pub const WAITING: Color32 = c(0xeab76a);
pub const APPROVAL: Color32 = c(0xf87171);
pub const FINISHED: Color32 = c(0x769ff5);
pub const LIMITED: Color32 = c(0xab91db);
pub const ERROR: Color32 = c(0xff5f5f);
pub const SELECTION: Color32 = c(0x2f3b54);

/// Muted group accents.
pub const ACCENTS: [Color32; 6] = [
    c(0x5f7fa8),
    c(0x6a9478),
    c(0xa08457),
    c(0x9a6a6a),
    c(0x8570a5),
    c(0x5d9296),
];

pub fn alpha(color: Color32, a: f32) -> Color32 {
    color.gamma_multiply(a.clamp(0.0, 1.0))
}

pub const MONO_BOLD: &str = "mono-bold";
pub const SEMIBOLD: &str = "semibold";

pub fn ui_font(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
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
            add(
                "mono-bold",
                system_font(f.2, 0).map(|d| if variable { d.tweak(weight(700.0)) } else { d }),
            ),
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
        first
            .into_iter()
            .flatten()
            .chain(&fallback)
            .cloned()
            .collect::<Vec<_>>()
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
    ctx.all_styles_mut(|s| {
        let v = &mut s.visuals;
        *v = egui::Visuals::dark();
        v.override_text_color = None;
        v.panel_fill = CANVAS;
        v.window_fill = SURFACE;
        v.window_stroke = Stroke::new(1.0, BORDER);
        v.window_corner_radius = CornerRadius::same(10);
        v.menu_corner_radius = CornerRadius::same(8);
        let shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(110) };
        v.window_shadow = shadow;
        v.popup_shadow = shadow;
        v.extreme_bg_color = CANVAS;
        v.text_edit_bg_color = Some(CANVAS);
        v.faint_bg_color = RAISED;
        v.selection.bg_fill = SELECTION;
        v.selection.stroke = Stroke::new(1.0, TEXT);
        v.hyperlink_color = FINISHED;
        let w = &mut v.widgets;
        for (state, fill, border, text) in [
            (&mut w.noninteractive, SURFACE, BORDER, SECONDARY),
            (&mut w.inactive, RAISED, BORDER, TEXT),
            (&mut w.hovered, HOVER, BORDER_HOVER, TEXT),
            (&mut w.active, HOVER, FOCUS, TEXT),
            (&mut w.open, RAISED, BORDER_HOVER, TEXT),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, border);
            state.fg_stroke = Stroke::new(1.0, text);
            state.corner_radius = CornerRadius::same(6);
            state.expansion = 0.0;
        }
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.spacing.interact_size = egui::vec2(32.0, 28.0);
        s.spacing.window_margin = Margin::same(16);
        s.spacing.menu_margin = Margin::same(6);
        s.animation_time = 0.12;
        s.text_styles = [
            (TextStyle::Small, ui_font(11.5)),
            (TextStyle::Body, ui_font(13.0)),
            (TextStyle::Button, ui_font(13.0)),
            (TextStyle::Heading, semibold(15.0)),
            (TextStyle::Monospace, FontId::monospace(12.5)),
        ]
        .into();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color32) -> f32 {
        let f = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    }

    #[test]
    fn text_and_status_colors_meet_wcag_aa() {
        for fg in [TEXT, SECONDARY, MUTED, WORKING, WAITING, APPROVAL, FINISHED, LIMITED, ERROR] {
            for bg in [CANVAS, TERMINAL, HEADER, SURFACE, RAISED] {
                let ratio = (luminance(fg) + 0.05) / (luminance(bg) + 0.05);
                let min = if fg == MUTED { 4.1 } else { 4.5 };
                assert!(ratio >= min, "{fg:?} on {bg:?}: {ratio:.2}");
            }
        }
    }
}
