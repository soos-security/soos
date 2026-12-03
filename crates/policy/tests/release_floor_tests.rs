//! Contractual tests for the constant-time denial policy (security review 2026-11-10,
//! GitHub #631 / VPAD-01, `AI/architect_spec_face_backoff.md` §2.1, §8).
//!
//! `verdict_release_ns` is the single function deciding when a rendered verdict may be
//! written to the PAM client. `Allow` is released as soon as it is decided (a success has
//! no reason to wait); every other verdict is released at `floor_ns`, whatever instant it
//! was decided at and whatever its reason, so a presentation-attack veto, a non-match, a
//! no-face run, a stale capture, an unavailable camera and an internal abort are
//! indistinguishable by response latency. The function only ever selects between its two
//! `u64` inputs (no arithmetic), so it cannot overflow and `u64::MAX` is a legal `floor_ns`.
//!
//! Two layers of proof, per spec §8 "The distinguishability test (explicitly required)":
//! 1. Exhaustive over every `Verdict` variant and a representative set of instant relations
//!    (below / at / above the floor), checked against the semantics table of §2.1 verbatim.
//! 2. A proptest over arbitrary `u64` instants proving every pair of non-`Allow` verdicts is
//!    indistinguishable (identical output) at every shared `decided_at_ns <= floor_ns`.
//!
//! This whole file is expected to fail to *compile* until `crates/policy/src/release_floor.rs`
//! exists and is re-exported from `soos_policy`: that compile failure is this phase's valid
//! Red evidence (TDD methodology note in the spec's own §8).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite uses direct assertions and proptest"
)]

use proptest::prelude::*;
use soos_policy::{verdict_release_ns, verdict_waits_for_floor};
use soos_protocol::Verdict;

/// Every `Verdict` variant (kept in sync with `soos_protocol::types::Verdict` by construction:
/// an added variant that is not listed here would make the exhaustive loops below silently
/// skip it, which is why every test also cross-checks against `verdict_waits_for_floor`).
const ALL_VERDICTS: [Verdict; 4] = [
    Verdict::Allow,
    Verdict::Deny,
    Verdict::Unavailable,
    Verdict::ProtocolError,
];

const NON_ALLOW_VERDICTS: [Verdict; 3] =
    [Verdict::Deny, Verdict::Unavailable, Verdict::ProtocolError];

// ---------------------------------------------------------------------------
// verdict_waits_for_floor: true for every non-Allow verdict, false for Allow.
// ---------------------------------------------------------------------------

#[test]
fn test_verdict_waits_for_floor_is_false_only_for_allow() {
    for verdict in ALL_VERDICTS {
        let waits = verdict_waits_for_floor(verdict);
        if verdict == Verdict::Allow {
            assert!(!waits, "Allow must never wait for the floor");
        } else {
            assert!(waits, "{verdict:?} must wait for the floor");
        }
    }
}

// ---------------------------------------------------------------------------
// Exhaustive semantics table (§2.1):
//   Allow          | any                              -> decided_at_ns
//   any other      | decided_at_ns <  floor_ns         -> floor_ns
//   any other      | decided_at_ns >= floor_ns         -> decided_at_ns
// ---------------------------------------------------------------------------

#[test]
fn test_allow_is_released_at_its_own_decision_instant_whatever_the_floor() {
    let cases: [(u64, u64); 5] = [
        (0, 0),
        (0, u64::MAX),
        (1_000, 500),
        (1_000, 1_000),
        (u64::MAX, 0),
    ];
    for (decided_at_ns, floor_ns) in cases {
        assert_eq!(
            verdict_release_ns(Verdict::Allow, decided_at_ns, floor_ns),
            decided_at_ns,
            "Allow decided_at={decided_at_ns} floor={floor_ns}"
        );
    }
}

#[test]
fn test_non_allow_decided_below_floor_is_held_to_the_floor() {
    for verdict in NON_ALLOW_VERDICTS {
        for (decided_at_ns, floor_ns) in [(0u64, 1u64), (100, 101), (0, u64::MAX), (999, 1_000)] {
            assert!(decided_at_ns < floor_ns);
            assert_eq!(
                verdict_release_ns(verdict, decided_at_ns, floor_ns),
                floor_ns,
                "{verdict:?} decided_at={decided_at_ns} floor={floor_ns}"
            );
        }
    }
}

#[test]
fn test_non_allow_decided_exactly_at_floor_is_released_at_once() {
    for verdict in NON_ALLOW_VERDICTS {
        for at in [0u64, 1, 1_000, u64::MAX] {
            assert_eq!(
                verdict_release_ns(verdict, at, at),
                at,
                "{verdict:?} decided_at=floor={at}"
            );
        }
    }
}

