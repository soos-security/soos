//! The whole window without a screen: what it does by itself (GitHub #920, matrix DUI37, DUI74,
//! DUI116).

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::float_cmp,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions and exact values"
)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::epaint::{ClippedShape, Shape};
use eframe::egui::{self, vec2, Pos2, Rect};
use eframe::App;
use soos_test_fixtures::readme::create_placeholder_face_frame;

use super::capture::{capture_app, CaptureScene};
use super::*;
use crate::motion::{MotionControl, MotionPrefs};
use crate::remote_view::{RemoteViewSource, REMOTE_VIEW_NOTICE};

struct Window {
    ctx: egui::Context,
    app: SoosApp,
    frame: eframe::Frame,
    passes: u32,
}

impl Window {
    /// The window on Live, with everything well, before its first frame.
    fn new() -> Self {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let picture = create_placeholder_face_frame(320, 240);
        let mut app = capture_app(&cc, CaptureScene::LiveInspection, &picture).unwrap();
        app.motion = MotionControl::fixed(MotionPrefs::FULL);
        Self {
            ctx,
            app,
            frame: eframe::Frame::_new_kittest(),
            passes: 0,
        }
    }

    /// Draws one frame and returns every text on it.
    fn draw(&mut self) -> Vec<String> {
        self.paint().0.into_iter().map(|(text, ..)| text).collect()
    }

    /// Draws one frame and returns every text on it, with its place and its strength, and the dark
    /// panels at full strength.
    fn paint(&mut self) -> (Vec<(String, Rect, f32)>, Vec<Rect>) {
        fn read(shape: &Shape, out: &mut (Vec<(String, Rect, f32)>, Vec<Rect>)) {
            match shape {
                Shape::Text(text) => out.0.push((
                    text.galley.text().to_owned(),
                    text.visual_bounding_rect(),
                    text.opacity_factor * f32::from(text.fallback_color.a()) / 255.0,
                )),
                Shape::Rect(rect) if rect.fill == theme::DARK => out.1.push(rect.rect),
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| read(shape, out)),
                _ => {}
            }
        }
        self.passes += 1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 725.0))),
            time: Some(f64::from(self.passes) / 60.0),
            predicted_dt: 1.0 / 60.0,
            focused: true,
            ..Default::default()
        };
        let output = self
            .ctx
            .run_ui(input, |ui| self.app.ui(ui, &mut self.frame));
        let mut out = (Vec::new(), Vec::new());
        for ClippedShape { shape, .. } in &output.shapes {
            read(shape, &mut out);
        }
        out
    }
}

struct Viewed;

impl RemoteViewSource for Viewed {
    fn poll(&mut self) -> (bool, Duration) {
        (true, Duration::from_secs(60))
    }
}

/// The camera is being viewed from elsewhere, as the monitor of the app says it.
fn viewed(app: &mut SoosApp) {
    let monitor = RemoteViewMonitor::spawn(Box::new(Viewed), Arc::new(|| {})).unwrap();
    let limit = Instant::now() + Duration::from_secs(5);
    while !monitor.is_active() && Instant::now() < limit {
        std::thread::sleep(Duration::from_millis(1));
    }
    app.remote_view = Some(monitor);
}

fn alarm(app: &mut SoosApp) {
    app.intruder = Some(IntruderSnapshot {
        feature_on: true,
        threshold: 3,
        armed: Some(true),
        flashing: true,
    });
}

fn no_camera(app: &mut SoosApp) {
    app.camera_failure = Some(Absence::NotStarted);
    app.latest_frame_slot.store(None);
}

/// DUI74: a warning that is known does not wait for the end of the start-up, whether it is known
/// before the first frame or in the middle.
#[test]
fn test_dui74_a_known_warning_ends_the_start_up_at_once() {
    type Set = fn(&mut SoosApp);
    let cases: [(&str, Set); 5] = [
        (REMOTE_VIEW_NOTICE, viewed),
        (SUBTITLE_FLASHING, alarm),
        ("Developer store", |app| {
            app.store_banner = Some("Developer store".to_owned());
        }),
        ("The camera view could not start", no_camera),
        ("The service could not be paused.", |app| {
            let text = "The service could not be paused.".to_owned();
            app.failure = Some(Failure::of(text, Some(Ask::Pause)));
        }),
    ];
    for (words, set) in cases {
        for played in [0, 120] {
            let mut window = Window::new();
            for _ in 0..played {
                let said = window.draw();
                assert!(!said.iter().any(|text| text == words), "harness control");
                assert_eq!(window.app.reveal.phase(), RevealPhase::Running);
            }
            set(&mut window.app);
            let said = window.draw();
            assert!(said.iter().any(|text| text == words), "{words}: {said:?}");
            assert_eq!(window.app.reveal.phase(), RevealPhase::Finished, "{words}");
        }
    }
}

