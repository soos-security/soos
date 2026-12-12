//! Contract tests: face authentication and presence are suspended after a camera change at
//! runtime until the next unlock or login that does not use the face (security review
//! 2026-11-10 batch 14, GitHub #491; CAMV-01 #502, G302-01 #538; matrix CRR8-CRR16).
//!
//! Power rules: "no attempt" is asserted through the shared rate limiter, "no camera" through
//! the `notify_activity` counter, "no unlock" through the logind mock, and a camera change
//! during a decision through an extractor hook that bumps the camera's identity counter.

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

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use common::{
    bound_record, build_pipeline, fast_presence_config, locked_session, session, sid, user,
    Enrollment, MockPresenceLogind, PipelineOptions, PipelineParts, StaticAccountGuard,
    TestDisplay, MS_NS,
};
use soos_camera_v4l::{
    CameraDeviceInfo, CameraEnumerator, CameraHealth, CameraManager, CameraStatus,
    DevicePathResolver, Frame, PixelFormat, SensorPreference, SensorType,
};
use soos_daemon::camera_trust::{
    rearm_tick, CameraTrust, RearmTick, CAMERA_TRUST_POLL_INTERVAL_MS, MAX_CAMERA_TRUST_UIDS,
};
use soos_daemon::config::DispatcherConfig;
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::inference::InferenceGate;
use soos_daemon::pipeline::{
    current_monotonic_nanos, AutoCameraResolver, PipelineComponents, EMBEDDING_MODEL_ID,
};
use soos_daemon::presence::account::AccountState;
use soos_daemon::presence::display::DisplayState;
use soos_daemon::presence::logind::LogindSessionState;
use soos_daemon::presence::switch::PresenceSwitch;
use soos_daemon::presence::worker::{PresenceTick, PresenceWorker, ScanOutcome, SkipReason};
use soos_daemon::session_policy::SessionRecord;
use soos_daemon::DaemonError;
use soos_protocol::codec::{decode, encode};
use soos_protocol::types::{ReasonClass, Request, RequestKind, Response, Verdict, CURRENT_VERSION};

const UID: u32 = 1000;

// ---------------------------------------------------------------------------------------
// Camera with a settable identity counter
// ---------------------------------------------------------------------------------------

struct EpochCamera {
    inner: Arc<dyn CameraManager>,
    changes: AtomicU64,
}

impl EpochCamera {
    fn bump(&self) {
        self.changes.fetch_add(1, Ordering::SeqCst);
    }
}

impl CameraManager for EpochCamera {
    fn latest_frame(&self) -> Option<Arc<Frame>> {
        self.inner.latest_frame()
    }
    fn is_ready(&self) -> bool {
        self.inner.is_ready()
    }
    fn notify_activity(&self) {
        self.inner.notify_activity();
    }
    fn stop(&self) {
        self.inner.stop();
    }
    fn health(&self) -> CameraHealth {
        self.inner.health()
    }
    fn status(&self) -> CameraStatus {
        self.inner.status()
    }
    fn stream_started_mono_ns(&self) -> Option<u64> {
        self.inner.stream_started_mono_ns()
    }
    fn identity_changes(&self) -> u64 {
        self.changes.load(Ordering::SeqCst)
    }
}

struct Fixture {
    parts: PipelineParts,
    camera: Arc<EpochCamera>,
    components: PipelineComponents,
    trust: Arc<CameraTrust>,
}

async fn fixture(clock: fn() -> Result<u64, DaemonError>, uid: u32) -> Fixture {
    let mut options = PipelineOptions::new(clock);
    options.enrolled = vec![(uid, Enrollment::LiveIdentity)];
    let parts = build_pipeline(options).await;
    let camera = Arc::new(EpochCamera {
        inner: parts.camera.clone(),
        changes: AtomicU64::new(0),
    });
    let components = PipelineComponents::new(
        camera.clone(),
        parts.vision.clone(),
        parts.store.clone(),
        parts.components.evidence_store.clone(),
        Arc::clone(&parts.policy),
    );
    Fixture {
        parts,
        camera,
        components,
        trust: Arc::new(CameraTrust::new()),
    }
}

