//! The lock and unlock history of the phone page in the service (GitHub #921; ADR 2026-12-26
//! "History of Locks and Unlocks in Memory"; `Docs/REMOTE_COMPANION.md`).
//!
//! `soos-activity` holds the history and its rules. This module adds what they need from outside:
//! the clocks, the lock, the question to the daemon and the JSON of the answer. The readings and
//! the route are in `server/activity_handlers.rs`.
//!
//! The history is in memory only and says when a person was in front of the PC: nothing here writes
//! a file or a log, or can be printed. It decides nothing.
//!
//! **The question to the daemon.** A daemon that is older than the question closes the connection
//! and writes a dated line. So nothing is asked at an unlock before a probe was answered. Probes go
//! out at the start and then every [`GRANT_PROBE_MS`], at times that no unlock and no request
//! decides, and what they answer is thrown away.

use std::os::fd::AsFd;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nix::sys::time::TimeSpec;
use nix::sys::timerfd::{ClockId, Expiration, TimerFd, TimerFlags, TimerSetTimeFlags};
use serde_json::{json, Value};
use soos_activity::{Grant, History, Method, Sample, Seen, State, READ_INTERVAL_MS};
use soos_protocol::types::UnlockMethod;
use tokio::net::unix::pipe::Receiver;
use tokio::time::Instant;

use crate::identity::PathClass;
use crate::journal::BoxFuture;
use crate::offline::{ClockSample, OfflineClock};
use crate::session::SessionProps;
use crate::unlock_grant::{UnlockGrantError, UnlockGrantSource};

/// Time between two probes of a daemon that does not answer the question.
pub const GRANT_PROBE_MS: u64 = 600_000;
/// Time between two readings.
pub const HISTORY_PAUSE: Duration = Duration::from_millis(READ_INTERVAL_MS);

/// Waits until the next reading is due.
pub type HistoryPause = Arc<dyn Fn() -> BoxFuture<'static, ()> + Send + Sync>;

/// What the history needs from outside.
#[derive(Clone)]
pub struct HistoryWiring {
    /// The daemon.
    pub grants: Arc<dyn UnlockGrantSource>,
    /// The clocks.
    pub clock: Arc<dyn OfflineClock>,
    /// The pause between two readings; [`boot_pause`] of [`HISTORY_PAUSE`] in production.
    pub pause: HistoryPause,
}

/// Waits `duration`, the time asleep included: after a longer sleep of the PC it ends at once, so
/// the history is read before a face can open a PC that slept locked. Without the kernel timer it
/// waits the time awake.
pub async fn boot_pause(duration: Duration) {
    if boot_timer(duration).await.is_none() {
        tokio::time::sleep(duration).await;
    }
}

async fn boot_timer(duration: Duration) -> Option<()> {
    let flags = TimerFlags::TFD_NONBLOCK | TimerFlags::TFD_CLOEXEC;
    let timer = TimerFd::new(ClockId::CLOCK_BOOTTIME, flags).ok()?;
    let once = Expiration::OneShot(TimeSpec::from_duration(duration));
    timer.set(once, TimerSetTimeFlags::empty()).ok()?;
    // Tokio has no safe type for a timer descriptor. This one takes an owned descriptor and only
    // waits until it can be read, which for a timer is its end. Nothing is read from it.
    let end = Receiver::from_owned_fd_unchecked(timer.as_fd().try_clone_to_owned().ok()?).ok()?;
    end.readable().await.ok()
}

/// What `soos-remote` knows about the daemon. Held for a whole reading, so there is one at a time.
pub(crate) struct Questions {
    /// The daemon answered the last probe or question.
    answers: bool,
    /// Last probe, or the question that the daemon did not know.
    asked_at: Option<Instant>,
}

/// The history of the running service.
pub(crate) struct HistoryRuntime {
    wiring: HistoryWiring,
    /// Never held over an await.
    history: Mutex<History>,
    turn: tokio::sync::Mutex<Questions>,
}

impl HistoryRuntime {
    pub(crate) fn new(wiring: HistoryWiring) -> Self {
        Self {
            wiring,
            history: Mutex::new(History::default()),
            turn: tokio::sync::Mutex::new(Questions {
                answers: false,
                asked_at: None,
            }),
        }
    }

