//! The offline history of the remote companion (GitHub #671; ADR 2026-10-13 "Offline History
//! and Back-Online Push Notifications in `soos-remote`"; architect spec
//! `AI/architect_spec_remote_offline_alerts.md` §5.1–§5.3 and §5.5): the fixed reason enum, the
//! recorded interval, the notice the push scheduler merges and the payload builder reads, the
//! duration label of the notification body, the NetworkManager reading classifier, the run
//! marker, the pure tracker, the `remote-network.json` store and the `GET /api/offline` view
//! types.
//!
//! Every item lived in `crates/remote/src/offline.rs` and is re-exported there at its former
//! path (the notice vocabulary since ADR 2026-12-12 "Extraction of `soos-push-core` From
//! `soos-remote`", the rest since ADR 2026-12-12 "Offline History and Lock-Screen Resolution
//! Join the Tokio-Free Crates"); the bus seam and its zbus client, the kernel clocks and the
//! runtime stay in the companion.

use std::collections::VecDeque;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use soos_companion_state::{
    check_parent_dir, read_owned_file, try_lock_file, write_atomic, StateFileError,
};
use soos_web_crypto::RandomSource;

use crate::{
    MAX_NETWORK_STORE_BYTES, MAX_OFFLINE_INTERVALS, OFFLINE_MIN_INTERVAL_MS,
    OFFLINE_UNMONITORED_RELEASE_TICKS,
};

/// Version of the store file.
const STORE_VERSION: u32 = 1;

/// One minute (duration labels).
const MINUTE_MS: u64 = 60_000;
/// One hour (duration labels).
const HOUR_MS: u64 = 3_600_000;
/// One day (duration labels).
const DAY_MS: u64 = 86_400_000;
/// Below this many hours a duration is shown in hours and minutes.
const HOURS_SHOWN_BELOW: u64 = 48;

/// Why the PC was offline. No other value is ever recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfflineReason {
    /// NetworkManager reported no usable connection.
    NetworkLost,
    /// No usable connection while the Wi-Fi radio was switched off.
    WifiDisabled,
    /// The PC was suspended or hibernated.
    Sleep,
    /// The previous run ended in a system shutdown, a crash or a power loss.
    ShutdownOrCrash,
}

impl OfflineReason {
    /// Whether the interval is followed by a back-online push (`false` for `Sleep` only).
    #[must_use]
    pub const fn pushes(self) -> bool {
        !matches!(self, Self::Sleep)
    }
}

/// One recorded interval: wall times in Unix ms (`start <= end`), duration from
/// `CLOCK_BOOTTIME` when the interval lies in one boot, else from the wall clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfflineInterval {
    /// Why.
    pub reason: OfflineReason,
    /// Wall start (Unix ms).
    pub start_unix_ms: u64,
    /// Wall end (Unix ms).
    pub end_unix_ms: u64,
    /// Duration (ms).
    pub duration_ms: u64,
}

impl OfflineInterval {
    /// An interval whose end is never before its start (a wall clock stepped backwards yields
    /// an empty wall span, never an inverted one).
    #[must_use]
    pub fn new(
        reason: OfflineReason,
        start_unix_ms: u64,
        end_unix_ms: u64,
        duration_ms: u64,
    ) -> Self {
        Self {
            reason,
            start_unix_ms,
            end_unix_ms: end_unix_ms.max(start_unix_ms),
            duration_ms,
        }
    }
}

/// What a back-online push says: the whole input of the payload builder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OfflineNotice {
    /// Reason of the newest merged interval.
    pub reason: OfflineReason,
    /// Merged intervals (saturating, at least 1).
    pub intervals: u32,
    /// Earliest start of the merged intervals.
    pub first_start_unix_ms: u64,
    /// Latest end of the merged intervals.
    pub last_end_unix_ms: u64,
    /// Duration of the newest merged interval.
    pub last_duration_ms: u64,
}

impl OfflineNotice {
    /// The notice of one interval.
    #[must_use]
    pub fn of(interval: &OfflineInterval) -> Self {
        Self {
            reason: interval.reason,
            intervals: 1,
            first_start_unix_ms: interval.start_unix_ms,
            last_end_unix_ms: interval.end_unix_ms,
            last_duration_ms: interval.duration_ms,
        }
    }

