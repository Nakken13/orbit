//! Sessions on the canvas, at different distances and in different states.

use orbit::geometry::{Camera, point};
use orbit::settings::Action;

use super::{Demo, Does, SCENE, Scene, checkout, fit_then, four, grid, grouped, on_screen, one, ten};
use crate::stage::{Spot, Stage, Step};

const FIFTEEN: [Demo; 15] = [
    ("Checkout flow", "storefront", "feat/checkout", Does::Permission),
    ("Search index", "storefront", "main", Does::Work),
    ("Dev server", "storefront", "main", Does::Shell),
    ("Cart totals", "storefront", "fix/rounding", Does::Finish),
    ("Image loading", "storefront", "perf/images", Does::Work),
    ("Session expiry", "auth-service", "fix/expiry", Does::Finish),
    ("Token refresh", "auth-service", "fix/expiry", Does::Fail),
    ("Login limits", "auth-service", "feat/limits", Does::Question),
    ("Auth server", "auth-service", "main", Does::Shell),
    ("Audit trail", "auth-service", "feat/audit", Does::Work),
    ("Billing webhooks", "billing", "feat/webhooks", Does::Limit),
    ("Migration", "billing", "feat/invites", Does::Permission),
    ("Invoice layout", "billing", "main", Does::Wait),
    ("Tax rules", "billing", "feat/tax", Does::Work),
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
    Scene {
        name: "hover",
        build: four,
        show: |_| on_screen(Step::Point(Spot::Session(1, 0.5, 0.6))),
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
        name: "offscreen",
        build: ten,
        show: |_| vec![Step::run(|s| camera(s, 860.0, 560.0, 0.8))],
        ..SCENE
    },
    Scene {
        name: "overview",
        build: ten,
        show: |_| vec![Step::run(|s| camera(s, -2600.0, -1500.0, 0.17))],
        ..SCENE
    },
];

fn smallest(zoom: f64) -> Vec<Step> {
    vec![Step::run(move |s| {
        camera(s, -60.0, -120.0, zoom);
        s.activate(1);
    })]
}

fn camera(s: &mut Stage, x: f64, y: f64, zoom: f64) {
    s.app.doc.current_mut().camera = Camera { origin: point(x, y), zoom };
}
