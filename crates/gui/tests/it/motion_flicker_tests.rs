//! Contract tests for the two motion follow-ups of PR #449 (GitHub #438 = PR 3 of #358, matrix
//! GMO21–GMO22; `Docs/UI_MOTION.md` §1 principle 6, §4, §7 G4 and G7, §9).
//!
//! Contract:
//! - GMO21 (G4): a score tile whose subject flickers at camera rate (a face that comes and goes)
//!   never stays faint. A change fades the value in only when the previous content had been on
//!   screen for at least twice the fade duration; a change during a running fade keeps that fade
//!   running (it never restarts it), and a change shortly after a fade is drawn at once. So the
//!   opacity never falls back once a flicker starts, reaches 1 within the fade duration of the
//!   first change, and motion code then requests no repaint while the flicker goes on.
//! - GMO22 (G7): a Warning or Error camera status is drawn at full opacity, in its own colour, on
//!   the frame it arrives (no fade, no title colour cross-fade); only Info states fade in.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::float_cmp,
    reason = "Contractual test suite utilizes direct assertions, unwrap, indexing and exact float checks"
)]

use std::time::Duration;

use eframe::egui::epaint::ClippedShape;
use eframe::egui::{self, Id};
use soos_camera_v4l::{CameraErrorKind, CameraStatus};
use soos_gui::camera_status::{camera_status_banner, BannerSeverity};
use soos_gui::interface::camera::{card, Absence, Card};
use soos_gui::interface::feed::{self, Feed};
use soos_gui::interface::head::Head;
use soos_gui::interface::live::{self, Comparison, Layers, Score, View};
use soos_gui::interface::shell::Veil;
use soos_gui::motion::{self, MotionPrefs};
use soos_gui::reveal::RevealDriver;
use soos_gui::state::LatestFrameData;
use soos_gui::theme;

use crate::common::page_bench::{Bench, DESIGN};
use crate::interface_live_tests::frame;

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

const DT: f32 = 1.0 / 60.0;

/// One headless pass at 60 Hz; returns the painted shapes and the repaint delay egui asks for
/// afterwards (`Duration::MAX` = no repaint requested).
fn run(ctx: &egui::Context, mut f: impl FnMut(&mut egui::Ui)) -> (Vec<ClippedShape>, Duration) {
    let input = egui::RawInput {
        predicted_dt: DT,
        ..Default::default()
    };
    let output = ctx.run_ui(input, |ui| f(ui));
    let delay = output
        .viewport_output
        .get(&egui::ViewportId::ROOT)
        .map_or(Duration::MAX, |v| v.repaint_delay);
    (output.shapes, delay)
}

/// A context with the brand theme, `prefs` installed and a few warm-up passes done, so the
/// first-frame repaints egui itself requests are out of the way.
fn ctx_with(prefs: MotionPrefs) -> egui::Context {
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    motion::install_prefs(&ctx, prefs);
    for _ in 0..5 {
        let _ = run(&ctx, |_| {});
    }
    ctx
}

/// Every text shape painted, with its text.
fn text_shapes(shapes: &[ClippedShape]) -> Vec<(String, egui::epaint::TextShape)> {
    shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some((t.galley.text().to_string(), t.clone())),
            _ => None,
        })
        .collect()
}

/// How much of a text is there. egui fades a text by its colours, so its colour counts, not only
/// `opacity_factor`.
fn strength(text: &egui::epaint::TextShape) -> f32 {
    text.opacity_factor * f32::from(text.fallback_color.a()) / 255.0
}

/// Number of 60 Hz frames a fade of `seconds` needs (plus one frame of slack).
fn frames_for(seconds: f32) -> usize {
    (seconds / DT).ceil() as usize + 1
}

/// Opacity returned by `fade_in_on_stable_change` for one pass showing `key`.
fn stable_fade(ctx: &egui::Context, id: Id, key: u64) -> (f32, Duration) {
    let mut o = f32::NAN;
    let (_, delay) = run(ctx, |ui| {
        o = motion::fade_in_on_stable_change(ui.ctx(), id, key, theme::T_SHORT);
    });
    (o, delay)
}

