//! Contract tests of the tap unlock notice in `soos-remote` (GitHub #684, the activity notice of
//! a proximity tap unlock; ADR 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired
//! Phone" item (15); spec `AI/architect_spec_tap_unlock_activity_notice.md` section 5; matrix
//! PTN8–PTN11).
//!
//! - PTN8: the pure watch turns the daemon's readings into notices: once per accepted tap
//!   unlock, never again for an unchanged reading, and it sets the poll cadence.
//! - PTN9: the payload is the activity notice with one more fixed sentence and three fields.
//! - PTN10: the daemon client sends one bounded `TapUnlockNotice` request and fails closed.
//! - PTN11: the service polls only with push active and sends the notice to every device.
//!
//! The daemon is a fake on a socket inside a `TempDir`, or a scripted [`TapNoticeSource`]. No
//! network, no logind, no `~/.config`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use crate::common::harness;
use crate::common::passkey;
use crate::common::push;

use std::collections::VecDeque;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixListener;
use tokio::sync::oneshot;
use tokio::time::Instant;

use harness::*;
use passkey::*;
use push::*;
use soos_protocol::codec::encode;
use soos_protocol::message::{decode_client_message, ClientMessage};
use soos_protocol::types::{
    ReasonClass, Request, RequestKind, Response, TapUnlockNoticeResponse, Verdict, CURRENT_VERSION,
};
use soos_remote::config::{AuthConfig, PushConfig, PushPreviews, RemoteConfig, TailscaleLogin};
use soos_remote::push::{
    activity_payload_stamped, activity_payload_with, utc_minute_label, ActivityNotice, AlarmNotice,
    PushSettings, PushStamp,
};
use soos_remote::server::{serve, ServerState};
use soos_remote::tap_notice::{
    tap_activity_payload, tap_activity_payload_stamped, DaemonTapNoticeClient, TapNoticeError,
    TapNoticePoll, TapNoticeReading, TapNoticeSource, TapNoticeStep, TapNoticeWatch,
    TapUnlockNotice,
};
use soos_remote::{
    ACTIVITY_PUSH_MIN_INTERVAL_MS, CAMERA_DAEMON_SERVICE, CREDENTIALS_FILE_NAME,
    DEFAULT_POLL_INTERVAL_MS, MAX_HOST_LEN, MAX_PUSH_PLAINTEXT_BYTES, PUSH_ACTIVITY_TOPIC,
    PUSH_STORE_FILE_NAME, TAP_NOTICE_CONNECT_TIMEOUT_MS, TAP_NOTICE_FAST_RETRIES,
    TAP_NOTICE_IDLE_POLL_INTERVAL_MS, TAP_NOTICE_IO_TIMEOUT_MS, TAP_NOTICE_POLL_INTERVAL_MS,
};

const RP: &str = "pc.tail1234.ts.net";
const SUBJECT: &str = "mailto:owner@example.com";
/// 2027-01-15 08:00:00 UTC.
const T0: u64 = 1_800_000_000_000;
const T0_LABEL: &str = "2027-01-15 08:00 UTC";
const PHONE: u32 = 0xa1b2_c3d4;
const PHONE_HEX: &str = "a1b2c3d4";

fn reading(sequence: u64, last_unix_ms: u64) -> TapNoticeReading {
    TapNoticeReading {
        sequence,
        last_unix_ms,
        phone: PHONE,
    }
}

fn served(sequence: u64, last_unix_ms: u64) -> TapNoticePoll {
    TapNoticePoll::Served(reading(sequence, last_unix_ms))
}

fn tap(unlocks: u32, last_unix_ms: u64) -> TapUnlockNotice {
    TapUnlockNotice {
        unlocks,
        last_unix_ms,
        phone: PHONE,
    }
}

// ---------------------------------------------------------------------------------------
// PTN8 — the watch
// ---------------------------------------------------------------------------------------

fn quiet(next_poll_ms: u64) -> TapNoticeStep {
    TapNoticeStep {
        notice: None,
        next_poll_ms,
    }
}

fn notified(unlocks: u32, last_unix_ms: u64) -> TapNoticeStep {
    TapNoticeStep {
        notice: Some(tap(unlocks, last_unix_ms)),
        next_poll_ms: TAP_NOTICE_POLL_INTERVAL_MS,
    }
}

/// PTN8: the cadence constants: a served daemon is asked every 5 s, anything else every 60 s.
#[test]
fn test_ptn8_cadence_constants() {
    assert_eq!(TAP_NOTICE_POLL_INTERVAL_MS, 5_000);
    assert_eq!(TAP_NOTICE_IDLE_POLL_INTERVAL_MS, 60_000);
    const { assert!(TAP_NOTICE_POLL_INTERVAL_MS < TAP_NOTICE_IDLE_POLL_INTERVAL_MS) };
    const {
        assert!(
            TAP_NOTICE_CONNECT_TIMEOUT_MS + TAP_NOTICE_IO_TIMEOUT_MS < TAP_NOTICE_POLL_INTERVAL_MS
        );
    };
    assert_eq!(TAP_NOTICE_FAST_RETRIES, 12);
    assert!(
        u64::from(TAP_NOTICE_FAST_RETRIES) * TAP_NOTICE_POLL_INTERVAL_MS
            <= TAP_NOTICE_IDLE_POLL_INTERVAL_MS,
        "the quick retries last at most one idle interval"
    );
}

/// PTN8: a poll without a usable answer (no daemon, both connection slots of the account in
/// use, a timeout) never produces a notice and never loses the last reading. Before the daemon
/// ever served the record, and after a refusal, it waits the idle delay. After a served poll it
/// is retried at the short delay, at most `TAP_NOTICE_FAST_RETRIES` times in a row.
#[test]
fn test_ptn8_failed_poll_cadence() {
    let mut watch = TapNoticeWatch::new(T0);
    for _ in 0..3 {
        assert_eq!(
            watch.observe(TapNoticePoll::Failed),
            quiet(TAP_NOTICE_IDLE_POLL_INTERVAL_MS),
            "never served: idle"
        );
    }
    assert_eq!(watch.observe(served(1, T0 - 1)).notice, None);
    for attempt in 1..=TAP_NOTICE_FAST_RETRIES {
        assert_eq!(
            watch.observe(TapNoticePoll::Failed),
            quiet(TAP_NOTICE_POLL_INTERVAL_MS),
            "retry {attempt} after a served poll"
        );
    }
    for _ in 0..3 {
        assert_eq!(
            watch.observe(TapNoticePoll::Failed),
            quiet(TAP_NOTICE_IDLE_POLL_INTERVAL_MS),
            "the retries are spent"
        );
    }
    // The reading survived the failures: the unlock made meanwhile is one notice, and a served
    // poll gives the retries back.
    assert_eq!(
        watch.observe(served(2, T0 + 70_000)),
        notified(1, T0 + 70_000)
    );
    assert_eq!(
        watch.observe(TapNoticePoll::Failed),
        quiet(TAP_NOTICE_POLL_INTERVAL_MS)
    );
    // A refusal ends the quick retries at once.
    assert_eq!(
        watch.observe(TapNoticePoll::NotServed),
        quiet(TAP_NOTICE_IDLE_POLL_INTERVAL_MS)
    );
    assert_eq!(
        watch.observe(TapNoticePoll::Failed),
        quiet(TAP_NOTICE_IDLE_POLL_INTERVAL_MS)
    );
    assert_eq!(
        watch.observe(served(2, T0 + 70_000)),
        quiet(TAP_NOTICE_POLL_INTERVAL_MS),
        "unchanged across the refusal and the failures"
    );
}