fn unbound_locked(id: &str, uid: u32) -> LogindSessionState {
    LogindSessionState {
        id: sid(id),
        record: SessionRecord {
            active: false,
            ..bound_record(uid)
        },
        locked: true,
        user_name: Some(user("alice")),
    }
}

// ---------------------------------------------------------------------------------------
// CameraTrust state machine
// ---------------------------------------------------------------------------------------

/// CRR8: no change seen: allowed; a change suspends every UID once (`sync` is `true` only at
/// the start of a suspension); a lower or equal counter never re-arms.
#[test]
fn test_crr8_a_camera_change_suspends_every_uid() {
    let trust = CameraTrust::new();
    assert!(!trust.is_suspended());
    assert!(trust.face_allowed(UID, 0));
    assert!(trust.sync(1), "a new suspension starts");
    assert!(!trust.sync(1), "the same counter is not a new suspension");
    assert!(!trust.sync(0), "a lower counter never re-arms");
    assert!(trust.is_suspended());
    assert!(!trust.face_allowed(UID, 1));
    assert!(!trust.face_allowed(2000, 1));
    // `face_allowed` folds a newer counter in by itself.
    let fresh = CameraTrust::new();
    assert!(!fresh.face_allowed(UID, 3));
    assert!(fresh.is_suspended());
}

/// CRR9: re-arm needs an unlock observed after the change: the first snapshot is the
/// baseline; a session seen locked and then unlocked re-arms its UID only; a new change
/// suspends it again.
#[test]
fn test_crr9_unlock_after_the_change_rearms_only_that_uid() {
    let trust = CameraTrust::new();
    assert!(trust.sync(1));
    assert!(trust
        .observe_sessions(&[
            locked_session("2", UID, "alice"),
            session("5", 2000, "bob", false)
        ])
        .is_empty());
    assert!(trust
        .observe_sessions(&[
            locked_session("2", UID, "alice"),
            session("5", 2000, "bob", false)
        ])
        .is_empty());
    assert_eq!(
        trust.observe_sessions(&[
            session("2", UID, "alice", false),
            session("5", 2000, "bob", false)
        ]),
        vec![UID]
    );
    assert!(trust.face_allowed(UID, 1));
    assert!(
        !trust.face_allowed(2000, 1),
        "bob's session was never locked since the change"
    );
    assert!(trust.sync(2));
    assert!(
        !trust.face_allowed(UID, 2),
        "a new change suspends a re-armed UID again"
    );
}

/// CRR9: a session already unlocked at the baseline never re-arms (no transition); a new
/// unlocked session (a login after the change) does.
#[test]
fn test_crr9_no_rearm_without_a_transition_but_a_new_login_rearms() {
    let trust = CameraTrust::new();
    assert!(trust.sync(1));
    for _ in 0..3 {
        assert!(trust
            .observe_sessions(&[session("2", UID, "alice", false)])
            .is_empty());
    }
    assert!(!trust.face_allowed(UID, 1));
    assert_eq!(
        trust.observe_sessions(&[
            session("2", UID, "alice", false),
            session("9", UID, "alice", false)
        ]),
        vec![UID],
        "session 9 appeared after the baseline: a login"
    );
    assert!(trust.face_allowed(UID, 1));
}

/// CRR9: an inactive session (fast user switching: locked, not bound) seen locked, then
/// active and unlocked, re-arms its UID; an unbound unlocked session never re-arms.
#[test]
fn test_crr9_inactive_locked_session_counts_once_bound() {
    let trust = CameraTrust::new();
    assert!(trust.sync(1));
    assert!(trust
        .observe_sessions(&[unbound_locked("3", UID)])
        .is_empty());
    assert!(trust
        .observe_sessions(&[unbound_locked("3", UID)])
        .is_empty());
    let unbound_unlocked = LogindSessionState {
        locked: false,
        ..unbound_locked("3", UID)
    };
    assert!(trust.observe_sessions(&[unbound_unlocked]).is_empty());
    assert!(!trust.face_allowed(UID, 1));
    assert_eq!(
        trust.observe_sessions(&[session("3", UID, "alice", false)]),
        vec![UID]
    );
}

