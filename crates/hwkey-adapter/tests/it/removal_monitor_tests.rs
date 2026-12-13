//! HWK20: the lock-on-removal monitor against a sysfs-shaped tree and mock keys — off by
//! default, armed only by a verified and committed presence, an absent key locks exactly once,
//! an unreadable sysfs never locks and reads `unknown`, another device on the same `hidrawN`
//! does not stand in for the armed key, and revocation disarms.

use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use soos_hwkey::{
    CredentialId, CredentialRecord, KeyId, Label, PublicKey, RemovalAction, UserName,
};
use soos_hwkey_adapter::{
    ArmChange, AuthenticatorError, CredentialStoreFile, DeviceOpener, FidoDevice,
    MockAuthenticator, RemovalMonitor, RemovalStatus,
};

/// The descriptor of a FIDO interface.
const FIDO: &[u8] = &[0x06, 0xd0, 0xf1, 0x09, 0x01, 0xa1, 0x01, 0xc0];
const CREDENTIAL: &[u8] = b"mock-credential-removal";

/// Opens a fresh mock key (seed 0x33, the enrolled credential) for every device whose HID
/// name is in `enrolled`, counting the opens; its counter continues across opens.
struct MockOpener {
    enrolled: Vec<String>,
    opens: usize,
    counter: u32,
}

impl DeviceOpener for MockOpener {
    type Device = MockAuthenticator;

    fn open(
        &mut self,
        device: &FidoDevice,
        _deadline: Instant,
    ) -> Result<MockAuthenticator, AuthenticatorError> {
        self.opens += 1;
        OPENS.with(|o| o.set(o.get() + 1));
        let enrolled = self
            .enrolled
            .iter()
            .any(|hid| self_identity_matches(device, hid));
        let credential: &[u8] = if enrolled {
            CREDENTIAL
        } else {
            b"another-credential"
        };
        let mut mock = MockAuthenticator::new(0x33, credential, "1234");
        // The key's counter goes on across opens (the mock adds one per assertion).
        mock.set_counter(self.counter);
        self.counter += 1;
        Ok(mock)
    }
}

/// Test identities are canonical paths ending with the HID device name; the opener only sees
/// the node, so the fixture records which node holds which HID device.
fn self_identity_matches(device: &FidoDevice, hid: &str) -> bool {
    NODE_MAP.with(|map| {
        map.borrow()
            .iter()
            .any(|(node, name)| node == device.node() && name == hid)
    })
}

