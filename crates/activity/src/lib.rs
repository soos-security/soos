//! History of the locks and unlocks of one session, in memory (GitHub #921, ADR 2026-12-26
//! "History of Locks and Unlocks in Memory", spec `AI/architect_spec_phone_activity.md` section 3).
//!
//! `soos-remote` reads the lock of the session every [`READ_INTERVAL_MS`] and gives each good
//! reading to [`History::observe`]. Only a **change** between two readings makes an event. Two
//! changes between two readings are not seen; a sleep of an open PC, which often hides a lock and an
//! unlock, starts a new watch instead. A yes of soos ([`Grant`]) never makes an event: it only names
//! an unlock that was seen, inside a short window.
//!
//! This crate has no dependency, no I/O, no clock (the caller passes boot, monotonic and wall
//! milliseconds) and no log. The history is **information, never proof**: any program of the
//! account can change logind `LockedHint`. Nothing may be authorised from it.

#![forbid(unsafe_code)]

use std::collections::VecDeque;

/// Events kept; the oldest leaves first.
pub const MAX_EVENTS: usize = 64;
/// An open or locked period leaves once it ended this long ago.
pub const RETENTION_MS: u64 = 86_400_000;
/// Time between two readings.
pub const READ_INTERVAL_MS: u64 = 5_000;
/// Longest awake time between two good readings; beyond it the watch was broken.
pub const WATCH_GAP_MAX_MS: u64 = 20_000;
/// Difference between the two clocks that says the PC slept. They are not read at the same instant.
pub const SLEEP_MIN_MS: u64 = 1_000;
/// Longest delay between a yes and the change of `LockedHint` (`UNLOCK_CONFIRM_TIMEOUT_MS` of
/// `soos-presence-core`).
pub const CONFIRM_MS: u64 = 5_000;
/// Oldest yes that can name an unlock, counted from the reading that saw it.
pub const GRANT_AGE_MAX_MS: u64 = CONFIRM_MS + READ_INTERVAL_MS;

/// `CLOCK_BOOTTIME` and `CLOCK_MONOTONIC`, taken when the reading ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    /// Counts while the PC sleeps.
    pub boot_ms: u64,
    /// Stops while the PC sleeps.
    pub mono_ms: u64,
}

/// How soos opened the PC. There is no word for a password: nobody knows one for certain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// The face, on the lock screen.
    Face,
    /// The face of the person who came back, without a key press.
    Arrival,
    /// A tap of the paired phone.
    Tap,
    /// A security key.
    SecurityKey,
    /// A paired USB stick.
    UsbStick,
    /// The phone page, on the tailnet.
    Phone,
    /// The phone page, over the Internet.
    PhoneInternet,
}

impl Method {
    /// The word of the JSON answer.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Face => "face",
            Self::Arrival => "arrival",
            Self::Tap => "tap",
            Self::SecurityKey => "security_key",
            Self::UsbStick => "usb_stick",
            Self::Phone => "phone",
            Self::PhoneInternet => "phone_internet",
        }
    }
}

/// One good reading, with the logind session id (bounded by the caller).
#[derive(Clone, Copy)]
pub enum Seen<'a> {
    /// The session is locked.
    Locked(&'a str),
    /// The session is open.
    Unlocked(&'a str),
    /// Nobody is signed in.
    NoSession,
}

/// A yes of soos. `boot_ms` is read **before** the act, never after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grant {
    /// What said yes.
    pub method: Method,
    /// Boot clock before the act.
    pub boot_ms: u64,
}

/// The present state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// The session is locked.
    Locked,
    /// The session is open.
    Unlocked,
    /// Nobody is signed in, or nothing was read yet.
    NoSession,
}

/// One event of a [`View`]. No `Debug`, like [`History`].
#[derive(Clone, Copy)]
pub struct EventView {
    /// `true` for a lock, `false` for an unlock.
    pub locked: bool,
    /// Wall time.
    pub unix_ms: u64,
    /// `None` when soos does not know, and always for a lock.
    pub method: Option<Method>,
}

/// What a signed-in phone may read. No `Debug`, like [`History`].
pub struct View {
    /// The present state.
    pub state: State,
    /// Time of the newest event; `None` when no change was seen.
    pub since_unix_ms: Option<u64>,
    /// Start of the watch; `None` only with [`State::NoSession`].
    pub watching_since_unix_ms: Option<u64>,
    /// Newest first, at most [`MAX_EVENTS`].
    pub events: Vec<EventView>,
}

struct Event {
    locked: bool,
    boot_ms: u64,
    method: Option<Method>,
}

/// The readings of one unbroken watch of one session.
struct Watch {
    session: String,
    started_boot_ms: u64,
    locked: bool,
    /// Last good reading.
    last: Sample,
    /// First reading that saw the present, or else the last, locked period.
    first_locked_boot_ms: u64,
    /// What a yes needs to name the newest event; `None` while the PC is locked.
    unlock: Option<Window>,
}

/// The readings around the newest unlock (boot clock).
#[derive(Clone, Copy)]
struct Window {
    first_locked: u64,
    last_locked: u64,
    seen_open: u64,
    /// The daemon was asked about this unlock.
    asked: bool,
}

/// The history of one session. No `Debug`: it says when a person was in front of the PC.
#[derive(Default)]
pub struct History {
    watch: Option<Watch>,
    /// Oldest first. Two neighbours are never of the same kind, and the newest is the present state.
    events: VecDeque<Event>,
    /// The last yes of the caller itself. It can name one unlock only: the next one needs a yes
    /// from after the next lock.
    own: Option<Grant>,
}

