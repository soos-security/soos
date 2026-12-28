//! The start-up "Orgue" on the interface (GitHub #920, matrix DUI70 to DUI73): the tiles arrive, a
//! warning does not wait, the state of the service is true, and nothing jumps at the end.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::float_cmp,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions and exact values"
)]

use eframe::egui::{self, Rect, Shape};
use soos_gui::app::AppTab;
use soos_gui::daemon_control::DaemonState;
use soos_gui::interface::camera::{card, Absence};
use soos_gui::interface::feed::Feed;
use soos_gui::interface::head::Head;
use soos_gui::interface::live::{self, Comparison, Layers, Score, View};
use soos_gui::interface::shell::{self, Page, Service};
use soos_gui::motion::MotionPrefs;
use soos_gui::reveal::{RevealDriver, RevealPhase};
use soos_gui::state::LatestFrameData;
use soos_gui::theme;
use zeroize::Zeroizing;

use crate::common::page_bench::{Bench, DESIGN};

/// The Live page and the bar, from the first frame of the start-up.
struct Start {
    bench: Bench,
    state: DaemonState,
    frame: LatestFrameData,
    score: Score,
    head: Head,
}

impl Start {
    fn new(state: DaemonState) -> Self {
        let mut bench = Bench::new(DESIGN, MotionPrefs::FULL);
        bench.start = Some(RevealDriver::new());
        Self {
            bench,
            state,
            frame: LatestFrameData {
                rgb: Zeroizing::new([190, 200, 214].repeat(320 * 180)),
                width: 320,
                height: 180,
                detections: Vec::new(),
                pad_result: None,
                pad_live: false,
                pad_threshold: 0.85,
                pose: None,
                aligned_crop: None,
                quality_rejection: None,
                failed: false,
                pipeline_latency_ms: Some(25.0),
                fps: Some(30.0),
                sequence: 7,
            },
            score: Score::default(),
            head: Head::default(),
        }
    }

    fn at(&self) -> Option<f32> {
        self.bench.start.as_ref().unwrap().at()
    }

    fn draw(&mut self) {
        // The camera gives a new picture each time.
        self.frame.sequence += 1;
        let card = card(&Absence::NotStarted);
        let view = View {
            feed: Feed {
                picture: Some((&self.frame, egui::TextureId::default())),
                card: &card,
                details: false,
                paused: self.state == DaemonState::Inactive,
                busy: false,
            },
            aligned: None,
            layers: Layers::default(),
            with: Comparison::Nothing {
                why: "No one is enrolled yet",
            },
            people: &[],
            lines: &[],
        };
        let service = Service {
            state: self.state,
            busy: false,
            paused_here: false,
            face: None,
            lost: None,
            absence_lock: None,
        };
        let (score, head) = (&mut self.score, &mut self.head);
        self.bench.show(|page: &mut Page<'_>| {
            let _ = live::show(page, &view, score, head);
            let (grid, opening) = (page.grid, page.opening);
            let _ = shell::bar(page.ui, &grid, AppTab::LiveInspection, &service, opening);
        });
    }

    /// Plays until `at` seconds after the start.
    fn play(&mut self, at: f32) {
        while self.at().is_none_or(|now| now < at) {
            self.draw();
        }
    }
}

/// Every shape of the last frame, out of its groups.
fn painted(bench: &Bench) -> Vec<Shape> {
    fn walk(shape: &Shape, out: &mut Vec<Shape>) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, out)),
            other => out.push(other.clone()),
        }
    }
    let mut out = Vec::new();
    for clipped in bench.shapes() {
        walk(&clipped.shape, &mut out);
    }
    out
}

/// Pictures for the eye at the moments of the approved ones, when they are asked for; and each tile
/// and the bar come in their turn.
#[test]
fn test_dui70_the_interface_arrives_in_its_order() {
    let mut start = Start::new(DaemonState::Active);
    let mut first = [None; 4];
    let names = ["No face in view", "Analysis", "No comparison", "Live"];
    for at in [
        6.6, 6.9, 7.2, 7.5, 7.7, 7.8, 7.9, 8.0, 8.1, 8.2, 8.35, 8.5, 8.7, 8.9, 9.1, 9.3, 9.6, 9.9,
    ] {
        while start.at().is_none_or(|now| now < at) {
            start.draw();
            for (first, name) in first.iter_mut().zip(names) {
                if first.is_none() && start.bench.says(name) {
                    *first = start.at();
                }
            }
        }
        start.bench.picture(&format!("open-T{at:05.2}"));
    }
    let [picture, analysis, score, bar] = first.map(Option::unwrap);
    assert!(
        picture > 8.9 && picture < 9.1,
        "the large tile first: {picture}"
    );
    assert!(
        analysis > picture && analysis < 9.3,
        "then the column: {analysis}"
    );
    assert_eq!(analysis, score, "the tiles of one column together");
    assert!(bar > 8.6 && bar < 8.65, "the bar comes down at 8.6: {bar}");
}

