//! Contract tests of the lock and unlock history of the phone page in `soos-remote` (GitHub #921,
//! ADR 2026-12-26 "History of Locks and Unlocks in Memory", spec
//! `AI/architect_spec_phone_activity.md` sections 6 and 16, matrix ACT12-ACT16, ACT24, ACT25).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixListener;
use tokio::sync::Notify;
use tokio::time::Instant;

use soos_protocol::codec::encode;
use soos_protocol::message::{decode_client_message, ClientMessage};
use soos_protocol::types::{
    LastUnlockResponse, ReasonClass, Request, RequestKind, Response, UnlockGrant, UnlockMethod,
    Verdict, CURRENT_VERSION, LAST_UNLOCK_MARKER,
};
use soos_remote::config::parse_config_with_android;
use soos_remote::logind::SourceError;
use soos_remote::offline::{ClockSample, OfflineClock};
use soos_remote::routes::{is_funnel_public, requires_tailnet_session, Route};
use soos_remote::unlock_grant::{DaemonUnlockGrantClient, UnlockGrantError, UnlockGrantSource};
use soos_remote::unlock_history::{boot_pause, HistoryWiring, GRANT_PROBE_MS};
use soos_remote::{CAMERA_DAEMON_SERVICE, UNLOCK_FLOW_DEADLINE_MS, WEB_SESSION_IDLE_MS};

use crate::common::harness::*;
use crate::common::passkey::own_uid;

const IP: &str = "203.0.113.7";
const PATH: &str = "/api/activity";
/// Time between two readings (spec 6.2).
const READ_MS: u64 = 5_000;
/// Boot clock when a test starts.
const BOOT_0: u64 = 1_000_000;

type Answer = Result<Option<UnlockGrant>, UnlockGrantError>;

/// The daemon, scripted. It counts the questions.
struct Daemon {
    answer: Mutex<Answer>,
    calls: AtomicUsize,
    /// Never answers while set.
    stuck: Mutex<bool>,
}

impl Daemon {
    fn say(&self, answer: Answer) {
        *self.answer.lock().unwrap() = answer;
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl UnlockGrantSource for Daemon {
    fn last_unlock(&self) -> Pin<Box<dyn Future<Output = Answer> + Send + '_>> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if *self.stuck.lock().unwrap() {
                std::future::pending::<()>().await;
            }
            *self.answer.lock().unwrap()
        })
    }
}

/// The three clocks, on the paused tokio clock, plus the time slept.
struct Clock {
    start: Instant,
    slept_ms: AtomicU64,
}

impl Clock {
    fn boot_ms(&self) -> u64 {
        self.sample().unwrap().boot_ms
    }
}

impl OfflineClock for Clock {
    fn sample(&self) -> Option<ClockSample> {
        let mono = u64::try_from(self.start.elapsed().as_millis()).unwrap() + BOOT_0;
        let boot = mono + self.slept_ms.load(Ordering::SeqCst);
        Some(ClockSample {
            unix_ms: BASE_UNIX_MS + boot - BOOT_0,
            boot_ms: boot,
            mono_ms: mono,
        })
    }
}

struct Rig {
    h: Harness,
    daemon: Arc<Daemon>,
    clock: Arc<Clock>,
    wake: Arc<Notify>,
}

impl Rig {
    /// The history on, in a server with these options. The PC is open.
    async fn start(options: Options) -> Self {
        Self::start_with(options, Ok(None)).await
    }

    async fn start_with(options: Options, answer: Answer) -> Self {
        let daemon = Arc::new(Daemon {
            answer: Mutex::new(answer),
            calls: AtomicUsize::new(0),
            stuck: Mutex::new(false),
        });
        let clock = Arc::new(Clock {
            start: Instant::now(),
            slept_ms: AtomicU64::new(0),
        });
        let wake = Arc::new(Notify::new());
        let woken = Arc::clone(&wake);
        let h = Harness::start_with(Options {
            unlock_history: Some(HistoryWiring {
                grants: daemon.clone(),
                clock: clock.clone(),
                pause: Arc::new(move || {
                    let woken = Arc::clone(&woken);
                    Box::pin(async move {
                        tokio::select! {
                            () = tokio::time::sleep(ms(READ_MS)) => {}
                            () = woken.notified() => {}
                        }
                    })
                }),
            }),
            ..options
        })
        .await;
        Self {
            h,
            daemon,
            clock,
            wake,
        }
    }

