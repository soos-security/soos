//! Contract of the `soos-gui` start-up driver (GitHub #709 PR 2, ADR 2026-12-07,
//! `Docs/UI_MOTION.md` section 12, architect spec `AI/architect_spec_brand_reveal.md` 2.2–2.4,
//! matrix BRV2–BRV6; the opening "Orgue" after the logo: GitHub #920, `Docs/UI_DESIGN.md`).
//!
//! The driver runs on a bare `egui::Context` with synthetic input, in the order of
//! `SoosApp::ui()` (N8): `RevealDriver::begin_frame` first, then the app (a `Button` in a
//! `CentralPanel`), then the first-run tour `Modal`, then `RevealDriver::paint`.
//!
//! Expected values of the status line come from the prototype of the opening
//! (`Docs/prototypes/desktop_interface_prototype.html`): `inOut(seg(t, 9.4, 9.9))` of its length.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::manual_range_contains,
    clippy::float_cmp,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::collections::HashSet;
use std::time::Duration;

use eframe::egui::{self, Color32, Event, Key, Modifiers, Pos2, Rect, Vec2};
use eframe::epaint::{ClippedShape, Shape, TextureId};
use soos_gui::app::AppTab;
use soos_gui::brand;
use soos_gui::daemon_control::DaemonState;
use soos_gui::interface::grid::Grid;
use soos_gui::interface::grid::Unit;
use soos_gui::interface::shell::{self, Page, Shared, Veil};
use soos_gui::interface::stage::Stage;
use soos_gui::interface::tour::{show_tour, TourEvent, TourView};
use soos_gui::motion::{MotionControl, MotionPrefs};
use soos_gui::onboarding::Tour;
use soos_gui::reveal::{wordmark_union_mask, RevealDriver, RevealPhase, SPLASH_LIGHT};
use soos_gui::theme;

const DT: f32 = 1.0 / 60.0;
const WINDOW: Vec2 = Vec2::new(1120.0, 780.0);

fn button_rect() -> Rect {
    Rect::from_min_max(Pos2::new(400.0, 300.0), Pos2::new(600.0, 360.0))
}

// ---------------------------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------------------------

struct Harness {
    ctx: egui::Context,
    driver: RevealDriver,
    frame: u64,
    window: Vec2,
    minimized: bool,
    with_tour: bool,
    tour: Tour,
    /// Clicks the app button received.
    clicks: usize,
    /// Events the tour window emitted.
    tour_events: Vec<TourEvent>,
    /// Key, text and pointer-button events still visible to the app after `begin_frame`.
    leaked: usize,
    button_id: Option<egui::Id>,
}

impl Harness {
    fn new(with_tour: bool) -> Self {
        let ctx = egui::Context::default();
        // The fonts of the app, which the tour uses.
        theme::apply(&ctx);
        Self {
            ctx,
            driver: RevealDriver::new(),
            frame: 0,
            window: WINDOW,
            minimized: false,
            with_tour,
            tour: if with_tour {
                Tour::first_run()
            } else {
                Tour::closed()
            },
            clicks: 0,
            tour_events: Vec::new(),
            leaked: 0,
            button_id: None,
        }
    }

    fn step(
        &mut self,
        prefs: MotionPrefs,
        pending: bool,
        events: Vec<Event>,
        modifiers: Modifiers,
    ) -> egui::FullOutput {
        self.frame += 1;
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.window)),
            time: Some(f64::from(DT) * self.frame as f64),
            predicted_dt: DT,
            events,
            modifiers,
            ..Default::default()
        };
        if self.minimized {
            input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .minimized = Some(true);
        }
        let Self {
            ctx,
            driver,
            with_tour,
            tour,
            clicks,
            tour_events,
            leaked,
            button_id,
            ..
        } = self;
        ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            driver.begin_frame(&ctx, prefs, pending);
            *leaked += ctx.input(|i| {
                i.events
                    .iter()
                    .filter(|e| {
                        matches!(
                            e,
                            Event::Key { .. } | Event::Text(_) | Event::PointerButton { .. }
                        )
                    })
                    .count()
            });
            egui::CentralPanel::no_frame().show(ui, |ui| {
                let response = ui.put(button_rect(), egui::Button::new("Refresh"));
                *button_id = Some(response.id);
                if response.clicked() {
                    *clicks += 1;
                }
            });
            if *with_tour {
                let view = TourView {
                    reading: None,
                    busy: false,
                    failure: None,
                };
                let unit = Unit::new(ctx.content_rect().size());
                tour_events.extend(show_tour(&ctx, unit, tour, &view));
            }
            driver.paint(&ctx);
        })
    }

    fn idle(&mut self, prefs: MotionPrefs, pending: bool) -> egui::FullOutput {
        self.step(prefs, pending, Vec::new(), Modifiers::NONE)
    }

    fn full(&mut self) -> egui::FullOutput {
        self.idle(MotionPrefs::FULL, false)
    }

    /// Runs full-motion frames until the reveal clock reaches `t` (bounded).
    fn run_until(&mut self, t: f32) {
        for _ in 0..2000 {
            if self.driver.frame().t >= t || self.driver.phase() == RevealPhase::Finished {
                return;
            }
            self.full();
        }
    }
}

fn press(pos: Pos2) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
    ]
}

fn release(pos: Pos2) -> Vec<Event> {
    vec![Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    }]
}

fn key(key: Key, pressed: bool) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

fn flat_shapes(shapes: &[ClippedShape]) -> Vec<Shape> {
    fn walk(shape: &Shape, out: &mut Vec<Shape>) {
        if let Shape::Vec(inner) = shape {
            for s in inner {
                walk(s, out);
            }
        } else {
            out.push(shape.clone());
        }
    }
    let mut out = Vec::new();
    for c in shapes {
        walk(&c.shape, &mut out);
    }
    out
}

/// A shape filled with `color` covers (at least 99 % of each side of) the window.
fn covers_window_with(output: &egui::FullOutput, window: Vec2, color: Color32) -> bool {
    let target = Rect::from_min_size(Pos2::ZERO, window);
    let covers = |r: Rect| {
        r.width() >= target.width() * 0.99
            && r.height() >= target.height() * 0.99
            && r.center().distance(target.center()) < 2.0
    };
    flat_shapes(&output.shapes).iter().any(|s| match s {
        Shape::Rect(r) => r.fill == color && covers(r.rect),
        Shape::Mesh(m) => {
            !m.vertices.is_empty()
                && m.vertices.iter().all(|v| v.color == color)
                && covers(m.calc_bounds())
        }
        Shape::Path(p) => p.closed && p.fill == color && covers(p.visual_bounding_rect()),
        _ => false,
    })
}

/// User textures (not the font atlas) uploaded or freed by one frame.
fn user_textures(output: &egui::FullOutput) -> (Vec<TextureId>, Vec<TextureId>) {
    let font = TextureId::default();
    let set = output
        .textures_delta
        .set
        .iter()
        .map(|(id, _)| *id)
        .filter(|id| *id != font)
        .collect();
    let free = output
        .textures_delta
        .free
        .iter()
        .copied()
        .filter(|id| *id != font)
        .collect();
    (set, free)
}

fn repaint_delay(output: &egui::FullOutput) -> Duration {
    output
        .viewport_output
        .get(&egui::ViewportId::ROOT)
        .map_or(Duration::MAX, |v| v.repaint_delay)
}