/// Nothing jumps when the start-up gives the window back: neither a place nor a colour.
#[test]
fn test_dui71_the_end_of_the_start_up_is_the_page_at_rest() {
    let mut start = Start::new(DaemonState::Active);
    start.bench.scale = 1.0;
    start.play(9.5);
    let textures = start.bench.ctx.tex_manager().read().num_allocated();
    let mut last = Vec::new();
    while start.at().is_some() {
        last = start.bench.words();
        start.draw();
    }
    let before = last;
    assert!(before.len() > 15, "{}", start.bench.said());
    let after = start.bench.words();
    assert_eq!(before.len(), after.len());
    for ((said, place), (word, at_rest)) in before.iter().zip(&after) {
        assert_eq!(said, word);
        assert!(
            place.min.distance(at_rest.min) < 0.5,
            "{said} jumps from {place:?} to {at_rest:?}"
        );
    }

    // The colours: the last picture of the start-up next to the first one after it.
    let mut start = Start::new(DaemonState::Active);
    start.bench.scale = 1.0;
    start.play(9.98);
    let before = start.bench.image();
    while start.at().is_some() {
        start.draw();
    }
    let after = start.bench.image();
    let far = before
        .pixels
        .iter()
        .zip(&after.pixels)
        .filter(|(a, b)| a.abs_diff(**b) > 6)
        .count();
    assert!(
        far * 500 < before.pixels.len(),
        "{far} of {} values jump",
        before.pixels.len()
    );
    assert!(
        start.bench.ctx.tex_manager().read().num_allocated() < textures,
        "the two masks of the logo are gone"
    );
}

/// A service that is stopped or not known never looks active, and its warning is whole at its place
/// from the first frame on.
#[test]
fn test_dui72_the_state_of_the_service_is_true_all_along() {
    const PAUSED: &str = "Service paused. This PC unlocks with a password only.";
    for state in [
        DaemonState::Active,
        DaemonState::Inactive,
        DaemonState::Unknown,
    ] {
        let mut start = Start::new(state);
        let mut seen = false;
        let mut place: Option<Rect> = None;
        start.draw();
        while start.at().is_some() {
            let shapes = painted(&start.bench);
            let green =
                |shape: &Shape| matches!(shape, Shape::Rect(r) if r.fill == theme::LINE_ACTIVE);
            let lit = shapes.iter().any(green);
            assert!(
                !lit || state == DaemonState::Active,
                "{state:?} looks active"
            );
            seen |= lit;
            assert_eq!(start.bench.says(PAUSED), state == DaemonState::Inactive);
            if state == DaemonState::Inactive {
                let now = start.bench.place(PAUSED);
                assert_eq!(*place.get_or_insert(now), now, "the warning moves");
                let plate = shapes.iter().any(
                    |s| matches!(s, Shape::Rect(r) if r.fill == theme::DARK && r.rect.contains_rect(now)),
                );
                assert!(plate, "the warning is not whole at {:?}", start.at());
            }
            start.draw();
        }
        assert_eq!(seen, state == DaemonState::Active, "the line was drawn");
    }
}

/// "Play now" plays it from its beginning, and it can be ended at any moment.
#[test]
fn test_dui73_the_start_up_can_be_played_again_and_ended() {
    let mut start = Start::new(DaemonState::Active);
    start.play(1.0);
    let driver = |start: &mut Start| start.bench.start.take().unwrap();
    let mut played = driver(&mut start);
    played.end();
    assert_eq!((played.phase(), played.at()), (RevealPhase::Finished, None));
    start.bench.start = Some(played);
    start.draw();
    let rest = painted(&start.bench).len();
    let mut again = driver(&mut start);
    again.play();
    assert_eq!(
        (again.phase(), again.at()),
        (RevealPhase::Running, Some(0.0))
    );
    start.bench.start = Some(again);
    start.play(2.0);
    assert!(start.at().is_some_and(|at| at < 2.1));
    while start.at().is_some() {
        start.draw();
    }
    start.draw();
    assert_eq!(painted(&start.bench).len(), rest, "the page as before");
}
