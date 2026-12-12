//! Pure contracts of the Web Push sequence numbers and delivery receipts (GitHub #568
//! follow-ups, ADR 2026-12-12 "Web Push Sequence Numbers and Authenticated Delivery Receipts",
//! architect spec `AI/architect_spec_push_sequence_receipt.md`; matrix PSQ1–PSQ4):
//!
//! - PSQ1 `next_sequence` and the receipt tag (`receipt_tag`, `receipt_matches`);
//! - PSQ2 the stamped payloads carry `notification.data.s` and `.r` next to `data.t`, and are
//!   otherwise the unstamped payloads;
//! - PSQ3 every stamped payload, the worst case included, keeps the #602 fixed length;
//! - PSQ4 the counter and the receipt key persist in the `0600` push store, bounded, written
//!   atomically, and `verify_receipt` accepts only the tag of a message the store issued.
//!
//! Pure functions and a `TempDir` store only: scripted randomness, no clock, no network.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde_json::{json, Value};

use crate::common::passkey::{own_uid, sha256};
use crate::common::push::{decrypt_aes128gcm, ua_keys, UaFixture};

use soos_push_protocol::PushEndpoint;
use soos_remote::alerts::AttemptKind;
use soos_remote::auth::{RandomError, RandomSource};
use soos_remote::config::PushPreviews;
use soos_remote::journal::{AccountClass, SourceClass};
use soos_remote::offline::{OfflineNotice, OfflineReason};
use soos_remote::push::{
    activity_payload_stamped, activity_payload_with, alert_payload, alert_payload_stamped,
    back_online_payload, back_online_payload_stamped, next_sequence, receipt_matches, receipt_tag,
    test_payload, test_payload_stamped, ActivityNotice, AlarmNotice, PushStamp, PushStore,
    PushStoreError, PushSubscription, PushSummary, ReceiptKey,
};
use soos_remote::webpush::encrypt;
use soos_remote::{
    MAX_PUSH_PLAINTEXT_BYTES, MAX_PUSH_SEQUENCE, PUSH_ENCRYPTED_BODY_BYTES, PUSH_RECEIPT_TAG_BYTES,
    PUSH_RECEIPT_TAG_CHARS,
};

const RP_ID: &str = "pc.tail1234.ts.net";
const APPLE: &str = "https://web.push.apple.com/QGuQyavXutnMH-receipt-test-1";
const MOZILLA: &str = "https://updates.push.services.mozilla.com/wpush/v2/receipt-test-2";
/// A send time (2026-10-05).
const NOW_MS: u64 = 1_759_700_000_000;

fn counter_random() -> RandomSource {
    let counter = Arc::new(AtomicU64::new(1));
    Arc::new(move |buf: &mut [u8]| -> Result<(), RandomError> {
        let n = counter.fetch_add(1, Ordering::SeqCst);
        let seed = sha256(&n.to_be_bytes());
        for (i, b) in buf.iter_mut().enumerate() {
            *b = seed[i % 32] ^ (i / 32) as u8;
        }
        Ok(())
    })
}

fn failing_random() -> RandomSource {
    Arc::new(|_: &mut [u8]| -> Result<(), RandomError> { Err(RandomError::Failed) })
}

fn endpoint(text: &str) -> PushEndpoint {
    PushEndpoint::parse(text).unwrap()
}

fn key(seed: u64) -> ReceiptKey {
    let random = counter_random();
    for _ in 0..seed {
        let mut skip = [0u8; 1];
        random(&mut skip).unwrap();
    }
    ReceiptKey::generate(&random).unwrap()
}

fn stamp(seq: u64) -> PushStamp {
    PushStamp {
        seq,
        receipt: receipt_tag(&key(0), &endpoint(APPLE), seq),
    }
}

