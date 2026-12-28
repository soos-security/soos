//! The Live page (matrix DUI28 and DUI43 to DUI48): the words of every state, taken from the frame that was
//! just analysed and from nothing else.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::float_cmp,
    reason = "Contractual test suite utilizes direct assertions and exact values"
)]

use std::sync::Arc;
use std::time::Duration;

use eframe::egui;
use soos_camera_v4l::{CameraErrorKind, CameraStatus};
use soos_enrollment_cli::service::EnrolledUserSummary;
use soos_gui::camera_mode::CameraBlockReason;
use soos_gui::interface::camera::{card, Absence, Card};
use soos_gui::interface::feed::Feed;
use soos_gui::interface::grid::Grid;
use soos_gui::interface::head::Head;
use soos_gui::interface::live::{self, Comparison, Layer, Layers, Score, Verdict, View};
use soos_gui::interface::shell::{Page, Veil};
use soos_gui::interface::Ask;
use soos_gui::motion::MotionPrefs;
use soos_gui::proximity_status::{RowTone, StatusRow};
use soos_gui::state::LatestFrameData;
use soos_gui::IpcPreviewError;
use soos_inference_ort::{BoundingBox, FaceDetection, PadResult};
use soos_vision::FaceQualityRejection;
use zeroize::Zeroizing;

use crate::common::page_bench::{Bench, DESIGN};

/// A frame with `faces` faces; one alone is judged live with 0.97 of 0.85.
pub fn frame(faces: u8) -> LatestFrameData {
    let face = |x: f32| FaceDetection::new(BoundingBox::new(x, 40.0, x + 60.0, 130.0), 0.981);
    LatestFrameData {
        rgb: Zeroizing::new([190, 200, 214].repeat(320 * 180)),
        width: 320,
        height: 180,
        detections: (0..faces)
            .map(|i| face(30.0 + 90.0 * f32::from(i)))
            .collect(),
        pad_result: (faces == 1).then(|| PadResult::live(0.97)),
        pad_live: faces == 1,
        pad_threshold: 0.85,
        pose: None,
        aligned_crop: None,
        quality_rejection: None,
        failed: false,
        pipeline_latency_ms: Some(25.0),
        fps: Some(30.0),
        sequence: 7,
    }
}

fn person(uid: u32, name: &str) -> EnrolledUserSummary {
    EnrolledUserSummary {
        uid,
        username: name.to_string(),
        model_id: "sface".to_string(),
        model_version: "2.0".to_string(),
        enrollment_timestamp: 1_790_812_800,
        embedding_dim: 128,
    }
}

const NOBODY: Comparison<'_> = Comparison::Nothing {
    why: "No one is enrolled yet",
};

/// The page with `frame`, compared with `with`, drawn twice so that the layout has settled.
struct Live<'a> {
    bench: Bench,
    frame: Option<&'a LatestFrameData>,
    with: Comparison<'a>,
    people: Vec<EnrolledUserSummary>,
    lines: Vec<StatusRow>,
    card: Card,
    paused: bool,
    score: Score,
    head: Head,
}

impl<'a> Live<'a> {
    fn new(frame: Option<&'a LatestFrameData>, with: Comparison<'a>) -> Self {
        Self::moving(frame, with, MotionPrefs::REDUCED)
    }

    fn moving(
        frame: Option<&'a LatestFrameData>,
        with: Comparison<'a>,
        prefs: MotionPrefs,
    ) -> Self {
        let mut page = Self {
            bench: Bench::new(DESIGN, prefs),
            frame,
            with,
            people: Vec::new(),
            lines: Vec::new(),
            card: card(&Absence::NotStarted),
            paused: false,
            score: Score::default(),
            head: Head::default(),
        };
        page.draw();
        page.draw();
        page
    }

    fn draw(&mut self) {
        let (bench, mut add) = self.parts();
        bench.show(&mut add);
    }

    fn click(&mut self, text: &str) -> Option<Ask> {
        let (bench, add) = self.parts();
        bench.click(text, add)
    }

    fn parts(&mut self) -> (&mut Bench, impl FnMut(&mut Page<'_>) -> Option<Ask> + '_) {
        let view = View {
            feed: Feed {
                picture: self.frame.map(|f| (f, egui::TextureId::default())),
                card: &self.card,
                details: false,
                paused: self.paused,
                busy: false,
            },
            aligned: None,
            layers: Layers::default(),
            with: self.with,
            people: &self.people,
            lines: &self.lines,
        };
        let (score, head) = (&mut self.score, &mut self.head);
        (&mut self.bench, move |page: &mut Page<'_>| {
            live::show(page, &view, score, head)
        })
    }
}

