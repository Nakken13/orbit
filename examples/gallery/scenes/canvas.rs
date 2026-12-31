//! Sessions on the canvas, at different distances and in different states.

use eframe::egui::Modifiers;
use orbit::app::status::Kind as Status;
use orbit::geometry::{Camera, Rect, point};
use orbit::model::Group;
use orbit::settings::Action;

use super::{Demo, Does, SCENE, Scene, TEN, checkout, fit_then, four, grid, grouped, on_screen, one, ten};
use crate::stage::{Spot, Stage, Step};

pub(super) const FIFTEEN: [Demo; 15] = [
    ("Checkout flow", "storefront", "feat/checkout", Does::Permission),
    ("Search index", "storefront", "main", Does::Work),
    ("Dev server", "storefront", "main", Does::Shell),
    ("Cart totals", "storefront", "fix/rounding", Does::Finish),
    ("Image loading", "storefront", "perf/images", Does::Edit),
    ("Session expiry", "auth-service", "fix/expiry", Does::Finish),
    ("Token refresh", "auth-service", "fix/expiry", Does::Fail),
    ("Login limits", "auth-service", "feat/limits", Does::Question),
    ("Auth server", "auth-service", "main", Does::Shell),
    ("Audit trail", "auth-service", "feat/audit", Does::Work),
    ("Billing webhooks", "billing", "feat/webhooks", Does::Limit),
    ("Migration", "billing", "feat/invites", Does::Permission),
    ("Invoice layout", "billing", "main", Does::Wait),
    ("Tax rules", "billing", "feat/tax", Does::Edit),
    ("Refunds", "billing", "fix/refunds", Does::Question),
];

const LONG: [Demo; 4] = [
    (
        "Replace the checkout address validation with the shared postal code service",
        "storefront-web-application-with-server-rendering",
        "feature/checkout-address-validation-shared-postal-codes",
        Does::Permission,
    ),
    ("Überprüfung der Rechnungsadressen für Geschäftskunden in Österreich", "billing", "main", Does::Work),
    ("NameWithoutAnySpaceThatCannotBeWrappedAnywhereInsideTheHeader", "auth-service", "main", Does::Question),
    ("UI", "docs", "chore/a-branch-name-that-is-much-longer-than-the-session-name", Does::Finish),
];

const LIGHT: [Demo; 2] =
    [("Light theme tool", "docs", "main", Does::Light), ("Dev server", "storefront", "main", Does::Shell)];

/// Alerting, selected, alerting, both, typed in, rang, ended with an error, ended without.
const SIGNS: [Demo; 8] = [
    ("Checkout flow", "storefront", "feat/checkout", Does::Permission),
    ("Type cleanup", "listing-api", "main", Does::Work),
    ("Migration", "billing", "feat/invites", Does::Permission),
    ("Token refresh", "auth-service", "fix/expiry", Does::Fail),
    ("Search index", "storefront", "main", Does::Work),
    ("Dev server", "storefront", "main", Does::Ring),
    ("Test run", "storefront", "main", Does::Exit),
    ("Build", "storefront", "main", Does::End),
];

/// Three states on smaller and smaller cards, then states that ask for nothing.
const CARDS: [Demo; 20] = [
    ("Token refresh", "auth-service", "main", Does::Fail),
    ("Token refresh", "auth-service", "main", Does::Fail),
    (LONG[0].0, "auth-service", "main", Does::Fail),
    ("Token refresh", "auth-service", "main", Does::Fail),
    ("Token refresh", "auth-service", "main", Does::Fail),
    ("Image loading", "storefront", "main", Does::Edit),
    ("Image loading", "storefront", "main", Does::Edit),
    ("Image loading", "storefront", "main", Does::Edit),
    ("Image loading", "storefront", "main", Does::Edit),
    ("Image loading", "storefront", "main", Does::Edit),
    ("Checkout flow", "storefront", "main", Does::Permission),
    ("Checkout flow", "storefront", "main", Does::Permission),
    ("Checkout flow", "storefront", "main", Does::Permission),
    ("Checkout flow", "storefront", "main", Does::Permission),
    ("Checkout flow", "storefront", "main", Does::Permission),
    ("Release notes", "docs", "main", Does::Finish),
    ("Test run", "storefront", "main", Does::Exit),
    ("Build", "storefront", "main", Does::End),
    ("Old review", "billing", "main", Does::Nothing),
    ("Formatter", "billing", "main", Does::Missing),
];

