//! Monochrome line icons drawn as vectors, crisp at every scale.

use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Orbit,
    Claude,
    Shell,
    Plus,
    Minus,
    Close,
    Search,
    Settings,
    Fit,
    Back,
    Forward,
    Check,
    Lock,
    Question,
    Alert,
    Clock,
    Idle,
    Working,
    Unknown,
    Stopped,
    ChevronDown,
    ChevronRight,
    Grid,
    Rows,
    Columns,
    Branch,
    Folder,
    Bell,
    Restart,
    More,
    Group,
    Layers,
    Map,
    Arrow,
    Star,
    StarFilled,
    Copy,
    Panel,
    Pointer,
    Hand,
    Note,
    Edit,
}

/// Rise of the logo's ring to the right, in radians.
const TILT: f32 = -0.436;

/// Whether the logo covers a point, in pixels of `assets/orbit_logo.png` from its centre. `gap` separates
/// the planet from its ring.
fn in_logo(x: f32, y: f32, gap: f32) -> bool {
    let (sin, cos) = TILT.sin_cos();
    let (along, across) = (x * cos + y * sin, y * cos - x * sin);
    // Between two ellipses, grown by `by` on both sides.
    let band = |by: f32| {
        (along / (746.0 + by)).hypot((across - 3.0) / (187.0 + by)) < 1.0
            && (along / (600.0 - by)).hypot(across / (70.0 - by)) > 1.0
    };
    let (front, distance) = (across > 0.0, x.hypot(y));
    let ring = band(0.0) && (front || distance > 330.0 + gap);
    ring || distance < 330.0 && !(front && band(gap))
}

/// The application icon: the logo on a dark rounded square.
pub fn app_icon(size: u32) -> eframe::egui::IconData {
    /// Samples per pixel, in each direction.
    const FINE: u32 = 6;
    let s = size as f32;
    let cover = |d: f32| (0.5 - d * s).clamp(0.0, 1.0);
    // The margin of the logo is cropped: 683 of its pixels become 43% of the width.
    let scale = 683.0 / 0.43;
    // Wider in small icons, where the planet and the ring would run together.
    let gap = (1.2 * scale / s).clamp(45.0, 65.0);
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (u, v) = ((x as f32 + 0.5) / s - 0.5, (y as f32 + 0.5) / s - 0.5);
            let (qx, qy) = (u.abs() - 0.28, v.abs() - 0.28);
            let square = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - 0.2;
            let at = |pixel: u32, i: u32| ((pixel as f32 + (i as f32 + 0.5) / FINE as f32) / s - 0.5) * scale;
            let hits = (0..FINE * FINE).filter(|i| in_logo(at(x, i % FINE), at(y, i / FINE), gap)).count();
            let light = hits as f32 / (FINE * FINE) as f32;
            let mix = |dark: f32| (dark + (245.0 - dark) * light) as u8;
            rgba.extend([mix(11.0), mix(11.0), mix(12.0), (cover(square) * 255.0) as u8]);
        }
    }
    eframe::egui::IconData { rgba, width: size, height: size }
}

