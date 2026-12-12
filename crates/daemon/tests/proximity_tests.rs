//! Contract tests of the BlueZ proximity adapter seam and the pairing store of `soos-daemon`
//! (GitHub #682 second slice; ADR 2026-12-12 "BLE Proximity Token Foundation" and ADR
//! 2026-12-12 "BLE Proximity Adapter Seam and Pairing Store"; matrix PXY17–PXY19).
//!
//! Nothing here talks to the system bus: the adapter is the scripted [`MockBluez`]
//! (`AI/MOCK_STRATEGY.md` "Proximity Token Doubles"), the store works in a temporary directory.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite uses direct assertions"
)]

use std::collections::VecDeque;
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use soos_daemon::proximity::{
    BluezAdapter, BluezError, PairingStore, ProximityMonitor, StoreError, BLUEZ_CALL_TIMEOUT_MS,
    PAIRING_FILE, PAIRING_FILE_MODE, PROXIMITY_DIR, PROXIMITY_DIR_MODE,
};
use soos_proximity::{
    encode_record, DeviceId, DevicePublicKey, IdentityAddress, PairedDevice, ProximityConfig,
    ProximityState, TransitionCause, DEVICE_ID_LEN, MAX_RECORD_LEN, PUBLIC_KEY_LEN,
};

// ---------------------------------------------------------------------------------------------
// Scripted BlueZ double
// ---------------------------------------------------------------------------------------------

/// One scripted answer of the mock.
#[derive(Debug, Clone, Copy)]
enum Step {
    /// The call answers with this value (`Ok(Some(rssi))` for an RSSI read, `Ok(())` otherwise).
    Rssi(i16),
    /// The device is not in range of discovery (`Ok(None)`), or the call succeeds.
    Silent,
    /// The call fails at once.
    Fail(BluezError),
    /// The call never answers.
    Hang,
}

#[derive(Default)]
struct Script {
    connect: Mutex<VecDeque<Step>>,
    discovery: Mutex<VecDeque<Step>>,
    rssi: Mutex<VecDeque<Step>>,
    calls: AtomicUsize,
}

/// Scripted adapter: each queue is consumed in order; an empty queue answers `Silent`.
#[derive(Clone, Default)]
struct MockBluez(Arc<Script>);

impl MockBluez {
    fn with_rssi(steps: &[Step]) -> Self {
        let mock = Self::default();
        mock.0.rssi.lock().unwrap().extend(steps.iter().copied());
        mock
    }

    fn push_connect(&self, step: Step) {
        self.0.connect.lock().unwrap().push_back(step);
    }

    fn push_discovery(&self, step: Step) {
        self.0.discovery.lock().unwrap().push_back(step);
    }

    fn push_rssi(&self, step: Step) {
        self.0.rssi.lock().unwrap().push_back(step);
    }

    fn calls(&self) -> usize {
        self.0.calls.load(Ordering::SeqCst)
    }

    fn next(queue: &Mutex<VecDeque<Step>>) -> Step {
        queue.lock().unwrap().pop_front().unwrap_or(Step::Silent)
    }
}

async fn unit(step: Step) -> Result<(), BluezError> {
    match step {
        Step::Rssi(_) | Step::Silent => Ok(()),
        Step::Fail(error) => Err(error),
        Step::Hang => std::future::pending().await,
    }
}

impl BluezAdapter for MockBluez {
    async fn connect(&self) -> Result<(), BluezError> {
        self.0.calls.fetch_add(1, Ordering::SeqCst);
        unit(Self::next(&self.0.connect)).await
    }

    async fn start_discovery(&self, _address: &IdentityAddress) -> Result<(), BluezError> {
        self.0.calls.fetch_add(1, Ordering::SeqCst);
        unit(Self::next(&self.0.discovery)).await
    }

