//! Intruder alarm counts in the activity notice (GitHub #743, architect spec
//! `AI/architect_spec_intruder_alarm.md` §1b.8, D6, Q8; test contract §1b.11 test 28; matrix
//! ITA16). Pure: built from counts through a fixed vocabulary.
//!
//! Wire choice where the spec is silent: `intruder_alarms` and `intruder_alarms_silent` are
//! present in the `soos` object iff the alarm notice is not empty, so
//! `activity_payload(..) == activity_payload_with(.., &AlarmNotice::default(), ..)` byte for
//! byte and the exact key sets of `activity_push_tests.rs` stay unmodified (spec test 26:
//! "the existing push tests pass unmodified").

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use serde_json::Value;

use soos_remote::config::PushPreviews;
use soos_remote::push::{activity_payload, activity_payload_with, ActivityNotice, AlarmNotice};
use soos_remote::MAX_PUSH_PLAINTEXT_BYTES;

const RP: &str = "pc.tail1234.ts.net";

fn alarm(alarms: u32, silent: u32) -> AlarmNotice {
    AlarmNotice { alarms, silent }
}

fn payload(notice: &ActivityNotice, a: &AlarmNotice, previews: PushPreviews) -> Value {
    let bytes = activity_payload_with(notice, a, previews, RP).unwrap();
    assert!(bytes.len() <= MAX_PUSH_PLAINTEXT_BYTES);
    serde_json::from_slice(&bytes).unwrap()
}

fn unlocks(n: u32) -> ActivityNotice {
    ActivityNotice {
        funnel_unlocks: n,
        ..ActivityNotice::default()
    }
}

/// ITA16 (test 28): merge adds and saturates; the empty notice is empty.
#[test]
fn test_ita16_alarm_notice_merge_saturates() {
    assert!(AlarmNotice::default().is_empty());
    assert!(!alarm(1, 0).is_empty());
    assert!(!alarm(0, 1).is_empty());
    assert_eq!(AlarmNotice::merge(&alarm(1, 2), &alarm(3, 4)), alarm(4, 6));
    assert_eq!(
        AlarmNotice::merge(&alarm(u32::MAX, 1), &alarm(1, u32::MAX)),
        alarm(u32::MAX, u32::MAX)
    );
    assert_eq!(
        AlarmNotice::merge(&alarm(2, 0), &AlarmNotice::default()),
        alarm(2, 0)
    );
}

/// ITA16 (test 28): `activity_payload` equals `activity_payload_with` and an empty alarm
/// notice, byte for byte, in both preview modes.
#[test]
fn test_ita16_activity_payload_equals_with_default_alarm() {
    for previews in [PushPreviews::Detailed, PushPreviews::Generic] {
        for notice in [
            ActivityNotice::default(),
            unlocks(1),
            ActivityNotice {
                passkeys_added: 2,
                passkeys_removed: 1,
                funnel_unlocks: 3,
                funnel_rings: 4,
            },
        ] {
            assert_eq!(
                activity_payload(&notice, previews, RP).unwrap(),
                activity_payload_with(&notice, &AlarmNotice::default(), previews, RP).unwrap()
            );
        }
    }
}

/// ITA16 (test 28): the four detailed sentences.
#[test]
fn test_ita16_alarm_sentences_detailed() {
    let cases = [
        (
            alarm(1, 0),
            "Intruder alarm: the PC rang after wrong passwords on its lock screen",
        ),
        (
            alarm(3, 0),
            "3 intruder alarms on the PC after wrong passwords on its lock screen",
        ),
        (
            alarm(0, 1),
            "Intruder alarm triggered, but the PC could not ring",
        ),
        (
            alarm(0, 2),
            "2 intruder alarms triggered, but the PC could not ring",
        ),
        (
            alarm(1, 1),
            "Intruder alarm: the PC rang after wrong passwords on its lock screen; \
             Intruder alarm triggered, but the PC could not ring",
        ),
    ];
    for (a, body) in cases {
        let v = payload(&ActivityNotice::default(), &a, PushPreviews::Detailed);
        assert_eq!(v["notification"]["title"], "Activity on your PC");
        assert_eq!(v["notification"]["body"], body, "{a:?}");
        assert_eq!(v["soos"]["kind"], "activity");
        assert_eq!(v["soos"]["v"], 1, "PAYLOAD_VERSION stays 1");
        assert_eq!(v["soos"]["intruder_alarms"], a.alarms);
        assert_eq!(v["soos"]["intruder_alarms_silent"], a.silent);
    }
}

