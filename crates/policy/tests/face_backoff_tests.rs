//! Contractual tests for the escalating per-UID face back-off (security review 2026-11-10,
//! GitHub #507 / DDEC-01, `AI/architect_spec_face_backoff.md` §2.2, §5, §8).
//!
//! `FaceBackoff` counts presentation-attack (spoof) vetoes only -- never non-matches, no-face
//! captures or empty-room presence scans (fix-design caveat `G202-01`) -- and answers with a
//! time-bounded cool-down that always expires by itself. It is pure and clockless: every call
//! takes `now_unix_ns` from the caller (CLOCK_REALTIME nanoseconds, so the state survives a
//! reboot).
//!
//! Covered here: the free-veto grace period, the doubling escalation formula with saturating
//! shift, decay, backward-clock-step safety, `max_tracked_uids` eviction, the `encode_state` /
//! `decode_state` text codec round-trip and its malformed-input tolerance (never panics).
//!
//! This whole file is expected to fail to *compile* until `crates/policy/src/face_backoff.rs`
//! exists and is re-exported from `soos_policy` (TDD Red evidence, spec §8).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite uses direct assertions and proptest"
)]

use proptest::prelude::*;
use soos_policy::{BackoffDecision, FaceBackoff, FaceBackoffConfig, FaceBackoffEntry};

const UID: u32 = 1000;

/// A config with short, test-friendly magnitudes but the same shape as the shipped defaults:
/// 2 free vetoes, 1 s base cool-down, doubling to an 8 s cap, 100 s decay, 4 tracked UIDs.
fn small_config() -> FaceBackoffConfig {
    FaceBackoffConfig {
        free_vetoes: 2,
        base_cooldown_ns: 1_000_000_000,
        max_cooldown_ns: 8_000_000_000,
        decay_ns: 100_000_000_000,
        max_tracked_uids: 4,
    }
}

// ---------------------------------------------------------------------------
// Defaults
// ---------------------------------------------------------------------------

#[test]
fn test_default_config_matches_the_documented_constants() {
    assert_eq!(FaceBackoffConfig::DEFAULT_FREE_VETOES, 3);
    assert_eq!(FaceBackoffConfig::DEFAULT_BASE_COOLDOWN_NS, 30_000_000_000);
    assert_eq!(FaceBackoffConfig::DEFAULT_MAX_COOLDOWN_NS, 900_000_000_000);
    assert_eq!(FaceBackoffConfig::DEFAULT_DECAY_NS, 3_600_000_000_000);
    assert_eq!(FaceBackoffConfig::DEFAULT_MAX_TRACKED_UIDS, 1024);

    let cfg = FaceBackoffConfig::default();
    assert_eq!(cfg.free_vetoes, FaceBackoffConfig::DEFAULT_FREE_VETOES);
    assert_eq!(
        cfg.base_cooldown_ns,
        FaceBackoffConfig::DEFAULT_BASE_COOLDOWN_NS
    );
    assert_eq!(
        cfg.max_cooldown_ns,
        FaceBackoffConfig::DEFAULT_MAX_COOLDOWN_NS
    );
    assert_eq!(cfg.decay_ns, FaceBackoffConfig::DEFAULT_DECAY_NS);
    assert_eq!(
        cfg.max_tracked_uids,
        FaceBackoffConfig::DEFAULT_MAX_TRACKED_UIDS
    );
}

/// `max_cooldown_ns` smaller than `base_cooldown_ns` would make the escalation shrink; the
/// spec's bounds table requires `FaceBackoff::new` to clamp it up to `base_cooldown_ns`.
#[test]
fn test_max_cooldown_smaller_than_base_is_clamped_up_to_base() {
    let config = FaceBackoffConfig {
        free_vetoes: 0,
        base_cooldown_ns: 1_000_000_000,
        max_cooldown_ns: 1, // smaller than base: must be clamped
        decay_ns: 1_000_000_000_000,
        max_tracked_uids: 8,
    };
    let mut backoff = FaceBackoff::new(config);
    let decision = backoff.record_veto(UID, 0);
    match decision {
        BackoffDecision::CoolingDown { retry_after_ns, .. } => {
            assert_eq!(
                retry_after_ns, 1_000_000_000,
                "the clamp must keep the cool-down at least base_cooldown_ns"
            );
        }
        BackoffDecision::Allowed => panic!("first charged veto must cool down"),
    }
}