// ---------------------------------------------------------------------------------------------
// GMO21 — a flickering stat tile never stays faint
// ---------------------------------------------------------------------------------------------

/// GMO21: first sight is at rest; a change after a stable period fades in over the duration and
/// then stops repainting, like `fade_in_on_change`.
#[test]
fn test_gmo21_stable_change_fades_in_and_settles() {
    let ctx = ctx_with(MotionPrefs::FULL);
    let id = Id::new("gmo21_stable");
    let (o, _) = stable_fade(&ctx, id, 1);
    assert_eq!(o, 1.0, "first sight is at rest");
    for _ in 0..frames_for(2.0 * theme::T_SHORT) {
        let (o, delay) = stable_fade(&ctx, id, 1);
        assert_eq!(o, 1.0);
        assert_eq!(delay, Duration::MAX, "an unchanged key requests no repaint");
    }
    let (o, delay) = stable_fade(&ctx, id, 2);
    assert!(o < 1.0, "a change after a stable period fades in, got {o}");
    assert_eq!(delay, Duration::ZERO, "a running fade repaints every frame");
    let mut last = o;
    let mut settled = None;
    for frame in 0..frames_for(theme::T_SHORT) {
        let (o, delay) = stable_fade(&ctx, id, 2);
        assert!(o >= last, "the fade never goes back ({o} < {last})");
        last = o;
        if o == 1.0 && delay == Duration::MAX {
            settled = Some(frame);
            break;
        }
    }
    assert!(
        settled.is_some(),
        "the fade reaches 1 within T_SHORT and stops repainting"
    );
}

/// GMO21: a key flipping every frame (camera-rate face detection flicker) after a stable period
/// starts one fade only: the opacity never falls back, reaches 1 within `T_SHORT` of the first
/// flip and stays there, and motion code then requests no repaint although the key keeps
/// flipping.
#[test]
fn test_gmo21_flicker_every_frame_never_restarts_the_fade() {
    for period in [1_usize, 2, 3, 6, 12] {
        let ctx = ctx_with(MotionPrefs::FULL);
        let id = Id::new(("gmo21_flicker", period));
        for _ in 0..frames_for(2.0 * theme::T_SHORT) {
            let _ = stable_fade(&ctx, id, 10);
        }
        let mut last = 0.0_f32;
        let mut full_at = None;
        let total = frames_for(2.0);
        for frame in 0..total {
            // Flip between two keys every `period` frames, starting with a change.
            let key = if (frame / period).is_multiple_of(2) {
                11
            } else {
                10
            };
            let (o, delay) = stable_fade(&ctx, id, key);
            assert!(
                o >= last,
                "period {period}, frame {frame}: the fade restarted ({o} < {last})"
            );
            last = o;
            if o == 1.0 && full_at.is_none() {
                full_at = Some(frame);
            }
            if let Some(at) = full_at {
                assert_eq!(o, 1.0, "period {period}, frame {frame}: faint again");
                if frame > at {
                    assert_eq!(
                        delay,
                        Duration::MAX,
                        "period {period}, frame {frame}: the flicker keeps repainting"
                    );
                }
            }
        }
        let at = full_at.expect("the flickering value never reached full opacity");
        assert!(
            at <= frames_for(theme::T_SHORT),
            "period {period}: full opacity only after {at} frames"
        );
    }
}

