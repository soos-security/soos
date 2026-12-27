//! Contract of the lock and unlock history (GitHub #921, spec
//! `AI/architect_spec_phone_activity.md` section 3, matrix ACT1 to ACT5). Every clock is passed by
//! the test: no real time, no session.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite uses direct assertions, unwrap and plain arithmetic"
)]

use proptest::prelude::*;
use soos_activity::{
    Grant, History, Method, Sample, Seen, State, View, CONFIRM_MS, GRANT_AGE_MAX_MS, MAX_EVENTS,
    READ_INTERVAL_MS, RETENTION_MS, SLEEP_MIN_MS, WATCH_GAP_MAX_MS,
};

/// Wall time at boot.
const WALL: u64 = 1_798_000_000_000;
const S: &str = "2";

/// A history with its two clocks. Times are boot milliseconds.
struct Pc {
    history: History,
    boot: u64,
    mono: u64,
}

impl Pc {
    fn new() -> Self {
        Self {
            history: History::default(),
            boot: 1_000_000,
            mono: 1_000_000,
        }
    }

    /// Time passes awake, then a reading.
    fn after(&mut self, ms: u64, seen: Seen<'_>) -> u64 {
        self.boot += ms;
        self.mono += ms;
        self.read(seen)
    }

    /// The PC sleeps, then a reading.
    fn sleep(&mut self, ms: u64, seen: Seen<'_>) -> u64 {
        self.boot += ms;
        self.read(seen)
    }

    fn read(&mut self, seen: Seen<'_>) -> u64 {
        self.history.observe(
            Sample {
                boot_ms: self.boot,
                mono_ms: self.mono,
            },
            seen,
        );
        self.boot
    }

    fn view(&self) -> View {
        self.history.view(self.boot, WALL + self.boot)
    }

    /// Method of the newest event.
    fn method(&self) -> Option<Method> {
        self.view().events[0].method
    }

    fn answer(&mut self, method: Method, boot_ms: u64) {
        self.history.answer(Grant { method, boot_ms });
    }

    fn own(&mut self, method: Method, boot_ms: u64) {
        self.history.note_own(Grant { method, boot_ms });
    }
}

const LOCKED: Seen<'static> = Seen::Locked(S);
const OPEN: Seen<'static> = Seen::Unlocked(S);

/// The limits that the page and the documents state.
#[test]
fn test_act4_limits() {
    assert_eq!(MAX_EVENTS, 64);
    assert_eq!(RETENTION_MS, 24 * 3_600_000);
    assert_eq!(READ_INTERVAL_MS, 5_000);
    assert_eq!(WATCH_GAP_MAX_MS, 20_000);
    assert_eq!(CONFIRM_MS, 5_000);
    assert_eq!(GRANT_AGE_MAX_MS, 10_000);
    assert_eq!(SLEEP_MIN_MS, 1_000);
}

fn assert_empty(view: &View, state: State, watching_since: Option<u64>) {
    assert_eq!(view.state, state);
    assert_eq!(view.since_unix_ms, None);
    assert_eq!(view.watching_since_unix_ms, watching_since);
    assert!(view.events.is_empty());
}

#[test]
fn test_act1_since_only_after_a_seen_change() {
    let mut pc = Pc::new();
    assert_empty(&pc.view(), State::NoSession, None);

    // The PC was already open: nobody saw the change.
    let start = pc.read(OPEN);
    assert_empty(&pc.view(), State::Unlocked, Some(WALL + start));
    let still_open = pc.after(READ_INTERVAL_MS, OPEN);
    assert_empty(&pc.view(), State::Unlocked, Some(WALL + start));
    assert!(!pc.history.take_question(), "no unlock was seen");

    pc.after(READ_INTERVAL_MS, LOCKED);
    let view = pc.view();
    assert_eq!(view.state, State::Locked);
    assert_eq!(view.since_unix_ms, Some(WALL + still_open));
    assert_eq!(view.watching_since_unix_ms, Some(WALL + start));
    assert_eq!(view.events.len(), 1);
    assert!(view.events[0].locked);
    assert_eq!(view.events[0].method, None);
    assert!(!pc.history.take_question(), "a lock has no method to ask");

    let opened = pc.after(READ_INTERVAL_MS, OPEN);
    let view = pc.view();
    assert_eq!(view.state, State::Unlocked);
    assert_eq!(view.since_unix_ms, Some(WALL + opened));
    let kinds: Vec<bool> = view.events.iter().map(|e| e.locked).collect();
    assert_eq!(kinds, [false, true], "newest first");

    // The same for a PC that was locked at the first reading.
    let mut pc = Pc::new();
    let start = pc.read(LOCKED);
    assert_empty(&pc.view(), State::Locked, Some(WALL + start));
}

