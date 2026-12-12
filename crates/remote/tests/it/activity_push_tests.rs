//! Contract tests of the activity notice of `soos-remote` Web Push (security review
//! 2026-11-10 batch 1, GitHub #478; findings #566 `PPHN-01`, #567 `PPHN-02`, #569 `PPHY-01`,
//! #585 `PUID-01`; spec `AI/architect_spec_remote_passkey_visibility.md` §2.4; matrix RPV4).
//!
//! Pure: the payload is built from counts through a fixed vocabulary, never from a
//! fingerprint, a time or an identity.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use serde_json::Value;

use soos_remote::config::PushPreviews;
use soos_remote::push::{activity_payload, ActivityNotice};
use soos_remote::{
    ACTIVITY_PUSH_MIN_INTERVAL_MS, MAX_PUSH_PLAINTEXT_BYTES, PUSH_ACTIVITY_TOPIC,
    PUSH_OFFLINE_TOPIC, PUSH_TEST_TOPIC, PUSH_TOPIC,
};

const RP: &str = "pc.tail1234.ts.net";

fn payload(notice: &ActivityNotice, previews: PushPreviews) -> Value {
    let bytes = activity_payload(notice, previews, RP).unwrap();
    assert!(bytes.len() <= MAX_PUSH_PLAINTEXT_BYTES);
    serde_json::from_slice(&bytes).unwrap()
}

fn notice(added: u32, removed: u32, unlocks: u32) -> ActivityNotice {
    ActivityNotice {
        passkeys_added: added,
        passkeys_removed: removed,
        funnel_unlocks: unlocks,
        funnel_rings: 0,
    }
}

/// RPV4: constants of the activity notice.
#[test]
fn test_rpv_activity_constants() {
    assert_eq!(PUSH_ACTIVITY_TOPIC, "soosactivity");
    assert!(PUSH_ACTIVITY_TOPIC.len() <= soos_push_protocol::MAX_TOPIC_LEN);
    for other in [PUSH_TOPIC, PUSH_TEST_TOPIC, PUSH_OFFLINE_TOPIC] {
        assert_ne!(PUSH_ACTIVITY_TOPIC, other, "a topic of its own");
    }
    assert_eq!(ACTIVITY_PUSH_MIN_INTERVAL_MS, 60_000);
}

/// RPV4: detailed previews name each kind of activity with its count in a fixed vocabulary;
/// the `soos` object carries the three counts and kind `activity` only.
#[test]
fn test_rpv_activity_payload_detailed_texts() {
    let cases = [
        (notice(1, 0, 0), "A passkey was added"),
        (notice(2, 0, 0), "2 passkeys were added"),
        (notice(0, 1, 0), "A passkey was removed"),
        (notice(0, 3, 0), "3 passkeys were removed"),
        (notice(0, 0, 1), "PC unlocked over the Internet"),
        (notice(0, 0, 4), "4 remote unlocks over the Internet"),
        (
            notice(1, 1, 1),
            "PC unlocked over the Internet; A passkey was added; A passkey was removed",
        ),
    ];
    for (n, body) in cases {
        let v = payload(&n, PushPreviews::Detailed);
        assert_eq!(v["web_push"], 8030);
        assert_eq!(v["notification"]["title"], "Activity on your PC");
        assert_eq!(v["notification"]["body"], body, "{n:?}");
        assert_eq!(v["notification"]["navigate"], format!("https://{RP}/"));
        assert_eq!(v["notification"]["lang"], "en");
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
                "v"
            ]
        );
        assert_eq!(soos["kind"], "activity");
        assert_eq!(soos["v"], 1);
        assert_eq!(soos["passkeys_added"], n.passkeys_added);
        assert_eq!(soos["passkeys_removed"], n.passkeys_removed);
        assert_eq!(soos["funnel_unlocks"], n.funnel_unlocks);
        assert_eq!(soos["funnel_rings"], n.funnel_rings);
    }
}

/// RPV4: generic previews show a neutral text on the lock screen (the counts stay in the
/// encrypted `soos` object for the app).
#[test]
fn test_rpv_activity_payload_generic_text() {
    let v = payload(&notice(1, 0, 2), PushPreviews::Generic);
    assert_eq!(v["notification"]["title"], "Update from your PC");
    assert_eq!(v["notification"]["body"], "Open soos for details");
    assert_eq!(v["soos"]["kind"], "activity");
    let text = v.to_string().to_lowercase();
    assert!(!text.contains("passkey was"), "{text}");
    assert!(!text.contains("unlocked"), "{text}");
}

/// RPV4: merging two pending notices adds the counts (saturating); the empty notice is empty.
#[test]
fn test_rpv_activity_notice_merge_saturates() {
    assert!(ActivityNotice::default().is_empty());
    assert!(!notice(0, 0, 1).is_empty());
    assert_eq!(
        ActivityNotice::merge(&notice(1, 2, 3), &notice(4, 5, 6)),
        notice(5, 7, 9)
    );
    assert_eq!(
        ActivityNotice::merge(&notice(u32::MAX, 0, 1), &notice(1, 0, u32::MAX)),
        notice(u32::MAX, 0, u32::MAX)
    );
}