/// `inOut` of the prototype.
fn ease(x: f32) -> f32 {
    if x < 0.5 {
        4.0 * x * x * x
    } else {
        1.0 - (-2.0 * x + 2.0).powi(3) / 2.0
    }
}

fn seg(t: f32, a: f32, b: f32) -> f32 {
    ((t - a) / (b - a)).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------------------------------
// BRV4 — start only once the motion preference resolves; never when reduced
// ---------------------------------------------------------------------------------------------

#[test]
fn test_brv4_motion_control_apply_reports_the_preference_and_pending() {
    let ctx = egui::Context::default();
    assert_eq!(
        MotionControl::fixed(MotionPrefs::FULL).apply(&ctx),
        (MotionPrefs::FULL, false),
        "apply returns the resolved preference (F8)"
    );
    assert_eq!(
        MotionControl::fixed(MotionPrefs::REDUCED).apply(&ctx),
        (MotionPrefs::REDUCED, false)
    );
}

#[test]
fn test_brv4_static_cover_while_pending() {
    let mut h = Harness::new(false);
    let mut outputs = Vec::new();
    for _ in 0..6 {
        outputs.push(h.idle(MotionPrefs::REDUCED, true));
        assert_eq!(
            h.driver.phase(),
            RevealPhase::Waiting,
            "waits while pending"
        );
        assert_eq!(h.driver.frame().t, 0.0, "no motion while pending");
    }
    // A provisional "full motion" while still pending never starts the reveal.
    outputs.push(h.idle(MotionPrefs::FULL, true));
    assert_eq!(h.driver.phase(), RevealPhase::Waiting);
    for (i, out) in outputs.iter().enumerate() {
        assert!(
            covers_window_with(out, WINDOW, SPLASH_LIGHT),
            "frame {i}: the static splash colour covers the window while pending"
        );
        assert!(
            user_textures(out).0.is_empty(),
            "frame {i}: no mask texture before the first Running frame"
        );
    }
    assert_eq!(
        format!("{:?}", flat_shapes(&outputs[4].shapes)),
        format!("{:?}", flat_shapes(&outputs[5].shapes)),
        "the pending cover is static"
    );
}

#[test]
fn test_brv4_never_started_when_reduced() {
    // Resolved reduced from the first frame.
    let mut h = Harness::new(false);
    let out = h.idle(MotionPrefs::REDUCED, false);
    assert_eq!(h.driver.phase(), RevealPhase::Finished, "cancelled at once");
    assert!(!covers_window_with(&out, WINDOW, SPLASH_LIGHT), "no cover");
    assert!(user_textures(&out).0.is_empty(), "no mask texture");

    // Pending, then resolved reduced: the cover is removed on that very frame.
    let mut h = Harness::new(false);
    for _ in 0..3 {
        h.idle(MotionPrefs::REDUCED, true);
    }
    assert_eq!(h.driver.phase(), RevealPhase::Waiting);
    let out = h.idle(MotionPrefs::REDUCED, false);
    assert_eq!(h.driver.phase(), RevealPhase::Finished);
    assert!(
        !covers_window_with(&out, WINDOW, SPLASH_LIGHT),
        "the cover goes at once when reduced"
    );
    for _ in 0..30 {
        let out = h.full();
        assert_eq!(
            h.driver.phase(),
            RevealPhase::Finished,
            "never started later"
        );
        assert!(user_textures(&out).0.is_empty());
    }
    assert_eq!(h.driver.frame().t, 0.0);
}

#[test]
fn test_brv4_started_on_full_motion() {
    let mut h = Harness::new(false);
    for _ in 0..3 {
        h.idle(MotionPrefs::REDUCED, true);
    }
    assert_eq!(h.driver.phase(), RevealPhase::Waiting);
    let first = h.full();
    assert_eq!(
        h.driver.phase(),
        RevealPhase::Running,
        "starts once resolved"
    );
    assert!(
        covers_window_with(&first, WINDOW, SPLASH_LIGHT),
        "step 1: plain splash colour"
    );
    for _ in 0..30 {
        h.full();
    }
    let t = h.driver.frame().t;
    assert!(
        (0.45..=0.55).contains(&t),
        "the reveal advances by the frame time: 30 frames at 60 Hz ≈ 0.5 s, got {t}"
    );
}

// ---------------------------------------------------------------------------------------------
// BRV5 — skip on click or key, event consumed
// ---------------------------------------------------------------------------------------------

/// Clicks the button once the reveal is over: proves the harness delivers clicks.
fn control_click(h: &mut Harness) {
    let target = button_rect().center();
    h.full();
    h.step(MotionPrefs::FULL, false, press(target), Modifiers::NONE);
    h.step(MotionPrefs::FULL, false, release(target), Modifiers::NONE);
    h.full();
    assert_eq!(
        h.clicks, 1,
        "after the reveal a click reaches the button again"
    );
}

#[test]
fn test_brv5_click_skips_and_is_not_delivered_to_a_button() {
    let mut h = Harness::new(false);
    for _ in 0..3 {
        h.idle(MotionPrefs::REDUCED, true);
    }
    for _ in 0..20 {
        h.full();
    }
    assert_eq!(h.driver.phase(), RevealPhase::Running);
    let target = button_rect().center();
    h.step(MotionPrefs::FULL, false, press(target), Modifiers::NONE);
    assert_eq!(
        h.driver.phase(),
        RevealPhase::Finished,
        "a click ends the reveal on that frame"
    );
    h.step(MotionPrefs::FULL, false, release(target), Modifiers::NONE);
    assert_eq!(h.clicks, 0, "the skip click never reaches the button");
    assert_eq!(
        h.leaked, 0,
        "press and release are stripped before any widget"
    );
    control_click(&mut h);
}

#[test]
fn test_brv5_press_during_waiting_skips_and_is_not_delivered() {
    let mut h = Harness::new(false);
    for _ in 0..3 {
        h.idle(MotionPrefs::REDUCED, true);
    }
    let target = button_rect().center();
    h.step(MotionPrefs::REDUCED, true, press(target), Modifiers::NONE);
    h.step(MotionPrefs::REDUCED, true, release(target), Modifiers::NONE);
    assert_eq!(
        h.clicks, 0,
        "a press while pending never reaches the button"
    );
    assert_eq!(h.leaked, 0, "stripped while waiting");
    let out = h.full();
    assert_eq!(
        h.driver.phase(),
        RevealPhase::Finished,
        "a press while waiting ends the reveal: it never starts"
    );
    assert!(!covers_window_with(&out, WINDOW, SPLASH_LIGHT));
    control_click(&mut h);
}

#[test]
fn test_brv5_press_on_first_running_frame_skips() {
    let mut h = Harness::new(false);
    for _ in 0..3 {
        h.idle(MotionPrefs::REDUCED, true);
    }
    let target = button_rect().center();
    h.step(MotionPrefs::FULL, false, press(target), Modifiers::NONE);
    assert_eq!(
        h.driver.phase(),
        RevealPhase::Finished,
        "a press on the first Running frame skips"
    );
    h.step(MotionPrefs::FULL, false, release(target), Modifiers::NONE);
    assert_eq!(h.clicks, 0);
    assert_eq!(h.leaked, 0);
    control_click(&mut h);
}

#[test]
fn test_brv5_key_skips_and_is_not_delivered_to_a_focused_button() {
    let mut h = Harness::new(false);
    for _ in 0..3 {
        h.idle(MotionPrefs::REDUCED, true);
    }
    for _ in 0..10 {
        h.full();
    }
    let id = h.button_id.unwrap();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.full();
    assert_eq!(h.driver.phase(), RevealPhase::Running);
    h.step(
        MotionPrefs::FULL,
        false,
        vec![key(Key::Enter, true), Event::Text("\n".to_owned())],
        Modifiers::NONE,
    );
    assert_eq!(h.driver.phase(), RevealPhase::Finished, "any key skips");
    assert_eq!(h.leaked, 0, "the skip key and its text are stripped");
    h.step(
        MotionPrefs::FULL,
        false,
        vec![key(Key::Enter, false)],
        Modifiers::NONE,
    );
    assert_eq!(h.clicks, 0, "Enter never activates the focused button");
    // Control: once finished, Enter on the focused button clicks it.
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.full();
    h.step(
        MotionPrefs::FULL,
        false,
        vec![key(Key::Enter, true)],
        Modifiers::NONE,
    );
    h.step(
        MotionPrefs::FULL,
        false,
        vec![key(Key::Enter, false)],
        Modifiers::NONE,
    );
    assert_eq!(h.clicks, 1, "the harness delivers Enter after the reveal");
}

#[test]
fn test_brv5_escape_and_click_do_not_reach_the_tour_modal() {
    // Escape would close the tour (TourEvent::Close).
    let mut h = Harness::new(true);
    for _ in 0..3 {
        h.idle(MotionPrefs::REDUCED, true);
    }
    for _ in 0..10 {
        h.full();
    }
    h.step(
        MotionPrefs::FULL,
        false,
        vec![key(Key::Escape, true)],
        Modifiers::NONE,
    );
    assert_eq!(h.driver.phase(), RevealPhase::Finished, "Escape skips");
    h.step(
        MotionPrefs::FULL,
        false,
        vec![key(Key::Escape, false)],
        Modifiers::NONE,
    );
    h.full();
    assert!(
        h.tour_events.is_empty(),
        "the tour stays open and unseen: {:?}",
        h.tour_events
    );
    // Control: after the reveal, Escape closes the tour.
    h.step(
        MotionPrefs::FULL,
        false,
        vec![key(Key::Escape, true)],
        Modifiers::NONE,
    );
    assert!(h.tour_events.contains(&TourEvent::Close), "harness control");

    // A click on the backdrop would close the tour.
    let mut h = Harness::new(true);
    for _ in 0..3 {
        h.idle(MotionPrefs::REDUCED, true);
    }
    for _ in 0..10 {
        h.full();
    }
    let backdrop = Pos2::new(30.0, 30.0);
    h.step(MotionPrefs::FULL, false, press(backdrop), Modifiers::NONE);
    assert_eq!(h.driver.phase(), RevealPhase::Finished, "a click skips");
    h.step(MotionPrefs::FULL, false, release(backdrop), Modifiers::NONE);
    h.full();
    assert!(
        h.tour_events.is_empty(),
        "a skip click never closes the tour: {:?}",
        h.tour_events
    );
}

#[test]
fn test_brv5_bare_modifiers_hover_and_key_releases_do_not_skip() {
    let mut h = Harness::new(false);
    for _ in 0..3 {
        h.idle(MotionPrefs::REDUCED, true);
    }
    for _ in 0..10 {
        h.full();
    }
    assert_eq!(h.driver.phase(), RevealPhase::Running);
    h.step(
        MotionPrefs::FULL,
        false,
        Vec::new(),
        Modifiers::SHIFT | Modifiers::CTRL,
    );
    assert_eq!(h.driver.phase(), RevealPhase::Running, "bare modifiers");
    h.step(
        MotionPrefs::FULL,
        false,
        vec![key(Key::A, false)],
        Modifiers::NONE,
    );
    assert_eq!(h.driver.phase(), RevealPhase::Running, "a key release");
    h.step(
        MotionPrefs::FULL,
        false,
        vec![Event::PointerMoved(Pos2::new(200.0, 200.0))],
        Modifiers::NONE,
    );
    assert_eq!(h.driver.phase(), RevealPhase::Running, "a hover");
    h.step(
        MotionPrefs::FULL,
        false,
        vec![key(Key::A, true)],
        Modifiers::NONE,
    );
    assert_eq!(h.driver.phase(), RevealPhase::Finished, "a key press skips");
}

// ---------------------------------------------------------------------------------------------
// BRV6 — budget
// ---------------------------------------------------------------------------------------------

#[test]
fn test_brv6_repaint_while_running_and_never_after_finished() {
    // Harness control: a cancelled reveal leaves an idle window with no repaint request.
    let mut idle = Harness::new(false);
    idle.idle(MotionPrefs::REDUCED, false);
    for _ in 0..3 {
        let out = idle.idle(MotionPrefs::REDUCED, false);
        assert_eq!(repaint_delay(&out), Duration::MAX, "idle window");
    }

    let mut h = Harness::new(false);
    h.idle(MotionPrefs::REDUCED, true);
    let mut frames = 0;
    while h.driver.phase() != RevealPhase::Finished && frames < 1000 {
        let out = h.full();
        frames += 1;
        if h.driver.phase() == RevealPhase::Running {
            assert_eq!(
                repaint_delay(&out),
                Duration::ZERO,
                "a running reveal repaints every frame (frame {frames})"
            );
        }
    }
    assert_eq!(h.driver.phase(), RevealPhase::Finished, "ends by itself");
    assert!(
        (590..=610).contains(&frames),
        "10 s at 60 Hz ≈ 600 frames, got {frames}"
    );
    h.full();
    for _ in 0..3 {
        let out = h.full();
        assert_eq!(
            repaint_delay(&out),
            Duration::MAX,
            "no repaint request after Finished"
        );
        assert!(
            !covers_window_with(&out, WINDOW, SPLASH_LIGHT),
            "no overlay after Finished"
        );
    }
}

#[test]
fn test_brv6_no_texture_upload_after_the_first_running_frame() {
    let mut h = Harness::new(false);
    for _ in 0..3 {
        let out = h.idle(MotionPrefs::REDUCED, true);
        assert!(user_textures(&out).0.is_empty(), "nothing while waiting");
    }
    let first = h.full();
    let (uploaded, _) = user_textures(&first);
    let masks: HashSet<TextureId> = uploaded.iter().copied().collect();
    assert_eq!(
        masks.len(),
        2,
        "the two white masks are rasterized on the first Running frame (N2): {uploaded:?}"
    );
    let mut freed = HashSet::new();
    let mut frames = 0;
    while frames < 1000 {
        // A window resize in the middle of the reveal only scales the meshes.
        h.window = if (100..160).contains(&frames) {
            Vec2::new(900.0, 640.0)
        } else {
            WINDOW
        };
        let out = h.full();
        let (set, free) = user_textures(&out);
        assert!(
            set.is_empty(),
            "no texture upload after the first Running frame (frame {frames}): {set:?}"
        );
        freed.extend(free);
        frames += 1;
        if h.driver.phase() == RevealPhase::Finished && frames > 3 {
            for _ in 0..3 {
                freed.extend(user_textures(&h.full()).1);
            }
            break;
        }
    }
    assert_eq!(h.driver.phase(), RevealPhase::Finished);
    assert!(
        masks.is_subset(&freed),
        "both masks are freed when the reveal finishes: masks {masks:?}, freed {freed:?}"
    );
}

#[test]
fn test_brv6_reveal_pauses_while_minimised() {
    let mut h = Harness::new(false);
    h.idle(MotionPrefs::REDUCED, true);
    for _ in 0..30 {
        h.full();
    }
    let before = h.driver.frame().t;
    h.minimized = true;
    for _ in 0..60 {
        h.full();
    }
    assert_eq!(h.driver.frame().t, before, "paused while minimised");
    h.minimized = false;
    for _ in 0..30 {
        h.full();
    }
    let after = h.driver.frame().t;
    assert!(
        after > before + 0.4,
        "resumes once shown again: {before} -> {after}"
    );
}

// ---------------------------------------------------------------------------------------------
// BRV2 — end of the opening on the GUI: the state of the service, undetermined then real
// ---------------------------------------------------------------------------------------------

/// Width and colour of the lines painted by one `status_line` call, and its number of dots. The pale
/// track under the line is not counted.
fn state_line(state: DaemonState, drawn: f32) -> (Vec<(f32, Color32)>, usize) {
    let ctx = egui::Context::default();
    let out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, WINDOW)),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::no_frame().show(ui, |ui| {
                shell::status_line(ui, &Grid::new(ui.max_rect(), 0.0), state, drawn);
            });
        },
    );
    let (mut lines, mut dots) = (Vec::new(), 0);
    for shape in flat_shapes(&out.shapes) {
        match shape {
            Shape::Rect(r) if r.fill.a() == 255 => lines.push((r.rect.width(), r.fill)),
            Shape::Circle(c) if c.fill.a() > 0 => dots += 1,
            _ => {}
        }
    }
    (lines, dots)
}