/// Every kind of action, then small cards.
const PREVIEWS: [Demo; 12] = [
    ("Checkout flow", "storefront", "feat/checkout", Does::Permission),
    ("Search index", "storefront", "main", Does::Work),
    ("Test run", "storefront", "main", Does::Exit),
    ("Cart totals", "storefront", "fix/rounding", Does::Finish),
    ("Dev server", "storefront", "main", Does::Shell),
    ("Token refresh", "auth-service", "fix/expiry", Does::Fail),
    ("Old review", "billing", "main", Does::Nothing),
    ("Formatter", "billing", "main", Does::Missing),
    ("Login limits", "auth-service", "feat/limits", Does::Question),
    ("Old review", "billing", "main", Does::Nothing),
    ("Formatter", "billing", "main", Does::Missing),
    ("Migration", "billing", "feat/invites", Does::Permission),
];

/// The same header with less and less room, from top to bottom and then in the second column.
const WIDTHS: [(Demo, f64); 10] = [
    (("Checkout flow", "storefront", "feat/checkout", Does::Permission), 640.0),
    (("Token refresh", "auth-service", "fix/expiry", Does::Fail), 460.0),
    (("Search index", "storefront", "main", Does::Work), 380.0),
    (("Cache strategy", "listing-api", "perf/cache", Does::Question), 300.0),
    (("Checkout flow", "storefront", "feat/checkout", Does::Permission), 200.0),
    ((LONG[0].0, LONG[0].1, LONG[0].2, Does::Permission), 640.0),
    ((LONG[1].0, "billing", "main", Does::Work), 460.0),
    (("Dev server", "storefront", "main", Does::Ring), 380.0),
    (("Test run", "storefront", "main", Does::Exit), 300.0),
    ((LONG[2].0, "auth-service", "main", Does::Question), 200.0),
];