// ---------------------------------------------------------------------------
// Free vetoes grace period
// ---------------------------------------------------------------------------

#[test]
fn test_free_vetoes_grace_period_never_cools_down() {
    let config = small_config();
    let mut backoff = FaceBackoff::new(config);
    for i in 0..config.free_vetoes {
        let decision = backoff.record_veto(UID, 0);
        assert_eq!(
            decision,
            BackoffDecision::Allowed,
            "veto #{} is within the free grace period",
            i + 1
        );
        assert_eq!(backoff.check(UID, 0), BackoffDecision::Allowed);
    }
}

#[test]
fn test_zero_free_vetoes_escalates_from_the_first_veto() {
    let config = FaceBackoffConfig {
        free_vetoes: 0,
        ..small_config()
    };
    let mut backoff = FaceBackoff::new(config);
    let decision = backoff.record_veto(UID, 0);
    assert!(
        matches!(decision, BackoffDecision::CoolingDown { .. }),
        "free_vetoes == 0 must escalate immediately, got {decision:?}"
    );
}

// ---------------------------------------------------------------------------
// Escalation doubling formula: min(base << k, max)
// ---------------------------------------------------------------------------

#[test]
fn test_escalation_doubles_until_it_reaches_the_cap() {
    let config = small_config();
    let mut backoff = FaceBackoff::new(config);
    // Consume the free vetoes first.
    for _ in 0..config.free_vetoes {
        backoff.record_veto(UID, 0);
    }
    // veto free_vetoes + 1 + k yields min(base << k, max).
    let expected = [
        config.base_cooldown_ns,      // k = 0
        config.base_cooldown_ns << 1, // k = 1
        config.base_cooldown_ns << 2, // k = 2: 4s, still under the 8s cap
        config.max_cooldown_ns,       // k = 3: 8s would equal base << 3 = 8s == cap
        config.max_cooldown_ns,       // k = 4: base << 4 = 16s, clamped to the 8s cap
    ];
    for (k, &want) in expected.iter().enumerate() {
        let decision = backoff.record_veto(UID, 0);
        match decision {
            BackoffDecision::CoolingDown { retry_after_ns, .. } => {
                assert_eq!(retry_after_ns, want, "k={k}");
            }
            BackoffDecision::Allowed => panic!("k={k}: expected a cool-down"),
        }
    }
}

#[test]
fn test_cooling_down_reports_the_running_veto_count() {
    let config = small_config();
    let mut backoff = FaceBackoff::new(config);
    for _ in 0..config.free_vetoes {
        backoff.record_veto(UID, 0);
    }
    match backoff.record_veto(UID, 0) {
        BackoffDecision::CoolingDown { vetoes, .. } => {
            assert_eq!(vetoes, config.free_vetoes + 1);
        }
        BackoffDecision::Allowed => panic!("expected a cool-down"),
    }
}

/// Saturating shift: an extreme veto count must clamp at `max_cooldown_ns`, never panic or
/// wrap (a naive `base << k` without `saturating_shl`/`checked_shl` would overflow `u64` long
/// before `k` reaches anywhere near `u32::MAX`).
#[test]
fn test_saturating_shift_never_panics_at_extreme_veto_counts() {
    let config = FaceBackoffConfig {
        free_vetoes: 0,
        base_cooldown_ns: 1,
        max_cooldown_ns: u64::MAX,
        decay_ns: u64::MAX,
        max_tracked_uids: 8,
    };
    let mut backoff = FaceBackoff::new(config);
    let mut last = BackoffDecision::Allowed;
    // 200 vetoes comfortably exceeds the 64 left-shift positions a u64 can express.
    for _ in 0..200 {
        last = backoff.record_veto(UID, 0);
    }
    match last {
        BackoffDecision::CoolingDown { retry_after_ns, .. } => {
            assert!(retry_after_ns <= config.max_cooldown_ns);
        }
        BackoffDecision::Allowed => panic!("200 charged vetoes must still cool down"),
    }
}