/// GMO21: once a change is drawn, the next change fades again only after the new content was
/// stable for twice the fade duration; a change sooner than that is drawn at once.
#[test]
fn test_gmo21_change_soon_after_a_fade_is_drawn_at_once_and_late_change_fades() {
    let ctx = ctx_with(MotionPrefs::FULL);
    let id = Id::new("gmo21_hold");
    for _ in 0..frames_for(2.0 * theme::T_SHORT) {
        let _ = stable_fade(&ctx, id, 1);
    }
    let (o, _) = stable_fade(&ctx, id, 2);
    assert!(o < 1.0);
    // Let the fade finish but stay short of the stable hold (2 x T_SHORT).
    for _ in 0..frames_for(theme::T_SHORT) {
        let _ = stable_fade(&ctx, id, 2);
    }
    let (o, delay) = stable_fade(&ctx, id, 3);
    assert_eq!(o, 1.0, "a change soon after a fade is drawn at once");
    assert_eq!(delay, Duration::MAX);
    // Now hold key 3 long enough: the next change fades again.
    for _ in 0..frames_for(2.0 * theme::T_SHORT) {
        let _ = stable_fade(&ctx, id, 3);
    }
    let (o, _) = stable_fade(&ctx, id, 4);
    assert!(
        o < 1.0,
        "a change after a stable period fades again, got {o}"
    );
}

/// GMO21: reduced motion draws every change at rest and requests no repaint.
#[test]
fn test_gmo21_reduced_motion_is_at_rest() {
    let ctx = ctx_with(MotionPrefs::REDUCED);
    let id = Id::new("gmo21_reduced");
    for frame in 0..40_u64 {
        let (o, delay) = stable_fade(&ctx, id, frame % 3);
        assert_eq!(o, 1.0);
        assert_eq!(delay, Duration::MAX);
    }
}

/// GMO21 wiring: the score tile whose subject flips every frame (a face seen, then none) draws what
/// it says at full opacity at most `T_SHORT` after the first flip, and keeps it there.
#[test]
fn test_gmo21_flickering_score_tile_reaches_full_opacity() {
    let mut bench = Bench::new(DESIGN, MotionPrefs::FULL);
    let (mut score, mut head) = (Score::default(), Head::default());
    let card = card(&Absence::NotStarted);
    let mut frames = [frame(1), frame(0)];
    let mut sequence = 0;
    let mut opacity = |shown: usize| -> f32 {
        // Each one is a new picture of the camera.
        sequence += 1;
        frames[shown].sequence = sequence;
        let view = View {
            feed: Feed {
                picture: Some((&frames[shown], egui::TextureId::default())),
                card: &card,
                details: false,
                paused: false,
                busy: false,
            },
            aligned: None,
            layers: Layers::default(),
            with: Comparison::Nothing { why: "" },
            people: &[],
            lines: &[],
        };
        let mut tile = egui::Rect::NOTHING;
        bench.show(|page| {
            tile = page.grid.live(live::ROWS).get(2);
            live::show(page, &view, &mut score, &mut head)
        });
        let said: Vec<f32> = text_shapes(bench.shapes())
            .into_iter()
            .filter(|(_, t)| tile.contains(t.visual_bounding_rect().center()))
            .map(|(text, t)| {
                // The sign beside the figure is drawn lighter, at rest too.
                let rest = if text == "%" { 0.8 } else { 1.0 };
                (strength(&t) / rest).min(1.0)
            })
            .collect();
        // egui paints nothing at opacity 0: an absent text is fully transparent.
        let texts = [4, 2][shown];
        if said.len() < texts {
            return 0.0;
        }
        said.into_iter().fold(1.0, f32::min)
    };
    // Stable first: the liveness is on screen long enough.
    for _ in 0..frames_for(2.0 * theme::T_SHORT) {
        assert_eq!(opacity(0), 1.0);
    }
    let first = opacity(1);
    assert!(first < 1.0, "a change after a stable period fades in");
    let mut full_at = None;
    for frame in 2..frames_for(2.0) {
        let o = opacity(frame % 2);
        if o == 1.0 && full_at.is_none() {
            full_at = Some(frame);
        }
        if full_at.is_some() {
            assert_eq!(o, 1.0, "frame {frame}: the flickering tile is faint again");
        }
    }
    let at = full_at.expect("the flickering tile never reached full opacity");
    assert!(
        at <= frames_for(theme::T_SHORT),
        "full opacity only after {at} frames"
    );
}