/// PTN8: not served (tap unlock off, an older daemon, no daemon): no notice, the idle cadence,
/// however often it repeats.
#[test]
fn test_ptn8_not_served_is_quiet_and_idle() {
    let mut watch = TapNoticeWatch::new(T0);
    for _ in 0..5 {
        assert_eq!(
            watch.observe(TapNoticePoll::NotServed),
            quiet(TAP_NOTICE_IDLE_POLL_INTERVAL_MS)
        );
    }
}

/// PTN8: the first served reading is the baseline when nothing was unlocked yet, or when the
/// newest unlock is older than this run of the service (a previous run may have reported it).
#[test]
fn test_ptn8_first_reading_is_a_baseline() {
    let mut watch = TapNoticeWatch::new(T0);
    assert_eq!(
        watch.observe(served(0, 0)),
        quiet(TAP_NOTICE_POLL_INTERVAL_MS)
    );
    let mut watch = TapNoticeWatch::new(T0);
    assert_eq!(
        watch.observe(served(4, T0 - 1)),
        quiet(TAP_NOTICE_POLL_INTERVAL_MS)
    );
    // The baseline is kept: the same reading again stays quiet, the next unlock is one notice.
    assert_eq!(
        watch.observe(served(4, T0 - 1)),
        quiet(TAP_NOTICE_POLL_INTERVAL_MS)
    );
    assert_eq!(watch.observe(served(5, T0 + 10)), notified(1, T0 + 10));
}

/// PTN8: a first served reading whose newest unlock happened after the service started was
/// never reported by this or an earlier run: one notice (the feature was just turned on, or the
/// daemon was not served before).
#[test]
fn test_ptn8_first_reading_after_start_is_notified_once() {
    for sequence in [1, 3] {
        let mut watch = TapNoticeWatch::new(T0);
        assert_eq!(watch.observe(TapNoticePoll::NotServed).notice, None);
        assert_eq!(watch.observe(served(sequence, T0)), notified(1, T0));
        assert_eq!(
            watch.observe(served(sequence, T0)),
            quiet(TAP_NOTICE_POLL_INTERVAL_MS),
            "never again for the same reading"
        );
    }
}

/// PTN8: each new accepted tap unlock is notified once; several between two polls are one
/// notice with their count; an unchanged reading is never notified again.
#[test]
fn test_ptn8_growth_is_notified_once() {
    let mut watch = TapNoticeWatch::new(T0);
    assert_eq!(watch.observe(served(0, 0)).notice, None);
    assert_eq!(
        watch.observe(served(1, T0 + 1_000)),
        notified(1, T0 + 1_000)
    );
    for _ in 0..10 {
        assert_eq!(
            watch.observe(served(1, T0 + 1_000)),
            quiet(TAP_NOTICE_POLL_INTERVAL_MS)
        );
    }
    assert_eq!(
        watch.observe(served(4, T0 + 9_000)),
        notified(3, T0 + 9_000)
    );
    assert_eq!(
        watch.observe(served(4, T0 + 9_000)),
        quiet(TAP_NOTICE_POLL_INTERVAL_MS)
    );
    // A pause of the daemon's service (not served) keeps the last reading.
    assert_eq!(
        watch.observe(TapNoticePoll::NotServed),
        quiet(TAP_NOTICE_IDLE_POLL_INTERVAL_MS)
    );
    assert_eq!(
        watch.observe(served(4, T0 + 9_000)),
        quiet(TAP_NOTICE_POLL_INTERVAL_MS)
    );
    assert_eq!(
        watch.observe(served(5, T0 + 20_000)),
        notified(1, T0 + 20_000)
    );
}

/// PTN8: the daemon restarted (its count starts again). A lower count, or the same count with
/// another time, means every unlock of the new count is new; a count of zero is quiet.
#[test]
fn test_ptn8_daemon_restart() {
    let mut watch = TapNoticeWatch::new(T0);
    assert_eq!(watch.observe(served(0, 0)).notice, None);
    assert_eq!(
        watch.observe(served(7, T0 + 1_000)),
        notified(7, T0 + 1_000)
    );
    // Restarted, nothing unlocked yet.
    assert_eq!(
        watch.observe(served(0, 0)),
        quiet(TAP_NOTICE_POLL_INTERVAL_MS)
    );
    assert_eq!(
        watch.observe(served(2, T0 + 50_000)),
        notified(2, T0 + 50_000)
    );
    // Restarted between two polls, and the new count is lower.
    assert_eq!(
        watch.observe(served(1, T0 + 90_000)),
        notified(1, T0 + 90_000)
    );
    // Restarted between two polls, and the new count happens to be equal.
    assert_eq!(
        watch.observe(served(1, T0 + 95_000)),
        notified(1, T0 + 95_000)
    );
    assert_eq!(
        watch.observe(served(1, T0 + 95_000)),
        quiet(TAP_NOTICE_POLL_INTERVAL_MS)
    );
}

/// PTN8: the counts are bounded: a jump beyond `u32` saturates, and the PC clock stepping back
/// never repeats or drops a notice.
#[test]
fn test_ptn8_bounds_and_clock_steps() {
    let mut watch = TapNoticeWatch::new(T0);
    assert_eq!(watch.observe(served(0, 0)).notice, None);
    assert_eq!(
        watch.observe(served(u64::MAX, T0 + 5)),
        notified(u32::MAX, T0 + 5)
    );
    let mut watch = TapNoticeWatch::new(T0);
    assert_eq!(watch.observe(served(1, T0 + 500)), notified(1, T0 + 500));
    // The clock stepped back before the next unlock: still one notice, with the new time.
    assert_eq!(
        watch.observe(served(2, T0 - 9_000)),
        notified(1, T0 - 9_000)
    );
    assert_eq!(
        watch.observe(served(2, T0 - 9_000)),
        quiet(TAP_NOTICE_POLL_INTERVAL_MS)
    );
}