#[test]
fn test_act2_dates_clock_change_and_sleep() {
    // A lock is dated at the last reading that said "open".
    let mut pc = Pc::new();
    let open = pc.read(OPEN);
    let locked = pc.after(READ_INTERVAL_MS, LOCKED);
    assert_eq!(pc.view().since_unix_ms, Some(WALL + open));

    // An unlock is dated at its yes.
    let seen = pc.after(READ_INTERVAL_MS, OPEN);
    assert_eq!(pc.view().since_unix_ms, Some(WALL + seen));
    pc.answer(Method::Face, locked + 2_000);
    assert_eq!(pc.view().since_unix_ms, Some(WALL + locked + 2_000));

    // But never before a reading that still saw the PC locked.
    pc.after(READ_INTERVAL_MS, LOCKED);
    let yes = pc.boot + 1_000;
    let still_locked = pc.after(READ_INTERVAL_MS, LOCKED);
    pc.after(1_000, OPEN);
    pc.answer(Method::Tap, yes);
    assert_eq!(pc.method(), Some(Method::Tap));
    assert_eq!(pc.view().since_unix_ms, Some(WALL + still_locked));

    // The clock of the PC changes: every time moves with it.
    let before = pc.view();
    let after = pc.history.view(pc.boot, WALL + pc.boot + 3_600_000);
    assert_eq!(before.events.len(), 4);
    for (b, a) in before.events.iter().zip(&after.events) {
        assert_eq!(a.unix_ms, b.unix_ms + 3_600_000);
    }
    assert_eq!(
        after.watching_since_unix_ms,
        before.watching_since_unix_ms.map(|t| t + 3_600_000)
    );
    // A wall clock near zero never wraps.
    let zero = pc.history.view(pc.boot, 0);
    assert!(zero.events.iter().all(|e| e.unix_ms == 0));

    // Another state after a sleep: a lock is dated before the sleep, an unlock after it.
    let before_sleep = pc.boot;
    pc.sleep(3_600_000, LOCKED);
    assert_eq!(pc.view().since_unix_ms, Some(WALL + before_sleep));
    // Locked before and after a sleep: one period.
    pc.sleep(8 * 3_600_000, LOCKED);
    assert_eq!(pc.view().since_unix_ms, Some(WALL + before_sleep));
    assert_eq!(pc.view().events.len(), 5);
    let after_sleep = pc.sleep(3_600_000, OPEN);
    assert_eq!(pc.view().since_unix_ms, Some(WALL + after_sleep));
}