/// GMO21: a photo shown to the camera is refused at full strength on that same frame, whether the
/// face is compared with a profile or not, whatever was in front of the camera before, and whatever
/// the page is doing: at rest, during a change of page, during the start-up. So is a picture that
/// gives nothing to judge.
#[test]
fn test_gmo21_a_refusal_never_fades_in() {
    let compared = Comparison::With {
        name: "alice",
        score: Some(0.9),
        threshold: 0.5,
    };
    let alone = Comparison::Nothing { why: "" };
    let mut photo = frame(1);
    photo.pad_live = false;
    let mut failed = frame(0);
    failed.failed = true;
    let mut unjudged = frame(1);
    unjudged.pad_result = None;
    for (picture, with, said) in [
        (&photo, compared, "Refused"),
        (&photo, alone, "Not a live face"),
        (&failed, compared, "No reading"),
        (&unjudged, alone, "No reading"),
    ] {
        for before in [frame(1), frame(0)] {
            for veil in [1.0, 0.05, 0.5].map(Veil::coming) {
                let mut bench = Bench::new(DESIGN, MotionPrefs::FULL);
                told_at_full_strength(&mut bench, 60, &before, picture, with, said, veil);
            }
        }
        for played in [1, 200] {
            let mut bench = Bench::new(DESIGN, MotionPrefs::FULL);
            bench.start = Some(RevealDriver::new());
            let still = Veil::FULL;
            told_at_full_strength(&mut bench, played, &frame(0), picture, with, said, still);
        }
    }
}

/// Shows `before` for `frames` frames, then `picture` once, with `veil` of the page there.
fn told_at_full_strength(
    bench: &mut Bench,
    frames: u64,
    before: &LatestFrameData,
    picture: &LatestFrameData,
    with: Comparison<'_>,
    said: &str,
    veil: Veil,
) {
    let (mut score, mut head) = (Score::default(), Head::default());
    let card = card(&Absence::NotStarted);
    for number in 0..=frames {
        let last = number == frames;
        let mut shown = if last { picture } else { before }.clone();
        shown.sequence = number + 1;
        if last {
            bench.veil = veil;
        }
        let view = View {
            feed: Feed {
                picture: Some((&shown, egui::TextureId::default())),
                card: &card,
                details: false,
                paused: false,
                busy: false,
            },
            aligned: None,
            layers: Layers::default(),
            with,
            people: &[],
            lines: &[],
        };
        bench.show(|page| live::show(page, &view, &mut score, &mut head));
    }
    let told = text_shapes(bench.shapes())
        .into_iter()
        .find(|(text, _)| text == said)
        .unwrap_or_else(|| panic!("{said} is said on that frame, {veil:?}, after {frames}"));
    assert_eq!(strength(&told.1), 1.0, "{said}, {veil:?}, after {frames}");
}

// ---------------------------------------------------------------------------------------------
// GMO22 — warnings and errors are drawn at full opacity on arrival
// ---------------------------------------------------------------------------------------------

/// Draws the picture tile without a picture for `frames` frames, with the words of `status`, and
/// returns the shapes of the last one.
fn card_frames<'a>(
    bench: &'a mut Bench,
    status: &CameraStatus,
    frames: usize,
) -> &'a [ClippedShape] {
    let card = card(&Absence::Status(*status));
    let feed = Feed {
        picture: None,
        card: &card,
        details: false,
        paused: false,
        busy: false,
    };
    for _ in 0..frames {
        bench.show(|page| {
            let tile = page.grid.live(live::ROWS).get(0);
            assert_eq!(feed::show(page, tile, &feed), Err(None));
        });
    }
    bench.shapes()
}

/// The texts of a frame that are the title or the sentence of `card`.
fn words_of(card: &Card, shapes: &[ClippedShape]) -> Vec<(String, egui::epaint::TextShape)> {
    text_shapes(shapes)
        .into_iter()
        .filter(|(text, _)| *text == card.title || *text == card.text)
        .collect()
}

