//! Contract tests of the presence "absence seen" arm and the per-user presence opt-in
//! (security review 2026-11-10, DPRS-02 / GitHub #516; matrix DPRS-02f..DPRS-02m).
//!
//! The camera is frozen and fed by a feeder thread that pushes one new frame every 10 ms:
//! either a lit, structured scene or a black one. The face detector mock is switched between
//! "a face is present" and "the room is empty", so a test can say exactly what the sensor sees.
//!
//! Owner rulings under test:
//! - a verified face never unlocks a lock period that has not first seen the room empty;
//! - darkness is not absence (a covered lens or dusk must never arm the signal);
//! - presence is a per-user opt-in, off for new enrollments, **on for enrollments that predate
//!   the feature** (no marker file).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use crate::common;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use common::{
    build_worker, fast_presence_config, locked_session, sid, PipelineOptions, PipelineParts,
    ScriptedAccountGuard, WorkerFixture, MS_NS,
};
use soos_camera_v4l::{Frame, PixelFormat};
use soos_daemon::presence::account::AccountState;
use soos_daemon::presence::worker::{PresenceTick, ScanOutcome, SkipReason};
use soos_daemon::DaemonError;
use soos_inference_ort::{BoundingBox, FaceDetection, MockFaceDetector};

const UID: u32 = 1000;
const W: u32 = 320;
const H: u32 = 240;

fn advance(offset: &AtomicU64, ms: u64) {
    offset.fetch_add(ms * MS_NS, Ordering::SeqCst);
}

fn usable_guard() -> ScriptedAccountGuard {
    ScriptedAccountGuard::always(AccountState::Usable)
}

/// What the camera shows.
#[derive(Clone, Copy)]
enum Scene {
    /// A lit room with structure: a horizontal luma gradient.
    Lit,
    /// Dusk or a covered lens: black.
    Dark,
    /// Amplified sensor noise of a covered lens: bright-looking pixels, dark on average.
    DarkNoise,
}

fn frame_of(scene: Scene, sequence: u64) -> Frame {
    let mut data = Vec::with_capacity((W * H * 3) as usize);
    for y in 0..H {
        for x in 0..W {
            let v = match scene {
                Scene::Lit => (60 + x * 140 / W) as u8,
                Scene::Dark => 4,
                Scene::DarkNoise => {
                    if (x + y) % 2 == 0 {
                        70
                    } else {
                        0
                    }
                }
            };
            data.extend_from_slice(&[v, v, v]);
        }
    }
    Frame::new(data, W, H, 0, PixelFormat::Rgb24, sequence)
}

/// Frame sequence shared by every feeder: the mock camera ignores a frame whose sequence is
/// lower than the one it holds, so a second feeder must continue where the first stopped.
static SEQUENCE: AtomicU64 = AtomicU64::new(1_000_000);