impl History {
    /// Takes one good reading. A broken watch, another session or nobody signed in empties the
    /// history: what happened in between is not known.
    pub fn observe(&mut self, at: Sample, seen: Seen<'_>) {
        let (session, locked) = match seen {
            Seen::Locked(session) => (session, true),
            Seen::Unlocked(session) => (session, false),
            Seen::NoSession => {
                *self = Self::default();
                return;
            }
        };
        let watch = match &mut self.watch {
            Some(watch)
                if watch.session == session
                    && follows(watch.last, at)
                    && (watch.locked || locked || !slept(watch.last, at)) =>
            {
                watch
            }
            _ => {
                *self = Self {
                    watch: Some(Watch {
                        session: session.to_owned(),
                        started_boot_ms: at.boot_ms,
                        locked,
                        last: at,
                        first_locked_boot_ms: at.boot_ms,
                        unlock: None,
                    }),
                    ..Self::default()
                };
                return;
            }
        };
        let previous = std::mem::replace(&mut watch.last, at);
        if watch.locked != locked {
            watch.locked = locked;
            let boot_ms = if locked {
                watch.first_locked_boot_ms = at.boot_ms;
                watch.unlock = None;
                // An attempt typed in the first seconds of a lock was made since the lock.
                previous.boot_ms
            } else {
                watch.unlock = Some(Window {
                    first_locked: watch.first_locked_boot_ms,
                    last_locked: previous.boot_ms,
                    seen_open: at.boot_ms,
                    asked: false,
                });
                at.boot_ms
            };
            if self.events.len() >= MAX_EVENTS {
                self.events.pop_front();
            }
            self.events.push_back(Event {
                locked,
                boot_ms,
                method: None,
            });
        }
        // Too old to name any unlock: forgotten.
        self.own = self
            .own
            .filter(|own| age(at.boot_ms, own.boot_ms) <= GRANT_AGE_MAX_MS);
        if let Some(own) = self.own {
            self.join(own);
        }
        // A period ends when the next event starts.
        while self
            .events
            .get(1)
            .is_some_and(|next| age(at.boot_ms, next.boot_ms) > RETENTION_MS)
        {
            self.events.pop_front();
        }
    }

    /// Takes an unlock made by the caller itself. It names the newest unlock when that one has no
    /// method and the yes is in its window; otherwise the next readings try it.
    pub fn note_own(&mut self, grant: Grant) {
        self.join(grant);
        self.own = Some(grant);
    }

    /// `true` once per unlock without a method. The question counts as used from this call on.
    pub fn take_question(&mut self) -> bool {
        let nameless = self.events.back().is_some_and(|e| e.method.is_none());
        match self.watch.as_mut().and_then(|w| w.unlock.as_mut()) {
            Some(unlock) if nameless => !std::mem::replace(&mut unlock.asked, true),
            _ => false,
        }
    }

    /// Takes the daemon's answer for the newest unlock. Ignored when that one has a method by now
    /// or when the yes is outside its window.
    pub fn answer(&mut self, grant: Grant) {
        self.join(grant);
    }

    /// Names the newest unlock and gives it the time of the yes. Refused: a yes from before the PC
    /// was seen locked, from after it was seen open, or older than [`GRANT_AGE_MAX_MS`].
    fn join(&mut self, grant: Grant) {
        let Some(window) = self.watch.as_ref().and_then(|w| w.unlock) else {
            return;
        };
        let Some(newest) = self.events.back_mut().filter(|e| e.method.is_none()) else {
            return;
        };
        let in_window = grant.boot_ms > window.first_locked
            && grant.boot_ms <= window.seen_open
            && age(window.seen_open, grant.boot_ms) <= GRANT_AGE_MAX_MS;
        if in_window {
            newest.method = Some(grant.method);
            newest.boot_ms = grant.boot_ms.max(window.last_locked);
        }
    }

    /// The history in wall time, from both clocks read now. It is true just after a good reading;
    /// when the readings fail, the caller must not show an old one. Times are kept on the boot clock, so
    /// a change of the wall clock moves them all together.
    pub fn view(&self, boot_ms: u64, unix_ms: u64) -> View {
        let wall = |at: u64| unix_ms.saturating_sub(age(boot_ms, at));
        View {
            state: match &self.watch {
                None => State::NoSession,
                Some(watch) if watch.locked => State::Locked,
                Some(_) => State::Unlocked,
            },
            since_unix_ms: self.events.back().map(|e| wall(e.boot_ms)),
            watching_since_unix_ms: self.watch.as_ref().map(|w| wall(w.started_boot_ms)),
            events: self
                .events
                .iter()
                .rev()
                .map(|e| EventView {
                    locked: e.locked,
                    unix_ms: wall(e.boot_ms),
                    method: e.method,
                })
                .collect(),
        }
    }
}

const fn age(now_ms: u64, then_ms: u64) -> u64 {
    now_ms.saturating_sub(then_ms)
}

/// Whether two good readings belong to one watch: both clocks go forward, and at most
/// [`WATCH_GAP_MAX_MS`] passed awake.
const fn follows(last: Sample, at: Sample) -> bool {
    at.boot_ms >= last.boot_ms
        && at.mono_ms >= last.mono_ms
        && age(at.mono_ms, last.mono_ms) <= WATCH_GAP_MAX_MS
}

/// Whether the PC slept between two readings. Many PCs lock for a sleep: "open" before and after it
/// does not say that the PC stayed open.
const fn slept(last: Sample, at: Sample) -> bool {
    age(at.boot_ms, last.boot_ms) > age(at.mono_ms, last.mono_ms).saturating_add(SLEEP_MIN_MS)
}