/// CRR10: no snapshot is observed while trusted, and re-armed UIDs are bounded (a UID past
/// the bound stays suspended).
#[test]
fn test_crr10_trusted_state_ignores_snapshots_and_uids_are_bounded() {
    let trust = CameraTrust::new();
    assert!(trust
        .observe_sessions(&[session("2", UID, "alice", false)])
        .is_empty());
    assert!(trust.sync(1));
    let baseline: Vec<LogindSessionState> = Vec::new();
    assert!(trust.observe_sessions(&baseline).is_empty());
    let mut rearmed = 0usize;
    for chunk in 0..((MAX_CAMERA_TRUST_UIDS + 8) / 8) {
        let logins: Vec<LogindSessionState> = (0..8)
            .map(|i| {
                let uid = 5000 + (chunk * 8 + i) as u32;
                session(&format!("n{uid}"), uid, "u", false)
            })
            .collect();
        rearmed += trust.observe_sessions(&logins).len();
    }
    assert_eq!(rearmed, MAX_CAMERA_TRUST_UIDS);
    assert!(trust.face_allowed(5000, 1));
    let last = 5000 + (MAX_CAMERA_TRUST_UIDS + 7) as u32;
    assert!(
        !trust.face_allowed(last, 1),
        "a UID past the bound stays suspended"
    );
}

// ---------------------------------------------------------------------------------------
// Re-arm monitor step
// ---------------------------------------------------------------------------------------

/// CRR11: the monitor step polls logind only while suspended, warns once per suspension and
/// re-arms after an observed unlock.
#[tokio::test]
async fn test_crr11_rearm_tick_polls_logind_only_while_suspended() {
    let fx = fixture(current_monotonic_nanos, UID).await;
    let logind = MockPresenceLogind::default();
    logind.set_sessions(vec![locked_session("2", UID, "alice")]);
    let trust = fx.trust.as_ref();
    assert_eq!(
        rearm_tick(&logind, trust, fx.camera.as_ref()).await,
        RearmTick::Trusted
    );
    assert_eq!(logind.seat_calls(), 0, "no D-Bus traffic while trusted");

    fx.camera.bump();
    assert_eq!(
        rearm_tick(&logind, trust, fx.camera.as_ref()).await,
        RearmTick::Suspended {
            rearmed: Vec::new()
        }
    );
    assert_eq!(logind.seat_calls(), 1);
    logind.set_sessions(vec![session("2", UID, "alice", false)]);
    assert_eq!(
        rearm_tick(&logind, trust, fx.camera.as_ref()).await,
        RearmTick::Suspended { rearmed: vec![UID] }
    );
    assert!(trust.face_allowed(UID, 1));
    assert_eq!(CAMERA_TRUST_POLL_INTERVAL_MS, 1000);

    logind.set_sessions_error(soos_daemon::presence::logind::PresenceLogindError::Timeout);
    fx.camera.bump();
    assert_eq!(
        rearm_tick(&logind, trust, fx.camera.as_ref()).await,
        RearmTick::LogindUnavailable
    );
    assert!(
        !trust.face_allowed(UID, 2),
        "a logind failure never re-arms"
    );
}

// ---------------------------------------------------------------------------------------
// Dispatcher
// ---------------------------------------------------------------------------------------

fn peer_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn auth_request(uid: u32, nonce: u8) -> Request {
    Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id: [nonce; 32],
        uid_hint: uid,
        service: "swaylock".into(),
        deadline_monotonic_ns: u64::MAX,
    }
}

fn dispatcher_config(sessions_dir: &Path) -> DispatcherConfig {
    DispatcherConfig {
        max_concurrent_connections: 8,
        connection_timeout: Duration::from_secs(5),
        enforce_active_session: false,
        logind_sessions_dir: sessions_dir.to_path_buf(),
    }
}

