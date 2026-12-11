//! Single lock-screen typo fixture (GitHub #743, architect spec
//! `AI/architect_spec_intruder_alarm.md` §1a.5 test 4, findings F6 and R4; matrix ITA4).
//!
//! **Characterization and regression test.** It may pass against today's `Correlator`, which
//! the spec declares and allows. It pins the owner host's three-line pattern of one wrong
//! password on the quickshell lock screen (spec fact F-c) so that a later correlator change
//! cannot double-count it or reclassify it:
//!
//! 1. `pam_unix(hyprlock:auth): authentication failure; …` with `_UID=1000` and the
//!    quickshell store `_EXE`;
//! 2. `password check failed for user (…)` from `unix_chkpwd` with `_UID=0`, no `_EXE`, no
//!    `_COMM`;
//! 3. the same message with `_UID=1000`, `_COMM=unix_chkpwd`, no `_EXE`.
//!
//! The lines go through the production pipeline of one follower line (`parse_entry`,
//! `classify_entry`, `Correlator::push`, `Correlator::expire` with the newest journal time),
//! then idle ticks past `PAIR_WINDOW_US` (`Correlator::expire` with the wall clock).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

#[path = "common/journal.rs"]
mod journal;

use journal::*;
use soos_remote::alerts::{Attempt, AttemptKind, Correlator};
use soos_remote::journal::{
    classify_entry, parse_entry, AccountClass, OwnerLogin, SourceClass, TrustContext,
};
use soos_remote::{JOURNAL_IDLE_TICK_MS, PAIR_WINDOW_US};

/// The quickshell executable of the owner's lock screen (a store path; the hash changes with
/// every upgrade).
const QUICKSHELL_EXE: &str =
    "/nix/store/0123456789abcdfghijklmnpqrsvwxyz-quickshell-wrapped-0.3.1/bin/.quickshell-wrapped";
/// Journal time of the first line.
const T0_US: u64 = 1_700_000_000_000_000;

fn context(lock_screen_programs: Vec<String>) -> TrustContext {
    TrustContext {
        owner_uid: OWNER_UID,
        owner_login: OwnerLogin::parse(OWNER).unwrap(),
        lock_screen_programs,
    }
}

/// The three F-c lines of one wrong password, in journal order.
fn typo_lines() -> [JLine; 3] {
    [
        pam_unix_line("hyprlock", OWNER_UID, Some(QUICKSHELL_EXE), OWNER, T0_US),
        chkpwd_line(0, OWNER, T0_US + 300).without("_COMM"),
        chkpwd_line(OWNER_UID, OWNER, T0_US + 600),
    ]
}

/// The six orders of three items.
const ORDERS: [[usize; 3]; 6] = [
    [0, 1, 2],
    [0, 2, 1],
    [1, 0, 2],
    [1, 2, 0],
    [2, 0, 1],
    [2, 1, 0],
];

/// Feeds `lines` like the follower does, then idle ticks past the pairing window; returns
/// every attempt produced.
fn run(ctx: &TrustContext, lines: &[&JLine]) -> Vec<Attempt> {
    let mut correlator = Correlator::new();
    let mut attempts = Vec::new();
    let mut newest_us = 0;
    for line in lines {
        let entry = parse_entry(&line.bytes()).expect("fixture line parses");
        newest_us = newest_us.max(entry.realtime_us);
        if let Some(signal) = classify_entry(&entry, ctx) {
            attempts.extend(correlator.push(signal));
        }
        attempts.extend(correlator.expire(newest_us));
    }
    let tick_us = JOURNAL_IDLE_TICK_MS * 1000;
    let mut now_us = newest_us;
    while now_us <= newest_us + 2 * PAIR_WINDOW_US + tick_us {
        now_us += tick_us;
        attempts.extend(correlator.expire(now_us));
    }
    assert_eq!(
        correlator.oldest_pending_us(),
        None,
        "nothing left pending after the idle ticks"
    );
    attempts
}

fn lock_screen(attempts: &[Attempt]) -> Vec<Attempt> {
    attempts
        .iter()
        .copied()
        .filter(|a| a.class == SourceClass::LockScreen)
        .collect()
}