/// RPV4 (M14 kept): the activity notice never names the camera.
#[test]
fn test_rpv_activity_payload_never_names_the_camera() {
    for previews in [PushPreviews::Detailed, PushPreviews::Generic] {
        let v = payload(&notice(3, 3, 3), previews);
        assert!(!v.to_string().to_lowercase().contains("camera"));
    }
}

// ---------------------------------------------------------------------------------------
// Funnel ring notice (GitHub #678, spec `AI/architect_spec_remote_ring.md` section 8.7,
// matrix RNG13, owner answer Q6). The migrations above only add the field.
// ---------------------------------------------------------------------------------------

fn rings(n: u32) -> ActivityNotice {
    ActivityNotice {
        funnel_rings: n,
        ..ActivityNotice::default()
    }
}

/// RNG13: merging adds the ring counts and saturates; `Default` stays all zero.
#[test]
fn test_rng_funnel_rings_merge_saturates() {
    assert_eq!(ActivityNotice::default().funnel_rings, 0);
    assert_eq!(
        ActivityNotice::merge(&rings(2), &rings(3)),
        rings(5),
        "counts add"
    );
    assert_eq!(
        ActivityNotice::merge(&rings(u32::MAX), &rings(1)).funnel_rings,
        u32::MAX,
        "saturating"
    );
    let mixed = ActivityNotice::merge(&notice(1, 2, 3), &rings(4));
    assert_eq!(
        (
            mixed.passkeys_added,
            mixed.passkeys_removed,
            mixed.funnel_unlocks,
            mixed.funnel_rings
        ),
        (1, 2, 3, 4)
    );
}

/// RNG13: a notice that counts only rings is not empty (it must be sent).
#[test]
fn test_rng_notice_with_only_rings_is_not_empty() {
    assert!(!rings(1).is_empty());
    assert!(!rings(u32::MAX).is_empty());
    assert!(ActivityNotice::default().is_empty());
    assert!(rings(0).is_empty());
}

/// RNG13: the fixed vocabulary, order unlocks, rings, passkeys added, passkeys removed;
/// nothing about volume, duration or output.
#[test]
fn test_rng_sentences_one_and_many_rings() {
    let cases = [
        (rings(1), "PC rung over the Internet"),
        (rings(2), "2 remote rings over the Internet"),
        (rings(17), "17 remote rings over the Internet"),
        (
            ActivityNotice {
                passkeys_added: 1,
                passkeys_removed: 1,
                funnel_unlocks: 1,
                funnel_rings: 1,
            },
            "PC unlocked over the Internet; PC rung over the Internet; A passkey was added; A passkey was removed",
        ),
    ];
    for (n, body) in cases {
        let v = payload(&n, PushPreviews::Detailed);
        assert_eq!(v["notification"]["title"], "Activity on your PC");
        assert_eq!(v["notification"]["body"], body, "{n:?}");
    }
    let text = payload(&rings(3), PushPreviews::Detailed)
        .to_string()
        .to_lowercase();
    for word in ["volume", "duration", "speaker", "output"] {
        assert!(!text.contains(word), "{word} must not appear: {text}");
    }
}

/// RNG13: generic previews keep the neutral lock-screen text and never name a ring.
#[test]
fn test_rng_generic_previews_hide_the_ring_word() {
    let v = payload(&rings(2), PushPreviews::Generic);
    assert_eq!(v["notification"]["title"], "Update from your PC");
    assert_eq!(v["notification"]["body"], "Open soos for details");
    assert_eq!(v["soos"]["kind"], "activity");
    let visible = v["notification"].to_string().to_lowercase();
    assert!(
        !visible.contains("ring") && !visible.contains("rung"),
        "{visible}"
    );
}

/// RNG13: the wire carries `funnel_rings` next to `funnel_unlocks`, `v` stays 1, and an
/// unknown count never changes `kind`.
#[test]
fn test_rng_payload_carries_funnel_rings_and_version_one() {
    for previews in [PushPreviews::Detailed, PushPreviews::Generic] {
        let v = payload(&rings(5), previews);
        let soos = v["soos"].as_object().unwrap();
        assert_eq!(soos["funnel_rings"], 5);
        assert_eq!(soos["funnel_unlocks"], 0);
        assert_eq!(
            soos["v"], 1,
            "PAYLOAD_VERSION stays 1: the field is additive"
        );
        assert_eq!(soos["kind"], "activity");
    }
    let only_unlocks = payload(&notice(0, 0, 2), PushPreviews::Detailed);
    assert_eq!(only_unlocks["soos"]["funnel_rings"], 0);
    assert_eq!(only_unlocks["soos"]["kind"], "activity");
}
