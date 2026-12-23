//! LMV5–LMV8 (GitHub #908, owner decisions of 2026-12-23; spec
//! `AI/architect_spec_lost_mode_v2.md` sections 2.3, 3.2 and 4): the persistent state directory
//! of the lost-mode latch, the lock on arming, and the remote unlock refused in lost mode.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite uses direct assertions"
)]

use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use soos_daemon::config::DispatcherConfig;
use soos_daemon::dead_man::{BootClock, DeadManRule};
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::lost_mode::{LostMode, LOST_MODE_FLAG};
use soos_daemon::lost_mode_guard::{
    prepare_state_dir, spawn_lost_mode_lock, StateDirOutcome, LOST_MODE_LOCK_TIMEOUT_MS,
    LOST_MODE_POLL_INTERVAL_MS,
};
use soos_daemon::{LockFailure, SessionLocker};
use soos_hwkey::KeyMode;
use soos_protocol::codec::decode;
use soos_protocol::message::encode_request;
use soos_protocol::types::{
    ReasonClass, Request, RequestKind, Response, Verdict, CURRENT_VERSION, REQUEST_ID_LEN,
};

const HOUR_NS: u64 = 3_600_000_000_000;
const POLL: Duration = Duration::from_millis(20);

fn own_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

// ---------------------------------------------------------------------------------------
// LMV5: the persistent state directory
// ---------------------------------------------------------------------------------------

/// LMV5: a missing state directory is created `0750`, with the group of the runtime directory.
#[test]
fn test_lmv5_missing_state_dir_is_created_0750_with_the_runtime_group() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("run");
    std::fs::create_dir(&runtime).unwrap();
    let state = root.path().join("latch");
    assert_eq!(
        prepare_state_dir(&state, &runtime).unwrap(),
        StateDirOutcome::Created
    );
    let meta = std::fs::symlink_metadata(&state).unwrap();
    assert!(meta.is_dir());
    assert_eq!(meta.permissions().mode() & 0o7777, 0o750);
    assert_eq!(
        meta.gid(),
        std::fs::metadata(&runtime).unwrap().gid(),
        "the group of the runtime directory (root:soos in production)"
    );
    assert_eq!(
        prepare_state_dir(&state, &runtime).unwrap(),
        StateDirOutcome::Unchanged
    );
}

/// LMV5: a state directory with wider bits is narrowed back to `0750`, never widened.
#[test]
fn test_lmv5_wider_mode_is_repaired() {
    let root = tempfile::tempdir().unwrap();
    let state = root.path().join("latch");
    std::fs::create_dir(&state).unwrap();
    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o777)).unwrap();
    assert_eq!(
        prepare_state_dir(&state, root.path()).unwrap(),
        StateDirOutcome::Repaired
    );
    assert_eq!(
        std::fs::symlink_metadata(&state)
            .unwrap()
            .permissions()
            .mode()
            & 0o7777,
        0o750
    );
}

/// LMV5: a symlink or a non-directory is refused and never followed or modified.
#[test]
fn test_lmv5_symlink_or_file_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("elsewhere");
    std::fs::create_dir(&target).unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o777)).unwrap();
    let link = root.path().join("latch");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(prepare_state_dir(&link, root.path()).is_err());
    assert_eq!(
        std::fs::metadata(&target).unwrap().permissions().mode() & 0o7777,
        0o777,
        "the symlink target is untouched"
    );

    let file = root.path().join("file");
    std::fs::write(&file, b"").unwrap();
    assert!(prepare_state_dir(&file, root.path()).is_err());
    assert!(prepare_state_dir(&root.path().join("no").join("parent"), root.path()).is_err());
}

// ---------------------------------------------------------------------------------------
// LMV6: lock on arming
// ---------------------------------------------------------------------------------------

#[derive(Clone, Default)]
struct Locker {
    calls: Arc<AtomicUsize>,
    fail: Arc<AtomicBool>,
}

