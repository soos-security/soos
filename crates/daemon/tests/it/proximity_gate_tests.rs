//! Contract tests of the proximity gate and the walk-away lock in `soos-daemon` (GitHub #683,
//! with the daemon wiring left on #682; ADR 2026-12-12 "Proximity Gate and Walk-Away Lock";
//! matrix PXY25–PXY29; the calibrated pairing of #682: PXY38).
//!
//! Nothing here talks to the system bus: BlueZ is the steady-state [`PhoneDouble`], logind's
//! lock action the counting [`LockerDouble`] (`AI/MOCK_STRATEGY.md` "Proximity Token Doubles"),
//! and the camera the shared `SpyCamera` (zero wakes and captures are asserted through it).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite uses direct assertions"
)]

use crate::common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use common::{
    build_pipeline, build_worker, fast_presence_config, locked_session, sid, PipelineOptions,
    PipelineParts, ScriptedAccountGuard, MS_NS,
};
use soos_daemon::config::{AuthConfig, DaemonConfig, DispatcherConfig, ElevationPolicy};
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::pipeline::current_monotonic_nanos;
use soos_daemon::presence::account::AccountState;
use soos_daemon::presence::worker::{PresenceTick, ScanOutcome, SkipReason};
use soos_daemon::proximity::gate::load_pairing;
use soos_daemon::proximity::{
    health_of, BluezAdapter, BluezError, HealthNotice, LockFailure, PairingStore, ProximityGate,
    ProximityMonitor, ProximityRunner, SessionLocker, GATE_STALE_AFTER_MS, STATUS_FILE,
    STATUS_FILE_MODE, UNAVAILABLE_AFTER_FAILURES, WALK_AWAY_LOCK_TIMEOUT_MS,
};
use soos_daemon::proximity::{supervise_runner, PROXIMITY_POLL_INTERVAL_MS};
use soos_protocol::codec::{decode, encode};
use soos_protocol::types::{ReasonClass, Request, RequestKind, Response, Verdict, CURRENT_VERSION};
use soos_proximity::{
    decode_status, AdapterHealth, DeviceId, DevicePublicKey, GateDecision, GateMode, GatePath,
    IdentityAddress, IgnoreReason, PairedDevice, PairingState, ProximityConfig, ProximityState,
    RefuseReason, WalkAwayTimer, DEVICE_ID_LEN, PUBLIC_KEY_LEN,
};

// ---------------------------------------------------------------------------------------------
// Doubles
// ---------------------------------------------------------------------------------------------

/// What every BlueZ call of the double answers until changed.
#[derive(Debug, Clone, Copy)]
enum Phone {
    /// The phone is seen at this RSSI.
    Seen(i16),
    /// The adapter works but the phone is not in range (`Ok(None)`).
    Silent,
    /// Every call fails with this error.
    Fail(BluezError),
    /// Every call never answers.
    Hang,
}

/// Steady-state BlueZ double: every call answers according to the current [`Phone`].
#[derive(Clone)]
struct PhoneDouble(Arc<Mutex<Phone>>);

impl PhoneDouble {
    fn new(phone: Phone) -> Self {
        Self(Arc::new(Mutex::new(phone)))
    }

    fn set(&self, phone: Phone) {
        *self.0.lock().unwrap() = phone;
    }

    fn get(&self) -> Phone {
        *self.0.lock().unwrap()
    }
}

impl BluezAdapter for PhoneDouble {
    async fn connect(&self) -> Result<(), BluezError> {
        match self.get() {
            Phone::Fail(error) => Err(error),
            Phone::Hang => std::future::pending().await,
            _ => Ok(()),
        }
    }

    async fn start_discovery(&self, _target: &IdentityAddress) -> Result<(), BluezError> {
        self.connect().await
    }

    async fn device_rssi(&self, _target: &IdentityAddress) -> Result<Option<i16>, BluezError> {
        match self.get() {
            Phone::Seen(value) => Ok(Some(value)),
            Phone::Silent => Ok(None),
            Phone::Fail(error) => Err(error),
            Phone::Hang => std::future::pending().await,
        }
    }
}

/// Counting lock action double.
#[derive(Clone, Default)]
struct LockerDouble {
    calls: Arc<AtomicUsize>,
    fail: Arc<Mutex<Option<LockFailure>>>,
    hang: Arc<std::sync::atomic::AtomicBool>,
}

impl LockerDouble {
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl SessionLocker for LockerDouble {
    async fn lock_seat_sessions(&self) -> Result<usize, LockFailure> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.hang.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        match *self.fail.lock().unwrap() {
            Some(failure) => Err(failure),
            None => Ok(1),
        }
    }
}

fn phone() -> PairedDevice {
    let mut key = [0x42_u8; PUBLIC_KEY_LEN];
    key[0] = 0x04;
    PairedDevice::new(
        DeviceId::from_bytes([0x11; DEVICE_ID_LEN]),
        IdentityAddress::parse("A4:C1:38:00:11:22").unwrap(),
        DevicePublicKey::from_sec1_uncompressed(&key).unwrap(),
    )
}

const DEADLINE: Duration = Duration::from_millis(60);
const STRONG: i16 = -50;
const WEAK: i16 = -95;

fn runner(
    double: &PhoneDouble,
    mode: GateMode,
    walk_away_s: Option<u64>,
    locker: &LockerDouble,
) -> ProximityRunner<PhoneDouble, LockerDouble> {
    let monitor = ProximityMonitor::new(
        double.clone(),
        phone(),
        ProximityConfig::default(),
        DEADLINE,
        0,
    )
    .unwrap();
    let gate = ProximityGate::new(mode, walk_away_s.is_some(), PairingState::Paired);
    let timer = walk_away_s.map(|s| WalkAwayTimer::new(s).unwrap());
    ProximityRunner::new(monitor, gate, timer, locker.clone())
}