    async fn device_rssi(&self, _address: &IdentityAddress) -> Result<Option<i16>, BluezError> {
        self.0.calls.fetch_add(1, Ordering::SeqCst);
        match Self::next(&self.0.rssi) {
            Step::Rssi(value) => Ok(Some(value)),
            Step::Silent => Ok(None),
            Step::Fail(error) => Err(error),
            Step::Hang => std::future::pending().await,
        }
    }
}

fn device() -> PairedDevice {
    let mut key = [0x42_u8; PUBLIC_KEY_LEN];
    key[0] = 0x04;
    PairedDevice::new(
        DeviceId::from_bytes([0x11; DEVICE_ID_LEN]),
        IdentityAddress::parse("A4:C1:38:00:11:22").unwrap(),
        DevicePublicKey::from_sec1_uncompressed(&key).unwrap(),
    )
}

/// Test deadline: short, so a hang costs little wall time.
const DEADLINE: Duration = Duration::from_millis(60);

fn monitor(mock: &MockBluez) -> ProximityMonitor<MockBluez> {
    let config = ProximityConfig {
        window: 1,
        ..ProximityConfig::default()
    };
    ProximityMonitor::new(mock.clone(), device(), config, DEADLINE, 0).unwrap()
}

/// Drives a strong signal for longer than the near dwell: the monitor reaches `Near`.
async fn reach_near(monitor: &mut ProximityMonitor<MockBluez>, mock: &MockBluez) -> u64 {
    let dwell = ProximityConfig::default().near_dwell_ms;
    let mut now = 0;
    while now <= dwell {
        mock.push_rssi(Step::Rssi(-50));
        monitor.poll(now).await;
        now += 500;
    }
    assert_eq!(monitor.state(), ProximityState::Near);
    now
}

// ---------------------------------------------------------------------------------------------
// PXY17: a BlueZ call past its deadline gives `Uncertain`, never a hang
// ---------------------------------------------------------------------------------------------

/// PXY17: an RSSI read that never answers turns `Near` into `Uncertain` within the deadline.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_pxy17_rssi_call_past_deadline_gives_uncertain() {
    let mock = MockBluez::default();
    let mut monitor = monitor(&mock);
    let now = reach_near(&mut monitor, &mock).await;

    mock.push_rssi(Step::Hang);
    let started = Instant::now();
    let transition = tokio::time::timeout(Duration::from_secs(5), monitor.poll(now))
        .await
        .expect("poll must return: every BlueZ call is under a deadline");
    let elapsed = started.elapsed();

    let transition = transition.expect("Near -> Uncertain is reported");
    assert_eq!(transition.from, ProximityState::Near);
    assert_eq!(transition.to, ProximityState::Uncertain);
    assert_eq!(transition.cause, TransitionCause::AdapterUnavailable);
    assert_eq!(monitor.state(), ProximityState::Uncertain);
    assert!(elapsed >= DEADLINE, "the deadline was waited: {elapsed:?}");
    assert!(
        elapsed < DEADLINE * 10,
        "the hang was cut at the deadline: {elapsed:?}"
    );
}

/// PXY17: a connect or discovery call that never answers also gives `Uncertain`, and the
/// whole poll stays bounded (at most three calls, each under the deadline).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_pxy17_connect_and_discovery_past_deadline_give_uncertain() {
    for hang_connect in [true, false] {
        let mock = MockBluez::default();
        let mut monitor = monitor(&mock);
        let now = reach_near(&mut monitor, &mock).await;
        // Force the next poll to reconnect and restart discovery.
        mock.push_rssi(Step::Fail(BluezError::BusUnavailable));
        assert_eq!(
            monitor.poll(now).await.map(|t| t.to),
            Some(ProximityState::Uncertain)
        );
        // Recover to Near again, then hang the setup call.
        let mut t = now + 500;
        let dwell = ProximityConfig::default().near_dwell_ms;
        let back = t;
        while t <= back + dwell {
            mock.push_rssi(Step::Rssi(-50));
            monitor.poll(t).await;
            t += 500;
        }
        assert_eq!(monitor.state(), ProximityState::Near);
        mock.push_rssi(Step::Fail(BluezError::Timeout));
        monitor.poll(t).await;
        assert_eq!(monitor.state(), ProximityState::Uncertain);

        if hang_connect {
            mock.push_connect(Step::Hang);
        } else {
            mock.push_discovery(Step::Hang);
        }
        let started = Instant::now();
        tokio::time::timeout(Duration::from_secs(5), monitor.poll(t + 500))
            .await
            .expect("poll must return");
        assert!(started.elapsed() < DEADLINE * 10);
        assert_eq!(monitor.state(), ProximityState::Uncertain);
    }
}

