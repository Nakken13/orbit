//! What is drawn: contrast and size of texts, words of the states, movement.

use eframe::egui::epaint::Shape;
use eframe::egui::{Color32, Event, Key, PointerButton, Pos2, pos2};
use orbit::app::Start;
use orbit::app::status::Kind as Status;
use orbit::geometry::{Camera, Rect, bounds, point};
use orbit::model::{Group, Kind, Session};
use orbit::settings::Action;
use orbit::theme;

use super::Ui;

const SCENES: [(&str, Status); 6] = [
    ("error", Status::Error),
    ("permission", Status::Permission),
    ("question", Status::Question),
    ("limit", Status::Limited),
    ("done", Status::Finished),
    ("working", Status::Working),
];

struct Drawn {
    text: String,
    size: f32,
    contrast: f32,
}

impl Ui {
    /// One session in each state, two rows of three, all in view.
    fn states(&mut self) -> Vec<String> {
        let mut ids = Vec::new();
        for (i, (scene, _)) in SCENES.iter().enumerate() {
            let rect = Rect::new((i % 3) as f64 * 840.0, (i / 3) as f64 * 582.0, 816.0, 558.0);
            let mut s = Session::new(*scene, Kind::Claude, Some(self.dir.clone()), rect);
            s.env.insert("ORBIT_FIXTURE_SCENE".into(), (*scene).into());
            ids.push(self.app.add_session(s, Start::Fresh));
        }
        self.app.activate(None);
        self.app.select(vec![]);
        self.until("every session to report its state", |a| {
            a.doc.current().sessions.iter().zip(SCENES).all(|(s, (_, kind))| a.status(s).kind == kind)
        });
        self.app.fit_all();
        self.settle();
        ids
    }

    /// Texts in view, with the contrast against what is painted under them.
    fn drawn(&self) -> Vec<Drawn> {
        let mut under: Vec<(eframe::egui::Rect, Color32)> = Vec::new();
        let mut found = Vec::new();
        for (clip, s) in self.flat() {
            match s {
                Shape::Rect(r) => under.push((r.rect.intersect(clip), r.fill)),
                // Text of a disabled control is faded.
                Shape::Text(t) if t.opacity_factor == 1.0 => {
                    let at: Pos2 = s.visual_bounding_rect().center();
                    if !clip.contains(at) || t.galley.text().trim().is_empty() {
                        continue;
                    }
                    let surface = under
                        .iter()
                        .filter(|(r, _)| r.contains(at))
                        .fold(theme::CANVAS, |below, (_, fill)| below.blend(*fill));
                    for part in &t.galley.job.sections {
                        let color = match (t.override_text_color, part.format.color) {
                            (Some(c), _) => c,
                            (None, Color32::PLACEHOLDER) => t.fallback_color,
                            (None, c) => c,
                        };
                        found.push(Drawn {
                            text: t.galley.text().to_owned(),
                            size: part.format.font_id.size,
                            contrast: theme::contrast(surface.blend(color), surface),
                        });
                    }
                }
                _ => {}
            }
        }
        found
    }

    fn check_texts(&self, state: &str, contains: &str) {
        let drawn = self.drawn();
        assert!(drawn.iter().any(|d| d.text.contains(contains)), "{state}: {contains} is not shown");
        let bad: Vec<String> = drawn
            .iter()
            .filter(|d| d.contrast < 4.5 || d.size < theme::size::CAPTION.points())
            .map(|d| format!("{} ({:.1}:1, size {})", d.text, d.contrast, d.size))
            .collect();
        assert!(bad.is_empty(), "{state}: {}", bad.join("; "));
    }
}