/// PTN8: merging two pending tap notices adds the counts (saturating) and keeps the time and
/// the phone of the newer one; an empty side changes nothing.
#[test]
fn test_ptn8_tap_notice_merge() {
    assert!(TapUnlockNotice::default().is_empty());
    assert!(!tap(1, T0).is_empty());
    assert_eq!(
        TapUnlockNotice::merge(&tap(1, T0), &tap(2, T0 + 9)),
        tap(3, T0 + 9)
    );
    assert_eq!(
        TapUnlockNotice::merge(&tap(u32::MAX, T0), &tap(1, T0 + 1)),
        tap(u32::MAX, T0 + 1)
    );
    assert_eq!(
        TapUnlockNotice::merge(&tap(2, T0), &TapUnlockNotice::default()),
        tap(2, T0)
    );
    assert_eq!(
        TapUnlockNotice::merge(&TapUnlockNotice::default(), &tap(2, T0)),
        tap(2, T0)
    );
    let other_phone = TapUnlockNotice {
        unlocks: 1,
        last_unix_ms: T0 + 5,
        phone: 7,
    };
    assert_eq!(
        TapUnlockNotice::merge(&tap(1, T0), &other_phone),
        TapUnlockNotice {
            unlocks: 2,
            last_unix_ms: T0 + 5,
            phone: 7,
        }
    );
}

// ---------------------------------------------------------------------------------------
// PTN9 — the payload
// ---------------------------------------------------------------------------------------

fn activity(added: u32, removed: u32, unlocks: u32, rings: u32) -> ActivityNotice {
    ActivityNotice {
        passkeys_added: added,
        passkeys_removed: removed,
        funnel_unlocks: unlocks,
        funnel_rings: rings,
    }
}

fn alarm(alarms: u32, silent: u32) -> AlarmNotice {
    AlarmNotice { alarms, silent }
}

fn payload(
    notice: &ActivityNotice,
    alarm: &AlarmNotice,
    tap: &TapUnlockNotice,
    previews: PushPreviews,
) -> Value {
    let bytes = tap_activity_payload(notice, alarm, tap, previews, RP).unwrap();
    assert!(bytes.len() <= MAX_PUSH_PLAINTEXT_BYTES);
    serde_json::from_slice(&bytes).unwrap()
}

fn stamp() -> PushStamp {
    PushStamp {
        seq: 41,
        receipt: "AAAAAAAAAAAAAAAAAAAAAA".to_string(),
    }
}

/// PTN9: the fixed sentences of one and of several tap unlocks: the phone fingerprint as eight
/// hex digits and the UTC minute of the newest one.
#[test]
fn test_ptn9_tap_sentences_detailed() {
    assert_eq!(utc_minute_label(T0), T0_LABEL);
    let one = payload(
        &ActivityNotice::default(),
        &AlarmNotice::default(),
        &tap(1, T0),
        PushPreviews::Detailed,
    );
    assert_eq!(one["notification"]["title"], "Activity on your PC");
    assert_eq!(
        one["notification"]["body"],
        format!("PC unlocked by a tap on the paired phone {PHONE_HEX} at {T0_LABEL}")
    );
    let several = payload(
        &ActivityNotice::default(),
        &AlarmNotice::default(),
        &tap(3, T0 + 59_999),
        PushPreviews::Detailed,
    );
    assert_eq!(
        several["notification"]["body"],
        format!("3 tap unlocks from the paired phone {PHONE_HEX}, the last at {T0_LABEL}")
    );
    // A small fingerprint keeps its leading zeros.
    let small = payload(
        &ActivityNotice::default(),
        &AlarmNotice::default(),
        &TapUnlockNotice {
            unlocks: 1,
            last_unix_ms: T0,
            phone: 0x1f,
        },
        PushPreviews::Detailed,
    );
    assert_eq!(
        small["notification"]["body"],
        format!("PC unlocked by a tap on the paired phone 0000001f at {T0_LABEL}")
    );
    assert_eq!(small["soos"]["tap_phone"], "0000001f");
}

/// PTN9: the tap sentence comes after the intruder alarm sentences and before the other
/// activity sentences; the notification keeps the activity tag and carries no event time.
#[test]
fn test_ptn9_sentence_order_and_notification_shape() {
    let v = payload(
        &activity(1, 1, 1, 1),
        &alarm(1, 0),
        &tap(1, T0),
        PushPreviews::Detailed,
    );
    assert_eq!(
        v["notification"]["body"],
        format!(
            "Intruder alarm: the PC rang after wrong passwords on its lock screen; \
             PC unlocked by a tap on the paired phone {PHONE_HEX} at {T0_LABEL}; \
             PC unlocked over the Internet; PC rung over the Internet; \
             A passkey was added; A passkey was removed"
        )
    );
    assert_eq!(v["web_push"], 8030);
    assert_eq!(v["mutable"], true);
    assert_eq!(v["notification"]["tag"], "soos-activity");
    assert_eq!(v["notification"]["lang"], "en");
    assert_eq!(v["notification"]["navigate"], format!("https://{RP}/"));
    assert!(
        v["notification"].get("timestamp").is_none(),
        "no event time"
    );
    assert!(
        v["notification"].get("data").is_none(),
        "unstamped: no data"
    );
    assert_eq!(v["soos"]["kind"], "activity");
    assert_eq!(v["soos"]["v"], 1);
}

/// PTN9: the `soos` object gains exactly three fields, and only them: the count, the time of
/// the newest tap unlock and the eight hex digits of the phone fingerprint.
#[test]
fn test_ptn9_soos_object_fields() {
    let v = payload(
        &activity(0, 0, 2, 0),
        &AlarmNotice::default(),
        &tap(2, T0 + 1),
        PushPreviews::Detailed,
    );
    let soos = v["soos"].as_object().unwrap();
    let mut keys: Vec<&str> = soos.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec![
            "funnel_rings",
            "funnel_unlocks",
            "kind",
            "passkeys_added",
            "passkeys_removed",
            "tap_last_unix_ms",
            "tap_phone",
            "tap_unlocks",
            "v"
        ]
    );
    assert_eq!(soos["tap_unlocks"], 2);
    assert_eq!(soos["tap_last_unix_ms"], T0 + 1);
    assert_eq!(soos["tap_phone"], PHONE_HEX);
    assert_eq!(soos["funnel_unlocks"], 2);
    // Nothing that could hold a secret of the tap exchange.
    let text = v.to_string().to_lowercase();
    for forbidden in [
        "nonce",
        "signature",
        "public_key",
        "challenge",
        "rssi",
        "address",
        "session",
        "pc_id",
    ] {
        assert!(!text.contains(forbidden), "{forbidden}: {text}");
    }
}

/// PTN9: generic previews keep the neutral text; the fields stay in the encrypted object.
#[test]
fn test_ptn9_generic_previews_name_nothing() {
    let v = payload(
        &ActivityNotice::default(),
        &AlarmNotice::default(),
        &tap(1, T0),
        PushPreviews::Generic,
    );
    assert_eq!(v["notification"]["title"], "Update from your PC");
    assert_eq!(v["notification"]["body"], "Open soos for details");
    assert_eq!(v["soos"]["tap_unlocks"], 1);
    let shown = format!(
        "{} {}",
        v["notification"]["title"], v["notification"]["body"]
    )
    .to_lowercase();
    for hidden in ["tap", "unlock", "phone", PHONE_HEX] {
        assert!(!shown.contains(hidden), "{hidden}: {shown}");
    }
}