const KNOWN: [(DaemonState, Color32); 2] = [
    (DaemonState::Active, theme::LINE_ACTIVE),
    (DaemonState::Inactive, theme::LINE_PAUSED),
];

#[test]
fn test_brv2_gui_status_line_undetermined_then_real() {
    for (state, color) in KNOWN {
        let (whole, _) = state_line(state, 1.0);
        assert_eq!(whole.len(), 1, "harness control: one line for {state:?}");
        assert_eq!(whole[0].1, color, "the colour of the real state");
        let (undetermined, _) = state_line(state, 0.0);
        assert!(
            undetermined.is_empty(),
            "nothing drawn yet: the track only, no colour ({state:?})"
        );
        let mut before = 0.0;
        for k in [0.1, 0.3, 0.5, 0.8, 1.0] {
            let (drawn, _) = state_line(state, k);
            assert_eq!(drawn.len(), 1);
            assert_eq!(
                drawn[0].1, color,
                "k = {k}: never drawn in the colour of another state"
            );
            assert!(drawn[0].0 > before && drawn[0].0 <= whole[0].0 + 0.01);
            before = drawn[0].0;
        }
    }
    for k in [0.0, 0.1, 0.5, 1.0] {
        let (lines, dots) = state_line(DaemonState::Unknown, k);
        assert!(lines.is_empty(), "an unknown state never gains a line");
        assert_eq!(dots > 0, k > 0.0, "it is drawn as unknown (k = {k})");
    }
}

