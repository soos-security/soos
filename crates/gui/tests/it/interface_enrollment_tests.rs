//! The Enrollment page (matrix DUI80 to DUI89): the words and the button of every state, a guidance
//! taken from the frame on screen and from nothing else, and no sample while nobody looks.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions and exact values"
)]

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use arc_swap::ArcSwapOption;
use eframe::egui::{self, Key};
use soos_camera_v4l::{CameraManager, Frame, PixelFormat};
use soos_enrollment_cli::guided_enrollment::{
    EnrollmentStep, EnrollmentStepFeedback as Feedback, GuidedEnrollmentSession,
};
use soos_gui::camera_mode::CameraBlockReason;
use soos_gui::enrollment_target::{system_uid_of, EnrollmentTarget, EnrollmentTargetError};
use soos_gui::interface::camera::{card, Absence, Card};
use soos_gui::interface::enrollment::{self, Organ, State, View};
use soos_gui::interface::feed::Feed;
use soos_gui::interface::head::Head;
use soos_gui::interface::live;
use soos_gui::interface::shell::{Face, Page, Shared, Veil};
use soos_gui::interface::stage::Stage;
use soos_gui::interface::Ask;
use soos_gui::motion::{self, MotionPrefs};
use soos_gui::state::{EnrollmentGuiState, EnrollmentPhase, LatestFrameData};
use soos_gui::worker::{
    guide_enrollment, new_guided_enrollment_session, spawn_vision_worker, EnrollmentReading,
    GuiEnrollmentFeedback, WorkerSharedInput,
};
use soos_inference_ort::{
    AttackType, BoundingBox, FaceDetection, MockEmbeddingExtractor, MockFaceDetector,
    MockPadDetector, PadResult, Point2f,
};
use soos_vision::pose::HeadPose;
use soos_vision::{FaceQualityRejection, VisionAnalysis, VisionPipeline, VisionPipelineConfig};
use zeroize::Zeroizing;

use crate::common::page_bench::{Bench, DESIGN};
use crate::common::{wait_until, SETTLE_TIMEOUT};

/// Number of the frame on screen.
const NOW: u64 = 7;

/// A frame with one live face in its middle.
fn frame() -> LatestFrameData {
    LatestFrameData {
        rgb: Zeroizing::new([190, 200, 214].repeat(320 * 240)),
        width: 320,
        height: 240,
        detections: vec![FaceDetection::new(
            BoundingBox::new(110.0, 60.0, 210.0, 180.0),
            0.981,
        )],
        pad_result: Some(PadResult::live(0.97)),
        pad_live: true,
        pad_threshold: 0.85,
        pose: None,
        aligned_crop: None,
        quality_rejection: None,
        failed: false,
        pipeline_latency_ms: Some(25.0),
        fps: Some(30.0),
        sequence: NOW,
    }
}

fn alice() -> EnrollmentTarget {
    EnrollmentTarget {
        uid: 1000,
        username: "alice".to_string(),
    }
}

/// What the session says of the frame on screen, with `taken` samples of 16.
fn said(taken: u8, feedback: Feedback) -> EnrollmentReading {
    let steps = [
        EnrollmentStep::Frontal,
        EnrollmentStep::TurnLeft,
        EnrollmentStep::TurnRight,
        EnrollmentStep::TiltUp,
        EnrollmentStep::Completed,
    ];
    EnrollmentReading {
        sequence: NOW,
        step: steps[usize::from(taken / 4)],
        taken,
        refusals: 0,
        stopped: false,
        feedback: Some(GuiEnrollmentFeedback::Step(feedback)),
    }
}

/// A session that repeated photos have ended.
fn stopped() -> EnrollmentReading {
    EnrollmentReading {
        refusals: 3,
        stopped: true,
        ..said(0, Feedback::SessionAborted)
    }
}

/// The page, drawn twice so that the layout has settled.
struct Enroll {
    bench: Bench,
    frame: Option<LatestFrameData>,
    enrollment: EnrollmentGuiState,
    card: Card,
    details: bool,
    paused: bool,
    busy: bool,
    developer: bool,
    unlocks: Option<Face>,
    testable: bool,
    organ: Organ,
    head: Head,
}

impl Enroll {
    fn sized(size: [f32; 2], phase: EnrollmentPhase, reading: Option<EnrollmentReading>) -> Self {
        let mut page = Self {
            bench: Bench::new(size, MotionPrefs::REDUCED),
            frame: Some(frame()),
            enrollment: EnrollmentGuiState {
                phase,
                target_username: "alice".to_string(),
                replacement_armed: None,
                resolved_target: Some(("alice".to_string(), Ok(alice()))),
                reading: reading.map(Arc::new),
            },
            card: card(&Absence::NotStarted),
            details: false,
            paused: false,
            busy: false,
            developer: false,
            unlocks: Some(Face::Alone),
            testable: false,
            organ: Organ::default(),
            head: Head::default(),
        };
        page.draw();
        page.draw();
        page
    }

    fn new(phase: EnrollmentPhase, reading: Option<EnrollmentReading>) -> Self {
        Self::sized(DESIGN, phase, reading)
    }

    /// The page after a change of what it is given.
    fn with(mut self, change: impl FnOnce(&mut Self)) -> Self {
        change(&mut self);
        self.draw();
        self.draw();
        self
    }

    /// The session has said something new.
    fn hear(&mut self, reading: EnrollmentReading) {
        self.enrollment.reading = Some(Arc::new(reading));
        self.draw();
    }

    fn draw(&mut self) {
        let (bench, mut add) = self.parts();
        bench.show(&mut add);
    }

    fn click(&mut self, text: &str) -> Option<Ask> {
        let (bench, add) = self.parts();
        bench.click(text, add)
    }

    fn key(&mut self, key: Key) -> Option<Ask> {
        let (bench, add) = self.parts();
        bench.key(key, add)
    }

