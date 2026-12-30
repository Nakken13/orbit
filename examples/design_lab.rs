//! Throwaway design lab for `e02-shell-prototypes`: static mock data, no terminal, no process, no saved data.
//!
//! `design_lab all <out dir>` renders every image, `design_lab <scene> <out dir>` one scene at all sizes, and
//! `design_lab contrast` prints the measured pairs. Delete it once the product has the chosen design.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind,
    Vec2, pos2, vec2,
};
use orbit::app::native_options;
use orbit::icons::{self, Icon};
use orbit::theme::{self, alpha};

/// Label, physical width and height, scale. The last one is 853x480 logical, below the stated minimum.
const SIZES: [(&str, f32, f32, f32); 3] =
    [("1366", 1366.0, 768.0, 1.0), ("1920", 1920.0, 1080.0, 1.0), ("150", 1280.0, 720.0, 1.5)];

const SCENES: [&str; 16] = [
    "shell-a",
    "shell-b",
    "shell-c",
    "shell-a-active",
    "shell-b-active",
    "shell-b-several",
    "shell-c-active",
    "shell-c-top",
    "shell-c-moving",
    "shell-c-selection",
    "density-compact",
    "density-regular",
    "density-roomy",
    "headers",
    "focus",
    "alerts",
];

const OWNER: Color32 = Color32::WHITE;
/// Permission until 2.0, almost the color of Error.
const BEFORE: Color32 = Color32::from_rgb(0xf8, 0x71, 0x71);
const PINK: Color32 = Color32::from_rgb(0xf6, 0xa5, 0xd8);
const ORANGE: Color32 = Color32::from_rgb(0xff, 0x8a, 0x3d);
const MARGIN: f32 = 12.0;
const BAR: f32 = 36.0;
/// Room of the Typing tag, with the space before it.
const TAG: f32 = 56.0;

// ---- Mock data ------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    Error,
    Permission,
    Waiting,
    Limited,
    Response,
    Working,
    Ready,
    Running,
}
use State::*;

impl State {
    fn word(self) -> &'static str {
        match self {
            Error => "Error: sign-in",
            Permission => "Permission",
            Waiting => "Waiting for you",
            Limited => "Rate limited",
            Response => "Response ready",
            Working => "Working",
            Ready => "Ready",
            Running => "Running",
        }
    }
    fn count_word(self) -> &'static str {
        match self {
            Error => "error",
            Permission => "permission",
            Waiting => "waiting",
            Limited => "limited",
            Response => "response",
            _ => "working",
        }
    }
    fn icon(self) -> Icon {
        match self {
            Error => Icon::Alert,
            Permission => Icon::Lock,
            Waiting => Icon::Question,
            Limited => Icon::Clock,
            Response => Icon::Check,
            Working => Icon::Working,
            Ready | Running => Icon::Idle,
        }
    }
    fn strong(self) -> bool {
        matches!(self, Error | Permission | Waiting)
    }
    fn medium(self) -> bool {
        matches!(self, Limited | Response)
    }
}

struct Mock {
    name: &'static str,
    project: &'static str,
    branch: &'static str,
    state: State,
    time: &'static str,
    /// Invented: no event gives it before `e06-activity-events`.
    activity: &'static str,
}

const fn m(
    name: &'static str,
    project: &'static str,
    branch: &'static str,
    state: State,
    time: &'static str,
    activity: &'static str,
) -> Mock {
    Mock { name, project, branch, state, time, activity }
}

const SESSIONS: [Mock; 15] = [
    m("Checkout flow", "storefront", "feat/checkout", Permission, "2m", "Wants to run a command"),
    m("Search index", "storefront", "main", Working, "38s", "Editing 3 files"),
    m("Dev server", "storefront", "main", Running, "3h", ""),
    m("Session expiry", "auth-service", "fix/expiry", Response, "4m", "Last step: ran tests"),
    m("Cache strategy", "listing-api", "perf/cache", Waiting, "7m", "Asked a question"),
    m("Type cleanup", "listing-api", "main", Working, "6m", "Running tests"),
    m("Release notes", "docs", "main", Ready, "2h", ""),
    m("Migration", "billing", "feat/invites", Permission, "12s", "Wants to run a command"),
    m("Billing webhooks", "billing", "feat/webhooks", Limited, "21m", "Resets at 15:00"),
    m("Token refresh", "auth-service", "fix/token", Error, "9m", ""),
    m("Image pipeline", "media", "main", Working, "1m", "Reading files"),
    m("Accessibility pass on the account pages", "storefront", "feat/a11y", Working, "14m", "Editing 1 file"),
    m("API tests", "listing-api", "main", Running, "26m", ""),
    m("Email templates", "notifications", "main", Response, "1h", "Last step: edited files"),
    m("Onboarding copy", "docs", "feat/onboarding", Ready, "5h", ""),
];

type Line = &'static [(&'static str, u8)];

/// Fictional screens. Color: 0 text, 1 dim, 2 green, 3 blue, 4 yellow.
fn screen(s: &Mock) -> &'static [Line] {
    match s.state {
        Permission => &[
            &[("❯ add the invitations table", 1)],
            &[],
            &[("● ", 2), ("I'll run the migration against the local test database.", 0)],
            &[],
            &[(RULE, 1)],
            &[(" Bash command", 3)],
            &[],
            &[("   npm run db:migrate -- --env test", 0)],
            &[("   Apply pending schema migrations", 1)],
            &[],
            &[(" Do you want to proceed?", 0)],
            &[(" ❯ 1. Yes", 3)],
            &[("   2. Yes, and don't ask again for npm run db:migrate", 0)],
            &[("   3. No, and tell Claude what to do differently", 0)],
            &[],
            &[(" Esc to cancel", 1)],
        ],
        Waiting => &[
            &[("❯ speed up the listing page", 1)],
            &[],
            &[("● ", 2), ("Two approaches fit here.", 0)],
            &[],
            &[(RULE, 1)],
            &[(" Which cache strategy should I use?", 0)],
            &[],
            &[(" ❯ 1. Stale-while-revalidate", 3)],
            &[("     Fast reads, brief staleness", 1)],
            &[("   2. Write-through", 0)],
            &[("     Always fresh, slower writes", 1)],
            &[],
            &[(" Enter to select · Esc to cancel", 1)],
        ],
        Running => &[
            &[("PS ", 1), ("C:\\demo\\storefront", 3), ("> npm run dev", 0)],
            &[],
            &[("  ➜", 2), ("  Local:   ", 0), ("http://localhost:5173/", 3)],
            &[("  ➜", 2), ("  ready in 412 ms", 0)],
            &[],
            &[("10:42:07 ", 1), ("[vite] hmr update /src/Cart.tsx", 0)],
            &[("10:42:31 ", 1), ("[vite] hmr update /src/Cart.tsx", 0)],
        ],
        Response => &[
            &[("❯ fix the session expiry bug", 1)],
            &[],
            &[("● ", 2), ("Update(src/auth/session.ts)", 0)],
            &[("  ⎿  Added 14 lines, removed 6 lines", 0)],
            &[],
            &[("● ", 2), ("Bash(npm test)", 0)],
            &[("  ⎿  ✓", 2), (" 128 tests passed", 0)],
            &[],
            &[("● ", 2), ("Sessions now expire exactly at the boundary.", 0)],
            &[],
            &[(RULE, 1)],
            &[("❯ ", 0)],
            &[(RULE, 1)],
        ],
        _ => &[
            &[("❯ refactor the search indexer", 1)],
            &[],
            &[("● ", 2), ("Read(src/search/index.ts)", 0)],
            &[("  ⎿  Read 212 lines", 0)],
            &[],
            &[("● ", 2), ("Search(pattern: \"tokenize\")", 0)],
            &[("  ⎿  Found 7 files", 0)],
            &[],
            &[("● ", 2), ("The tokenizer is shared by three call sites.", 0)],
            &[],
            &[("✻ Refactoring… ", 4), ("(38s · esc to interrupt)", 1)],
            &[],
            &[(RULE, 1)],
            &[("❯ ", 0)],
            &[(RULE, 1)],
        ],
    }
}
const RULE: &str = "────────────────────────────────────────────────────────────────────────";