#[test]
fn test_brv2_gui_status_line_follows_the_opening() {
    let mut h = Harness::new(false);
    h.idle(MotionPrefs::REDUCED, true);
    assert_eq!(h.driver.at(), None, "not started yet");
    h.full();
    let line = |h: &Harness| h.driver.at().map(soos_scene::status_line);
    assert_eq!(line(&h), Some(0.0), "undetermined from the start");
    let mut drawn = 0;
    while let Some(t) = h.driver.at() {
        let got = soos_scene::status_line(t);
        let want = ease(seg(t, 9.4, 9.9));
        assert!(
            (got - want).abs() < 2e-3,
            "line at {t}: got {got}, want inOut(seg(t, 9.4, 9.9)) = {want}"
        );
        if t < 9.4 {
            assert_eq!(got, 0.0, "still undetermined at {t}");
        } else if t >= 9.9 {
            assert_eq!(got, 1.0, "the real state from 9.9 s");
        } else {
            drawn += 1;
        }
        h.full();
    }
    assert!(drawn > 20, "the line was seen on its way: {drawn} frames");
    assert_eq!(h.driver.phase(), RevealPhase::Finished);
    assert_eq!(line(&h), None, "normal drawing once finished");
}

// ---------------------------------------------------------------------------------------------
// BRV3 — fills: union contours vs the brand wordmark
// ---------------------------------------------------------------------------------------------

#[test]
fn test_brv3_union_mask_matches_brand_wordmark_iou() {
    let (w, h) = (1028, 128);
    let union = wordmark_union_mask(w, h);
    let view = brand::WORDMARK_VIEWBOX;
    let reference = brand::rasterize(
        &brand::wordmark_paths(Rect::from_min_size(Pos2::ZERO, view)),
        view,
        w,
        h,
    );
    assert_eq!(union.len(), w * h);
    assert_eq!(reference.len(), w * h);
    let (mut inter, mut uni) = (0usize, 0usize);
    for (a, b) in union.iter().zip(&reference) {
        let (a, b) = (*a >= 128, *b >= 128);
        inter += usize::from(a && b);
        uni += usize::from(a || b);
    }
    assert!(uni > w * h / 10, "the wordmark covers a real area");
    let iou = inter as f64 / uni as f64;
    assert!(
        iou >= 0.99,
        "union contours vs WORDMARK scaled per axis: IoU {iou:.4} < 0.99"
    );
}

// ---------------------------------------------------------------------------------------------
// Auditor round (AI/auditor_constraints_brand_reveal.md, tests T1–T8)
// ---------------------------------------------------------------------------------------------

use eframe::egui::emath::TSTransform;
use eframe::egui::layers::ShapeIdx;
use soos_gui::reveal::{
    transform_block, Arriving, MASK_MAX_SIDE_PX, MASK_MIN_SIDE_PX, REVEAL_HARD_CAP_S,
    SKIP_HOLD_MAX_S,
};

/// Raw-input parameters of one frame of the parameterised harness.
#[derive(Clone, Copy)]
struct FrameIn {
    prefs: MotionPrefs,
    pending: bool,
    /// `RawInput.time`; `None` = the harness clock (`DT × frame`).
    time: Option<f64>,
    predicted_dt: f32,
    max_texture_side: Option<usize>,
}

impl FrameIn {
    fn full() -> Self {
        Self {
            prefs: MotionPrefs::FULL,
            pending: false,
            time: None,
            predicted_dt: DT,
            max_texture_side: None,
        }
    }

    fn pending() -> Self {
        Self {
            prefs: MotionPrefs::REDUCED,
            pending: true,
            ..Self::full()
        }
    }
}