/// PTN9: with an empty tap part the bytes are exactly the bytes of the activity notice of
/// before, unstamped and stamped, in both preview modes.
#[test]
fn test_ptn9_empty_tap_part_keeps_the_exact_bytes() {
    let empty = TapUnlockNotice::default();
    // A time and a phone without a count are still empty.
    let countless = TapUnlockNotice {
        unlocks: 0,
        last_unix_ms: T0,
        phone: PHONE,
    };
    for previews in [PushPreviews::Detailed, PushPreviews::Generic] {
        for (notice, alarms) in [
            (ActivityNotice::default(), AlarmNotice::default()),
            (activity(1, 0, 0, 0), AlarmNotice::default()),
            (activity(2, 1, 3, 4), alarm(1, 2)),
        ] {
            for none in [empty, countless] {
                assert_eq!(
                    tap_activity_payload(&notice, &alarms, &none, previews, RP).unwrap(),
                    activity_payload_with(&notice, &alarms, previews, RP).unwrap()
                );
                assert_eq!(
                    tap_activity_payload_stamped(&notice, &alarms, &none, previews, RP, &stamp())
                        .unwrap(),
                    activity_payload_stamped(&notice, &alarms, previews, RP, &stamp()).unwrap()
                );
            }
        }
    }
}

/// PTN9: a stamped tap notice carries the sequence number and the receipt tag in
/// `notification.data`, and still no event time.
#[test]
fn test_ptn9_stamped_payload() {
    let bytes = tap_activity_payload_stamped(
        &ActivityNotice::default(),
        &AlarmNotice::default(),
        &tap(1, T0),
        PushPreviews::Detailed,
        RP,
        &stamp(),
    )
    .unwrap();
    assert!(bytes.len() <= MAX_PUSH_PLAINTEXT_BYTES);
    let v: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(v["notification"]["data"]["s"], 41);
    assert_eq!(v["notification"]["data"]["r"], "AAAAAAAAAAAAAAAAAAAAAA");
    assert!(v["notification"]["data"].get("t").is_none());
    assert_eq!(v["soos"]["tap_unlocks"], 1);
}

fn host_of(len: usize) -> String {
    let host = format!("{}.ts.net", "a".repeat(len - ".ts.net".len()));
    assert_eq!(host.len(), len);
    host
}

/// PTN9: the size limit, as documented. The tap part adds at most 182 bytes. For a host name of
/// at most 131 bytes the payload always fits, even with every count saturated. For the longest
/// valid host name (253 bytes) it fits while every count of the merged notice is below 100.
/// Beyond that a tap unlock never costs the other parts: the notice is built without the tap
/// sentence (the fields stay), and without the tap part when even that does not fit, so it is
/// exactly as deliverable as it was before. The body is never larger than the bound.
#[test]
fn test_ptn9_size_limit() {
    let big_stamp = PushStamp {
        seq: soos_remote::MAX_PUSH_SEQUENCE,
        receipt: "zzzzzzzzzzzzzzzzzzzzzz".to_string(),
    };
    let build = |count: u32, last_unix_ms: u64, host: &str, with_tap: bool| {
        let tap = if with_tap {
            TapUnlockNotice {
                unlocks: count,
                last_unix_ms,
                phone: u32::MAX,
            }
        } else {
            TapUnlockNotice::default()
        };
        tap_activity_payload_stamped(
            &activity(count, count, count, count),
            &alarm(count, count),
            &tap,
            PushPreviews::Detailed,
            host,
            &big_stamp,
        )
    };

    // What the tap part costs, at its largest.
    let without = build(u32::MAX, u64::MAX, RP, false).unwrap().len();
    let with = build(u32::MAX, u64::MAX, RP, true).unwrap().len();
    assert!(with <= MAX_PUSH_PLAINTEXT_BYTES, "{with}");
    assert!(
        with - without <= 182,
        "the tap part adds {}",
        with - without
    );

    // Every count below 100: every valid host fits (one, two and several of each event).
    assert_eq!(MAX_HOST_LEN, 253);
    let longest = host_of(MAX_HOST_LEN);
    for count in [1, 2, 30, 99] {
        let merged = build(count, 4_102_444_800_000, &longest, true).unwrap();
        assert!(
            merged.len() <= MAX_PUSH_PLAINTEXT_BYTES,
            "{count}: {}",
            merged.len()
        );
    }
    let realistic = build(99, 4_102_444_800_000, &longest, true).unwrap();
    assert!(
        realistic.len() <= MAX_PUSH_PLAINTEXT_BYTES,
        "{}",
        realistic.len()
    );

    // Saturated counts: complete up to a 131-byte host.
    let saturated = build(u32::MAX, u64::MAX, &host_of(131), true).unwrap();
    assert!(
        saturated.len() <= MAX_PUSH_PLAINTEXT_BYTES,
        "{}",
        saturated.len()
    );
    let complete: Value = serde_json::from_slice(&saturated).unwrap();
    assert!(complete["notification"]["body"]
        .as_str()
        .unwrap()
        .contains("tap unlocks from the paired phone ffffffff"));

    // Too large with the tap sentence, the longest host: the sentence is left out, the three
    // fields stay, every other sentence is intact.
    let fields_only = build(999, 4_102_444_800_000, &longest, true).unwrap();
    assert!(fields_only.len() <= MAX_PUSH_PLAINTEXT_BYTES);
    let v: Value = serde_json::from_slice(&fields_only).unwrap();
    let body = v["notification"]["body"].as_str().unwrap();
    assert!(!body.contains("tap"), "{body}");
    assert!(body.starts_with("999 intruder alarms on the PC"), "{body}");
    assert!(body.ends_with("999 passkeys were removed"), "{body}");
    assert_eq!(v["soos"]["tap_unlocks"], 999);
    assert_eq!(v["soos"]["tap_phone"], "ffffffff");
    assert_eq!(v["soos"]["passkeys_added"], 999);

    // Too large even with the fields alone: the notice of before, byte for byte. A tap unlock
    // never makes a deliverable activity notice undeliverable.
    let plain = build(u32::MAX, u64::MAX, &longest, false).unwrap();
    assert!(plain.len() <= MAX_PUSH_PLAINTEXT_BYTES);
    assert_eq!(build(u32::MAX, u64::MAX, &longest, true).unwrap(), plain);

    // What does not fit without a tap part is still refused, never truncated.
    let too_long = format!("{}.ts.net", "a".repeat(400));
    for with_tap in [false, true] {
        assert_eq!(
            build(u32::MAX, u64::MAX, &too_long, with_tap),
            Err(soos_remote::webpush::WebPushError::PlaintextTooLarge)
        );
    }
}

// ---------------------------------------------------------------------------------------
// PTN10 — the daemon client
// ---------------------------------------------------------------------------------------

fn mono_now_ns() -> u64 {
    let ts = nix::time::clock_gettime(nix::time::ClockId::CLOCK_MONOTONIC).unwrap();
    u64::try_from(ts.tv_sec()).unwrap() * 1_000_000_000 + u64::try_from(ts.tv_nsec()).unwrap()
}

