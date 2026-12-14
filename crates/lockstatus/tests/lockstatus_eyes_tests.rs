//! Contract of `soos-lockstatus --watch --eyes` at the library level (GitHub #840, architect
//! spec `AI/architect_spec_lock_eyes.md` §4.1 and §9.1; matrix LEY4, LEY16): the additive
//! `watch_with_eyes` writes the `eyes` key last (0 or the density), reads the setting on its own
//! 500 ms deadline whatever `--alarm`, the interval or the daemon back-off, writes one line per
//! change of the key tuple (an `eyes` change alone included), never adds a daemon poll, and
//! never polls the daemon while `eyes` reads 0. `WatchOptions` and `watch_with_options` are
//! unchanged (their tests are not edited).
//!
//! Pure tests on a fake clock and a scripted daemon; no file and no socket.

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

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use soos_lockstatus::poll::{watch_with_eyes, EyesWatchOptions, ViewSource, WatchClock};
use soos_lockstatus::view::{LockView, ViewState};
use soos_lockstatus::MAX_EYES_JSON_LINE_BYTES;

/// The setting re-read period of spec §4.1.
const TICK_MS: u64 = 500;
/// Guard against a loop that never sleeps.
const MAX_ITERATIONS: usize = 100_000;

type Now = Rc<Cell<u64>>;

struct FakeClock {
    now: Now,
    sleeps: Rc<RefCell<Vec<u64>>>,
}

impl WatchClock for FakeClock {
    fn now_ms(&self) -> u64 {
        self.now.get()
    }

    fn sleep(&mut self, duration: Duration) {
        let ms = u64::try_from(duration.as_millis()).unwrap();
        self.sleeps.borrow_mut().push(ms);
        self.now.set(self.now.get() + ms);
    }
}

/// Scripted daemon: the i-th poll returns `views[min(i, last)]` after `delays[min(i, last)]`,
/// and records the fake time of every poll.
struct Script {
    now: Now,
    views: Vec<LockView>,
    delays: Vec<u64>,
    polls: Vec<u64>,
}

impl ViewSource for Script {
    fn poll(&mut self) -> (LockView, Duration) {
        let i = self.polls.len();
        self.polls.push(self.now.get());
        let view = self.views[i.min(self.views.len() - 1)];
        let delay = self.delays[i.min(self.delays.len() - 1)];
        (view, Duration::from_millis(delay))
    }
}

/// A writer that stamps every complete line with the fake time of its newline.
struct Lines {
    now: Now,
    partial: Vec<u8>,
    lines: Rc<RefCell<Vec<(u64, String)>>>,
}