/// PXY17: a caller-supplied deadline above the production bound is clamped to it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_pxy17_deadline_is_clamped_to_the_production_bound() {
    let mock = MockBluez::with_rssi(&[Step::Hang]);
    let mut monitor = ProximityMonitor::new(
        mock.clone(),
        device(),
        ProximityConfig::default(),
        Duration::from_secs(3600),
        0,
    )
    .unwrap();
    assert_eq!(
        monitor.call_deadline(),
        Duration::from_millis(BLUEZ_CALL_TIMEOUT_MS)
    );
    let started = Instant::now();
    tokio::time::timeout(Duration::from_secs(10), monitor.poll(0))
        .await
        .expect("bounded by BLUEZ_CALL_TIMEOUT_MS");
    assert!(started.elapsed() < Duration::from_millis(BLUEZ_CALL_TIMEOUT_MS * 4));
    assert_eq!(monitor.state(), ProximityState::Uncertain);
}

// ---------------------------------------------------------------------------------------------
// PXY18: the monitor drives the pure state machine from the adapter
// ---------------------------------------------------------------------------------------------

/// PXY18: a new monitor is `Uncertain` and performs no BlueZ call before the first poll.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_pxy18_new_monitor_is_uncertain_and_idle() {
    let mock = MockBluez::default();
    let monitor = monitor(&mock);
    assert_eq!(monitor.state(), ProximityState::Uncertain);
    assert_eq!(mock.calls(), 0);
}

/// PXY18: the first poll connects and starts discovery once; later polls only read RSSI.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_pxy18_setup_once_then_rssi_reads_only() {
    let mock = MockBluez::default();
    let mut monitor = monitor(&mock);
    monitor.poll(0).await;
    assert_eq!(mock.calls(), 3, "connect + start_discovery + device_rssi");
    monitor.poll(500).await;
    monitor.poll(1000).await;
    assert_eq!(mock.calls(), 5, "one RSSI read per poll once set up");
}

/// PXY18: a strong signal gives `Near`; a weak signal gives `Away`; both after their dwell.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_pxy18_samples_drive_near_and_away() {
    let mock = MockBluez::default();
    let mut monitor = monitor(&mock);
    let mut now = reach_near(&mut monitor, &mock).await;
    let dwell = ProximityConfig::default().away_dwell_ms;
    let start = now;
    let mut last = None;
    while now <= start + dwell {
        mock.push_rssi(Step::Rssi(-95));
        if let Some(t) = monitor.poll(now).await {
            last = Some(t);
        }
        now += 500;
    }
    let last = last.expect("Near -> Away");
    assert_eq!(last.to, ProximityState::Away);
    assert_eq!(last.cause, TransitionCause::WeakSignal);
}

/// PXY18: no reading for the absence timeout gives `Away` while the adapter answers.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_pxy18_silence_gives_away() {
    let mock = MockBluez::default();
    let mut monitor = monitor(&mock);
    let timeout = ProximityConfig::default().sample_timeout_ms;
    let mut now = 0;
    let mut last = None;
    while now <= timeout {
        if let Some(t) = monitor.poll(now).await {
            last = Some(t);
        }
        now += 1000;
    }
    let last = last.expect("Uncertain -> Away");
    assert_eq!(last.to, ProximityState::Away);
    assert_eq!(last.cause, TransitionCause::NoSamples);
}