    /// Pure fold: counts add (saturating), the span widens, reason and duration come from the
    /// operand with the greater `last_end_unix_ms` (ties: `newer`).
    #[must_use]
    pub fn merge(older: &Self, newer: &Self) -> Self {
        let newest = if older.last_end_unix_ms > newer.last_end_unix_ms {
            older
        } else {
            newer
        };
        Self {
            reason: newest.reason,
            intervals: older.intervals.saturating_add(newer.intervals),
            first_start_unix_ms: older.first_start_unix_ms.min(newer.first_start_unix_ms),
            last_end_unix_ms: older.last_end_unix_ms.max(newer.last_end_unix_ms),
            last_duration_ms: newest.last_duration_ms,
        }
    }
}

/// The duration of a notification body: "less than a minute", "N min", "H h", "H h M min"
/// (below 48 h) or "D days".
#[must_use]
pub fn duration_label(ms: u64) -> String {
    if ms < MINUTE_MS {
        return "less than a minute".to_string();
    }
    if ms < HOUR_MS {
        return format!("{} min", ms / MINUTE_MS);
    }
    if ms < HOURS_SHOWN_BELOW.saturating_mul(HOUR_MS) {
        let hours = ms / HOUR_MS;
        let minutes = (ms % HOUR_MS) / MINUTE_MS;
        return if minutes == 0 {
            format!("{hours} h")
        } else {
            format!("{hours} h {minutes} min")
        };
    }
    format!("{} days", ms / DAY_MS)
}

// ---------------------------------------------------------------------------------------
// Reading classifier and run marker (spec §5.1)
// ---------------------------------------------------------------------------------------

/// One clock sample: wall (Unix ms), `CLOCK_BOOTTIME` (ms) and `CLOCK_MONOTONIC` (ms).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockSample {
    /// Wall clock (Unix ms).
    pub unix_ms: u64,
    /// `CLOCK_BOOTTIME` (ms): advances during suspend.
    pub boot_ms: u64,
    /// `CLOCK_MONOTONIC` (ms): stops during suspend.
    pub mono_ms: u64,
}

/// Raw NetworkManager reading: three scalar properties, never a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NmReading {
    /// `State` (`NMState`).
    pub state: u32,
    /// `Connectivity` (`NMConnectivityState`).
    pub connectivity: u32,
    /// `WirelessEnabled`; `None` when that one property could not be read.
    pub wireless_enabled: Option<bool>,
}

/// What one reading means for the offline history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkObservation {
    /// Connected (captive portal and limited connectivity included).
    Online,
    /// Not connected (`NetworkLost` or `WifiDisabled` only).
    Offline(OfflineReason),
    /// No information: no transition.
    Unknown,
}

/// D-4: states 10–40 offline; 50–70 offline only with connectivity `NONE` (1); any other
/// state `Unknown`. An offline reading with `WirelessEnabled = false` is `WifiDisabled`.
#[must_use]
pub fn classify(reading: &NmReading) -> NetworkObservation {
    let offline = || {
        if reading.wireless_enabled == Some(false) {
            NetworkObservation::Offline(OfflineReason::WifiDisabled)
        } else {
            NetworkObservation::Offline(OfflineReason::NetworkLost)
        }
    };
    match reading.state {
        10 | 20 | 30 | 40 => offline(),
        50 | 60 | 70 if reading.connectivity == 1 => offline(),
        50 | 60 | 70 => NetworkObservation::Online,
        _ => NetworkObservation::Unknown,
    }
}

/// Whether NetworkManager may be read: only while it owns its bus name (a call to an unowned
/// name could start a stopped NetworkManager through bus activation).
#[must_use]
pub fn nm_reads_allowed(has_owner: bool) -> bool {
    has_owner
}

/// `run` marker of the store (D-7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunMarker {
    /// The service runs (or ended without a clean stop).
    Running,
    /// Clean stop outside a system shutdown.
    Stopped,
    /// Clean stop during a system shutdown (or when that could not be read).
    Shutdown,
}