// ---- Options under test ---------------------------------------------------------------------------

/// Sizes in screen pixels, whatever the zoom.
#[derive(Clone, Copy)]
struct Density {
    name: &'static str,
    header: f32,
    side: f32,
    title: f32,
    rest: f32,
    icon: f32,
    pad: f32,
    gap: f32,
    card: [f32; 3],
    lines: [f32; 3],
}

const COMPACT: Density = Density {
    name: "Compact",
    header: 28.0,
    side: 8.0,
    title: 12.0,
    rest: 11.0,
    icon: 12.0,
    pad: 8.0,
    gap: 2.0,
    card: [12.0, 11.0, 11.0],
    lines: [16.0, 14.0, 14.0],
};
const REGULAR: Density = Density {
    name: "Regular",
    header: 34.0,
    side: 10.0,
    title: 13.0,
    rest: 12.0,
    icon: 14.0,
    pad: 10.0,
    gap: 4.0,
    card: [13.0, 12.0, 11.0],
    lines: [18.0, 16.0, 15.0],
};
const ROOMY: Density = Density {
    name: "Roomy",
    header: 40.0,
    side: 12.0,
    title: 14.0,
    rest: 12.0,
    icon: 16.0,
    pad: 12.0,
    gap: 6.0,
    card: [16.0, 13.0, 12.0],
    lines: [22.0, 18.0, 16.0],
};

#[derive(Clone, Copy, PartialEq)]
enum Sign {
    RailCorners,
    Rings,
    Tab,
}

#[derive(Clone, Copy, PartialEq)]
enum Alarm {
    Today,
    Shape,
    Pink,
    Orange,
}

#[derive(Clone, Copy)]
struct Look {
    density: Density,
    sign: Sign,
    alarm: Alarm,
}

impl Look {
    /// Error, Permission and Limited also have a shape of their own.
    fn marked(&self) -> bool {
        self.alarm != Alarm::Today
    }
    fn color(&self, s: State) -> Color32 {
        match s {
            Error => theme::ERROR,
            Permission => match self.alarm {
                Alarm::Today | Alarm::Shape => BEFORE,
                Alarm::Pink => PINK,
                Alarm::Orange => ORANGE,
            },
            Waiting => theme::WAITING,
            Limited => theme::LIMITED,
            Response => theme::FINISHED,
            Working => theme::WORKING,
            Ready | Running => theme::SECONDARY,
        }
    }
}

const PROPOSED: Look = Look { density: REGULAR, sign: Sign::RailCorners, alarm: Alarm::Pink };

#[derive(Clone, Copy, Default)]
struct Mark {
    selected: bool,
    owner: bool,
    hover: bool,
    /// Less than 12 px to the next card: the corners go inside.
    tight: bool,
}

// ---- Drawing helpers ------------------------------------------------------------------------------

fn text(p: &Painter, x: f32, y: f32, s: &str, font: FontId, color: Color32, width: f32) -> f32 {
    if width < 8.0 || s.is_empty() {
        return 0.0;
    }
    let mut job = LayoutJob::simple_singleline(s.to_owned(), font, color);
    job.wrap = TextWrapping::truncate_at_width(width);
    let g = p.layout_job(job);
    let size = g.size();
    p.galley(pos2(x, y - size.y / 2.0), g, color);
    size.x
}

fn ui_font(size: f32) -> FontId {
    FontId::proportional(size)
}

fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(theme::SEMIBOLD.into()))
}

fn measure(p: &Painter, s: &str, font: FontId) -> f32 {
    p.layout_no_wrap(s.to_owned(), font, Color32::WHITE).size().x
}

fn icon(p: &Painter, i: Icon, x: f32, y: f32, size: f32, color: Color32) {
    icons::draw(p, i, Rect::from_center_size(pos2(x, y), Vec2::splat(size)), color);
}

fn grid(p: &Painter, area: Rect) {
    let step = 24.0;
    let mut y = area.top() + step / 2.0;
    while y < area.bottom() {
        let mut x = area.left() + step / 2.0;
        while x < area.right() {
            p.rect_filled(Rect::from_center_size(pos2(x, y), Vec2::splat(1.0)), 0.0, theme::DOTS);
            x += step;
        }
        y += step;
    }
}

enum Item {
    Icon(Icon),
    Label(Option<Icon>, Color32, String),
    Text(String, Color32),
    Sep,
}

fn label(i: Icon, s: &str) -> Item {
    Item::Label(Some(i), theme::TEXT, s.to_owned())
}

fn width_of(p: &Painter, i: &Item) -> f32 {
    match i {
        Item::Icon(_) => 28.0,
        Item::Label(icon, _, s) => {
            measure(p, s, ui_font(13.0)) + 16.0 + if icon.is_some() { 22.0 } else { 0.0 }
        }
        Item::Text(s, _) => measure(p, s, ui_font(12.0)) + 12.0,
        Item::Sep => 9.0,
    }
}

fn plate(p: &Painter, r: Rect) {
    p.rect_filled(r, 6.0, theme::SURFACE);
    p.rect_stroke(r, 6.0, Stroke::new(1.0, theme::BORDER), StrokeKind::Inside);
}

fn row(p: &Painter, left: f32, y: f32, items: &[Item]) {
    let mut x = left;
    for i in items {
        let w = width_of(p, i);
        match i {
            Item::Icon(ic) => icon(p, *ic, x + 14.0, y, 16.0, theme::SECONDARY),
            Item::Label(ic, color, s) => {
                let mut at = x + 8.0;
                if let Some(ic) = ic {
                    icon(p, *ic, at + 8.0, y, 16.0, *color);
                    at += 22.0;
                }
                text(p, at, y, s, ui_font(13.0), theme::TEXT, 1000.0);
            }
            Item::Text(s, color) => {
                text(p, x + 6.0, y, s, ui_font(12.0), *color, 1000.0);
            }
            Item::Sep => {
                p.vline(x + 4.5, y - 8.0..=y + 8.0, Stroke::new(1.0, theme::BORDER_HOVER));
            }
        }
        x += w;
    }
}