/// Draws `icon` centred in `rect`, on a 16-unit design grid.
pub fn draw(p: &Painter, icon: Icon, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height()) / 16.0;
    let o = rect.center() - vec2(8.0, 8.0) * s;
    let at = |x: f32, y: f32| -> Pos2 { pos2(o.x + x * s, o.y + y * s) };
    let stroke = Stroke::new((1.4 * s).max(1.0), color);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| at(x, y)).collect(), stroke));
    };
    let ring = |x: f32, y: f32, r: f32| {
        p.circle_stroke(at(x, y), r * s, stroke);
    };
    let dot = |x: f32, y: f32, r: f32| {
        p.circle_filled(at(x, y), (r * s).max(0.8), color);
    };
    let frame = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        p.rect_stroke(Rect::from_min_max(at(x0, y0), at(x1, y1)), r * s, stroke, StrokeKind::Middle);
    };
    match icon {
        Icon::Orbit => {
            // The logo with a ring as thin as the lines of the other icons.
            let (sin, cos) = TILT.sin_cos();
            let tilt = |(u, v): (f32, f32)| (8.0 + u * cos - v * sin, 8.0 + u * sin + v * cos);
            let front = |u: f32| 1.7 * (1.0 - (u / 7.0).powi(2)).sqrt();
            let planet = (0..96).map(|i| std::f32::consts::TAU * i as f32 / 96.0);
            let planet: Vec<(f32, f32)> = planet.map(|a| (4.0 * a.cos(), 4.0 * a.sin())).collect();
            let fill = |pts: Vec<(f32, f32)>| {
                let pts = pts.into_iter().map(tilt).map(|(x, y)| at(x, y)).collect();
                p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
            };
            fill(planet.iter().map(|&(u, v)| (u, v.min(front(u) - 1.4))).collect());
            fill(planet.iter().copied().filter(|&(u, v)| v > front(u) + 1.4).collect());
            // Open at the back, where the planet hides it.
            let arc = std::f32::consts::PI + 2.0 * 0.87;
            let around = (0..=48).map(|i| arc * i as f32 / 48.0 - 0.87);
            line(&around.map(|a| tilt((7.0 * a.cos(), 1.7 * a.sin()))).collect::<Vec<_>>());
        }
        Icon::Claude => {
            for i in 0..4 {
                let a = std::f32::consts::FRAC_PI_4 * i as f32;
                let (dx, dy) = (a.cos() * 5.2, a.sin() * 5.2);
                line(&[(8.0 - dx, 8.0 - dy), (8.0 + dx, 8.0 + dy)]);
            }
        }
        Icon::Shell => {
            line(&[(3.0, 4.5), (6.8, 8.0), (3.0, 11.5)]);
            line(&[(8.6, 11.8), (13.0, 11.8)]);
        }
        Icon::Plus => {
            line(&[(8.0, 3.2), (8.0, 12.8)]);
            line(&[(3.2, 8.0), (12.8, 8.0)]);
        }
        Icon::Minus => line(&[(3.2, 8.0), (12.8, 8.0)]),
        Icon::Close => {
            line(&[(4.2, 4.2), (11.8, 11.8)]);
            line(&[(11.8, 4.2), (4.2, 11.8)]);
        }
        Icon::Search => {
            ring(7.0, 7.0, 4.2);
            line(&[(10.2, 10.2), (13.4, 13.4)]);
        }
        Icon::Settings => {
            for (y, x) in [(5.0, 10.2), (11.0, 5.8)] {
                line(&[(2.4, y), (x - 2.0, y)]);
                line(&[(x + 2.0, y), (13.6, y)]);
                ring(x, y, 2.0);
            }
        }
        Icon::Fit => {
            for (x, y, dx, dy) in [
                (3.0, 3.0, 1.0, 1.0),
                (13.0, 3.0, -1.0, 1.0),
                (3.0, 13.0, 1.0, -1.0),
                (13.0, 13.0, -1.0, -1.0),
            ] {
                line(&[(x + 3.2 * dx, y), (x, y), (x, y + 3.2 * dy)]);
            }
        }
        Icon::Back => {
            line(&[(6.4, 3.8), (3.0, 7.2), (6.4, 10.6)]);
            line(&[(3.2, 7.2), (10.4, 7.2), (12.8, 9.4), (12.8, 12.6)]);
        }
        Icon::Forward => {
            line(&[(9.6, 3.8), (13.0, 7.2), (9.6, 10.6)]);
            line(&[(12.8, 7.2), (5.6, 7.2), (3.2, 9.4), (3.2, 12.6)]);
        }
        Icon::Check => line(&[(3.2, 8.4), (6.6, 11.6), (12.8, 4.8)]),
        Icon::Lock => {
            frame(3.6, 7.2, 12.4, 13.2, 1.4);
            line(&[(5.4, 7.0), (5.4, 5.2), (6.4, 3.4), (8.0, 2.8), (9.6, 3.4), (10.6, 5.2), (10.6, 7.0)]);
        }
        Icon::Question => {
            line(&[
                (5.4, 5.6),
                (6.2, 3.8),
                (8.0, 3.2),
                (9.8, 3.8),
                (10.6, 5.5),
                (9.7, 7.2),
                (8.0, 8.3),
                (8.0, 9.8),
            ]);
            dot(8.0, 12.6, 1.0);
        }
        Icon::Alert => {
            line(&[(8.0, 2.6), (14.0, 13.0), (2.0, 13.0), (8.0, 2.6), (14.0, 13.0)]);
            line(&[(8.0, 6.4), (8.0, 9.4)]);
            dot(8.0, 11.2, 0.8);
        }
        Icon::Clock => {
            ring(8.0, 8.0, 5.4);
            line(&[(8.0, 4.8), (8.0, 8.2), (10.4, 9.6)]);
        }
        Icon::Idle => {
            ring(8.0, 8.0, 4.6);
        }
        Icon::Working => {
            dot(8.0, 8.0, 2.4);
            ring(8.0, 8.0, 5.2);
        }
        Icon::Unknown => {
            for i in 0..6 {
                let a = std::f32::consts::TAU * i as f32 / 6.0;
                let b = a + 0.6;
                line(&[
                    (8.0 + 5.0 * a.cos(), 8.0 + 5.0 * a.sin()),
                    (8.0 + 5.0 * b.cos(), 8.0 + 5.0 * b.sin()),
                ]);
            }
        }
        Icon::Stopped => frame(4.4, 4.4, 11.6, 11.6, 1.2),
        Icon::ChevronDown => line(&[(4.4, 6.2), (8.0, 9.8), (11.6, 6.2)]),
        Icon::ChevronRight => line(&[(6.2, 4.4), (9.8, 8.0), (6.2, 11.6)]),
        Icon::Grid => {
            for (x, y) in [(2.8, 2.8), (9.2, 2.8), (2.8, 9.2), (9.2, 9.2)] {
                frame(x, y, x + 4.0, y + 4.0, 0.8);
            }
        }
        Icon::Rows => {
            frame(2.8, 3.0, 13.2, 6.8, 0.8);
            frame(2.8, 9.2, 13.2, 13.0, 0.8);
        }
        Icon::Columns => {
            frame(3.0, 2.8, 6.8, 13.2, 0.8);
            frame(9.2, 2.8, 13.0, 13.2, 0.8);
        }
        Icon::Branch => {
            ring(4.8, 3.8, 1.6);
            ring(4.8, 12.2, 1.6);
            ring(11.4, 5.4, 1.6);
            line(&[(4.8, 5.4), (4.8, 10.6)]);
            line(&[(11.4, 7.0), (10.6, 8.8), (4.8, 9.6)]);
        }
        Icon::Folder => {
            line(&[
                (2.6, 12.4),
                (2.6, 3.8),
                (6.4, 3.8),
                (7.8, 5.6),
                (13.4, 5.6),
                (13.4, 12.4),
                (2.6, 12.4),
                (2.6, 3.8),
            ]);
        }
        Icon::Bell => {
            line(&[
                (3.4, 11.2),
                (4.6, 9.6),
                (4.6, 6.6),
                (5.8, 4.2),
                (8.0, 3.2),
                (10.2, 4.2),
                (11.4, 6.6),
                (11.4, 9.6),
                (12.6, 11.2),
                (3.4, 11.2),
            ]);
            line(&[(6.8, 13.2), (9.2, 13.2)]);
        }
        Icon::Restart => {
            let pts: Vec<(f32, f32)> = (0..=14)
                .map(|i| {
                    let a = -0.6 + i as f32 * 0.38;
                    (8.0 + 4.8 * a.cos(), 8.0 + 4.8 * a.sin())
                })
                .collect();
            line(&pts);
            line(&[(12.6, 2.4), (12.2, 5.5), (9.2, 5.2)]);
        }
        Icon::More => {
            for x in [3.8, 8.0, 12.2] {
                dot(x, 8.0, 1.1);
            }
        }
        Icon::Group => {
            frame(2.4, 2.4, 13.6, 13.6, 2.0);
            frame(5.2, 6.2, 10.8, 10.8, 0.8);
        }
        Icon::Layers => {
            line(&[(8.0, 2.8), (13.6, 5.8), (8.0, 8.8), (2.4, 5.8), (8.0, 2.8), (13.6, 5.8)]);
            line(&[(2.4, 9.6), (8.0, 12.8), (13.6, 9.6)]);
        }
        Icon::Map => {
            line(&[(6.0, 11.2), (6.0, 2.8), (2.4, 4.4), (2.4, 12.8), (6.0, 11.2), (10.0, 13.2)]);
            line(&[(10.0, 13.2), (13.6, 11.6), (13.6, 3.2), (10.0, 4.8), (10.0, 13.2)]);
            line(&[(6.0, 2.8), (10.0, 4.8)]);
        }
        Icon::Copy => {
            frame(5.8, 5.8, 13.4, 13.4, 1.4);
            line(&[(3.6, 10.2), (2.6, 9.2), (2.6, 2.6), (9.2, 2.6), (10.2, 3.6)]);
        }
        Icon::Panel => {
            frame(2.6, 3.4, 13.4, 12.6, 1.6);
            line(&[(9.6, 3.4), (9.6, 12.6)]);
        }
        Icon::Pointer => {
            line(&[(3.8, 2.4), (3.8, 12.6), (6.5, 10.1), (8.3, 13.8), (10.1, 12.9), (8.3, 9.4), (12.0, 9.2)]);
            line(&[(12.0, 9.2), (3.8, 2.4), (3.8, 4.0)]);
        }
        Icon::Hand => {
            // Fingers, then the palm with the thumb.
            for (x, top) in [(5.6, 4.0), (8.3, 2.6), (11.0, 4.0)] {
                line(&[(x, top), (x, 8.2)]);
            }
            line(&[(5.6, 8.0), (5.6, 9.8), (3.0, 7.6), (2.4, 8.8), (5.6, 13.0), (10.4, 13.4), (13.4, 10.6)]);
            line(&[(13.4, 10.6), (13.4, 5.8)]);
        }
        Icon::Note => {
            line(&[(9.2, 13.4), (2.6, 13.4), (2.6, 2.6), (13.4, 2.6), (13.4, 9.2), (9.2, 13.4), (9.2, 9.2)]);
            line(&[(9.2, 9.2), (13.4, 9.2)]);
        }
        Icon::Edit => {
            line(&[(3.0, 13.0), (3.6, 9.8), (10.4, 3.0), (13.0, 5.6), (6.2, 12.4), (3.0, 13.0), (3.6, 9.8)]);
            line(&[(8.7, 4.7), (11.3, 7.3)]);
        }
        Icon::Arrow => {
            line(&[(3.0, 8.0), (13.0, 8.0)]);
            line(&[(9.0, 4.0), (13.0, 8.0), (9.0, 12.0)]);
        }
        Icon::Star | Icon::StarFilled => {
            let pts: Vec<(f32, f32)> = (0..=11)
                .map(|i| {
                    let a = std::f32::consts::PI * (i as f32 / 5.0 - 0.5);
                    let r = if i % 2 == 0 { 6.0 } else { 2.7 };
                    (8.0 + r * a.cos(), 8.4 + r * a.sin())
                })
                .collect();
            if icon == Icon::StarFilled {
                // A star is concave, so it is filled as a fan around its centre.
                let mut fill = Mesh::default();
                fill.colored_vertex(at(8.0, 8.4), color);
                for &(x, y) in &pts[..10] {
                    fill.colored_vertex(at(x, y), color);
                }
                for i in 0..10 {
                    fill.add_triangle(0, i + 1, (i + 1) % 10 + 1);
                }
                p.add(Shape::mesh(fill));
            }
            line(&pts);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::app_icon;

    /// Width, samples per pixel and pixels.
    fn decode(png: &[u8]) -> (usize, usize, Vec<u8>) {
        let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
        let mut data = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut data).unwrap();
        (info.width as usize, info.color_type.samples(), data)
    }

    #[test]
    fn app_icon_follows_the_logo() {
        let (side, samples, logo) = decode(include_bytes!("../assets/orbit_logo.png"));
        let (mut both, mut either) = (0, 0);
        for (i, p) in app_icon(256).rgba.chunks(4).enumerate() {
            // The icon crops the margin of the logo: 683 of its pixels become 43% of the width.
            let at = |k: usize| ((k as f32 + 0.5) / 256.0 - 0.5) * 683.0 / 0.43 + side as f32 / 2.0;
            let (x, y) = (at(i % 256) as usize, at(i / 256) as usize);
            let (drawn, wanted) = (p[0] > 128, logo[(y * side + x) * samples] > 128);
            both += usize::from(drawn && wanted);
            either += usize::from(drawn || wanted);
        }
        let overlap = both as f32 / either as f32;
        assert!(overlap > 0.97, "the icon covers {overlap} of the logo");
    }

    #[test]
    fn program_file_has_the_window_icon() {
        let ico = include_bytes!("../assets/orbit.ico");
        let int = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap()) as usize;
        for entry in 0..usize::from(ico[4]) {
            let head = 6 + 16 * entry;
            let (len, start) = (int(head + 8), int(head + 12));
            let (side, _, rgba) = decode(&ico[start..start + len]);
            assert!(rgba == app_icon(side as u32).rgba, "run `make_icon`: {side} px differs");
        }
    }
}