fn summary() -> PushSummary {
    PushSummary {
        wrong_password: 3,
        locked_out: 0,
        newest_source: SourceClass::LockScreen,
        newest_account: AccountClass::Owner,
        newest_kind: AttemptKind::WrongPassword,
        first_unix_ms: NOW_MS - 60_000,
        last_unix_ms: NOW_MS,
    }
}

fn notice() -> OfflineNotice {
    OfflineNotice {
        reason: OfflineReason::NetworkLost,
        intervals: 1,
        first_start_unix_ms: NOW_MS - 600_000,
        last_end_unix_ms: NOW_MS,
        last_duration_ms: 600_000,
    }
}

fn activity() -> ActivityNotice {
    ActivityNotice {
        passkeys_added: 1,
        ..ActivityNotice::default()
    }
}

fn parse(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}

/// The stamped payload without `data.s` and `data.r` (and without an emptied `data`).
fn unstamp(mut payload: Value) -> Value {
    let data = payload["notification"]
        .as_object_mut()
        .unwrap()
        .get_mut("data")
        .unwrap()
        .as_object_mut()
        .unwrap();
    data.remove("s").unwrap();
    data.remove("r").unwrap();
    if data.is_empty() {
        payload["notification"]
            .as_object_mut()
            .unwrap()
            .remove("data");
    }
    payload
}

fn store_in(dir: &Path) -> PushStore {
    PushStore::new(dir.join("remote-push.json"), own_uid())
}

fn new_sub(text: &str, seed: u8) -> PushSubscription {
    PushSubscription {
        endpoint: endpoint(text),
        keys: UaFixture::new(seed).ua_keys(),
        created_unix_s: 1_759_700_000,
    }
}

fn mode_of(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o7777
}

// ---------------------------------------------------------------------------------------
// PSQ1 — sequence numbers and receipt tags
// ---------------------------------------------------------------------------------------

/// PSQ1: the next number is the greater of the previous one plus one and the send time, never
/// above `MAX_PUSH_SEQUENCE` (JavaScript's `Number.MAX_SAFE_INTEGER`); at the bound there is
/// no next number (fail closed).
#[test]
fn test_psq1_next_sequence_is_monotonic_time_floored_and_bounded() {
    assert_eq!(MAX_PUSH_SEQUENCE, 9_007_199_254_740_991);
    assert_eq!(
        next_sequence(0, NOW_MS),
        Some(NOW_MS),
        "a new subscription starts at now"
    );
    assert_eq!(
        next_sequence(NOW_MS, NOW_MS),
        Some(NOW_MS + 1),
        "same millisecond"
    );
    assert_eq!(
        next_sequence(NOW_MS + 5, NOW_MS),
        Some(NOW_MS + 6),
        "ahead of the clock"
    );
    assert_eq!(
        next_sequence(NOW_MS + 5, NOW_MS - 3_600_000),
        Some(NOW_MS + 6),
        "a clock stepped back never lowers the number"
    );
    assert_eq!(next_sequence(7, 0), Some(8), "no clock");
    assert_eq!(
        next_sequence(0, u64::MAX),
        Some(MAX_PUSH_SEQUENCE),
        "a clock beyond the bound is capped"
    );
    assert_eq!(
        next_sequence(MAX_PUSH_SEQUENCE - 1, 0),
        Some(MAX_PUSH_SEQUENCE)
    );
    assert_eq!(next_sequence(MAX_PUSH_SEQUENCE, 0), None, "exhausted");
    assert_eq!(next_sequence(MAX_PUSH_SEQUENCE, u64::MAX), None);
    assert_eq!(next_sequence(u64::MAX, 0), None);
    let mut previous = 0;
    for now in [NOW_MS, NOW_MS, NOW_MS - 1, NOW_MS + 10, 0, NOW_MS + 10] {
        let next = next_sequence(previous, now).unwrap();
        assert!(next > previous, "strictly increasing: {previous} → {next}");
        previous = next;
    }
}