/// Paints one bar whose `align` corner sits at `at`.
fn bar(p: &Painter, align: Align2, at: Pos2, items: &[Item]) -> Rect {
    let w = items.iter().map(|i| width_of(p, i)).sum::<f32>() + 8.0;
    let r = align.anchor_size(pos2(at.x.round(), at.y.round()), vec2(w.ceil(), BAR));
    let r = Rect::from_min_size(pos2(r.left().round(), r.top().round()), r.size());
    plate(p, r);
    row(p, r.left() + 4.0, r.center().y, items);
    r
}

/// How a kind of vision changes a color.
type Tint = fn(Color32) -> Color32;

/// One session in the minimap. Shape and color both carry the state.
fn block(p: &Painter, r: Rect, s: State, look: &Look, tint: Tint) {
    let color = tint(look.color(s));
    let room = r.width() >= 8.0 && r.height() >= 6.0;
    let quiet = !s.strong() && !s.medium();
    let shaped = look.marked() && room;
    if s == Limited && shaped {
        p.rect_stroke(r, 1.5, Stroke::new(2.0, color), StrokeKind::Inside);
        return;
    }
    let fill = match s {
        Ready | Running => theme::BORDER_HOVER,
        _ if quiet => alpha(color, 0.45),
        _ => color,
    };
    p.rect_filled(r, 1.5, fill);
    if shaped && s == Error {
        p.with_clip_rect(r).line_segment([r.left_bottom(), r.right_top()], Stroke::new(2.5, theme::CANVAS));
    }
    if shaped && s == Permission {
        p.rect_filled(Rect::from_center_size(r.center(), Vec2::splat(4.0)), 0.0, theme::CANVAS);
    }
}

// ---- Cards ----------------------------------------------------------------------------------------

fn typing_tag(p: &Painter, x: f32, y: f32) -> f32 {
    let font = semibold(11.0);
    let w = measure(p, "Typing", font.clone()) + 12.0;
    p.rect_filled(Rect::from_min_size(pos2(x, y - 9.0), vec2(w, 18.0)), 4.0, OWNER);
    text(p, x + 6.0, y, "Typing", font, theme::CANVAS, w);
    w
}

fn header(p: &Painter, r: Rect, s: &Mock, look: &Look, mark: Mark) {
    let d = &look.density;
    let bar = Rect::from_min_size(r.min, vec2(r.width(), d.header));
    let corners = CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 };
    p.rect_filled(bar, corners, if mark.owner { theme::RAISED } else { theme::HEADER });
    p.hline(bar.x_range(), bar.bottom(), Stroke::new(1.0, theme::BORDER));
    let p = &p.with_clip_rect(bar.intersect(p.clip_rect()));
    let y = bar.center().y;
    let (small, strong) = (ui_font(d.rest), semibold(d.title));
    let color = look.color(s.state);
    let mut right = bar.right() - d.side;
    if mark.hover {
        for i in [Icon::Close, Icon::More] {
            icon(p, i, right - d.icon / 2.0, y, d.icon, theme::SECONDARY);
            right -= d.icon + 10.0;
        }
    }
    let mut x = bar.left() + d.side + if mark.owner { 4.0 } else { 0.0 };
    let kind = if s.state == Running { Icon::Shell } else { Icon::Claude };
    icon(p, kind, x + d.icon / 2.0, y, d.icon, theme::SECONDARY);
    x += d.icon + 7.0;
    // The state sign and up to 120 px of the name always have their room. The rest is taken in this order,
    // and the first field without room ends the list: a narrower card never shows a field a wider one lacks.
    let wanted = measure(p, s.name, strong.clone()).min(120.0) + 1.0;
    let mut spare = right - x - wanted - d.icon - 12.0;
    let mut fits = |width: f32| {
        spare -= width;
        spare >= 0.0
    };
    let word = measure(p, s.state.word(), small.clone()) + 5.0;
    let time = measure(p, s.time, small.clone()) + 6.0;
    let word_shown = fits(word);
    let tagged = mark.owner && look.sign != Sign::Tab;
    let tag_shown = tagged && fits(TAG);
    let time_shown = !mark.hover && fits(time);
    if time_shown {
        text(p, right - time + 6.0, y, s.time, small.clone(), theme::SECONDARY, 100.0);
        right -= time;
    }
    if word_shown {
        text(p, right - word + 5.0, y, s.state.word(), small.clone(), color, 300.0);
        right -= word;
    }
    icon(p, s.state.icon(), right - d.icon / 2.0, y, d.icon, color);
    right -= d.icon + 12.0;
    let tag = if tag_shown { TAG } else { 0.0 };
    x += text(p, x, y, s.name, strong, theme::TEXT, right - x - tag) + 8.0;
    if tag_shown {
        x += typing_tag(p, x, y) + 8.0;
    }
    // Project only if it fits whole; a branch may be cut, but not to a few letters.
    let project = measure(p, s.project, small.clone());
    if (time_shown || mark.hover) && tag_shown == tagged && right - x >= project {
        let full = right - x >= project + 56.0;
        let detail = if full { format!("{} · {}", s.project, s.branch) } else { s.project.to_owned() };
        text(p, x, y, &detail, small, theme::SECONDARY, right - x + 1.0);
    }
}

fn overview(p: &Painter, r: Rect, s: &Mock, look: &Look, mark: Mark) {
    let d = &look.density;
    let color = look.color(s.state);
    if s.state.strong() {
        p.rect_filled(r, 6.0, alpha(color, 0.14));
    }
    let p = &p.with_clip_rect(r.intersect(p.clip_rect()));
    let mut inner = r.shrink(d.pad);
    if mark.owner && look.sign == Sign::RailCorners {
        inner.min.x += 4.0;
    }
    let full = inner.width();
    // Name and state always stay; then project, activity and branch while there is room.
    let extra = [s.project, s.activity, s.branch];
    let mut used = d.lines[0] + d.gap + d.lines[1];
    let mut y = inner.top() + d.lines[0] / 2.0;
    let tagged = mark.owner && look.sign != Sign::Tab && full >= TAG + 90.0;
    let corner = if s.state == Error && look.marked() { 14.0 } else { 0.0 };
    let name = full - corner - if tagged { TAG } else { 0.0 };
    let w = text(p, inner.left(), y, s.name, semibold(d.card[0]), theme::TEXT, name);
    if tagged {
        typing_tag(p, inner.left() + w + 8.0, y);
    }
    y += d.lines[0] / 2.0 + d.gap + d.lines[1] / 2.0;
    icon(p, s.state.icon(), inner.left() + d.card[1] / 2.0, y, d.card[1] + 1.0, color);
    let x = inner.left() + d.card[1] + 6.0;
    let w = text(p, x, y, s.state.word(), ui_font(d.card[1]), color, inner.right() - x);
    let time = measure(p, s.time, ui_font(d.card[1]));
    if x + w + 8.0 + time <= inner.right() {
        text(p, x + w + 8.0, y, s.time, ui_font(d.card[1]), theme::SECONDARY, time + 1.0);
    }
    y += d.lines[1] / 2.0;
    for t in extra.into_iter().filter(|t| !t.is_empty()) {
        used += d.gap + d.lines[2];
        if used > inner.height() + 0.5 {
            break;
        }
        y += d.gap + d.lines[2] / 2.0;
        text(p, inner.left(), y, t, ui_font(d.card[2]), theme::SECONDARY, full);
        y += d.lines[2] / 2.0;
    }
}