/// Steps the runner from `from` to `to` (inclusive) every 500 ms; returns the reports.
async fn drive(
    r: &mut ProximityRunner<PhoneDouble, LockerDouble>,
    from: u64,
    to: u64,
) -> Vec<(u64, soos_daemon::proximity::StepReport)> {
    let mut out = Vec::new();
    let mut now = from;
    while now <= to {
        out.push((now, r.step(now).await));
        now += 500;
    }
    out
}

// ---------------------------------------------------------------------------------------------
// PXY25: the shared gate handle and the adapter health mapping
// ---------------------------------------------------------------------------------------------

/// PXY25: a fresh gate is `Uncertain` with an `Unknown` adapter and refuses with a covering mode
/// and a paired phone; updates are seen by every clone.
#[test]
fn test_pxy25_gate_handle_starts_closed_and_shares_updates() {
    let gate = ProximityGate::new(GateMode::FaceAndPresence, true, PairingState::Paired);
    assert_eq!(gate.state(), ProximityState::Uncertain);
    assert_eq!(gate.health(), AdapterHealth::Unknown);
    assert_eq!(
        gate.check(GatePath::Face),
        GateDecision::Refuse(RefuseReason::Uncertain)
    );
    let clone = gate.clone();
    clone.update(ProximityState::Near, AdapterHealth::Working);
    assert_eq!(gate.check(GatePath::Face), GateDecision::Allow);
    assert_eq!(gate.check(GatePath::Presence), GateDecision::Allow);
    clone.update(ProximityState::Away, AdapterHealth::Working);
    assert_eq!(
        gate.check(GatePath::Presence),
        GateDecision::Refuse(RefuseReason::Away)
    );
    clone.update(ProximityState::Uncertain, AdapterHealth::Off);
    assert_eq!(
        gate.check(GatePath::Face),
        GateDecision::Ignored(IgnoreReason::AdapterOff)
    );
    let status = gate.status();
    assert_eq!(status.gate, GateMode::FaceAndPresence);
    assert!(status.walk_away);
    assert_eq!(status.pairing, PairingState::Paired);
    assert_eq!(status.state, ProximityState::Uncertain);
    assert_eq!(status.adapter, AdapterHealth::Off);
}

/// PXY25 (candid review of #683, MINOR 1): a reading older than `GATE_STALE_AFTER_MS` reads
/// `Uncertain` with an `Unknown` adapter and refuses, whatever it said: a stale `Near` never
/// allows and a stale `Off` never ignores. A runner marked dead refuses for good.
#[test]
fn test_pxy25_stale_reading_and_dead_runner_refuse() {
    assert_eq!(GATE_STALE_AFTER_MS, 5_000);
    let gate = ProximityGate::new(GateMode::FaceAndPresence, false, PairingState::Paired);
    for (state, health, fresh) in [
        (
            ProximityState::Near,
            AdapterHealth::Working,
            GateDecision::Allow,
        ),
        (
            ProximityState::Uncertain,
            AdapterHealth::Off,
            GateDecision::Ignored(IgnoreReason::AdapterOff),
        ),
        (
            ProximityState::Uncertain,
            AdapterHealth::Broken,
            GateDecision::Ignored(IgnoreReason::AdapterBroken),
        ),
    ] {
        gate.update_at(state, health, 1_000);
        for path in [GatePath::Face, GatePath::Presence] {
            assert_eq!(gate.check_at(path, 1_000), fresh);
            assert_eq!(gate.check_at(path, 1_000 + GATE_STALE_AFTER_MS), fresh);
            assert_eq!(
                gate.check_at(path, 1_001 + GATE_STALE_AFTER_MS),
                GateDecision::Refuse(RefuseReason::Uncertain),
                "{state:?} {health:?}"
            );
        }
        let stale = gate.inputs_at(1_001 + GATE_STALE_AFTER_MS);
        assert_eq!(stale.state, ProximityState::Uncertain);
        assert_eq!(stale.health, AdapterHealth::Unknown);
    }
    // Not paired still ignores and an invalid store still refuses, stale or not.
    let unpaired = ProximityGate::new(GateMode::FaceAndPresence, false, PairingState::NotPaired);
    assert_eq!(
        unpaired.check_at(GatePath::Face, u64::MAX),
        GateDecision::Ignored(IgnoreReason::NotPaired)
    );
    // A dead runner: refuses at once, and later updates are dropped.
    gate.update(ProximityState::Near, AdapterHealth::Working);
    assert_eq!(gate.check(GatePath::Face), GateDecision::Allow);
    assert!(!gate.runner_dead());
    gate.mark_runner_dead();
    assert!(gate.runner_dead());
    gate.update(ProximityState::Near, AdapterHealth::Working);
    for path in [GatePath::Face, GatePath::Presence] {
        assert_eq!(
            gate.check(path),
            GateDecision::Refuse(RefuseReason::Uncertain)
        );
    }
    let status = gate.status();
    assert_eq!(status.state, ProximityState::Uncertain);
    assert_eq!(status.adapter, AdapterHealth::Unknown);
}

/// PXY25: `PoweredOff` is off, `AdapterMissing` is missing, every other error is broken.
#[test]
fn test_pxy25_adapter_errors_map_to_health() {
    assert_eq!(health_of(BluezError::PoweredOff), AdapterHealth::Off);
    assert_eq!(
        health_of(BluezError::AdapterMissing),
        AdapterHealth::Missing
    );
    for broken in [
        BluezError::BusUnavailable,
        BluezError::Timeout,
        BluezError::Malformed,
        BluezError::Call,
    ] {
        assert_eq!(health_of(broken), AdapterHealth::Broken);
    }
}