async fn serve(
    components: PipelineComponents,
    trust: Arc<CameraTrust>,
) -> (PathBuf, tempfile::TempDir) {
    let sock_dir = tempfile::tempdir().unwrap();
    let sessions_dir = sock_dir.path().join("sessions");
    std::fs::create_dir_all(&sessions_dir).unwrap();
    let dispatcher = Arc::new(
        ConnectionDispatcher::with_pipeline(
            dispatcher_config(&sessions_dir),
            Arc::new(HealthState::new()),
            components,
        )
        .with_inference_gate(InferenceGate::new(1, Duration::from_millis(80)))
        .with_camera_trust(trust),
    );
    let sock = sock_dir.path().join("daemon.sock");
    let listener = UnixListener::bind(&sock).unwrap();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let disp = Arc::clone(&dispatcher);
            tokio::spawn(async move {
                let _ = disp.handle_connection(stream).await;
            });
        }
    });
    (sock, sock_dir)
}

async fn send_auth(sock: &Path, req: &Request) -> Response {
    let mut stream = UnixStream::connect(sock).await.expect("connect");
    stream
        .write_all(&encode(req).expect("encode"))
        .await
        .expect("write");
    let mut len = [0u8; 4];
    stream.read_exact(&mut len).await.expect("read length");
    let size = u32::from_be_bytes(len) as usize;
    let mut frame = vec![0u8; 4 + size];
    frame[..4].copy_from_slice(&len);
    stream.read_exact(&mut frame[4..]).await.expect("read body");
    decode::<Response>(&frame).expect("auth response")
}

/// CRR12: a suspended UID gets `Unavailable / CameraUnavailable` before the attempt
/// reservation and the camera wake (no attempt, no wake, no inference); after an observed
/// unlock the same request is allowed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_crr12_suspended_uid_is_refused_without_attempt_or_capture() {
    let uid = peer_uid();
    let fx = fixture(current_monotonic_nanos, uid).await;
    let trust = Arc::clone(&fx.trust);
    let (sock, _dir) = serve(fx.components.clone(), Arc::clone(&fx.trust)).await;

    fx.camera.bump();
    let resp = send_auth(&sock, &auth_request(uid, 1)).await;
    assert_eq!(
        (resp.verdict, resp.reason_class),
        (Verdict::Unavailable, ReasonClass::CameraUnavailable)
    );
    assert_eq!(fx.parts.tracked_uids(), 0, "no attempt recorded");
    assert_eq!(fx.parts.camera.wakes(), 0, "the camera is never woken");
    assert_eq!(fx.parts.inferences(), 0);

    let id = format!("s{uid}");
    assert!(trust
        .observe_sessions(&[locked_session(&id, uid, "owner")])
        .is_empty());
    assert_eq!(
        trust.observe_sessions(&[session(&id, uid, "owner", false)]),
        vec![uid]
    );
    let resp = send_auth(&sock, &auth_request(uid, 2)).await;
    assert_eq!(
        resp.verdict,
        Verdict::Allow,
        "re-armed after the password unlock"
    );
}

/// CRR13: a camera change during the consensus turns its `Allow` into
/// `Unavailable / CameraUnavailable`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_crr13_camera_change_during_the_consensus_never_allows() {
    let uid = peer_uid();
    let fx = fixture(current_monotonic_nanos, uid).await;
    let camera = Arc::clone(&fx.camera);
    let bumped = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let once = Arc::clone(&bumped);
    fx.parts.set_extractor_hook(move || {
        if !once.swap(true, Ordering::SeqCst) {
            camera.bump();
        }
    });
    let (sock, _dir) = serve(fx.components.clone(), Arc::clone(&fx.trust)).await;
    let resp = send_auth(&sock, &auth_request(uid, 3)).await;
    assert!(bumped.load(Ordering::SeqCst), "the consensus ran");
    assert_eq!(
        (resp.verdict, resp.reason_class),
        (Verdict::Unavailable, ReasonClass::CameraUnavailable)
    );
}

// ---------------------------------------------------------------------------------------
// Presence worker
// ---------------------------------------------------------------------------------------

fn worker(
    fx: &Fixture,
    logind: &MockPresenceLogind,
    clock: fn() -> Result<u64, DaemonError>,
) -> PresenceWorker<MockPresenceLogind, TestDisplay, StaticAccountGuard> {
    let switch_dir = fx.parts.temp.path().join("etc-soos");
    std::fs::create_dir_all(&switch_dir).unwrap();
    PresenceWorker::new(
        fast_presence_config(),
        logind.clone(),
        TestDisplay::new(DisplayState::On),
        PresenceSwitch::new(switch_dir),
        StaticAccountGuard(AccountState::Usable),
        fx.components.clone(),
        InferenceGate::new(1, Duration::from_millis(80)),
    )
    .with_expected_embedding_model(EMBEDDING_MODEL_ID)
    .with_clock_fn(clock)
    .with_camera_trust(Arc::clone(&fx.trust))
}