#[test]
fn test_saturating_shift_never_panics_with_u32_max_veto_count() {
    // Directly drives the internal veto counter past any left-shift width by recording
    // u16::MAX vetoes (bounded for test runtime) against a config with no free vetoes and a
    // tiny base, which reaches saturation almost immediately and then stays saturated.
    let config = FaceBackoffConfig {
        free_vetoes: 0,
        base_cooldown_ns: 1,
        max_cooldown_ns: 1_000_000,
        decay_ns: u64::MAX,
        max_tracked_uids: 8,
    };
    let mut backoff = FaceBackoff::new(config);
    for _ in 0..u16::MAX as u64 {
        let decision = backoff.record_veto(UID, 0);
        if let BackoffDecision::CoolingDown { retry_after_ns, .. } = decision {
            assert!(retry_after_ns <= config.max_cooldown_ns);
        }
    }
}

// ---------------------------------------------------------------------------
// Decay: forgetting after decay_ns
// ---------------------------------------------------------------------------

#[test]
fn test_decay_forgets_the_veto_counter_after_decay_ns() {
    let config = small_config();
    let mut backoff = FaceBackoff::new(config);
    for _ in 0..(config.free_vetoes + 2) {
        backoff.record_veto(UID, 0);
    }
    assert!(matches!(
        backoff.check(UID, 0),
        BackoffDecision::CoolingDown { .. }
    ));

    // Still within the decay window: the counter and the cool-down both survive.
    backoff.prune(config.decay_ns - 1);
    assert!(backoff.entry(UID, config.decay_ns - 1).is_some());

    // Past the decay window: the entry is dropped entirely, as if the UID were never seen.
    backoff.prune(config.decay_ns + 1);
    assert_eq!(backoff.entry(UID, config.decay_ns + 1), None);
    assert_eq!(
        backoff.check(UID, config.decay_ns + 1),
        BackoffDecision::Allowed,
        "a decayed UID must be fully forgotten"
    );
}

#[test]
fn test_decay_zero_never_forgets() {
    let config = FaceBackoffConfig {
        decay_ns: u64::MAX,
        ..small_config()
    };
    let mut backoff = FaceBackoff::new(config);
    for _ in 0..(config.free_vetoes + 1) {
        backoff.record_veto(UID, 0);
    }
    backoff.prune(u64::MAX);
    assert!(
        backoff.entry(UID, u64::MAX).is_some(),
        "decay_ns == u64::MAX must never drop the entry"
    );
}

// ---------------------------------------------------------------------------
// Backward clock step: never shortens or re-arms (bounds table, §2.2)
// ---------------------------------------------------------------------------

#[test]
fn test_backward_clock_step_never_shortens_an_active_cooldown() {
    let config = small_config();
    let mut backoff = FaceBackoff::new(config);
    for _ in 0..(config.free_vetoes + 1) {
        backoff.record_veto(UID, 1_000_000_000);
    }
    let BackoffDecision::CoolingDown {
        retry_after_ns: at_record_time,
        ..
    } = backoff.check(UID, 1_000_000_000)
    else {
        panic!("expected a cool-down immediately after recording");
    };

    // The clock steps backward by one full second.
    let stepped_back_ns = 0;
    let decision = backoff.check(UID, stepped_back_ns);
    match decision {
        BackoffDecision::CoolingDown { retry_after_ns, .. } => {
            assert!(
                retry_after_ns >= at_record_time,
                "a backward clock step must never shorten the remaining wait: \
                 before={at_record_time} after={retry_after_ns}"
            );
            assert!(
                retry_after_ns <= config.max_cooldown_ns,
                "a backward step must never produce a wait longer than one maximal cool-down"
            );
        }
        BackoffDecision::Allowed => panic!("a backward clock step must never lift a cool-down"),
    }
}