impl Harness {
    /// `step` with every raw-input parameter explicit: the input time, the predicted frame time and
    /// the renderer's texture side limit.
    fn step_with(&mut self, p: FrameIn, events: Vec<Event>) -> egui::FullOutput {
        self.frame += 1;
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.window)),
            time: Some(p.time.unwrap_or(f64::from(DT) * self.frame as f64)),
            predicted_dt: p.predicted_dt,
            max_texture_side: p.max_texture_side,
            events,
            ..Default::default()
        };
        if self.minimized {
            input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .minimized = Some(true);
        }
        let Self {
            ctx,
            driver,
            with_tour,
            tour,
            clicks,
            tour_events,
            leaked,
            button_id,
            ..
        } = self;
        ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            driver.begin_frame(&ctx, p.prefs, p.pending);
            *leaked += ctx.input(|i| {
                i.events
                    .iter()
                    .filter(|e| {
                        matches!(
                            e,
                            Event::Key { .. } | Event::Text(_) | Event::PointerButton { .. }
                        )
                    })
                    .count()
            });
            egui::CentralPanel::no_frame().show(ui, |ui| {
                let response = ui.put(button_rect(), egui::Button::new("Refresh"));
                *button_id = Some(response.id);
                if response.clicked() {
                    *clicks += 1;
                }
            });
            if *with_tour {
                let view = TourView {
                    reading: None,
                    busy: false,
                    failure: None,
                };
                let unit = Unit::new(ctx.content_rect().size());
                tour_events.extend(show_tour(&ctx, unit, tour, &view));
            }
            driver.paint(&ctx);
        })
    }
}

/// User textures uploaded by one frame, with their image size.
fn uploaded_masks(output: &egui::FullOutput) -> Vec<(TextureId, [usize; 2])> {
    let font = TextureId::default();
    output
        .textures_delta
        .set
        .iter()
        .filter(|(id, _)| *id != font)
        .map(|(id, delta)| (*id, delta.image.size()))
        .collect()
}

// T1 — the skip-press hold is bounded (C6) ---------------------------------------------------

/// Starts a reveal, runs 20 frames, then skips it with a press on the button centre that is
/// never released.
fn skipped_by_a_held_press() -> Harness {
    let mut h = Harness::new(false);
    h.idle(MotionPrefs::REDUCED, true);
    for _ in 0..20 {
        h.full();
    }
    assert_eq!(h.driver.phase(), RevealPhase::Running);
    h.step(
        MotionPrefs::FULL,
        false,
        press(button_rect().center()),
        Modifiers::NONE,
    );
    assert_eq!(
        h.driver.phase(),
        RevealPhase::Finished,
        "the press skips the reveal"
    );
    assert_eq!(h.leaked, 0, "the skip press is stripped");
    h
}

/// A full click (move, press, release) on the button: exactly one more click, and its press and
/// release reach the app (the hold is over).
#[track_caller]
fn full_click_reaches_the_button(h: &mut Harness, case: &str) {
    let (clicks, leaked) = (h.clicks, h.leaked);
    let target = button_rect().center();
    h.full();
    h.step(MotionPrefs::FULL, false, press(target), Modifiers::NONE);
    h.step(MotionPrefs::FULL, false, release(target), Modifiers::NONE);
    h.full();
    assert_eq!(
        h.clicks - clicks,
        1,
        "{case}: a full click after the hold reaches the button"
    );
    assert_eq!(
        h.leaked - leaked,
        2,
        "{case}: its press and release are no longer stripped"
    );
}

#[test]
fn test_brv5_skip_press_hold_is_bounded() {
    // (a) The pointer leaves the window: the hold ends.
    let mut h = skipped_by_a_held_press();
    h.step(
        MotionPrefs::FULL,
        false,
        vec![Event::PointerGone],
        Modifiers::NONE,
    );
    full_click_reaches_the_button(&mut h, "(a) PointerGone");
    assert_eq!(h.clicks, 1, "(a) only the full click clicked");

    // (b) The window loses the focus: the hold ends.
    let mut h = skipped_by_a_held_press();
    h.step(
        MotionPrefs::FULL,
        false,
        vec![Event::WindowFocused(false)],
        Modifiers::NONE,
    );
    full_click_reaches_the_button(&mut h, "(b) WindowFocused(false)");
    assert_eq!(h.clicks, 1, "(b) only the full click clicked");

    // (c) No event for SKIP_HOLD_MAX_S + 0.1 s at 60 Hz: the hold has timed out, so a late
    // lone release reaches the app (whether it clicks is not asserted).
    let mut h = skipped_by_a_held_press();
    let frames = ((1.0 + 0.1) / DT).ceil() as usize;
    for _ in 0..frames {
        h.full();
    }
    let leaked = h.leaked;
    h.step(
        MotionPrefs::FULL,
        false,
        release(button_rect().center()),
        Modifiers::NONE,
    );
    assert_eq!(
        h.leaked - leaked,
        1,
        "(c) after SKIP_HOLD_MAX_S the lone release is not stripped"
    );
    full_click_reaches_the_button(&mut h, "(c) timeout");

    // (c') The same timeout measured on the input clock: after `Finished` nothing repaints, so
    // a real window only runs frames on events, far apart. Two frames 0.6 s apart end the hold.
    let mut h = skipped_by_a_held_press();
    for _ in 0..2 {
        h.frame += 35;
        h.full();
    }
    let leaked = h.leaked;
    h.step(
        MotionPrefs::FULL,
        false,
        release(button_rect().center()),
        Modifiers::NONE,
    );
    assert_eq!(
        h.leaked - leaked,
        1,
        "(c') 1.2 s of input time after the skip, the lone release is not stripped"
    );
    full_click_reaches_the_button(&mut h, "(c') timeout on the input clock");

    // Before the timeout (0.5 s), a lone release of the held button is still stripped.
    let mut h = skipped_by_a_held_press();
    for _ in 0..30 {
        h.full();
    }
    h.step(
        MotionPrefs::FULL,
        false,
        release(button_rect().center()),
        Modifiers::NONE,
    );
    assert_eq!(
        h.leaked, 0,
        "the release of the skip press is stripped at 0.5 s"
    );
    assert_eq!(h.clicks, 0);
    full_click_reaches_the_button(&mut h, "after the stripped release");

    // (d) During the hold (no release yet), keys are never held back once Finished.
    let mut h = skipped_by_a_held_press();
    let id = h.button_id.unwrap();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.full();
    h.step(
        MotionPrefs::FULL,
        false,
        vec![key(Key::Enter, true)],
        Modifiers::NONE,
    );
    h.step(
        MotionPrefs::FULL,
        false,
        vec![key(Key::Enter, false)],
        Modifiers::NONE,
    );
    assert_eq!(
        h.clicks, 1,
        "(d) Enter on the focused button clicks during the hold"
    );
    assert_eq!(h.leaked, 2, "(d) the Enter press and release reach the app");

    // (e) During the hold, another pointer button is never held back.
    let mut h = skipped_by_a_held_press();
    let pos = Pos2::new(200.0, 200.0);
    let secondary = |pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.step(
        MotionPrefs::FULL,
        false,
        vec![Event::PointerMoved(pos), secondary(true)],
        Modifiers::NONE,
    );
    h.step(
        MotionPrefs::FULL,
        false,
        vec![secondary(false)],
        Modifiers::NONE,
    );
    assert_eq!(
        h.leaked, 2,
        "(e) the secondary press and release reach the app"
    );

    assert_eq!(SKIP_HOLD_MAX_S, 1.0, "C6 bound of the hold");
}

// T2 — the overlay always ends (C4, C5, C17) --------------------------------------------------

