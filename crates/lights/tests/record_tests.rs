//! Contract of the snapshot and restore record of `soos-lights` (GitHub #743 part 3,
//! architect spec `AI/architect_spec_intruder_alarm.md` §3.5, Revision 9; test contract
//! §3.11 test 10, pure and file parts; matrix ITA40): identity hashes (no raw name, serial or
//! location in the file), the location-free `id_stable` fallback when unique, the hex mode
//! field and colour arrays (round-trip and bounds), the stored protocol, the 1 h age limit,
//! and the 0600 atomic, symlink-refusing, bounded file.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use std::fs;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};

use common::blob;
use common::fixtures;
use proptest::prelude::*;
use soos_lights::record::{
    delete_record, encode_record, from_hex, identity_hash, match_record, parse_record, read_record,
    replay_decision, snapshot, stable_hash, to_hex, write_record, RecordDevice, RecordError,
    ReplayDecision, RestoreRecord, MAX_RECORD_BYTES, RECORD_FILE_NAME, RECORD_VERSION,
    RESTORE_MAX_AGE_S, RESTORE_RETRY_MS,
};
use soos_lights::sdk::codec::{Controller, MAX_LEDS};

const G502_ID: &str = "a049f1ab0ca5c4d5e036d4d93dfb80eb1104614d9228b293017b1b859762f3ec";
const G502_ID_STABLE: &str = "3279ba4ee5d6a478ccea26d92a5892a003bac8b21f8e0cfe446a73021a2ebbdb";
const T: u64 = 1_765_500_000_000;

fn device(seed: u8) -> RecordDevice {
    RecordDevice {
        id: format!("{seed:02x}").repeat(32),
        id_stable: format!("{:02x}", seed.wrapping_add(100)).repeat(32),
        mode_index: u32::from(seed),
        mode: "0700537461746963000b000000".to_owned(),
        colors: vec![0x0010_2030, 0x00FF_0000],
    }
}

fn record(devices: Vec<RecordDevice>) -> RestoreRecord {
    RestoreRecord {
        v: RECORD_VERSION,
        written_unix_ms: T,
        port: 6742,
        protocol: 4,
        devices,
    }
}

/// ITA40 (test 10): the constants of §3.2 and §3.5.
#[test]
fn test_ita40_record_constants() {
    assert_eq!(RECORD_FILE_NAME, "soos-lights-restore.json");
    assert_eq!(RECORD_VERSION, 1);
    assert_eq!(MAX_RECORD_BYTES, 2 * 1024 * 1024);
    assert_eq!(RESTORE_MAX_AGE_S, 3600);
    assert_eq!(RESTORE_RETRY_MS, 5000);
}

/// ITA40 (test 10): lowercase hex, written and parsed in-house.
#[test]
fn test_ita40_hex_codec() {
    assert_eq!(to_hex(&[0x00, 0xAB, 0xFF, 0x10]), "00abff10");
    assert_eq!(to_hex(&[]), "");
    assert_eq!(from_hex("00abff10"), Some(vec![0x00, 0xAB, 0xFF, 0x10]));
    assert_eq!(from_hex(""), Some(Vec::new()));
    for bad in ["0", "abc", "zz", "0g", " 00", "00 ", "+0"] {
        assert_eq!(from_hex(bad), None, "{bad:?}");
    }
}

/// ITA40 (test 10): the identity is SHA-256 of `name ‖ 0 ‖ vendor ‖ 0 ‖ location ‖ 0 ‖
/// serial` and `id_stable` of `name ‖ 0 ‖ vendor ‖ 0 ‖ serial`, lowercase hex.
#[test]
fn test_ita40_identity_hashes_known_values() {
    let c = fixtures::g502();
    assert_eq!(identity_hash(&c), G502_ID);
    assert_eq!(stable_hash(&c), G502_ID_STABLE);
}

/// ITA40 (test 10): a location change (re-plug) changes the identity but not `id_stable`.
#[test]
fn test_ita40_location_changes_identity_not_stable_hash() {
    let a = fixtures::legion(4);
    let mut b = a.clone();
    b.location = b"HID: /dev/hidraw7".to_vec();
    assert_ne!(identity_hash(&a), identity_hash(&b));
    assert_eq!(stable_hash(&a), stable_hash(&b));
    assert_eq!(identity_hash(&a).len(), 64);
    let mut c = a.clone();
    c.serial = b"X".to_vec();
    assert_ne!(stable_hash(&a), stable_hash(&c));
}