/// PXY25: the pairing at start-up: none ignores the gate, a refused store refuses it.
#[test]
fn test_pxy25_load_pairing() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("proximity");
    let store = PairingStore::new(&dir);
    assert_eq!(load_pairing(&store), (PairingState::NotPaired, None));
    store.save(&phone()).unwrap();
    let (state, loaded) = load_pairing(&store);
    assert_eq!(state, PairingState::Paired);
    assert_eq!(loaded.unwrap().id(), phone().id());
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(load_pairing(&store), (PairingState::Invalid, None));
}

// ---------------------------------------------------------------------------------------------
// PXY26: the runner with the mock adapter: gate, "ignore when broken" logged once, walk-away
// ---------------------------------------------------------------------------------------------

/// PXY26: a strong signal opens the gate, a weak one closes it, with a working adapter.
#[tokio::test]
async fn test_pxy26_runner_feeds_the_gate() {
    let double = PhoneDouble::new(Phone::Seen(STRONG));
    let locker = LockerDouble::default();
    let mut r = runner(&double, GateMode::FaceAndPresence, None, &locker);
    let gate = r.gate().clone();
    assert!(!gate.check(GatePath::Face).allows(), "closed before Near");
    drive(&mut r, 0, 3_000).await;
    assert_eq!(gate.state(), ProximityState::Near);
    assert_eq!(gate.health(), AdapterHealth::Working);
    assert_eq!(gate.check(GatePath::Face), GateDecision::Allow);
    double.set(Phone::Seen(WEAK));
    drive(&mut r, 3_500, 20_000).await;
    assert_eq!(gate.state(), ProximityState::Away);
    assert_eq!(
        gate.check(GatePath::Face),
        GateDecision::Refuse(RefuseReason::Away)
    );
    assert_eq!(locker.calls(), 0, "walk-away lock off");
}

/// PXY26: Bluetooth off, missing or broken ignores the gate; each condition is noticed (and
/// logged) exactly once however many polls fail, and the recovery once.
#[tokio::test]
async fn test_pxy26_unavailable_adapter_ignores_the_gate_and_is_noticed_once() {
    for (error, health, reason) in [
        (
            BluezError::PoweredOff,
            AdapterHealth::Off,
            IgnoreReason::AdapterOff,
        ),
        (
            BluezError::AdapterMissing,
            AdapterHealth::Missing,
            IgnoreReason::AdapterMissing,
        ),
        (
            BluezError::Call,
            AdapterHealth::Broken,
            IgnoreReason::AdapterBroken,
        ),
        (
            BluezError::Malformed,
            AdapterHealth::Broken,
            IgnoreReason::AdapterBroken,
        ),
    ] {
        let double = PhoneDouble::new(Phone::Seen(WEAK));
        let locker = LockerDouble::default();
        let mut r = runner(&double, GateMode::FaceAndPresence, Some(10), &locker);
        let gate = r.gate().clone();
        drive(&mut r, 0, 1_000).await;
        double.set(Phone::Fail(error));
        let reports = drive(&mut r, 1_500, 60_000).await;
        let notices: Vec<_> = reports.iter().filter_map(|(_, rep)| rep.notice).collect();
        assert_eq!(
            notices,
            vec![HealthNotice::GateIgnored(health)],
            "{error:?}"
        );
        assert_eq!(gate.health(), health);
        assert_eq!(gate.check(GatePath::Face), GateDecision::Ignored(reason));
        assert_eq!(
            gate.check(GatePath::Presence),
            GateDecision::Ignored(reason)
        );
        assert_eq!(locker.calls(), 0, "an unavailable adapter never locks");
        double.set(Phone::Seen(STRONG));
        let reports = drive(&mut r, 60_500, 65_000).await;
        let notices: Vec<_> = reports.iter().filter_map(|(_, rep)| rep.notice).collect();
        assert_eq!(notices, vec![HealthNotice::AdapterRestored]);
        assert_eq!(gate.check(GatePath::Face), GateDecision::Allow);
    }
}

/// PXY26: a BlueZ call that never answers is a broken adapter (ignored) after
/// `UNAVAILABLE_AFTER_FAILURES` polls in a row, refusing until then, and every step stays
/// bounded by the monitor deadline.
#[tokio::test]
async fn test_pxy26_hanging_adapter_is_broken_and_bounded() {
    let double = PhoneDouble::new(Phone::Hang);
    let locker = LockerDouble::default();
    let mut r = runner(&double, GateMode::FaceAndPresence, None, &locker);
    assert_eq!(UNAVAILABLE_AFTER_FAILURES, 3);
    let mut report = None;
    for step in 0..u64::from(UNAVAILABLE_AFTER_FAILURES) {
        if let Some(previous) = report.take() {
            let previous: soos_daemon::proximity::StepReport = previous;
            assert_eq!(previous.notice, None, "step {step}");
            assert_eq!(
                r.gate().check(GatePath::Face),
                GateDecision::Refuse(RefuseReason::Uncertain),
                "step {step}"
            );
        }
        let started = std::time::Instant::now();
        report = Some(
            tokio::time::timeout(Duration::from_secs(5), r.step(step * 500))
                .await
                .expect("a step is bounded"),
        );
        assert!(started.elapsed() < DEADLINE * 10);
    }
    let report = report.unwrap();
    assert_eq!(
        report.notice,
        Some(HealthNotice::GateIgnored(AdapterHealth::Broken))
    );
    assert_eq!(
        r.gate().check(GatePath::Face),
        GateDecision::Ignored(IgnoreReason::AdapterBroken)
    );
}

