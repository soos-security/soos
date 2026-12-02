//! Contract tests of security review 2026-11-10 batch 13 (GitHub #490; findings #588
//! `RALR-02`, #564 `PLOC-01`, #589 `RALR-03`, #590 `RALR-04`), pure part: the scoped
//! follower argv, foreign-UID `su` lines, the live floor and the acknowledgement bounds of
//! the alert book, the push rule after the first catch-up, and the lock-screen path
//! resolution (architect spec `AI/architect_spec_remote_journal_alerts.md`, contract
//! `AI/tester_contract_remote_journal_alerts.md`, matrix RJA1, RJA2, RJA6, RJA9).
//!
//! No real journal, no process, no network; RJA9 uses a `TempDir`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::assertions_on_constants,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

#[path = "common/journal.rs"]
mod journal;

use std::fs;
use std::os::unix::fs::symlink;

use journal::*;
use soos_remote::alerts::{
    is_live, is_pushable, lock_screen_coverage, resolve_lock_screen_programs, AlertBook,
    AlertsEpoch, Attempt, AttemptKind, LockScreenCoverage, Recorded,
};
use soos_remote::journal::{
    classify_entry, follow_args, parse_entry, scoped_follow_args, AccountClass, FollowStart,
    HelperSide, JournalCursor, OwnerLogin, Signal, SourceClass, TrustContext,
    FOREIGN_UID_AUTH_PROGRAMS, SETUID_AUTH_PROGRAMS,
};
use soos_remote::{
    JOURNAL_IDLE_TICK_MS, JOURNAL_LAG_MAX_MS, MAX_LOCK_SCREEN_PROGRAMS, PUSH_MAX_ATTEMPT_AGE_MS,
};

const T: u64 = 1_699_990_000_000_000;
const S: u64 = 1_000_000;
const AGE_US: u64 = PUSH_MAX_ATTEMPT_AGE_MS * 1000;

fn ctx() -> TrustContext {
    TrustContext {
        owner_uid: OWNER_UID,
        owner_login: OwnerLogin::parse(OWNER).expect("valid owner login"),
        lock_screen_programs: Vec::new(),
    }
}

fn classify(line: &JLine) -> Option<Signal> {
    let entry = parse_entry(&line.bytes()).expect("line parses");
    classify_entry(&entry, &ctx())
}

fn root_failure(account: AccountClass) -> Option<Signal> {
    Some(Signal::Failure {
        class: SourceClass::Other,
        side: HelperSide::Root,
        account,
        at_us: T,
        trusted: true,
    })
}

fn epoch() -> AlertsEpoch {
    AlertsEpoch::from_u64(0x0123_4567_89ab_cdef)
}

fn wrong(at_us: u64) -> Attempt {
    Attempt {
        class: SourceClass::Sudo,
        account: AccountClass::Owner,
        kind: AttemptKind::WrongPassword,
        at_us,
    }
}

// ---------------------------------------------------------------------------------------
// RJA1 — the follower argv is scoped to root, the owner and `su`
// ---------------------------------------------------------------------------------------