impl SessionLocker for Locker {
    async fn lock_seat_sessions(&self) -> Result<usize, LockFailure> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail.load(Ordering::SeqCst) {
            Err(LockFailure::Refused)
        } else {
            Ok(1)
        }
    }
}

impl Locker {
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

fn latch(runtime: &Path, state: &Path) -> LostMode {
    LostMode::new(runtime.to_path_buf()).with_state_dir(state.to_path_buf())
}

async fn wait_for_calls(locker: &Locker, at_least: usize) {
    for _ in 0..200 {
        if locker.calls() >= at_least {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!(
        "expected at least {at_least} lock calls, got {}",
        locker.calls()
    );
}

/// LMV6: the bounds of the task.
#[test]
fn test_lmv6_poll_and_lock_bounds() {
    assert_eq!(LOST_MODE_POLL_INTERVAL_MS, 1_000);
    assert_eq!(LOST_MODE_LOCK_TIMEOUT_MS, 3_000);
}

/// LMV6: arming through the daemon (`LostMode::arm`, the dispatcher and companion path) and a
/// root write of the latch file (the `soos-admin lost-mode arm` path) both lock the seat
/// sessions once.
#[tokio::test]
async fn test_lmv6_arming_locks_the_seat_sessions_once() {
    for cli_write in [false, true] {
        let (runtime, state) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let lost = latch(runtime.path(), state.path());
        let locker = Locker::default();
        let task = spawn_lost_mode_lock(lost.clone(), None, locker.clone(), POLL);
        tokio::time::sleep(POLL * 3).await;
        assert_eq!(locker.calls(), 0, "nothing armed, nothing locked");
        if cli_write {
            std::fs::write(state.path().join(LOST_MODE_FLAG), b"").unwrap();
        } else {
            lost.arm().unwrap();
        }
        wait_for_calls(&locker, 1).await;
        tokio::time::sleep(POLL * 5).await;
        assert_eq!(locker.calls(), 1, "one lock per arming, no lock loop");
        task.stop();
    }
}

/// LMV6: a latch already armed when the daemon starts (after a reboot or a restart) does not
/// lock: only an arming the running daemon observes does.
#[tokio::test]
async fn test_lmv6_latch_armed_at_start_does_not_lock() {
    let (runtime, state) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let lost = latch(runtime.path(), state.path());
    lost.arm().unwrap();
    let locker = Locker::default();
    let task = spawn_lost_mode_lock(lost, None, locker.clone(), POLL);
    tokio::time::sleep(POLL * 6).await;
    assert_eq!(locker.calls(), 0);
    task.stop();
}

/// LMV6: a failed lock never touches the latch and is retried a bounded number of times.
#[tokio::test]
async fn test_lmv6_failed_lock_keeps_the_latch_and_is_retried_bounded() {
    let (runtime, state) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let lost = latch(runtime.path(), state.path());
    let locker = Locker::default();
    locker.fail.store(true, Ordering::SeqCst);
    let task = spawn_lost_mode_lock(lost.clone(), None, locker.clone(), POLL);
    lost.arm().unwrap();
    wait_for_calls(&locker, 3).await;
    tokio::time::sleep(POLL * 6).await;
    assert_eq!(
        locker.calls(),
        3,
        "LOST_MODE_LOCK_ATTEMPTS attempts, then none"
    );
    assert!(lost.is_engaged(), "the latch stays armed");
    task.stop();
}

/// A settable boot clock for the dead-man rule.
fn clock(now: &Arc<AtomicU64>) -> BootClock {
    let now = Arc::clone(now);
    Arc::new(move || Ok(now.load(Ordering::SeqCst)))
}

/// LMV6: the dead-man rule arms and locks within one poll, even with presence off and no face
/// request (the task evaluates the rule).
#[tokio::test]
async fn test_lmv6_dead_man_expiry_arms_and_locks() {
    let (runtime, state) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let lost = latch(runtime.path(), state.path());
    let now = Arc::new(AtomicU64::new(HOUR_NS));
    let rule = Arc::new(DeadManRule::open_with_clock(
        lost.clone(),
        Duration::from_secs(3600),
        clock(&now),
    ));
    let locker = Locker::default();
    let task = spawn_lost_mode_lock(lost.clone(), Some(rule), locker.clone(), POLL);
    tokio::time::sleep(POLL * 3).await;
    assert_eq!(locker.calls(), 0);
    now.store(3 * HOUR_NS, Ordering::SeqCst);
    wait_for_calls(&locker, 1).await;
    assert!(
        state.path().join(LOST_MODE_FLAG).exists(),
        "the rule armed the persistent latch"
    );
    assert!(
        runtime.path().join("dead-man-stamp").exists(),
        "the boot-clock stamp stays in the runtime directory"
    );
    task.stop();
}

/// LMV6: a latch the dead-man rule armed stays cleared once root clears it (the clear counts as
/// an owner action and restarts the countdown), instead of being re-armed and re-locked by the
/// next evaluation; the next expiry arms and locks again.
#[tokio::test]
async fn test_lmv6_root_clear_of_a_dead_man_latch_sticks() {
    let (runtime, state) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let lost = latch(runtime.path(), state.path());
    let now = Arc::new(AtomicU64::new(HOUR_NS));
    let rule = Arc::new(DeadManRule::open_with_clock(
        lost.clone(),
        Duration::from_secs(3600),
        clock(&now),
    ));
    let locker = Locker::default();
    let task = spawn_lost_mode_lock(lost.clone(), Some(Arc::clone(&rule)), locker.clone(), POLL);
    now.store(3 * HOUR_NS, Ordering::SeqCst);
    wait_for_calls(&locker, 1).await;

    // `sudo soos-admin lost-mode clear`.
    std::fs::remove_file(state.path().join(LOST_MODE_FLAG)).unwrap();
    tokio::time::sleep(POLL * 8).await;
    assert!(!lost.is_engaged(), "the clear sticks");
    assert!(!rule.enforce(), "and a face request does not re-arm it");
    assert_eq!(locker.calls(), 1, "no new lock");
    assert_eq!(
        rule.last_success_ns(),
        3 * HOUR_NS,
        "the countdown restarted"
    );

    now.store(5 * HOUR_NS, Ordering::SeqCst);
    wait_for_calls(&locker, 2).await;
    assert!(lost.is_engaged());
    task.stop();
}

// ---------------------------------------------------------------------------------------
// LMV7: the remote unlock permit is refused in lost mode
// ---------------------------------------------------------------------------------------

struct Daemon {
    sock: PathBuf,
    _dir: tempfile::TempDir,
}

fn daemon(lost: Option<LostMode>, mode: KeyMode) -> Daemon {
    let dir = tempfile::tempdir().unwrap();
    let health = Arc::new(HealthState::new());
    health.set_socket_ready(true);
    let mut dispatcher = ConnectionDispatcher::new(
        DispatcherConfig {
            max_concurrent_connections: 8,
            connection_timeout: Duration::from_millis(2_000),
            enforce_active_session: false,
            logind_sessions_dir: dir.path().join("sessions"),
        },
        health,
    )
    .with_key_mode(mode);
    if let Some(lost) = lost {
        dispatcher = dispatcher.with_lost_mode(lost);
    }
    let sock = dir.path().join("daemon.sock");
    let listener = UnixListener::bind(&sock).unwrap();
    let dispatcher = Arc::new(dispatcher);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let disp = Arc::clone(&dispatcher);
            tokio::spawn(async move {
                let _ = disp.handle_connection(stream).await;
            });
        }
    });
    Daemon { sock, _dir: dir }
}