thread_local! {
    static OPENS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static NODE_MAP: std::cell::RefCell<Vec<(String, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

struct Fixture {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    store: CredentialStoreFile,
}

impl Fixture {
    fn new() -> Self {
        NODE_MAP.with(|m| m.borrow_mut().clear());
        OPENS.with(|o| o.set(0));
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        fs::create_dir_all(root.join("class")).unwrap();
        let store = CredentialStoreFile::new(root.join("hwkey"));
        let mock = MockAuthenticator::new(0x33, CREDENTIAL, "1234");
        store
            .update(|s| {
                s.enroll(CredentialRecord::fido2(
                    key_id(),
                    UserName::parse("alice").unwrap(),
                    Label::parse("yubikey").unwrap(),
                    CredentialId::new(CREDENTIAL).unwrap(),
                    PublicKey::from_sec1(&mock.public_key()).unwrap(),
                    0,
                ))
            })
            .unwrap();
        Self {
            _tmp: tmp,
            root,
            store,
        }
    }

    fn class(&self) -> PathBuf {
        self.root.join("class")
    }

    fn plug(&self, node: &str, hid: &str) {
        let target = self.root.join("devices").join(hid);
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("report_descriptor"), FIDO).unwrap();
        let entry = self.class().join(node);
        fs::create_dir_all(&entry).unwrap();
        std::os::unix::fs::symlink(&target, entry.join("device")).unwrap();
        NODE_MAP.with(|m| m.borrow_mut().push((node.to_owned(), hid.to_owned())));
    }

    fn unplug(&self, node: &str) {
        fs::remove_dir_all(self.class().join(node)).unwrap();
        NODE_MAP.with(|m| m.borrow_mut().retain(|(n, _)| n != node));
    }

    fn monitor(&self, enabled: bool, enrolled: &[&str]) -> RemovalMonitor<MockOpener> {
        RemovalMonitor::new(
            enabled,
            self.class(),
            self.store.clone(),
            MockOpener {
                enrolled: enrolled.iter().map(|s| (*s).to_owned()).collect(),
                opens: 0,
                counter: 0,
            },
        )
    }
}

fn key_id() -> KeyId {
    KeyId::from_bytes([0x44; 16]).unwrap()
}

const KEY: &str = "0003:1050:0407.0012";
const OTHER: &str = "0003:20a0:42b1.0013";

fn locks(monitor: &mut RemovalMonitor<MockOpener>, polls: u64, start: u64) -> usize {
    (0..polls)
        .filter(|i| monitor.step(start + i * 500).action == RemovalAction::Lock)
        .count()
}

#[test]
fn test_hwk20_off_by_default_never_opens_or_locks() {
    let fx = Fixture::new();
    fx.plug("hidraw4", KEY);
    let mut monitor = fx.monitor(false, &[KEY]);
    for i in 0..5 {
        let report = monitor.step(i * 500);
        assert_eq!(report.status, RemovalStatus::Disarmed);
        assert_eq!(report.change, ArmChange::None);
    }
    fx.unplug("hidraw4");
    assert_eq!(locks(&mut monitor, 5, 5_000), 0);
    assert!(!monitor.is_armed());
    assert_eq!(
        OPENS.with(std::cell::Cell::get),
        0,
        "no device is ever opened"
    );
}

#[test]
fn test_hwk20_verified_presence_arms_and_absence_locks_once() {
    let fx = Fixture::new();
    fx.plug("hidraw4", KEY);
    let mut monitor = fx.monitor(true, &[KEY]);
    let report = monitor.step(0);
    assert_eq!(report.change, ArmChange::Armed);
    assert_eq!(report.status, RemovalStatus::Present);
    // The presence counter was committed to the store.
    assert_eq!(
        fx.store
            .load()
            .unwrap()
            .get(&key_id())
            .unwrap()
            .sign_count(),
        Some(1)
    );
    assert_eq!(monitor.step(500).status, RemovalStatus::Present);
    fx.unplug("hidraw4");
    let first = monitor.step(1_000);
    assert_eq!(first.status, RemovalStatus::Absent);
    assert_eq!(
        first.action,
        RemovalAction::None,
        "one absent poll is a glitch"
    );
    let second = monitor.step(1_500);
    assert_eq!(second.action, RemovalAction::Lock);
    assert_eq!(second.status, RemovalStatus::Disarmed);
    assert_eq!(locks(&mut monitor, 10, 2_000), 0, "one removal locks once");
}

#[test]
fn test_hwk20_unreadable_sysfs_never_locks_and_reads_unknown() {
    let fx = Fixture::new();
    fx.plug("hidraw4", KEY);
    let mut monitor = fx.monitor(true, &[KEY]);
    assert_eq!(monitor.step(0).change, ArmChange::Armed);
    let saved = fx.root.join("class.saved");
    fs::rename(fx.class(), &saved).unwrap();
    fs::write(fx.class(), b"").unwrap();
    for i in 1..20 {
        let report = monitor.step(i * 500);
        assert_eq!(report.status, RemovalStatus::Unknown);
        assert_eq!(report.action, RemovalAction::None);
    }
    assert!(monitor.is_armed(), "the key counts as still present");
    fs::remove_file(fx.class()).unwrap();
    fs::rename(&saved, fx.class()).unwrap();
    assert_eq!(monitor.step(20_000).status, RemovalStatus::Present);
}

#[test]
fn test_hwk20_another_device_on_the_same_node_does_not_suppress_the_lock() {
    let fx = Fixture::new();
    fx.plug("hidraw4", KEY);
    let mut monitor = fx.monitor(true, &[KEY]);
    assert_eq!(monitor.step(0).change, ArmChange::Armed);
    // The armed key leaves and another FIDO device takes hidraw4 before the next poll.
    fx.unplug("hidraw4");
    fx.plug("hidraw4", OTHER);
    assert_eq!(monitor.step(500).status, RemovalStatus::Absent);
    assert_eq!(monitor.step(1_000).action, RemovalAction::Lock);
    // The other device is not enrolled: it never re-arms the watch.
    for i in 3..8 {
        assert_eq!(monitor.step(i * 500).change, ArmChange::None);
    }
    assert!(!monitor.is_armed());
}

#[test]
fn test_hwk20_unknown_keys_and_revocation() {
    let fx = Fixture::new();
    // A FIDO key that holds no enrolled credential never arms, and is probed once.
    fx.plug("hidraw2", OTHER);
    let mut monitor = fx.monitor(true, &[]);
    for i in 0..5 {
        assert_eq!(monitor.step(i * 500).change, ArmChange::None);
    }
    assert_eq!(
        OPENS.with(std::cell::Cell::get),
        1,
        "probed once while plugged in"
    );
    fx.unplug("hidraw2");
    // The enrolled key arms; revoking it disarms at once and nothing locks on removal.
    let mut monitor = fx.monitor(true, &[KEY]);
    fx.plug("hidraw4", KEY);
    assert_eq!(monitor.step(0).change, ArmChange::Armed);
    fx.store.update(|s| s.revoke(&key_id())).unwrap();
    let report = monitor.step(500);
    assert_eq!(report.change, ArmChange::Revoked);
    assert_eq!(report.status, RemovalStatus::Disarmed);
    fx.unplug("hidraw4");
    assert_eq!(locks(&mut monitor, 6, 1_000), 0);
    // A revoked key never arms again.
    fx.plug("hidraw4", KEY);
    for i in 0..4 {
        assert_eq!(monitor.step(10_000 + i * 500).change, ArmChange::None);
    }
}

#[test]
fn test_hwk20_status_names() {
    assert_eq!(
        [
            RemovalStatus::Disarmed,
            RemovalStatus::Present,
            RemovalStatus::Absent,
            RemovalStatus::Unknown
        ]
        .map(RemovalStatus::as_str),
        ["disarmed", "present", "absent", "unknown"]
    );
}

/// An opener whose first `failures` opens fail (a busy or slow key), then opens the enrolled
/// mock key.
struct FlakyOpener {
    failures: usize,
    opens: usize,
}

impl DeviceOpener for FlakyOpener {
    type Device = MockAuthenticator;

    fn open(
        &mut self,
        _device: &FidoDevice,
        _deadline: Instant,
    ) -> Result<MockAuthenticator, AuthenticatorError> {
        self.opens += 1;
        if self.opens <= self.failures {
            return Err(AuthenticatorError::Timeout);
        }
        Ok(MockAuthenticator::new(0x33, CREDENTIAL, "1234"))
    }
}

#[test]
fn test_hwk26_failed_probe_is_retried_with_backoff() {
    use soos_hwkey_adapter::removal_monitor::{
        MAX_PROBE_FAILURES, PROBE_BACKOFF_FIRST_MS, PROBE_BACKOFF_MAX_MS,
    };
    let fx = Fixture::new();
    fx.plug("hidraw4", KEY);
    let mut monitor = RemovalMonitor::new(
        true,
        fx.class(),
        fx.store.clone(),
        FlakyOpener {
            failures: 2,
            opens: 0,
        },
    );
    // First probe fails: not remembered as done, retried after the backoff only.
    assert_eq!(monitor.step(0).change, ArmChange::None);
    assert_eq!(
        monitor.step(PROBE_BACKOFF_FIRST_MS - 1).change,
        ArmChange::None
    );
    // Second probe (after 1 s) fails too; the next retry waits twice as long.
    assert_eq!(monitor.step(PROBE_BACKOFF_FIRST_MS).change, ArmChange::None);
    assert_eq!(
        monitor.step(PROBE_BACKOFF_FIRST_MS * 3 - 1).change,
        ArmChange::None
    );
    // Third probe succeeds: the key arms although the first two probes failed.
    assert_eq!(
        monitor.step(PROBE_BACKOFF_FIRST_MS * 3).change,
        ArmChange::Armed
    );
    const { assert!(PROBE_BACKOFF_MAX_MS >= PROBE_BACKOFF_FIRST_MS) };
    const { assert!(MAX_PROBE_FAILURES >= 2) };
}

#[test]
fn test_hwk26_failed_probes_are_bounded() {
    use soos_hwkey_adapter::removal_monitor::{MAX_PROBE_FAILURES, PROBE_BACKOFF_MAX_MS};
    let fx = Fixture::new();
    fx.plug("hidraw4", KEY);
    let mut monitor = RemovalMonitor::new(
        true,
        fx.class(),
        fx.store.clone(),
        FlakyOpener {
            failures: usize::MAX,
            opens: 0,
        },
    );
    for i in 0..200u64 {
        assert_eq!(
            monitor.step(i * PROBE_BACKOFF_MAX_MS).change,
            ArmChange::None
        );
    }
    assert!(!monitor.is_armed());
    // Gave up after MAX_PROBE_FAILURES failed probes (until it is plugged in again).
    let opens = monitor_opens(&monitor);
    assert_eq!(opens, MAX_PROBE_FAILURES as usize);
}

fn monitor_opens(monitor: &RemovalMonitor<FlakyOpener>) -> usize {
    monitor.opener().opens
}

#[test]
fn test_hwk26_stop_is_checked_between_probes() {
    let fx = Fixture::new();
    fx.plug("hidraw2", OTHER);
    fx.plug("hidraw4", KEY);
    let mut monitor = fx.monitor(true, &[KEY]);
    // A stop requested before the first probe: no device is opened.
    let report = monitor.step_with_stop(0, &|| true);
    assert_eq!(report.change, ArmChange::None);
    assert_eq!(OPENS.with(std::cell::Cell::get), 0);
    // A stop that becomes true after the first probe: exactly one device is opened.
    let checks = std::cell::Cell::new(0usize);
    let _ = monitor.step_with_stop(500, &|| {
        checks.set(checks.get() + 1);
        checks.get() > 1
    });
    assert_eq!(OPENS.with(std::cell::Cell::get), 1);
    // Without a stop, the remaining device is probed and the key arms.
    let mut armed = false;
    for i in 2..6 {
        armed |= monitor.step(i * 500).change == ArmChange::Armed;
    }
    assert!(armed);
}