/// Asserts that the arrival frame of `status` draws every text at full opacity and its title in the
/// colour of a title, with no cross-fade.
fn assert_drawn_at_once(shapes: &[ClippedShape], status: &CameraStatus) {
    let card = card(&Absence::Status(*status));
    for (text, t) in text_shapes(shapes) {
        assert_eq!(
            strength(&t),
            1.0,
            "{status:?}: '{text}' is faded on its arrival frame"
        );
    }
    let words = words_of(&card, shapes);
    assert_eq!(words.len(), 2, "{status:?}: title and sentence are painted");
    let title = &words[0].1;
    assert_eq!(title.override_text_color, None);
    assert_eq!(title.galley.job.sections[0].format.color, theme::BLUE);
}

/// GMO22: an Error arriving after a stable Info state is drawn at full opacity on that same frame,
/// for every error kind.
#[test]
fn test_gmo22_error_status_is_drawn_at_full_opacity_on_arrival() {
    for kind in CameraErrorKind::ALL {
        let mut bench = Bench::new(DESIGN, MotionPrefs::FULL);
        let _ = card_frames(&mut bench, &CameraStatus::Ready, frames_for(1.0));
        let error = CameraStatus::Error { kind, failures: 1 };
        assert_eq!(camera_status_banner(&error).severity, BannerSeverity::Error);
        // A view that this account does not have is the usual case while the service works.
        let usual = kind == CameraErrorKind::SourceUnauthorized;
        assert_eq!(card(&Absence::Status(error)).calm, usual, "{kind:?}");
        assert_drawn_at_once(card_frames(&mut bench, &error, 1), &error);
    }
}

/// GMO22: a Warning arriving after an Info state, and an Error arriving after a Warning, are
/// drawn at full opacity on that frame.
#[test]
fn test_gmo22_warning_status_is_drawn_at_full_opacity_on_arrival() {
    let mut bench = Bench::new(DESIGN, MotionPrefs::FULL);
    let _ = card_frames(&mut bench, &CameraStatus::Starting, frames_for(1.0));
    for warning in [CameraStatus::Suspended, CameraStatus::Stopped] {
        assert_eq!(
            camera_status_banner(&warning).severity,
            BannerSeverity::Warning
        );
        assert_drawn_at_once(card_frames(&mut bench, &warning, 1), &warning);
        let _ = card_frames(&mut bench, &warning, frames_for(1.0));
    }
    let error = CameraStatus::Error {
        kind: CameraErrorKind::DeviceNotFound,
        failures: 3,
    };
    assert_drawn_at_once(card_frames(&mut bench, &error, 1), &error);
}

/// GMO22: Info states keep the G7 fade: an Info state arriving after an Error fades in (its text is
/// below full opacity on its arrival frame) and is at rest once the fade has run.
#[test]
fn test_gmo22_info_status_still_fades_in() {
    let mut bench = Bench::new(DESIGN, MotionPrefs::FULL);
    let error = CameraStatus::Error {
        kind: CameraErrorKind::DeviceNotFound,
        failures: 1,
    };
    let _ = card_frames(&mut bench, &error, frames_for(1.0));
    let ready = card(&Absence::Status(CameraStatus::Ready));
    assert!(ready.calm);
    let shapes = card_frames(&mut bench, &CameraStatus::Ready, 1);
    // egui paints nothing at opacity 0, so a fading text is either absent or below 1.
    assert!(
        !words_of(&ready, shapes)
            .iter()
            .any(|(_, t)| strength(t) == 1.0),
        "an Info state fades in on its arrival frame"
    );
    let shapes = card_frames(&mut bench, &CameraStatus::Ready, frames_for(theme::T_SHORT));
    assert_eq!(words_of(&ready, shapes).len(), 2);
    for (text, t) in text_shapes(shapes) {
        assert_eq!(strength(&t), 1.0, "'{text}' still faded after T_SHORT");
    }
}

/// GMO22: with reduced motion an Error is drawn at once as well.
#[test]
fn test_gmo22_reduced_motion_error_at_once() {
    let mut bench = Bench::new(DESIGN, MotionPrefs::REDUCED);
    let _ = card_frames(&mut bench, &CameraStatus::Ready, 3);
    let error = CameraStatus::Error {
        kind: CameraErrorKind::PermissionDenied,
        failures: 1,
    };
    assert_drawn_at_once(card_frames(&mut bench, &error, 1), &error);
}