pub const SCENES: &[Scene] = &[
    Scene { name: "one", build: one, show: |_| vec![Step::run(|s| s.focus(0))], ..SCENE },
    Scene { name: "four", build: four, ..SCENE },
    Scene { name: "ten", build: ten, ..SCENE },
    Scene { name: "fifteen", build: |s| grid(s, &FIFTEEN, 5), ..SCENE },
    Scene {
        name: "long-names",
        build: |s| {
            grid(s, &LONG, 2);
            s.app.doc.current_mut().name = "Customer accounts and billing for the European region".into();
        },
        ..SCENE
    },
    Scene { name: "light", build: |s| grid(s, &LIGHT, 2), ..SCENE },
    Scene { name: "grouped", build: grouped, ..SCENE },
    Scene {
        name: "collapsed",
        build: |s| {
            grouped(s);
            s.app.doc.current_mut().groups[1].collapsed = true;
        },
        ..SCENE
    },
    Scene {
        // Collapsed groups keep their size on the screen, over what is beside them.
        name: "collapsed-far",
        build: |s| {
            grouped(s);
            s.app.doc.current_mut().groups[1..].iter_mut().for_each(|g| g.collapsed = true);
        },
        show: |_| vec![Step::run(|s| camera(s, -1500.0, -1500.0, 0.14))],
        ..SCENE
    },
    Scene { name: "empty-groups", build: reserved, ..SCENE },
    Scene {
        name: "group-join",
        build: reserved,
        show: |_| on_screen(Step::Drag(Spot::Session(1, 0.4, 0.2), 420.0, 60.0)),
        undo: || vec![Step::Release, Step::run(|s| s.app.trigger(Action::Undo))],
        ..SCENE
    },
    Scene {
        name: "group-leave",
        build: grouped,
        show: |_| on_screen(Step::Drag(Spot::Session(2, 0.4, 0.2), 60.0, 190.0)),
        undo: || vec![Step::Release, Step::run(|s| s.app.trigger(Action::Undo))],
        ..SCENE
    },
    Scene { name: "failed", build: |s| checkout(s, Does::Missing), ..SCENE },
    Scene { name: "exited", build: |s| checkout(s, Does::Exit), ..SCENE },
    Scene {
        name: "interactive",
        build: four,
        show: |_| {
            vec![Step::run(|s| {
                camera(s, 560.0, 280.0, 1.0);
                s.activate(1);
            })]
        },
        ..SCENE
    },
    Scene { name: "focus", build: four, show: |_| vec![Step::run(|s| s.focus(3))], ..SCENE },
    Scene {
        // The camera went no further than the second terminal needs, and the keyboard went with it.
        name: "neighbour",
        build: four,
        show: |_| {
            let mut steps = vec![Step::run(|s| s.focus(0)), Step::Still];
            steps.extend([Step::run(|s| s.app.trigger(Action::GoRight)), Step::Still]);
            steps
        },
        ..SCENE
    },
    Scene {
        name: "neighbours-added",
        build: four,
        show: |_| {
            vec![Step::run(|s| {
                s.app.fit_all();
                s.app.select(s.ids[..1].to_vec());
                [Action::AddRight, Action::AddDown].into_iter().for_each(|a| s.app.trigger(a));
            })]
        },
        ..SCENE
    },
    Scene {
        // Both buttons of the history are in use.
        name: "back",
        build: four,
        show: |_| {
            let mut steps =
                vec![Step::run(|s| s.focus(0)), Step::Still, Step::run(|s| s.focus(3)), Step::Still];
            steps.push(Step::run(|s| s.app.trigger(Action::Back)));
            steps
        },
        ..SCENE
    },
    Scene { name: "permission", build: four, show: |_| vec![Step::run(|s| s.focus(0))], ..SCENE },
    Scene {
        name: "preview",
        build: four,
        // At this zoom text is too small to read at every scale.
        show: |_| vec![Step::run(|s| camera(s, -60.0, -120.0, 0.38))],
        ..SCENE
    },
    Scene { name: "previews", build: previews, show: |_| pointed(0), shows: "Answer", ..SCENE },
    Scene { name: "previews-ended", build: previews, show: |_| pointed(2), shows: "Restart", ..SCENE },
    Scene { name: "previews-small", build: previews, show: |_| pointed(11), shows: "Answer", ..SCENE },
    // The smallest text one can type in, on a screen at 100% and at 150%.
    Scene { name: "readable", build: four, show: |_| smallest(0.65), ..SCENE },
    Scene { name: "readable-dense", build: four, show: |_| smallest(0.44), ..SCENE },
    Scene {
        name: "selected",
        build: four,
        show: |_| {
            vec![Step::run(|s| {
                s.app.fit_all();
                s.app.select(s.ids[..2].to_vec());
            })]
        },
        ..SCENE
    },
    Scene { name: "signs", build: signs, show: |_| typed_in(4, &[4, 1, 3]), ..SCENE },
    // The terminal that has the keyboard is selected and alerts too.
    Scene { name: "signs-together", build: signs, show: |_| typed_in(0, &[1, 3]), ..SCENE },
    Scene {
        name: "headers",
        build: |s| {
            grid(s, &WIDTHS.map(|(demo, _)| demo), 1);
            place(s, |i| Rect::new((i / 5) as f64 * 664.0, (i % 5) as f64 * 130.0, WIDTHS[i].1, 106.0));
        },
        show: |_| {
            vec![Step::run(|s| {
                camera(s, -20.0, -64.0, 1.0);
                s.activate(0);
            })]
        },
        ..SCENE
    },
    Scene {
        name: "rename",
        build: four,
        show: |_| {
            vec![
                Step::run(|s| camera(s, 780.0, -80.0, 1.0)),
                Step::Still,
                Step::Twice(Spot::Text("Search index")),
                Step::Type("Search in products"),
            ]
        },
        shows: "Search in products",
        focused: true,
        ..SCENE
    },
    Scene {
        name: "hover",
        build: four,
        show: |_| on_screen(Step::Point(Spot::Session(1, 0.5, 0.6))),
        ..SCENE
    },
    Scene {
        // The first terminal keeps the keyboard while the pointer is on another card.
        name: "peek",
        build: ten,
        show: |_| {
            let first = Step::run(|s| {
                camera(s, -60.0, -160.0, 0.45);
                s.activate(0);
            });
            peek(vec![first, Step::Still], Spot::Session(1, 0.5, 0.6))
        },
        undo: released,
        focused: true,
        ..SCENE
    },
    Scene {
        name: "peek-queue",
        build: ten,
        show: |_| peek(fit_then(Action::Queue), Spot::Text("Token refresh")),
        undo: || released().into_iter().chain([Step::run(|s| s.app.trigger(Action::Queue))]).collect(),
        focused: true,
        ..SCENE
    },
    Scene {
        name: "peek-stopped",
        build: |s| grid(s, &CARDS, 5),
        show: |_| peek(fit_then(Action::FitAll), Spot::Session(18, 0.5, 0.6)),
        undo: released,
        focused: true,
        ..SCENE
    },
    Scene {
        name: "queue",
        build: ten,
        show: |_| fit_then(Action::Queue),
        undo: || vec![Step::run(|s| s.app.trigger(Action::Queue))],
        shows: "Response ready",
        ..SCENE
    },
    Scene {
        name: "filter",
        build: ten,
        show: |_| on_screen(Step::run(|s| s.app.filter = Some(Status::Permission))),
        undo: || vec![Step::run(|s| s.app.filter = None)],
        ..SCENE
    },
    Scene {
        // More than anyone runs, beside a name of 40 characters.
        name: "crowded-bars",
        build: |s| {
            four(s);
            s.app.doc.current_mut().name = "Customer accounts for the rest of Europe".into();
            s.app.test_counts = Some(99_999);
        },
        show: |_| {
            vec![Step::run(|s| {
                s.app.fit_all();
                s.app.select(s.ids[..2].to_vec());
            })]
        },
        ..SCENE
    },
    Scene {
        name: "bare-corner",
        build: |s| {
            four(s);
            s.app.settings.show_minimap = false;
            s.app.settings.blocks.load.show_load = false;
        },
        ..SCENE
    },
    Scene {
        name: "offscreen",
        build: ten,
        show: |_| vec![Step::run(|s| camera(s, 860.0, 560.0, 0.8))],
        ..SCENE
    },
    Scene {
        name: "grouped-arranged",
        build: grouped,
        show: |_| fit_then(Action::Arrange),
        undo: || vec![Step::run(|s| s.app.trigger(Action::Undo))],
        ..SCENE
    },
    Scene {
        // The third terminal is dragged until its gap is that of the two others.
        name: "guides",
        build: |s| {
            grid(s, &TEN[..3], 3);
            place(s, |i| Rect::new([0.0, 900.0, 1900.0][i], [0.0, 0.0, 60.0][i], 816.0, 558.0));
            s.app.settings.snapping = true;
        },
        show: |_| {
            let first = Step::run(|s| camera(s, -60.0, -500.0, 0.3));
            vec![first, Step::Still, Step::Drag(Spot::Session(2, 0.4, 0.03), -29.0, 0.0)]
        },
        undo: || vec![Step::Release, Step::run(|s| s.app.trigger(Action::Undo))],
        ..SCENE
    },
    Scene {
        name: "moved-away",
        build: ten,
        show: |_| {
            vec![Step::run(|s| {
                camera(s, 780.0, 500.0, 0.8);
                s.app.select(s.ids[..6].to_vec());
                s.app.trigger(Action::Arrange);
            })]
        },
        undo: || vec![Step::run(|s| s.app.trigger(Action::Undo))],
        ..SCENE
    },
    Scene {
        name: "overview",
        build: ten,
        show: |_| vec![Step::run(|s| camera(s, -2600.0, -1500.0, 0.17))],
        ..SCENE
    },
    Scene { name: "cards", build: cards, show: |_| seen(15), focused: true, ..SCENE },
];