/// ITA40 (test 10): the snapshot carries the identities, the active mode index, the hex of
/// its mode record and the colours.
#[test]
fn test_ita40_snapshot_of_a_device() {
    let c = fixtures::legion(4);
    let s = snapshot(&c, 4).unwrap();
    assert_eq!(s.id, identity_hash(&c));
    assert_eq!(s.id_stable, stable_hash(&c));
    assert_eq!(s.mode_index, fixtures::LEGION_STATIC as u32);
    assert_eq!(
        s.mode,
        to_hex(&blob::mode_record(&c.modes[fixtures::LEGION_STATIC], 4))
    );
    assert_eq!(s.colors, c.colors);
    let v3 = snapshot(&fixtures::legion(3), 3).unwrap();
    assert_eq!(
        v3.mode,
        to_hex(&blob::mode_record(&c.modes[fixtures::LEGION_STATIC], 3))
    );
}

/// ITA40/L7 (test 10): the record round-trips, has exactly the keys of §3.5, and never
/// holds a raw name, serial or location.
#[test]
fn test_ita40_record_round_trip_and_privacy() {
    let devices: Vec<RecordDevice> = [fixtures::legion(4), fixtures::g502()]
        .iter()
        .map(|c| snapshot(c, 4).unwrap())
        .collect();
    let r = record(devices);
    let bytes = encode_record(&r).unwrap();
    assert_eq!(parse_record(&bytes).unwrap(), r);
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let mut keys: Vec<&String> = v.as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(
        keys,
        ["devices", "port", "protocol", "v", "written_unix_ms"]
    );
    let mut dkeys: Vec<&String> = v["devices"][0].as_object().unwrap().keys().collect();
    dkeys.sort();
    assert_eq!(dkeys, ["colors", "id", "id_stable", "mode", "mode_index"]);
    let text = String::from_utf8(bytes).unwrap();
    for secret in ["G502", "Legion", "ABCD1234", "hidraw", "Logitech", "Lenovo"] {
        assert!(!text.contains(secret), "{secret} leaked into the record");
    }
    // The mode field is lowercase hex of the record.
    assert!(r.devices[0]
        .mode
        .chars()
        .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)));
}

/// ITA40 (test 10): bounds: 32 devices accepted, 33 refused; `MAX_LEDS` colours accepted,
/// one more refused.
#[test]
fn test_ita40_record_bounds() {
    let r = record((0..32).map(device).collect());
    assert_eq!(parse_record(&serde_json::to_vec(&r).unwrap()).unwrap(), r);
    let r33 = record((0..33).map(device).collect());
    assert_eq!(
        parse_record(&serde_json::to_vec(&r33).unwrap()),
        Err(RecordError::Bound)
    );
    assert_eq!(encode_record(&r33), Err(RecordError::Bound));

    let mut d = device(1);
    d.colors = vec![1; MAX_LEDS];
    let ok = record(vec![d.clone()]);
    assert!(parse_record(&serde_json::to_vec(&ok).unwrap()).is_ok());
    d.colors.push(1);
    let over = record(vec![d]);
    assert_eq!(
        parse_record(&serde_json::to_vec(&over).unwrap()),
        Err(RecordError::Bound)
    );
}

/// ITA40 (test 10): a record above 2 MiB is refused before parsing.
#[test]
fn test_ita40_record_size_bound() {
    let mut bytes = serde_json::to_vec(&record(vec![device(1)])).unwrap();
    bytes.resize(usize::try_from(MAX_RECORD_BYTES).unwrap() + 1, b' ');
    assert_eq!(parse_record(&bytes), Err(RecordError::TooLarge));
}

/// ITA40 (test 10): malformed records: another version, an unknown field, a hash that is not
/// 64 lowercase hex, a mode that is not hex, broken JSON.
#[test]
fn test_ita40_record_malformed() {
    let mut r = record(vec![device(1)]);
    r.v = 2;
    assert_eq!(
        parse_record(&serde_json::to_vec(&r).unwrap()),
        Err(RecordError::Malformed)
    );
    let mut v = serde_json::to_value(record(vec![device(1)])).unwrap();
    v["extra"] = serde_json::json!(1);
    assert_eq!(
        parse_record(&serde_json::to_vec(&v).unwrap()),
        Err(RecordError::Malformed)
    );
    for patch in [
        ("id", serde_json::json!("ab")),
        ("id", serde_json::json!("AB".repeat(32))),
        ("id_stable", serde_json::json!("zz".repeat(32))),
        ("mode", serde_json::json!("abc")),
        ("mode", serde_json::json!("xyz0")),
    ] {
        let mut v = serde_json::to_value(record(vec![device(1)])).unwrap();
        v["devices"][0][patch.0] = patch.1.clone();
        assert_eq!(
            parse_record(&serde_json::to_vec(&v).unwrap()),
            Err(RecordError::Malformed),
            "{patch:?}"
        );
    }
    assert_eq!(parse_record(b"{\"v\":1,"), Err(RecordError::Malformed));
}