/// PSQ1: a receipt tag is 22 base64url characters (16 bytes), deterministic, specific to the
/// key, the endpoint and the number; `receipt_matches` accepts exactly that tag.
#[test]
fn test_psq1_receipt_tag_binds_key_endpoint_and_sequence() {
    assert_eq!(PUSH_RECEIPT_TAG_BYTES, 16);
    assert_eq!(PUSH_RECEIPT_TAG_CHARS, 22);
    let (k, other_key) = (key(0), key(5));
    let (apple, mozilla) = (endpoint(APPLE), endpoint(MOZILLA));
    let tag = receipt_tag(&k, &apple, NOW_MS);
    assert_eq!(tag.len(), PUSH_RECEIPT_TAG_CHARS);
    assert!(tag
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
    assert_eq!(tag, receipt_tag(&k, &apple, NOW_MS), "deterministic");
    assert!(receipt_matches(&k, &apple, NOW_MS, &tag));
    for (label, other) in [
        ("next number", receipt_tag(&k, &apple, NOW_MS + 1)),
        ("other endpoint", receipt_tag(&k, &mozilla, NOW_MS)),
        ("other key", receipt_tag(&other_key, &apple, NOW_MS)),
    ] {
        assert_ne!(other, tag, "{label}");
    }
    assert!(!receipt_matches(&k, &apple, NOW_MS + 1, &tag));
    assert!(!receipt_matches(&k, &mozilla, NOW_MS, &tag));
    assert!(!receipt_matches(&other_key, &apple, NOW_MS, &tag));
    let mut flipped = tag.clone().into_bytes();
    flipped[0] = if flipped[0] == b'A' { b'B' } else { b'A' };
    let flipped = String::from_utf8(flipped).unwrap();
    for wrong in [
        String::new(),
        flipped,
        format!("{tag}A"),
        tag[..21].to_string(),
        format!("{}=", &tag[..21]),
        format!("{}+", &tag[..21]),
        "A".repeat(4096),
    ] {
        assert!(!receipt_matches(&k, &apple, NOW_MS, &wrong), "{wrong}");
    }
    // The stored text round-trips; anything but 32 canonical bytes is refused.
    let text = k.encode();
    assert_eq!(text.len(), 43);
    let back = ReceiptKey::parse(&text).unwrap();
    assert_eq!(receipt_tag(&back, &apple, NOW_MS), tag);
    for bad in ["", "AAAA", &"A".repeat(44), &format!("{}=", &text[..42])] {
        assert!(ReceiptKey::parse(bad).is_none(), "{bad}");
    }
    assert!(ReceiptKey::generate(&failing_random()).is_none());
}

// ---------------------------------------------------------------------------------------
// PSQ2 — stamped payloads
// ---------------------------------------------------------------------------------------

/// PSQ2: every stamped payload carries `notification.data.s` (the number) and `.r` (the tag)
/// next to `data.t` for the timed kinds, and is otherwise exactly the unstamped payload; the
/// unstamped builders are unchanged (no `s`, no `r`).
#[test]
fn test_psq2_stamped_payloads_carry_sequence_and_receipt() {
    let st = stamp(NOW_MS + 42);
    for previews in [PushPreviews::Detailed, PushPreviews::Generic] {
        let cases: [(&str, Vec<u8>, Vec<u8>, bool); 4] = [
            (
                "alerts",
                alert_payload_stamped(&summary(), previews, RP_ID, &st).unwrap(),
                alert_payload(&summary(), previews, RP_ID).unwrap(),
                true,
            ),
            (
                "back_online",
                back_online_payload_stamped(&notice(), previews, RP_ID, &st).unwrap(),
                back_online_payload(&notice(), previews, RP_ID).unwrap(),
                true,
            ),
            (
                "activity",
                activity_payload_stamped(
                    &activity(),
                    &AlarmNotice::default(),
                    previews,
                    RP_ID,
                    &st,
                )
                .unwrap(),
                activity_payload_with(&activity(), &AlarmNotice::default(), previews, RP_ID)
                    .unwrap(),
                false,
            ),
            (
                "test",
                test_payload_stamped(RP_ID, &st).unwrap(),
                test_payload(RP_ID).unwrap(),
                false,
            ),
        ];
        for (kind, stamped, plain, timed) in cases {
            let json = parse(&stamped);
            assert_eq!(json["soos"]["kind"], kind);
            let data = &json["notification"]["data"];
            assert_eq!(data["s"], json!(NOW_MS + 42), "{kind} {previews:?}: {json}");
            assert_eq!(data["r"], json!(st.receipt), "{kind} {previews:?}");
            let members: Vec<&str> = data
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            let expected: &[&str] = if timed { &["r", "s", "t"] } else { &["r", "s"] };
            assert_eq!(
                members, expected,
                "{kind}: only the time, the number and the tag"
            );
            if timed {
                assert_eq!(data["t"], json!(NOW_MS), "{kind}");
            }
            let plain_json = parse(&plain);
            assert!(plain_json["notification"]["data"]["s"].is_null(), "{kind}");
            assert!(plain_json["notification"]["data"]["r"].is_null(), "{kind}");
            assert_eq!(
                unstamp(json),
                plain_json,
                "{kind} {previews:?}: nothing else changes"
            );
        }
    }
    // The member order of the stamped alert (time, number, tag).
    let text = String::from_utf8(
        alert_payload_stamped(&summary(), PushPreviews::Generic, RP_ID, &st).unwrap(),
    )
    .unwrap();
    assert!(
        text.contains(&format!(
            "\"data\":{{\"t\":{NOW_MS},\"s\":{},\"r\":\"{}\"}}",
            NOW_MS + 42,
            st.receipt
        )),
        "{text}"
    );
}

// ---------------------------------------------------------------------------------------
// PSQ3 — fixed length (#602, PFR3)
// ---------------------------------------------------------------------------------------

/// PSQ3: the number and the tag stay inside the #602 fixed length. The worst case (the largest
/// number, `u32::MAX` counts, `u64::MAX` times, every alarm and activity sentence) stays at most
/// `MAX_PUSH_PLAINTEXT_BYTES` and every stamped payload encrypts to
/// `PUSH_ENCRYPTED_BODY_BYTES`.
#[test]
fn test_psq3_stamped_payloads_keep_one_body_length() {
    let ua_fixture = ua_keys();
    let ua = ua_fixture.ua_keys();
    let random = counter_random();
    let worst = stamp(MAX_PUSH_SEQUENCE);
    let mut payloads: Vec<(String, Vec<u8>)> = Vec::new();
    for previews in [PushPreviews::Detailed, PushPreviews::Generic] {
        for st in [stamp(1), stamp(NOW_MS), worst.clone()] {
            let extreme = PushSummary {
                wrong_password: u32::MAX,
                locked_out: u32::MAX,
                newest_source: SourceClass::LockScreen,
                newest_account: AccountClass::Other,
                newest_kind: AttemptKind::LockedOut,
                first_unix_ms: u64::MAX,
                last_unix_ms: u64::MAX,
            };
            for (label, s) in [("small", summary()), ("extreme", extreme)] {
                payloads.push((
                    format!("alert {label} {previews:?} {}", st.seq),
                    alert_payload_stamped(&s, previews, RP_ID, &st).unwrap(),
                ));
            }
            let extreme_notice = OfflineNotice {
                reason: OfflineReason::ShutdownOrCrash,
                intervals: u32::MAX,
                first_start_unix_ms: u64::MAX,
                last_end_unix_ms: u64::MAX,
                last_duration_ms: u64::MAX,
            };
            for (label, n) in [("small", notice()), ("extreme", extreme_notice)] {
                payloads.push((
                    format!("back online {label} {previews:?} {}", st.seq),
                    back_online_payload_stamped(&n, previews, RP_ID, &st).unwrap(),
                ));
            }
            let extreme_activity = ActivityNotice {
                passkeys_added: u32::MAX,
                passkeys_removed: u32::MAX,
                funnel_unlocks: u32::MAX,
                funnel_rings: u32::MAX,
            };
            let extreme_alarm = AlarmNotice {
                alarms: u32::MAX,
                silent: u32::MAX,
            };
            for (label, a, alarm) in [
                ("small", activity(), AlarmNotice::default()),
                ("extreme", extreme_activity, extreme_alarm),
            ] {
                payloads.push((
                    format!("activity {label} {previews:?} {}", st.seq),
                    activity_payload_stamped(&a, &alarm, previews, RP_ID, &st).unwrap(),
                ));
            }
            payloads.push((
                format!("test {}", st.seq),
                test_payload_stamped(RP_ID, &st).unwrap(),
            ));
        }
    }
    let largest = payloads.iter().map(|(_, p)| p.len()).max().unwrap();
    assert!(
        largest <= MAX_PUSH_PLAINTEXT_BYTES,
        "worst case {largest} > {MAX_PUSH_PLAINTEXT_BYTES}"
    );
    for (label, payload) in &payloads {
        let json = parse(payload);
        assert!(json["notification"]["data"]["s"].is_u64(), "{label}");
        let body = encrypt(payload, &ua, &random).unwrap();
        assert_eq!(body.len(), PUSH_ENCRYPTED_BODY_BYTES, "{label}");
        assert_eq!(&decrypt_aes128gcm(&body, &ua_fixture), payload, "{label}");
    }
}

// ---------------------------------------------------------------------------------------
// PSQ4 — counter and receipt key in the push store
// ---------------------------------------------------------------------------------------

/// PSQ4: `next_stamp` writes the next number (and, the first time, the receipt key) to the
/// `0600` store before returning it; a new `PushStore` over the same file (a restart) goes on
/// from the stored number; the key never changes once written; a removed endpoint is not
/// stamped and nothing is written; each subscription has its own counter.
#[test]
fn test_psq4_counter_and_key_persist_across_restarts() {
    let random = counter_random();
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(dir.path());
    store.load_or_create(&random).unwrap();
    store.upsert(new_sub(APPLE, 1), &random).unwrap();
    store.upsert(new_sub(MOZILLA, 2), &random).unwrap();
    let path = store.path().to_path_buf();
    let legacy: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(
        legacy.get("receipt_key").is_none(),
        "no key before the first message"
    );
    assert!(legacy["subscriptions"][0].get("seq").is_none(), "{legacy}");

    let first = store
        .next_stamp(&endpoint(APPLE), NOW_MS, &random)
        .unwrap()
        .unwrap();
    assert_eq!(first.seq, NOW_MS);
    assert_eq!(mode_of(&path), 0o600, "atomic write keeps 0600");
    let json: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(json["subscriptions"][0]["seq"], json!(NOW_MS));
    assert!(
        json["subscriptions"][1].get("seq").is_none(),
        "per subscription"
    );
    let key_text = json["receipt_key"].as_str().unwrap().to_string();
    assert_eq!(key_text.len(), 43);
    let file = store.load().unwrap().unwrap();
    assert_eq!(file.sequence(&endpoint(APPLE)), NOW_MS);
    assert_eq!(file.sequence(&endpoint(MOZILLA)), 0);
    let k = ReceiptKey::parse(&key_text).unwrap();
    assert_eq!(first.receipt, receipt_tag(&k, &endpoint(APPLE), NOW_MS));

    // A restart: a new store object over the same file goes on, the key unchanged.
    let restarted = store_in(dir.path());
    let second = restarted
        .next_stamp(&endpoint(APPLE), NOW_MS - 5_000, &random)
        .unwrap()
        .unwrap();
    assert_eq!(
        second.seq,
        NOW_MS + 1,
        "never reused, never lowered by the clock"
    );
    let other = restarted
        .next_stamp(&endpoint(MOZILLA), NOW_MS + 7, &random)
        .unwrap()
        .unwrap();
    assert_eq!(other.seq, NOW_MS + 7);
    let json: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        json["receipt_key"],
        json!(key_text),
        "the key is drawn once"
    );
    assert_eq!(json["subscriptions"][0]["seq"], json!(NOW_MS + 1));
    assert_eq!(json["subscriptions"][1]["seq"], json!(NOW_MS + 7));

    // An endpoint that is not stored: nothing is written.
    let before = fs::read(&path).unwrap();
    let gone = "https://fcm.googleapis.com/fcm/send/receipt-test-3";
    assert!(restarted
        .next_stamp(&endpoint(gone), NOW_MS, &random)
        .unwrap()
        .is_none());
    assert_eq!(fs::read(&path).unwrap(), before);

    // Removing a subscription drops its counter from the file.
    restarted
        .remove_endpoint(&endpoint(APPLE), &random)
        .unwrap();
    let json: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(json["subscriptions"].as_array().unwrap().len(), 1);
    assert_eq!(json["subscriptions"][0]["seq"], json!(NOW_MS + 7));

    // `push reset` starts over without a key; the time floor keeps new numbers above the old.
    let reset = restarted.reset(&random).unwrap();
    assert_eq!(reset.subscriptions.len(), 0);
    let json: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(json.get("receipt_key").is_none());
}