fn peek(mut before: Vec<Step>, at: Spot) -> Vec<Step> {
    before.extend([Step::Hold(Modifiers::CTRL | Modifiers::SHIFT), Step::Point(at)]);
    before
}

fn released() -> Vec<Step> {
    vec![Step::Hold(Modifiers::NONE)]
}

fn smallest(zoom: f64) -> Vec<Step> {
    vec![Step::run(move |s| {
        camera(s, -60.0, -120.0, zoom);
        s.activate(1);
    })]
}

/// Four terminals beside two places without any, one of them without a background.
fn reserved(s: &mut Stage) {
    four(s);
    let groups = &mut s.app.doc.current_mut().groups;
    groups.push(Group { accent: Some(1), ..Group::empty("Review", Rect::new(1760.0, 0.0, 1000.0, 1140.0)) });
    groups.push(Group { clear: true, ..Group::empty("Later", Rect::new(2790.0, 0.0, 700.0, 1140.0)) });
}

fn place(s: &mut Stage, at: impl Fn(usize) -> Rect) {
    for (i, id) in s.ids.clone().iter().enumerate() {
        s.app.doc.current_mut().session_mut(id).unwrap().rect = at(i);
    }
}

/// Here cards are previews at every scale of the gallery.
const PREVIEWS_ZOOM: f64 = 0.4;