#[test]
fn test_backward_clock_step_never_re_arms_the_decay() {
    let config = small_config();
    let mut backoff = FaceBackoff::new(config);
    backoff.record_veto(UID, 1_000_000_000);
    // record_veto with an earlier now than the last veto must not move last_veto_unix_ns
    // backward (the spec requires max(now, last_veto) as the new last_veto).
    backoff.record_veto(UID, 0);
    let entry = backoff
        .entry(UID, 1_000_000_000)
        .expect("entry must still exist");
    assert!(
        entry.last_veto_unix_ns >= 1_000_000_000,
        "last_veto_unix_ns must never move backward: got {}",
        entry.last_veto_unix_ns
    );
}

// ---------------------------------------------------------------------------
// max_tracked_uids eviction of the oldest last_veto_unix_ns
// ---------------------------------------------------------------------------

#[test]
fn test_capacity_eviction_drops_the_oldest_last_veto_uid() {
    // Each UID stays within its free-veto grace period (one veto each, `free_vetoes: 5`),
    // so no entry is cooling down when the third UID arrives: this isolates the plain
    // "oldest `last_veto_unix_ns` is evicted" rule from the cooling-down exclusion covered
    // separately by `test_capacity_eviction_never_evicts_an_actively_cooling_down_entry`
    // (Phase-3 audit finding, constraint 12): with every entry cooling down from the first
    // veto (as an earlier version of this test had it with `free_vetoes: 0`), eviction must
    // be withheld instead, which is exactly what that other test asserts.
    let config = FaceBackoffConfig {
        free_vetoes: 5,
        max_tracked_uids: 2,
        decay_ns: u64::MAX,
        ..small_config()
    };
    let mut backoff = FaceBackoff::new(config);
    backoff.record_veto(100, 10);
    backoff.record_veto(200, 20);
    assert_eq!(backoff.tracked_uids(), 2);
    assert!(matches!(backoff.check(100, 30), BackoffDecision::Allowed));
    assert!(matches!(backoff.check(200, 30), BackoffDecision::Allowed));

    // A third UID forces an eviction; UID 100 has the oldest last_veto_unix_ns and, being
    // within its free-veto grace period, is not cooling down, so it is evictable.
    backoff.record_veto(300, 30);
    assert_eq!(backoff.tracked_uids(), 2);
    assert_eq!(
        backoff.entry(100, 30),
        None,
        "the oldest tracked UID must be evicted"
    );
    assert!(backoff.entry(200, 30).is_some());
    assert!(backoff.entry(300, 30).is_some());
}