/// PXY26 (candid review of #683, MINOR 2): fewer than `UNAVAILABLE_AFTER_FAILURES` failed polls
/// in a row never ignore the gate: it refuses (`Uncertain`, adapter `Unknown`) and nothing is
/// noticed; a success resets the count.
#[tokio::test]
async fn test_pxy26_transient_adapter_errors_refuse_and_never_ignore() {
    for error in [
        BluezError::Timeout,
        BluezError::Call,
        BluezError::PoweredOff,
        BluezError::AdapterMissing,
    ] {
        let double = PhoneDouble::new(Phone::Seen(STRONG));
        let locker = LockerDouble::default();
        let mut r = runner(&double, GateMode::FaceAndPresence, None, &locker);
        let gate = r.gate().clone();
        drive(&mut r, 0, 3_000).await;
        assert_eq!(gate.check(GatePath::Face), GateDecision::Allow, "{error:?}");
        let mut now = 3_500;
        for _ in 0..3 {
            double.set(Phone::Fail(error));
            for _ in 1..UNAVAILABLE_AFTER_FAILURES {
                let report = r.step(now).await;
                now += 500;
                assert_eq!(report.notice, None, "{error:?}");
                assert_eq!(gate.health(), AdapterHealth::Unknown, "{error:?}");
                for path in [GatePath::Face, GatePath::Presence] {
                    assert_eq!(
                        gate.check(path),
                        GateDecision::Refuse(RefuseReason::Uncertain),
                        "{error:?}"
                    );
                }
            }
            double.set(Phone::Seen(STRONG));
            let report = r.step(now).await;
            now += 500;
            assert_eq!(report.notice, None, "{error:?}");
            assert_eq!(gate.health(), AdapterHealth::Working, "{error:?}");
        }
    }
}

/// PXY26: the walk-away lock fires once, at least the delay after the phone left, never twice
/// for one departure, and again after the phone came back and left again.
#[tokio::test]
async fn test_pxy26_walk_away_lock_fires_once_per_departure() {
    let double = PhoneDouble::new(Phone::Seen(STRONG));
    let locker = LockerDouble::default();
    let mut r = runner(&double, GateMode::Off, Some(10), &locker);
    drive(&mut r, 0, 3_000).await;
    assert_eq!(r.gate().state(), ProximityState::Near);
    let last_near = 3_000;
    double.set(Phone::Seen(WEAK));
    let reports = drive(&mut r, 3_500, 60_000).await;
    let fired: Vec<u64> = reports
        .iter()
        .filter(|(_, rep)| rep.lock.is_some())
        .map(|(t, _)| *t)
        .collect();
    assert_eq!(fired.len(), 1, "{fired:?}");
    assert!(fired[0] >= last_near + 10_000, "{fired:?}");
    assert_eq!(locker.calls(), 1);
    // Back, then away again: one more lock.
    double.set(Phone::Seen(STRONG));
    drive(&mut r, 60_500, 64_000).await;
    double.set(Phone::Silent);
    drive(&mut r, 64_500, 120_000).await;
    assert_eq!(locker.calls(), 2);
}

/// PXY26: `Uncertain` (signal inside the band) never locks.
#[tokio::test]
async fn test_pxy26_uncertain_never_locks() {
    let double = PhoneDouble::new(Phone::Seen(STRONG));
    let locker = LockerDouble::default();
    let mut r = runner(&double, GateMode::Off, Some(10), &locker);
    drive(&mut r, 0, 3_000).await;
    double.set(Phone::Seen(-72));
    drive(&mut r, 3_500, 120_000).await;
    assert_eq!(
        r.gate().state(),
        ProximityState::Near,
        "inside the band holds"
    );
    double.set(Phone::Fail(BluezError::Timeout));
    drive(&mut r, 120_500, 200_000).await;
    assert_eq!(r.gate().state(), ProximityState::Uncertain);
    assert_eq!(locker.calls(), 0);
}

/// PXY26: a failing or hanging lock action is reported and bounded, and not retried for the
/// same departure.
#[tokio::test]
async fn test_pxy26_lock_failure_is_bounded_and_not_retried() {
    for hang in [false, true] {
        let double = PhoneDouble::new(Phone::Seen(STRONG));
        let locker = LockerDouble::default();
        *locker.fail.lock().unwrap() = Some(LockFailure::Refused);
        locker.hang.store(hang, Ordering::SeqCst);
        let mut r = runner(&double, GateMode::Off, Some(10), &locker);
        drive(&mut r, 0, 3_000).await;
        double.set(Phone::Silent);
        let started = std::time::Instant::now();
        let reports = drive(&mut r, 3_500, 60_000).await;
        let locks: Vec<_> = reports.iter().filter_map(|(_, rep)| rep.lock).collect();
        let expected = if hang {
            LockFailure::Timeout
        } else {
            LockFailure::Refused
        };
        assert_eq!(locks, vec![Err(expected)]);
        assert!(started.elapsed() < Duration::from_millis(WALK_AWAY_LOCK_TIMEOUT_MS * 2));
    }
}