fn body(p: &Painter, r: Rect, s: &Mock, zoom: f32) {
    let p = &p.with_clip_rect(r.shrink(1.0).intersect(p.clip_rect()));
    let size = (14.0 * zoom * 2.0).round() / 2.0;
    let font = FontId::monospace(size);
    let cell = measure(p, "M", font.clone());
    let line = size * 1.3;
    for (row, parts) in screen(s).iter().enumerate() {
        let mut x = r.left() + 12.0 * zoom.max(0.7);
        let y = r.top() + 10.0 * zoom + (row as f32 + 0.5) * line;
        for (t, c) in parts.iter() {
            let color = match c {
                1 => theme::MUTED,
                2 => theme::WORKING,
                3 => theme::FINISHED,
                4 => theme::WAITING,
                _ => theme::TEXT,
            };
            p.text(pos2(x, y), Align2::LEFT_CENTER, t, font.clone(), color);
            x += cell * t.chars().count() as f32;
        }
    }
}

fn dashed(p: &Painter, r: Rect, stroke: Stroke) {
    let c = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    p.extend(Shape::dashed_line(&c, stroke, 6.0, 4.0));
}

fn signs(p: &Painter, r: Rect, look: &Look, mark: Mark) {
    let grey = Stroke::new(2.0, theme::SELECTED);
    let white = Stroke::new(2.0, OWNER);
    match look.sign {
        Sign::RailCorners => {
            if mark.selected {
                let o = if mark.tight { r.shrink(4.0) } else { r.expand(5.0) };
                for (c, dx, dy) in [
                    (o.left_top(), 1.0, 1.0),
                    (o.right_top(), -1.0, 1.0),
                    (o.right_bottom(), -1.0, -1.0),
                    (o.left_bottom(), 1.0, -1.0),
                ] {
                    let leg = 14.0;
                    p.add(Shape::line(vec![c + vec2(leg * dx, 0.0), c, c + vec2(0.0, leg * dy)], grey));
                }
            }
            if mark.owner {
                // It replaces the left border, so an alert keeps the three other sides.
                let rail = Rect::from_min_size(r.min, vec2(4.0, r.height()));
                p.rect_filled(rail, CornerRadius { nw: 4, sw: 4, ne: 0, se: 0 }, OWNER);
            }
        }
        Sign::Rings => {
            if mark.owner {
                p.rect_stroke(r.expand(3.0), 8.0, white, StrokeKind::Outside);
            }
            if mark.selected {
                dashed(p, r.expand(if mark.owner { 8.0 } else { 4.0 }), grey);
            }
        }
        Sign::Tab => {
            if mark.selected {
                p.rect_stroke(r.expand(3.0), 8.0, Stroke::new(1.0, theme::SELECTED), StrokeKind::Outside);
                let o = r.expand(3.0);
                for c in [o.left_top(), o.right_top(), o.right_bottom(), o.left_bottom()] {
                    p.rect_filled(Rect::from_center_size(c, Vec2::splat(6.0)), 0.0, theme::SELECTED);
                }
            }
            if mark.owner {
                let w = measure(p, "Typing", semibold(11.0)) + 16.0;
                let tab = Rect::from_min_size(r.left_top() + vec2(8.0, -20.0), vec2(w, 20.0));
                p.rect_filled(tab, CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }, OWNER);
                text(p, tab.left() + 8.0, tab.center().y, "Typing", semibold(11.0), theme::CANVAS, w);
                p.hline(r.x_range(), r.top(), white);
            }
        }
    }
}

/// `zoom` draws the terminal itself; without it the card is an overview.
fn card(p: &Painter, r: Rect, s: &Mock, look: &Look, mark: Mark, zoom: Option<f32>) {
    p.rect_filled(r, 6.0, theme::TERMINAL);
    if let Some(z) = zoom {
        header(p, r, s, look, mark);
        let top = r.top() + look.density.header;
        body(p, Rect::from_min_max(pos2(r.left(), top), r.max), s, z);
    } else {
        overview(p, r, s, look, mark);
    }
    let color = look.color(s.state);
    let border = match s.state {
        s if s.strong() => Stroke::new(2.0, color),
        s if s.medium() => Stroke::new(1.0, color),
        _ => Stroke::new(1.0, theme::BORDER),
    };
    p.rect_stroke(r, 6.0, border, StrokeKind::Inside);
    if s.state == Error && look.marked() {
        let c = r.right_top();
        let tri = vec![c + vec2(-12.0, 1.0), c + vec2(-1.0, 1.0), c + vec2(-1.0, 12.0)];
        p.add(Shape::convex_polygon(tri, color, Stroke::NONE));
    }
    signs(p, r, look, mark);
}

// ---- Shell ----------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Shell {
    A,
    B,
    C,
}

#[derive(Clone, Copy, PartialEq)]
enum Moment {
    Rest,
    Active,
    Top,
    Moving,
    Selection,
}

fn compact(area: Rect) -> bool {
    area.width() < 1100.0 || area.height() < 700.0
}

/// Largest rectangle no resting bar covers: where Fit and Focus place content.
fn clear(area: Rect, shell: Shell) -> Rect {
    let panel = match shell {
        _ if compact(area) => 0.0,
        Shell::A | Shell::B => 208.0,
        Shell::C => 0.0,
    };
    let bottom = if shell == Shell::C { MARGIN } else { 56.0 };
    Rect::from_min_max(area.min + vec2(MARGIN, 56.0), area.max - vec2(MARGIN + panel, bottom))
}

fn attention(look: &Look, cards: &Placed, words: bool, all: bool) -> Vec<Item> {
    let count = |s: State| cards.iter().filter(|c| SESSIONS[c.0].state == s).count();
    let mut items = Vec::new();
    let mut add = |s: State| {
        let n = count(s);
        if n == 0 {
            return;
        }
        let plural = if n > 1 && matches!(s, Error | Response) { "s" } else { "" };
        let t = if words { format!("{n} {}{plural}", s.count_word()) } else { n.to_string() };
        items.push(Item::Label(Some(s.icon()), look.color(s), t));
    };
    [Error, Permission, Waiting].into_iter().for_each(&mut add);
    if all {
        [Limited, Response].into_iter().for_each(&mut add);
        items.push(Item::Sep);
        let n = count(Working);
        let t = if words { format!("{n} working") } else { n.to_string() };
        items.push(Item::Label(Some(Icon::Working), theme::WORKING, t));
    } else {
        items.push(Item::Sep);
    }
    items.push(Item::Label(Some(Icon::Shell), theme::SECONDARY, cards.len().to_string()));
    items.push(Item::Icon(Icon::Bell));
    items
}