    /// The right to read, one at a time.
    pub(crate) async fn turn(&self) -> tokio::sync::MutexGuard<'_, Questions> {
        self.turn.lock().await
    }

    pub(crate) async fn pause(&self) {
        (self.wiring.pause)().await;
    }

    /// Takes one good reading. `None` when the clocks cannot be read.
    pub(crate) fn observe(&self, session: Option<&SessionProps>) -> Option<ClockSample> {
        let at = self.wiring.clock.sample()?;
        let seen = match session {
            None => Seen::NoSession,
            Some(session) if session.locked => Seen::Locked(&session.id),
            Some(session) => Seen::Unlocked(&session.id),
        };
        let sample = Sample {
            boot_ms: at.boot_ms,
            mono_ms: at.mono_ms,
        };
        self.history.lock().ok()?.observe(sample, seen);
        Some(at)
    }

    /// Asks the daemon about an unlock that has no method, once, and only a daemon that answers.
    /// The question is used up before it leaves, so a request that is cut never asks again.
    pub(crate) async fn ask(&self, questions: &mut Questions) {
        let due = self.history.lock().is_ok_and(|mut h| h.take_question());
        if !due || !questions.answers {
            return;
        }
        match self.wiring.grants.last_unlock().await {
            Ok(Some(grant)) => {
                if let Ok(mut history) = self.history.lock() {
                    history.answer(Grant {
                        method: method(grant.method),
                        boot_ms: grant.boot_ms,
                    });
                }
            }
            Err(UnlockGrantError::Closed) => {
                questions.answers = false;
                questions.asked_at = Some(Instant::now());
            }
            Ok(None) | Err(UnlockGrantError::Io | UnlockGrantError::Protocol) => {}
        }
    }

    /// Finds out whether the daemon answers the question, when it is time to.
    pub(crate) async fn probe(&self, questions: &mut Questions) {
        let recent = questions
            .asked_at
            .is_some_and(|at| at.elapsed() < Duration::from_millis(GRANT_PROBE_MS));
        if questions.answers || recent {
            return;
        }
        questions.asked_at = Some(Instant::now());
        questions.answers = self.wiring.grants.last_unlock().await.is_ok();
    }

    /// The boot clock, to be read before an unlock is sent; 0 when it cannot be read.
    pub(crate) fn boot_ms(&self) -> u64 {
        self.wiring.clock.sample().map_or(0, |at| at.boot_ms)
    }

    /// An unlock of the phone page that was sent at `boot_ms`. One short lock, no await.
    pub(crate) fn note_own(&self, class: PathClass, boot_ms: u64) {
        if boot_ms == 0 {
            return;
        }
        let method = match class {
            PathClass::Tailnet => Method::Phone,
            PathClass::Funnel => Method::PhoneInternet,
        };
        if let Ok(mut history) = self.history.lock() {
            history.note_own(Grant { method, boot_ms });
        }
    }

    /// The answer of the route, just after the good reading `at`.
    pub(crate) fn view(&self, at: ClockSample) -> Option<Value> {
        let view = self.history.lock().ok()?.view(at.boot_ms, at.unix_ms);
        let state = match view.state {
            State::Locked => "locked",
            State::Unlocked => "unlocked",
            State::NoSession => "no_session",
        };
        let events: Vec<Value> = view
            .events
            .iter()
            .map(|event| {
                json!({
                    "kind": if event.locked { "locked" } else { "unlocked" },
                    "unix_ms": event.unix_ms,
                    "method": event.method.map(Method::word),
                })
            })
            .collect();
        Some(json!({
            "state": state,
            "since_unix_ms": view.since_unix_ms,
            "watching_since_unix_ms": view.watching_since_unix_ms,
            "events": events,
        }))
    }
}

/// The answer of the route while the switch is off.
pub(crate) fn disabled_view() -> Value {
    json!({
        "state": "disabled",
        "since_unix_ms": null,
        "watching_since_unix_ms": null,
        "events": [],
    })
}

fn method(of_daemon: UnlockMethod) -> Method {
    match of_daemon {
        UnlockMethod::Face => Method::Face,
        UnlockMethod::Arrival => Method::Arrival,
        UnlockMethod::Tap => Method::Tap,
        UnlockMethod::SecurityKey => Method::SecurityKey,
        UnlockMethod::UsbStick => Method::UsbStick,
    }
}