#[test]
fn test_dui43_the_score_tile_says_what_this_frame_proves_and_nothing_else() {
    let with = |score| Comparison::With {
        name: "alice",
        score,
        threshold: 0.5,
    };
    let one = frame(1);
    let refused = LatestFrameData {
        pad_result: Some(PadResult::new(false, 0.12, None)),
        pad_live: false,
        ..frame(1)
    };
    let unsure = |why| LatestFrameData {
        pad_result: None,
        pad_live: false,
        quality_rejection: why,
        ..frame(1)
    };
    let failed = LatestFrameData {
        failed: true,
        ..frame(0)
    };
    let nothing: [(Option<&LatestFrameData>, Comparison<'_>, &str, &str); 10] = [
        (
            None,
            NOBODY,
            "No comparison",
            "The camera is not available.",
        ),
        (
            Some(&frame(0)),
            with(Some(0.9)),
            "No comparison",
            "Waiting for a face.",
        ),
        (
            Some(&frame(2)),
            with(Some(0.9)),
            "No comparison",
            "Only one person at a time.",
        ),
        (
            Some(&failed),
            with(Some(0.9)),
            "No reading",
            "This picture could not be analysed.",
        ),
        (
            Some(&unsure(None)),
            NOBODY,
            "No reading",
            "Come closer and hold still.",
        ),
        (
            Some(&unsure(Some(FaceQualityRejection::TooClose))),
            NOBODY,
            "No reading",
            "Move back a little.",
        ),
        (
            Some(&unsure(Some(FaceQualityRejection::NoColour))),
            NOBODY,
            "No reading",
            "The picture has no colour. Turn on more light.",
        ),
        // The likeness of a photo is never shown, however high it is.
        (
            Some(&refused),
            with(Some(0.99)),
            "Refused",
            "This is not a live face.",
        ),
        (
            Some(&one),
            Comparison::Older { name: "alice" },
            "Enroll again",
            "The profile of alice was made with an older model.",
        ),
        (
            Some(&one),
            with(None),
            "No reading",
            "Come closer and hold still.",
        ),
    ];
    for (frame, with, title, text) in nothing {
        let Verdict::Nothing(said, words) = live::verdict(frame, &with) else {
            panic!("a number is shown instead of {title:?}");
        };
        assert_eq!((said, words.to_string().as_str()), (title, text));
        let page = Live::new(frame, with);
        assert!(
            page.bench.says(title) && page.bench.says(text),
            "{}",
            page.bench.said()
        );
        let numbers = page.bench.words();
        assert!(
            !numbers.iter().any(|(said, _)| said == "%"),
            "{title}: a number is left"
        );
    }
}

/// DUI87: what warns in the analysis and over the picture is at full strength while the page still
/// arrives, and leaves with it. What does not warn fades.
#[test]
fn test_dui87_every_warning_of_live_is_at_full_strength_while_the_page_arrives() {
    let refused = LatestFrameData {
        pad_live: false,
        ..frame(1)
    };
    let line = |value, tone| StatusRow {
        label: "Phone near",
        value,
        note: "",
        tone,
    };
    const SEVERAL: &str = "Several faces in view. Only one person at a time.";
    let (one, two) = (frame(1), frame(2));
    for (picture, lines, said, warns) in [
        (&refused, vec![], "Refused · 0.97", true),
        (&two, vec![], SEVERAL, true),
        (
            &one,
            vec![line("Ignored: Bluetooth is off", RowTone::Warning)],
            "Ignored: Bluetooth is off",
            true,
        ),
        (&one, vec![line("Refused", RowTone::Bad)], "Refused", true),
        (&one, vec![], "Live · 0.97", false),
        (&one, vec![line("Near", RowTone::Good)], "Near", false),
        (&frame(0), vec![], "No face in view", false),
    ] {
        let mut page = Live::new(Some(picture), NOBODY);
        page.lines = lines;
        page.draw();
        assert!((page.bench.strength(said) - 1.0).abs() < 1e-6, "at rest");
        for at in [0.05, 0.4] {
            page.bench.veil = Veil::coming(at);
            page.draw();
            if warns {
                assert!((page.bench.strength(said) - 1.0).abs() < 1e-6, "{said}");
            } else {
                let there = page.bench.says(said);
                assert!(!there || page.bench.strength(said) < 0.5, "{said}");
            }
        }
        page.bench.veil = Veil::going(1.0);
        let (bench, mut add) = page.parts();
        bench.show(|leaving| {
            leaving.ui.disable();
            add(leaving)
        });
        assert!(!bench.says(said), "{said} stays on the page that arrives");
    }
}

/// A frame of one live face, the `at`-th of the camera, with its likeness to `name`.
fn compared(at: u64, name: &'static str, score: f32) -> (LatestFrameData, Comparison<'static>) {
    let frame = LatestFrameData {
        sequence: at,
        ..frame(1)
    };
    let with = Comparison::With {
        name,
        score: Some(score),
        threshold: 0.36,
    };
    (frame, with)
}

/// The corners of the relief on the score tile.
fn relief(page: &Live<'_>) -> Vec<egui::Pos2> {
    let window = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), DESIGN.into());
    let tile = Grid::new(window, 0.0).live(live::ROWS).get(2).expand(1.0);
    let shapes = page.bench.shapes().iter();
    let meshes = shapes.filter_map(|clipped| match &clipped.shape {
        egui::Shape::Mesh(mesh) if tile.contains_rect(mesh.calc_bounds()) => Some(mesh),
        _ => None,
    });
    meshes
        .flat_map(|mesh| mesh.vertices.iter().map(|corner| corner.pos))
        .collect()
}