/// PSQ4: the store bounds. A stored number above `MAX_PUSH_SEQUENCE`, a malformed receipt key
/// or a mistyped number make the store malformed (never repaired); a subscription at the bound
/// is `Exhausted` and nothing is written; a failing random source while the key is drawn is
/// `Random` and nothing is written.
#[test]
fn test_psq4_store_bounds_and_failures() {
    let random = counter_random();
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(dir.path());
    store.load_or_create(&random).unwrap();
    store.upsert(new_sub(APPLE, 1), &random).unwrap();
    let path = store.path().to_path_buf();
    let base: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let write = |value: &Value| {
        fs::write(&path, serde_json::to_vec(value).unwrap()).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    };

    // The random source fails while the first key is drawn: nothing written.
    let before = fs::read(&path).unwrap();
    assert_eq!(
        store
            .next_stamp(&endpoint(APPLE), NOW_MS, &failing_random())
            .err(),
        Some(PushStoreError::Random)
    );
    assert_eq!(fs::read(&path).unwrap(), before);

    // At the bound: exhausted, nothing written.
    let mut at_bound = base.clone();
    at_bound["subscriptions"][0]["seq"] = json!(MAX_PUSH_SEQUENCE);
    write(&at_bound);
    assert_eq!(
        store.load().unwrap().unwrap().sequence(&endpoint(APPLE)),
        MAX_PUSH_SEQUENCE
    );
    let before = fs::read(&path).unwrap();
    assert_eq!(
        store.next_stamp(&endpoint(APPLE), NOW_MS, &random).err(),
        Some(PushStoreError::Exhausted)
    );
    assert_eq!(fs::read(&path).unwrap(), before);

    for (label, mutate) in [
        (
            "above the bound",
            Box::new(|v: &mut Value| v["subscriptions"][0]["seq"] = json!(MAX_PUSH_SEQUENCE + 1))
                as Box<dyn Fn(&mut Value)>,
        ),
        (
            "negative",
            Box::new(|v: &mut Value| v["subscriptions"][0]["seq"] = json!(-1)),
        ),
        (
            "text",
            Box::new(|v: &mut Value| v["subscriptions"][0]["seq"] = json!("1")),
        ),
        (
            "short key",
            Box::new(|v: &mut Value| v["receipt_key"] = json!("AAAA")),
        ),
        (
            "padded key",
            Box::new(|v: &mut Value| v["receipt_key"] = json!(format!("{}=", "A".repeat(43)))),
        ),
        (
            "key not text",
            Box::new(|v: &mut Value| v["receipt_key"] = json!(7)),
        ),
    ] {
        let mut value = base.clone();
        mutate(&mut value);
        write(&value);
        assert_eq!(
            store.load().err(),
            Some(PushStoreError::Malformed),
            "{label}"
        );
        let before = fs::read(&path).unwrap();
        assert!(
            store.next_stamp(&endpoint(APPLE), NOW_MS, &random).is_err(),
            "{label}"
        );
        assert_eq!(fs::read(&path).unwrap(), before, "{label}: never repaired");
    }
}