/// RJA1 (#588): `scoped_follow_args` is `follow_args` followed by exactly seven match terms,
/// one argv element each: `_UID=0 + SYSLOG_FACILITY=10 _UID=<owner> + SYSLOG_FACILITY=10
/// _EXE=/usr/bin/su`; `follow_args` itself is unchanged.
#[test]
fn test_rja1_scoped_follow_args_restrict_the_match() {
    assert_eq!(FOREIGN_UID_AUTH_PROGRAMS, ["/usr/bin/su"]);
    assert!(
        FOREIGN_UID_AUTH_PROGRAMS
            .iter()
            .all(|exe| SETUID_AUTH_PROGRAMS.contains(exe)),
        "every foreign-UID program is a trusted setuid authenticator"
    );
    let starts = [
        FollowStart::Since { unix_s: 1 },
        FollowStart::Since {
            unix_s: 1_699_913_600,
        },
        FollowStart::AfterCursor(JournalCursor::parse("s=abc;i=1f;b=0123;m=42;t=5;x=9").unwrap()),
    ];
    for start in &starts {
        for owner_uid in [1000u32, 1001, 4_294_967_294] {
            let base = follow_args(start);
            let scoped = scoped_follow_args(start, owner_uid);
            assert_eq!(scoped.len(), base.len() + 7);
            assert_eq!(
                &scoped[..base.len()],
                &base[..],
                "the base argv is a prefix"
            );
            assert_eq!(base.last().map(String::as_str), Some("SYSLOG_FACILITY=10"));
            let owner = format!("_UID={owner_uid}");
            assert_eq!(
                &scoped[base.len()..],
                &[
                    "_UID=0",
                    "+",
                    "SYSLOG_FACILITY=10",
                    owner.as_str(),
                    "+",
                    "SYSLOG_FACILITY=10",
                    "_EXE=/usr/bin/su",
                ],
            );
            // Every disjunction group carries the facility term.
            let groups: Vec<&[String]> = scoped.split(|arg| arg == "+").collect();
            assert_eq!(groups.len(), 3);
            for group in &groups {
                assert!(group.iter().any(|arg| arg == "SYSLOG_FACILITY=10"));
            }
            assert!(
                !scoped.iter().any(|arg| arg.contains(' ')),
                "no shell-like word"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------
// RJA2 — `su` lines of other accounts
// ---------------------------------------------------------------------------------------

/// RJA2 (#564): a `pam_unix(su:auth)` failure written by another account's setuid `su`
/// (`_UID` = invoker, `_EXE=/usr/bin/su`) naming the owner or root is a trusted, root-side
/// failure; its `pam_faillock` lock-out line is `LockedOut`; the deleted suffix is
/// tolerated. Anything else of a foreign account stays no signal: another account named,
/// a foreign `sudo` line, no `_EXE`, another program, a password-check line.
#[test]
fn test_rja2_foreign_su_lines_naming_owner_or_root_are_signals() {
    for uid in [OTHER_UID, 65534, 999] {
        assert_eq!(
            classify(&pam_unix_line("su", uid, Some(SU_EXE), OWNER, T)),
            root_failure(AccountClass::Owner),
            "uid {uid}"
        );
        assert_eq!(
            classify(&pam_unix_line("su-l", uid, Some(SU_EXE), "root", T)),
            root_failure(AccountClass::Root),
            "uid {uid}"
        );
        assert_eq!(
            classify(&faillock_locked_line("su", uid, Some(SU_EXE), OWNER, T)),
            Some(Signal::LockedOut {
                class: SourceClass::Other,
                account: AccountClass::Owner,
                at_us: T,
            }),
            "uid {uid}"
        );
        let deleted = format!("{SU_EXE} (deleted)");
        assert_eq!(
            classify(&pam_unix_line("su", uid, Some(&deleted), OWNER, T)),
            root_failure(AccountClass::Owner),
            "uid {uid}: deleted suffix"
        );
        // Not the owner's concern: another account named (its own or a third password).
        assert_eq!(
            classify(&pam_unix_line("su", uid, Some(SU_EXE), "guest", T)),
            None
        );
        assert_eq!(
            classify(&faillock_locked_line("su", uid, Some(SU_EXE), "guest", T)),
            None
        );
        // sudo authenticates the invoker: still no signal from a foreign account.
        assert_eq!(
            classify(&pam_unix_line("sudo", uid, Some(SUDO_EXE), OWNER, T)),
            None
        );
        // No `_EXE`, or another program claiming `su`.
        assert_eq!(classify(&pam_unix_line("su", uid, None, OWNER, T)), None);
        assert_eq!(
            classify(&pam_unix_line(
                "su",
                uid,
                Some("/usr/local/bin/su"),
                OWNER,
                T
            )),
            None
        );
        assert_eq!(
            classify(&pam_unix_line("su", uid, Some("/usr/bin/su2"), OWNER, T)),
            None
        );
        // A password-check line of a foreign account is never a signal.
        assert_eq!(
            classify(&chkpwd_line(uid, OWNER, T).with_str("_EXE", SU_EXE)),
            None
        );
        // Other grammars from foreign `su` (session lines) stay no signal.
        assert_eq!(
            classify(&process_line(
                uid,
                Some(SU_EXE),
                "pam_unix(su:session): session opened for user sooshost(uid=1000) by (uid=1001)",
                T,
            )),
            None
        );
    }
    // The owner's and root's own lines are unchanged.
    assert_eq!(
        classify(&pam_unix_line("su", OWNER_UID, Some(SU_EXE), "guest", T)),
        root_failure(AccountClass::Other)
    );
    // Wrong transport or facility still fails the common gate.
    assert_eq!(
        classify(
            &pam_unix_line("su", OTHER_UID, Some(SU_EXE), OWNER, T)
                .with_str("_TRANSPORT", "journal")
        ),
        None
    );
}

// ---------------------------------------------------------------------------------------
// RJA6 — the live floor, the acknowledgement bounds and the push rule
// ---------------------------------------------------------------------------------------

/// RJA6 (#589 b): the live floor starts at the service start, is lowered to `now - 300 s`
/// by a record time below it (again by a second backward step), and never rises.
#[test]
fn test_rja6_live_floor_follows_backward_steps_only() {
    let started = T + 1_000 * S;
    let mut b = AlertBook::new(0, epoch(), started);
    assert_eq!(b.live_floor_us(), started);
    b.observe_clock(started + 3_600 * S);
    assert_eq!(b.live_floor_us(), started, "a forward step never raises it");
    b.observe_clock(started);
    assert_eq!(b.live_floor_us(), started, "equal is not a backward step");
    let back = started - 3_600 * S;
    b.observe_clock(back);
    assert_eq!(b.live_floor_us(), back - AGE_US);
    assert_eq!(b.started_us(), started, "the start itself is unchanged");
    b.observe_clock(back + 10 * S);
    assert_eq!(b.live_floor_us(), back - AGE_US, "still never rises");
    let back2 = back - 7_200 * S;
    b.observe_clock(back2);
    assert_eq!(
        b.live_floor_us(),
        back2 - AGE_US,
        "a second step lowers it again"
    );
    b.observe_clock(0);
    assert_eq!(b.live_floor_us(), 0, "saturating");
}

/// RJA6 (#589): rule R (discard of covered replays) uses the live floor: after a backward
/// step, an attempt at or below a future marker but after the lowered floor is kept.
#[test]
fn test_rja6_rule_r_uses_the_live_floor() {
    let started = T + 1_000 * S;
    let marker = started - S;
    let mut b = AlertBook::new(marker, epoch(), started);
    assert_eq!(
        b.record(wrong(started - 10 * S)).unwrap(),
        Recorded::Discarded
    );
    let now = started - 3_600 * S;
    b.observe_clock(now);
    let mut b2 = AlertBook::new(marker, epoch(), started);
    b2.observe_clock(now);
    assert_eq!(
        b2.record(wrong(now - 10 * S)).unwrap(),
        Recorded::Kept,
        "after the floor: shown"
    );
    assert_eq!(
        b2.record(wrong(now - AGE_US - 10 * S)).unwrap(),
        Recorded::Discarded,
        "below the floor and covered: discarded"
    );
}

/// RJA6 (#589 a): `bound_acknowledged_to` caps the acknowledged high water (and therefore
/// the marker) at `now`; a smaller high water is unchanged.
#[test]
fn test_rja6_acknowledged_high_water_is_bounded_by_now() {
    let started = T + 1_000 * S;
    let mut b = AlertBook::new(0, epoch(), started);
    let future = started + 6 * 3_600 * S;
    b.record(wrong(future)).unwrap();
    b.acknowledge(epoch(), 1).unwrap();
    assert_eq!(
        b.marker(None),
        future,
        "today: the journal time of the record"
    );
    b.bound_acknowledged_to(started + 10 * S);
    assert_eq!(b.marker(None), started + 10 * S);
    b.bound_acknowledged_to(started + 3_600 * S);
    assert_eq!(b.marker(None), started + 10 * S, "never raised");
    let mut c = AlertBook::new(0, epoch(), started);
    c.record(wrong(started + S)).unwrap();
    c.acknowledge(epoch(), 1).unwrap();
    c.bound_acknowledged_to(started + 10 * S);
    assert_eq!(
        c.marker(None),
        started + S,
        "a past high water is unchanged"
    );
}

/// RJA6 (#588 c): before the first catch-up `is_pushable` is exactly `is_live`; after it,
/// an attempt at or after the floor is pushable whatever its age, one before it never.
#[test]
fn test_rja6_is_pushable_truth_table() {
    let floor = T;
    for (at, now) in [
        (floor - 1, floor),
        (floor, floor),
        (floor, floor + AGE_US),
        (floor, floor + AGE_US + 1),
        (floor + 10 * S, floor),
        (0, floor),
        (floor + 5, floor + 3 * 3_600 * S),
    ] {
        assert_eq!(
            is_pushable(at, floor, now, false),
            is_live(at, floor, now),
            "before catch-up: {at} {now}"
        );
    }
    assert!(is_pushable(floor, floor, floor + AGE_US + 1, true));
    assert!(is_pushable(floor + 5, floor, floor + 24 * 3_600 * S, true));
    assert!(
        is_pushable(floor + 10 * S, floor, floor, true),
        "ahead of now"
    );
    assert!(
        !is_pushable(floor - 1, floor, floor, true),
        "before the floor"
    );
    assert!(!is_pushable(0, floor, floor + AGE_US + 1, true));
}

/// RJA6: the caught-up flag starts false and is set once.
#[test]
fn test_rja6_caught_up_flag() {
    let mut b = AlertBook::new(0, epoch(), T);
    assert!(!b.caught_up());
    b.mark_caught_up();
    assert!(b.caught_up());
    b.mark_caught_up();
    assert!(b.caught_up());
}

/// RJA4 constants: the lag threshold sits between the idle tick and the push age bound.
#[test]
fn test_rja4_lag_threshold_constant() {
    assert_eq!(JOURNAL_LAG_MAX_MS, 60_000);
    assert!(JOURNAL_LAG_MAX_MS > JOURNAL_IDLE_TICK_MS);
    assert!(JOURNAL_LAG_MAX_MS < PUSH_MAX_ATTEMPT_AGE_MS);
}

// ---------------------------------------------------------------------------------------
// RJA9 — lock-screen paths
// ---------------------------------------------------------------------------------------

/// RJA9 (#590): a configured symlink, `//` or `/./` form resolves to the canonical regular
/// file, which is trusted next to the raw entry; a canonical entry is not repeated; a
/// missing path stays as configured; a directory is not resolved; at most
/// `MAX_LOCK_SCREEN_PROGRAMS` entries are read.
#[test]
fn test_rja9_resolve_lock_screen_programs() {
    let dir = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(dir.path()).unwrap();
    let target = base.join("swaylock-plugin");
    fs::write(&target, b"#!/bin/false\n").unwrap();
    let link = base.join("link-to-locker");
    symlink(&target, &link).unwrap();
    let target_s = target.to_str().unwrap().to_string();
    let link_s = link.to_str().unwrap().to_string();
    let base_s = base.to_str().unwrap().to_string();
    let double = format!("{base_s}//swaylock-plugin");
    let dot = format!("{base_s}/./swaylock-plugin");
    let missing = format!("{base_s}/missing-locker");

    assert_eq!(
        resolve_lock_screen_programs(std::slice::from_ref(&target_s)),
        vec![target_s.clone()],
        "canonical: not repeated"
    );
    assert_eq!(
        resolve_lock_screen_programs(std::slice::from_ref(&link_s)),
        vec![link_s.clone(), target_s.clone()]
    );
    assert_eq!(
        resolve_lock_screen_programs(std::slice::from_ref(&double)),
        vec![double.clone(), target_s.clone()]
    );
    assert_eq!(
        resolve_lock_screen_programs(std::slice::from_ref(&dot)),
        vec![dot.clone(), target_s.clone()]
    );
    assert_eq!(
        resolve_lock_screen_programs(std::slice::from_ref(&missing)),
        vec![missing.clone()]
    );
    assert_eq!(
        resolve_lock_screen_programs(std::slice::from_ref(&base_s)),
        vec![base_s.clone()],
        "a directory is not a lock-screen program"
    );
    let many: Vec<String> = (0..MAX_LOCK_SCREEN_PROGRAMS + 2)
        .map(|_| link_s.clone())
        .collect();
    assert!(resolve_lock_screen_programs(&many).len() <= 2 * MAX_LOCK_SCREEN_PROGRAMS);
    assert!(resolve_lock_screen_programs(&[]).is_empty());
}

/// RJA9 (#590): coverage is `monitored` only for an entry that is a regular file and equal
/// to its canonical path; a symlink, `//`, `/./`, a missing path or a directory alone is
/// `not_configured`.
#[test]
fn test_rja9_lock_screen_coverage_needs_a_canonical_regular_file() {
    let dir = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(dir.path()).unwrap();
    let target = base.join("swaylock-plugin");
    fs::write(&target, b"#!/bin/false\n").unwrap();
    let link = base.join("link-to-locker");
    symlink(&target, &link).unwrap();
    let base_s = base.to_str().unwrap().to_string();
    let target_s = target.to_str().unwrap().to_string();
    let link_s = link.to_str().unwrap().to_string();
    for alone in [
        link_s.clone(),
        format!("{base_s}//swaylock-plugin"),
        format!("{base_s}/./swaylock-plugin"),
        format!("{base_s}/missing-locker"),
        base_s.clone(),
    ] {
        assert_eq!(
            lock_screen_coverage(std::slice::from_ref(&alone)),
            LockScreenCoverage::NotConfigured,
            "{alone}"
        );
    }
    assert_eq!(
        lock_screen_coverage(std::slice::from_ref(&target_s)),
        LockScreenCoverage::Monitored
    );
    assert_eq!(
        lock_screen_coverage(&resolve_lock_screen_programs(&[link_s])),
        LockScreenCoverage::Monitored,
        "the resolved list of a symlink is monitored"
    );
    assert_eq!(lock_screen_coverage(&[]), LockScreenCoverage::NotConfigured);
}