/// D-7: `Running` or `Shutdown` → one `ShutdownOrCrash` interval `[last_alive, now]` when it
/// lasted at least `OFFLINE_MIN_INTERVAL_MS`; `Stopped` → `None`.
#[must_use]
pub fn previous_run_interval(
    run: RunMarker,
    last_alive_unix_ms: u64,
    now_unix_ms: u64,
) -> Option<OfflineInterval> {
    if run == RunMarker::Stopped {
        return None;
    }
    let duration = now_unix_ms.saturating_sub(last_alive_unix_ms);
    (duration >= OFFLINE_MIN_INTERVAL_MS).then(|| {
        OfflineInterval::new(
            OfflineReason::ShutdownOrCrash,
            last_alive_unix_ms,
            now_unix_ms,
            duration,
        )
    })
}

// ---------------------------------------------------------------------------------------
// Tracker (spec §5.2, §15 F-2, §16 R2-3)
// ---------------------------------------------------------------------------------------

/// What one step produced.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TickOutcome {
    /// Intervals recorded by this step.
    pub recorded: Vec<OfflineInterval>,
    /// A notice released by this step.
    pub notice: Option<OfflineNotice>,
}

/// An outage not closed yet.
#[derive(Debug, Clone, Copy)]
struct OpenInterval {
    reason: OfflineReason,
    start_unix_ms: u64,
    start_boot_ms: u64,
}

/// Pure tracker: no clock, no I/O.
#[derive(Debug, Default)]
pub struct OfflineTracker {
    history: VecDeque<OfflineInterval>,
    open: Option<OpenInterval>,
    last: Option<ClockSample>,
    pending: Option<OfflineNotice>,
    unknown_streak: u32,
}

impl OfflineTracker {
    /// History loaded from the store (oldest first); only the newest `MAX_OFFLINE_INTERVALS`
    /// are kept.
    #[must_use]
    pub fn new(history: Vec<OfflineInterval>) -> Self {
        let skip = history.len().saturating_sub(MAX_OFFLINE_INTERVALS);
        Self {
            history: history.into_iter().skip(skip).collect(),
            ..Self::default()
        }
    }

    /// Appends `interval` (evicting the oldest beyond the bound); with `notify`, a pushing
    /// reason joins the held notice.
    fn record(&mut self, interval: OfflineInterval, notify: bool, outcome: &mut TickOutcome) {
        while self.history.len() >= MAX_OFFLINE_INTERVALS {
            self.history.pop_front();
        }
        self.history.push_back(interval);
        outcome.recorded.push(interval);
        if notify && interval.reason.pushes() {
            let notice = OfflineNotice::of(&interval);
            self.pending = Some(match self.pending {
                Some(held) => OfflineNotice::merge(&held, &notice),
                None => notice,
            });
        }
    }

    /// Closes the open outage at `at` (recorded when at least the floor).
    fn close_open(&mut self, at: ClockSample, notify: bool, outcome: &mut TickOutcome) {
        if let Some(open) = self.open.take() {
            let duration = at.boot_ms.saturating_sub(open.start_boot_ms);
            if duration >= OFFLINE_MIN_INTERVAL_MS {
                let interval =
                    OfflineInterval::new(open.reason, open.start_unix_ms, at.unix_ms, duration);
                self.record(interval, notify, outcome);
            }
        }
    }

    /// Start step: records `previous`, whose notice is held until a release.
    pub fn start(&mut self, previous: Option<OfflineInterval>, now: ClockSample) -> TickOutcome {
        let mut outcome = TickOutcome::default();
        if let Some(interval) = previous {
            self.record(interval, true, &mut outcome);
        }
        self.last = Some(now);
        outcome
    }