/// PSQ4: `verify_receipt` names the subscription whose message the tag confirms, and only for
/// a number the store issued to it (`1..=sequence`): a later or zero number, another
/// subscription's tag, a wrong tag or a store without a key name nobody.
#[test]
fn test_psq4_verify_receipt_accepts_only_issued_messages() {
    let random = counter_random();
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(dir.path());
    store.load_or_create(&random).unwrap();
    store.upsert(new_sub(APPLE, 1), &random).unwrap();
    store.upsert(new_sub(MOZILLA, 2), &random).unwrap();
    assert!(
        store
            .load()
            .unwrap()
            .unwrap()
            .verify_receipt(NOW_MS, "A".repeat(22).as_str())
            .is_none(),
        "no key yet"
    );
    let a1 = store
        .next_stamp(&endpoint(APPLE), NOW_MS, &random)
        .unwrap()
        .unwrap();
    let a2 = store
        .next_stamp(&endpoint(APPLE), NOW_MS, &random)
        .unwrap()
        .unwrap();
    let m1 = store
        .next_stamp(&endpoint(MOZILLA), NOW_MS, &random)
        .unwrap()
        .unwrap();
    let file = store.load().unwrap().unwrap();
    assert_eq!(
        file.verify_receipt(a1.seq, &a1.receipt),
        Some(endpoint(APPLE))
    );
    assert_eq!(
        file.verify_receipt(a2.seq, &a2.receipt),
        Some(endpoint(APPLE))
    );
    assert_eq!(
        file.verify_receipt(m1.seq, &m1.receipt),
        Some(endpoint(MOZILLA))
    );
    assert_eq!(
        file.verify_receipt(a1.seq, &a2.receipt),
        None,
        "another message's tag"
    );
    assert_eq!(m1.seq, a1.seq, "both counters start at the send time");
    assert_eq!(
        file.verify_receipt(m1.seq, &a1.receipt),
        Some(endpoint(APPLE)),
        "a tag names its own subscription, never another with the same number"
    );
    // A number not yet issued, even with its correct tag, is refused.
    let k = ReceiptKey::parse(
        serde_json::from_slice::<Value>(&fs::read(store.path()).unwrap()).unwrap()["receipt_key"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let future = a2.seq + 1;
    assert_eq!(
        file.verify_receipt(future, &receipt_tag(&k, &endpoint(APPLE), future)),
        None,
        "not issued yet"
    );
    assert_eq!(
        file.verify_receipt(0, &receipt_tag(&k, &endpoint(APPLE), 0)),
        None,
        "zero is never issued"
    );
    for wrong in ["", "not a tag", &"A".repeat(22), &a1.receipt.to_lowercase()] {
        if wrong != a1.receipt {
            assert_eq!(file.verify_receipt(a1.seq, wrong), None, "{wrong}");
        }
    }
    // A removed subscription's tags name nobody.
    store.remove_endpoint(&endpoint(APPLE), &random).unwrap();
    let file = store.load().unwrap().unwrap();
    assert_eq!(file.verify_receipt(a2.seq, &a2.receipt), None);
    assert_eq!(
        file.verify_receipt(m1.seq, &m1.receipt),
        Some(endpoint(MOZILLA))
    );
}