/// ITA40 (test 10): written 0600 atomically, read back equal; deleted; a missing record is
/// `None`; no temp file left behind.
#[test]
fn test_ita40_record_file_write_read_delete() {
    let d = common::runtime_dir();
    let r = record(vec![device(1), device(2)]);
    assert_eq!(read_record(d.path(), common::uid()), Ok(None));
    write_record(d.path(), common::uid(), &r).unwrap();
    let path = d.path().join(RECORD_FILE_NAME);
    let meta = fs::symlink_metadata(&path).unwrap();
    assert!(meta.file_type().is_file());
    assert_eq!(meta.mode() & 0o777, 0o600);
    assert_eq!(read_record(d.path(), common::uid()), Ok(Some(r.clone())));
    let names: Vec<String> = fs::read_dir(d.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, [RECORD_FILE_NAME]);
    delete_record(d.path()).unwrap();
    assert_eq!(read_record(d.path(), common::uid()), Ok(None));
    delete_record(d.path()).unwrap();
}

/// ITA40 (test 10): the runtime directory must be owned by the uid and private.
#[test]
fn test_ita40_record_write_refuses_unsafe_dir() {
    let d = common::runtime_dir();
    fs::set_permissions(d.path(), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        write_record(d.path(), common::uid(), &record(vec![device(1)])),
        Err(RecordError::UnsafeDir)
    );
    fs::set_permissions(d.path(), fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        write_record(
            d.path(),
            common::uid().wrapping_add(1),
            &record(vec![device(1)])
        ),
        Err(RecordError::UnsafeDir)
    );
    assert!(!d.path().join(RECORD_FILE_NAME).exists());
}

/// ITA40 (test 10): the write never follows a planted symlink (it replaces it); the read
/// refuses a symlink.
#[test]
fn test_ita40_record_symlink_never_followed() {
    let d = common::runtime_dir();
    let elsewhere = d.path().join("victim");
    fs::write(&elsewhere, b"keep").unwrap();
    let path = d.path().join(RECORD_FILE_NAME);
    symlink(&elsewhere, &path).unwrap();
    assert_eq!(
        read_record(d.path(), common::uid()),
        Err(RecordError::NotRegular)
    );
    write_record(d.path(), common::uid(), &record(vec![device(1)])).unwrap();
    assert_eq!(fs::read(&elsewhere).unwrap(), b"keep");
    assert!(fs::symlink_metadata(&path).unwrap().file_type().is_file());
}

/// ITA40 (test 10): the read checks the owner, the mode and the size.
#[test]
fn test_ita40_record_read_checks_owner_mode_size() {
    let d = common::runtime_dir();
    write_record(d.path(), common::uid(), &record(vec![device(1)])).unwrap();
    let path = d.path().join(RECORD_FILE_NAME);
    assert_eq!(
        read_record(d.path(), common::uid().wrapping_add(1)),
        Err(RecordError::WrongOwner)
    );
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(
        read_record(d.path(), common::uid()),
        Err(RecordError::InsecureMode)
    );
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let f = fs::OpenOptions::new().append(true).open(&path).unwrap();
    f.set_len(MAX_RECORD_BYTES + 1).unwrap();
    assert_eq!(
        read_record(d.path(), common::uid()),
        Err(RecordError::TooLarge)
    );
}

// ---------------------------------------------------------------------------------------
// Matching and the replay rule
// ---------------------------------------------------------------------------------------

fn snapshots(cs: &[Controller]) -> Vec<RecordDevice> {
    cs.iter().map(|c| snapshot(c, 4).unwrap()).collect()
}

/// ITA40 (test 10): devices are matched by identity across an index shuffle; a vanished
/// device is skipped; an index is never an identity.
#[test]
fn test_ita40_match_by_identity_across_index_shuffle() {
    let rec = snapshots(&[fixtures::legion(4), fixtures::g502(), fixtures::wooting()]);
    let current = vec![
        (0u32, fixtures::wooting()),
        (1u32, fixtures::static_only()),
        (2u32, fixtures::legion(4)),
    ];
    let mut m = match_record(&rec, &current);
    m.sort_unstable();
    assert_eq!(
        m,
        [(0, 2), (2, 0)],
        "Legion → 2, Wooting → 0, G502 vanished"
    );
}

