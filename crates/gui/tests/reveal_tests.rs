//! Contract of the `soos-gui` start-up brand reveal driver (GitHub #709 PR 2, ADR 2026-12-07,
//! `Docs/UI_MOTION.md` section 12, architect spec `AI/architect_spec_brand_reveal.md` 2.2–2.4,
//! matrix BRV2–BRV6).
//!
//! The driver runs on a bare `egui::Context` with synthetic input, in the order of
//! `SoosApp::ui()` (N8): `RevealDriver::begin_frame` first, then the app (a `Button` in a
//! `CentralPanel`), then the first-run tour `Modal`, then `RevealDriver::paint`.
//!
//! Expected step-13 values come from the V17 prototype (`Docs/prototypes/brand_reveal_prototype.html`,
//! `flowGuiIn`: `--k = inOut(seg(u, 1.45, 1.8))`, `u = t − 6.4`).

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
use soos_gui::brand;
use soos_gui::motion::{MotionControl, MotionPrefs};
use soos_gui::onboarding::{FeatureSnapshot, Tour};
use soos_gui::onboarding_view::{show_tour, TourEvent, TourView};
use soos_gui::reveal::{
    wordmark_union_mask, RevealDriver, RevealLayout, RevealPhase, SPLASH_LIGHT,
};
use soos_gui::widgets;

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
    snapshot: FeatureSnapshot,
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
        Self {
            ctx: egui::Context::default(),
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
            snapshot: FeatureSnapshot::unknown(),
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
            snapshot,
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
                    snapshot,
                    loaded: true,
                    busy: false,
                    message: None,
                };
                tour_events.extend(show_tour(&ctx, tour, &view));
            }
            driver.paint(&ctx, &RevealLayout::default());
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
        (560..=580).contains(&frames),
        "9.5 s at 60 Hz ≈ 570 frames, got {frames}"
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
// BRV2 — step 13 on the GUI: the daemon switch, undetermined then real
// ---------------------------------------------------------------------------------------------

/// Knob rectangles (shorter than the track, inside it) painted by one `toggle_switch` call.
fn knobs(position: Option<bool>, reveal_knob: Option<f32>) -> (Rect, Vec<Rect>) {
    let ctx = egui::Context::default();
    let track = Rect::from_min_size(Pos2::new(100.0, 100.0), Vec2::new(76.0, 28.0));
    let out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, WINDOW)),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::no_frame().show(ui, |ui| {
                let _ = widgets::toggle_switch(
                    ui,
                    track,
                    egui::Id::new("reveal_switch"),
                    position,
                    true,
                    reveal_knob,
                );
            });
        },
    );
    let knobs = flat_shapes(&out.shapes)
        .iter()
        .filter_map(|s| match s {
            Shape::Rect(r)
                if r.rect.height() < track.height() - 1.0
                    && track.expand(0.5).contains_rect(r.rect)
                    && r.fill.a() > 0 =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .collect();
    (track, knobs)
}

#[test]
fn test_brv2_gui_toggle_switch_undetermined_then_real() {
    let (_, normal_on) = knobs(Some(true), None);
    assert_eq!(normal_on.len(), 1, "harness control: one knob when on");
    let (_, normal_off) = knobs(Some(false), None);
    assert_eq!(normal_off.len(), 1, "harness control: one knob when off");

    let (_, undetermined) = knobs(Some(true), Some(0.0));
    assert!(
        undetermined.is_empty(),
        "reveal_knob 0 draws the switch undetermined: track only, no knob"
    );
    let (track, settled) = knobs(Some(true), Some(1.0));
    assert_eq!(settled.len(), 1);
    assert!(
        settled[0].center().distance(normal_on[0].center()) < 0.5,
        "reveal_knob 1 is the real state"
    );
    for k in [0.1, 0.3, 0.5, 0.8, 1.0] {
        for (on, normal) in [(true, &normal_on), (false, &normal_off)] {
            let (_, drawn) = knobs(Some(on), Some(k));
            for knob in &drawn {
                let right = knob.center().x >= track.center().x;
                assert_eq!(
                    right, on,
                    "k = {k}: the knob is never drawn on the side opposite to the real state"
                );
            }
            if k >= 1.0 {
                assert_eq!(drawn.len(), 1);
                assert!(drawn[0].center().distance(normal[0].center()) < 0.5);
            }
        }
        let (_, unknown) = knobs(None, Some(k));
        assert!(unknown.is_empty(), "an unknown state never gains a knob");
    }
}

#[test]
fn test_brv2_gui_driver_switch_knob_follows_step_13() {
    let mut h = Harness::new(false);
    h.idle(MotionPrefs::REDUCED, true);
    h.full();
    assert_eq!(
        h.driver.switch_knob(),
        Some(0.0),
        "undetermined from the start"
    );
    h.run_until(7.0);
    assert_eq!(
        h.driver.switch_knob(),
        Some(0.0),
        "still undetermined at 7.0 s"
    );
    h.run_until(7.9);
    let t = h.driver.frame().t;
    assert!(t < 8.2, "harness reached {t}");
    let want = ease(seg(t - 6.4, 1.45, 1.8));
    let got = h.driver.switch_knob().unwrap();
    assert!(
        (got - want).abs() < 2e-3,
        "knob at {t}: got {got}, want inOut(seg(u, 1.45, 1.8)) = {want}"
    );
    h.run_until(8.3);
    assert_eq!(h.driver.switch_knob(), Some(1.0), "real state from 8.20 s");
    h.run_until(10.0);
    assert_eq!(h.driver.phase(), RevealPhase::Finished);
    assert_eq!(h.driver.switch_knob(), None, "normal drawing once finished");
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