/// DUI14: another page was shown meanwhile, and somebody else sits down. From the first frame the tile
/// is the one of a page that never saw the person before: figure, verdict and relief.
#[test]
fn test_dui14_live_comes_back_without_a_trace_of_the_person_before() {
    let before: Vec<_> = (1..=120).map(|at| compared(at, "alice", 0.91)).collect();
    let (after, with) = compared(500, "alice", 0.04);
    for prefs in [MotionPrefs::REDUCED, MotionPrefs::FULL] {
        let mut page = Live::moving(None, NOBODY, prefs);
        for (frame, with) in &before {
            (page.frame, page.with) = (Some(frame), *with);
            page.draw();
        }
        assert!(page.bench.says("91"), "{}", page.bench.said());
        for _ in 0..30 {
            page.bench.show(|_| ());
        }
        (page.frame, page.with) = (Some(&after), with);
        page.draw();
        assert!(page.bench.says("4"), "{}", page.bench.said());
        assert!(!page.bench.says("91"), "{}", page.bench.said());

        let mut first = Live::moving(None, NOBODY, prefs);
        for _ in 0..150 {
            first.draw();
        }
        (first.frame, first.with) = (Some(&after), with);
        first.draw();
        // Where nothing was before, the tile fades in: the drawings are compared once it is there.
        for _ in 0..20 {
            page.draw();
            first.draw();
        }
        assert!(!relief(&page).is_empty());
        assert_eq!(relief(&page), relief(&first), "a curve is left");
    }
}

/// DUI14: the number beside a verdict is of the same comparison: the liveness is never shown as a
/// likeness, nor the likeness with one person as the one with another.
#[test]
fn test_dui14_another_comparison_starts_with_its_own_number() {
    let live: Vec<_> = (1..=30).map(|at| compared(at, "alice", 0.55).0).collect();
    let (alice, with_alice) = compared(31, "alice", 0.55);
    let (bob, with_bob) = compared(32, "bob", 0.12);
    let mut page = Live::new(None, NOBODY);
    for frame in &live {
        page.frame = Some(frame);
        page.draw();
    }
    assert!(page.bench.says("97"), "{}", page.bench.said());
    (page.frame, page.with) = (Some(&alice), with_alice);
    page.draw();
    assert!(page.bench.says("55"), "{}", page.bench.said());
    (page.frame, page.with) = (Some(&bob), with_bob);
    page.draw();
    assert!(page.bench.says("12"), "{}", page.bench.said());
    (page.frame, page.with) = (Some(&live[0]), NOBODY);
    page.draw();
    assert!(page.bench.says("97"), "{}", page.bench.said());
}

/// DUI87: a profile of an older model does not open anything any more: it is said at full strength while
/// the page still arrives.
#[test]
fn test_dui87_an_older_profile_is_at_full_strength_while_live_arrives() {
    let one = frame(1);
    let mut page = Live::new(Some(&one), Comparison::Older { name: "alice" });
    page.bench.veil = Veil::coming(0.05);
    page.draw();
    for said in [
        "Enroll again",
        "The profile of alice was made with an older model.",
    ] {
        assert!((page.bench.strength(said) - 1.0).abs() < 1e-6, "{said}");
    }
}

/// The value next to `label` in the list of the analysis.
fn value(bench: &Bench, label: &str) -> String {
    let row = bench.place(label);
    let (text, _) = bench
        .words()
        .into_iter()
        .filter(|(text, at)| {
            text != label && at.min.x > row.max.x && (at.center().y - row.center().y).abs() < 4.0
        })
        .max_by(|(_, a), (_, b)| a.max.x.total_cmp(&b.max.x))
        .unwrap_or_else(|| panic!("no value next to {label}:\n{}", bench.said()));
    text
}