/// PXY26: the status file is written on change (`0640`, canonical record) and removed when the
/// runner stops.
#[tokio::test]
async fn test_pxy26_status_file_written_and_removed() {
    let temp = tempfile::tempdir().unwrap();
    let double = PhoneDouble::new(Phone::Seen(STRONG));
    let locker = LockerDouble::default();
    let mut r = runner(&double, GateMode::PresenceOnly, Some(30), &locker)
        .with_status_dir(temp.path().to_path_buf());
    drive(&mut r, 0, 3_000).await;
    let file = temp.path().join(STATUS_FILE);
    let meta = std::fs::symlink_metadata(&file).unwrap();
    assert!(meta.file_type().is_file());
    assert_eq!(meta.permissions().mode() & 0o7777, STATUS_FILE_MODE);
    assert_eq!(STATUS_FILE_MODE, 0o640);
    let status = decode_status(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(status.gate, GateMode::PresenceOnly);
    assert!(status.walk_away);
    assert_eq!(status.state, ProximityState::Near);
    assert_eq!(status.adapter, AdapterHealth::Working);
    double.set(Phone::Fail(BluezError::PoweredOff));
    for step in 0..u64::from(UNAVAILABLE_AFTER_FAILURES) {
        r.step(3_500 + step * 500).await;
    }
    let status = decode_status(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(status.adapter, AdapterHealth::Off);
    assert_eq!(status.state, ProximityState::Uncertain);

    let (stop, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(r.run(rx));
    tokio::time::sleep(Duration::from_millis(50)).await;
    stop.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("the runner stops")
        .unwrap();
    assert!(!file.exists(), "removed on stop");
    assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 0);
}

// ---------------------------------------------------------------------------------------------
// PXY27: the dispatcher (face `Auth`, elevation included)
// ---------------------------------------------------------------------------------------------

fn peer_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

struct Harness {
    parts: PipelineParts,
    sock: PathBuf,
    _dir: tempfile::TempDir,
}

async fn dispatcher_with(gate: Option<ProximityGate>) -> Harness {
    let mut options = PipelineOptions::new(current_monotonic_nanos);
    options.enrolled = vec![(peer_uid(), common::Enrollment::LiveIdentity)];
    let parts = build_pipeline(options).await;
    let dir = tempfile::tempdir().unwrap();
    let mut dispatcher = ConnectionDispatcher::with_pipeline(
        DispatcherConfig {
            max_concurrent_connections: 8,
            connection_timeout: Duration::from_secs(5),
            enforce_active_session: false,
            logind_sessions_dir: dir.path().join("sessions"),
        },
        Arc::new(HealthState::new()),
        parts.components.clone(),
    )
    .with_auth_config(AuthConfig {
        elevation: ElevationPolicy::Allow,
        ..AuthConfig::default()
    });
    if let Some(gate) = gate {
        dispatcher = dispatcher.with_proximity_gate(gate);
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
    Harness {
        parts,
        sock,
        _dir: dir,
    }
}

async fn auth(sock: &Path, service: &str, nonce: u8) -> Response {
    let req = Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id: [nonce; 32],
        uid_hint: peer_uid(),
        service: service.into(),
        deadline_monotonic_ns: u64::MAX,
    };
    let mut stream = UnixStream::connect(sock).await.unwrap();
    stream.write_all(&encode(&req).unwrap()).await.unwrap();
    let mut len = [0u8; 4];
    stream.read_exact(&mut len).await.unwrap();
    let size = u32::from_be_bytes(len) as usize;
    let mut frame = vec![0u8; 4 + size];
    frame[..4].copy_from_slice(&len);
    stream.read_exact(&mut frame[4..]).await.unwrap();
    decode::<Response>(&frame).unwrap()
}

const SERVICES: [&str; 5] = ["swaylock", "gdm-password", "sudo", "su", "polkit-1"];

/// PXY27: with the phone away or uncertain and a working adapter, every face `Auth` (lock
/// screen, login, `sudo`, `su`, polkit) is refused with the generic policy refusal before any
/// attempt, camera wake or capture.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_pxy27_away_or_uncertain_refuses_face_before_the_camera() {
    for state in [ProximityState::Away, ProximityState::Uncertain] {
        let gate = ProximityGate::new(GateMode::FaceAndPresence, false, PairingState::Paired);
        gate.update(state, AdapterHealth::Working);
        let h = dispatcher_with(Some(gate)).await;
        let attempts = h.parts.remaining_attempts(peer_uid());
        let captures = h.parts.camera.captures();
        let inferences = h.parts.inferences();
        for (i, service) in SERVICES.iter().enumerate() {
            let resp = auth(&h.sock, service, i as u8 + 1).await;
            assert_eq!(resp.verdict, Verdict::Unavailable, "{state:?} {service}");
            assert_eq!(resp.reason_class, ReasonClass::PolicyRefused);
        }
        assert_eq!(h.parts.camera.wakes(), 0, "no camera wake");
        assert_eq!(h.parts.camera.captures(), captures, "no capture");
        assert_eq!(h.parts.inferences(), inferences, "no inference");
        assert_eq!(
            h.parts.remaining_attempts(peer_uid()),
            attempts,
            "no attempt"
        );
    }
}

/// PXY27: Near allows; Bluetooth off, missing or broken ignores the gate; `presence_only` and
/// no gate leave face unchanged; no paired phone ignores the gate.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_pxy27_face_allowed_when_near_ignored_or_not_gated() {
    let cases: Vec<Option<ProximityGate>> = vec![
        None,
        Some({
            let g = ProximityGate::new(GateMode::FaceAndPresence, false, PairingState::Paired);
            g.update(ProximityState::Near, AdapterHealth::Working);
            g
        }),
        Some({
            let g = ProximityGate::new(GateMode::FaceAndPresence, false, PairingState::Paired);
            g.update(ProximityState::Uncertain, AdapterHealth::Off);
            g
        }),
        Some({
            let g = ProximityGate::new(GateMode::FaceAndPresence, false, PairingState::Paired);
            g.update(ProximityState::Uncertain, AdapterHealth::Broken);
            g
        }),
        Some({
            let g = ProximityGate::new(GateMode::FaceAndPresence, false, PairingState::Paired);
            g.update(ProximityState::Away, AdapterHealth::Missing);
            g
        }),
        Some({
            let g = ProximityGate::new(GateMode::PresenceOnly, false, PairingState::Paired);
            g.update(ProximityState::Away, AdapterHealth::Working);
            g
        }),
        Some(ProximityGate::new(
            GateMode::FaceAndPresence,
            false,
            PairingState::NotPaired,
        )),
    ];
    for (i, gate) in cases.into_iter().enumerate() {
        let h = dispatcher_with(gate).await;
        let resp = auth(&h.sock, "sudo", i as u8 + 1).await;
        assert_eq!(resp.verdict, Verdict::Allow, "case {i}");
    }
}