#[test]
fn test_brv6_reveal_ends_on_slow_or_stalled_clocks() {
    // (a) A slow renderer: frames 0.25 s apart. The 0.05 s clamp alone would stretch the reveal
    // over 190 frames (47.5 s); the 12 s hard cap of visible time ends it.
    let mut h = Harness::new(false);
    let mut time = 0.25f64;
    let slow = |time: f64| FrameIn {
        time: Some(time),
        predicted_dt: 0.25,
        ..FrameIn::full()
    };
    h.step_with(
        FrameIn {
            time: Some(time),
            predicted_dt: 0.25,
            ..FrameIn::pending()
        },
        Vec::new(),
    );
    let mut frames = 0usize;
    while h.driver.phase() != RevealPhase::Finished && frames < 400 {
        time += 0.25;
        h.step_with(slow(time), Vec::new());
        frames += 1;
    }
    assert_eq!(
        h.driver.phase(),
        RevealPhase::Finished,
        "(a) the reveal ends"
    );
    let cap = (12.0f32 / 0.25).ceil() as usize + 2;
    assert!(
        (40..=cap).contains(&frames),
        "(a) ended by the 12 s hard cap: 40..={cap} frames of 0.25 s, got {frames}"
    );
    for _ in 0..3 {
        time += 0.25;
        let out = h.step_with(slow(time), Vec::new());
        assert_eq!(
            repaint_delay(&out),
            Duration::MAX,
            "(a) no repaint after the cap"
        );
        assert!(
            !covers_window_with(&out, WINDOW, SPLASH_LIGHT),
            "(a) no cover after the cap"
        );
    }

    // (b) A stalled clock: `RawInput.time` never moves (`stable_dt` = 0); the predicted frame
    // time drives the reveal, which still ends.
    let mut h = Harness::new(false);
    let stalled = FrameIn {
        time: Some(1.0),
        ..FrameIn::full()
    };
    h.step_with(
        FrameIn {
            time: Some(1.0),
            ..FrameIn::pending()
        },
        Vec::new(),
    );
    let mut frames = 0usize;
    while h.driver.phase() != RevealPhase::Finished && frames < 630 {
        h.step_with(stalled, Vec::new());
        frames += 1;
        if frames == 30 {
            let t = h.driver.frame().t;
            assert!(
                (0.45..=0.55).contains(&t),
                "(b) a stalled clock falls back to predicted_dt: 30 frames ≈ 0.5 s, got {t}"
            );
        }
    }
    assert_eq!(
        h.driver.phase(),
        RevealPhase::Finished,
        "(b) the start-up ends within 630 frames on a stalled clock"
    );

    // (c) Minimised: no continuous repaint, no progress and no hard-cap accrual, even over more
    // than REVEAL_HARD_CAP_S of input time; then it resumes and ends by itself.
    let mut h = Harness::new(false);
    h.idle(MotionPrefs::REDUCED, true);
    for _ in 0..30 {
        h.full();
    }
    let before = h.driver.frame().t;
    h.minimized = true;
    // egui reports request_repaint_after(d) as `d − predicted_dt`, and the pass right after a
    // request_repaint() always has a zero delay (egui's "outstanding" second pass): the first
    // minimised pass is exempt and the bound is 100 ms minus the predicted frame time.
    let floor = Duration::from_millis(100) - Duration::from_secs_f32(DT);
    h.full();
    assert_eq!(
        h.driver.phase(),
        RevealPhase::Running,
        "(c) paused, not ended"
    );
    for i in 1..120 {
        let out = h.full();
        assert!(
            repaint_delay(&out) >= floor,
            "(c) minimised frame {i} at 60 Hz: repaint delay {:?} < 100 ms − predicted_dt",
            repaint_delay(&out)
        );
        assert_eq!(
            h.driver.phase(),
            RevealPhase::Running,
            "(c) paused, not ended"
        );
    }
    for i in 0..60 {
        h.frame += 14;
        let out = h.full();
        assert!(
            repaint_delay(&out) >= floor,
            "(c) minimised frame {i} at 4 Hz: repaint delay {:?} < 100 ms − predicted_dt",
            repaint_delay(&out)
        );
        assert_eq!(
            h.driver.phase(),
            RevealPhase::Running,
            "(c) 15 s minimised never reach the hard cap"
        );
    }
    assert_eq!(
        h.driver.frame().t,
        before,
        "(c) no progress while minimised"
    );
    h.minimized = false;
    let mut frames = 0usize;
    while h.driver.phase() != RevealPhase::Finished && frames < 1000 {
        h.full();
        frames += 1;
    }
    assert_eq!(
        h.driver.phase(),
        RevealPhase::Finished,
        "(c) resumes and ends"
    );
    assert!(
        frames >= 500,
        "(c) the rest of the reveal plays out (≈ 540 frames), got {frames}"
    );

    assert_eq!(REVEAL_HARD_CAP_S, 12.0, "C4 hard cap");
}

// T3 — mask textures bounded and never empty (C8) ----------------------------------------------

/// Runs a whole reveal in `window` and returns every user texture uploaded (id, size) and the
/// ids freed.
fn reveal_textures(
    window: Vec2,
    max_texture_side: Option<usize>,
) -> (Vec<(TextureId, [usize; 2])>, HashSet<TextureId>) {
    let mut h = Harness::new(false);
    h.window = window;
    let input = FrameIn {
        max_texture_side,
        ..FrameIn::full()
    };
    h.step_with(
        FrameIn {
            max_texture_side,
            ..FrameIn::pending()
        },
        Vec::new(),
    );
    let mut uploaded = Vec::new();
    let mut freed = HashSet::new();
    let mut frames = 0;
    while h.driver.phase() != RevealPhase::Finished && frames < 1000 {
        let out = h.step_with(input, Vec::new());
        uploaded.extend(uploaded_masks(&out));
        freed.extend(user_textures(&out).1);
        frames += 1;
    }
    assert_eq!(
        h.driver.phase(),
        RevealPhase::Finished,
        "{window:?}: the reveal ends"
    );
    for _ in 0..3 {
        let out = h.step_with(input, Vec::new());
        uploaded.extend(uploaded_masks(&out));
        freed.extend(user_textures(&out).1);
    }
    (uploaded, freed)
}

#[test]
fn test_brv6_mask_textures_are_bounded_and_never_empty() {
    for (window, max_side, upper) in [
        (Vec2::new(1.0, 1.0), None, 2048),
        (Vec2::new(2.0, 800.0), None, 2048),
        // egui itself panics ("Tiny texture atlas") below a 1024 px texture side, so the
        // renderer limit under MASK_MAX_SIDE_PX is exercised at 1024 (auditor T3 said 512).
        (Vec2::new(7680.0, 4320.0), Some(1024), 1024),
    ] {
        let (uploaded, freed) = reveal_textures(window, max_side);
        let ids: HashSet<TextureId> = uploaded.iter().map(|(id, _)| *id).collect();
        assert_eq!(
            ids.len(),
            2,
            "{window:?}: exactly the two masks are uploaded: {uploaded:?}"
        );
        assert_eq!(uploaded.len(), 2, "{window:?}: each mask is uploaded once");
        for (id, [w, h]) in &uploaded {
            for side in [*w, *h] {
                assert!(
                    (8..=upper).contains(&side),
                    "{window:?}: mask {id:?} is {w} × {h}, each side must be in [8, {upper}]"
                );
            }
        }
        assert!(
            ids.is_subset(&freed),
            "{window:?}: both masks are freed at the end: {ids:?}, freed {freed:?}"
        );
    }
    assert_eq!(MASK_MIN_SIDE_PX, 8, "C8 smallest mask side");
    assert_eq!(MASK_MAX_SIDE_PX, 2048, "C8 largest mask side");
}