    fn says(&self, text: &str) -> bool {
        self.bench.says(text)
    }

    #[track_caller]
    fn must_say(&self, texts: &[&str]) {
        for text in texts {
            assert!(
                self.says(text),
                "missing {text:?} in:\n{}",
                self.bench.said()
            );
        }
    }

    /// No word leaves the window, is cut, or touches another one.
    #[track_caller]
    fn must_fit(&self, name: &str) {
        let window = self.bench.ctx.content_rect();
        let seen = self.bench.seen();
        for (index, (text, part)) in seen.iter().enumerate() {
            let place = self.bench.place(text);
            assert!(window.contains_rect(place), "{name}: {text:?} leaves it");
            // Only the sentence under the field scrolls, when it needs more lines than it has.
            let scrolls = text.contains("is another name of") && part.height() > 12.0;
            let whole = part.contains_rect(place);
            assert!(whole || scrolls, "{name}: {text:?} is cut");
            for (other, over) in seen.iter().skip(index + 1) {
                let shared = part.intersect(*over);
                assert!(
                    shared.width() < 1.0 || shared.height() < 1.0,
                    "{name}: {text:?} touches {other:?}"
                );
            }
        }
    }

    fn parts(&mut self) -> (&mut Bench, impl FnMut(&mut Page<'_>) -> Option<Ask> + '_) {
        let view = View {
            feed: Feed {
                picture: self.frame.as_ref().map(|f| (f, egui::TextureId::default())),
                card: &self.card,
                details: self.details,
                paused: self.paused,
                busy: self.busy,
            },
            enrollment: &self.enrollment,
            developer: self.developer,
            unlocks: self.unlocks,
            testable: self.testable,
            rows: live::ROWS,
        };
        let (organ, head) = (&mut self.organ, &mut self.head);
        (&mut self.bench, move |page: &mut Page<'_>| {
            enrollment::show(page, &view, organ, head)
        })
    }
}