#[test]
fn test_act3_a_broken_watch_starts_again_empty() {
    let watched = || {
        let mut pc = Pc::new();
        pc.read(OPEN);
        pc.after(READ_INTERVAL_MS, LOCKED);
        pc.after(READ_INTERVAL_MS, OPEN);
        assert_eq!(pc.view().events.len(), 2);
        pc
    };

    // Missed readings are not a break up to the limit, the limit itself included.
    let mut pc = watched();
    pc.after(WATCH_GAP_MAX_MS, OPEN);
    assert_eq!(pc.view().events.len(), 2);

    // More than the limit, awake.
    let mut pc = watched();
    let again = pc.after(WATCH_GAP_MAX_MS + 1, LOCKED);
    assert_empty(&pc.view(), State::Locked, Some(WALL + again));

    // A clock that goes back.
    let mut pc = watched();
    pc.mono -= 1;
    let again = pc.sleep(1, OPEN);
    assert_empty(&pc.view(), State::Unlocked, Some(WALL + again));
    let mut pc = watched();
    pc.boot -= 1;
    pc.mono += 1;
    let again = pc.read(OPEN);
    assert_empty(&pc.view(), State::Unlocked, Some(WALL + again));

    // Open before and after a sleep: the PC may have locked itself for the sleep and been opened
    // before this reading, so nothing says that it stayed open.
    let mut pc = watched();
    pc.mono += 2_000;
    let again = pc.sleep(8 * 3_600_000, OPEN);
    assert_empty(&pc.view(), State::Unlocked, Some(WALL + again));
    // The two clocks are not read at the same instant: a small difference is not a sleep.
    let mut pc = watched();
    pc.sleep(SLEEP_MIN_MS, OPEN);
    assert_eq!(pc.view().events.len(), 2);
    pc.sleep(SLEEP_MIN_MS + 1, OPEN);
    assert!(pc.view().events.is_empty());

    // Nobody signed in.
    let mut pc = watched();
    pc.after(READ_INTERVAL_MS, Seen::NoSession);
    assert_empty(&pc.view(), State::NoSession, None);
    let again = pc.after(READ_INTERVAL_MS, LOCKED);
    assert_empty(&pc.view(), State::Locked, Some(WALL + again));

    // Another session of the account.
    let mut pc = watched();
    let again = pc.after(READ_INTERVAL_MS, Seen::Locked("3"));
    assert_empty(&pc.view(), State::Locked, Some(WALL + again));

    // A break forgets the open question and a waiting yes too.
    let mut pc = watched();
    let yes = pc.boot;
    pc.own(Method::Phone, yes + 1);
    pc.after(READ_INTERVAL_MS, Seen::Unlocked("3"));
    assert!(!pc.history.take_question());
    pc.answer(Method::Face, yes);
    assert_empty(&pc.view(), State::Unlocked, Some(WALL + pc.boot));
}

#[test]
fn test_act4_bounds_and_retention() {
    // The oldest leaves first.
    let mut pc = Pc::new();
    pc.read(OPEN);
    for _ in 0..MAX_EVENTS {
        pc.after(1_000, LOCKED);
        pc.after(1_000, OPEN);
    }
    let view = pc.view();
    assert_eq!(view.events.len(), MAX_EVENTS);
    assert!(!view.events[0].locked);
    assert_eq!(view.since_unix_ms, Some(WALL + pc.boot));

    // A period leaves 24 h after its end; the newest event never leaves.
    let mut pc = Pc::new();
    pc.read(OPEN);
    pc.after(1_000, LOCKED);
    let last_open = pc.after(1_000, OPEN);
    pc.after(1_000, LOCKED);
    assert_eq!(pc.view().events.len(), 3);
    pc.sleep(RETENTION_MS - 1_000, LOCKED);
    assert_eq!(pc.view().events.len(), 3, "ended exactly 24 h ago");
    pc.after(1, LOCKED);
    assert_eq!(pc.view().events.len(), 1);
    assert_eq!(pc.view().since_unix_ms, Some(WALL + last_open));
    pc.sleep(30 * RETENTION_MS, LOCKED);
    assert_eq!(pc.view().since_unix_ms, Some(WALL + last_open));
    // A period of several days stays 24 h after it ended.
    pc.after(1_000, OPEN);
    assert_eq!(pc.view().events.len(), 2);
}

/// Everything the caller can do, at random times.
#[derive(Clone, Debug)]
enum Step {
    Read { asleep: u64, awake: u64, seen: u8 },
    Own(u64),
    Ask(u64),
}