/// Every attempt that is not the lock-screen one is the root-side check resolved to `Other`
/// (at most one of them).
fn assert_rest_is_root_side_other(attempts: &[Attempt], what: &str) {
    let rest: Vec<&Attempt> = attempts
        .iter()
        .filter(|a| a.class != SourceClass::LockScreen)
        .collect();
    assert!(
        rest.len() <= 1,
        "{what}: at most the root-side check besides the lock-screen attempt: {attempts:?}"
    );
    for attempt in rest {
        assert_eq!(
            (attempt.class, attempt.account, attempt.kind),
            (
                SourceClass::Other,
                AccountClass::Owner,
                AttemptKind::WrongPassword
            ),
            "{what}: the root-side check resolves to other or is absorbed: {attempts:?}"
        );
    }
}

/// ITA4: one typo in journal order is exactly one lock-screen wrong-password attempt; the
/// root-side `unix_chkpwd` check is never counted as lock screen.
#[test]
fn test_ita4_one_lock_screen_typo_is_one_lock_screen_attempt() {
    let ctx = context(vec![QUICKSHELL_EXE.to_string()]);
    let lines = typo_lines();
    let attempts = run(&ctx, &[&lines[0], &lines[1], &lines[2]]);
    let locked = lock_screen(&attempts);
    assert_eq!(
        locked.len(),
        1,
        "exactly one lock-screen attempt: {attempts:?}"
    );
    assert_eq!(locked[0].kind, AttemptKind::WrongPassword);
    assert_eq!(locked[0].account, AccountClass::Owner);
    assert_rest_is_root_side_other(&attempts, "journal order");
}

/// ITA4: the root-side check alone never yields a lock-screen attempt, even right after a
/// trusted lock-screen failure anchored the owner side.
#[test]
fn test_ita4_root_side_check_is_never_lock_screen() {
    let ctx = context(vec![QUICKSHELL_EXE.to_string()]);
    let lines = typo_lines();
    let root_only = run(&ctx, &[&lines[1]]);
    assert!(lock_screen(&root_only).is_empty(), "{root_only:?}");
    assert_rest_is_root_side_other(&root_only, "root-side check alone");
    let with_anchor = run(&ctx, &[&lines[0], &lines[2], &lines[1]]);
    assert_eq!(lock_screen(&with_anchor).len(), 1, "{with_anchor:?}");
    assert_rest_is_root_side_other(&with_anchor, "root-side check after an owner anchor");
}

/// ITA4: the three lines in each of the 6 orders still give exactly one lock-screen attempt.
#[test]
fn test_ita4_every_line_order_gives_one_lock_screen_attempt() {
    let ctx = context(vec![QUICKSHELL_EXE.to_string()]);
    let lines = typo_lines();
    for order in ORDERS {
        let ordered: Vec<&JLine> = order.iter().map(|&i| &lines[i]).collect();
        let attempts = run(&ctx, &ordered);
        let locked = lock_screen(&attempts);
        assert_eq!(
            locked.len(),
            1,
            "order {order:?}: exactly one lock-screen attempt: {attempts:?}"
        );
        assert_eq!(
            locked[0].kind,
            AttemptKind::WrongPassword,
            "order {order:?}"
        );
        assert_rest_is_root_side_other(&attempts, &format!("order {order:?}"));
    }
}

/// ITA4: with the `_EXE` not listed in `lock_screen_programs`, no order gives a lock-screen
/// attempt.
#[test]
fn test_ita4_unlisted_exe_gives_no_lock_screen_attempt() {
    for programs in [
        Vec::new(),
        vec!["/etc/soos/lock-screen/quickshell".to_string()],
        vec![QUICKSHELL_EXE.replace("0.3.1", "0.3.2")],
    ] {
        let ctx = context(programs.clone());
        let lines = typo_lines();
        for order in ORDERS {
            let ordered: Vec<&JLine> = order.iter().map(|&i| &lines[i]).collect();
            let attempts = run(&ctx, &ordered);
            assert!(
                lock_screen(&attempts).is_empty(),
                "programs {programs:?}, order {order:?}: {attempts:?}"
            );
            assert_rest_is_root_side_other(&attempts, &format!("unlisted, order {order:?}"));
        }
    }
}