/// Pushes a fresh frame of `scene` every 10 ms until dropped.
struct Feeder {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Feeder {
    fn start(parts: &PipelineParts, scene: Scene) -> Self {
        let camera = Arc::clone(&parts.camera.inner);
        camera.set_frozen(true);
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            while !flag.load(Ordering::SeqCst) {
                let sequence = SEQUENCE.fetch_add(1, Ordering::SeqCst);
                camera.push_frame(frame_of(scene, sequence));
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        Self {
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for Feeder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn empty_room(parts: &PipelineParts) {
    parts.detector.set_detections(Vec::new());
}

fn face_present(parts: &PipelineParts) {
    // The fixture's centered face (the same geometry as `build_pipeline`).
    let box_ = BoundingBox::new(640.0 * 0.25, 480.0 * 0.2, 640.0 * 0.75, 480.0 * 0.8);
    let landmarks = MockFaceDetector::canonical_landmarks_for_box(&box_);
    parts
        .detector
        .set_detections(vec![FaceDetection::with_landmarks(box_, 0.95, landmarks)]);
}

async fn arm_fixture(
    clock: fn() -> Result<u64, DaemonError>,
    absence_arm: bool,
) -> WorkerFixture<ScriptedAccountGuard> {
    let mut fx = build_worker(
        PipelineOptions::new(clock),
        fast_presence_config(),
        usable_guard(),
    )
    .await;
    if absence_arm {
        fx.worker = fx.worker.with_absence_arm();
    }
    fx.logind
        .set_sessions(vec![locked_session("2", UID, "alice")]);
    fx
}

async fn first_scan(
    fx: &mut WorkerFixture<ScriptedAccountGuard>,
    offset: &AtomicU64,
) -> PresenceTick {
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Skipped(SkipReason::InGrace)
    );
    advance(offset, 1000);
    fx.worker.tick().await
}

async fn next_scan(
    fx: &mut WorkerFixture<ScriptedAccountGuard>,
    offset: &AtomicU64,
) -> PresenceTick {
    advance(offset, 1500);
    fx.worker.tick().await
}

fn unlocked() -> PresenceTick {
    PresenceTick::Scanned(ScanOutcome::Unlocked {
        session: sid("2"),
        uid: UID,
    })
}

fn awaiting() -> PresenceTick {
    PresenceTick::Scanned(ScanOutcome::AwaitingAbsence)
}

/// DPRS-02f: a face in view from the moment of the lock never unlocks, scan after scan.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dprs02f_a_face_present_since_the_lock_never_unlocks() {
    test_clock!(OFFSET, clock);
    let mut fx = arm_fixture(clock, true).await;
    face_present(&fx.parts);
    let _feeder = Feeder::start(&fx.parts, Scene::Lit);
    assert_eq!(first_scan(&mut fx, &OFFSET).await, awaiting());
    for _ in 0..3 {
        assert_eq!(next_scan(&mut fx, &OFFSET).await, awaiting());
    }
    assert_eq!(fx.logind.unlock_calls(), 0, "no UnlockSession call, ever");
}

/// DPRS-02g: the room seen empty in usable light arms the lock period; the face that then
/// arrives unlocks it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dprs02g_an_empty_lit_room_arms_the_lock_period() {
    test_clock!(OFFSET, clock);
    let mut fx = arm_fixture(clock, true).await;
    let _feeder = Feeder::start(&fx.parts, Scene::Lit);
    empty_room(&fx.parts);
    assert_eq!(
        first_scan(&mut fx, &OFFSET).await,
        PresenceTick::Scanned(ScanOutcome::NoMatch)
    );
    face_present(&fx.parts);
    assert_eq!(next_scan(&mut fx, &OFFSET).await, unlocked());
    assert_eq!(fx.logind.unlock_calls(), 1);
}

/// DPRS-02h (the fail-safe ruling): zero faces in the dark is not absence. Covering the lens
/// or waiting for dusk must never arm the signal, whatever the number of scans.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dprs02h_darkness_never_arms_the_absence_signal() {
    for scene in [Scene::Dark, Scene::DarkNoise] {
        test_clock!(OFFSET, clock);
        let mut fx = arm_fixture(clock, true).await;
        let feeder = Feeder::start(&fx.parts, scene);
        empty_room(&fx.parts);
        assert_eq!(
            first_scan(&mut fx, &OFFSET).await,
            PresenceTick::Scanned(ScanOutcome::NoMatch)
        );
        assert_eq!(
            next_scan(&mut fx, &OFFSET).await,
            PresenceTick::Scanned(ScanOutcome::NoMatch)
        );
        // The attacker now shows the owner's face (or the lens is uncovered with the owner in
        // view): the lock period never saw the room empty in usable light.
        face_present(&fx.parts);
        drop(feeder);
        let _lit = Feeder::start(&fx.parts, Scene::Lit);
        assert_eq!(next_scan(&mut fx, &OFFSET).await, awaiting());
        assert_eq!(fx.logind.unlock_calls(), 0);
    }
}

/// DPRS-02i: the arm belongs to one lock period. After the session is unlocked and locked
/// again, a face that is in view from the new lock never unlocks until the room is seen empty
/// again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dprs02i_the_arm_is_per_lock_period() {
    test_clock!(OFFSET, clock);
    let mut fx = arm_fixture(clock, true).await;
    let _feeder = Feeder::start(&fx.parts, Scene::Lit);
    empty_room(&fx.parts);
    assert_eq!(
        first_scan(&mut fx, &OFFSET).await,
        PresenceTick::Scanned(ScanOutcome::NoMatch)
    );
    face_present(&fx.parts);
    assert_eq!(next_scan(&mut fx, &OFFSET).await, unlocked());
    // The session is unlocked by logind, then locked again: a new lock period starts unarmed.
    fx.logind
        .set_sessions(vec![common::session("2", UID, "alice", false)]);
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Skipped(SkipReason::NoLockedSession)
    );
    fx.logind
        .set_sessions(vec![locked_session("2", UID, "alice")]);
    advance(&OFFSET, 1500);
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Skipped(SkipReason::InGrace)
    );
    advance(&OFFSET, 1500);
    assert_eq!(
        fx.worker.tick().await,
        awaiting(),
        "the arm of the previous lock period does not carry over"
    );
}

