//! HWK10: FIDO discovery through a sysfs-shaped tree — the usage page check, bounds, and the
//! removal poll.

use std::fs;
use std::path::Path;

use soos_hwkey_adapter::hidraw::{
    discover, is_fido_report_descriptor, still_present, DiscoveryError, MAX_HIDRAW_ENTRIES,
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
    assert!(still_present(tmp.path(), "hidraw4"));
    fs::remove_dir_all(tmp.path().join("hidraw4")).unwrap();
    assert!(!still_present(tmp.path(), "hidraw4"));
    // A node reused by a non-FIDO device is a removal.
    device(tmp.path(), "hidraw4", KEYBOARD);
    assert!(!still_present(tmp.path(), "hidraw4"));
}
