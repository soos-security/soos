//! A scripted fake system bus for tests (spec §5.2 "Fake bus"; feature `fake-bus`, dev-only,
//! never in a production build): binds a `UnixListener` at `dir/bus`, speaks the SASL subset
//! (accepts any `AUTH EXTERNAL`, answers `OK <32 hex>`, then `BEGIN`), answers `Hello`, and
//! serves a [`FakeUpower`] script for the five calls of §5.2. It records every method call it
//! receives (`Hello` included) and counts connections. `std` threads only.
//!
//! Object model: a backlight with suffix `s` lives at `KBD_PATH_PREFIX/s`, the suffix `""` at
//! the legacy `KBD_PATH_PREFIX`. `EnumerateKbdBacklights` answers every backlight path in
//! script order (`Supported`) or the error `org.freedesktop.DBus.Error.UnknownMethod`
//! (`UnknownMethod`). A call on an unknown backlight path answers
//! `org.freedesktop.DBus.Error.UnknownObject`. With `present: false`, every UPower call
//! answers `org.freedesktop.DBus.Error.ServiceUnknown`. `SetBrightness(l)` stores `l` (any
//! value; the fake does not clamp) and answers an empty reply; `GetBrightness` answers the
//! stored level (or `level_after_set` once set); `GetMaxBrightness` answers `max`.
//!
//! TDD Red phase: a stub with the specified API; it binds nothing.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// One backlight of the script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeBacklight {
    /// The element after `KBD_PATH_PREFIX/` (`""` = the legacy path itself).
    pub suffix: String,
    /// The `GetMaxBrightness` answer.
    pub max: i32,
    /// The current level (`GetBrightness`), changed by `SetBrightness`.
    pub level: i32,
}

impl FakeBacklight {
    /// A backlight.
    #[must_use]
    pub fn new(suffix: &str, max: i32, level: i32) -> Self {
        Self {
            suffix: suffix.to_owned(),
            max,
            level,
        }
    }
}

/// How `EnumerateKbdBacklights` answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Enumerate {
    /// The backlight paths (`ao`).
    #[default]
    Supported,
    /// `org.freedesktop.DBus.Error.UnknownMethod` (UPower older than the enumeration).
    UnknownMethod,
}

/// The UPower script.
#[derive(Debug, Clone)]
pub struct FakeUpower {
    /// `false`: every UPower call answers `ServiceUnknown` (`Hello` still answers).
    pub present: bool,
    /// The enumeration behaviour.
    pub enumerate: Enumerate,
    /// The backlights, in enumeration order.
    pub backlights: Vec<FakeBacklight>,
    /// A reply delay per member name (every path; `"Hello"` included).
    pub delays_ms: HashMap<String, u64>,
    /// A reply delay per `(suffix, member)`.
    pub path_delays_ms: HashMap<(String, String), u64>,
    /// An error name answered to the n-th call of a member (1-based, counted per member
    /// across every connection), instead of the normal reply (a failed `SetBrightness`
    /// changes nothing).
    pub errors: HashMap<(String, usize), String>,
    /// An error name answered to every call of a member on one backlight `(suffix, member)`.
    pub path_errors: HashMap<(String, String), String>,
    /// Once a `SetBrightness` reached the backlight with this suffix, its `GetBrightness`
    /// answers this level whatever is set (a backlight that does not take the level).
    pub level_after_set: HashMap<String, i32>,
    /// Unsolicited signals sent before every reply (bus-style `NameAcquired`-like signals).
    pub signals_before_reply: usize,
    /// Garbage bytes (not a D-Bus message) instead of the reply to the n-th method call of
    /// each connection (1-based, `Hello` included).
    pub garbage_after: Option<usize>,
    /// Each connection is closed after it received this many method calls (`Hello`
    /// included), without answering the last one.
    pub close_after: Option<usize>,
}

impl Default for FakeUpower {
    fn default() -> Self {
        Self {
            present: true,
            enumerate: Enumerate::Supported,
            backlights: Vec::new(),
            delays_ms: HashMap::new(),
            path_delays_ms: HashMap::new(),
            errors: HashMap::new(),
            path_errors: HashMap::new(),
            level_after_set: HashMap::new(),
            signals_before_reply: 0,
            garbage_after: None,
            close_after: None,
        }
    }
}

/// One method call received by the fake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallRecord {
    /// When the call was fully read (before any scripted delay).
    pub at: Instant,
    /// The connection ordinal (0-based, in accept order).
    pub conn: usize,
    /// The member (`Hello`, `EnumerateKbdBacklights`, `GetMaxBrightness`, `GetBrightness`,
    /// `SetBrightness`).
    pub member: String,
    /// The object path.
    pub path: String,
    /// The `i` argument of `SetBrightness`.
    pub arg: Option<i32>,
    /// Whether the watched path (see [`FakeBus::watch`]) existed when the call was read.
    pub watched_exists: bool,
}

#[derive(Debug, Default)]
struct State {
    calls: Vec<CallRecord>,
    connections: usize,
}

/// The fake bus: a listener thread and one thread per connection; stopped on drop.
#[derive(Debug)]
pub struct FakeBus {
    socket: PathBuf,
    script: Arc<Mutex<FakeUpower>>,
    state: Arc<Mutex<State>>,
}

impl FakeBus {
    /// Starts a fake bus at `dir/bus` with the default script (UPower present, no
    /// backlight).
    #[must_use]
    pub fn start(dir: &Path) -> Self {
        Self::with(dir, FakeUpower::default())
    }

    /// Starts a fake bus at `dir/bus` serving `upower`.
    #[must_use]
    pub fn with(dir: &Path, upower: FakeUpower) -> Self {
        // TDD Red stub: binds nothing.
        Self {
            socket: dir.join("bus"),
            script: Arc::new(Mutex::new(upower)),
            state: Arc::new(Mutex::new(State::default())),
        }
    }

    /// The socket path to pass to `UPowerKbd::connect`.
    #[must_use]
    pub fn socket(&self) -> PathBuf {
        self.socket.clone()
    }

    /// Every method call received so far, in arrival order.
    #[must_use]
    pub fn calls(&self) -> Vec<CallRecord> {
        self.state
            .lock()
            .map(|s| s.calls.clone())
            .unwrap_or_default()
    }

    /// The number of accepted connections.
    #[must_use]
    pub fn connections(&self) -> usize {
        self.state.lock().map(|s| s.connections).unwrap_or(0)
    }

    /// The current level of the backlight with this suffix.
    #[must_use]
    pub fn level(&self, suffix: &str) -> Option<i32> {
        let _ = suffix;
        None
    }

    /// Sets the current level of a backlight (a user or a power manager changing it).
    pub fn set_level(&self, suffix: &str, level: i32) {
        let _ = (suffix, level);
    }

    /// Changes the script.
    pub fn script(&self, f: impl FnOnce(&mut FakeUpower)) {
        if let Ok(mut s) = self.script.lock() {
            f(&mut s);
        }
    }

    /// Records, with each later call, whether `path` exists.
    pub fn watch(&self, path: PathBuf) {
        let _ = path;
    }
}