#[test]
fn test_capacity_eviction_never_evicts_an_actively_cooling_down_entry() {
    // Auditor finding (Phase 3, constraint 12), spec amendment to §2.2's `max_tracked_uids`
    // bounds row: `uid_hint` on the privileged PAM/greeter path is attacker-steerable to any
    // enrolled UID. Without this rule, an attacker who can present one spoofed artefact against
    // `max_tracked_uids` *other* UIDs in turn could walk a real target's entry out of the table
    // by becoming its newest `last_veto_unix_ns` neighbour -- deleting the target's escalation
    // level (not just its cool-down), which is a bypass of the back-off, not a `G202-01` lockout.
    let config = FaceBackoffConfig {
        free_vetoes: 0,
        max_tracked_uids: 2,
        base_cooldown_ns: 1_000_000_000,
        decay_ns: u64::MAX,
        ..small_config()
    };
    let mut backoff = FaceBackoff::new(config);
    const TARGET: u32 = 100;
    const OTHER: u32 = 200;
    const ATTACKER_PICKED_UID: u32 = 300;

    // Both tracked entries are put into an active cool-down (free_vetoes = 0: the first veto
    // already cools down) and stay there well past the instant of the next veto below.
    backoff.record_veto(TARGET, 10);
    backoff.record_veto(OTHER, 20);
    assert_eq!(backoff.tracked_uids(), 2);
    assert!(matches!(
        backoff.check(TARGET, 30),
        BackoffDecision::CoolingDown { .. }
    ));

    // The table is at capacity and every tracked entry is still cooling down at t=30 (cool-down
    // ends at last_veto + 1s, far beyond 30 ns): a third, never-before-seen UID must NOT evict
    // either of them, unlike the plain "oldest last_veto_unix_ns" rule which would have evicted
    // TARGET (the oldest).
    backoff.record_veto(ATTACKER_PICKED_UID, 30);

    assert_eq!(
        backoff.tracked_uids(),
        2,
        "capacity must not grow past max_tracked_uids"
    );
    assert!(
        backoff.entry(TARGET, 30).is_some(),
        "an actively cooling-down entry must never be evicted to make room for a new UID"
    );
    assert!(
        backoff.entry(OTHER, 30).is_some(),
        "an actively cooling-down entry must never be evicted to make room for a new UID"
    );
    assert_eq!(
        backoff.entry(ATTACKER_PICKED_UID, 30),
        None,
        "when no tracked entry is evictable, the new UID is simply not tracked, not inserted \
         by evicting an active escalation"
    );

    // Once TARGET's cool-down has genuinely expired, capacity eviction resumes normally: a new
    // UID may now evict the entry whose cool-down is over, proving the fix only withholds
    // eviction while a cool-down is active, it does not disable eviction forever.
    let past_cooldown = 10 + config.base_cooldown_ns + 1;
    backoff.record_veto(ATTACKER_PICKED_UID, past_cooldown);
    assert_eq!(backoff.tracked_uids(), 2);
    assert!(
        backoff.entry(ATTACKER_PICKED_UID, past_cooldown).is_some(),
        "once no cooling-down entry blocks it, capacity eviction must still make room"
    );
}

#[test]
fn test_zero_max_tracked_uids_tracks_nothing_and_is_fail_open() {
    let config = FaceBackoffConfig {
        max_tracked_uids: 0,
        ..small_config()
    };
    let mut backoff = FaceBackoff::new(config);
    for _ in 0..10 {
        assert_eq!(backoff.record_veto(UID, 0), BackoffDecision::Allowed);
    }
    assert_eq!(backoff.tracked_uids(), 0);
    assert_eq!(backoff.check(UID, 0), BackoffDecision::Allowed);
}

#[test]
fn test_zero_base_cooldown_disables_the_backoff_entirely() {
    let config = FaceBackoffConfig {
        free_vetoes: 0,
        base_cooldown_ns: 0,
        ..small_config()
    };
    let mut backoff = FaceBackoff::new(config);
    for _ in 0..10 {
        assert_eq!(backoff.record_veto(UID, 0), BackoffDecision::Allowed);
    }
}

// ---------------------------------------------------------------------------
// reset_uid: administrative reset only
// ---------------------------------------------------------------------------

#[test]
fn test_reset_uid_clears_the_cooldown_and_the_counter() {
    let config = small_config();
    let mut backoff = FaceBackoff::new(config);
    for _ in 0..(config.free_vetoes + 2) {
        backoff.record_veto(UID, 0);
    }
    assert!(matches!(
        backoff.check(UID, 0),
        BackoffDecision::CoolingDown { .. }
    ));
    backoff.reset_uid(UID);
    assert_eq!(backoff.check(UID, 0), BackoffDecision::Allowed);
    assert_eq!(backoff.entry(UID, 0), None);
}

// ---------------------------------------------------------------------------
// encode_state / decode_state: text codec round-trip (§5)
// ---------------------------------------------------------------------------

#[test]
fn test_encode_decode_round_trips_live_state() {
    let config = small_config();
    let mut backoff = FaceBackoff::new(config);
    backoff.record_veto(100, 10);
    backoff.record_veto(100, 20);
    backoff.record_veto(200, 30);

    let encoded = backoff.encode_state(1_000);
    assert!(encoded.starts_with("soos-face-backoff 1"));

    let (decoded, skipped) = FaceBackoff::decode_state(config, &encoded, 1_000);
    assert_eq!(skipped, 0);
    assert_eq!(decoded.entry(100, 1_000), backoff.entry(100, 1_000));
    assert_eq!(decoded.entry(200, 1_000), backoff.entry(200, 1_000));
}