/// DPRS-02j: without `with_absence_arm()` (the struct's zero-configuration default) the
/// pre-#516 behaviour is unchanged: a face present since the lock unlocks.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dprs02j_the_arm_is_off_unless_wired() {
    test_clock!(OFFSET, clock);
    let mut fx = arm_fixture(clock, false).await;
    face_present(&fx.parts);
    let _feeder = Feeder::start(&fx.parts, Scene::Lit);
    assert_eq!(first_scan(&mut fx, &OFFSET).await, unlocked());
}

/// DPRS-02k: a user whose template carries the presence-off marker is skipped before any
/// camera access, inference or attempt (new enrollments default to this).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dprs02k_a_user_who_has_not_opted_in_is_skipped() {
    test_clock!(OFFSET, clock);
    let mut fx = arm_fixture(clock, false).await;
    fx.parts.store.set_presence_enabled(UID, false).unwrap();
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Skipped(SkipReason::InGrace)
    );
    advance(&OFFSET, 1000);
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Skipped(SkipReason::PresenceNotEnabled)
    );
    assert_eq!(fx.logind.unlock_calls(), 0);
    assert_eq!(fx.parts.camera.wakes(), 0, "the camera is never woken");
    assert_eq!(fx.parts.inferences(), 0);
    assert_eq!(fx.parts.tracked_uids(), 0, "no attempt recorded");
}

/// DPRS-02l: the upgrade case. The fixture enrolls through the plain store API, exactly like an
/// enrollment made before this feature: no marker, so presence keeps unlocking.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dprs02l_an_enrollment_that_predates_the_feature_keeps_presence() {
    test_clock!(OFFSET, clock);
    let mut fx = arm_fixture(clock, false).await;
    assert!(fx.parts.store.presence_enabled(UID));
    let _feeder = Feeder::start(&fx.parts, Scene::Lit);
    assert_eq!(first_scan(&mut fx, &OFFSET).await, unlocked());
}

/// DPRS-02m: opting in (removing the marker) takes effect on the next tick, no restart.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dprs02m_opting_in_takes_effect_without_a_restart() {
    test_clock!(OFFSET, clock);
    let mut fx = arm_fixture(clock, false).await;
    fx.parts.store.set_presence_enabled(UID, false).unwrap();
    let _feeder = Feeder::start(&fx.parts, Scene::Lit);
    assert_eq!(
        first_scan(&mut fx, &OFFSET).await,
        PresenceTick::Skipped(SkipReason::PresenceNotEnabled)
    );
    fx.parts.store.set_presence_enabled(UID, true).unwrap();
    assert_eq!(next_scan(&mut fx, &OFFSET).await, unlocked());
}
