//! HWK10: FIDO discovery through a sysfs-shaped tree — the usage page check, bounds, and the
//! removal poll.

use std::fs;
use std::path::Path;

use soos_hwkey::DeviceState;
use soos_hwkey_adapter::hidraw::{
    discover, is_fido_report_descriptor, scan, still_present, DiscoveryError, MAX_HIDRAW_ENTRIES,
    MAX_REPORT_DESCRIPTOR_LEN,
};

/// The descriptor of a YubiKey's FIDO interface (usage page 0xF1D0, usage 0x01).
const FIDO: &[u8] = &[
    0x06, 0xd0, 0xf1, 0x09, 0x01, 0xa1, 0x01, 0x09, 0x20, 0x15, 0x00, 0x26, 0xff, 0x00, 0x75, 0x08,
    0x95, 0x40, 0x81, 0x02, 0x09, 0x21, 0x91, 0x02, 0xc0,
];
/// A keyboard (generic desktop page, usage 0x06).
const KEYBOARD: &[u8] = &[0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0xc0];

fn device(root: &Path, node: &str, descriptor: &[u8]) {
    let dir = root.join(node).join("device");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("report_descriptor"), descriptor).unwrap();
}

#[test]
fn test_hwk10_descriptor_check() {
    assert!(is_fido_report_descriptor(FIDO));
    // A 4-byte extended usage carrying the page.
    assert!(is_fido_report_descriptor(&[
        0x0b, 0x01, 0x00, 0xd0, 0xf1, 0xa1, 0x01
    ]));
    assert!(!is_fido_report_descriptor(KEYBOARD));
    assert!(!is_fido_report_descriptor(&[]));
    assert!(!is_fido_report_descriptor(&[0x06, 0xd0]));
    assert!(!is_fido_report_descriptor(&[
        0x06, 0xd0, 0xf1, 0xa1, 0x01, 0x09, 0x01
    ]));
    assert!(!is_fido_report_descriptor(&[0x06, 0xd0, 0xf1, 0x09, 0x02]));
    assert!(!is_fido_report_descriptor(&[
        0xfe, 0x02, 0x00, 0x06, 0xd0, 0xf1, 0x09, 0x01
    ]));
}

#[test]
fn test_hwk10_discovery_lists_only_fido_nodes() {
    let tmp = tempfile::tempdir().unwrap();
    device(tmp.path(), "hidraw3", FIDO);
    device(tmp.path(), "hidraw0", KEYBOARD);
    device(tmp.path(), "hidraw1", FIDO);
    device(tmp.path(), "notahidraw", FIDO);
    device(
        tmp.path(),
        "hidraw9",
        &vec![0x06; MAX_REPORT_DESCRIPTOR_LEN + 1],
    );
    fs::create_dir_all(tmp.path().join("hidraw7")).unwrap();
    let found = discover(tmp.path()).unwrap();
    let nodes: Vec<&str> = found.iter().map(|d| d.node()).collect();
    assert_eq!(nodes, ["hidraw1", "hidraw3"]);
    assert_eq!(found[0].dev_path(), Path::new("/dev/hidraw1"));
    assert!(discover(&tmp.path().join("missing")).unwrap().is_empty());
}

#[test]
fn test_hwk10_discovery_is_bounded() {
    let tmp = tempfile::tempdir().unwrap();
    for i in 0..=MAX_HIDRAW_ENTRIES {
        fs::create_dir(tmp.path().join(format!("x{i}"))).unwrap();
    }
    assert_eq!(
        discover(tmp.path()).unwrap_err(),
        DiscoveryError::TooManyEntries
    );
}

#[test]
fn test_hwk10_removal_poll() {
    let tmp = tempfile::tempdir().unwrap();
    device(tmp.path(), "hidraw4", FIDO);
    let armed = discover(tmp.path()).unwrap()[0].identity().clone();
    assert_eq!(still_present(tmp.path(), &armed), DeviceState::Present);
    fs::remove_dir_all(tmp.path().join("hidraw4")).unwrap();
    assert_eq!(still_present(tmp.path(), &armed), DeviceState::Absent);
    // A node reused by a non-FIDO device is a removal.
    device(tmp.path(), "hidraw4", KEYBOARD);
    assert_eq!(still_present(tmp.path(), &armed), DeviceState::Absent);
}

