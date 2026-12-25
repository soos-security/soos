//! The whole window without a screen: what it does by itself (GitHub #920, matrix DUI74).

#![allow(
    clippy::unwrap_used,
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
        fn texts(shape: &Shape, out: &mut Vec<String>) {
            match shape {
                Shape::Text(text) => out.push(text.galley.text().to_owned()),
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, out)),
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
        let mut out = Vec::new();
        for ClippedShape { shape, .. } in &output.shapes {
            texts(shape, &mut out);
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

/// DUI37: the notice of a failure stays until it is closed or the same action succeeds: the success
/// of another one does not hide it.
#[test]
fn test_dui37_only_its_own_action_removes_the_notice_of_a_failure() {
    let mut app = Window::new().app;
    let shown = |app: &SoosApp| app.failure.as_ref().map(|failure| failure.text.clone());

    app.note_asked(Ask::Delete(1001));
    app.note_result(Err("the profile could not be deleted".to_owned()), "");
    let deleted = shown(&app);
    assert!(deleted.is_some());
    app.note_asked(Ask::Pause);
    app.note_result(Ok(()), "Service paused");
    assert_eq!(shown(&app), deleted);
    app.note_asked(Ask::Delete(1001));
    app.note_result(Ok(()), "Profile of alice deleted");
    assert_eq!(shown(&app), None);

    // One that speaks of no action is only closed.
    app.failure = Some(Failure::of("Not available here.".to_owned(), None));
    app.asked = None;
    app.note_result(Ok(()), "Service paused");
    assert!(shown(&app).is_some());
}