/// ITA16 (test 28): the alarm sentences come before the existing ones.
#[test]
fn test_ita16_alarm_sentences_come_first() {
    let v = payload(&unlocks(1), &alarm(1, 0), PushPreviews::Detailed);
    assert_eq!(
        v["notification"]["body"],
        "Intruder alarm: the PC rang after wrong passwords on its lock screen; \
         PC unlocked over the Internet"
    );
    let v = payload(
        &ActivityNotice {
            passkeys_added: 1,
            funnel_rings: 2,
            ..ActivityNotice::default()
        },
        &alarm(2, 1),
        PushPreviews::Detailed,
    );
    assert_eq!(
        v["notification"]["body"],
        "2 intruder alarms on the PC after wrong passwords on its lock screen; \
         Intruder alarm triggered, but the PC could not ring; \
         2 remote rings over the Internet; A passkey was added"
    );
    let soos = v["soos"].as_object().unwrap();
    let mut keys: Vec<&str> = soos.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec![
            "funnel_rings",
            "funnel_unlocks",
            "intruder_alarms",
            "intruder_alarms_silent",
            "kind",
            "passkeys_added",
            "passkeys_removed",
            "v"
        ]
    );
}

/// ITA16 (test 28, Q8): generic previews keep the neutral text and never name the alarm.
#[test]
fn test_ita16_generic_previews_never_name_the_alarm() {
    for a in [alarm(1, 0), alarm(0, 1), alarm(5, 5)] {
        let v = payload(&unlocks(1), &a, PushPreviews::Generic);
        assert_eq!(v["notification"]["title"], "Update from your PC");
        assert_eq!(v["notification"]["body"], "Open soos for details");
        let visible = v["notification"].to_string().to_lowercase();
        for word in [
            "intruder",
            "alarm",
            "rang",
            "ring",
            "password",
            "lock screen",
        ] {
            assert!(!visible.contains(word), "{word} in {visible}");
        }
        assert_eq!(
            v["soos"]["intruder_alarms"], a.alarms,
            "counts stay encrypted"
        );
    }
}

/// ITA16 (test 28): every counter at `u32::MAX` stays within `MAX_PUSH_PLAINTEXT_BYTES`.
#[test]
fn test_ita16_payload_size_bound_with_every_counter_at_max() {
    let notice = ActivityNotice {
        passkeys_added: u32::MAX,
        passkeys_removed: u32::MAX,
        funnel_unlocks: u32::MAX,
        funnel_rings: u32::MAX,
    };
    for previews in [PushPreviews::Detailed, PushPreviews::Generic] {
        let bytes =
            activity_payload_with(&notice, &alarm(u32::MAX, u32::MAX), previews, RP).unwrap();
        assert!(bytes.len() <= MAX_PUSH_PLAINTEXT_BYTES, "{}", bytes.len());
        let v: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(v["soos"]["intruder_alarms"], u32::MAX);
        assert_eq!(v["soos"]["intruder_alarms_silent"], u32::MAX);
    }
}

/// ITA16: the notice carries counts only: no account, time, volume or device.
#[test]
fn test_ita16_payload_names_no_account_time_or_device() {
    let text = payload(
        &ActivityNotice::default(),
        &alarm(1, 0),
        PushPreviews::Detailed,
    )
    .to_string()
    .to_lowercase();
    for leak in [
        "100",
        "volume",
        "speaker",
        "output",
        "30 s",
        "sooshost",
        "belzebuth",
    ] {
        assert!(!text.contains(leak), "{leak} in {text}");
    }
}