// T4 — every overlay vertex is finite (C9) ------------------------------------------------------

fn pos_ok(p: Pos2) -> bool {
    p.x.is_finite() && p.y.is_finite()
}

fn rect_ok(r: Rect) -> bool {
    pos_ok(r.min) && pos_ok(r.max)
}

/// Every coordinate of `shape` is finite.
fn shape_is_finite(shape: &Shape) -> bool {
    match shape {
        Shape::Noop => true,
        Shape::Vec(inner) => inner.iter().all(shape_is_finite),
        Shape::Mesh(mesh) => mesh.vertices.iter().all(|v| pos_ok(v.pos) && pos_ok(v.uv)),
        Shape::Path(path) => path.points.iter().all(|p| pos_ok(*p)),
        Shape::LineSegment { points, .. } => points.iter().all(|p| pos_ok(*p)),
        Shape::Rect(r) => rect_ok(r.rect),
        Shape::Circle(c) => pos_ok(c.center) && c.radius.is_finite(),
        Shape::Ellipse(e) => pos_ok(e.center) && e.radius.x.is_finite() && e.radius.y.is_finite(),
        Shape::Text(t) => pos_ok(t.pos),
        other => {
            let b = other.visual_bounding_rect();
            !(b.min.x.is_nan() || b.min.y.is_nan() || b.max.x.is_nan() || b.max.y.is_nan())
        }
    }
}

/// The start-up the way the window plays it: the stage, one tile at any place, the bar, the overlay.
struct Whole {
    ctx: egui::Context,
    driver: RevealDriver,
    stage: Stage,
    window: Vec2,
    frame: u64,
}

impl Whole {
    fn new(window: Vec2) -> Self {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        Self {
            ctx,
            driver: RevealDriver::new(),
            stage: Stage::default(),
            window,
            frame: 0,
        }
    }

    fn step(&mut self, tile: Rect) -> egui::FullOutput {
        self.frame += 1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.window)),
            time: Some(f64::from(DT) * self.frame as f64),
            predicted_dt: DT,
            focused: true,
            ..Default::default()
        };
        let service = shell::Service {
            state: DaemonState::Active,
            busy: false,
            paused_here: false,
            face: None,
            lost: None,
            absence_lock: None,
        };
        let Self {
            ctx, driver, stage, ..
        } = self;
        ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            driver.begin_frame(&ctx, MotionPrefs::FULL, false);
            let opening = driver.at();
            egui::CentralPanel::no_frame().show(ui, |ui| {
                let grid = Grid::new(ui.max_rect(), 0.0);
                let glass = stage.paint(ui, opening);
                let places = Page::places(ui);
                let shared = Shared::own(Veil::FULL);
                let mut page = Page::new(ui, grid, glass, Veil::FULL, shared, places);
                page.opening = opening;
                page.tile(tile, |ui, unit| {
                    ui.painter().text(
                        tile.center(),
                        egui::Align2::CENTER_CENTER,
                        "words",
                        unit.font(30.0),
                        Color32::BLACK,
                    );
                });
                shell::bar(ui, &grid, AppTab::LiveInspection, &service, opening);
            });
            driver.paint(&ctx);
        })
    }
}

#[test]
fn test_brv2_start_up_shapes_are_finite_for_any_layout() {
    let targets = [
        Rect::from_min_size(Pos2::new(300.0, 200.0), Vec2::new(500.0, 300.0)),
        Rect::from_min_size(Pos2::new(300.0, 200.0), Vec2::ZERO),
        Rect::from_min_max(Pos2::new(f32::NAN, 0.0), Pos2::new(100.0, f32::NAN)),
        Rect::NOTHING,
    ];
    for window in [WINDOW, Vec2::new(1.0, 1.0)] {
        for tile in targets {
            let case = format!("window {window:?}, tile {tile:?}");
            let mut start = Whole::new(window);
            start.step(tile);
            let mut frames = 0;
            while start.driver.phase() != RevealPhase::Finished && frames < 1000 {
                let out = start.step(tile);
                if frames == 0 {
                    assert!(
                        covers_window_with(&out, window, SPLASH_LIGHT),
                        "{case}: harness control, the overlay is painted"
                    );
                }
                for clipped in &out.shapes {
                    assert!(
                        !(clipped.clip_rect.min.x.is_nan()
                            || clipped.clip_rect.min.y.is_nan()
                            || clipped.clip_rect.max.x.is_nan()
                            || clipped.clip_rect.max.y.is_nan()),
                        "{case}, frame {frames}: NaN clip rect {:?}",
                        clipped.clip_rect
                    );
                }
                for shape in flat_shapes(&out.shapes) {
                    // The words of the test itself stand where the bad place is.
                    if matches!(&shape, Shape::Text(t) if t.galley.text() == "words") {
                        continue;
                    }
                    assert!(
                        shape_is_finite(&shape),
                        "{case}, frame {frames} (at {:?}): non-finite shape {shape:?}",
                        start.driver.at()
                    );
                }
                frames += 1;
            }
            assert_eq!(
                start.driver.phase(),
                RevealPhase::Finished,
                "{case}: the reveal ends"
            );
        }
    }
}

// T5 — a skip frees both masks (C11) ------------------------------------------------------------

#[test]
fn test_brv6_skip_frees_both_masks() {
    let mut h = Harness::new(false);
    h.idle(MotionPrefs::REDUCED, true);
    let first = h.full();
    let masks: HashSet<TextureId> = user_textures(&first).0.into_iter().collect();
    assert_eq!(
        masks.len(),
        2,
        "the two masks are uploaded on the first Running frame"
    );
    h.run_until(3.0);
    let t = h.driver.frame().t;
    assert!(
        h.driver.phase() == RevealPhase::Running && (2.9..=3.2).contains(&t),
        "harness reached t ≈ 3 s: {t}"
    );
    let skip = h.step(
        MotionPrefs::FULL,
        false,
        vec![key(Key::A, true)],
        Modifiers::NONE,
    );
    assert_eq!(h.driver.phase(), RevealPhase::Finished, "Key::A skips");
    let next = h.full();
    let freed: HashSet<TextureId> = user_textures(&skip)
        .1
        .into_iter()
        .chain(user_textures(&next).1)
        .collect();
    assert!(
        masks.is_subset(&freed),
        "both masks are freed by the skip: masks {masks:?}, freed {freed:?}"
    );
    assert!(user_textures(&skip).0.is_empty() && user_textures(&next).0.is_empty());
    for i in 0..30 {
        let out = h.full();
        assert!(
            user_textures(&out).0.is_empty(),
            "no texture upload after the skip (frame {i})"
        );
    }
}

// T7 — step 12 helpers (C2, C3) -----------------------------------------------------------------

#[track_caller]
fn close_f(got: f32, want: f32, tol: f32, what: &str) {
    assert!(
        got.is_finite() && (got - want).abs() <= tol,
        "{what}: got {got}, expected {want} ± {tol}"
    );
}

const BLOCK_MARK: Color32 = Color32::from_rgb(0xAB, 0xCD, 0xEF);