/// The numbers are the ones of the frame just analysed; what it does not say is a dash.
#[test]
fn test_dui44_the_analysis_shows_real_readings_or_a_dash() {
    let refused = LatestFrameData {
        pad_result: Some(PadResult::new(false, 0.12, None)),
        pad_live: false,
        ..frame(1)
    };
    let failed = LatestFrameData {
        failed: true,
        pipeline_latency_ms: None,
        ..frame(0)
    };
    let unsure = LatestFrameData {
        pad_result: None,
        pad_live: false,
        ..frame(1)
    };
    let slow = LatestFrameData {
        fps: None,
        pipeline_latency_ms: None,
        ..frame(1)
    };
    // Faces, Detection, Liveness, Analysis time, Frame rate, Picture.
    let cases: [(Option<&LatestFrameData>, [&str; 6]); 8] = [
        (
            Some(&frame(1)),
            [
                "1",
                "98.1 %",
                "Live · 0.97",
                "25 ms",
                "30 per second",
                "320 × 180",
            ],
        ),
        (
            Some(&refused),
            [
                "1",
                "98.1 %",
                "Refused · 0.12",
                "25 ms",
                "30 per second",
                "320 × 180",
            ],
        ),
        (
            Some(&unsure),
            ["1", "98.1 %", "—", "25 ms", "30 per second", "320 × 180"],
        ),
        (
            Some(&frame(3)),
            ["3", "98.1 %", "—", "25 ms", "30 per second", "320 × 180"],
        ),
        (
            Some(&frame(0)),
            ["0", "—", "—", "25 ms", "30 per second", "320 × 180"],
        ),
        (
            Some(&failed),
            ["—", "—", "—", "—", "30 per second", "320 × 180"],
        ),
        (
            Some(&slow),
            ["1", "98.1 %", "Live · 0.97", "—", "—", "320 × 180"],
        ),
        (None, ["—"; 6]),
    ];
    let labels = [
        "Faces",
        "Detection",
        "Liveness",
        "Analysis time",
        "Frame rate",
        "Picture",
    ];
    for (frame, values) in cases {
        let page = Live::new(frame, NOBODY);
        for (label, expected) in labels.into_iter().zip(values) {
            assert_eq!(value(&page.bench, label), expected, "{label}");
        }
    }
}

/// The score is written with its person and its word, and goes the moment the face goes.
#[test]
fn test_dui45_the_score_belongs_to_the_face_in_view() {
    let with = |score| Comparison::With {
        name: "alice",
        score: Some(score),
        threshold: 0.5,
    };
    let alone = frame(1);
    let photo = LatestFrameData {
        pad_result: Some(PadResult::new(false, 0.12, None)),
        pad_live: false,
        ..frame(1)
    };
    for (seen, with, figure, word, label) in [
        (&alone, with(0.62), "62", "Recognized", "Match with alice"),
        // The threshold itself is enough, a hair under it is not.
        (&alone, with(0.5), "50", "Recognized", "Match with alice"),
        (&alone, with(0.4999), "50", "No match", "Match with alice"),
        (&alone, with(0.12), "12", "No match", "Match with alice"),
        (&alone, NOBODY, "97", "Live face", "Liveness"),
        (&photo, NOBODY, "12", "Not a live face", "Liveness"),
    ] {
        let mut page = Live::new(Some(seen), with);
        for text in [figure, "%", word, label] {
            assert!(page.bench.says(text), "{text}:\n{}", page.bench.said());
        }
        page.bench.picture(&format!("live-{word}-{figure}"));
        for word in ["Recognized", "No match", "Live face", "Not a live face"]
            .into_iter()
            .filter(|other| *other != word)
        {
            assert!(!page.bench.says(word), "{word} as well");
        }
        // Nobody, somebody else as well, or a picture that failed: nothing is left of it.
        let failed = LatestFrameData {
            failed: true,
            ..frame(1)
        };
        let (nobody, two) = (frame(0), frame(2));
        for gone in [None, Some(&nobody), Some(&two), Some(&failed)] {
            page.frame = Some(seen);
            page.draw();
            assert!(page.bench.says(figure));
            page.frame = gone;
            page.draw();
            assert!(!page.bench.says("Match with alice"));
            for text in [figure, "%", word] {
                assert!(!page.bench.says(text), "{text} is left");
            }
        }
    }
}

const BLACK: &str = "Black picture. Check the cover and the light of the camera.";