/// What the fake daemon answers.
#[derive(Clone, Copy)]
enum Answer {
    Notice { sequence: u64, last_unix_ms: u64 },
    NoticeForeignId,
    NoticeOtherVersion,
    Refusal(Verdict, ReasonClass),
    StaleRefusal,
    RefusalForeignId,
    Garbage,
    Silent,
}

struct Fake {
    path: PathBuf,
    requests: Arc<Mutex<Vec<Request>>>,
    /// Connections the client closed after it was answered (the fake saw the end of stream).
    closed: Arc<AtomicUsize>,
    _dir: tempfile::TempDir,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn refusal(id: [u8; 32], verdict: Verdict, reason: ReasonClass, issued: u64) -> Vec<u8> {
    encode(&Response {
        version: CURRENT_VERSION,
        request_id: id,
        verdict,
        reason_class: reason,
        issued_monotonic_ns: issued,
        expires_monotonic_ns: issued + 2_000_000_000,
    })
    .unwrap()
}

fn fake(answer: Answer) -> Fake {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);
    let closed = Arc::new(AtomicUsize::new(0));
    let closed_by_client = Arc::clone(&closed);
    let task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let seen = Arc::clone(&seen);
            let closed_by_client = Arc::clone(&closed_by_client);
            tokio::spawn(async move {
                let mut len = [0u8; 4];
                stream.read_exact(&mut len).await.unwrap();
                let mut payload = vec![0u8; usize::try_from(u32::from_be_bytes(len)).unwrap()];
                stream.read_exact(&mut payload).await.unwrap();
                let (message, _) = decode_client_message(&payload).expect("decodable request");
                let ClientMessage::Request(req) = message else {
                    panic!("the notice client must send a Request");
                };
                seen.lock().unwrap().push(req.clone());
                let now = mono_now_ns();
                let mut foreign = req.request_id;
                foreign[0] ^= 0xFF;
                let notice = |request_id, version, sequence, last_unix_ms| {
                    encode(&TapUnlockNoticeResponse {
                        version,
                        request_id,
                        sequence,
                        last_unix_ms,
                        phone: PHONE,
                    })
                    .unwrap()
                };
                let bytes = match answer {
                    Answer::Notice {
                        sequence,
                        last_unix_ms,
                    } => notice(req.request_id, CURRENT_VERSION, sequence, last_unix_ms),
                    Answer::NoticeForeignId => notice(foreign, CURRENT_VERSION, 1, T0),
                    Answer::NoticeOtherVersion => {
                        notice(req.request_id, CURRENT_VERSION.wrapping_add(1), 1, T0)
                    }
                    Answer::Refusal(verdict, reason) => {
                        refusal(req.request_id, verdict, reason, now)
                    }
                    Answer::StaleRefusal => refusal(
                        req.request_id,
                        Verdict::Deny,
                        ReasonClass::PolicyRefused,
                        now.saturating_sub(3_000_000_000),
                    ),
                    Answer::RefusalForeignId => {
                        refusal(foreign, Verdict::Deny, ReasonClass::PolicyRefused, now)
                    }
                    Answer::Garbage => vec![0, 0, 0, 3, 1, 2, 3],
                    Answer::Silent => Vec::new(),
                };
                if !bytes.is_empty() {
                    stream.write_all(&bytes).await.unwrap();
                    stream.flush().await.unwrap();
                }
                if matches!(answer, Answer::Silent) {
                    // Keep the connection open: the client must give up on its own bound.
                    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                    return;
                }
                // The client sends nothing more and closes: the next read is the end of stream.
                let mut rest = [0u8; 1];
                let end =
                    tokio::time::timeout(std::time::Duration::from_secs(5), stream.read(&mut rest))
                        .await;
                if matches!(end, Ok(Ok(0))) {
                    closed_by_client.fetch_add(1, Ordering::SeqCst);
                }
            });
        }
    });
    Fake {
        path,
        requests,
        closed,
        _dir: dir,
        task,
    }
}

/// A client that accepts the fake (which runs as the test's own uid) as the daemon.
fn client(fake: &Fake) -> DaemonTapNoticeClient {
    DaemonTapNoticeClient::new(fake.path.clone(), own_uid()).with_expected_daemon_uid(own_uid())
}

/// PTN10: a current answer bound to the request is the served reading; the client sent exactly
/// one `TapUnlockNotice` request for its own uid with the companion's service name.
#[tokio::test]
async fn test_ptn10_served_reading() {
    let daemon = fake(Answer::Notice {
        sequence: 3,
        last_unix_ms: T0 + 2,
    });
    assert_eq!(client(&daemon).poll().await, Ok(served(3, T0 + 2)));
    let requests = daemon.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 1, "one request");
    assert_eq!(requests[0].kind, RequestKind::TapUnlockNotice);
    assert_eq!(requests[0].uid_hint, own_uid());
    assert_eq!(requests[0].service, CAMERA_DAEMON_SERVICE);
    assert_eq!(requests[0].version, CURRENT_VERSION);
    assert_ne!(requests[0].request_id, [0u8; 32], "a random request id");

    let neutral = fake(Answer::Notice {
        sequence: 0,
        last_unix_ms: 0,
    });
    assert_eq!(
        client(&neutral).poll().await,
        Ok(TapNoticePoll::Served(TapNoticeReading {
            sequence: 0,
            last_unix_ms: 0,
            phone: PHONE,
        }))
    );
}

