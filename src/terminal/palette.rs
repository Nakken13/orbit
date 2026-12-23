//! Terminal color resolution.

use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};

const fn rgb(v: u32) -> Rgb {
    Rgb {
        r: (v >> 16) as u8,
        g: (v >> 8) as u8,
        b: v as u8,
    }
}

/// Muted ANSI palette tuned for the #111113 terminal background.
pub struct Palette {
    ansi: [Rgb; 16],
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            ansi: [
                rgb(0x2a2a2e),
                rgb(0xe5737a),
                rgb(0x72b58b),
                rgb(0xdfb072),
                rgb(0x769ff5),
                rgb(0xb892d8),
                rgb(0x6cb6c4),
                rgb(0xc9c9cf),
                rgb(0x707078),
                rgb(0xf48a90),
                rgb(0x8fd0a6),
                rgb(0xf0c890),
                rgb(0x9bbafa),
                rgb(0xcfaeea),
                rgb(0x8fd0dc),
                rgb(0xf2f2f4),
            ],
            foreground: rgb(0xdededf),
            background: rgb(0x111113),
            cursor: rgb(0xededef),
        }
    }
}

impl Palette {
    pub fn indexed_rgb(&self, i: usize) -> Rgb {
        match i {
            0..16 => self.ansi[i],
            16..232 => {
                let i = i - 16;
                let level = |v: usize| if v == 0 { 0 } else { (55 + v * 40) as u8 };
                Rgb {
                    r: level(i / 36),
                    g: level(i / 6 % 6),
                    b: level(i % 6),
                }
            }
            232..=255 => {
                let v = (8 + (i - 232) * 10) as u8;
                Rgb { r: v, g: v, b: v }
            }
            257 | 268 => self.background,
            258 => self.cursor,
            259..=266 => dim(self.ansi[i - 259]),
            _ => self.foreground,
        }
    }

    /// Resolves a cell color, honouring program overrides.
    pub fn resolve(&self, color: Color, overrides: &Colors, bold: bool, dimmed: bool) -> Rgb {
        let index = match color {
            Color::Spec(c) => return if dimmed { dim(c) } else { c },
            Color::Indexed(i) => usize::from(i),
            Color::Named(n) => match n {
                NamedColor::BrightForeground => NamedColor::Foreground as usize,
                n => n as usize,
            },
        };
        let index = if bold && index < 8 { index + 8 } else { index };
        let c = overrides[index].unwrap_or_else(|| self.indexed_rgb(index));
        if dimmed { dim(c) } else { c }
    }
}

fn dim(c: Rgb) -> Rgb {
    let f = |v: u8| (u16::from(v) * 2 / 3) as u8;
    Rgb {
        r: f(c.r),
        g: f(c.g),
        b: f(c.b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xterm_cube_and_gray_ramp() {
        let p = Palette::default();
        assert_eq!(p.indexed_rgb(16), rgb(0x000000));
        assert_eq!(p.indexed_rgb(196), rgb(0xff0000));
        assert_eq!(p.indexed_rgb(231), rgb(0xffffff));
        assert_eq!(p.indexed_rgb(232), rgb(0x080808));
        assert_eq!(p.indexed_rgb(255), rgb(0xeeeeee));
    }
}