/// A sysfs-shaped tree: `class/hidrawN/device` is a symbolic link to the HID device directory
/// `devices/<name>`, as the kernel lays it out.
fn linked_device(root: &Path, node: &str, hid_name: &str, descriptor: &[u8]) {
    let target = root.join("devices").join(hid_name);
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("report_descriptor"), descriptor).unwrap();
    let class = root.join("class").join(node);
    fs::create_dir_all(&class).unwrap();
    std::os::unix::fs::symlink(&target, class.join("device")).unwrap();
}

/// Review MINOR-3 of #817: the armed key is bound to its device, not to the reused `hidrawN`
/// name. Another FIDO key that gets the same node is a removal of the armed one.
#[test]
fn test_hwk10_identity_is_the_device_not_the_node_name() {
    let tmp = tempfile::tempdir().unwrap();
    let class = tmp.path().join("class");
    linked_device(tmp.path(), "hidraw4", "0003:1050:0407.0012", FIDO);
    let found = discover(&class).unwrap();
    assert_eq!(found.len(), 1);
    let armed = found[0].identity().clone();
    assert_eq!(still_present(&class, &armed), DeviceState::Present);
    // Unplugged, then another FIDO key appears as hidraw4.
    fs::remove_dir_all(class.join("hidraw4")).unwrap();
    linked_device(tmp.path(), "hidraw4", "0003:20a0:42b1.0013", FIDO);
    let other = discover(&class).unwrap();
    assert_eq!(other[0].node(), "hidraw4");
    assert_ne!(other[0].identity(), &armed);
    assert_eq!(still_present(&class, &armed), DeviceState::Absent);
    // The same key moved to another node is still present.
    fs::remove_dir_all(class.join("hidraw4")).unwrap();
    let moved = class.join("hidraw9");
    fs::create_dir_all(&moved).unwrap();
    std::os::unix::fs::symlink(
        tmp.path().join("devices").join("0003:1050:0407.0012"),
        moved.join("device"),
    )
    .unwrap();
    assert_eq!(still_present(&class, &armed), DeviceState::Present);
    // Debug output never shows the device path.
    assert!(!format!("{armed:?} {other:?}").contains("1050"));
}

/// Review MINOR-2 of #817: an unreadable sysfs is `Unknown`, never `Absent`.
#[test]
fn test_hwk10_unreadable_sysfs_is_unknown() {
    let tmp = tempfile::tempdir().unwrap();
    let class = tmp.path().join("class");
    linked_device(tmp.path(), "hidraw4", "0003:1050:0407.0012", FIDO);
    let armed = discover(&class).unwrap()[0].identity().clone();
    // The class directory replaced by a file: read_dir fails.
    let moved = tmp.path().join("class.saved");
    fs::rename(&class, &moved).unwrap();
    fs::write(&class, b"").unwrap();
    assert_eq!(still_present(&class, &armed), DeviceState::Unknown);
    fs::remove_file(&class).unwrap();
    fs::rename(&moved, &class).unwrap();
    // Too many entries to examine.
    let crowded = tempfile::tempdir().unwrap();
    for i in 0..=MAX_HIDRAW_ENTRIES {
        fs::create_dir(crowded.path().join(format!("x{i}"))).unwrap();
    }
    assert_eq!(still_present(crowded.path(), &armed), DeviceState::Unknown);
    // An entry that cannot be read while the armed device is not found (not as root, which
    // reads through any mode).
    if !nix::unistd::geteuid().is_root() {
        fs::remove_dir_all(class.join("hidraw4")).unwrap();
        linked_device(tmp.path(), "hidraw5", "0003:20a0:42b1.0013", FIDO);
        let locked = tmp.path().join("devices").join("0003:20a0:42b1.0013");
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        let result = scan(&class).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(result.incomplete);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        let state = still_present(&class, &armed);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(state, DeviceState::Unknown);
    }
}