/// `tight` leaves out texts that have an icon and moves Duplicate to More.
fn toolbar_items(several: usize, tight: bool) -> Vec<Item> {
    let mut items = if several > 1 {
        let words = if tight { several.to_string() } else { format!("{several} selected") };
        let grid = if tight { Item::Icon(Icon::Grid) } else { label(Icon::Grid, "Arrange") };
        vec![
            Item::Text(words, theme::SECONDARY),
            grid,
            Item::Icon(Icon::Columns),
            Item::Icon(Icon::Rows),
            Item::Icon(Icon::Group),
        ]
    } else {
        let focus = if tight { Item::Icon(Icon::Fit) } else { label(Icon::Fit, "Focus") };
        vec![focus, Item::Icon(Icon::Group), Item::Icon(Icon::Folder)]
    };
    if !tight {
        items.push(Item::Label(None, theme::TEXT, "Duplicate".into()));
    }
    if tight || several == 1 {
        items.push(Item::Icon(Icon::More));
    }
    items.push(Item::Sep);
    items.push(match several {
        1 => Item::Icon(Icon::Close),
        n => Item::Label(None, theme::TEXT, format!("Close {n}")),
    });
    items
}

/// Cards in canvas order with their place on screen.
type Placed = [(usize, Rect)];

fn minimap(p: &Painter, r: Rect, area: Rect, cards: &Placed, look: &Look) {
    let all = cards.iter().fold(area, |a, c| a.union(c.1));
    let s = (r.width() / all.width()).min(r.height() / all.height());
    let place = |c: Rect| {
        Rect::from_min_max(r.center() + (c.min - all.center()) * s, r.center() + (c.max - all.center()) * s)
    };
    for (i, c) in cards {
        block(p, place(*c).shrink(0.5), SESSIONS[*i].state, look, |c| c);
    }
    p.rect_stroke(place(area), 2.0, Stroke::new(1.0, theme::SECONDARY), StrokeKind::Inside);
}

fn zoom_items(zoom: f32) -> Vec<Item> {
    vec![
        Item::Icon(Icon::Minus),
        Item::Text(format!("{:.0}%", zoom * 100.0), theme::SECONDARY),
        Item::Icon(Icon::Plus),
        Item::Icon(Icon::Fit),
    ]
}

/// The figures are those of the whole computer, as today, hence the name.
fn resources(p: &Painter, r: Rect) {
    let font = ui_font(11.0);
    let mut x = r.left() + 10.0;
    let y = r.center().y;
    x += text(p, x, y, "PC", semibold(11.0), theme::SECONDARY, 30.0) + 10.0;
    for (n, v) in [("CPU", "23%"), ("RAM", "61%"), ("GPU", "5%")] {
        x += text(p, x, y, n, font.clone(), theme::SECONDARY, 30.0) + 4.0;
        x += text(p, x, y, v, font.clone(), theme::TEXT, 40.0) + 9.0;
    }
}

struct Scene<'a> {
    area: Rect,
    shell: Shell,
    moment: Moment,
    look: &'a Look,
    cards: &'a Placed,
    zoom: f32,
    active: Option<Rect>,
    selected: usize,
}

fn chrome(p: &Painter, s: &Scene) {
    let (area, tight) = (s.area, compact(s.area));
    let stress = area.width() < 960.0;
    let (l, t) = (area.left() + MARGIN, area.top() + MARGIN);
    let (r, b) = (area.right() - MARGIN, area.bottom() - MARGIN);
    let mid = area.center().x;
    let name = if stress { "Storef…" } else { "Storefront" };
    let b_top = s.shell == Shell::B || (s.shell == Shell::C && s.moment == Moment::Top);
    let b_bottom = s.shell == Shell::B || (s.shell == Shell::C && s.moment == Moment::Moving);

    // Top.
    let full = s.shell != Shell::C || b_top;
    bar(p, Align2::CENTER_TOP, pos2(mid, t), &attention(s.look, s.cards, !tight, full));
    if full {
        let mut left = vec![label(Icon::Orbit, name), Item::Icon(Icon::ChevronDown)];
        let mut right = vec![Item::Icon(Icon::Search), Item::Icon(Icon::Settings)];
        if b_top {
            left.extend([Item::Sep, Item::Icon(Icon::Back)]);
        } else {
            let new = if stress { Item::Icon(Icon::Plus) } else { label(Icon::Plus, "New") };
            right.extend([Item::Sep, new]);
        }
        bar(p, Align2::LEFT_TOP, pos2(l, t), &left);
        bar(p, Align2::RIGHT_TOP, pos2(r, t), &right);
    } else {
        bar(p, Align2::LEFT_TOP, pos2(l, t), &[Item::Icon(Icon::Orbit)]);
    }

    // Bottom corners.
    let cpu = || [Item::Text("CPU".into(), theme::MUTED), Item::Text("23%".into(), theme::TEXT)];
    let map = || Item::Label(Some(Icon::Layers), theme::SECONDARY, "Map".into());
    if s.shell == Shell::A {
        let mut nav = zoom_items(s.zoom);
        nav.push(Item::Icon(Icon::Back));
        bar(p, Align2::LEFT_BOTTOM, pos2(l, b), &nav);
        if tight {
            let mut items = vec![map(), Item::Sep];
            items.extend(cpu());
            bar(p, Align2::RIGHT_BOTTOM, pos2(r, b), &items);
        } else {
            let size = if area.width() < 1600.0 { vec2(200.0, 112.0) } else { vec2(200.0, 130.0) };
            let load = Rect::from_min_max(pos2(r - size.x, b - 28.0), pos2(r, b));
            plate(p, load);
            resources(p, load);
            let m = Rect::from_min_size(pos2(r - size.x, load.top() - 8.0 - size.y), size);
            plate(p, m);
            minimap(p, m.shrink(6.0), area, s.cards, s.look);
        }
    }
    if b_bottom {
        let h = if area.width() < 1600.0 { 92.0 } else { 112.0 };
        let panel = Rect::from_min_max(pos2(r - 200.0, b - h - 60.0), pos2(r, b));
        let covers = s.active.is_some_and(|a| a.expand(8.0).intersects(panel));
        if tight || covers {
            let mut items = vec![map(), Item::Sep];
            items.extend(zoom_items(s.zoom));
            items.push(Item::Sep);
            items.extend(cpu());
            bar(p, Align2::RIGHT_BOTTOM, pos2(r, b), &items);
        } else {
            plate(p, panel);
            let m = Rect::from_min_size(panel.min + Vec2::splat(6.0), vec2(188.0, h));
            minimap(p, m, area, s.cards, s.look);
            let items = zoom_items(s.zoom);
            let w: f32 = items.iter().map(|i| width_of(p, i)).sum();
            row(p, panel.center().x - w / 2.0, m.bottom() + 16.0, &items);
            resources(p, Rect::from_min_max(pos2(panel.left(), panel.bottom() - 26.0), panel.max));
        }
    }

    // Bottom center, and the toolbar that follows a selection in C.
    let at = pos2(mid, b);
    match (s.shell, s.selected) {
        (Shell::A | Shell::C, 0) | (Shell::C, 1) => {}
        (Shell::B, 0) => {
            bar(p, Align2::CENTER_BOTTOM, at, &[label(Icon::Plus, "New terminal")]);
        }
        (Shell::C, n) => {
            let picked = s.cards[..n].iter().fold(Rect::NOTHING, |a, c| a.union(c.1));
            let above = picked.top() - 12.0 - BAR;
            let items = toolbar_items(n, tight);
            if above > t + BAR + 4.0 {
                bar(p, Align2::CENTER_BOTTOM, pos2(picked.center().x, picked.top() - 12.0), &items);
            } else {
                bar(p, Align2::CENTER_BOTTOM, at, &items);
            }
        }
        (_, n) => {
            bar(p, Align2::CENTER_BOTTOM, at, &toolbar_items(n, tight));
        }
    }
}