/// A picture of nobody, `share` pixels in a thousand at `luma` and the others almost black.
fn lit(luma: u8, share: usize) -> LatestFrameData {
    let pixels = 320 * 180;
    let mut rgb = [luma; 3].repeat(share.saturating_mul(pixels) / 1000);
    rgb.resize(pixels * 3, 3);
    LatestFrameData {
        rgb: Zeroizing::new(rgb),
        ..frame(0)
    }
}

/// DUI118: a picture with no light in it is said to be black. "No face in view" would send the person
/// in front of a camera that sees nothing.
#[test]
fn test_dui118_a_black_picture_is_said_to_be_black() {
    const NO_FACE: &str = "No face in view";
    // Black, the noise of a sensor and its hot pixels; then one lamp in the dark, and a dim room.
    for (picture, black) in [
        (lit(0, 1000), true),
        (lit(12, 1000), true),
        (lit(255, 5), true),
        (lit(255, 20), false),
        (lit(40, 1000), false),
    ] {
        let mut page = Live::new(Some(&picture), NOBODY);
        assert!(!page.bench.says(BLACK), "one picture proves nothing");
        for _ in 0..25 {
            page.draw();
        }
        assert_eq!(page.bench.says(BLACK), black);
        assert_eq!(page.bench.says(NO_FACE), !black);
        if black {
            page.bench.veil = Veil::coming(0.05);
            page.draw();
            assert!((page.bench.strength(BLACK) - 1.0).abs() < 1e-6, "a warning");
            // A camera that stopped says nothing of the light any more.
            for _ in 0..60 {
                page.draw();
            }
            assert!(!page.bench.says(BLACK));
        }
    }
    // A face that was found says more than the light.
    let found = LatestFrameData {
        rgb: Zeroizing::new(vec![0; 320 * 180 * 3]),
        ..frame(1)
    };
    let mut page = Live::new(Some(&found), NOBODY);
    for _ in 0..25 {
        page.draw();
    }
    assert!(!page.bench.says(BLACK));
}

/// DUI118: a camera that gives one black picture after the other is said to, and a black picture after
/// a pause of ten seconds proves nothing yet.
#[test]
fn test_dui118_black_pictures_in_a_row_are_said_to_be_black() {
    let pictures: Vec<LatestFrameData> = (0..30)
        .map(|sequence| LatestFrameData {
            sequence,
            ..lit(3, 1000)
        })
        .collect();
    let mut page = Live::new(Some(&pictures[0]), NOBODY);
    for picture in &pictures[..29] {
        page.frame = Some(picture);
        page.draw();
    }
    assert!(page.bench.says(BLACK));
    page.bench.time += 10.0;
    page.frame = Some(&pictures[29]);
    page.draw();
    assert!(!page.bench.says(BLACK));
}

/// DUI118: an infrared light may light every other picture only. That camera works, and is never said
/// to be black.
#[test]
fn test_dui118_a_light_that_blinks_is_not_a_black_picture() {
    let pictures: Vec<LatestFrameData> = (0..60)
        .map(|sequence| LatestFrameData {
            sequence,
            ..lit(if sequence % 2 == 0 { 0 } else { 90 }, 1000)
        })
        .collect();
    let mut page = Live::new(Some(&pictures[0]), NOBODY);
    for picture in &pictures {
        page.frame = Some(picture);
        for _ in 0..2 {
            page.draw();
            assert!(!page.bench.says(BLACK));
        }
    }
}

