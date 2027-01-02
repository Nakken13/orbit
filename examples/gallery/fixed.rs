//! Replaces the values that change from one run to the next: waiting times, computer load, and what the
//! inspector measures.
//!
//! The application has no switch for this, so the text is replaced after the window was drawn and
//! before it is painted. What is around it was placed for the real value, so a capture is only
//! taken while every real value is as wide as the one shown instead. The load line and the inspector have
//! fixed places.

use std::sync::Arc;

use eframe::egui::epaint::TextShape;
use eframe::egui::epaint::text::{ByteRange, ByteRangeExt as _, LayoutJob};
use eframe::egui::layers::ShapeIdx;
use eframe::egui::{Context, Id, LayerId, Order, Rect, Shape};

/// Captures wait until every age lies in this range, in seconds. In the interface font the 1 is
/// narrower than the other digits, so ages below 20 would not be as wide as `SECONDS`.
pub const AGES: std::ops::Range<u64> = 20..58;

const SECONDS: &str = "42";
const LOAD: [&str; 3] = ["23%", "58%", "11%"];
/// Memory of all sessions.
const AMOUNT: &str = "420 MB";
const SHORT: &str = "420M";

/// A text on screen, in points.
pub struct Label {
    pub text: String,
    pub rect: Rect,
}

/// Fixes the changing values of this frame. Returns all texts, the topmost last, and whether an
/// age had another width than the one that replaced it.
pub fn apply(ctx: &Context) -> (Vec<Label>, bool) {
    let mut layers = vec![LayerId::background()];
    layers.extend(ctx.memory(|m| m.layer_ids().collect::<Vec<_>>()));
    layers.dedup();
    let corner = LayerId::new(Order::Middle, Id::unique("minimap"));
    let inspector = LayerId::new(Order::Middle, Id::unique("inspector"));
    let dialog = LayerId::new(Order::Foreground, Id::unique("dialog"));
    let mut labels = Vec::new();
    let mut moved = false;
    for layer in layers {
        let shapes: Vec<_> =
            ctx.graphics(|g| g.get(layer).map(|l| l.all_entries().cloned().collect()).unwrap_or_default());
        let mut loads = LOAD.iter();
        let resources =
            shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == "Resources"));
        for (i, mut clipped) in shapes.into_iter().enumerate() {
            let mut changed = false;
            texts(&mut clipped.shape, &mut |t| {
                let text = t.galley.text();
                let fact = fixed_fact(text).filter(|_| layer == inspector).map(str::to_owned);
                // The figures of the list of resources are left-aligned, like these.
                let fact = fact.or_else(|| fixed_resource(text).filter(|_| layer == dialog && resources));
                if let Some(new) = fact.or_else(|| fixed_estimate(text)).or_else(|| fixed_warning(text)) {
                    let left = t.pos.x;
                    replace(ctx, t, new);
                    t.pos.x = left;
                    changed = true;
                }
                let text = t.galley.text();
                // The zoom value above has another size.
                let small = t.galley.job.sections.first().is_some_and(|s| s.format.font_id.size < 12.0);
                let new = if layer == corner && small && is_short(text) {
                    Some(SHORT.to_owned())
                } else if layer == corner {
                    (small && is_load(text)).then(|| loads.next().map(|l| (*l).to_owned())).flatten()
                } else {
                    fixed_age(text)
                };
                if let Some(new) = new {
                    let same = replace(ctx, t, new);
                    moved |= !same && layer != corner;
                    changed = true;
                }
                let rect = t.visual_bounding_rect().intersect(clipped.clip_rect);
                labels.push(Label { text: t.galley.text().to_owned(), rect });
            });
            if changed {
                ctx.graphics_mut(|g| {
                    if let Some(l) = g.get_mut(layer) {
                        l.mutate_shape(ShapeIdx(i), |s| s.shape = clipped.shape);
                    }
                });
            }
        }
    }
    (labels, moved)
}

fn texts(shape: &mut Shape, f: &mut impl FnMut(&mut TextShape)) {
    match shape {
        Shape::Text(t) => f(t),
        Shape::Vec(v) => v.iter_mut().for_each(|s| texts(s, f)),
        _ => {}
    }
}

/// Keeps the right edge, because load values are right-aligned. Returns whether the width is the same.
fn replace(ctx: &Context, shape: &mut TextShape, text: String) -> bool {
    let mut job = LayoutJob::clone(&shape.galley.job);
    // Every text replaced here has one format.
    job.sections.truncate(1);
    if let Some(s) = job.sections.first_mut() {
        s.byte_range = ByteRange::full(&text);
    }
    job.text = text;
    let galley: Arc<_> = ctx.fonts_mut(|f| f.layout_job(job));
    let wider = shape.galley.size().x - galley.size().x;
    shape.pos.x += wider;
    shape.galley = galley;
    wider == 0.0
}

