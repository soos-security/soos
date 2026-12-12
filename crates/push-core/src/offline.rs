//! The back-online notice of the offline history (GitHub #671; ADR 2026-10-13 "Offline History
//! and Back-Online Push Notifications in `soos-remote`"; architect spec
//! `AI/architect_spec_remote_offline_alerts.md` §5.1): the fixed reason enum, the recorded
//! interval, the notice the push scheduler merges and the payload builder reads, and the
//! duration label of the notification body.
//!
//! Every item lived in `crates/remote/src/offline.rs` and is re-exported there at its former
//! path; the NetworkManager poller, the tracker, the `remote-network.json` store and the runtime
//! stay in the companion.

use serde::{Deserialize, Serialize};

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