/// What is said over the picture, and why there is none, with the way out.
#[test]
fn test_dui46_the_picture_says_what_is_wrong_and_offers_the_way_out() {
    const PAUSED: &str = "Service paused. This PC unlocks with a password only.";
    const NO_FACE: &str = "No face in view";
    const SEVERAL: &str = "Several faces in view. Only one person at a time.";
    for (faces, said) in [
        (0, Some(NO_FACE)),
        (1, None),
        (2, Some(SEVERAL)),
        (3, Some(SEVERAL)),
    ] {
        let frame = frame(faces);
        let mut page = Live::new(Some(&frame), NOBODY);
        for text in [NO_FACE, SEVERAL] {
            assert_eq!(page.bench.says(text), said == Some(text), "{faces}: {text}");
        }
        assert!(!page.bench.says(PAUSED));
        page.paused = true;
        page.draw();
        assert!(page.bench.says(PAUSED));
        assert_eq!(page.click("Resume"), Some(Ask::Resume));
    }

    let blocked = |reason, trying| Absence::Blocked { reason, trying };
    let error = |kind| Absence::Status(CameraStatus::Error { kind, failures: 4 });
    let again = ("Try again", Ask::TryCamera);
    let settings = ("Camera settings", Ask::CameraSettings);
    let add = "sudo soos-admin add-user $USER";
    let copy = ("Copy command", Ask::Copy(add.to_owned()));
    let unreachable = CameraBlockReason::DaemonUnreachable;
    let limited = CameraBlockReason::PreviewUnavailable(IpcPreviewError::RateLimited);
    let closed = CameraBlockReason::PreviewUnavailable(IpcPreviewError::Unauthorized);
    let malformed = CameraBlockReason::PreviewUnavailable(IpcPreviewError::Protocol);
    type Case<'a> = (Absence, &'a str, &'a str, Vec<(&'a str, Ask)>);
    let cases: Vec<Case<'_>> = vec![
        (
            error(CameraErrorKind::DeviceBusy),
            "Camera is busy",
            "Another application is using it. Close it, or pick another camera. soos tries again by itself. 4 tries so far.",
            vec![again.clone(), settings.clone()],
        ),
        (
            error(CameraErrorKind::DeviceNotFound),
            "No camera found",
            "Plug in a colour camera, or check that it is allowed in the BIOS of this PC. Infrared cameras are not used. soos tries again by itself. 4 tries so far.",
            vec![again.clone(), settings.clone()],
        ),
        (
            error(CameraErrorKind::NotColour),
            "Not a colour camera",
            "Infrared cameras are not used for face unlock. Pick a colour camera. Until then, your password works as usual. soos tries again by itself. 4 tries so far.",
            vec![again.clone(), settings.clone()],
        ),
        (
            blocked(closed, false),
            "Camera view is off for your account",
            "The service does not show the camera to this account, which does not change face unlock. You can allow the view in Settings, Camera.",
            vec![settings.clone()],
        ),
        (
            blocked(CameraBlockReason::PermissionDenied, false),
            "This account cannot reach soos",
            "Run this command, then sign out and in again.",
            vec![copy],
        ),
        (
            blocked(malformed, false),
            "This app and the service do not match",
            "Install the same version of both, then open soos again.",
            vec![],
        ),
        (
            blocked(unreachable, true),
            "The service does not answer",
            "soos tries again for one minute.",
            vec![again.clone()],
        ),
        (
            blocked(limited, false),
            "The service does not answer",
            "soos stopped trying.",
            vec![again.clone()],
        ),
        (
            blocked(CameraBlockReason::HandingOver, true),
            "The service is starting",
            "The picture comes back by itself.",
            vec![],
        ),
        (
            blocked(CameraBlockReason::DirectOpenFailed, true),
            "The camera could not be opened",
            "soos tries again for one minute.",
            vec![again, settings],
        ),
        (
            Absence::OwnerUnknown,
            "The camera stays off",
            "soos cannot tell whether the service is using it. Open soos again.",
            vec![],
        ),
        (
            Absence::NotStarted,
            "The camera view could not start",
            "Open soos again.",
            vec![],
        ),
    ];
    let offers = ["Try again", "Camera settings", "Copy command"];
    for (absence, title, text, buttons) in cases {
        let mut page = Live::new(None, NOBODY);
        page.card = card(&absence);
        page.draw();
        assert!(page.bench.says(title), "{title}:\n{}", page.bench.said());
        assert!(page.bench.says(text), "{title}:\n{}", page.bench.said());
        for offer in offers {
            let wanted = buttons.iter().find(|(name, _)| *name == offer);
            assert_eq!(page.bench.says(offer), wanted.is_some(), "{title}: {offer}");
            if let Some((name, ask)) = wanted {
                assert_eq!(page.click(name).as_ref(), Some(ask), "{title}: {name}");
            }
        }
        // The words of the documentation stay one click away.
        if let Some(details) = page.card.details.clone() {
            assert!(!page.bench.says(&details));
            assert_eq!(page.click("Details"), Some(Ask::CameraDetails));
        }
    }
}

/// Every button of the page asks for exactly one thing.
#[test]
fn test_dui47_layers_and_comparison_ask_for_one_thing() {
    let one = frame(1);
    let mut page = Live::new(Some(&one), NOBODY);
    for (layer, name) in live::LAYERS {
        assert_eq!(page.click(name), Some(Ask::Layer(layer)), "{name}");
    }
    let mut layers = Layers::default();
    layers.toggle(Layer::Aligned);
    layers.toggle(Layer::FaceBox);
    assert_eq!(layers.0, [false, true, false, true]);

    // The list says why it is empty, and offers nobody.
    assert_eq!(page.click("Compare with"), None);
    page.draw();
    assert!(
        page.bench.says("No one is enrolled yet"),
        "{}",
        page.bench.said()
    );

    let mut page = Live::new(Some(&one), NOBODY);
    page.people = vec![person(1000, "alice"), person(1001, "bob")];
    page.with = Comparison::With {
        name: "alice",
        score: Some(0.7),
        threshold: 0.5,
    };
    page.draw();
    assert_eq!(page.click("Compare with alice"), None, "the list opens");
    page.draw();
    assert_eq!(page.click("Compare with bob"), Some(Ask::Compare(1001)));
}