impl std::io::Write for Lines {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        for &b in buf {
            if b == b'\n' {
                let line = String::from_utf8(std::mem::take(&mut self.partial)).unwrap();
                self.lines.borrow_mut().push((self.now.get(), line));
            } else {
                self.partial.push(b);
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct Run {
    /// (fake time of the newline, line without the newline).
    lines: Vec<(u64, String)>,
    polls: Vec<u64>,
    sleeps: Vec<u64>,
    alarm_reads: Vec<u64>,
    eyes_reads: Vec<u64>,
}

impl Run {
    fn texts(&self) -> Vec<&str> {
        self.lines.iter().map(|(_, l)| l.as_str()).collect()
    }
}

struct Plan<'a> {
    views: Vec<LockView>,
    delays: Vec<u64>,
    options: EyesWatchOptions,
    alarm_at: &'a dyn Fn(u64) -> bool,
    eyes_at: &'a dyn Fn(u64) -> u16,
    end_ms: u64,
}

fn run(plan: Plan<'_>) -> Run {
    let now: Now = Rc::new(Cell::new(0));
    let sleeps = Rc::new(RefCell::new(Vec::new()));
    let mut clock = FakeClock {
        now: Rc::clone(&now),
        sleeps: Rc::clone(&sleeps),
    };
    let mut source = Script {
        now: Rc::clone(&now),
        views: plan.views,
        delays: plan.delays,
        polls: Vec::new(),
    };
    let lines = Rc::new(RefCell::new(Vec::new()));
    let mut out = Lines {
        now: Rc::clone(&now),
        partial: Vec::new(),
        lines: Rc::clone(&lines),
    };
    let alarm_reads = RefCell::new(Vec::new());
    let eyes_reads = Rc::new(RefCell::new(Vec::new()));
    let iterations = Cell::new(0_usize);
    let end_ms = plan.end_ms;
    let keep_running = || {
        iterations.set(iterations.get() + 1);
        assert!(
            iterations.get() < MAX_ITERATIONS,
            "the watch loop spins without sleeping"
        );
        now.get() < end_ms
    };
    let alarm_at = plan.alarm_at;
    let alarm = || {
        let t = now.get();
        alarm_reads.borrow_mut().push(t);
        alarm_at(t)
    };
    let eyes_at = plan.eyes_at;
    let eyes_now = Rc::clone(&now);
    let eyes_log = Rc::clone(&eyes_reads);
    let mut eyes = move || {
        let t = eyes_now.get();
        eyes_log.borrow_mut().push(t);
        eyes_at(t)
    };
    watch_with_eyes(
        &mut source,
        &mut out,
        &keep_running,
        plan.options,
        &alarm,
        &mut eyes,
        &mut clock,
    )
    .unwrap();
    assert!(out.partial.is_empty(), "every line ends with a newline");
    let lines = lines.borrow().clone();
    for (_, line) in &lines {
        assert!(
            line.len() < MAX_EYES_JSON_LINE_BYTES,
            "line {line:?} with its newline exceeds MAX_EYES_JSON_LINE_BYTES"
        );
    }
    let sleeps = sleeps.borrow().clone();
    let alarm_reads = alarm_reads.borrow().clone();
    let eyes_reads = eyes_reads.borrow().clone();
    Run {
        lines,
        polls: source.polls,
        sleeps,
        alarm_reads,
        eyes_reads,
    }
}

const fn opts(remote_view: bool, alarm: bool) -> EyesWatchOptions {
    EyesWatchOptions { remote_view, alarm }
}

const SCANNING_7: LockView = LockView {
    state: ViewState::Scanning,
    sequence: 7,
    remote_view: true,
};

const IDLE_1: LockView = LockView {
    state: ViewState::Idle,
    sequence: 1,
    remote_view: false,
};

/// LEY4: the constants of §4.1.
#[test]
fn test_ley4_eyes_constants() {
    assert_eq!(MAX_EYES_JSON_LINE_BYTES, 160);
    assert_eq!(soos_lock_eyes::EYES_WATCH_POLL_MS, TICK_MS);
    assert_eq!(
        soos_lockstatus::args::EYES_OUTSIDE_WATCH,
        "--eyes is accepted only with --watch"
    );
}

/// LEY4: every flag combination and every `eyes` value: key order `state`, `available`,
/// `sequence`, [`remote_view`], [`alarm`], `eyes`; while `eyes` is 0 the line is the
/// unavailable view (no daemon poll), with `alarm` still read from its closure.
#[test]
fn test_ley4_eyes_key_last_and_values() {
    for remote_view in [false, true] {
        for alarm in [false, true] {
            for value in [0_u16, 124, 160, 200] {
                let eyes_at = move |_: u64| value;
                let r = run(Plan {
                    views: vec![SCANNING_7],
                    delays: vec![500],
                    options: opts(remote_view, alarm),
                    alarm_at: &|_| true,
                    eyes_at: &eyes_at,
                    end_ms: 1200,
                });
                let mut expected = if value == 0 {
                    String::from(r#"{"state":"idle","available":false,"sequence":0"#)
                } else {
                    String::from(r#"{"state":"scanning","available":true,"sequence":7"#)
                };
                if remote_view {
                    expected.push_str(if value == 0 {
                        r#","remote_view":false"#
                    } else {
                        r#","remote_view":true"#
                    });
                }
                if alarm {
                    expected.push_str(r#","alarm":true"#);
                }
                expected.push_str(&format!(r#","eyes":{value}}}"#));
                assert_eq!(
                    r.texts(),
                    [expected.as_str()],
                    "remote_view {remote_view}, alarm {alarm}, eyes {value}"
                );
                if value == 0 {
                    assert!(r.polls.is_empty(), "no daemon poll while off");
                } else {
                    assert!(!r.polls.is_empty());
                }
                if !alarm {
                    assert!(r.alarm_reads.is_empty(), "no alarm read without --alarm");
                }
            }
        }
    }
}

/// LEY4: the worst case is 123 bytes with the newline and fits the bound; the longest real
/// line fits too.
#[test]
fn test_ley4_eyes_line_bound() {
    let worst = r#"{"state":"awaiting_intent","available":false,"sequence":18446744073709551615,"remote_view":false,"alarm":false,"eyes":200}"#;
    assert_eq!(worst.len() + 1, 123);
    assert!(worst.len() < MAX_EYES_JSON_LINE_BYTES);
    let longest = LockView {
        state: ViewState::AwaitingIntent,
        sequence: u64::MAX,
        remote_view: false,
    };
    let r = run(Plan {
        views: vec![longest],
        delays: vec![500],
        options: opts(true, true),
        alarm_at: &|_| false,
        eyes_at: &|_| 200,
        end_ms: 600,
    });
    assert_eq!(
        r.texts(),
        [
            r#"{"state":"awaiting_intent","available":true,"sequence":18446744073709551615,"remote_view":false,"alarm":false,"eyes":200}"#
        ]
    );
}

/// LEY4: a change of `eyes` alone writes exactly one line within 500 ms; a stable setting
/// writes nothing more; the daemon is polled at the same times as with a constant setting
/// (no extra daemon poll).
#[test]
fn test_ley4_setting_change_alone_writes_one_line() {
    let delays = vec![1000, 2000, 4000, 4000];
    let eyes_at = |t: u64| match t {
        0..2200 => 124,
        2200..5200 => 160,
        _ => 200,
    };
    let changing = run(Plan {
        views: vec![IDLE_1],
        delays: delays.clone(),
        options: opts(false, false),
        alarm_at: &|_| false,
        eyes_at: &eyes_at,
        end_ms: 11_500,
    });
    assert_eq!(
        changing.texts(),
        [
            r#"{"state":"idle","available":true,"sequence":1,"eyes":124}"#,
            r#"{"state":"idle","available":true,"sequence":1,"eyes":160}"#,
            r#"{"state":"idle","available":true,"sequence":1,"eyes":200}"#,
        ]
    );
    let at = |i: usize| changing.lines[i].0;
    assert!(
        (2200..=2200 + TICK_MS).contains(&at(1)),
        "160 written at {}",
        at(1)
    );
    assert!(
        (5200..=5200 + TICK_MS).contains(&at(2)),
        "200 written at {}",
        at(2)
    );
    let constant = run(Plan {
        views: vec![IDLE_1],
        delays,
        options: opts(false, false),
        alarm_at: &|_| false,
        eyes_at: &|_| 124,
        end_ms: 11_500,
    });
    assert_eq!(constant.polls, [0, 1000, 3000, 7000, 11_000]);
    assert_eq!(
        changing.polls, constant.polls,
        "no extra daemon poll for an eyes change"
    );
    assert_eq!(
        constant.texts(),
        [r#"{"state":"idle","available":true,"sequence":1,"eyes":124}"#]
    );
}

/// LEY4: without `--alarm`, with `--interval-ms 2000` and the daemon in a 4 s back-off, the
/// setting is still read every 500 ms and an `eyes` change is written within 500 ms.
#[test]
fn test_ley4_eyes_tick_without_alarm_flag() {
    let r = run(Plan {
        views: vec![IDLE_1, LockView::UNAVAILABLE],
        delays: vec![2000, 4000],
        options: opts(false, false),
        alarm_at: &|_| true,
        eyes_at: &|t| if t < 2300 { 124 } else { 200 },
        end_ms: 9000,
    });
    assert!(r.alarm_reads.is_empty(), "no alarm read without --alarm");
    assert_eq!(r.polls, [0, 2000, 6000], "the daemon cadence is unchanged");
    let line = r
        .lines
        .iter()
        .find(|(_, l)| l.ends_with(r#","eyes":200}"#))
        .unwrap_or_else(|| panic!("no eyes 200 line: {:?}", r.lines));
    assert!(
        (2300..=2300 + TICK_MS).contains(&line.0),
        "the change at 2300 ms is written at {} ms",
        line.0
    );
    assert_eq!(
        r.eyes_reads.first(),
        Some(&0),
        "the setting is read at the start"
    );
    for pair in r.eyes_reads.windows(2) {
        assert!(
            pair[1] - pair[0] <= TICK_MS,
            "setting reads at {} and {}",
            pair[0],
            pair[1]
        );
    }
    for s in &r.sleeps {
        assert!(*s <= TICK_MS, "sleep of {s} ms with --eyes");
    }
}

/// LEY4: while `eyes` is 0 the daemon is never polled (the unavailable view is written, with
/// `alarm` from its closure); polling starts on the first tick that reads a density and stops
/// on the first tick that reads 0. The setting and the alarm are read once per 500 ms tick,
/// never in a busy loop.
#[test]
fn test_ley4_no_daemon_poll_while_off() {
    let scanning = LockView {
        state: ViewState::Scanning,
        sequence: 5,
        remote_view: false,
    };
    let r = run(Plan {
        views: vec![scanning],
        delays: vec![500],
        options: opts(true, true),
        alarm_at: &|_| true,
        eyes_at: &|t| if (3000..8000).contains(&t) { 124 } else { 0 },
        end_ms: 12_000,
    });
    assert_eq!(
        r.texts(),
        [
            r#"{"state":"idle","available":false,"sequence":0,"remote_view":false,"alarm":true,"eyes":0}"#,
            r#"{"state":"scanning","available":true,"sequence":5,"remote_view":false,"alarm":true,"eyes":124}"#,
            r#"{"state":"idle","available":false,"sequence":0,"remote_view":false,"alarm":true,"eyes":0}"#,
        ]
    );
    assert!(!r.polls.is_empty(), "the daemon is polled while on");
    let first = r.polls[0];
    assert!(
        (3000..=3000 + TICK_MS).contains(&first),
        "polling starts at the first tick reading a density, got {first}"
    );
    let last = *r.polls.last().unwrap();
    assert!(
        last < 8000 + TICK_MS,
        "polling stops at the first tick reading 0, last poll at {last}"
    );
    assert!(
        r.polls.len() >= 8,
        "polled every 500 ms while on: {:?}",
        r.polls
    );
    for reads in [&r.eyes_reads, &r.alarm_reads] {
        assert!(
            (23..=26).contains(&reads.len()),
            "one read per 500 ms tick over 12 s, got {}: {reads:?}",
            reads.len()
        );
    }
}

/// LEY4: the first write error ends the loop and is returned.
#[test]
fn test_ley4_watch_with_eyes_returns_the_write_error() {
    struct Broken;
    impl std::io::Write for Broken {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let now: Now = Rc::new(Cell::new(0));
    let mut clock = FakeClock {
        now: Rc::clone(&now),
        sleeps: Rc::new(RefCell::new(Vec::new())),
    };
    let mut source = Script {
        now: Rc::clone(&now),
        views: vec![IDLE_1],
        delays: vec![500],
        polls: Vec::new(),
    };
    let err = watch_with_eyes(
        &mut source,
        &mut Broken,
        &|| now.get() < 5000,
        opts(false, false),
        &|| false,
        &mut || 124,
        &mut clock,
    )
    .expect_err("a broken pipe ends the loop");
    assert_eq!(err.kind(), std::io::ErrorKind::BrokenPipe);
}

/// LEY16: the feed bound of the JS core (`MAX_FEED_LINE`) is `MAX_EYES_JSON_LINE_BYTES`.
#[test]
fn test_ley16_feed_line_bound_shared_with_js() {
    let constants = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packaging/quickshell/SoosLockEyes/core/constants.mjs");
    let text = std::fs::read_to_string(&constants)
        .unwrap_or_else(|e| panic!("read {}: {e}", constants.display()));
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let pinned = format!("exportconstMAX_FEED_LINE={MAX_EYES_JSON_LINE_BYTES};");
    assert!(
        MAX_EYES_JSON_LINE_BYTES == 160 && compact.contains(&pinned),
        "core/constants.mjs must export MAX_FEED_LINE = {MAX_EYES_JSON_LINE_BYTES} (160)"
    );
}