/// The memory that the composer expects, from that of the programs of the scene.
fn fixed_estimate(text: &str) -> Option<String> {
    let (_, from) = text.strip_prefix("Estimate: about ")?.split_once(" of memory")?;
    Some(format!("Estimate: about 420 MB of memory{from}"))
}

/// Another value of the same form, for a process number, a size, a load or a conversation.
fn fixed_fact(text: &str) -> Option<&'static str> {
    let number = |t: &str| t.parse::<f32>().is_ok();
    let hex = |t: &str| t.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    match text {
        t if t.strip_suffix(" MB").is_some_and(number) => Some("84 MB"),
        t if t.strip_suffix('%').is_some_and(number) => Some("1.2%"),
        t if t.len() == 36 && hex(t) => Some("3f2a9c1e-7b40-4d1c-9e55-0c8d2f6a1b73"),
        // The number of processes is shorter.
        t if t.len() > 2 && t.parse::<u32>().is_ok() => Some("12840"),
        _ => None,
    }
}

fn is_short(text: &str) -> bool {
    text.strip_suffix(['M', 'G']).is_some_and(|n| n.parse::<f32>().is_ok())
}

/// The memory of the computer in its warning.
fn fixed_warning(text: &str) -> Option<String> {
    let (_, rest) = text.strip_prefix("Computer memory is at ")?.split_once('%')?;
    Some(format!("Computer memory is at 92%{rest}"))
}

fn is_amount(text: &str) -> bool {
    let number = |t: &str| t.parse::<f32>().is_ok();
    text.strip_suffix(" MB").or_else(|| text.strip_suffix(" GB")).is_some_and(number)
}

/// A figure of the list of resources.
fn fixed_resource(text: &str) -> Option<String> {
    let new = match text {
        t if t.contains(" of ") && t.ends_with('B') => "9.4 GB of 16.0 GB",
        t if is_amount(t) => AMOUNT,
        t if t.strip_suffix('%').is_some_and(|n| n.parse::<f32>().is_ok()) => "1.2%",
        _ => return None,
    };
    Some(new.to_owned())
}

fn is_load(text: &str) -> bool {
    text == "–" || text.strip_suffix('%').is_some_and(|n| n.parse::<u8>().is_ok())
}

/// `Working  17s` or `17s`, with the seconds replaced.
fn fixed_age(text: &str) -> Option<String> {
    let (label, age) = text.split_at(text.rfind("  ").map_or(0, |i| i + 2));
    let digits = age.strip_suffix('s')?;
    if digits.len() != 2 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(format!("{label}{SECONDS}s"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ages_are_replaced() {
        assert_eq!(fixed_age("Working  17s").as_deref(), Some("Working  42s"));
        assert_eq!(fixed_age("59s").as_deref(), Some("42s"));
        for text in ["Working", "7s", "Working  5m", "4 terminals", "100%", "abs", ""] {
            assert_eq!(fixed_age(text), None, "{text}");
        }
    }

    #[test]
    fn painted_ages_are_replaced() {
        let ctx = Context::default();
        ctx.set_fonts(orbit::theme::fonts(None));
        let mut seen = Vec::new();
        let mut output = ctx.run_ui(eframe::egui::RawInput::default(), |ui| {
            ui.label("Working  27s");
            // The second pass reads what the first one left to paint.
            seen = [apply(ui.ctx()), apply(ui.ctx())].into();
        });
        output.textures_delta.clear();
        for (labels, moved) in seen {
            assert_eq!(labels.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["Working  42s"]);
            assert!(!moved);
        }
    }

    #[test]
    fn measured_facts_are_replaced() {
        for (real, shown) in [("7 MB", "84 MB"), ("0.3%", "1.2%"), ("31044", "12840")] {
            assert_eq!(fixed_fact(real), Some(shown));
        }
        let id = "c3a1f0de-1111-4222-8333-444455556666";
        assert_eq!(fixed_fact(id).map(str::len), Some(id.len()));
        for text in ["2", "Not available", "main", "Under 1 MB", "42s", ""] {
            assert_eq!(fixed_fact(text), None, "{text}");
        }
    }

    #[test]
    fn load_values_are_recognized() {
        assert!(["7%", "100%", "–"].iter().all(|t| is_load(t)));
        assert!(!["CPU", "GPU", "%", "12"].iter().any(|t| is_load(t)));
    }
}