/// DUI113: after a second without a new picture nothing on the page is a reading any more: the values are
/// dashes and the box leaves the face. The next picture brings them back.
#[test]
fn test_dui113_a_camera_that_stopped_gives_no_reading() {
    let mut one = frame(1);
    let mut page = Bench::new(DESIGN, MotionPrefs::REDUCED);
    let (mut score, mut head) = (Score::default(), Head::default());
    let card = card(&Absence::NotStarted);
    let mut show = |frame: &LatestFrameData| {
        let view = View {
            feed: Feed {
                picture: Some((frame, egui::TextureId::default())),
                card: &card,
                details: false,
                paused: false,
                busy: false,
            },
            aligned: None,
            layers: Layers::default(),
            with: NOBODY,
            people: &[],
            lines: &[],
        };
        page.show(|page| live::show(page, &view, &mut score, &mut head));
        let read = page.says("30 per second") && page.says("98.1 %") && page.says("Live · 0.97");
        let hidden = page.words().iter().filter(|(text, _)| text == "—").count();
        (read, hidden, page.repaint)
    };
    let (read, _, _) = show(&one);
    assert!(read);
    for _ in 0..50 {
        let (read, _, repaint) = show(&one);
        assert!(read && repaint < Duration::from_secs(1), "{repaint:?}");
    }
    for _ in 0..20 {
        show(&one);
    }
    let (read, hidden, _) = show(&one);
    assert!(!read);
    assert_eq!(hidden, live::ROWS);
    one.sequence += 1;
    assert!(show(&one).0, "a new picture brings them back");
}