    async fn ask(&self, via: &Via) -> Value {
        let r = self.h.get_via(via, PATH).await;
        assert_eq!(r.status, 200, "{}", r.result_or_body());
        r.assert_mandatory_headers();
        r.json()
    }

    /// The PC locks, the next reading sees it, and a second passes: a yes counts only after the
    /// reading that saw the PC locked.
    async fn lock(&self) {
        self.h.source.set_locked();
        self.h.advance_ms(READ_MS).await;
        self.h.advance_ms(1_000).await;
    }

    /// The PC opens, and the next reading sees it. With [`Self::lock`] before: 10 s in all.
    async fn open(&self) {
        self.h.source.set_unlocked();
        self.h.advance_ms(READ_MS - 1_000).await;
    }

    fn grant(&self, method: UnlockMethod) -> UnlockGrant {
        UnlockGrant {
            method,
            boot_ms: self.clock.boot_ms(),
        }
    }
}

/// Lets the server run, without moving the clock, until `ready`; a server that never gets there
/// fails the test instead of blocking it.
async fn until(ready: impl Fn() -> bool) {
    for _ in 0..10_000 {
        if ready() {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("the server never got there");
}

fn refused(r: &HttpResponse, status: u16, result: &str) {
    assert_eq!((r.status, r.result_or_body()), (status, result.to_string()));
    r.assert_mandatory_headers();
}

/// ACT12: only a signed-in phone reads it, on both paths; another site never does; without
/// `rp_id` nobody can. A refused request reads nothing.
#[tokio::test(start_paused = true)]
async fn test_act12_only_a_web_session_reads_it() {
    let rig = Rig::start(Options::funnel()).await;
    let forged = Via::TailnetSession(
        "__Host-soos_session=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".into(),
    );
    let reads = rig.h.source.reads();
    for via in [
        Via::Tailnet,
        forged.clone(),
        Via::funnel(IP),
        Via::funnel(IP).with_cookie("__Host-soos_session=AAAA"),
    ] {
        for method in ["GET", "HEAD"] {
            let r = rig.h.send(&via, method, PATH, &[], None).await;
            assert_eq!(r.status, 403, "{method} {via:?}");
        }
        refused(&rig.h.get_via(&via, PATH).await, 403, "login_required");
    }
    let tailnet = rig.h.tailnet_session().await;
    let funnel = rig.h.session(IP).await;
    for via in [&tailnet, &funnel] {
        for site in ["cross-site", "same-site"] {
            let r = rig
                .h
                .send(via, "GET", PATH, &[("Sec-Fetch-Site", site)], None)
                .await;
            refused(&r, 403, "forbidden");
        }
        let r = rig.h.send(via, "POST", PATH, &[], None).await;
        refused(&r, 405, "method_not_allowed");
        assert_eq!(r.header("allow"), Some("GET, HEAD"));
    }
    assert_eq!(
        rig.h.source.reads(),
        reads,
        "a refused request reads nothing"
    );
    for via in [&tailnet, &funnel] {
        assert_eq!(rig.ask(via).await["state"], "unlocked");
        let head = rig.h.send(via, "HEAD", PATH, &[], None).await;
        assert_eq!((head.status, head.body.len()), (200, 0));
    }

    // Two locks: the dispatcher refuses first, the handler checks again.
    assert!(requires_tailnet_session(Route::Activity));
    assert!(!is_funnel_public(Route::Activity));

    let bare = Rig::start(Options::default()).await;
    refused(
        &bare.h.get_via(&Via::Tailnet, PATH).await,
        403,
        "passkeys_not_configured",
    );
}

/// ACT13: the exact answer: these keys, these words, newest first, times of the PC. Nobody signed
/// in gives no time. A failed or slow reading gives `503`, never an old answer.
#[tokio::test(start_paused = true)]
async fn test_act13_exact_answer() {
    let rig = Rig::start(Options::passkeys()).await;
    let via = rig.h.tailnet_session().await;
    assert_eq!(
        rig.ask(&via).await,
        json!({
            "state": "unlocked",
            "since_unix_ms": null,
            "watching_since_unix_ms": BASE_UNIX_MS,
            "events": [],
        })
    );
    rig.lock().await;
    rig.h.advance_ms(READ_MS * 60).await;
    // The pause of five minutes in one jump is a broken watch, so it starts again.
    let restarted = rig.ask(&via).await;
    assert_eq!(restarted["state"], "locked");
    assert_eq!(restarted["events"], json!([]), "a gap empties the history");

    let rig = Rig::start(Options::passkeys()).await;
    let via = rig.h.tailnet_session().await;
    rig.lock().await;
    rig.h.advance_ms(2_000).await;
    rig.daemon.say(Ok(Some(rig.grant(UnlockMethod::Face))));
    rig.h.source.set_unlocked();
    rig.h.advance_ms(500).await;
    let at = BASE_UNIX_MS + READ_MS + 3_000;
    // A lock has the time of the last reading that saw the PC open.
    let locked = json!({ "kind": "locked", "unix_ms": BASE_UNIX_MS, "method": null });
    assert_eq!(
        rig.ask(&via).await,
        json!({
            "state": "unlocked",
            "since_unix_ms": at,
            "watching_since_unix_ms": BASE_UNIX_MS,
            "events": [
                { "kind": "unlocked", "unix_ms": at, "method": "face" },
                locked,
            ],
        }),
        "a request reads at once, without waiting for the task"
    );

    rig.h.source.set_no_session();
    assert_eq!(
        rig.ask(&via).await,
        json!({
            "state": "no_session",
            "since_unix_ms": null,
            "watching_since_unix_ms": null,
            "events": [],
        })
    );
    rig.h.source.set_error(SourceError::Call);
    refused(&rig.h.get_via(&via, PATH).await, 503, "unavailable");
}

/// ACT13: a request waits for the reading in progress and for its own, 2,500 ms in all.
#[tokio::test(start_paused = true)]
async fn test_act13_a_slow_reading_is_unavailable() {
    let rig = Rig::start(Options::passkeys()).await;
    let via = rig.h.tailnet_session().await;
    rig.h.source.hold_next(2);
    rig.h.advance_ms(READ_MS).await;
    let asked = spawn_exchange(&rig.h.path, request_bytes(&via, "GET", PATH, &[], None));
    settle().await;
    rig.h.advance_ms(1_500).await;
    rig.h.advance_ms(999).await;
    assert!(!finished_soon(&asked).await);
    rig.h.advance_ms(1).await;
    assert!(finished_soon(&asked).await, "2,500 ms in all");
    match asked.await.unwrap() {
        Outcome::Response(r) => refused(&r, 503, "unavailable"),
        other => panic!("{other:?}"),
    }
}

/// ACT13: every word of the daemon has its own word in the answer.
#[tokio::test(start_paused = true)]
async fn test_act13_the_words_of_the_daemon() {
    for (method, word) in [
        (UnlockMethod::Face, "face"),
        (UnlockMethod::Arrival, "arrival"),
        (UnlockMethod::Tap, "tap"),
        (UnlockMethod::SecurityKey, "security_key"),
        (UnlockMethod::UsbStick, "usb_stick"),
    ] {
        let rig = Rig::start(Options::passkeys()).await;
        let via = rig.h.tailnet_session().await;
        rig.lock().await;
        rig.daemon.say(Ok(Some(rig.grant(method))));
        rig.open().await;
        assert_eq!(rig.ask(&via).await["events"][0]["method"], word);
    }
}

fn keys(value: &Value) -> Vec<String> {
    let mut keys: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    keys
}

/// ACT14: the routes that a tailnet login reads without a session say nothing more with the
/// history on.
#[tokio::test(start_paused = true)]
async fn test_act14_nothing_leaks_into_open_routes() {
    let mut seen = Vec::new();
    for on in [false, true] {
        let h = if on {
            let rig = Rig::start(Options::passkeys()).await;
            rig.lock().await;
            rig.daemon.say(Ok(Some(rig.grant(UnlockMethod::Face))));
            rig.open().await;
            rig.h
        } else {
            Harness::start_with(Options::passkeys()).await
        };
        let mut texts = Vec::new();
        for path in ["/api/status", "/api/auth/state"] {
            let r = h.get_via(&Via::Tailnet, path).await;
            assert_eq!(r.status, 200);
            texts.push((
                keys(&r.json()),
                String::from_utf8_lossy(&r.body).into_owned(),
            ));
        }
        let mut stream = h.open_stream().await;
        let event = stream.expect_event_now().await;
        texts.push((keys(&event), event.to_string()));
        for (_, text) in &texts {
            for word in [
                "\"since", "watching", "method", "events", "history", "face", "activity",
            ] {
                assert!(!text.contains(word), "{word} in {text}");
            }
        }
        seen.push(texts.into_iter().map(|(k, _)| k).collect::<Vec<_>>());
    }
    assert_eq!(seen[0], seen[1], "the same keys, on or off");
}

/// ACT15: off (the default), or without `rp_id`, nothing is read and nobody is asked. On, one
/// reading every five seconds, and one at once when the pause ends early, which is what waking does.
#[tokio::test(start_paused = true)]
async fn test_act15_off_reads_nothing() {
    let off = Harness::start_with(Options::passkeys()).await;
    off.step_ms(READ_MS, READ_MS * 12).await;
    let via = off.tailnet_session().await;
    let r = off.get_via(&via, PATH).await;
    assert_eq!(r.status, 200);
    assert_eq!(
        r.json(),
        json!({
            "state": "disabled",
            "since_unix_ms": null,
            "watching_since_unix_ms": null,
            "events": [],
        })
    );
    assert_eq!(off.source.reads(), 0);

    let bare = Rig::start(Options::default()).await;
    bare.h.step_ms(READ_MS, GRANT_PROBE_MS + READ_MS).await;
    assert_eq!((bare.h.source.reads(), bare.daemon.calls()), (0, 0));

    let rig = Rig::start(Options::passkeys()).await;
    assert_eq!(rig.h.source.reads(), 1);
    rig.h.step_ms(1_000, 60_000).await;
    assert_eq!(rig.h.source.reads(), 13, "one reading every five seconds");
    assert_eq!(rig.daemon.calls(), 1, "the first probe only");
    rig.wake.notify_one();
    settle().await;
    assert_eq!(rig.h.source.reads(), 14, "one right after waking");
}

/// ACT15: a PC that is still locked when it wakes keeps its history, although the face opens it a
/// second later.
#[tokio::test(start_paused = true)]
async fn test_act15_the_reading_after_waking_keeps_the_history() {
    let rig = Rig::start(Options::passkeys()).await;
    let via = rig.h.tailnet_session().await;
    rig.lock().await;
    rig.clock.slept_ms.store(8 * 3_600_000, Ordering::SeqCst);
    rig.wake.notify_one();
    settle().await;
    rig.h.advance_ms(1_000).await;
    rig.daemon.say(Ok(Some(rig.grant(UnlockMethod::Face))));
    rig.open().await;
    let view = rig.ask(&via).await;
    assert_eq!(view["events"][0]["method"], "face");
    assert_eq!(view["events"][1]["kind"], "locked");
    assert_eq!(view["events"][1]["unix_ms"], BASE_UNIX_MS);
}

/// ACT15: the pause of the service is the kernel timer that goes on during a sleep. The clock of
/// Tokio is paused here, so its own sleep, the spare way, would end at once.
#[tokio::test(start_paused = true)]
async fn test_act15_the_pause_of_the_service_ends() {
    let start = std::time::Instant::now();
    boot_pause(Duration::from_millis(60)).await;
    let took = start.elapsed();
    assert!(took >= Duration::from_millis(60), "{took:?}");
    assert!(took < Duration::from_secs(5), "{took:?}");
}

/// ACT15: the key is off when it is absent, takes a boolean only, and belongs above the tables.
#[test]
fn test_act15_the_switch_is_off_by_default() {
    let parse = |extra: &str| {
        let text = format!("allowed_logins = [\"{LOGIN}\"]\n{extra}");
        parse_config_with_android(&text, Some(Path::new("/run/user/1000")))
            .map(|loaded| loaded.unlock_history)
    };
    assert_eq!(parse("").ok(), Some(false));
    assert_eq!(parse("unlock_history = false\n").ok(), Some(false));
    assert_eq!(
        parse("unlock_history = true\n").ok(),
        Some(true),
        "no refusal to start without rp_id"
    );
    for bad in ["\"true\"", "1", "\"on\""] {
        assert!(
            parse(&format!("unlock_history = {bad}\n")).is_err(),
            "{bad}"
        );
    }
}

/// ACT16: an unlock from the phone page is named by `soos-remote` itself, on both paths, for an
/// answer that says so and for one that cannot confirm it.
#[tokio::test(start_paused = true)]
async fn test_act16_own_unlocks() {
    for (funnel, word) in [(false, "phone"), (true, "phone_internet")] {
        for timed_out in [false, true] {
            let rig = Rig::start(Options::funnel()).await;
            let via = if funnel {
                rig.h.session(IP).await
            } else {
                rig.h.tailnet_session().await
            };
            rig.lock().await;
            if timed_out {
                rig.h.source.set_unlock_result(Err(SourceError::Timeout));
            }
            let r = rig.h.unlock_with(&via, &rig.h.owner.clone()).await;
            let result = if timed_out {
                "unlock_unconfirmed"
            } else {
                "unlock_requested"
            };
            refused(&r, 202, result);
            let at = BASE_UNIX_MS + rig.clock.boot_ms() - BOOT_0;
            rig.open().await;
            let view = rig.ask(&via).await;
            assert_eq!(
                view["events"][0],
                json!({ "kind": "unlocked", "unix_ms": at, "method": word })
            );
            assert_eq!(rig.daemon.calls(), 1, "the daemon is not asked about it");
        }
    }
}

/// ACT16: the reading that sees the PC open may come before the end of the call, and the call may
/// never end: the unlock has its word all the same, with the time before the call.
#[tokio::test(start_paused = true)]
async fn test_act16_the_reading_may_come_first() {
    for answered in [true, false] {
        let rig = Rig::start(Options::passkeys()).await;
        let via = rig.h.tailnet_session().await;
        rig.lock().await;
        let at = BASE_UNIX_MS + rig.clock.boot_ms() - BOOT_0;
        rig.h.source.hold_unlock_next(1);
        let options = rig.h.unlock_options(&via).await;
        let body = rig
            .h
            .valid_assertion(&rig.h.owner, &rig.h.challenge_of(&options));
        let call = spawn_exchange(
            &rig.h.path,
            request_bytes(
                &via,
                "POST",
                "/api/unlock",
                &[("X-Soos-Action", "unlock"), ("Origin", ORIGIN)],
                Some(&body),
            ),
        );
        until(|| !rig.h.source.unlock_ids().is_empty()).await;
        rig.h.source.set_unlocked();
        rig.h.advance_ms(300).await;
        let early = rig.ask(&via).await;
        assert_eq!(early["state"], "unlocked");
        assert_eq!(early["events"][0]["method"], Value::Null);
        if answered {
            rig.h.source.release();
        } else {
            rig.h.advance_ms(UNLOCK_FLOW_DEADLINE_MS).await;
        }
        match call.await.unwrap() {
            Outcome::Response(r) => assert_eq!(r.status, 202, "{}", r.result_or_body()),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            rig.ask(&via).await["events"][0],
            json!({ "kind": "unlocked", "unix_ms": at, "method": "phone" })
        );
    }
}

/// ACT16: an unlock never waits for a reading of the history that is stuck.
#[tokio::test(start_paused = true)]
async fn test_act16_an_unlock_never_waits_for_a_reading() {
    let rig = Rig::start(Options::passkeys()).await;
    let via = rig.h.tailnet_session().await;
    rig.lock().await;
    rig.h.source.hold_next(1);
    rig.h.advance_ms(READ_MS).await;
    let before = rig.clock.boot_ms();
    let r = rig.h.unlock_with(&via, &rig.h.owner.clone()).await;
    refused(&r, 202, "unlock_requested");
    assert_eq!(rig.clock.boot_ms(), before, "no time passed");
}

/// ACT16: an unlock that logind refused names nothing: the password typed next stays without a word.
#[tokio::test(start_paused = true)]
async fn test_act16_a_failed_unlock_names_nothing() {
    let rig = Rig::start(Options::passkeys()).await;
    let via = rig.h.tailnet_session().await;
    rig.lock().await;
    rig.h.source.set_unlock_result(Err(SourceError::Call));
    let r = rig.h.unlock_with(&via, &rig.h.owner.clone()).await;
    refused(&r, 503, "unavailable");
    rig.open().await;
    let view = rig.ask(&via).await;
    assert_eq!(view["events"][0]["kind"], "unlocked");
    assert_eq!(view["events"][0]["method"], Value::Null);
}

/// ACT24: a daemon that does not know the question writes a dated line for each one. So it gets a
/// probe at the start and one every ten minutes, at times that no unlock and no request decides.
#[tokio::test(start_paused = true)]
async fn test_act24_an_unlock_leaves_no_trace_in_an_old_daemon() {
    let rig = Rig::start_with(Options::passkeys(), Err(UnlockGrantError::Closed)).await;
    let via = rig.h.tailnet_session().await;
    assert_eq!(rig.daemon.calls(), 1, "one probe at the start");
    for _ in 0..10 {
        rig.lock().await;
        rig.open().await;
        assert_eq!(rig.ask(&via).await["events"][0]["method"], Value::Null);
    }
    assert_eq!(rig.daemon.calls(), 1, "ten unlocks, no question");
    // 100 s have passed: up to the last reading before ten minutes, nothing more.
    rig.h
        .step_ms(READ_MS, GRANT_PROBE_MS - 100_000 - READ_MS)
        .await;
    assert_eq!(rig.daemon.calls(), 1);
    rig.h.advance_ms(READ_MS).await;
    assert_eq!(rig.daemon.calls(), 2, "one probe every ten minutes");

    // The daemon was updated. The answer of a probe names nothing.
    rig.lock().await;
    rig.open().await;
    rig.daemon.say(Ok(Some(rig.grant(UnlockMethod::Face))));
    rig.h.step_ms(READ_MS, GRANT_PROBE_MS - 2 * READ_MS).await;
    assert_eq!(rig.daemon.calls(), 3);
    let via = rig.h.tailnet_session().await;
    assert_eq!(rig.ask(&via).await["events"][0]["method"], Value::Null);

    // It answers, so the next unlock asks, once.
    rig.lock().await;
    rig.daemon.say(Ok(Some(rig.grant(UnlockMethod::Tap))));
    rig.open().await;
    assert_eq!(rig.ask(&via).await["events"][0]["method"], "tap");
    rig.h.step_ms(READ_MS, 60_000).await;
    assert_eq!(rig.daemon.calls(), 4);

    // An older daemon again: one line at this unlock, then only the probes.
    rig.daemon.say(Err(UnlockGrantError::Closed));
    for _ in 0..3 {
        rig.lock().await;
        rig.open().await;
        rig.ask(&via).await;
    }
    assert_eq!(rig.daemon.calls(), 5, "one question, then none");
    rig.h.step_ms(READ_MS, GRANT_PROBE_MS - 6 * READ_MS).await;
    assert_eq!(rig.daemon.calls(), 5, "ten minutes from the refusal");
    rig.h.step_ms(READ_MS, 2 * READ_MS).await;
    assert_eq!(rig.daemon.calls(), 6);
}

/// ACT24: a request never sends a probe, even when one is due: the page asks at each change of the
/// lock, and the line of the old daemon would carry that time.
#[tokio::test(start_paused = true)]
async fn test_act24_a_request_never_probes() {
    let rig = Rig::start(Options::passkeys()).await;
    let via = rig.h.tailnet_session().await;
    rig.lock().await;
    rig.daemon.say(Err(UnlockGrantError::Closed));
    rig.h.source.set_unlocked();
    rig.h.advance_ms(500).await;
    // The daemon refuses the question of this request, between two readings of the task.
    rig.ask(&via).await;
    assert_eq!(rig.daemon.calls(), 2);
    rig.h.step_ms(500, GRANT_PROBE_MS).await;
    rig.ask(&via).await;
    assert_eq!(rig.daemon.calls(), 2, "due, but not from a request");
    rig.h.advance_ms(READ_MS).await;
    assert_eq!(rig.daemon.calls(), 3, "the task sends it");
}

/// ACT24: a daemon that is only absent for a moment stays known, and a request that is cut during
/// the question never asks again.
#[tokio::test(start_paused = true)]
async fn test_act24_a_cut_request_never_asks_twice() {
    let rig = Rig::start(Options::passkeys()).await;
    let via = rig.h.tailnet_session().await;
    rig.daemon.say(Err(UnlockGrantError::Io));
    rig.lock().await;
    rig.open().await;
    assert_eq!(rig.daemon.calls(), 2);

    rig.lock().await;
    *rig.daemon.stuck.lock().unwrap() = true;
    rig.h.source.set_unlocked();
    let asked = spawn_exchange(&rig.h.path, request_bytes(&via, "GET", PATH, &[], None));
    until(|| rig.daemon.calls() == 3).await;
    rig.h.advance_ms(2_500).await;
    match asked.await.unwrap() {
        Outcome::Response(r) => refused(&r, 503, "unavailable"),
        other => panic!("{other:?}"),
    }
    *rig.daemon.stuck.lock().unwrap() = false;
    rig.daemon.say(Ok(Some(rig.grant(UnlockMethod::Face))));
    let view = rig.ask(&via).await;
    assert_eq!(view["events"][0]["method"], Value::Null);
    rig.h.step_ms(READ_MS, 60_000).await;
    assert_eq!(rig.daemon.calls(), 3);
}

/// ACT25: the page asks by itself, so a request never moves the end of a session that nobody uses.
#[tokio::test(start_paused = true)]
async fn test_act25_the_history_keeps_no_session_alive() {
    let rig = Rig::start(Options::funnel()).await;
    for funnel in [false, true] {
        let via = if funnel {
            rig.h.session(IP).await
        } else {
            rig.h.tailnet_session().await
        };
        let minute = 60_000;
        let mut passed = 0;
        while passed + minute < WEB_SESSION_IDLE_MS {
            rig.h.step_ms(READ_MS, minute).await;
            passed += minute;
            rig.ask(&via).await;
        }
        rig.h.step_ms(READ_MS, WEB_SESSION_IDLE_MS - passed).await;
        refused(&rig.h.get_via(&via, PATH).await, 403, "login_required");
    }
}

// ---------------------------------------------------------------------------------------
// ACT24 - the client of the daemon
// ---------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Reply {
    Grant(Option<UnlockGrant>),
    OtherRequest,
    OtherVersion,
    OtherMarker,
    Refusal,
    StaleRefusal,
    Garbage,
    Close,
}

const GRANT: UnlockGrant = UnlockGrant {
    method: UnlockMethod::Face,
    boot_ms: 42,
};

fn mono_now_ns() -> u64 {
    let ts = nix::time::clock_gettime(nix::time::ClockId::CLOCK_MONOTONIC).unwrap();
    u64::try_from(ts.tv_sec()).unwrap() * 1_000_000_000 + u64::try_from(ts.tv_nsec()).unwrap()
}

fn reply_bytes(reply: Reply, req: &Request) -> Vec<u8> {
    let mut foreign = req.request_id;
    foreign[0] ^= 0xFF;
    let served = |request_id, version, marker, grant| {
        encode(&LastUnlockResponse {
            version,
            request_id,
            marker,
            grant,
        })
        .unwrap()
    };
    let refusal = |issued: u64| {
        encode(&Response {
            version: CURRENT_VERSION,
            request_id: req.request_id,
            verdict: Verdict::Unavailable,
            reason_class: ReasonClass::RateLimited,
            issued_monotonic_ns: issued,
            expires_monotonic_ns: issued + 2_000_000_000,
        })
        .unwrap()
    };
    let (id, marker) = (req.request_id, LAST_UNLOCK_MARKER);
    match reply {
        Reply::Grant(grant) => served(id, CURRENT_VERSION, marker, grant),
        Reply::OtherRequest => served(foreign, CURRENT_VERSION, marker, Some(GRANT)),
        Reply::OtherVersion => served(id, CURRENT_VERSION + 1, marker, Some(GRANT)),
        Reply::OtherMarker => served(id, CURRENT_VERSION, marker ^ 1, Some(GRANT)),
        Reply::Refusal => refusal(mono_now_ns()),
        Reply::StaleRefusal => refusal(1),
        Reply::Garbage => vec![0, 0, 0, 2, 0xFF, 0xFF],
        Reply::Close => Vec::new(),
    }
}

/// A daemon that answers one request with `reply`: its socket and the request it saw.
fn fake(
    reply: Reply,
) -> (
    tempfile::TempDir,
    PathBuf,
    tokio::task::JoinHandle<Option<Request>>,
) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let task = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut len = [0u8; 4];
        stream.read_exact(&mut len).await.ok()?;
        let mut payload = vec![0u8; usize::try_from(u32::from_be_bytes(len)).unwrap()];
        stream.read_exact(&mut payload).await.ok()?;
        let (ClientMessage::Request(req), _) = decode_client_message(&payload).unwrap() else {
            panic!("a Request");
        };
        let _ = stream.write_all(&reply_bytes(reply, &req)).await;
        Some(req)
    });
    (dir, path, task)
}