/// Every state, with the name of its approved picture.
fn states() -> [(&'static str, EnrollmentPhase, Option<EnrollmentReading>); 8] {
    let last = said(16, Feedback::AllStepsCompleted);
    let cause = "Another soos operation is using the profiles. Try again.";
    [
        ("enroll", EnrollmentPhase::Ready, None),
        (
            "enroll-running",
            EnrollmentPhase::Running,
            Some(said(9, Feedback::PromptTurnRight)),
        ),
        ("enroll-stopped", EnrollmentPhase::Running, Some(stopped())),
        (
            "enroll-captured",
            EnrollmentPhase::Running,
            Some(last.clone()),
        ),
        ("enroll-saving", EnrollmentPhase::Saving, Some(last.clone())),
        ("enroll-saved", EnrollmentPhase::Saved(alice()), None),
        (
            "enroll-not-saved",
            EnrollmentPhase::NotSaved(cause.to_string()),
            Some(last),
        ),
        (
            "enroll-guidance",
            EnrollmentPhase::Running,
            Some(said(12, Feedback::IdentityMismatch)),
        ),
    ]
}

// -------------------------------------------------------------------------------------------------
// The account
// -------------------------------------------------------------------------------------------------

#[test]
fn test_dui80_the_account_is_checked_under_the_field_before_anything_starts() {
    let refused = [
        (
            EnrollmentTargetError::EmptyUsername,
            "Type the name of the account to enroll",
        ),
        (
            EnrollmentTargetError::UnknownAccount("alice".to_string()),
            "No account with this name on this PC",
        ),
        (
            EnrollmentTargetError::Lookup("EIO".to_string()),
            "The accounts of this PC could not be read.",
        ),
        (
            EnrollmentTargetError::NotPrimaryName {
                typed: "ali".to_string(),
                primary: "alice".to_string(),
            },
            "ali is another name of alice. Type alice.",
        ),
        (
            EnrollmentTargetError::UnnamedUid(1000),
            "This user number has no account name.",
        ),
    ];
    let mut page = Enroll::new(EnrollmentPhase::Ready, None);
    page.must_say(&[
        "Enroll a face",
        "Four angles, about twenty seconds.",
        "Account on this PC",
        "alice",
        "Profile for alice, user 1000",
    ]);
    assert_eq!(page.click("Start"), Some(Ask::StartEnrollment));
    for (error, sentence) in refused {
        let mut page = Enroll::new(EnrollmentPhase::Ready, None)
            .with(|page| page.enrollment.resolved_target = Some(("alice".into(), Err(error))));
        page.must_say(&[sentence]);
        assert_eq!(page.click("Start"), None, "{sentence}");
    }
}

/// Several account services answer an error for a name they do not know (getpwnam_r(3)).
#[test]
fn test_dui80_an_unknown_name_is_not_a_broken_account_database() {
    assert_eq!(system_uid_of("root"), Ok(Some(0)));
    assert_eq!(system_uid_of("no such account"), Ok(None));
}

#[test]
fn test_dui80_the_name_can_change_until_a_session_starts_and_after_it_ends() {
    for (picture, phase, reading) in states() {
        let mut page = Enroll::new(phase, reading);
        let free = !State::of(&page.enrollment).locked();
        assert_eq!(
            free,
            matches!(picture, "enroll" | "enroll-stopped" | "enroll-saved"),
            "{picture}"
        );
        let _ = page.click("alice");
        let _ = page.key(Key::End);
        let typed = page.key(Key::Backspace);
        assert_eq!(
            typed,
            free.then(|| Ask::Account("alic".to_string())),
            "{picture}"
        );
    }
}

// -------------------------------------------------------------------------------------------------
// The states
// -------------------------------------------------------------------------------------------------

#[test]
fn test_dui81_every_state_says_its_words_and_offers_its_button() {
    let words: [&[&str]; 8] = [
        &["Center your face in the frame"],
        &["Turn slowly to the right", "3 of 4"],
        &[
            "Enrollment stopped",
            "A photo or a screen was shown several times. Nothing was kept.",
        ],
        &["All four angles are captured"],
        &["All four angles are captured"],
        &["You can now unlock this PC with your face"],
        &[
            "The profile was not saved",
            "Another soos operation is using the profiles. Try again.",
        ],
        &[
            "Only the person being enrolled may face the camera",
            "4 of 4",
        ],
    ];
    let buttons: [(&str, Option<Ask>); 8] = [
        ("Start", Some(Ask::StartEnrollment)),
        ("Cancel", Some(Ask::CancelEnrollment)),
        ("Start again", Some(Ask::StartEnrollment)),
        ("Save profile", Some(Ask::Save)),
        ("Save profile", None),
        ("Start", Some(Ask::StartEnrollment)),
        ("Save profile", Some(Ask::Save)),
        ("Cancel", Some(Ask::CancelEnrollment)),
    ];
    let all = ["Start", "Start again", "Save profile", "Test it live"];
    for (((picture, phase, reading), words), (button, ask)) in
        states().into_iter().zip(words).zip(buttons)
    {
        let mut page = Enroll::new(phase, reading);
        page.bench.picture(picture);
        page.must_say(words);
        page.must_say(&["Straight ahead", "To the left", "To the right", "Chin up"]);
        for other in all.iter().filter(|other| **other != button) {
            assert!(!page.says(other), "{picture} offers {other:?} too");
        }
        // The samples can be given up until they are written, and never while they are.
        let held = matches!(
            picture,
            "enroll-running" | "enroll-guidance" | "enroll-captured" | "enroll-not-saved"
        );
        assert_eq!(page.says("Cancel"), held, "{picture}");
        if held {
            assert_eq!(page.click("Cancel"), Some(Ask::CancelEnrollment));
        }
        assert_eq!(page.click(button), ask, "{picture}: {button}");
    }
}

#[test]
fn test_dui81_a_saved_profile_promises_only_what_it_gives() {
    const UNLOCKS: &str = "You can now unlock this PC with your face";
    let saved = || Enroll::new(EnrollmentPhase::Saved(alice()), None);
    let mut readable = saved().with(|page| page.testable = true);
    readable.must_say(&[UNLOCKS]);
    assert_eq!(readable.click("Test it live"), Some(Ask::TestLive(1000)));

    let developer = saved().with(|page| {
        page.testable = true;
        page.developer = true;
    });
    developer.must_say(&["Saved in the developer store. It does not unlock this PC."]);
    assert!(!developer.says(UNLOCKS));

    // Turned off, not used, not alone, or not known: the service is paused, or nobody has read whether it is on.
    for (unlocks, words) in [
        (Some(Face::Off), "Face unlock is turned off in Settings."),
        (
            Some(Face::Unused),
            "Your face is not used to unlock. The security key is.",
        ),
        (
            Some(Face::WithKey),
            "Your face now unlocks this PC, with your security key",
        ),
        (None, "alice is enrolled"),
    ] {
        let page = saved().with(|page| page.unlocks = unlocks);
        page.must_say(&[words]);
        assert!(!page.says(UNLOCKS));
    }
}

#[test]
fn test_dui81_no_second_administrator_prompt_can_be_asked_for() {
    let last = said(16, Feedback::AllStepsCompleted);
    let mut page = Enroll::new(EnrollmentPhase::Running, Some(last)).with(|page| page.busy = true);
    assert_eq!(page.click("Save profile"), None);
}

// -------------------------------------------------------------------------------------------------
// The guidance
// -------------------------------------------------------------------------------------------------

/// A camera that stopped sending pictures gives no guidance: what the last one said is over.
#[test]
fn test_dui82_a_camera_that_stopped_guides_nobody() {
    let reading = said(4, Feedback::PromptTurnLeft);
    let mut page = Enroll::new(EnrollmentPhase::Running, Some(reading));
    page.must_say(&["Turn slowly to the left"]);
    for _ in 0..70 {
        page.draw();
    }
    page.must_say(&["No reading", "No new picture from the camera."]);
    assert!(!page.says("Turn slowly to the left"));
    page.frame.as_mut().unwrap().sequence += 1;
    page.draw();
    assert!(!page.says("No reading"), "a new picture brings it back");
}

#[test]
fn test_dui82_each_feedback_has_the_words_that_help() {
    use EnrollmentStep::{Frontal, TiltUp, TurnLeft, TurnRight};
    let accepted = Feedback::SampleAccepted {
        step: TurnLeft,
        collected: 2,
        target: 4,
    };
    let next = Feedback::StepCompleted {
        next_step: TurnRight,
    };
    for (step, feedback, words) in [
        (Frontal, Feedback::PromptCenterFace, "Look straight ahead"),
        (
            TurnLeft,
            Feedback::PromptTurnLeft,
            "Turn slowly to the left",
        ),
        (
            TurnRight,
            Feedback::PromptTurnRight,
            "Turn slowly to the right",
        ),
        (TiltUp, Feedback::PromptTiltUp, "Raise your chin slightly"),
        (TurnRight, next, "Turn slowly to the right"),
        (TurnLeft, accepted, "Hold still"),
        (Frontal, Feedback::PromptHoldStill, "Hold still"),
        (Frontal, Feedback::InvalidEmbedding, "Hold still"),
        (
            TurnLeft,
            Feedback::PoseOutOfRange,
            "Turn your head back slightly",
        ),
        (
            TurnLeft,
            Feedback::IdentityMismatch,
            "Only the person being enrolled may face the camera",
        ),
    ] {
        let feedback = GuiEnrollmentFeedback::Step(feedback);
        assert_eq!(
            enrollment::guidance(step, Some(&feedback), true, None),
            words,
            "{feedback:?}"
        );
    }
    let step = GuiEnrollmentFeedback::Step;
    let off_center = step(Feedback::PromptCenterFace);
    for angle in [Frontal, TurnLeft, TiltUp] {
        assert_eq!(
            enrollment::guidance(angle, Some(&off_center), false, None),
            "Center your face in the frame"
        );
    }
    // The advice for a face that is too close used to be the one for a face that is too far.
    let unclear = step(Feedback::FaceQualityTooLow);
    for (why, words) in [
        (FaceQualityRejection::TooClose, "Move back a little"),
        (FaceQualityRejection::TooSmall, "Come closer and hold still"),
        (FaceQualityRejection::Blurred, "Come closer and hold still"),
        (FaceQualityRejection::InconsistentGeometry, "Hold still"),
        (FaceQualityRejection::NoColour, "Turn on more light"),
    ] {
        assert_eq!(
            enrollment::guidance(Frontal, Some(&unclear), true, Some(why)),
            words
        );
    }
    assert_eq!(
        enrollment::guidance(
            Frontal,
            Some(&GuiEnrollmentFeedback::OneFaceOnly),
            true,
            None
        ),
        "Only one person at a time"
    );
    // Nothing was said of this frame: the sentence of the angle, never an old complaint.
    for (step, words) in [
        (Frontal, "Look straight ahead"),
        (TurnLeft, "Turn slowly to the left"),
        (TurnRight, "Turn slowly to the right"),
        (TiltUp, "Raise your chin slightly"),
    ] {
        assert_eq!(enrollment::guidance(step, None, true, None), words);
        // Nobody is there: to look somewhere is not what helps.
        assert_eq!(
            enrollment::guidance(step, None, false, None),
            "Center your face in the frame"
        );
    }
}

#[test]
fn test_dui83_the_guidance_belongs_to_the_frame_on_screen() {
    let close = LatestFrameData {
        quality_rejection: Some(FaceQualityRejection::TooClose),
        ..frame()
    };
    let unclear = said(5, Feedback::FaceQualityTooLow);
    let mut page = Enroll::new(EnrollmentPhase::Running, Some(unclear.clone()))
        .with(|page| page.frame = Some(close));
    page.must_say(&["Move back a little", "2 of 4"]);

    // The next frame is on screen and the session has not said anything of it: the complaint
    // leaves, the samples stay.
    page.hear(EnrollmentReading {
        sequence: NOW - 1,
        ..unclear
    });
    assert!(!page.says("Move back a little"));
    page.must_say(&["Turn slowly to the left", "2 of 4"]);
    assert!(page
        .bench
        .names
        .contains(&"To the left: 1 of 4 samples".to_string()));

    // A session that has just started has nothing of the one before it.
    page.enrollment.reading = None;
    page.draw();
    page.must_say(&["Look straight ahead", "1 of 4"]);
}

#[test]
fn test_dui83_a_picture_that_could_not_be_analysed_gives_no_advice() {
    let failed = LatestFrameData {
        detections: Vec::new(),
        pad_result: None,
        failed: true,
        ..frame()
    };
    // The session was not given that frame: what it said last is of the one before.
    let before = EnrollmentReading {
        sequence: NOW - 1,
        ..said(5, Feedback::PromptTurnLeft)
    };
    let page =
        Enroll::new(EnrollmentPhase::Running, Some(before)).with(|page| page.frame = Some(failed));
    page.must_say(&["No reading", "This picture could not be analysed."]);
    assert!(!page.says("Center your face in the frame"));
    assert!(page
        .bench
        .names
        .contains(&"To the left: 1 of 4 samples".to_string()));
}

/// DUI118: nobody is asked to centre their face in front of a camera that sees nothing.
#[test]
fn test_dui118_a_black_picture_asks_for_light_and_not_for_a_face() {
    const BLACK: &str = "Black picture. Check the cover and the light of the camera.";
    let black = LatestFrameData {
        rgb: Zeroizing::new(vec![0; 320 * 240 * 3]),
        detections: Vec::new(),
        pad_result: None,
        sequence: NOW + 1,
        ..frame()
    };
    let wait = |page: &mut Enroll, frames| {
        for _ in 0..frames {
            page.draw();
        }
    };
    for (phase, reading) in [
        (EnrollmentPhase::Ready, None),
        (
            EnrollmentPhase::Running,
            Some(said(0, Feedback::PromptHoldStill)),
        ),
    ] {
        let mut page = Enroll::new(phase.clone(), reading.clone())
            .with(|page| page.frame = Some(black.clone()));
        wait(&mut page, 25);
        page.must_say(&[BLACK]);
        assert!(!page.says("Center your face in the frame"));
        assert!(!page.says("Hold still"));
        page.bench.veil = Veil::coming(0.05);
        page.draw();
        assert!((page.bench.strength(BLACK) - 1.0).abs() < 1e-6, "a warning");
        wait(&mut page, 60);
        assert!(!page.says(BLACK), "a camera that stopped");

        // A face that was found says more than the light.
        let mut page = Enroll::new(phase, reading).with(|page| {
            page.frame = Some(LatestFrameData {
                rgb: Zeroizing::new(vec![0; 320 * 240 * 3]),
                sequence: NOW + 1,
                ..frame()
            });
        });
        wait(&mut page, 25);
        assert!(!page.says(BLACK));
    }
}

/// DUI118, DUI84: a refusal stays readable when the person covers the camera right after it.
#[test]
fn test_dui118_a_black_picture_does_not_hide_a_refusal() {
    let mut page = Enroll::new(
        EnrollmentPhase::Running,
        Some(said(6, Feedback::PromptHoldStill)),
    );
    page.hear(EnrollmentReading {
        refusals: 1,
        ..said(4, Feedback::PromptTurnLeft)
    });
    page.frame = Some(LatestFrameData {
        rgb: Zeroizing::new(vec![0; 320 * 240 * 3]),
        detections: Vec::new(),
        pad_result: None,
        sequence: NOW + 1,
        ..frame()
    });
    for _ in 0..30 {
        page.draw();
        page.must_say(&["A live face is required"]);
    }
}

// -------------------------------------------------------------------------------------------------
// Refused pictures
// -------------------------------------------------------------------------------------------------

#[test]
fn test_dui84_a_refusal_can_be_read_and_the_session_waits_meanwhile() {
    let mut page = Enroll::new(
        EnrollmentPhase::Running,
        Some(said(6, Feedback::PromptHoldStill)),
    );
    assert_eq!(page.organ.seen.take(), Some(NOW));

    // The photo lasts one frame; what the page says of it does not depend on that frame.
    let after = EnrollmentReading {
        refusals: 1,
        ..said(4, Feedback::PromptTurnLeft)
    };
    page.hear(after.clone());
    let refusal = ["A live face is required", "Photos and screens are refused"];
    for _ in 0..60 {
        page.must_say(&refusal);
        assert!(!page.says("2 of 4"));
        assert_eq!(page.organ.seen.take(), None, "nothing is sampled meanwhile");
        page.draw();
    }
    page.bench.picture("enroll-photo");
    assert!(page.says("Cancel"), "the session goes on");
    for _ in 0..60 {
        page.draw();
    }
    page.frame.as_mut().unwrap().sequence += 1;
    page.draw();
    page.must_say(&["Turn slowly to the left", "2 of 4"]);
    assert!(!page.says(refusal[0]));
    assert_eq!(page.organ.seen.take(), Some(NOW + 1));

    // The refusal of a session that was cancelled says nothing of the next one.
    page.hear(EnrollmentReading {
        refusals: 2,
        ..after
    });
    page.must_say(&refusal);
    page.enrollment.reading = None;
    page.draw();
    page.must_say(&["Look straight ahead"]);
    assert!(!page.says(refusal[0]));
}

#[test]
fn test_dui85_dots_pipes_and_words_are_the_samples_of_the_session() {
    let rows = ["Straight ahead", "To the left", "To the right", "Chin up"];
    let empty = [0, 0, 0, 0];
    let full = [4, 4, 4, 4];
    let refused = EnrollmentReading {
        refusals: 1,
        ..said(4, Feedback::SpoofDetected)
    };
    for (phase, reading, dots) in [
        (EnrollmentPhase::Ready, None, empty),
        // A copy that is left of a session that has ended counts for nothing.
        (
            EnrollmentPhase::Ready,
            Some(said(9, Feedback::PromptHoldStill)),
            empty,
        ),
        (EnrollmentPhase::Running, None, empty),
        (
            EnrollmentPhase::Running,
            Some(said(9, Feedback::PromptHoldStill)),
            [4, 4, 1, 0],
        ),
        (EnrollmentPhase::Running, Some(refused), [4, 0, 0, 0]),
        (EnrollmentPhase::Running, Some(stopped()), empty),
        (
            EnrollmentPhase::Running,
            Some(said(16, Feedback::AllStepsCompleted)),
            full,
        ),
        (EnrollmentPhase::Saved(alice()), None, full),
    ] {
        let page = Enroll::new(phase, reading);
        let taken: u32 = dots.iter().sum();
        let mut names = vec![format!("{taken} of 16 samples")];
        names.extend(
            rows.iter()
                .zip(dots)
                .map(|(row, n)| format!("{row}: {n} of 4 samples")),
        );
        for name in names {
            assert!(
                page.bench.names.contains(&name),
                "missing {name:?} in {:#?}",
                page.bench.names
            );
        }
    }
}

// -------------------------------------------------------------------------------------------------
// Without a camera, in any window
// -------------------------------------------------------------------------------------------------

#[test]
fn test_dui86_without_a_camera_nothing_starts_and_nothing_said_is_lost() {
    let mut page = Enroll::new(EnrollmentPhase::Ready, None).with(|page| page.frame = None);
    page.must_say(&[
        "The camera view could not start",
        "Profile for alice, user 1000",
    ]);
    assert!(!page.says("Center your face in the frame"));
    assert_eq!(page.click("Start"), None);
    assert_eq!(page.organ.seen.take(), None);

    for (picture, words, button, ask) in [
        (
            "enroll-captured",
            "All four angles are captured",
            "Save profile",
            Some(Ask::Save),
        ),
        (
            "enroll-not-saved",
            "The profile was not saved",
            "Save profile",
            Some(Ask::Save),
        ),
        ("enroll-stopped", "Enrollment stopped", "Start again", None),
        (
            "enroll-saved",
            "You can now unlock this PC with your face",
            "Start",
            None,
        ),
    ] {
        let (_, phase, reading) = states()
            .into_iter()
            .find(|(name, ..)| *name == picture)
            .unwrap();
        // The smallest window, and the longest cause there is, open.
        let mut page = Enroll::sized([900.0, 600.0], phase, reading).with(|page| {
            page.frame = None;
            page.card = card(&Absence::Blocked {
                reason: CameraBlockReason::DaemonUnreachable,
                trying: true,
            });
            page.details = true;
        });
        page.must_say(&["The service does not answer", "Hide details", words]);
        page.must_fit(picture);
        assert_eq!(page.click(button), ask, "{picture}");
    }
}

#[test]
fn test_dui86_a_paused_service_is_said_in_every_state_with_the_way_out() {
    for (name, phase, reading) in states() {
        let mut page =
            Enroll::sized([900.0, 600.0], phase, reading).with(|page| page.paused = true);
        page.must_say(&["Service paused. This PC unlocks with a password only."]);
        page.must_fit(name);
        assert_eq!(page.click("Resume"), Some(Ask::Resume), "{name}");
        // One administrator prompt at a time.
        page.busy = true;
        assert_eq!(page.click("Resume"), None, "{name}");
    }
}

#[test]
fn test_dui87_a_warning_is_at_full_strength_while_the_page_still_arrives() {
    let refused = EnrollmentReading {
        refusals: 1,
        ..said(4, Feedback::SpoofDetected)
    };
    let cause = "The profile was not saved";
    for (phase, reading, warning, usual) in [
        (
            EnrollmentPhase::Running,
            Some(refused),
            Some("A live face is required"),
            "Enroll a face",
        ),
        (
            EnrollmentPhase::Running,
            Some(stopped()),
            Some("Enrollment stopped"),
            "Start again",
        ),
        (
            EnrollmentPhase::NotSaved("No space left on this disk.".to_string()),
            Some(said(16, Feedback::AllStepsCompleted)),
            Some(cause),
            "Save profile",
        ),
        (
            EnrollmentPhase::Ready,
            None,
            None,
            "Center your face in the frame",
        ),
    ] {
        let mut page = Enroll::new(phase, reading);
        let mut stage = Stage::default();
        let view = View {
            feed: Feed {
                picture: page.frame.as_ref().map(|f| (f, egui::TextureId::default())),
                card: &page.card,
                details: false,
                paused: false,
                busy: false,
            },
            enrollment: &page.enrollment,
            developer: false,
            unlocks: None,
            testable: false,
            rows: live::ROWS,
        };
        let (organ, head) = (&mut page.organ, &mut page.head);
        page.bench.show(|full| {
            let glass = stage.paint(full.ui, None);
            let places = Page::places(full.ui);
            let veil = Veil::coming(0.5);
            let mut faint = Page::new(full.ui, full.grid, glass, veil, Shared::own(veil), places);
            enrollment::show(&mut faint, &view, organ, head)
        });
        if let Some(warning) = warning {
            assert!(
                (page.bench.strength(warning) - 1.0).abs() < 1e-6,
                "{warning}"
            );
        }
        assert!(page.bench.strength(usual) < 0.5, "{usual}");
        assert_eq!(page.organ.seen, None, "a picture that is still arriving");
    }
}

/// DUI87: an account that this PC does not have is an error; an empty field is not.
#[test]
fn test_dui87_an_unknown_account_is_at_full_strength_while_the_page_arrives() {
    for (typed, error, whole) in [
        (
            "nobody-here",
            EnrollmentTargetError::UnknownAccount("nobody-here".to_string()),
            true,
        ),
        ("", EnrollmentTargetError::EmptyUsername, false),
    ] {
        let said = error.to_string();
        let mut page = Enroll::new(EnrollmentPhase::Ready, None);
        page.enrollment.target_username = typed.to_string();
        page.enrollment.resolved_target = Some((typed.to_string(), Err(error)));
        page.draw();
        page.draw();
        assert!(page.bench.says(&said), "{said} at rest");
        page.bench.veil = Veil::coming(0.0);
        page.draw();
        assert_eq!(page.bench.says(&said), whole, "{said}");
    }
}

#[test]
fn test_dui87_a_picture_that_says_nothing_is_said_at_full_strength_too() {
    let failed = LatestFrameData {
        detections: Vec::new(),
        pad_result: None,
        failed: true,
        ..frame()
    };
    let running = || {
        Enroll::new(
            EnrollmentPhase::Running,
            Some(said(4, Feedback::PromptTurnLeft)),
        )
    };
    let mut unread = running();
    unread.frame = Some(failed);
    let mut silent = running();
    for _ in 0..70 {
        silent.draw();
    }
    for (mut page, line) in [
        (unread, "This picture could not be analysed."),
        (silent, "No new picture from the camera."),
    ] {
        page.bench.veil = Veil::coming(0.5);
        page.draw();
        for text in ["No reading", line] {
            assert!((page.bench.strength(text) - 1.0).abs() < 1e-6, "{text}");
        }
        assert!(page.bench.strength("Enroll a face") < 0.5, "the page fades");
    }
}

#[test]
fn test_dui88_every_state_fits_in_every_window_and_rests() {
    let long = "a-rather-long-account-name-32-ch".to_string();
    for size in [[900.0, 600.0], [1120.0, 780.0], [1600.0, 600.0], DESIGN] {
        for (picture, phase, reading) in states() {
            let mut page = Enroll::sized(size, phase, reading).with(|page| {
                let error = EnrollmentTargetError::NotPrimaryName {
                    typed: long.clone(),
                    primary: long.clone(),
                };
                page.enrollment.resolved_target = Some(("alice".into(), Err(error)));
            });
            page.bench
                .picture(&format!("{picture}-{:.0}x{:.0}", size[0], size[1]));
            page.must_fit(&format!("{picture} {size:?}"));
            // Longer than a picture stands for the present: only that moment asks for a frame.
            for _ in 0..70 {
                page.draw();
            }
            assert_eq!(
                page.bench.repaint,
                Duration::MAX,
                "{picture} asks for another frame although nothing moves"
            );
        }
    }
}

#[test]
fn test_dui88_with_full_motion_a_page_comes_to_rest_too() {
    let refused = EnrollmentReading {
        refusals: 1,
        ..said(4, Feedback::SpoofDetected)
    };
    for (phase, reading) in [
        (EnrollmentPhase::Ready, None),
        (EnrollmentPhase::Running, Some(stopped())),
        (EnrollmentPhase::Saved(alice()), None),
        (EnrollmentPhase::Running, Some(refused)),
    ] {
        let mut page = Enroll::new(EnrollmentPhase::Ready, None);
        motion::install_prefs(&page.bench.ctx, MotionPrefs::FULL);
        let running = reading.as_ref().is_some_and(|r| !r.stopped);
        page.enrollment.phase = phase.clone();
        page.enrollment.reading = reading.map(Arc::new);
        // The light behind the page keeps its own slow time: what counts is that nothing asks for
        // the very next frame.
        let rests = (0..400).any(|_| {
            page.draw();
            !page.bench.repaint.is_zero()
        });
        // The pipes breathe for as long as a session takes samples.
        assert_eq!(rests, !running, "{phase:?}");
    }
}

// -------------------------------------------------------------------------------------------------
// The worker: nothing is sampled that nobody sees
// -------------------------------------------------------------------------------------------------

const SIZE: [u32; 2] = [320, 240];

/// One live, centred face that looks straight ahead.
fn analysis(pad: PadResult) -> VisionAnalysis {
    let mut embedding = vec![0.0; 128];
    embedding[0] = 1.0;
    VisionAnalysis {
        rgb: Zeroizing::new(Vec::new()),
        detections: frame().detections,
        pad_result: Some(pad),
        pose: Some(HeadPose {
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
        }),
        aligned_crop: None,
        embedding: Some(Zeroizing::new(embedding)),
        quality_rejection: None,
    }
}

fn feed(session: &mut GuidedEnrollmentSession, what: &VisionAnalysis, seen: bool) -> Option<bool> {
    let [width, height] = SIZE;
    let before = session.progress_percent();
    guide_enrollment(session, what, width, height, 0.85, seen)
        .map(|_| session.progress_percent() > before)
}

#[test]
fn test_dui89_a_frame_nobody_saw_coming_brings_no_sample_and_loses_none() {
    let live = analysis(PadResult::live(0.98));
    let photo = analysis(PadResult::spoof(0.05, AttackType::ScreenReplay));
    let mut nobody = live.clone();
    nobody.detections.clear();
    let mut session = new_guided_enrollment_session();
    for _ in 0..20 {
        assert_eq!(feed(&mut session, &live, false), None);
    }
    // Three live frames in a row make the first sample: those that nobody saw do not count.
    assert_eq!(feed(&mut session, &live, true), Some(false));
    assert_eq!(feed(&mut session, &live, true), Some(false));
    assert_eq!(feed(&mut session, &live, true), Some(true));

    // A window that draws slower than the camera misses frames: the run goes on over them, as long
    // as each one holds one live face.
    assert_eq!(feed(&mut session, &live, false), None);
    assert_eq!(feed(&mut session, &live, true), Some(true));

    // A photo that nobody saw refused is not counted against the session, but the run is over.
    for unseen in [&photo, &nobody] {
        assert_eq!(feed(&mut session, unseen, false), None);
        assert_eq!(session.spoof_events(), 0);
        assert!(session.progress_percent() > 12.0, "nothing is lost");
        assert_eq!(feed(&mut session, &live, true), Some(false));
        assert_eq!(feed(&mut session, &live, true), Some(false));
    }
}

/// A camera that gives a new frame after each `pace`, and counts from 0 again every seven frames.
struct Camera {
    pixels: Vec<u8>,
    pace: Duration,
    given: AtomicU64,
}

impl CameraManager for Camera {
    fn latest_frame(&self) -> Option<Arc<Frame>> {
        thread::sleep(self.pace);
        let number = self.given.fetch_add(1, Ordering::SeqCst) % 7;
        let [width, height] = SIZE;
        let pixels = self.pixels.clone();
        let frame = Frame::new(pixels, width, height, 0, PixelFormat::Rgb24, number);
        Some(Arc::new(frame))
    }

    fn is_ready(&self) -> bool {
        true
    }

    fn notify_activity(&self) {}

    fn stop(&self) {}
}

/// The face in front of that camera, its nose where a head turned by `yaw` and `pitch` has it.
fn turned(yaw: f32, pitch: f32) -> Vec<FaceDetection> {
    let place = BoundingBox::new(110.0, 70.0, 210.0, 170.0);
    let mut face = MockFaceDetector::canonical_landmarks_for_box(&place);
    let middle = |a: Point2f, b: Point2f| [(a.x + b.x) / 2.0, (a.y + b.y) / 2.0];
    let eyes = middle(face.left_eye, face.right_eye);
    let mouth = middle(face.mouth_left, face.mouth_right);
    face.nose.x = eyes[0] + yaw / 45.0 * (face.right_eye.x - face.left_eye.x) / 2.0;
    face.nose.y = eyes[1] + (0.5 + pitch / 80.0) * (mouth[1] - eyes[1]);
    vec![FaceDetection::with_landmarks(place, 0.97, face)]
}

/// The worker of the app, with a live face in front of its camera.
struct Worker {
    input: Arc<WorkerSharedInput>,
    slot: Arc<ArcSwapOption<LatestFrameData>>,
    face: Arc<MockFaceDetector>,
    pad: Arc<MockPadDetector>,
    running: Arc<AtomicBool>,
}

impl Worker {
    fn start(
        input: Arc<WorkerSharedInput>,
        slot: Arc<ArcSwapOption<LatestFrameData>>,
        pace: Duration,
    ) -> Self {
        let worker = Self {
            input,
            slot,
            face: Arc::new(MockFaceDetector::new_with_detections(turned(0.0, 0.0))),
            pad: Arc::new(MockPadDetector::new_live()),
            running: Arc::new(AtomicBool::new(true)),
        };
        let pipeline = VisionPipeline::new(
            worker.face.clone(),
            worker.pad.clone(),
            Arc::new(MockEmbeddingExtractor::new(128)),
            VisionPipelineConfig {
                min_pad_crop_sharpness: 0.0,
                ..VisionPipelineConfig::default()
            },
        );
        spawn_vision_worker(
            Arc::new(Camera {
                pixels: vec![128; 320 * 240 * 3],
                pace,
                given: AtomicU64::new(0),
            }),
            Arc::new(pipeline),
            worker.slot.clone(),
            worker.input.clone(),
            worker.running.clone(),
            egui::Context::default(),
        )
        .unwrap();
        worker
    }

    fn published(&self) -> u64 {
        self.slot.load().as_ref().map_or(0, |frame| frame.sequence)
    }

    fn reading(&self) -> Option<Arc<EnrollmentReading>> {
        self.input.enrollment_reading.load_full()
    }

    /// The numbers of the session after many frames for which the page was not there. The window
    /// does `meanwhile` until then.
    fn unseen(&self, mut meanwhile: impl FnMut()) -> (EnrollmentStep, u8, usize) {
        let from = self.published();
        let later = || {
            meanwhile();
            self.reading().is_some_and(|r| r.sequence > from + 12)
        };
        assert!(wait_until(SETTLE_TIMEOUT, later), "the frames go on");
        let reading = self.reading().unwrap();
        assert_eq!(reading.feedback, None, "it was not given to the session");
        (reading.step, reading.taken, reading.refusals)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
    }
}

#[test]
fn test_dui89_the_session_waits_while_nobody_sees_the_page() {
    let worker = Worker::start(Arc::default(), Arc::default(), Duration::from_millis(1));
    // Looks at the page, as the window does, until the session says `enough`.
    let look = |enough: fn(&EnrollmentReading) -> bool| {
        let looked = wait_until(SETTLE_TIMEOUT, || {
            let seen = worker.published();
            worker.input.enrollment_seen.store(seen, Ordering::Release);
            worker.reading().is_some_and(|r| enough(&r))
        });
        assert!(looked, "{:?}", worker.reading());
        worker.input.enrollment_seen.store(0, Ordering::Release);
    };
    let session = new_guided_enrollment_session();
    worker.input.set_enrollment_session(Some(session));
    assert_eq!(worker.unseen(|| ()), (EnrollmentStep::Frontal, 0, 0));
    look(|reading| reading.step == EnrollmentStep::TurnLeft);
    assert_eq!(worker.unseen(|| ()), (EnrollmentStep::TurnLeft, 4, 0));

    // A photo in front of a window that is not there is no attack on the session.
    worker
        .pad
        .set_result(PadResult::spoof(0.05, AttackType::ScreenReplay));
    let _ = worker.unseen(|| ());
    assert_eq!(worker.unseen(|| ()), (EnrollmentStep::TurnLeft, 4, 0));
    look(|reading| reading.stopped);
    let reading = worker.reading().unwrap();
    assert_eq!((reading.taken, reading.refusals), (0, 3), "nothing is kept");

    // Nothing of a session is left once it has ended, whatever the worker was doing.
    worker.input.set_enrollment_session(None);
    let from = worker.published();
    assert!(wait_until(SETTLE_TIMEOUT, || worker.published() > from + 10));
    assert_eq!(worker.reading(), None);
}

/// The whole window: a face is enrolled from Start to Save, and only while the page is on screen.
#[cfg(feature = "readme-capture")]
#[test]
fn test_dui89_a_whole_enrollment_in_the_real_window() {
    use eframe::App as _;
    use soos_gui::app::capture::{capture_app, worker_channels, CaptureScene};
    use soos_gui::app::SoosApp;
    use soos_test_fixtures::readme::create_placeholder_face_frame;

    struct Window {
        bench: Bench,
        app: SoosApp,
        frame: eframe::Frame,
    }
    impl Window {
        fn draw(&mut self) {
            let Self { bench, app, frame } = self;
            bench.run(|ui| {
                app.logic(ui.ctx(), frame);
                app.ui(ui, frame);
            });
        }
        fn click(&mut self, text: &str) {
            for event in Bench::press(self.bench.place(text).center()) {
                self.bench.events.push(event);
                self.draw();
            }
            self.draw();
        }
        /// Draws until the window says `text`.
        #[track_caller]
        fn wait_for(&mut self, text: &str) {
            let said = wait_until(SETTLE_TIMEOUT, || {
                self.draw();
                self.bench.says(text)
            });
            assert!(said, "never {text:?}, but:\n{}", self.bench.said());
        }
    }

    let bench = Bench::new([1120.0, 780.0], MotionPrefs::REDUCED);
    let cc = eframe::CreationContext::_new_kittest(bench.ctx.clone());
    let still = create_placeholder_face_frame(640, 480);
    let mut window = Window {
        app: capture_app(&cc, CaptureScene::GuidedEnrollment, &still).unwrap(),
        frame: eframe::Frame::_new_kittest(),
        bench,
    };
    let (input, slot) = worker_channels(&window.app);
    let worker = Worker::start(input, slot, Duration::from_millis(50));
    window.wait_for("Center your face in the frame");
    assert!(window.bench.says("Profile for alice, user 1000"));

    // Started, and the window is hidden: it draws nothing.
    window.click("Start");
    assert!(window.bench.says("1 of 4"), "{}", window.bench.said());
    assert_eq!(worker.unseen(|| ()), (EnrollmentStep::Frontal, 0, 0));
    window.wait_for("Turn slowly to the left");

    // Another page is open: the session waits, and goes on when its page is back.
    window.click("Live");
    let waiting = worker.unseen(|| window.draw());
    assert_eq!(waiting, (EnrollmentStep::TurnLeft, 4, 0));
    window.click("Enrollment");
    for (yaw, pitch, words) in [
        (-18.0, 0.0, "Turn slowly to the right"),
        (18.0, 0.0, "Raise your chin slightly"),
        (0.0, -15.0, "All four angles are captured"),
    ] {
        worker.face.set_detections(turned(yaw, pitch));
        window.wait_for(words);
    }

    // This window has no administrator: nothing is written, and the samples are still there.
    window.click("Save profile");
    window.wait_for("The profile was not saved");
    assert!(window.bench.says("Save profile"));
    window.click("Cancel");
    window.wait_for("Center your face in the frame");
    assert_eq!(worker.reading(), None);

    // A name that is not one is said at once, and nothing starts.
    window.click("alice");
    window.bench.events.push(egui::Event::Text("!".to_string()));
    window.draw();
    window.wait_for("No account with this name on this PC");
    window.click("Start");
    assert!(window.bench.says("Start"));
    assert_eq!(worker.reading(), None);
}