/// Without a face or with a refused one, the words of the last picture are no reading either once the
/// camera stopped.
#[test]
fn test_dui113_the_last_verdict_ends_with_the_camera() {
    let empty = LatestFrameData {
        detections: Vec::new(),
        pad_result: None,
        ..frame(1)
    };
    let refused = LatestFrameData {
        pad_live: false,
        ..frame(1)
    };
    let alice = Comparison::With {
        name: "alice",
        score: Some(0.6),
        threshold: 0.5,
    };
    let card = card(&Absence::NotStarted);
    for (frame, with, words) in [
        (empty, NOBODY, "Waiting for a face."),
        (refused, alice, "This is not a live face."),
    ] {
        let mut page = Bench::new(DESIGN, MotionPrefs::REDUCED);
        let (mut score, mut head) = (Score::default(), Head::default());
        let view = View {
            feed: Feed {
                picture: Some((&frame, egui::TextureId::default())),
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
        page.show(|page| live::show(page, &view, &mut score, &mut head));
        assert!(page.says(words));
        for _ in 0..70 {
            page.show(|page| live::show(page, &view, &mut score, &mut head));
        }
        assert!(!page.says(words), "{words}");
        assert!(page.says("No new picture from the camera."));
    }
}

/// The start-up ends at once for a camera with a problem, not for one that rests while no page shows it.
#[test]
fn test_dui73_a_resting_camera_is_no_problem() {
    for calm in [
        CameraStatus::Suspended,
        CameraStatus::Starting,
        CameraStatus::Ready,
    ] {
        assert!(!Absence::Status(calm).is_problem(), "{calm:?}");
    }
    let busy = CameraStatus::Error {
        kind: CameraErrorKind::DeviceBusy,
        failures: 1,
    };
    for absence in [
        Absence::Status(CameraStatus::Stopped),
        Absence::Status(busy),
        Absence::OwnerUnknown,
        Absence::NotStarted,
    ] {
        assert!(absence.is_problem(), "{absence:?}");
    }
}

/// The relief moves with the pictures of the camera. When none has come for a second the score goes with
/// it, and the page asks for nothing: a camera that stopped never looks alive.
#[test]
fn test_dui48_the_relief_stops_with_the_camera() {
    let mut one = frame(1);
    let mut page = Bench::new(DESIGN, MotionPrefs::FULL);
    let (mut score, mut head) = (Score::default(), Head::default());
    let card = card(&Absence::NotStarted);
    let mut show = |frame: &LatestFrameData| {
        let view = View {
            feed: Feed {
                picture: Some((frame, egui::TextureId::default())),
                card: &card,
                details: false,
                paused: false,
                busy: false,
            },
            aligned: None,
            layers: Layers::default(),
            with: Comparison::With {
                name: "alice",
                score: Some(0.6),
                threshold: 0.5,
            },
            people: &[],
            lines: &[],
        };
        page.show(|page| live::show(page, &view, &mut score, &mut head));
        (
            page.repaint,
            page.says("60") && page.says("Recognized"),
            page.says("No reading"),
        )
    };
    // Two seconds of camera, one picture out of two frames.
    for tick in 0..120 {
        one.sequence += u64::from(tick % 2 == 0);
        let (repaint, score, _) = show(&one);
        assert_eq!(repaint, Duration::ZERO, "it moves (frame {tick})");
        assert!(score);
    }
    // Then nothing new: for a second the last reading stands, then only the slow light is left.
    for tick in 0..50 {
        let (_, score, none) = show(&one);
        assert!(score && !none, "frame {tick}");
    }
    let mut last = (Duration::ZERO, true, false);
    for _ in 0..30 {
        last = show(&one);
    }
    let (repaint, score, none) = last;
    assert!(repaint > Duration::from_millis(20), "it moves: {repaint:?}");
    assert!(!score && none, "a score of a second ago is not a score");
    one.sequence += 1;
    let (repaint, score, none) = show(&one);
    assert_eq!(repaint, Duration::ZERO, "a new picture brings it back");
    assert!(score && !none);
}

/// The head is the dearest drawing of the page: it is computed when the head turns or its tile changes,
/// and never for a window that is only painted again (matrix DUI28).
#[test]
fn test_dui28_a_head_that_does_not_move_is_not_computed_again() {
    let mesh = |page: &Live<'_>| {
        let mut meshes = page.bench.shapes().iter().filter_map(|s| match &s.shape {
            egui::Shape::Mesh(mesh) if mesh.vertices.len() > 3_000 => Some(Arc::clone(mesh)),
            _ => None,
        });
        // The background comes first.
        meshes.next_back().unwrap()
    };
    let at = |yaw: f32| LatestFrameData {
        pose: Some(soos_vision::pose::HeadPose {
            yaw,
            pitch: 2.0,
            roll: 1.0,
        }),
        ..frame(1)
    };
    let (one, other) = (at(5.0), at(20.0));
    let mut page = Live::new(Some(&one), NOBODY);
    let first = mesh(&page);
    page.draw();
    assert!(Arc::ptr_eq(&first, &mesh(&page)), "nothing changed");

    page.frame = Some(&other);
    page.draw();
    assert!(first.vertices != mesh(&page).vertices, "the head turned");

    // Another window: the same head as in a page that never knew the first one.
    page.bench = Bench::new([900.0, 600.0], MotionPrefs::REDUCED);
    page.draw();
    page.draw();
    let mut fresh = Live::new(Some(&other), NOBODY);
    fresh.bench = Bench::new([900.0, 600.0], MotionPrefs::REDUCED);
    fresh.draw();
    fresh.draw();
    assert!(mesh(&fresh).vertices == mesh(&page).vertices);
}

/// DUI132: the edge of the drawn phone, at rest, covers no word of Live in any window.
#[test]
fn test_dui132_the_edge_of_the_phone_covers_no_word() {
    use soos_gui::interface::phone::{self, View as PhoneView};

    let frame = frame(1);
    let with = Comparison::With {
        name: "alice",
        score: Some(0.83),
        threshold: 0.5,
    };
    let mut read = crate::common::reading::reading("", "rp_id = \"x\"\n");
    read.phones = Some(Vec::new());
    for size in [DESIGN, [900.0, 600.0], [1280.0, 640.0], [1024.0, 768.0]] {
        let mut page = Live::new(Some(&frame), with);
        page.bench = Bench::new(size, MotionPrefs::REDUCED);
        (page.score, page.head) = Default::default();
        let zone = soos_gui::local_time::Zone::default();
        let mut state = phone::State::default();
        let mut edge = egui::Rect::NOTHING;
        for _ in 0..3 {
            let (bench, mut add) = page.parts();
            bench.show(|page| {
                let grid = page.grid;
                add(page);
                let view = PhoneView {
                    reading: Some(&read),
                    zone: &zone,
                    code: None,
                    busy: false,
                    free: true,
                    corner: egui::pos2(grid.body.max.x, grid.window.max.y),
                };
                edge = egui::Rect::from_min_max(
                    view.corner - egui::vec2(375.0, 78.0) * grid.unit.text,
                    view.corner,
                );
                phone::show(page.ui.ctx(), grid.unit, &view, &mut state);
            });
        }
        page.bench.picture(&format!("dui132-live-{}", size[0]));
        for (word, place) in page.bench.words() {
            let its_own = word == "Link a phone";
            assert!(its_own || !place.intersects(edge), "{word} in {size:?}");
        }
    }
}