/// PXY27: an invalid pairing store refuses face (fail closed).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_pxy27_invalid_pairing_refuses_face() {
    let gate = ProximityGate::new(GateMode::FaceAndPresence, false, PairingState::Invalid);
    let h = dispatcher_with(Some(gate)).await;
    let resp = auth(&h.sock, "swaylock", 9).await;
    assert_eq!(resp.verdict, Verdict::Unavailable);
    assert_eq!(resp.reason_class, ReasonClass::PolicyRefused);
    assert_eq!(h.parts.camera.wakes(), 0);
}

// ---------------------------------------------------------------------------------------------
// PXY28: the presence worker
// ---------------------------------------------------------------------------------------------

const UID: u32 = 1000;

/// PXY28: a refusing gate skips presence before the lid check, the attempt and the camera.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_pxy28_refusing_gate_skips_presence_before_the_camera() {
    test_clock!(OFFSET, clock);
    for mode in [GateMode::FaceAndPresence, GateMode::PresenceOnly] {
        let mut fx = build_worker(
            PipelineOptions::new(clock),
            fast_presence_config(),
            ScriptedAccountGuard::always(AccountState::Usable),
        )
        .await;
        fx.logind
            .set_sessions(vec![locked_session("2", UID, "alice")]);
        let gate = ProximityGate::new(mode, false, PairingState::Paired);
        gate.update(ProximityState::Away, AdapterHealth::Working);
        fx.worker = fx.worker.with_proximity_gate(gate);
        assert_eq!(
            fx.worker.tick().await,
            PresenceTick::Skipped(SkipReason::InGrace)
        );
        OFFSET.fetch_add(1000 * MS_NS, Ordering::SeqCst);
        assert_eq!(
            fx.worker.tick().await,
            PresenceTick::Skipped(SkipReason::ProximityGate)
        );
        assert_eq!(fx.parts.camera.wakes(), 0);
        assert_eq!(fx.logind.lid_calls(), 0, "before the lid check");
        assert_eq!(fx.logind.unlock_calls(), 0);
    }
}

/// PXY28: Near, and an unavailable adapter (gate ignored), let presence unlock as before.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_pxy28_near_or_ignored_gate_lets_presence_unlock() {
    test_clock!(OFFSET, clock);
    for (state, health) in [
        (ProximityState::Near, AdapterHealth::Working),
        (ProximityState::Uncertain, AdapterHealth::Off),
        (ProximityState::Uncertain, AdapterHealth::Broken),
    ] {
        let mut fx = build_worker(
            PipelineOptions::new(clock),
            fast_presence_config(),
            ScriptedAccountGuard::always(AccountState::Usable),
        )
        .await;
        fx.logind
            .set_sessions(vec![locked_session("2", UID, "alice")]);
        let gate = ProximityGate::new(GateMode::FaceAndPresence, false, PairingState::Paired);
        gate.update(state, health);
        fx.worker = fx.worker.with_proximity_gate(gate);
        fx.worker.tick().await;
        OFFSET.fetch_add(1000 * MS_NS, Ordering::SeqCst);
        assert_eq!(
            fx.worker.tick().await,
            PresenceTick::Scanned(ScanOutcome::Unlocked {
                session: sid("2"),
                uid: UID,
            }),
            "{state:?} {health:?}"
        );
    }
}

/// PXY28: the phone leaving during the scan is caught by the re-check before `UnlockSession`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_pxy28_phone_leaving_during_the_scan_refuses_the_unlock() {
    test_clock!(OFFSET, clock);
    let mut fx = build_worker(
        PipelineOptions::new(clock),
        fast_presence_config(),
        ScriptedAccountGuard::always(AccountState::Usable),
    )
    .await;
    fx.logind
        .set_sessions(vec![locked_session("2", UID, "alice")]);
    let gate = ProximityGate::new(GateMode::FaceAndPresence, false, PairingState::Paired);
    gate.update(ProximityState::Near, AdapterHealth::Working);
    fx.worker = fx.worker.with_proximity_gate(gate.clone());
    fx.worker.tick().await;
    let leaving = gate.clone();
    fx.parts.set_extractor_hook(move || {
        leaving.update(ProximityState::Away, AdapterHealth::Working);
    });
    OFFSET.fetch_add(1000 * MS_NS, Ordering::SeqCst);
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Scanned(ScanOutcome::ProximityRefused)
    );
    assert_eq!(fx.logind.unlock_calls(), 0);
}

// ---------------------------------------------------------------------------------------------
// PXY29: `[proximity]` configuration
// ---------------------------------------------------------------------------------------------

/// PXY29: off by default; every documented value parses.
#[test]
fn test_pxy29_defaults_and_values() {
    let default = DaemonConfig::from_toml_str("").unwrap().proximity;
    assert_eq!(default.gate, GateMode::Off);
    assert!(!default.walk_away_lock);
    assert_eq!(default.walk_away_delay_s, 30);
    assert!(!default.enabled());
    assert!(default.walk_away_timer().is_none());

    let c = DaemonConfig::from_toml_str(
        "[proximity]\ngate = \"face_and_presence\"\nwalk_away_lock = true\nwalk_away_delay_s = 45\n",
    )
    .unwrap()
    .proximity;
    assert_eq!(c.gate, GateMode::FaceAndPresence);
    assert!(c.walk_away_lock);
    assert_eq!(c.walk_away_delay_s, 45);
    assert!(c.enabled());
    assert_eq!(c.walk_away_timer().unwrap().delay_ms(), 45_000);

    for (raw, mode) in [
        ("off", GateMode::Off),
        ("presence_only", GateMode::PresenceOnly),
        ("FACE_AND_PRESENCE", GateMode::FaceAndPresence),
    ] {
        let c = DaemonConfig::from_toml_str(&format!("[proximity]\ngate = \"{raw}\"\n"))
            .unwrap()
            .proximity;
        assert_eq!(c.gate, mode);
    }
    let walk_only = DaemonConfig::from_toml_str("[proximity]\nwalk_away_lock = true\n")
        .unwrap()
        .proximity;
    assert!(walk_only.enabled());
    assert_eq!(walk_only.walk_away_timer().unwrap().delay_ms(), 30_000);
}