/// CRR14: a suspended owner is never scanned (no attempt, no wake, no unlock call).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_crr14_presence_skips_a_suspended_owner() {
    test_clock!(OFFSET, clock);
    let fx = fixture(clock, UID).await;
    let logind = MockPresenceLogind::default();
    logind.set_sessions(vec![locked_session("2", UID, "alice")]);
    let mut worker = worker(&fx, &logind, clock);
    fx.camera.bump();
    assert_eq!(
        worker.tick().await,
        PresenceTick::Skipped(SkipReason::InGrace)
    );
    OFFSET.fetch_add(1000 * MS_NS, Ordering::SeqCst);
    assert_eq!(
        worker.tick().await,
        PresenceTick::Skipped(SkipReason::CameraTrustSuspended)
    );
    assert_eq!(
        SkipReason::CameraTrustSuspended.as_str(),
        "camera_trust_suspended"
    );
    assert_eq!(logind.unlock_calls(), 0);
    assert_eq!(fx.parts.camera.wakes(), 0);
    assert_eq!(fx.parts.tracked_uids(), 0);
}

/// CRR15: a camera change during a presence scan never unlocks.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_crr15_presence_camera_change_during_the_scan_never_unlocks() {
    test_clock!(OFFSET, clock);
    let fx = fixture(clock, UID).await;
    let camera = Arc::clone(&fx.camera);
    let bumped = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let once = Arc::clone(&bumped);
    fx.parts.set_extractor_hook(move || {
        if !once.swap(true, Ordering::SeqCst) {
            camera.bump();
        }
    });
    let logind = MockPresenceLogind::default();
    logind.set_sessions(vec![locked_session("2", UID, "alice")]);
    let mut worker = worker(&fx, &logind, clock);
    assert_eq!(
        worker.tick().await,
        PresenceTick::Skipped(SkipReason::InGrace)
    );
    OFFSET.fetch_add(1000 * MS_NS, Ordering::SeqCst);
    assert_eq!(
        worker.tick().await,
        PresenceTick::Scanned(ScanOutcome::CameraChanged)
    );
    assert!(bumped.load(Ordering::SeqCst));
    assert_eq!(logind.unlock_calls(), 0, "no unlock after a camera change");
}

// ---------------------------------------------------------------------------------------
// Daemon resolver
// ---------------------------------------------------------------------------------------

struct FakeEnumerator(Vec<CameraDeviceInfo>);

impl CameraEnumerator for FakeEnumerator {
    fn capture_devices(&self) -> Vec<CameraDeviceInfo> {
        self.0.clone()
    }
    fn by_id_aliases(&self) -> Vec<(PathBuf, PathBuf)> {
        Vec::new()
    }
}

/// CRR16: the daemon resolver keeps the unpinned auto selection (boot race) and, once a
/// sensor type is pinned, never returns a node of another type.
#[test]
fn test_crr16_daemon_resolver_never_falls_back_once_pinned() {
    let rgb_only = FakeEnumerator(vec![CameraDeviceInfo {
        path: PathBuf::from("/dev/video0"),
        card_name: "Integrated Camera: Integrated C".into(),
        supported_formats: vec![PixelFormat::Yuyv],
    }]);
    let resolver = AutoCameraResolver::with_enumerator(SensorPreference::PreferIr, rgb_only);
    assert_eq!(resolver.resolve(), Some(PathBuf::from("/dev/video0")));
    assert_eq!(
        resolver.resolve_for(None),
        Some(PathBuf::from("/dev/video0"))
    );
    assert_eq!(resolver.resolve_for(Some(SensorType::Infrared)), None);
    assert_eq!(
        resolver.resolve_for(Some(SensorType::Rgb)),
        Some(PathBuf::from("/dev/video0"))
    );
}