/// PXY18: every adapter failure gives `Uncertain` (fail closed), and silence while the
/// adapter fails never becomes `Away`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_pxy18_adapter_failures_give_uncertain_and_never_away() {
    for error in [
        BluezError::BusUnavailable,
        BluezError::Timeout,
        BluezError::AdapterMissing,
        BluezError::PoweredOff,
        BluezError::Malformed,
        BluezError::Call,
    ] {
        let mock = MockBluez::default();
        let mut monitor = monitor(&mock);
        let now = reach_near(&mut monitor, &mock).await;
        mock.push_rssi(Step::Fail(error));
        let transition = monitor.poll(now).await.expect("Near -> Uncertain");
        assert_eq!(transition.to, ProximityState::Uncertain, "{error:?}");
        // The adapter keeps failing for far longer than the absence timeout.
        let timeout = ProximityConfig::default().sample_timeout_ms;
        let mut t = now;
        while t <= now + 3 * timeout {
            mock.push_connect(Step::Fail(error));
            monitor.poll(t).await;
            t += 1000;
        }
        assert_eq!(monitor.state(), ProximityState::Uncertain, "{error:?}");
    }
}

/// PXY18: `BluezError` names no address, RSSI value or key.
#[test]
fn test_pxy18_bluez_error_display_is_payload_free() {
    for error in [
        BluezError::BusUnavailable,
        BluezError::Timeout,
        BluezError::AdapterMissing,
        BluezError::PoweredOff,
        BluezError::Malformed,
        BluezError::Call,
    ] {
        let shown = format!("{error} {error:?}");
        assert!(!shown.contains(':'), "{shown}");
        assert!(!shown.chars().any(|c| c.is_ascii_digit()), "{shown}");
    }
}

// ---------------------------------------------------------------------------------------------
// PXY19: pairing store
// ---------------------------------------------------------------------------------------------

fn mode(path: &std::path::Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
}

/// PXY19: the production location and modes are the ADR's.
#[test]
fn test_pxy19_store_constants() {
    assert_eq!(PROXIMITY_DIR, "/var/lib/soos/proximity");
    assert_eq!(PAIRING_FILE, "device");
    assert_eq!(PAIRING_FILE_MODE, 0o600);
    assert_eq!(PROXIMITY_DIR_MODE, 0o700);
    assert_eq!(
        PairingStore::system().record_path(),
        std::path::Path::new("/var/lib/soos/proximity/device")
    );
}

/// PXY19: save creates the directory `0700` and the record `0600`, atomically (no temporary
/// file left); load gives the same device back; nothing is there before.
#[test]
fn test_pxy19_save_load_roundtrip_with_modes() {
    let root = tempfile::tempdir().unwrap();
    let store = PairingStore::new(root.path().join("proximity"));
    assert_eq!(store.load().unwrap(), None);
    store.save(&device()).unwrap();
    assert_eq!(mode(&root.path().join("proximity")), 0o700);
    assert_eq!(mode(&store.record_path()), 0o600);
    assert_eq!(store.load().unwrap(), Some(device()));
    let names: Vec<_> = fs::read_dir(root.path().join("proximity"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(
        names,
        vec![PAIRING_FILE.to_string()],
        "no temporary file left"
    );
    // A second save replaces the record in place.
    store.save(&device()).unwrap();
    assert_eq!(store.load().unwrap(), Some(device()));
}

/// PXY19: a stale temporary file of an interrupted save is replaced, never followed.
#[test]
fn test_pxy19_stale_temporary_symlink_is_not_followed() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("proximity");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    let victim = root.path().join("victim");
    fs::write(&victim, b"untouched").unwrap();
    symlink(&victim, dir.join(".device.tmp")).unwrap();
    let store = PairingStore::new(&dir);
    store.save(&device()).unwrap();
    assert_eq!(fs::read(&victim).unwrap(), b"untouched");
    assert_eq!(store.load().unwrap(), Some(device()));
}

/// PXY19: a record that is a symlink is refused on load, even to a valid record.
#[test]
fn test_pxy19_load_refuses_symlinked_record() {
    let root = tempfile::tempdir().unwrap();
    let real = PairingStore::new(root.path().join("real"));
    real.save(&device()).unwrap();
    let dir = root.path().join("proximity");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    symlink(real.record_path(), dir.join(PAIRING_FILE)).unwrap();
    assert_eq!(
        PairingStore::new(&dir).load().unwrap_err(),
        StoreError::Symlink
    );
}

/// PXY19: a symlinked store directory is refused on load and save; save writes nothing.
#[test]
fn test_pxy19_symlinked_directory_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("elsewhere");
    fs::create_dir(&target).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o700)).unwrap();
    let link = root.path().join("proximity");
    symlink(&target, &link).unwrap();
    let store = PairingStore::new(&link);
    assert_eq!(store.save(&device()).unwrap_err(), StoreError::Symlink);
    assert_eq!(fs::read_dir(&target).unwrap().count(), 0, "nothing stored");
    assert_eq!(store.load().unwrap_err(), StoreError::Symlink);
}