fn previews(s: &mut Stage) {
    grid(s, &PREVIEWS, 4);
    place(s, |i| {
        let (row, col) = (i / 4, (i % 4) as f64);
        let (y, w, h) = [(0.0, 290.0, 200.0), (212.0, 290.0, 150.0), (374.0, 172.0, 84.0)][row];
        let at = |v: f64| v / PREVIEWS_ZOOM;
        Rect::new(at(col * (w + 12.0)), at(y), at(w), at(h))
    });
}

/// One preview has the pointer.
fn pointed(one: usize) -> Vec<Step> {
    let far = |s: &mut Stage| camera(s, -60.0, -260.0, PREVIEWS_ZOOM);
    vec![Step::run(far), Step::Still, Step::Point(Spot::Session(one, 0.3, 0.6))]
}

const CARDS_ZOOM: f64 = 0.25;

fn cards(s: &mut Stage) {
    grid(s, &CARDS, 5);
    place(s, |i| {
        let sizes = [(220.0, 150.0), (180.0, 118.0), (139.0, 95.0), (139.0, 60.0), (100.0, 36.0)];
        let (row, col) = (i / 5, i % 5);
        let (x, (w, h)) = match row {
            3 => (col as f64 * 232.0, sizes[0]),
            _ => (sizes[..col].iter().map(|s| s.0 + 12.0).sum(), sizes[col]),
        };
        let at = |v: f64| v / CARDS_ZOOM;
        Rect::new(at(x), at(row as f64 * 162.0), at(w), at(h))
    });
}

/// Looks at a response, which leaves its session idle, then at everything from afar.
fn seen(one: usize) -> Vec<Step> {
    let back = move |s: &mut Stage| {
        s.does[one] = Does::Seen;
        s.app.activate(None);
        camera(s, -100.0, -260.0, CARDS_ZOOM);
    };
    vec![Step::run(move |s| s.focus(one)), Step::Still, Step::Rest(500), Step::run(back)]
}

fn signs(s: &mut Stage) {
    grid(s, &SIGNS, 3);
    place(s, |i| Rect::new((i % 3) as f64 * 440.0, (i / 3) as f64 * 200.0, 416.0, 176.0));
}

/// One terminal has the keyboard, which selects it, and Ctrl+click changes what is selected.
fn typed_in(one: usize, clicked: &[usize]) -> Vec<Step> {
    let first = move |s: &mut Stage| {
        camera(s, -30.0, -80.0, 1.0);
        s.activate(one);
    };
    let clicks = clicked.iter().map(|&i| Step::Toggle(Spot::Session(i, 0.5, 0.1)));
    [Step::run(first), Step::Still].into_iter().chain(clicks).collect()
}

fn camera(s: &mut Stage, x: f64, y: f64, zoom: f64) {
    s.app.doc.current_mut().camera = Camera { origin: point(x, y), zoom };
}