/// ITA40 (test 10, Revision 9): a re-plugged device (location changed) is matched by
/// `id_stable` when that hash is unique among the current devices and the record.
#[test]
fn test_ita40_match_replugged_device_by_stable_hash() {
    let rec = snapshots(&[fixtures::legion(4), fixtures::g502()]);
    let mut moved = fixtures::legion(4);
    moved.location = b"HID: /dev/hidraw7".to_vec();
    let current = vec![(0u32, fixtures::g502()), (1u32, moved)];
    let mut m = match_record(&rec, &current);
    m.sort_unstable();
    assert_eq!(m, [(0, 1), (1, 0)]);
}

/// ITA40 (test 10, Revision 9): when two devices share `id_stable` (same name, vendor and
/// serial), a device whose full identity no longer matches is skipped.
#[test]
fn test_ita40_match_ambiguous_stable_hash_skipped() {
    let mut a = fixtures::g502();
    a.location = b"HID: /dev/hidraw5".to_vec();
    let mut b = fixtures::g502();
    b.location = b"HID: /dev/hidraw6".to_vec();
    let rec = snapshots(&[a.clone(), b.clone()]);
    // Both re-plugged to new locations: neither full identity matches, the stable hash is
    // shared: both skipped.
    let mut a2 = a.clone();
    a2.location = b"HID: /dev/hidraw8".to_vec();
    let mut b2 = b.clone();
    b2.location = b"HID: /dev/hidraw9".to_vec();
    assert!(match_record(&rec, &[(0, a2.clone()), (1, b2)]).is_empty());
    // Exact identities still match even when the stable hash is shared.
    let mut m = match_record(&rec, &[(0, b), (1, a)]);
    m.sort_unstable();
    assert_eq!(m, [(0, 1), (1, 0)]);
    // A unique current device whose stable hash appears twice in the record is skipped.
    assert!(match_record(&rec, &[(0, a2)]).is_empty());
}

/// ITA40 (test 10): the replay rule: at most 1 h old (exactly 1 h replays), the same port,
/// the same protocol; another protocol is kept until its age limit; older is dropped.
#[test]
fn test_ita40_replay_decision() {
    let r = record(vec![device(1)]);
    let hour = RESTORE_MAX_AGE_S * 1000;
    assert_eq!(replay_decision(&r, T, 6742, 4), ReplayDecision::Replay);
    assert_eq!(
        replay_decision(&r, T + hour, 6742, 4),
        ReplayDecision::Replay
    );
    assert_eq!(
        replay_decision(&r, T + hour + 1, 6742, 4),
        ReplayDecision::Drop
    );
    assert_eq!(replay_decision(&r, T + 1000, 6742, 3), ReplayDecision::Keep);
    assert_eq!(replay_decision(&r, T + 1000, 6743, 4), ReplayDecision::Keep);
    assert_eq!(
        replay_decision(&r, T + hour + 1, 6742, 3),
        ReplayDecision::Drop
    );
}

proptest! {
    /// ITA40 (test 10): hex round-trips for any bytes.
    #[test]
    fn prop_ita40_hex_round_trip(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
        let h = to_hex(&bytes);
        prop_assert_eq!(h.len(), bytes.len() * 2);
        prop_assert_eq!(from_hex(&h), Some(bytes));
    }

    /// ITA40 (test 10): the record parser never panics on arbitrary bytes.
    #[test]
    fn prop_ita40_parse_record_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..1024)) {
        let _ = parse_record(&bytes);
    }

    /// ITA40 (test 10): any record within the bounds round-trips.
    #[test]
    fn prop_ita40_record_round_trip(
        n in 0usize..4,
        colors in proptest::collection::vec(any::<u32>(), 0..64),
        mode in proptest::collection::vec(any::<u8>(), 0..64),
        written in any::<u64>(),
        port in 1u16..,
    ) {
        let devices: Vec<RecordDevice> = (0..n)
            .map(|i| RecordDevice {
                colors: colors.clone(),
                mode: to_hex(&mode),
                ..device(i as u8)
            })
            .collect();
        let r = RestoreRecord { written_unix_ms: written, port, ..record(devices) };
        prop_assert_eq!(parse_record(&encode_record(&r).unwrap()).unwrap(), r);
    }
}