#[test]
fn test_decode_state_drops_entries_older_than_decay_at_load_time() {
    let config = small_config();
    let payload = format!(
        "soos-face-backoff 1\n{} 5 0 0\n",
        100 // uid 100, 5 vetoes, last veto at unix ns 0, no active cooldown
    );
    let (decoded, skipped) = FaceBackoff::decode_state(config, &payload, config.decay_ns + 1);
    assert_eq!(skipped, 0);
    assert_eq!(
        decoded.entry(100, config.decay_ns + 1),
        None,
        "an entry older than decay_ns at load time must be dropped"
    );
}

#[test]
fn test_decode_state_wrong_magic_or_version_yields_empty_state_and_counts_every_line() {
    let config = small_config();
    let payload = "not-the-right-magic 1\n100 1 0 0\n200 2 0 0\n";
    let (decoded, skipped) = FaceBackoff::decode_state(config, payload, 0);
    assert_eq!(decoded.tracked_uids(), 0);
    assert_eq!(
        skipped, 3,
        "a bad first line yields an empty state and every line counted as skipped"
    );
}

#[test]
fn test_decode_state_skips_malformed_lines_with_correct_skipped_count() {
    let config = small_config();
    let payload = format!(
        "soos-face-backoff 1\n\
         100 1 10 0\n\
         malformed line here\n\
         201 1 2 3 4 5\n\
         300 notanumber 0 0\n\
         {too_big} 1 0 0\n\
         100 2 20 0\n\
         400 1 10 0\n",
        too_big = u64::from(u32::MAX) + 1,
    );
    let (decoded, skipped) = FaceBackoff::decode_state(config, &payload, 10);
    // Skipped: "malformed line here" (wrong field count), "201 1 2 3 4 5" (wrong field
    // count), "300 notanumber 0 0" (non-decimal field), the too-big uid (out of u32 range),
    // and the duplicate "100 2 20 0" (uid already seen) = 5.
    assert_eq!(skipped, 5, "payload:\n{payload}");
    assert!(decoded.entry(100, 10).is_some());
    assert!(decoded.entry(400, 10).is_some());
    assert_eq!(decoded.tracked_uids(), 2);
}

#[test]
fn test_decode_state_empty_payload_after_magic_yields_empty_state() {
    let config = small_config();
    let (decoded, skipped) = FaceBackoff::decode_state(config, "soos-face-backoff 1\n", 0);
    assert_eq!(skipped, 0);
    assert_eq!(decoded.tracked_uids(), 0);
}

// ---------------------------------------------------------------------------
// decode_state never panics on arbitrary input (proptest, §5)
// ---------------------------------------------------------------------------

proptest! {
    #[test]
    fn prop_decode_state_never_panics_on_arbitrary_bytes(bytes in proptest::collection::vec(any::<u8>(), 0..2048)) {
        // decode_state takes &str; arbitrary bytes are lossily converted exactly like a
        // caller reading an untrusted file would, so the proptest exercises the full
        // "arbitrary file contents" surface including invalid UTF-8.
        let payload = String::from_utf8_lossy(&bytes).into_owned();
        let config = FaceBackoffConfig::default();
        let (_decoded, _skipped) = FaceBackoff::decode_state(config, &payload, 0);
    }

    #[test]
    fn prop_decode_state_never_panics_on_arbitrary_strings(payload in ".*") {
        let config = FaceBackoffConfig::default();
        let (_decoded, _skipped) = FaceBackoff::decode_state(config, &payload, 0);
    }

    /// Every record_veto / check / prune call sequence must never panic, whatever the
    /// (small, bounded) config and clock values a proptest throws at it.
    #[test]
    fn prop_record_veto_and_check_never_panic(
        base_cooldown_ns in any::<u64>(),
        max_cooldown_ns in any::<u64>(),
        decay_ns in any::<u64>(),
        free_vetoes in any::<u32>(),
        now_values in proptest::collection::vec(any::<u64>(), 1..20),
    ) {
        let config = FaceBackoffConfig {
            free_vetoes,
            base_cooldown_ns,
            max_cooldown_ns,
            decay_ns,
            max_tracked_uids: 4,
        };
        let mut backoff = FaceBackoff::new(config);
        for now in now_values {
            let _ = backoff.record_veto(UID, now);
            let _ = backoff.check(UID, now);
            backoff.prune(now);
        }
    }
}