fn step() -> impl Strategy<Value = Step> {
    let asleep = prop_oneof![8 => Just(0_u64), 1 => 0..2 * RETENTION_MS];
    let awake = prop_oneof![8 => 0..=WATCH_GAP_MAX_MS, 1 => 0..3 * WATCH_GAP_MAX_MS];
    let seen = prop_oneof![9 => 0_u8..2, 1 => 2_u8..5];
    prop_oneof![
        6 => (asleep, awake, seen)
            .prop_map(|(asleep, awake, seen)| Step::Read { asleep, awake, seen }),
        1 => (0..30_000_u64).prop_map(Step::Own),
        1 => (0..30_000_u64).prop_map(Step::Ask),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// What the page relies on, after any sequence of readings and yeses (ACT1, ACT2, ACT4).
    #[test]
    fn test_act4_every_view_is_well_formed(steps in prop::collection::vec(step(), 1..400)) {
        let mut pc = Pc::new();
        for step in steps {
            match step {
                Step::Read { asleep, awake, seen } => {
                    pc.boot += asleep;
                    let seen = match seen {
                        0 => LOCKED,
                        1 => OPEN,
                        2 => Seen::NoSession,
                        3 => Seen::Locked("3"),
                        _ => Seen::Unlocked("3"),
                    };
                    pc.after(awake, seen);
                    let now = WALL + pc.boot;
                    let events = pc.view().events;
                    prop_assert!(
                        events.windows(2).all(|w| now - w[0].unix_ms <= RETENTION_MS),
                        "a period that ended over 24 h ago left"
                    );
                }
                Step::Own(age) => pc.own(Method::Phone, pc.boot - age),
                Step::Ask(age) => {
                    if pc.history.take_question() {
                        prop_assert!(!pc.history.take_question());
                        pc.answer(Method::Face, pc.boot - age);
                    }
                }
            }
            let view = pc.view();
            prop_assert!(view.events.len() <= MAX_EVENTS);
            prop_assert_eq!(view.since_unix_ms, view.events.first().map(|e| e.unix_ms));
            prop_assert_eq!(view.watching_since_unix_ms.is_none(), view.state == State::NoSession);
            if let Some(newest) = view.events.first() {
                prop_assert_eq!(newest.locked, view.state == State::Locked);
                prop_assert!(newest.unix_ms <= WALL + pc.boot);
            }
            for pair in view.events.windows(2) {
                prop_assert!(pair[0].locked != pair[1].locked, "events alternate");
                prop_assert!(pair[0].unix_ms >= pair[1].unix_ms, "dates never go backwards");
            }
            let oldest = view.events.last().map(|e| e.unix_ms);
            prop_assert!(oldest >= view.watching_since_unix_ms.filter(|_| oldest.is_some()));
            prop_assert!(view.events.iter().all(|e| !e.locked || e.method.is_none()));
        }
    }
}

/// Open, then locked at the first reading, then locked for `readings` more.
fn locked_pc(readings: u32) -> Pc {
    let mut pc = Pc::new();
    pc.read(OPEN);
    pc.after(READ_INTERVAL_MS, LOCKED);
    for _ in 0..readings {
        pc.after(READ_INTERVAL_MS, LOCKED);
    }
    pc
}

#[test]
fn test_act5_a_method_is_joined_only_in_its_window() {
    // The daemon's answer, asked once.
    let mut pc = locked_pc(3);
    let yes = pc.boot + 1_000;
    pc.after(READ_INTERVAL_MS, OPEN);
    assert_eq!(pc.method(), None);
    assert!(pc.history.take_question());
    assert!(!pc.history.take_question(), "one question per unlock");
    pc.answer(Method::Face, yes);
    assert_eq!(pc.method(), Some(Method::Face));
    // A second answer changes nothing.
    pc.answer(Method::Tap, yes);
    pc.own(Method::Phone, yes);
    assert_eq!(pc.method(), Some(Method::Face));

    // The same yes never names the next unlock.
    pc.after(1_000, LOCKED);
    pc.after(1_000, OPEN);
    pc.answer(Method::Face, yes);
    assert_eq!(pc.method(), None);

    // A yes at, or before, the first locked reading (`doas` just before a lock).
    let mut pc = locked_pc(0);
    let first_locked = pc.boot;
    pc.after(1_000, OPEN);
    pc.answer(Method::Face, first_locked);
    assert_eq!(pc.method(), None);
    pc.answer(Method::Face, first_locked + 1);
    assert_eq!(pc.method(), Some(Method::Face));

    // The same when the watch started on a locked PC: a yes given before nobody saw the lock.
    let mut pc = Pc::new();
    let first_locked = pc.read(LOCKED);
    pc.after(1_000, OPEN);
    pc.answer(Method::Face, first_locked - 1);
    pc.answer(Method::Face, first_locked);
    assert_eq!(pc.method(), None);
    pc.answer(Method::Face, first_locked + 1);
    assert_eq!(pc.method(), Some(Method::Face));

    // The age limit, on both sides; it does not grow after missed readings.
    let mut pc = locked_pc(3);
    let seen = pc.after(WATCH_GAP_MAX_MS, OPEN);
    pc.answer(Method::Arrival, seen - GRANT_AGE_MAX_MS - 1);
    assert_eq!(pc.method(), None, "ignored by the locker, or too old");
    pc.answer(Method::Arrival, seen - GRANT_AGE_MAX_MS);
    assert_eq!(pc.method(), Some(Method::Arrival));

    // A yes from after the reading that saw the PC open.
    let mut pc = locked_pc(3);
    let seen = pc.after(READ_INTERVAL_MS, OPEN);
    pc.answer(Method::Face, seen + 1);
    assert_eq!(pc.method(), None);
    pc.answer(Method::Face, seen);
    assert_eq!(pc.method(), Some(Method::Face));

    // A yes from before a sleep.
    let mut pc = locked_pc(3);
    let yes = pc.boot;
    pc.sleep(3_600_000, OPEN);
    pc.answer(Method::Face, yes);
    assert_eq!(pc.method(), None);

    // No unlock was seen, or the PC is locked again: nothing to name.
    let mut pc = locked_pc(3);
    pc.answer(Method::Face, pc.boot);
    pc.after(READ_INTERVAL_MS, OPEN);
    assert_eq!(pc.method(), None);
    let yes = pc.boot;
    pc.after(READ_INTERVAL_MS, LOCKED);
    assert!(!pc.history.take_question());
    pc.answer(Method::Face, yes);
    assert!(pc.view().events.iter().all(|e| e.method.is_none()));

    // An own yes known before the reading; the daemon is not asked.
    let mut pc = locked_pc(3);
    pc.own(Method::Phone, pc.boot + 1_000);
    pc.after(READ_INTERVAL_MS, OPEN);
    assert_eq!(pc.method(), Some(Method::Phone));
    assert!(!pc.history.take_question());
    // It is used up.
    pc.after(1_000, LOCKED);
    pc.after(1_000, OPEN);
    assert_eq!(pc.method(), None);

    // An own yes published after the reading.
    let mut pc = locked_pc(3);
    let yes = pc.boot + 1_000;
    pc.after(READ_INTERVAL_MS, OPEN);
    pc.own(Method::PhoneInternet, yes);
    assert_eq!(pc.method(), Some(Method::PhoneInternet));
    assert!(!pc.history.take_question());

    // An own yes that opened nothing never names an unlock made later.
    let mut pc = locked_pc(3);
    pc.own(Method::Phone, pc.boot);
    pc.after(READ_INTERVAL_MS, LOCKED);
    pc.after(READ_INTERVAL_MS, LOCKED);
    pc.after(READ_INTERVAL_MS, OPEN);
    assert_eq!(pc.method(), None);
    assert!(pc.history.take_question());
}

#[test]
fn test_act5_words_never_name_a_password() {
    let words = [
        (Method::Face, "face"),
        (Method::Arrival, "arrival"),
        (Method::Tap, "tap"),
        (Method::SecurityKey, "security_key"),
        (Method::UsbStick, "usb_stick"),
        (Method::Phone, "phone"),
        (Method::PhoneInternet, "phone_internet"),
    ];
    for (method, word) in words {
        assert_eq!(method.word(), word);
        assert!(!word.contains("pass"));
    }
}