/// Marks for sessions out of view that need the user, flush with the window edge.
fn edge_marks(p: &Painter, area: Rect, cards: &Placed, look: &Look) {
    for (i, r) in cards {
        let s = SESSIONS[*i].state;
        if !s.strong() || area.intersects(*r) {
            continue;
        }
        let inside = area.shrink2(vec2(11.0, 66.0));
        let c = r.center().clamp(inside.min, inside.max);
        let mark = Rect::from_center_size(c, Vec2::splat(22.0));
        p.rect_filled(mark, 4.0, theme::RAISED);
        p.rect_stroke(mark, 4.0, Stroke::new(1.0, look.color(s)), StrokeKind::Inside);
        icon(p, s.icon(), c.x, c.y, 14.0, look.color(s));
    }
}

const CARD: Vec2 = vec2(816.0, 558.0);

/// `n` cards in `cols` columns, as large as `room` allows, centred.
fn arrange(room: Rect, n: usize, cols: usize, gap: f32) -> Vec<(usize, Rect)> {
    let rows = n.div_ceil(cols);
    let w = (room.width() - gap * (cols - 1) as f32) / cols as f32;
    let h = (room.height() - gap * (rows - 1) as f32) / rows as f32;
    let z = (w / CARD.x).min(h / CARD.y);
    let size = (CARD * z).floor();
    let total = size * vec2(cols as f32, rows as f32) + vec2((cols - 1) as f32, (rows - 1) as f32) * gap;
    let o = (room.center() - total / 2.0).round();
    let place = |i: usize| {
        let at = vec2((i % cols) as f32, (i / cols) as f32) * (size + Vec2::splat(gap));
        (i, Rect::from_min_size(o + at, size))
    };
    (0..n).map(place).collect()
}

fn shell_scene(p: &Painter, area: Rect, shell: Shell, moment: Moment) {
    let look = &PROPOSED;
    grid(p, area);
    let room = clear(area, shell);
    let mut cards = arrange(room.shrink(6.0), 6, 3, 14.0);
    // Six cards, one of them in error, so that every strong state is in view.
    cards[5].0 = 9;
    let mut zoom = cards[0].1.width() / CARD.x;
    let mut selected = 0;
    let mut active = None;
    if moment == Moment::Active {
        // The focused card fills the free area; its neighbours stay where the canvas has them.
        zoom = ((room.width() - 40.0) / CARD.x).min(room.height() / CARD.y);
        let size = (CARD * zoom).floor();
        let focus = Rect::from_center_size(room.center().round(), size);
        let step = size + Vec2::splat((24.0 * zoom).round());
        cards = (0..15)
            .map(|i| {
                let at = vec2((i % 5) as f32 - 2.0, (i / 5) as f32 - 1.0);
                (i, focus.translate(at * step))
            })
            .collect();
        active = Some(focus);
        selected = 1;
    }
    if moment == Moment::Moving {
        for c in &mut cards {
            c.1 = c.1.translate(vec2(-140.0, 46.0));
        }
    }
    if moment == Moment::Selection {
        for c in &mut cards {
            c.1 = Rect::from_center_size(c.1.center() + vec2(0.0, 24.0), c.1.size() * 0.9);
        }
        zoom *= 0.9;
        selected = 2;
    }
    for (i, r) in &cards {
        let owner = active.is_some_and(|a| a == *r);
        let mark = Mark { owner, selected: selected > 1 && *i < selected, ..Mark::default() };
        card(p, *r, &SESSIONS[*i], look, mark, (r.width() >= 280.0).then_some(zoom));
    }
    edge_marks(p, area, &cards, look);
    chrome(p, &Scene { area, shell, moment, look, cards: &cards, zoom, active, selected });
}

fn density_scene(p: &Painter, area: Rect, density: Density) {
    let look = &Look { density, ..PROPOSED };
    grid(p, area);
    let cards = arrange(clear(area, Shell::B), 15, 5, 8.0);
    for (i, r) in &cards {
        card(p, *r, &SESSIONS[*i], look, Mark::default(), None);
    }
    let (shell, moment, zoom) = (Shell::B, Moment::Rest, cards[0].1.width() / CARD.x);
    chrome(p, &Scene { area, shell, moment, look, cards: &cards, zoom, active: None, selected: 0 });
}

/// 15 sessions at the distances of the product, three of them selected, one of these with the keyboard.
fn several_scene(p: &Painter, area: Rect) {
    grid(p, area);
    let room = clear(area, Shell::B);
    let gap = orbit::geometry::GAP as f32;
    let zoom = (room.width() / (5.0 * CARD.x + 4.0 * gap)).min(room.height() / (3.0 * CARD.y + 2.0 * gap));
    let gap = gap * zoom;
    let cards = arrange(room, 15, 5, gap);
    for (i, r) in &cards {
        let selected = [0, 1, 5].contains(i);
        let mark = Mark { selected, owner: *i == 0, hover: false, tight: gap < 12.0 };
        let density = match r.height() {
            h if h >= 136.0 => ROOMY,
            h if h >= 115.0 => REGULAR,
            _ => COMPACT,
        };
        card(p, *r, &SESSIONS[*i], &Look { density, ..PROPOSED }, mark, None);
    }
    let (shell, moment, look) = (Shell::B, Moment::Selection, &PROPOSED);
    chrome(p, &Scene { area, shell, moment, look, cards: &cards, zoom, active: None, selected: 3 });
}

// ---- Sheets ---------------------------------------------------------------------------------------

fn caption(p: &Painter, x: f32, y: f32, title: &str, note: &str) {
    let w = text(p, x, y, title, semibold(14.0), theme::TEXT, 600.0);
    text(p, x + w + 10.0, y, note, ui_font(12.0), theme::SECONDARY, 900.0);
}