/// ACT24: a bound answer is read, a refusal is "nothing", a daemon that closes is told apart from
/// one that is absent, and anything else is an error.
#[tokio::test]
async fn test_act24_the_client_reads_only_a_bound_answer() {
    for (reply, expected) in [
        (Reply::Grant(Some(GRANT)), Ok(Some(GRANT))),
        (Reply::Grant(None), Ok(None)),
        (Reply::Refusal, Ok(None)),
        (Reply::Close, Err(UnlockGrantError::Closed)),
        (Reply::OtherRequest, Err(UnlockGrantError::Protocol)),
        (Reply::OtherVersion, Err(UnlockGrantError::Protocol)),
        (Reply::OtherMarker, Err(UnlockGrantError::Protocol)),
        (Reply::StaleRefusal, Err(UnlockGrantError::Protocol)),
        (Reply::Garbage, Err(UnlockGrantError::Protocol)),
    ] {
        let (_dir, path, seen) = fake(reply);
        let client =
            DaemonUnlockGrantClient::new(path, own_uid()).with_expected_daemon_uid(own_uid());
        assert_eq!(client.last_unlock().await, expected);
        let req = seen.await.unwrap().expect("one request");
        assert_eq!(req.kind, RequestKind::LastUnlock);
        assert_eq!(req.uid_hint, own_uid());
        assert_eq!(req.service, CAMERA_DAEMON_SERVICE);
    }
    let gone = DaemonUnlockGrantClient::new("/nonexistent/daemon.sock".into(), own_uid());
    assert_eq!(gone.last_unlock().await, Err(UnlockGrantError::Io));
}

/// ACT24: a program that poses as the daemon gets no byte (production expects root).
#[tokio::test]
async fn test_act24_another_program_is_not_the_daemon() {
    if own_uid() == 0 {
        return;
    }
    let (_dir, path, seen) = fake(Reply::Grant(Some(GRANT)));
    let client = DaemonUnlockGrantClient::new(path, own_uid());
    assert_eq!(client.last_unlock().await, Err(UnlockGrantError::Io));
    assert!(seen.await.unwrap().is_none(), "nothing was sent");
}