/// PTN10: one connection per poll, closed as soon as the answer is read (the daemon admits two
/// connections per account at once, so a poll must never hold one), after a record and after a
/// refusal alike, and nothing is written after the request.
#[tokio::test]
async fn test_ptn10_connection_is_closed_after_the_answer() {
    for answer in [
        Answer::Notice {
            sequence: 1,
            last_unix_ms: T0,
        },
        Answer::Refusal(Verdict::Deny, ReasonClass::PolicyRefused),
    ] {
        let daemon = fake(answer);
        let client = client(&daemon);
        for polls in 1..=3 {
            assert!(client.poll().await.is_ok());
            for _ in 0..200 {
                if daemon.closed.load(Ordering::SeqCst) == polls {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            assert_eq!(
                daemon.closed.load(Ordering::SeqCst),
                polls,
                "the connection of poll {polls} was closed without another byte"
            );
        }
        assert_eq!(daemon.requests.lock().unwrap().len(), 3, "one request each");
    }
}

/// PTN10: two polls use two fresh request ids.
#[tokio::test]
async fn test_ptn10_fresh_request_id_per_poll() {
    let daemon = fake(Answer::Notice {
        sequence: 1,
        last_unix_ms: T0,
    });
    let client = client(&daemon);
    assert!(client.poll().await.is_ok());
    assert!(client.poll().await.is_ok());
    let requests = daemon.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert_ne!(requests[0].request_id, requests[1].request_id);
}

/// PTN10: a fresh refusal bound to the request means "not served" (tap unlock off, or the
/// quota), whatever its verdict; it is never a reading.
#[tokio::test]
async fn test_ptn10_bound_refusal_is_not_served() {
    for (verdict, reason) in [
        (Verdict::Deny, ReasonClass::PolicyRefused),
        (Verdict::ProtocolError, ReasonClass::RateLimited),
        (Verdict::Unavailable, ReasonClass::InternalError),
        (Verdict::ProtocolError, ReasonClass::UidMismatch),
        (Verdict::Allow, ReasonClass::PolicyRefused),
    ] {
        let daemon = fake(Answer::Refusal(verdict, reason));
        assert_eq!(
            client(&daemon).poll().await,
            Ok(TapNoticePoll::NotServed),
            "{verdict:?}/{reason:?}"
        );
    }
}

/// PTN10: an answer that is not bound to the request, not current, stale or malformed is a
/// protocol error, never a reading.
#[tokio::test]
async fn test_ptn10_unbound_or_malformed_answers_are_errors() {
    for answer in [
        Answer::NoticeForeignId,
        Answer::NoticeOtherVersion,
        Answer::StaleRefusal,
        Answer::RefusalForeignId,
        Answer::Garbage,
    ] {
        let daemon = fake(answer);
        assert_eq!(client(&daemon).poll().await, Err(TapNoticeError::Protocol));
    }
}

/// PTN10: a silent daemon costs at most the I/O bound; a missing socket fails at once.
#[tokio::test]
async fn test_ptn10_silent_or_missing_daemon_is_bounded() {
    let daemon = fake(Answer::Silent);
    let started = std::time::Instant::now();
    assert_eq!(client(&daemon).poll().await, Err(TapNoticeError::Io));
    let bound = TAP_NOTICE_CONNECT_TIMEOUT_MS + TAP_NOTICE_IO_TIMEOUT_MS;
    assert!(
        started.elapsed() < std::time::Duration::from_millis(bound + 2_000),
        "{:?}",
        started.elapsed()
    );
    let dir = tempfile::tempdir().unwrap();
    let absent = DaemonTapNoticeClient::new(dir.path().join("absent.sock"), own_uid());
    assert_eq!(absent.poll().await, Err(TapNoticeError::Io));
}

/// PTN10: the production client expects a root daemon: a peer of another uid is refused before
/// any byte is written.
#[tokio::test]
async fn test_ptn10_non_root_daemon_peer_is_refused() {
    if own_uid() == 0 {
        return;
    }
    let daemon = fake(Answer::Notice {
        sequence: 1,
        last_unix_ms: T0,
    });
    let production = DaemonTapNoticeClient::new(daemon.path.clone(), own_uid());
    assert_eq!(production.poll().await, Err(TapNoticeError::Io));
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(
        daemon.requests.lock().unwrap().is_empty(),
        "nothing was sent to a non-root peer"
    );
}

// ---------------------------------------------------------------------------------------
// PTN11 — the service
// ---------------------------------------------------------------------------------------

/// A scripted daemon: answers from a queue, then the default; records the virtual time of
/// every poll.
struct Scripted {
    started: Instant,
    calls_at_ms: Mutex<Vec<u64>>,
    queue: Mutex<VecDeque<Result<TapNoticePoll, TapNoticeError>>>,
    default: Mutex<Result<TapNoticePoll, TapNoticeError>>,
}

impl Scripted {
    fn answering(default: Result<TapNoticePoll, TapNoticeError>) -> Arc<Self> {
        Arc::new(Self {
            started: Instant::now(),
            calls_at_ms: Mutex::new(Vec::new()),
            queue: Mutex::new(VecDeque::new()),
            default: Mutex::new(default),
        })
    }

    fn set(&self, answer: Result<TapNoticePoll, TapNoticeError>) {
        *self.default.lock().unwrap() = answer;
    }

    fn calls(&self) -> Vec<u64> {
        self.calls_at_ms.lock().unwrap().clone()
    }
}

impl TapNoticeSource for Scripted {
    fn poll(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<TapNoticePoll, TapNoticeError>> + Send + '_>> {
        self.calls_at_ms
            .lock()
            .unwrap()
            .push(self.started.elapsed().as_millis() as u64);
        let answer = self
            .queue
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(*self.default.lock().unwrap());
        Box::pin(async move { answer })
    }
}

/// A harness with unlock off, Web Push wired to `transport` when given (detailed previews) and
/// the tap notice source wired when given.
async fn start(transport: Option<&FakeTransport>, source: Option<Arc<Scripted>>) -> Harness {
    let frozen = FrozenClock::hold();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let path = root.join("remote.sock");
    let store_path = root.join(CREDENTIALS_FILE_NAME);
    let owner = Authenticator::owner();
    write_store(&store_path, &[StoredPasskey::of(&owner)]);
    let config = RemoteConfig {
        allowed_logins: vec![TailscaleLogin::parse(LOGIN).unwrap()],
        socket_path: path.clone(),
        poll_interval_ms: DEFAULT_POLL_INTERVAL_MS,
        allowed_hosts: Vec::new(),
        allow_unlock: false,
        auth: AuthConfig {
            rp_id: Some(HOST.to_string()),
            allow_funnel: false,
            credentials_path: Some(store_path.clone()),
        },
        alerts: soos_remote::config::AlertsConfig::default(),
        push: PushConfig {
            enabled: transport.is_some(),
            vapid_subject: None,
            socket_path: None,
            previews: PushPreviews::Detailed,
        },
        camera: soos_remote::config::CameraConfig::default(),
        battery: soos_remote::config::BatteryConfig::default(),
        ring: soos_remote::config::RingConfig::default(),
        intruder: soos_remote::config::IntruderConfig::default(),
        offline: soos_remote::config::OfflineConfig::default(),
    };
    let logind = MockSource::unlocked();
    let clock = TestClock::new();
    let clock_fn = Arc::clone(&clock);
    let mut state = ServerState::new(config, UID, logind.clone())
        .with_unix_clock(Arc::new(move || clock_fn.now_ms()))
        .with_credentials_path(store_path.clone())
        .with_file_owner_uid(own_uid());
    if let Some(transport) = transport {
        let settings = PushSettings {
            store_path: root.join(PUSH_STORE_FILE_NAME),
            subject: SUBJECT.to_string(),
            previews: PushPreviews::Detailed,
            rp_id: HOST.to_string(),
        };
        transport.bind_store(&settings.store_path);
        state = state.with_push(settings, transport.transport());
    }
    if let Some(source) = source {
        state = state.with_tap_notice(source);
    }
    let listener = UnixListener::bind(&path).unwrap();
    let (tx, rx) = oneshot::channel::<()>();
    let server = tokio::spawn(serve(listener, Arc::new(state), async move {
        let _ = rx.await;
    }));
    settle().await;
    let h = Harness {
        dir: root,
        _dir: dir,
        path,
        store_path,
        owner,
        source: logind,
        clock,
        shutdown: Some(tx),
        server: Some(server),
        _frozen: frozen,
        secrets: Mutex::new(Vec::new()),
        tailnet_cookie: Mutex::new(None),
    };
    h.sign_in_tailnet().await;
    h
}

async fn subscribe_one(h: &Harness, ua: &UaFixture) {
    let view = h.get("/api/push").await;
    assert_eq!(view.json()["state"], "active", "push active");
    let r = h
        .send(
            &Via::Tailnet,
            "POST",
            "/api/push/subscribe",
            &[("X-Soos-Action", "push-subscribe"), ("Origin", ORIGIN)],
            Some(&subscribe_body(&apple_endpoint(1), ua)),
        )
        .await;
    assert_eq!(
        (r.status, r.result_or_body()),
        (200, "subscribed".to_string())
    );
}

fn activity_payloads(t: &FakeTransport, ua: &UaFixture) -> Vec<Value> {
    t.calls_with_topic(PUSH_ACTIVITY_TOPIC)
        .iter()
        .map(|call| decrypt_json(&call.request.body, ua))
        .collect()
}

/// PTN11: an accepted tap unlock read from the daemon sends one activity notice to the
/// subscribed device; the unchanged reading of the following polls sends nothing more; later
/// unlocks are merged into one notice after the activity interval.
#[tokio::test(start_paused = true)]
async fn test_ptn11_tap_unlock_pushes_an_activity_notice() {
    let t = FakeTransport::new();
    let source = Scripted::answering(Ok(served(0, 0)));
    let h = start(Some(&t), Some(source.clone())).await;
    let ua = UaFixture::new(3);
    subscribe_one(&h, &ua).await;
    h.step_ms(500, 2 * TAP_NOTICE_POLL_INTERVAL_MS + 1_000)
        .await;
    assert!(source.calls().len() >= 3, "{:?}", source.calls());
    assert!(activity_payloads(&t, &ua).is_empty(), "baseline: none");

    let at = h.clock.now_ms();
    source.set(Ok(served(1, at)));
    h.step_ms(500, TAP_NOTICE_POLL_INTERVAL_MS + 1_000).await;
    let notices = activity_payloads(&t, &ua);
    assert_eq!(notices.len(), 1);
    assert_eq!(
        notices[0]["notification"]["body"],
        format!(
            "PC unlocked by a tap on the paired phone {PHONE_HEX} at {}",
            utc_minute_label(at)
        )
    );
    assert_eq!(notices[0]["notification"]["title"], "Activity on your PC");
    assert_eq!(notices[0]["soos"]["kind"], "activity");
    assert_eq!(notices[0]["soos"]["tap_unlocks"], 1);
    assert_eq!(notices[0]["soos"]["tap_last_unix_ms"], at);
    assert_eq!(notices[0]["soos"]["tap_phone"], PHONE_HEX);
    assert_eq!(notices[0]["soos"]["funnel_unlocks"], 0);

    // The daemon keeps answering the same record: no notice per poll.
    h.step_ms(1_000, 6 * TAP_NOTICE_POLL_INTERVAL_MS).await;
    assert_eq!(activity_payloads(&t, &ua).len(), 1, "once per unlock");

    // Two more unlocks inside the activity interval: one merged notice once it has passed.
    let later = h.clock.now_ms();
    source.set(Ok(served(2, later)));
    h.step_ms(500, TAP_NOTICE_POLL_INTERVAL_MS + 1_000).await;
    source.set(Ok(served(3, later + 4_000)));
    h.step_ms(500, TAP_NOTICE_POLL_INTERVAL_MS + 1_000).await;
    assert_eq!(activity_payloads(&t, &ua).len(), 1, "spaced");
    h.step_ms(1_000, ACTIVITY_PUSH_MIN_INTERVAL_MS).await;
    let notices = activity_payloads(&t, &ua);
    assert_eq!(notices.len(), 2, "merged");
    assert_eq!(notices[1]["soos"]["tap_unlocks"], 2);
    assert_eq!(notices[1]["soos"]["tap_last_unix_ms"], later + 4_000);
    assert_eq!(
        notices[1]["notification"]["body"],
        format!(
            "2 tap unlocks from the paired phone {PHONE_HEX}, the last at {}",
            utc_minute_label(later + 4_000)
        )
    );
}

/// PTN11: the tap part travels with the other parts of a pending activity notice and none
/// erases the other, whichever is queued first: a passkey planted in the store and a tap unlock
/// inside one activity interval give one notice with both.
#[tokio::test(start_paused = true)]
async fn test_ptn11_tap_part_merges_with_the_other_parts() {
    let t = FakeTransport::new();
    let source = Scripted::answering(Ok(served(0, 0)));
    let h = start(Some(&t), Some(source.clone())).await;
    let ua = UaFixture::new(3);
    subscribe_one(&h, &ua).await;
    h.step_ms(500, 1_000).await;

    // A first tap unlock is sent at once and opens the activity interval.
    source.set(Ok(served(1, h.clock.now_ms())));
    h.step_ms(500, TAP_NOTICE_POLL_INTERVAL_MS + 1_000).await;
    assert_eq!(activity_payloads(&t, &ua).len(), 1);

    // Inside the interval: a passkey change first (reported by the next request that reads the
    // store), then a tap unlock.
    let planted = Authenticator::device(0x63, b"planted-by-a-script");
    write_store(
        &h.store_path,
        &[StoredPasskey::of(&h.owner), StoredPasskey::of(&planted)],
    );
    assert_eq!(h.get("/api/passkeys").await.status, 200);
    let second = h.clock.now_ms();
    source.set(Ok(served(2, second)));
    h.step_ms(500, TAP_NOTICE_POLL_INTERVAL_MS + 1_000).await;
    assert_eq!(activity_payloads(&t, &ua).len(), 1, "inside the interval");
    h.step_ms(1_000, ACTIVITY_PUSH_MIN_INTERVAL_MS).await;
    let notices = activity_payloads(&t, &ua);
    assert_eq!(notices.len(), 2, "one merged notice");
    assert_eq!(notices[1]["soos"]["passkeys_added"], 1);
    assert_eq!(notices[1]["soos"]["tap_unlocks"], 1);
    assert_eq!(notices[1]["soos"]["tap_last_unix_ms"], second);
    assert_eq!(
        notices[1]["notification"]["body"],
        format!(
            "PC unlocked by a tap on the paired phone {PHONE_HEX} at {}; A passkey was added",
            utc_minute_label(second)
        )
    );

    // The other order inside the next interval: a tap unlock first, then a passkey removed.
    let third = h.clock.now_ms();
    source.set(Ok(served(3, third)));
    h.step_ms(500, TAP_NOTICE_POLL_INTERVAL_MS + 1_000).await;
    write_store(&h.store_path, &[StoredPasskey::of(&h.owner)]);
    assert_eq!(h.get("/api/passkeys").await.status, 200);
    assert_eq!(activity_payloads(&t, &ua).len(), 2, "inside the interval");
    h.step_ms(1_000, ACTIVITY_PUSH_MIN_INTERVAL_MS).await;
    let notices = activity_payloads(&t, &ua);
    assert_eq!(notices.len(), 3, "one merged notice");
    assert_eq!(notices[2]["soos"]["passkeys_removed"], 1);
    assert_eq!(notices[2]["soos"]["passkeys_added"], 0);
    assert_eq!(notices[2]["soos"]["tap_unlocks"], 1);
    assert_eq!(
        notices[2]["notification"]["body"],
        format!(
            "PC unlocked by a tap on the paired phone {PHONE_HEX} at {}; A passkey was removed",
            utc_minute_label(third)
        )
    );
}

/// PTN11: the cadence: every 5 s while the daemon serves the kind, every 60 s while it does not
/// (tap unlock off, an older daemon, no daemon), and nothing is pushed then. The service keeps
/// answering whatever the daemon does.
#[tokio::test(start_paused = true)]
async fn test_ptn11_poll_cadence_follows_the_daemon() {
    let t = FakeTransport::new();
    let source = Scripted::answering(Ok(TapNoticePoll::NotServed));
    let h = start(Some(&t), Some(source.clone())).await;
    let ua = UaFixture::new(3);
    subscribe_one(&h, &ua).await;
    h.step_ms(1_000, 3 * TAP_NOTICE_IDLE_POLL_INTERVAL_MS + 2_000)
        .await;
    let idle = source.calls();
    assert!((3..=5).contains(&idle.len()), "{idle:?}");
    for pair in idle.windows(2) {
        assert!(
            pair[1] - pair[0] >= TAP_NOTICE_IDLE_POLL_INTERVAL_MS,
            "{idle:?}"
        );
    }

    source.set(Err(TapNoticeError::Io));
    h.step_ms(1_000, 2 * TAP_NOTICE_IDLE_POLL_INTERVAL_MS).await;
    let failing = source.calls();
    for pair in failing.windows(2) {
        assert!(
            pair[1] - pair[0] >= TAP_NOTICE_IDLE_POLL_INTERVAL_MS,
            "an error keeps the idle cadence: {failing:?}"
        );
    }
    assert_eq!(h.get("/api/status").await.status, 200, "still serving");

    source.set(Ok(served(0, 0)));
    h.step_ms(1_000, TAP_NOTICE_IDLE_POLL_INTERVAL_MS + 1_000)
        .await;
    let before = source.calls().len();
    h.step_ms(500, 6 * TAP_NOTICE_POLL_INTERVAL_MS).await;
    let served_calls = source.calls();
    let fast = &served_calls[before - 1..];
    assert!(fast.len() >= 6, "{fast:?}");
    for pair in fast.windows(2) {
        let gap = pair[1] - pair[0];
        assert!(
            (TAP_NOTICE_POLL_INTERVAL_MS..TAP_NOTICE_POLL_INTERVAL_MS + 1_000).contains(&gap),
            "{fast:?}"
        );
    }
    assert!(activity_payloads(&t, &ua).is_empty(), "nothing to tell");
}

/// PTN11: once the daemon served the record, polls without an answer are retried at the 5 s
/// cadence, twelve times at most, then at the 60 s cadence; the unlock made meanwhile is
/// notified once when the daemon answers again.
#[tokio::test(start_paused = true)]
async fn test_ptn11_errors_after_serving_retry_then_idle() {
    let t = FakeTransport::new();
    let source = Scripted::answering(Ok(served(0, 0)));
    let h = start(Some(&t), Some(source.clone())).await;
    let ua = UaFixture::new(3);
    subscribe_one(&h, &ua).await;
    h.step_ms(500, TAP_NOTICE_POLL_INTERVAL_MS + 1_000).await;
    let served_polls = source.calls().len();
    assert!(served_polls >= 2, "{:?}", source.calls());

    source.set(Err(TapNoticeError::Io));
    let retries = u64::from(TAP_NOTICE_FAST_RETRIES);
    h.step_ms(
        500,
        retries * TAP_NOTICE_POLL_INTERVAL_MS + 2 * TAP_NOTICE_IDLE_POLL_INTERVAL_MS,
    )
    .await;
    let calls = source.calls();
    // From the last served poll on: the usual 5 s to the first failed poll, then one 5 s wait
    // after each of the first twelve failures, then the idle wait after every further one.
    let failing = &calls[served_polls - 1..];
    let gaps: Vec<u64> = failing.windows(2).map(|pair| pair[1] - pair[0]).collect();
    let quick = TAP_NOTICE_FAST_RETRIES as usize + 1;
    assert!(gaps.len() > quick, "{gaps:?}");
    for (index, gap) in gaps.iter().enumerate() {
        if index < quick {
            assert!(
                (TAP_NOTICE_POLL_INTERVAL_MS..TAP_NOTICE_POLL_INTERVAL_MS + 1_000).contains(gap),
                "retry {index}: {gaps:?}"
            );
        } else {
            assert!(
                *gap >= TAP_NOTICE_IDLE_POLL_INTERVAL_MS,
                "then idle: {gaps:?}"
            );
        }
    }
    assert!(
        activity_payloads(&t, &ua).is_empty(),
        "an error tells nothing"
    );

    let at = h.clock.now_ms();
    source.set(Ok(served(1, at)));
    h.step_ms(1_000, TAP_NOTICE_IDLE_POLL_INTERVAL_MS + 1_000)
        .await;
    let notices = activity_payloads(&t, &ua);
    assert_eq!(notices.len(), 1, "the unlock made meanwhile");
    assert_eq!(notices[0]["soos"]["tap_unlocks"], 1);
}

/// PTN11: without Web Push the daemon is never asked (the notice would have nowhere to go);
/// without a wired source nothing polls either.
#[tokio::test(start_paused = true)]
async fn test_ptn11_no_push_no_poll() {
    let source = Scripted::answering(Ok(served(1, T0)));
    let h = start(None, Some(source.clone())).await;
    h.step_ms(1_000, 2 * TAP_NOTICE_IDLE_POLL_INTERVAL_MS).await;
    assert!(source.calls().is_empty(), "{:?}", source.calls());
    assert_eq!(h.get("/api/status").await.status, 200);

    let t = FakeTransport::new();
    let h = start(Some(&t), None).await;
    let ua = UaFixture::new(3);
    subscribe_one(&h, &ua).await;
    h.step_ms(1_000, 2 * TAP_NOTICE_IDLE_POLL_INTERVAL_MS).await;
    assert!(activity_payloads(&t, &ua).is_empty());
}

/// PTN11: a first reading that already shows an unlock made after the service started (the
/// daemon was not served until now) is notified once.
#[tokio::test(start_paused = true)]
async fn test_ptn11_first_served_reading_after_start() {
    let t = FakeTransport::new();
    let source = Scripted::answering(Ok(TapNoticePoll::NotServed));
    let h = start(Some(&t), Some(source.clone())).await;
    let ua = UaFixture::new(3);
    subscribe_one(&h, &ua).await;
    h.step_ms(1_000, 5_000).await;
    let at = h.clock.now_ms();
    source.set(Ok(served(1, at)));
    h.step_ms(1_000, TAP_NOTICE_IDLE_POLL_INTERVAL_MS + 2_000)
        .await;
    let notices = activity_payloads(&t, &ua);
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0]["soos"]["tap_unlocks"], 1);
    h.step_ms(1_000, ACTIVITY_PUSH_MIN_INTERVAL_MS + 5_000)
        .await;
    assert_eq!(activity_payloads(&t, &ua).len(), 1, "once");
}