    /// One watcher step (spec §5.2 rules 1–4, release rule of §16 R2-3).
    pub fn tick(&mut self, now: ClockSample, observation: NetworkObservation) -> TickOutcome {
        let mut outcome = TickOutcome::default();
        if let Some(previous) = self.last {
            let slept = now
                .boot_ms
                .saturating_sub(previous.boot_ms)
                .saturating_sub(now.mono_ms.saturating_sub(previous.mono_ms));
            if slept >= OFFLINE_MIN_INTERVAL_MS {
                self.close_open(previous, true, &mut outcome);
                let interval = OfflineInterval::new(
                    OfflineReason::Sleep,
                    now.unix_ms.saturating_sub(slept),
                    now.unix_ms,
                    slept,
                );
                self.record(interval, true, &mut outcome);
            }
        }
        match observation {
            NetworkObservation::Offline(reason) => {
                self.unknown_streak = 0;
                match self.open.as_mut() {
                    None => {
                        self.open = Some(OpenInterval {
                            reason,
                            start_unix_ms: now.unix_ms,
                            start_boot_ms: now.boot_ms,
                        });
                    }
                    Some(open) => {
                        if reason == OfflineReason::WifiDisabled {
                            open.reason = OfflineReason::WifiDisabled;
                        }
                    }
                }
            }
            NetworkObservation::Online => {
                self.unknown_streak = 0;
                self.close_open(now, true, &mut outcome);
                outcome.notice = self.pending.take();
            }
            NetworkObservation::Unknown => {
                self.unknown_streak = self.unknown_streak.saturating_add(1);
                if self.unknown_streak >= OFFLINE_UNMONITORED_RELEASE_TICKS {
                    outcome.notice = self.pending.take();
                }
            }
        }
        self.last = Some(now);
        outcome
    }

    /// Clean stop: closes an open outage at `now` without any notice.
    pub fn stop(&mut self, now: ClockSample) -> TickOutcome {
        let mut outcome = TickOutcome::default();
        self.close_open(now, false, &mut outcome);
        outcome
    }

    /// Newest first.
    #[must_use]
    pub fn history_newest_first(&self) -> Vec<OfflineInterval> {
        self.history.iter().rev().copied().collect()
    }

    /// Oldest first (store order).
    #[must_use]
    pub fn history(&self) -> Vec<OfflineInterval> {
        self.history.iter().copied().collect()
    }
}

// ---------------------------------------------------------------------------------------
// Store (spec §5.3)
// ---------------------------------------------------------------------------------------

/// The parsed store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkStoreFile {
    /// Stop marker.
    pub run: RunMarker,
    /// Last sign of life (Unix ms).
    pub last_alive_unix_ms: u64,
    /// At most `MAX_OFFLINE_INTERVALS` intervals, oldest first.
    pub intervals: Vec<OfflineInterval>,
}

/// Store failure. Fixed texts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NetworkStoreError {
    /// Insecure (symlink, mode, owner, not a regular file) or oversized.
    #[error("network history store refused")]
    Refused,
    /// Not a valid store (never repaired).
    #[error("network history store malformed")]
    Malformed,
    /// An I/O operation failed.
    #[error("network history store input/output failed")]
    Io,
    /// Another writer holds the store lock.
    #[error("network history store busy")]
    Locked,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoreIn {
    version: u32,
    run: RunMarker,
    last_alive_unix_ms: u64,
    intervals: Vec<OfflineInterval>,
}

#[derive(Serialize)]
struct StoreOut<'a> {
    version: u32,
    run: RunMarker,
    last_alive_unix_ms: u64,
    intervals: &'a [OfflineInterval],
}

fn from_store_error(err: StateFileError) -> NetworkStoreError {
    match err {
        StateFileError::Insecure | StateFileError::TooLarge => NetworkStoreError::Refused,
        StateFileError::Io => NetworkStoreError::Io,
    }
}

/// `remote-network.json` (`0600`, owner-checked, `O_NOFOLLOW`, at most
/// `MAX_NETWORK_STORE_BYTES`, written under `flock` by temp file + `fsync` + `rename`).
#[derive(Clone)]
pub struct NetworkStore {
    path: PathBuf,
    owner_uid: u32,
}

impl std::fmt::Debug for NetworkStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("network history store")
    }
}

impl NetworkStore {
    /// Store at `path`, owned by `owner_uid`.
    #[must_use]
    pub fn new(path: PathBuf, owner_uid: u32) -> Self {
        Self { path, owner_uid }
    }