async fn ask(daemon: &Daemon, kind: RequestKind) -> (Verdict, ReasonClass) {
    let request = Request {
        version: CURRENT_VERSION,
        kind,
        request_id: [0x24; REQUEST_ID_LEN],
        uid_hint: own_uid(),
        service: "soos-remote".into(),
        deadline_monotonic_ns: u64::MAX,
    };
    let mut stream = UnixStream::connect(&daemon.sock).await.unwrap();
    stream
        .write_all(&encode_request(&request).unwrap())
        .await
        .unwrap();
    stream.flush().await.unwrap();
    let mut len = [0u8; 4];
    tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut len))
        .await
        .expect("the daemon answers within the bound")
        .unwrap();
    let mut frame = len.to_vec();
    frame.resize(4 + u32::from_be_bytes(len) as usize, 0);
    stream.read_exact(&mut frame[4..]).await.unwrap();
    let response = decode::<Response>(&frame).unwrap();
    assert!(response.matches_request(&request.request_id));
    (response.verdict, response.reason_class)
}

const LOST_MODE_REFUSAL: (Verdict, ReasonClass) =
    (Verdict::Unavailable, ReasonClass::PolicyRefused);

/// LMV7: with the latch armed (in either location) the permit is refused with
/// `Unavailable`/`PolicyRefused`, whatever the key mode; unarmed, the answers are unchanged.
#[tokio::test]
async fn test_lmv7_armed_latch_refuses_the_remote_unlock_permit() {
    let (runtime, state) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let lost = latch(runtime.path(), state.path());
    for mode in [KeyMode::Off, KeyMode::Fallback, KeyMode::KeyOnly] {
        let unarmed = daemon(Some(lost.clone()), mode);
        let before = ask(&unarmed, RequestKind::RemoteUnlockPermit).await;
        assert_ne!(before, LOST_MODE_REFUSAL, "{mode:?}");
    }
    let off = daemon(Some(lost.clone()), KeyMode::Off);
    assert_eq!(
        ask(&off, RequestKind::RemoteUnlockPermit).await,
        (Verdict::Allow, ReasonClass::PolicyRefused)
    );

    lost.arm().unwrap();
    for mode in [
        KeyMode::Off,
        KeyMode::Fallback,
        KeyMode::KeyOnly,
        KeyMode::KeyAndFace,
    ] {
        let armed = daemon(Some(lost.clone()), mode);
        for kind in [
            RequestKind::RemoteUnlockPermit,
            RequestKind::RemoteUnlockGate,
        ] {
            assert_eq!(
                ask(&armed, kind).await,
                LOST_MODE_REFUSAL,
                "{mode:?} {kind:?}"
            );
        }
    }
    let gate = daemon(None, KeyMode::Off);
    assert_eq!(
        ask(&gate, RequestKind::RemoteUnlockGate).await,
        (Verdict::Allow, ReasonClass::PolicyRefused),
        "no latch wired: unchanged"
    );

    // The legacy runtime latch of an upgrade refuses too.
    std::fs::remove_file(state.path().join(LOST_MODE_FLAG)).unwrap();
    std::fs::write(runtime.path().join(LOST_MODE_FLAG), b"").unwrap();
    let legacy = daemon(Some(lost.clone()), KeyMode::Off);
    assert_eq!(
        ask(&legacy, RequestKind::RemoteUnlockPermit).await,
        LOST_MODE_REFUSAL
    );
}

/// LMV7: an unreadable latch location counts as armed for the permit too (fail closed).
#[tokio::test]
async fn test_lmv7_odd_latch_entry_refuses_the_permit() {
    let runtime = tempfile::tempdir().unwrap();
    let file_dir = runtime.path().join("not-a-dir");
    std::fs::write(&file_dir, b"").unwrap();
    let lost = latch(runtime.path(), &file_dir);
    let d = daemon(Some(lost), KeyMode::Off);
    assert_eq!(
        ask(&d, RequestKind::RemoteUnlockPermit).await,
        LOST_MODE_REFUSAL
    );
}
