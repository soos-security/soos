//! The Live page (matrix DUI43 to DUI46): the words of every state, taken from the frame that was
//! just analysed and from nothing else.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::float_cmp,
    reason = "Contractual test suite utilizes direct assertions and exact values"
)]

use eframe::egui;
use soos_enrollment_cli::service::EnrolledUserSummary;
use soos_gui::interface::camera::{card, Absence, Card};
use soos_gui::interface::feed::Feed;
use soos_gui::interface::head::Head;
use soos_gui::interface::live::{self, Comparison, Layer, Layers, Score, Verdict, View};
use soos_gui::interface::shell::Page;
use soos_gui::interface::Ask;
use soos_gui::motion::MotionPrefs;
use soos_gui::state::LatestFrameData;
use soos_inference_ort::{BoundingBox, FaceDetection, PadResult};
use soos_vision::FaceQualityRejection;
use zeroize::Zeroizing;

use crate::page_bench::{Bench, DESIGN};

/// A frame with `faces` faces; one alone is judged live with 0.97 of 0.85.
fn frame(faces: u8) -> LatestFrameData {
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
    card: Card,
    paused: bool,
    score: Score,
    head: Head,
}

impl<'a> Live<'a> {
    fn new(frame: Option<&'a LatestFrameData>, with: Comparison<'a>) -> Self {
        let mut page = Self {
            bench: Bench::new(DESIGN, MotionPrefs::REDUCED),
            frame,
            with,
            people: Vec::new(),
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
            lines: &[],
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
    let nothing: [(Option<&LatestFrameData>, Comparison<'_>, &str, &str); 9] = [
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