    /// Absent → `Ok(None)`; present → strict checks, then strict JSON.
    ///
    /// # Errors
    /// [`NetworkStoreError::Refused`], [`NetworkStoreError::Malformed`],
    /// [`NetworkStoreError::Io`].
    pub fn load(&self) -> Result<Option<NetworkStoreFile>, NetworkStoreError> {
        let read = read_owned_file(&self.path, self.owner_uid, MAX_NETWORK_STORE_BYTES)
            .map_err(from_store_error)?;
        let Some((bytes, _)) = read else {
            return Ok(None);
        };
        let parsed: StoreIn =
            serde_json::from_slice(&bytes).map_err(|_| NetworkStoreError::Malformed)?;
        if parsed.version != STORE_VERSION
            || parsed.intervals.len() > MAX_OFFLINE_INTERVALS
            || parsed
                .intervals
                .iter()
                .any(|i| i.start_unix_ms > i.end_unix_ms)
        {
            return Err(NetworkStoreError::Malformed);
        }
        Ok(Some(NetworkStoreFile {
            run: parsed.run,
            last_alive_unix_ms: parsed.last_alive_unix_ms,
            intervals: parsed.intervals,
        }))
    }

    /// One locked write (`Locked` when another holder has the lock; nothing written then).
    ///
    /// # Errors
    /// [`NetworkStoreError`].
    pub fn save(
        &self,
        file: &NetworkStoreFile,
        random: &RandomSource,
    ) -> Result<(), NetworkStoreError> {
        let _lock = match try_lock_file(&self.path, self.owner_uid) {
            Ok(Some(lock)) => lock,
            Ok(None) => return Err(NetworkStoreError::Locked),
            Err(err) => return Err(from_store_error(err)),
        };
        let dir = check_parent_dir(&self.path, self.owner_uid).map_err(from_store_error)?;
        if file.intervals.len() > MAX_OFFLINE_INTERVALS {
            return Err(NetworkStoreError::Io);
        }
        let bytes = serde_json::to_vec(&StoreOut {
            version: STORE_VERSION,
            run: file.run,
            last_alive_unix_ms: file.last_alive_unix_ms,
            intervals: &file.intervals,
        })
        .map_err(|_| NetworkStoreError::Io)?;
        if bytes.len() > MAX_NETWORK_STORE_BYTES {
            return Err(NetworkStoreError::Io);
        }
        write_atomic(&self.path, &dir, &bytes, random).map_err(from_store_error)
    }
}

// ---------------------------------------------------------------------------------------
// View (spec §5.5)
// ---------------------------------------------------------------------------------------

/// `state` of `GET /api/offline`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OfflineState {
    /// `offline_alerts` is off.
    Disabled,
    /// Recording.
    Active,
    /// The store cannot be used.
    Unavailable,
}

/// `reason` of an unavailable view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OfflineUnavailableReason {
    /// The store is invalid or insecure (never overwritten).
    StoreFailed,
}

/// Whether NetworkManager could be read at the last step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkMonitor {
    /// Not active, or no step yet.
    Unknown,
    /// The last reading succeeded.
    Active,
    /// The last reading failed (NetworkManager absent, stopped or unreachable).
    Unavailable,
}

/// JSON of `GET /api/offline` (exactly four keys).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OfflineView {
    /// State.
    pub state: OfflineState,
    /// `Some` iff `Unavailable`.
    pub reason: Option<OfflineUnavailableReason>,
    /// `Unknown` unless `Active`.
    pub network_monitor: NetworkMonitor,
    /// Newest first, empty unless `Active`.
    pub intervals: Vec<OfflineInterval>,
}

impl OfflineView {
    /// The view while `offline_alerts` is off.
    #[must_use]
    pub fn disabled() -> Self {
        Self {
            state: OfflineState::Disabled,
            reason: None,
            network_monitor: NetworkMonitor::Unknown,
            intervals: Vec::new(),
        }
    }

    /// The view of a store that cannot be used (invalid or insecure, never overwritten).
    #[must_use]
    pub fn store_failed() -> Self {
        Self {
            state: OfflineState::Unavailable,
            reason: Some(OfflineUnavailableReason::StoreFailed),
            network_monitor: NetworkMonitor::Unknown,
            intervals: Vec::new(),
        }
    }
}