fn headers_sheet(p: &Painter, area: Rect) {
    let col = (area.width() - 24.0) / 3.0;
    // The last two show the pointer over the card, then the keyboard owner.
    let rows: [(f32, usize, Mark); 8] = [
        (600.0, 0, Mark::default()),
        (420.0, 9, Mark::default()),
        (340.0, 4, Mark::default()),
        (300.0, 11, Mark::default()),
        (250.0, 5, Mark::default()),
        (210.0, 0, Mark::default()),
        (400.0, 1, Mark { hover: true, ..Mark::default() }),
        (400.0, 7, Mark { owner: true, ..Mark::default() }),
    ];
    for (c, density) in [COMPACT, REGULAR, ROOMY].into_iter().enumerate() {
        let look = Look { density, ..PROPOSED };
        let x = 12.0 + c as f32 * col;
        let note = format!("{} px, text {} and {}", density.header, density.title, density.rest);
        caption(p, x, 20.0, density.name, &note);
        let step = (area.height() - 40.0) / rows.len() as f32;
        for (i, (w, s, mark)) in rows.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(x, 38.0 + i as f32 * step),
                vec2(w.min(col - 16.0).floor(), (step - 10.0).floor()),
            );
            card(p, r, &SESSIONS[*s], &look, *mark, Some(0.8));
        }
    }
}

fn focus_sheet(p: &Painter, area: Rect) {
    let on = |selected, owner| Mark { selected, owner, ..Mark::default() };
    let cols: [(&str, usize, Mark); 5] = [
        ("Selected", 1, on(true, false)),
        ("Typing", 5, on(false, true)),
        ("Both", 10, on(true, true)),
        ("Typing + Permission", 7, on(false, true)),
        ("Both + Error", 9, on(true, true)),
    ];
    let (w, h) = (area.width() / 5.0, area.height() / 3.0);
    let rows = [(Sign::RailCorners, "S1 Rail and corners"), (Sign::Rings, "S2 Rings"), (Sign::Tab, "S3 Tab")];
    for (y, (sign, title)) in rows.into_iter().enumerate() {
        let look = Look { sign, ..PROPOSED };
        for (x, (note, s, mark)) in cols.iter().enumerate() {
            let o = pos2(x as f32 * w + 12.0, y as f32 * h);
            caption(p, o.x, o.y + 14.0, if x == 0 { title } else { "" }, if x == 0 { "" } else { note });
            if x == 0 {
                let after = measure(p, title, semibold(14.0)) + 8.0;
                text(p, o.x + after, o.y + 14.0, note, ui_font(12.0), theme::SECONDARY, w - after - 14.0);
            }
            let r = Rect::from_min_max(o + vec2(2.0, 48.0), pos2(o.x + w - 24.0, o.y + h - 14.0)).round();
            if r.height() < 150.0 {
                card(p, r, &SESSIONS[*s], &look, *mark, None);
                continue;
            }
            // The same signs at reading size and in overview.
            let split = r.top() + (r.height() * 0.52).round();
            let top = Rect::from_min_max(r.min, pos2(r.right(), split - 17.0));
            let low = Rect::from_min_max(pos2(r.left(), split + 17.0), r.max);
            card(p, top, &SESSIONS[*s], &look, *mark, Some(0.7));
            card(p, low, &SESSIONS[*s], &look, *mark, None);
        }
    }
}

fn linear(v: u8) -> f32 {
    let v = f32::from(v) / 255.0;
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// Full color blindness after Machado, Oliveira and Fernandes, 2009.
fn simulate(c: Color32, k: [[f32; 3]; 3]) -> Color32 {
    let v = [linear(c.r()), linear(c.g()), linear(c.b())];
    let out = k.map(|r| {
        let x = (r[0] * v[0] + r[1] * v[1] + r[2] * v[2]).clamp(0.0, 1.0);
        let x = if x <= 0.003_130_8 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
        (x * 255.0).round() as u8
    });
    Color32::from_rgb(out[0], out[1], out[2])
}
fn protan(c: Color32) -> Color32 {
    simulate(
        c,
        [
            [0.152_286, 1.052_583, -0.204_868],
            [0.114_503, 0.786_281, 0.099_216],
            [-0.003_882, -0.048_116, 1.051_998],
        ],
    )
}
fn deutan(c: Color32) -> Color32 {
    simulate(
        c,
        [
            [0.367_322, 0.860_646, -0.227_968],
            [0.280_085, 0.672_501, 0.047_413],
            [-0.011_820, 0.042_940, 0.968_881],
        ],
    )
}

fn alerts_sheet(p: &Painter, area: Rect) {
    let options = [
        (Alarm::Today, "Today", "two reds"),
        (Alarm::Shape, "P1 Shape only", "same reds, marks added"),
        (Alarm::Pink, "P2 Pink Permission", "hue and marks"),
        (Alarm::Orange, "P3 Orange Permission", "hue and marks"),
    ];
    let h = area.height() / 4.0;
    let map = 200.0;
    let w = (area.width() - map - 24.0) / 5.0;
    for (y, (alarm, title, note)) in options.into_iter().enumerate() {
        let look = Look { alarm, ..PROPOSED };
        let top = y as f32 * h;
        caption(p, 12.0, top + 14.0, title, note);
        for (x, s) in [0, 9, 4, 8, 3].into_iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(12.0 + x as f32 * w, top + 30.0).round(),
                vec2(w - 10.0, (h - 40.0).min(150.0)).floor(),
            );
            card(p, r, &SESSIONS[s], &look, Mark::default(), None);
        }
        // Minimap blocks: usual size, then too small for a shape, in three visions.
        let x0 = area.right() - map;
        let visions: [(&str, Tint); 3] = [("Normal", |c| c), ("Protan", protan), ("Deutan", deutan)];
        for (v, (name, tint)) in visions.into_iter().enumerate() {
            let y = top + 38.0 + v as f32 * 22.0;
            text(p, x0, y, name, ui_font(11.0), theme::SECONDARY, 60.0);
            for (i, s) in [Permission, Error, Waiting, Limited, Response].into_iter().enumerate() {
                let c = pos2(x0 + 54.0 + i as f32 * 17.0, y);
                block(p, Rect::from_center_size(c, vec2(14.0, 10.0)), s, &look, tint);
                let c = pos2(x0 + 146.0 + i as f32 * 9.0, y);
                block(p, Rect::from_center_size(c, vec2(6.0, 4.0)), s, &look, tint);
            }
        }
    }
}

// ---- Contrast -------------------------------------------------------------------------------------

/// `a` of `top` over `under`, as the renderer blends it.
fn over(top: Color32, a: f32, under: Color32) -> Color32 {
    let f = |t: u8, u: u8| (f32::from(t) * a + f32::from(u) * (1.0 - a)).round() as u8;
    Color32::from_rgb(f(top.r(), under.r()), f(top.g(), under.g()), f(top.b(), under.b()))
}