// ---------------------------------------------------------------------------
// FaceBackoffEntry shape sanity (drives several asserts above)
// ---------------------------------------------------------------------------

#[test]
fn test_entry_fields_are_consistent_after_one_veto() {
    let config = small_config();
    let mut backoff = FaceBackoff::new(config);
    backoff.record_veto(UID, 42);
    let entry: FaceBackoffEntry = backoff.entry(UID, 42).expect("entry must exist");
    assert_eq!(entry.vetoes, 1);
    assert_eq!(entry.last_veto_unix_ns, 42);
    assert_eq!(
        entry.cooldown_until_unix_ns, 0,
        "within the free grace period, no cool-down is active"
    );
}

/// Drives `vetoes` charged vetoes for one UID at a fixed instant (so `retry_after_ns` equals
/// the full cool-down of each veto) and returns the cool-down observed after each one
/// (`0` for `Allowed`).
fn cooldowns_at_fixed_instant(config: FaceBackoffConfig, vetoes: u32) -> Vec<u64> {
    const NOW: u64 = 1_000_000_000_000_000_000;
    let mut backoff = FaceBackoff::new(config);
    (0..vetoes)
        .map(|_| match backoff.record_veto(UID, NOW) {
            BackoffDecision::CoolingDown { retry_after_ns, .. } => retry_after_ns,
            BackoffDecision::Allowed => 0,
        })
        .collect()
}

/// Asserts that, past the free vetoes, every cool-down is non-zero, never shorter than the
/// previous one, and never above `max_cooldown_ns`.
fn assert_escalation_never_falls_back(config: FaceBackoffConfig, cooldowns: &[u64]) {
    let free = config.free_vetoes as usize;
    for (i, pair) in cooldowns.windows(2).enumerate() {
        assert!(
            pair[1] >= pair[0],
            "cool-down must never decrease: veto {} gave {} ns, veto {} gave {} ns",
            i + 1,
            pair[0],
            i + 2,
            pair[1]
        );
    }
    for (i, &cooldown) in cooldowns.iter().enumerate().skip(free) {
        assert!(
            cooldown > 0 && cooldown <= config.max_cooldown_ns,
            "veto {} past the free vetoes must cool down within the cap, got {cooldown} ns",
            i + 1
        );
    }
}

/// Escalation must clamp, never wrap: with the shipped defaults (30 s base, 15 min cap), a
/// bare `base << k` shifts every set bit out of the `u64` from `k = 54` on (veto 58), which
/// `checked_shl` does not detect (it only rejects `k >= 64`), so the cool-down fell back to
/// zero and a persistent attacker escaped the back-off entirely (post-merge candid review of
/// PR #677, MAJOR F1).
#[test]
fn test_default_config_escalation_never_falls_back_to_zero() {
    let config = FaceBackoffConfig::default();
    let cooldowns = cooldowns_at_fixed_instant(config, 200);
    assert_escalation_never_falls_back(config, &cooldowns);
    assert_eq!(cooldowns[199], config.max_cooldown_ns);
}

/// Same rule for a base that is not a power of two and an unbounded cap, where `base << k`
/// silently drops high bits well before every bit is gone.
#[test]
fn test_non_power_of_two_base_escalation_is_monotonic_up_to_saturation() {
    let config = FaceBackoffConfig {
        free_vetoes: 1,
        base_cooldown_ns: 3,
        max_cooldown_ns: u64::MAX,
        decay_ns: u64::MAX,
        max_tracked_uids: 8,
    };
    let cooldowns = cooldowns_at_fixed_instant(config, 200);
    assert_escalation_never_falls_back(config, &cooldowns);
}