#[test]
fn every_text_is_readable_where_it_is_drawn() {
    let mut ui = Ui::new();
    let ids = ui.states();
    ui.check_texts("cards", "permission");

    ui.app.trigger(Action::Queue);
    ui.settle();
    let row =
        ui.texts("limit").into_iter().min_by(|a, b| (a.x - 800.0).abs().total_cmp(&(b.x - 800.0).abs()));
    ui.app.hub().unwrap().acknowledge(&ids[0]);
    ui.frame(vec![Event::PointerMoved(row.unwrap())]);
    ui.settle();
    ui.check_texts("queue", "limit");
    ui.app.trigger(Action::Queue);

    ui.app.trigger(Action::Palette);
    ui.settle();
    ui.check_texts("palette", "New terminal");
    ui.key(Key::Escape, Default::default());

    let empty = pos2(30.0, 500.0);
    ui.button(empty, PointerButton::Secondary, true);
    ui.button(empty, PointerButton::Secondary, false);
    ui.settle();
    let item = ui.texts("Fit all")[0];
    ui.frame(vec![Event::PointerMoved(item)]);
    ui.settle();
    ui.check_texts("menu", "Arrange all");
    ui.key(Key::Escape, Default::default());

    ui.app.trigger(Action::Settings);
    ui.settle();
    ui.click_text("Shortcuts");
    ui.check_texts("settings", "Click a shortcut");
    ui.key(Key::Escape, Default::default());

    let w = ui.app.doc.current_mut();
    let mut group = Group::new("Services", bounds(w.sessions.iter().map(|s| s.rect)).unwrap());
    for s in &mut w.sessions {
        s.group = Some(group.id.clone());
    }
    group.accent = Some(2);
    w.groups.push(group);
    ui.app.fit_all();
    ui.settle();
    ui.check_texts("group", "6 terminals");
    ui.app.doc.current_mut().groups[0].collapsed = true;
    ui.app.fit_all();
    ui.settle();
    ui.check_texts("collapsed group", "Services");
}

#[test]
fn states_are_named_by_what_happened() {
    let mut ui = Ui::new();
    let ids = ui.states();
    ui.app.trigger(Action::Queue);
    ui.settle();
    let says = |ui: &Ui, what: &str| ui.drawn().iter().filter(|d| d.text.starts_with(what)).count();
    // On the card and in the queue.
    assert_eq!(says(&ui, "Error: Sign-in failed"), 2);
    assert_eq!(says(&ui, "Response ready"), 2);
    for old in ["blocked", "finished"] {
        let left: Vec<String> =
            ui.drawn().into_iter().map(|d| d.text).filter(|t| t.to_lowercase().contains(old)).collect();
        assert!(left.is_empty(), "{left:?}");
    }
    ui.app.trigger(Action::Queue);
    // A narrow card gives up the cause, then the time, but keeps the word.
    // Not focused: that would mark the response as seen.
    let mut narrow = |id: &str, width: f64, word: &str| {
        let session = ui.app.doc.current_mut().session_mut(id).unwrap();
        session.rect.w = width;
        let corner = point(session.rect.x - 100.0, session.rect.y - 100.0);
        ui.app.doc.current_mut().camera = Camera { origin: corner, zoom: 1.0 };
        ui.settle();
        ui.drawn().into_iter().map(|d| d.text).filter(|t| t.starts_with(word)).collect::<Vec<_>>()
    };
    let error = narrow(&ids[0], 270.0, "Error");
    assert!(error.len() == 1 && error[0].starts_with("Error  "), "{error:?}");
    assert_eq!(narrow(&ids[4], 260.0, "Response"), ["Response ready"]);
}

#[test]
fn reduced_motion_also_stops_menus_and_controls() {
    let mut ui = Ui::new();
    let times = |ui: &Ui| {
        let style = ui.ctx.global_style();
        (style.animation_time, style.scroll_animation.duration.max)
    };
    assert_eq!(times(&ui), (0.0, 0.0));
    ui.app.trigger(Action::Settings);
    ui.click_text("Reduce motion");
    assert!(times(&ui).0 == theme::motion::PANEL && times(&ui).1 > 0.0);
}

#[test]
fn borders_of_controls_cover_whole_pixels_at_every_scale() {
    let mut ui = Ui::new();
    for scale in [1.5, 1.25, 1.0] {
        ui.ctx.set_pixels_per_point(scale);
        ui.settle();
        let visuals = ui.ctx.global_style().visuals.clone();
        let w = &visuals.widgets;
        let controls = [&w.noninteractive, &w.inactive, &w.hovered, &w.active, &w.open].map(|v| v.bg_stroke);
        // The selection stroke is the frame of the field that has the keyboard.
        for stroke in controls.into_iter().chain([visuals.window_stroke, visuals.selection.stroke]) {
            let pixels = stroke.width * scale;
            assert!(pixels >= 1.0 && (pixels - pixels.round()).abs() < 1e-3, "{pixels} at {scale}");
        }
    }
}