fn contrast() {
    let surfaces = [
        ("Canvas", theme::CANVAS),
        ("Terminal", theme::TERMINAL),
        ("Surface", theme::SURFACE),
        ("Header", theme::HEADER),
        ("Raised", theme::RAISED),
        ("Hover", theme::HOVER),
    ];
    let inks = [
        ("Text", theme::TEXT),
        ("Secondary", theme::SECONDARY),
        ("Muted", theme::MUTED),
        ("Working", theme::WORKING),
        ("Waiting", theme::WAITING),
        ("Permission today, P1", BEFORE),
        ("Permission P2", PINK),
        ("Permission P3", ORANGE),
        ("Error", theme::ERROR),
        ("Response ready", theme::FINISHED),
        ("Rate limited", theme::LIMITED),
        ("Keyboard owner", OWNER),
        ("Selection", theme::SELECTED),
    ];
    let names: Vec<&str> = surfaces.iter().map(|s| s.0).collect();
    println!("| Role | Value | {} |", names.join(" | "));
    println!("|---|---|{}", "---|".repeat(names.len()));
    let hex = |c: Color32| format!("`#{:02X}{:02X}{:02X}`", c.r(), c.g(), c.b());
    for (name, c) in inks {
        let row: Vec<String> = surfaces.iter().map(|s| format!("{:.1}", theme::contrast(c, s.1))).collect();
        println!("| {name} | {} | {} |", hex(c), row.join(" | "));
    }
    println!("\nOn the 14% tint of an alert card over Terminal:");
    let alarms = [("Error", theme::ERROR), ("Permission P2", PINK), ("Waiting", theme::WAITING)];
    for (name, c) in alarms {
        let bg = over(c, 0.14, theme::TERMINAL);
        println!(
            "{name} {}: own color {:.1}, text {:.1}, secondary {:.1}",
            hex(bg),
            theme::contrast(c, bg),
            theme::contrast(theme::TEXT, bg),
            theme::contrast(theme::SECONDARY, bg)
        );
    }
    println!("\nTyping tag text on its fill: {:.1}", theme::contrast(theme::CANVAS, OWNER));
    println!("Keyboard owner against selection: {:.1}", theme::contrast(OWNER, theme::SELECTED));
}

// ---- Window ---------------------------------------------------------------------------------------

fn paint(p: &Painter, scene: &str) {
    let area = p.clip_rect();
    p.rect_filled(area, 0.0, theme::CANVAS);
    let (shell, moment) = match scene {
        "density-compact" => return density_scene(p, area, COMPACT),
        "density-regular" => return density_scene(p, area, REGULAR),
        "density-roomy" => return density_scene(p, area, ROOMY),
        "headers" => return headers_sheet(p, area),
        "focus" => return focus_sheet(p, area),
        "alerts" => return alerts_sheet(p, area),
        "shell-a" => (Shell::A, Moment::Rest),
        "shell-b" => (Shell::B, Moment::Rest),
        "shell-c" => (Shell::C, Moment::Rest),
        "shell-b-several" => return several_scene(p, area),
        "shell-a-active" => (Shell::A, Moment::Active),
        "shell-b-active" => (Shell::B, Moment::Active),
        "shell-c-active" => (Shell::C, Moment::Active),
        "shell-c-top" => (Shell::C, Moment::Top),
        "shell-c-moving" => (Shell::C, Moment::Moving),
        "shell-c-selection" => (Shell::C, Moment::Selection),
        other => panic!("unknown scene {other}"),
    };
    shell_scene(p, area, shell, moment);
}

struct Lab {
    /// Scenes still to capture, last first, with their file.
    left: Vec<(String, PathBuf)>,
    scale: f32,
    frame: u32,
    start: Instant,
    saved: Arc<AtomicBool>,
}

impl eframe::App for Lab {
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        input.events.clear();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ctx.set_pixels_per_point(self.scale);
        if self.saved.swap(false, Ordering::SeqCst) {
            self.left.pop();
            self.frame = 0;
        }
        let Some((scene, out)) = self.left.last().cloned() else { std::process::exit(0) };
        if self.start.elapsed() > Duration::from_secs(60) {
            println!("FAIL {scene}: no capture after 60 s, scale {}", self.scale);
            std::process::exit(1);
        }
        let layer = egui::LayerId::background();
        paint(&Painter::new(ctx.clone(), layer, ctx.viewport_rect()), &scene);
        self.frame += 1;
        // The scale and the fonts need a few frames to settle.
        if self.frame == 6 {
            let saved = self.saved.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(
                move |image| {
                    let [w, h] = image.resolution();
                    let file = std::io::BufWriter::new(std::fs::File::create(&out).unwrap());
                    let mut e = png::Encoder::new(file, w as u32, h as u32);
                    e.set_color(png::ColorType::Rgba);
                    e.set_depth(png::BitDepth::Eight);
                    let bytes: Vec<u8> = image.pixels().iter().flat_map(|p| p.to_array()).collect();
                    e.write_header().unwrap().write_image_data(&bytes).unwrap();
                    println!("{} {w}x{h}", out.display());
                    saved.store(true, Ordering::SeqCst);
                },
            )));
        }
        ctx.request_repaint();
    }
}

fn render(left: Vec<(String, PathBuf)>, w: f32, h: f32, scale: f32) {
    let mut options = native_options([w, h]);
    // Off-screen and never focused, so it does not disturb whoever is using the computer.
    options.viewport = options
        .viewport
        .with_position([-6000.0, 0.0])
        .with_active(false)
        .with_decorations(false)
        .with_taskbar(false)
        .with_clamp_size_to_monitor_size(false);
    let build = move |cc: &eframe::CreationContext| {
        cc.egui_ctx.set_fonts(theme::fonts(None));
        theme::apply(&cc.egui_ctx);
        Ok(Box::new(Lab { left, scale, frame: 0, start: Instant::now(), saved: Arc::default() })
            as Box<dyn eframe::App>)
    };
    eframe::run_native("design_lab", options, Box::new(build)).unwrap();
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| a.get(i).map(String::as_str);
    if arg(0) == Some("contrast") {
        return contrast();
    }
    let (Some(which), Some(dir)) = (arg(0), arg(1)) else {
        return println!("design_lab all|<scene>|contrast [out dir]\n{SCENES:?}");
    };
    let scenes: Vec<&str> = SCENES.into_iter().filter(|s| which == "all" || *s == which).collect();
    assert!(!scenes.is_empty(), "unknown scene {which}; known: {SCENES:?}");
    if let Some(name) = arg(2) {
        let known = SIZES.into_iter().find(|s| s.0 == name);
        let (size, w, h, scale) = known.unwrap_or_else(|| panic!("unknown size {name}"));
        let file = |s: &str| (s.to_owned(), Path::new(dir).join(format!("{s}-{size}.png")));
        return render(scenes.into_iter().rev().map(file).collect(), w, h, scale);
    }
    std::fs::create_dir_all(dir).unwrap();
    // One window per size, all three together: a window cannot be opened twice in the same process.
    let start = |(size, ..): (&'static str, f32, f32, f32)| {
        let exe = std::env::current_exe().unwrap();
        (size, std::process::Command::new(exe).args([which, dir, size]).spawn().unwrap())
    };
    let failed: Vec<&str> = SIZES
        .map(start)
        .into_iter()
        .filter_map(|(size, mut child)| (!child.wait().unwrap().success()).then_some(size))
        .collect();
    assert!(failed.is_empty(), "sizes that failed: {failed:?}");
}