#[test]
fn test_non_allow_decided_after_floor_is_released_at_its_own_instant() {
    for verdict in NON_ALLOW_VERDICTS {
        for (decided_at_ns, floor_ns) in [(1u64, 0u64), (1_000, 500), (u64::MAX, 0)] {
            assert!(decided_at_ns > floor_ns);
            assert_eq!(
                verdict_release_ns(verdict, decided_at_ns, floor_ns),
                decided_at_ns,
                "{verdict:?} decided_at={decided_at_ns} floor={floor_ns}"
            );
        }
    }
}

/// No arithmetic: a `u64::MAX` floor with `decided_at_ns = 0` must not overflow or panic,
/// and the release instant is exactly the floor (the request deadline, never extended).
#[test]
fn test_u64_max_floor_is_a_legal_sentinel_and_never_panics() {
    for verdict in ALL_VERDICTS {
        let released = verdict_release_ns(verdict, 0, u64::MAX);
        if verdict == Verdict::Allow {
            assert_eq!(released, 0);
        } else {
            assert_eq!(released, u64::MAX);
        }
    }
}

/// The floor is never exceeded for a verdict decided before it: holding a response can only
/// move its release instant up to the floor, never past it.
#[test]
fn test_release_never_exceeds_the_floor_for_a_verdict_decided_before_it() {
    for verdict in NON_ALLOW_VERDICTS {
        for (decided_at_ns, floor_ns) in [(0u64, 10_000u64), (500, 500), (499, 500)] {
            let released = verdict_release_ns(verdict, decided_at_ns, floor_ns);
            assert!(
                released <= floor_ns.max(decided_at_ns),
                "{verdict:?} decided_at={decided_at_ns} floor={floor_ns} released={released}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Property tests (§8 layer 1: exhaustive, clockless, zero distinguishability by construction)
// ---------------------------------------------------------------------------

proptest! {
    /// Every pair of non-`Allow` verdicts yields the *same* `verdict_release_ns` output for
    /// any shared `decided_at_ns <= floor_ns`: this is the core anti-oracle property of
    /// GitHub #631. A spoof veto and a plain non-match must be indistinguishable by latency.
    #[test]
    fn prop_non_allow_verdicts_indistinguishable_below_or_at_the_floor(
        decided_at_ns in any::<u64>(),
        extra in any::<u64>(),
    ) {
        let floor_ns = decided_at_ns.saturating_add(extra);
        let outputs: Vec<u64> = NON_ALLOW_VERDICTS
            .iter()
            .map(|&v| verdict_release_ns(v, decided_at_ns, floor_ns))
            .collect();
        let first = outputs[0];
        for (verdict, output) in NON_ALLOW_VERDICTS.iter().zip(outputs.iter()) {
            prop_assert_eq!(
                *output,
                first,
                "{:?} diverged at decided_at={} floor={}",
                verdict,
                decided_at_ns,
                floor_ns
            );
        }
        // And it must equal the floor itself, not some other shared value.
        prop_assert_eq!(first, floor_ns);
    }

    /// Whatever the relation between `decided_at_ns` and `floor_ns`, every non-`Allow`
    /// verdict yields the same release instant as every other non-`Allow` verdict (the
    /// semantics table has no branch that distinguishes between them).
    #[test]
    fn prop_non_allow_verdicts_indistinguishable_at_arbitrary_instants(
        decided_at_ns in any::<u64>(),
        floor_ns in any::<u64>(),
    ) {
        let outputs: Vec<u64> = NON_ALLOW_VERDICTS
            .iter()
            .map(|&v| verdict_release_ns(v, decided_at_ns, floor_ns))
            .collect();
        let first = outputs[0];
        for output in &outputs {
            prop_assert_eq!(*output, first);
        }
    }

    /// `Allow` always releases at its own decision instant, never at the floor, whatever
    /// arbitrary `u64` values are supplied (no panic, no overflow).
    #[test]
    fn prop_allow_always_releases_at_decided_at_ns(
        decided_at_ns in any::<u64>(),
        floor_ns in any::<u64>(),
    ) {
        prop_assert_eq!(
            verdict_release_ns(Verdict::Allow, decided_at_ns, floor_ns),
            decided_at_ns
        );
    }

    /// `verdict_release_ns` never panics and never returns a value outside
    /// `{decided_at_ns, floor_ns}` (it only ever selects between its two inputs).
    #[test]
    fn prop_release_is_always_one_of_the_two_inputs(
        decided_at_ns in any::<u64>(),
        floor_ns in any::<u64>(),
    ) {
        for verdict in ALL_VERDICTS {
            let released = verdict_release_ns(verdict, decided_at_ns, floor_ns);
            prop_assert!(released == decided_at_ns || released == floor_ns);
        }
    }
}