/// PXY29: unknown values and unknown keys are refused; the error names the key, never the value.
#[test]
fn test_pxy29_unknown_values_and_keys_are_refused() {
    for (toml, key) in [
        ("gate = \"on\"", "gate"),
        ("gate = \"face\"", "gate"),
        ("gate = \"secretvalue\"", "gate"),
        ("walk_away_delay_s = 0", "walk_away_delay_s"),
        ("walk_away_delay_s = 9", "walk_away_delay_s"),
        ("walk_away_delay_s = 601", "walk_away_delay_s"),
        ("walk_away_delay_s = -30", "walk_away_delay_s"),
        ("walk_away_delay_s = \"30\"", "walk_away_delay_s"),
    ] {
        let err = DaemonConfig::from_toml_str(&format!("[proximity]\n{toml}\n"))
            .expect_err(toml)
            .to_string();
        assert!(err.contains(key), "{toml}: {err}");
        assert!(!err.contains("secretvalue"), "{err}");
    }
    for toml in [
        "gat = \"face_and_presence\"",
        "walk_away = true",
        "walk_away_lock = \"yes\"",
        "gate = 1",
    ] {
        assert!(
            DaemonConfig::from_toml_str(&format!("[proximity]\n{toml}\n")).is_err(),
            "{toml}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// PXY26 (candid review of #683, MINOR 1): the runner supervisor
// ---------------------------------------------------------------------------------------------

/// PXY26: a runner that dies (panic or return) before a stop marks the gate dead: it refuses,
/// and the status file says `Uncertain` with an `Unknown` adapter.
#[tokio::test]
async fn test_pxy26_dead_runner_closes_the_gate() {
    for panics in [true, false] {
        let temp = tempfile::tempdir().unwrap();
        let gate = ProximityGate::new(GateMode::FaceAndPresence, true, PairingState::Paired);
        gate.update(ProximityState::Near, AdapterHealth::Working);
        assert_eq!(gate.check(GatePath::Face), GateDecision::Allow);
        let (_stop, rx) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(async move {
            assert!(!panics, "runner panicked");
        });
        tokio::time::timeout(
            Duration::from_secs(5),
            supervise_runner(task, gate.clone(), rx, Some(temp.path().to_path_buf())),
        )
        .await
        .expect("the supervisor returns when the runner ends");
        assert!(gate.runner_dead(), "panics={panics}");
        for path in [GatePath::Face, GatePath::Presence] {
            assert_eq!(
                gate.check(path),
                GateDecision::Refuse(RefuseReason::Uncertain)
            );
        }
        let status = decode_status(&std::fs::read(temp.path().join(STATUS_FILE)).unwrap()).unwrap();
        assert_eq!(status.state, ProximityState::Uncertain);
        assert_eq!(status.adapter, AdapterHealth::Unknown);
    }
}

/// PXY26: a runner stopped on request is not a death: the gate is not marked dead.
#[tokio::test]
async fn test_pxy26_requested_stop_is_not_a_dead_runner() {
    let gate = ProximityGate::new(GateMode::FaceAndPresence, false, PairingState::Paired);
    gate.update(ProximityState::Near, AdapterHealth::Working);
    let (stop, rx) = tokio::sync::watch::channel(false);
    let mut runner_rx = rx.clone();
    let task = tokio::spawn(async move {
        let _ = runner_rx.changed().await;
    });
    let supervisor = tokio::spawn(supervise_runner(task, gate.clone(), rx, None));
    stop.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(5), supervisor)
        .await
        .expect("the supervisor returns")
        .unwrap();
    assert!(!gate.runner_dead());
}

/// PXY26: a runner that stops answering (its task hangs) closes the gate once its last reading
/// is older than `GATE_STALE_AFTER_MS`, and the supervisor publishes the refusing view.
#[tokio::test]
async fn test_pxy26_stalled_runner_closes_the_gate() {
    let temp = tempfile::tempdir().unwrap();
    let gate = ProximityGate::new(GateMode::FaceAndPresence, true, PairingState::Paired);
    gate.update(ProximityState::Near, AdapterHealth::Working);
    let (_stop, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(std::future::pending::<()>());
    let abort = task.abort_handle();
    let supervisor = tokio::spawn(supervise_runner(
        task,
        gate.clone(),
        rx,
        Some(temp.path().to_path_buf()),
    ));
    assert_eq!(gate.check(GatePath::Face), GateDecision::Allow);
    let file = temp.path().join(STATUS_FILE);
    let deadline = std::time::Instant::now()
        + Duration::from_millis(GATE_STALE_AFTER_MS + 3 * PROXIMITY_POLL_INTERVAL_MS);
    while !file.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "stall published in time"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    for path in [GatePath::Face, GatePath::Presence] {
        assert_eq!(
            gate.check(path),
            GateDecision::Refuse(RefuseReason::Uncertain)
        );
    }
    let status = decode_status(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(status.state, ProximityState::Uncertain);
    assert_eq!(status.adapter, AdapterHealth::Unknown);
    assert!(!gate.runner_dead(), "a stall is not a death");
    // The runner answers again: the gate follows it.
    gate.update(ProximityState::Near, AdapterHealth::Working);
    assert_eq!(gate.check(GatePath::Face), GateDecision::Allow);
    abort.abort();
    let _ = tokio::time::timeout(Duration::from_secs(5), supervisor).await;
}

// ---------------------------------------------------------------------------------------------
// PXY38: a phone paired by `soos-admin proximity pair` (v2 record, calibrated thresholds)
// (GitHub #682, ADR 2026-12-12 "Proximity Pairing, Calibration and the Phone Contract")
// ---------------------------------------------------------------------------------------------

/// PXY38: `load_pairing_record` reads a calibrated v2 record (and a v1 record without
/// thresholds); the store keeps it `0600` in a `0700` directory.
#[test]
fn test_pxy38_load_pairing_record_reads_the_calibration() {
    use soos_daemon::proximity::gate::load_pairing_record;
    use soos_proximity::{PairingRecord, RssiThresholds};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("proximity");
    let store = PairingStore::new(&dir);
    assert_eq!(load_pairing_record(&store), (PairingState::NotPaired, None));
    let record = PairingRecord::new(phone(), Some(RssiThresholds::new(-78, -90).unwrap()));
    store.save_record(&record).unwrap();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(&store.record_path()), 0o600);
    let (state, loaded) = load_pairing_record(&store);
    assert_eq!(state, PairingState::Paired);
    assert_eq!(loaded, Some(record));
    assert_eq!(store.load_record().unwrap(), Some(record));
    assert_eq!(
        store.load().unwrap(),
        Some(phone()),
        "the v1 reader sees the device"
    );
    let (_, legacy) = load_pairing(&store);
    assert_eq!(legacy, Some(phone()));
    store.save(&phone()).unwrap();
    let (_, v1) = load_pairing_record(&store);
    assert_eq!(v1.unwrap().thresholds(), None);
}

/// PXY38: a paired phone lying where it was calibrated (−70 dBm: below the default −65 dBm
/// `Near` threshold, above the calibrated −78 dBm) reads `Near` through the monitor built from the
/// record, and that gate lets face `Auth` (lock screen and `sudo`) through.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_pxy38_paired_near_phone_allows_face() {
    use soos_daemon::proximity::gate::load_pairing_record;
    use soos_proximity::{calibrate, PairingRecord};
    let temp = tempfile::tempdir().unwrap();
    let store = PairingStore::new(temp.path().join("proximity"));
    let thresholds = calibrate(&[-70; 10]).unwrap();
    assert_eq!(thresholds.near_dbm(), -78);
    store
        .save_record(&PairingRecord::new(phone(), Some(thresholds)))
        .unwrap();
    let (pairing, record) = load_pairing_record(&store);
    let record = record.unwrap();
    let double = PhoneDouble::new(Phone::Seen(-70));
    let monitor = ProximityMonitor::new(
        double.clone(),
        *record.device(),
        record.proximity_config(),
        DEADLINE,
        0,
    )
    .unwrap();
    let gate = ProximityGate::new(GateMode::FaceAndPresence, false, pairing);
    let mut r = ProximityRunner::new(monitor, gate.clone(), None, LockerDouble::default());
    drive(&mut r, 0, 3_000).await;
    assert_eq!(gate.state(), ProximityState::Near);
    assert_eq!(gate.check(GatePath::Face), GateDecision::Allow);
    let h = dispatcher_with(Some(gate)).await;
    for (i, service) in ["swaylock", "sudo"].iter().enumerate() {
        let resp = auth(&h.sock, service, i as u8 + 1).await;
        assert_eq!(resp.verdict, Verdict::Allow, "{service}");
    }
    // The same reading with the default thresholds would not be Near: calibration matters.
    let default_monitor = ProximityMonitor::new(
        double,
        *record.device(),
        ProximityConfig::default(),
        DEADLINE,
        0,
    )
    .unwrap();
    let default_gate = ProximityGate::new(GateMode::FaceAndPresence, false, pairing);
    let mut d = ProximityRunner::new(
        default_monitor,
        default_gate.clone(),
        None,
        LockerDouble::default(),
    );
    drive(&mut d, 0, 3_000).await;
    assert_ne!(default_gate.state(), ProximityState::Near);
}

/// PXY43 (GitHub #682 last code slice): the status file takes the group of the runtime directory
/// (`root:soos` in production, like `/run/soos`), so the socket group reads it; the mode stays
/// `0640`. The test moves the directory to a supplementary group of the test user when it has
/// one, so the file must be re-grouped rather than inherit the creator's group.
#[test]
fn test_pxy43_status_file_takes_the_runtime_directory_group() {
    use std::os::unix::fs::MetadataExt;
    let temp = tempfile::tempdir().unwrap();
    let egid = nix::unistd::getegid();
    if let Some(other) = nix::unistd::getgroups()
        .unwrap_or_default()
        .into_iter()
        .find(|g| *g != egid)
    {
        nix::unistd::chown(temp.path(), None, Some(other)).unwrap();
    }
    let dir_gid = std::fs::metadata(temp.path()).unwrap().gid();
    let gate = ProximityGate::new(GateMode::FaceAndPresence, false, PairingState::Paired);
    soos_daemon::proximity::write_status(temp.path(), &gate.status()).unwrap();
    let meta = std::fs::symlink_metadata(temp.path().join(STATUS_FILE)).unwrap();
    assert_eq!(
        meta.gid(),
        dir_gid,
        "the status file has the directory's group"
    );
    assert_eq!(meta.permissions().mode() & 0o7777, 0o640);
    assert_eq!(meta.uid(), nix::unistd::geteuid().as_raw());
}