/// Paints three marked rectangles on a fresh layer, runs `apply`, and returns the rectangles as
/// they come out of the frame.
fn three_blocks_after(apply: impl Fn(&egui::Context, egui::LayerId)) -> Vec<Rect> {
    let ctx = egui::Context::default();
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("t7_blocks"));
    let out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, WINDOW)),
            ..Default::default()
        },
        |ui| {
            let ctx = ui.ctx().clone();
            let painter = ctx.layer_painter(layer);
            for i in 0..3 {
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(100.0 + 200.0 * i as f32, 100.0),
                        Vec2::new(150.0, 80.0),
                    ),
                    0.0,
                    BLOCK_MARK,
                );
            }
            apply(&ctx, layer);
        },
    );
    flat_shapes(&out.shapes)
        .iter()
        .filter_map(|s| match s {
            Shape::Rect(r) if r.fill == BLOCK_MARK => Some(r.rect),
            _ => None,
        })
        .collect()
}

#[test]
fn test_brv2_tiles_arrive_and_guarded_range() {
    let window = Rect::from_min_size(Pos2::ZERO, Vec2::new(1120.0, 780.0));
    let centre = window.center();
    let centred = Rect::from_center_size(centre, Vec2::new(300.0, 200.0));
    let right = Rect::from_center_size(centre + Vec2::new(340.0, 0.0), Vec2::new(200.0, 100.0));

    // Before and after, the driver gives no clock: every tile is at its place.
    let mut h = Harness::new(false);
    assert!(h.driver.at().is_none(), "Waiting: nothing arrives");
    h.idle(MotionPrefs::REDUCED, false);
    assert_eq!(h.driver.phase(), RevealPhase::Finished);
    assert!(h.driver.at().is_none(), "Finished: nothing arrives");

    // The prototype: x = (t − 8.48 − 0.24 d) / 1.25, k = smooth(1 − (1 − x)^2.1),
    // scale 1500 / (1500 + 170 (1 − k)) round the middle of the window, then 50 (1 − k) design
    // pixels further down, with d the distance to the middle over half the width.
    let expected = |t: f32, d: f32| {
        let x = seg(t, 8.48 + 0.24 * d, 8.48 + 0.24 * d + 1.25);
        let y = 1.0 - (1.0 - x).powf(2.1);
        let left = 1.0 - y * y * (3.0 - 2.0 * y);
        (1500.0 / (1500.0 + 170.0 * left), 50.0 * left)
    };
    let u = soos_gui::interface::grid::Unit::new(window.size()).u;
    let at = 8.9;
    for (tile, d, what) in [
        (centred, 0.0, "tile in the middle"),
        (right, 340.0 / 560.0, "tile 340 px right of the middle"),
    ] {
        let got = Arriving::tile(at, window, tile).expect("a place while it arrives");
        let (scale, rise) = expected(at, d);
        close_f(got.place.scaling, scale, 1e-4, what);
        let c = got.place * centre;
        close_f(c.x, centre.x, 1e-3, "uniform scale about the window centre");
        close_f(c.y, centre.y + rise * u, 2e-2, "then the way that is left");
    }
    let place = |t: f32, tile: Rect| Arriving::tile(t, window, tile).unwrap();
    assert!(
        place(at, right).place.scaling < place(at, centred).place.scaling - 1e-4,
        "the outer tile settles later, so it is deeper than the one in the middle"
    );
    let end = place(10.0, right);
    close_f(end.place.scaling, 1.0, 1e-6, "flat at the end");
    assert!(
        end.place.translation.length() < 1e-3,
        "at its place at the end"
    );
    assert_eq!(
        (end.arrival.glass, end.arrival.text),
        (1.0, 1.0),
        "all there"
    );
    let early = place(8.4, centred);
    assert_eq!((early.arrival.glass, early.arrival.text), (0.0, 0.0));

    let nan = f32::NAN;
    for (what, w, b) in [
        (
            "NaN window",
            Rect::from_min_max(Pos2::ZERO, Pos2::new(nan, 780.0)),
            centred,
        ),
        (
            "zero-width window",
            Rect::from_min_max(Pos2::ZERO, Pos2::new(0.0, 780.0)),
            centred,
        ),
        (
            "NaN tile",
            window,
            Rect::from_min_max(Pos2::new(nan, 0.0), Pos2::new(10.0, 10.0)),
        ),
        ("empty tile", window, Rect::NOTHING),
        (
            "zero-size tile",
            window,
            Rect::from_min_size(centre, Vec2::ZERO),
        ),
    ] {
        assert!(Arriving::tile(at, w, b).is_none(), "{what}: no transform");
    }
    assert!(
        Arriving::tile(nan, window, centred)
            .is_none_or(|a| a.place.is_valid() && a.arrival.glass.is_finite()),
        "a NaN clock never gives a NaN place"
    );

    // transform_block: guarded range and transform, never a panic.
    let original = three_blocks_after(|_, _| {});
    assert_eq!(original.len(), 3, "harness control: three blocks");
    let valid = TSTransform::new(centre.to_vec2() * (1.0 - 0.95), 0.95);
    for (what, start, end, transform) in [
        ("start > end", 2, 1, valid),
        ("end past the layer", 0, 99, valid),
        ("NaN scale", 0, 3, TSTransform::new(Vec2::ZERO, nan)),
        (
            "infinite translation",
            0,
            3,
            TSTransform::new(Vec2::new(f32::INFINITY, 0.0), 0.95),
        ),
        (
            "scale below the one of the start",
            0,
            3,
            TSTransform::new(Vec2::ZERO, 0.5),
        ),
        ("scale above 1", 0, 3, TSTransform::new(Vec2::ZERO, 1.5)),
    ] {
        let got = three_blocks_after(|ctx, layer| {
            transform_block(ctx, layer, ShapeIdx(start), ShapeIdx(end), transform);
        });
        assert_eq!(got, original, "{what}: the shapes are left unchanged");
    }
    let other_layer = three_blocks_after(|ctx, _| {
        let other = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("t7_other"));
        transform_block(ctx, other, ShapeIdx(0), ShapeIdx(3), valid);
    });
    assert_eq!(
        other_layer, original,
        "a range of another layer is not applied"
    );
    let scaled = three_blocks_after(|ctx, layer| {
        transform_block(ctx, layer, ShapeIdx(0), ShapeIdx(3), valid);
    });
    assert_eq!(scaled.len(), 3);
    for (got, before) in scaled.iter().zip(&original) {
        let want = valid.mul_rect(*before);
        assert!(
            got.min.distance(want.min) < 1e-3 && got.max.distance(want.max) < 1e-3,
            "a valid range is scaled: got {got:?}, want {want:?}"
        );
    }
}

// T8 — the share of the status line is sanitised (C12) ------------------------------------------

#[test]
fn test_brv2_gui_status_line_share_is_sanitised() {
    for (state, _) in KNOWN {
        let (normal, _) = state_line(state, 1.0);
        assert_eq!(normal.len(), 1, "harness control");
        for bad in [f32::NAN, -1.0, f32::NEG_INFINITY] {
            let (drawn, _) = state_line(state, bad);
            assert!(
                drawn.is_empty(),
                "share {bad} ({state:?}): no line, got {drawn:?}"
            );
        }
        for big in [5.0, f32::INFINITY] {
            assert_eq!(
                state_line(state, big),
                state_line(state, 1.0),
                "share {big} ({state:?}) is clamped to 1: the normal line"
            );
        }
    }
    for k in [f32::NAN, -1.0, 5.0, f32::INFINITY] {
        assert!(
            state_line(DaemonState::Unknown, k).0.is_empty(),
            "an unknown state never gains a line (share {k})"
        );
    }
}
