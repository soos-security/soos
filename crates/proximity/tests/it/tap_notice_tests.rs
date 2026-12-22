//! The tap unlock notice ledger (GitHub #684, the activity notice of a proximity tap unlock; ADR
//! 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired Phone" item (15); spec
//! `AI/architect_spec_tap_unlock_activity_notice.md` section 4.1; matrix PTN3).
//!
//! The ledger is what the daemon tells `soos-remote` about accepted tap unlocks: a count, the
//! time of the newest one and a 32-bit fingerprint of the paired phone's device id. One record,
//! no history, nothing secret.

use soos_proximity::{phone_fingerprint, DeviceId, TapNoticeLedger, TapNoticeRecord};

const T0: u64 = 1_800_000_000_000;
const OWNER: u32 = 1000;

fn device(first: [u8; 4]) -> DeviceId {
    let mut bytes = [0x5a; 16];
    bytes[..4].copy_from_slice(&first);
    DeviceId::from_bytes(bytes)
}

/// PTN3: nothing recorded reads as the neutral record for every UID.
#[test]
fn test_ptn3_empty_ledger_is_neutral() {
    let ledger = TapNoticeLedger::new();
    for uid in [0, OWNER, u32::MAX] {
        assert_eq!(ledger.view(uid), TapNoticeRecord::default());
    }
    assert_eq!(
        TapNoticeRecord::default(),
        TapNoticeRecord {
            sequence: 0,
            last_unix_ms: 0,
            phone: 0
        }
    );
    assert_eq!(TapNoticeLedger::default().view(OWNER), ledger.view(OWNER));
}

/// PTN3: each accepted tap unlock adds one to the count and keeps the newest time and phone.
#[test]
fn test_ptn3_record_counts_and_keeps_the_newest() {
    let mut ledger = TapNoticeLedger::new();
    let first = device([0xa1, 0xb2, 0xc3, 0xd4]);
    ledger.record(OWNER, &first, T0);
    assert_eq!(
        ledger.view(OWNER),
        TapNoticeRecord {
            sequence: 1,
            last_unix_ms: T0,
            phone: 0xa1b2_c3d4
        }
    );
    let second = device([0x00, 0x00, 0x00, 0x07]);
    ledger.record(OWNER, &second, T0 + 9_000);
    assert_eq!(
        ledger.view(OWNER),
        TapNoticeRecord {
            sequence: 2,
            last_unix_ms: T0 + 9_000,
            phone: 7
        }
    );
    // The PC clock may step back: the newest record wins, the count still grows.
    ledger.record(OWNER, &first, T0 - 5);
    assert_eq!(ledger.view(OWNER).sequence, 3);
    assert_eq!(ledger.view(OWNER).last_unix_ms, T0 - 5);
    assert_eq!(ledger.view(OWNER).phone, 0xa1b2_c3d4);
}

/// PTN3: the record belongs to the unlocked account; any other UID reads the neutral record.
#[test]
fn test_ptn3_another_uid_reads_neutral() {
    let mut ledger = TapNoticeLedger::new();
    ledger.record(OWNER, &device([1, 2, 3, 4]), T0);
    for other in [0, OWNER - 1, OWNER + 1, u32::MAX] {
        assert_eq!(
            ledger.view(other),
            TapNoticeRecord::default(),
            "uid {other}"
        );
    }
    assert_eq!(ledger.view(OWNER).sequence, 1);
}

/// PTN3: one slot. A record of another UID replaces it and starts again at 1, so the memory is
/// constant whatever the number of accounts and unlocks.
#[test]
fn test_ptn3_one_slot_replaced_by_another_uid() {
    let mut ledger = TapNoticeLedger::new();
    for step in 0..50 {
        ledger.record(OWNER, &device([1, 2, 3, 4]), T0 + step);
    }
    assert_eq!(ledger.view(OWNER).sequence, 50);
    ledger.record(OWNER + 1, &device([9, 9, 9, 9]), T0 + 100);
    assert_eq!(ledger.view(OWNER), TapNoticeRecord::default());
    assert_eq!(
        ledger.view(OWNER + 1),
        TapNoticeRecord {
            sequence: 1,
            last_unix_ms: T0 + 100,
            phone: 0x0909_0909
        }
    );
    assert!(std::mem::size_of::<TapNoticeLedger>() <= 64, "one record");
}

/// PTN3: the fingerprint is the first four bytes of the device id, big endian: the eight hex
/// digits the daemon logs for an accepted tap. The other twelve bytes never leave the daemon.
#[test]
fn test_ptn3_fingerprint_is_the_first_four_bytes() {
    let id = device([0xde, 0xad, 0xbe, 0xef]);
    assert_eq!(phone_fingerprint(&id), 0xdead_beef);
    assert_eq!(
        format!("{:08x}", phone_fingerprint(&id)),
        id.to_hex()[..8].to_string()
    );
    let mut other = *id.as_bytes();
    other[4..].copy_from_slice(&[0x11; 12]);
    assert_eq!(
        phone_fingerprint(&DeviceId::from_bytes(other)),
        phone_fingerprint(&id),
        "only the first four bytes are used"
    );
    assert_eq!(phone_fingerprint(&device([0, 0, 0, 1])), 1);
    assert_eq!(
        format!("{:08x}", phone_fingerprint(&device([0, 0, 0, 1]))),
        "00000001"
    );
}

/// PTN3: the record type has exactly the three public fields of the wire answer, none of which
/// can hold a key, a signature, a nonce, an address or a signal strength.
#[test]
fn test_ptn3_record_debug_names_only_the_three_fields() {
    let mut ledger = TapNoticeLedger::new();
    ledger.record(OWNER, &device([0xa1, 0xb2, 0xc3, 0xd4]), T0);
    let text = format!("{:?}", ledger.view(OWNER));
    assert!(text.contains("sequence: 1"), "{text}");
    assert!(text.contains("last_unix_ms"), "{text}");
    assert!(text.contains("phone"), "{text}");
    assert_eq!(text.matches(':').count(), 3, "three fields: {text}");
    assert!(std::mem::size_of::<TapNoticeRecord>() <= 24);
}