/// PXY19: a directory or record readable by others, or not a directory / regular file, is
/// refused (fail closed, never "not paired").
#[test]
fn test_pxy19_permissions_and_types_are_checked() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("proximity");
    let store = PairingStore::new(&dir);
    store.save(&device()).unwrap();

    fs::set_permissions(store.record_path(), fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(store.load().unwrap_err(), StoreError::Permissions);
    fs::set_permissions(store.record_path(), fs::Permissions::from_mode(0o600)).unwrap();

    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(store.load().unwrap_err(), StoreError::Permissions);
    assert_eq!(store.save(&device()).unwrap_err(), StoreError::Permissions);
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(store.load().unwrap(), Some(device()));

    fs::remove_file(store.record_path()).unwrap();
    fs::create_dir(store.record_path()).unwrap();
    assert_eq!(store.load().unwrap_err(), StoreError::NotARegularFile);

    let file_dir = root.path().join("plain-file");
    fs::write(&file_dir, b"x").unwrap();
    let store = PairingStore::new(&file_dir);
    assert_eq!(store.load().unwrap_err(), StoreError::NotADirectory);
    assert_eq!(
        store.save(&device()).unwrap_err(),
        StoreError::NotADirectory
    );
}

/// PXY19: an oversized or malformed record is refused; the size is checked before reading.
#[test]
fn test_pxy19_oversized_and_malformed_records_are_refused() {
    let root = tempfile::tempdir().unwrap();
    let store = PairingStore::new(root.path().join("proximity"));
    store.save(&device()).unwrap();
    let path = store.record_path();

    fs::write(&path, vec![b'a'; MAX_RECORD_LEN + 1]).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(store.load().unwrap_err(), StoreError::TooLarge);

    let broken = encode_record(&device()).replacen("public_key=04", "public_key=03", 1);
    fs::write(&path, broken).unwrap();
    assert!(matches!(store.load().unwrap_err(), StoreError::Record(_)));
}

/// PXY19: remove deletes the record (idempotent); the store reads as not paired afterwards.
#[test]
fn test_pxy19_remove_is_idempotent() {
    let root = tempfile::tempdir().unwrap();
    let store = PairingStore::new(root.path().join("proximity"));
    assert!(!store.remove().unwrap());
    store.save(&device()).unwrap();
    assert!(store.remove().unwrap());
    assert!(!store.remove().unwrap());
    assert_eq!(store.load().unwrap(), None);
}

/// PXY19: `StoreError` never shows a path, an address or a key.
#[test]
fn test_pxy19_store_error_display_is_payload_free() {
    let root = tempfile::tempdir().unwrap();
    let store = PairingStore::new(root.path().join("plain"));
    fs::write(root.path().join("plain"), b"x").unwrap();
    let err = store.load().unwrap_err();
    let shown = format!("{err} {err:?}");
    assert!(!shown.contains('/'), "{shown}");
}
