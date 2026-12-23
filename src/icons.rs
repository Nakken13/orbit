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
    Arrow,
    Star,
    StarFilled,
}

/// The application icon: a ring with a core and a satellite on a dark rounded square.
pub fn app_icon(size: u32) -> eframe::egui::IconData {
    let s = size as f32;
    let cover = |d: f32| (0.5 - d * s).clamp(0.0, 1.0);
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (u, v) = ((x as f32 + 0.5) / s - 0.5, (y as f32 + 0.5) / s - 0.5);
            let (qx, qy) = (u.abs() - 0.28, v.abs() - 0.28);
            let square = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - 0.2;
            let ring = (u.hypot(v) - 0.27).abs() - 0.028;
            let core = u.hypot(v) - 0.095;
            let moon = (u - 0.19).hypot(v + 0.19) - 0.085;
            // The satellite cuts a gap into the ring so both stay readable at 16 pixels.
            let light = cover(ring) * (1.0 - cover(moon - 0.04));
            let light = light.max(cover(core));
            let accent = cover(moon);
            let mix = |bg: f32, fg: f32, hi: f32| {
                let c = bg + (fg - bg) * light;
                (c + (hi - c) * accent) as u8
            };
            rgba.extend([mix(24.0, 237.0, 234.0), mix(24.0, 237.0, 183.0), mix(27.0, 239.0, 106.0)]);
            rgba.push((cover(square) * 255.0) as u8);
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
            ring(8.0, 8.0, 5.6);
            dot(8.0, 8.0, 1.9);
            dot(12.0, 4.0, 1.7);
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