/// DUI74, as GMO22 for the cards of the camera: every notice is at full strength, its words and its
/// panel, on the first frame that knows it: at rest, in the middle of a change of page, and on the
/// frame that ends the start-up.
#[test]
fn test_dui74_every_notice_is_at_full_strength_on_its_first_frame() {
    type Set = fn(&mut SoosApp);
    let cases: [(&str, Set); 4] = [
        (REMOTE_VIEW_NOTICE, viewed),
        (SUBTITLE_FLASHING, alarm),
        ("Developer store", |app| {
            app.store_banner = Some("Developer store".to_owned());
        }),
        ("The service could not be paused.", |app| {
            let text = "The service could not be paused.".to_owned();
            app.failure = Some(Failure::of(text, Some(Ask::Pause)));
        }),
    ];
    let at_full_strength = |window: &mut Window, words: &str, when: &str| {
        let (texts, panels) = window.paint();
        let (_, place, strength) = texts
            .iter()
            .find(|(text, ..)| text == words)
            .unwrap_or_else(|| panic!("{when}: {words} is on the page"));
        assert_eq!(*strength, 1.0, "{when}: {words}");
        assert!(
            panels.iter().any(|panel| panel.contains_rect(*place)),
            "{when}: {words} is on a panel at full strength"
        );
    };
    for (words, set) in cases {
        let mut window = Window::new();
        for _ in 0..120 {
            window.draw();
        }
        set(&mut window.app);
        at_full_strength(&mut window, words, "the end of the start-up");
        for _ in 0..60 {
            at_full_strength(&mut window, words, "at rest");
        }

        let mut window = Window::new();
        window.app.reveal.end();
        for _ in 0..60 {
            window.draw();
        }
        window.app.current_tab = AppTab::Settings;
        for _ in 0..5 {
            window.draw();
        }
        set(&mut window.app);
        for frame in 0..30 {
            at_full_strength(&mut window, words, &format!("frame {frame} of the change"));
        }
    }
}

/// ITA34: the notice of the alarm is there exactly while the alarm is armed and flashes. Its signal
/// may outlive the disarming by a second: the notice does not.
#[test]
fn test_ita34_the_alarm_notice_is_there_only_while_armed_and_flashing() {
    for (armed, flashing, shown) in [
        (Some(true), true, true),
        (Some(false), true, false),
        (None, true, false),
        (Some(true), false, false),
    ] {
        let mut window = Window::new();
        window.app.intruder = Some(IntruderSnapshot {
            feature_on: true,
            threshold: 3,
            armed,
            flashing,
        });
        let said = window.draw();
        assert_eq!(
            said.iter().any(|text| text == SUBTITLE_FLASHING),
            shown,
            "armed {armed:?}, flashing {flashing}"
        );
    }
}

/// DUI116: a change that waits for the features to be read is never replaced: "Disarm" is refused in
/// words, and what was asked first is still what runs next.
#[test]
fn test_dui116_disarm_does_not_replace_a_change_that_waits() {
    let ctx = egui::Context::default();
    let mut app = Window::new().app;
    let first = FeatureAction::SetIntruderAlarm(true);
    let asked = Ask::Turn("companion.intruder", true);
    app.note_asked(asked.clone());
    app.waiting_action = Some(first);

    app.carry_out(&ctx, Ask::Disarm);
    assert_eq!(app.waiting_action, Some(first));
    assert_eq!(
        app.asked,
        Some(asked),
        "the running one stays the one asked"
    );
    let said = app.failure.as_ref().map(|failure| failure.text.as_str());
    assert_eq!(
        said,
        Some("Another operation is in progress; try again in a moment.")
    );

    // Alone, it is what waits or runs.
    app.waiting_action = None;
    app.failure = None;
    app.carry_out(&ctx, Ask::Disarm);
    assert_eq!(app.asked, Some(Ask::Disarm));
    assert!(app.failure.is_none());
}

/// DUI37: the failure of an action names that action, whatever was asked since.
#[test]
fn test_dui37_a_failure_belongs_to_the_action_that_failed() {
    let mut app = Window::new().app;
    app.note_asked(Ask::Delete(1001));
    app.note_asked(Ask::Pause);
    app.finish_delete(1001, Err("the store is locked".to_owned()));
    app.note_result(Some(Ask::Pause), Ok(()), "Service paused");
    assert!(app.failure.is_some(), "another success does not hide it");
    app.finish_delete(1001, Ok(()));
    assert!(app.failure.is_none());
}

/// DUI37: the notice of a failure stays until it is closed or the same action succeeds: the success
/// of another one does not hide it.
#[test]
fn test_dui37_only_its_own_action_removes_the_notice_of_a_failure() {
    let mut app = Window::new().app;
    let shown = |app: &SoosApp| app.failure.as_ref().map(|failure| failure.text.clone());

    let delete = Some(Ask::Delete(1001));
    let pause = Some(Ask::Pause);
    app.note_result(
        delete.clone(),
        Err("the profile could not be deleted".to_owned()),
        "",
    );
    let deleted = shown(&app);
    assert!(deleted.is_some());
    app.note_result(pause.clone(), Ok(()), "Service paused");
    assert_eq!(shown(&app), deleted);
    app.note_result(delete, Ok(()), "Profile of alice deleted");
    assert_eq!(shown(&app), None);

    // One that speaks of no action is only closed.
    app.failure = Some(Failure::of("Not available here.".to_owned(), None));
    app.note_result(pause, Ok(()), "Service paused");
    assert!(shown(&app).is_some());
    app.note_result(None, Ok(()), "Done");
    assert!(shown(&app).is_some());
}
