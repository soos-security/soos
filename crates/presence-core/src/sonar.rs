//! Hybrid camera scheduler of the experimental ultrasonic sonar (GitHub #819 PR 3, ADR
//! 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing", item (1) and amendment "PR 3").
//!
//! With `[presence] sonar_enabled = true` and the absence lock of #811 on, the sonar verdict of
//! the owner's user-level helper may let the camera stay off on a tick of the absence watch.
//! That is the only thing it can do: this module answers "may the camera stay off this tick?"
//! ([`CameraPlan`]) and nothing else. It takes no part in any lock or unlock decision:
//!
//! - [`CameraPlan`] has no lock and no access variant; a verdict never becomes a watch sample
//!   (there is no conversion from [`SonarVerdict`] to anything of the absence watch), so the
//!   absence watch only ever sees camera samples, and a lock still needs a camera miss;
//! - the camera may stay off only on a fresh `Present` verdict **and** when the last camera
//!   sample of the period matched the owner less than `sonar_max_unconfirmed_s` ago; any other
//!   verdict (`Absent`, `Leaving`, `Approaching`, `Unknown`), a missing, stale or future-dated
//!   report, or a camera miss means the camera samples (the camera-only #811 behaviour);
//! - the presence unlock path of locked sessions never reads it.
//!
//! The clock of this module is `CLOCK_BOOTTIME` (suspended time counts): after a resume the
//! report is stale and the confirmation bound has passed, so the camera samples at once.

use std::time::Duration;

use crate::absence_lock::WatchSample;
use crate::PresenceError;

/// `[presence] sonar_enabled` default: the sonar is off (ADR item (3)).
pub const DEFAULT_SONAR_ENABLED: bool = false;
/// Lower bound of `[presence] sonar_max_unconfirmed_s`.
pub const MIN_SONAR_MAX_UNCONFIRMED_S: u64 = 10;
/// Upper bound of `[presence] sonar_max_unconfirmed_s`.
pub const MAX_SONAR_MAX_UNCONFIRMED_S: u64 = 300;
/// Default `[presence] sonar_max_unconfirmed_s` (owner question kept open in the ADR).
pub const DEFAULT_SONAR_MAX_UNCONFIRMED_S: u64 = 60;
/// A report older than this (`CLOCK_BOOTTIME`) is stale: `Unknown`, camera-only. The helper
/// repeats its verdict every `SONAR_HEARTBEAT_MS` of `soos-sonar-helper` (1 s), so this
/// tolerates two lost reports.
pub const SONAR_REPORT_STALE_MS: u64 = 3000;
/// Reporting UIDs the inbox remembers; the least recently reporting one is evicted.
pub const MAX_SONAR_REPORTERS: usize = 8;

/// Validated `[presence] sonar_*` keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SonarConfig {
    /// Whether the daemon accepts sonar reports and the absence watch consults them.
    pub enabled: bool,
    /// Longest time the camera may stay off while the sonar says `Present`, in seconds.
    pub max_unconfirmed_s: u64,
}

impl Default for SonarConfig {
    fn default() -> Self {
        Self {
            enabled: DEFAULT_SONAR_ENABLED,
            max_unconfirmed_s: DEFAULT_SONAR_MAX_UNCONFIRMED_S,
        }
    }
}

impl SonarConfig {
    /// Checks the bound, whatever the mode.
    ///
    /// # Errors
    ///
    /// [`PresenceError::Config`] naming `[presence] sonar_max_unconfirmed_s` (never the value).
    pub fn validate(&self) -> Result<(), PresenceError> {
        if (MIN_SONAR_MAX_UNCONFIRMED_S..=MAX_SONAR_MAX_UNCONFIRMED_S)
            .contains(&self.max_unconfirmed_s)
        {
            Ok(())
        } else {
            Err(PresenceError::Config(format!(
                "[presence] sonar_max_unconfirmed_s must be an integer from \
                 {MIN_SONAR_MAX_UNCONFIRMED_S} to {MAX_SONAR_MAX_UNCONFIRMED_S}"
            )))
        }
    }

    /// The bound.
    #[must_use]
    pub const fn max_unconfirmed(&self) -> Duration {
        Duration::from_secs(self.max_unconfirmed_s)
    }

    /// The scheduler the absence watch runs: `None` when the sonar is off.
    #[must_use]
    pub fn scheduler(&self) -> Option<SonarScheduler> {
        self.enabled
            .then(|| SonarScheduler::new(self.max_unconfirmed()))
    }
}

/// The verdict class of a sonar report, as the daemon keeps it (the unknown cause is dropped).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SonarVerdict {
    /// Something holds still in front of the screen.
    Present,
    /// The room matches the empty-room baseline.
    Absent,
    /// A moving echo gets closer.
    Approaching,
    /// A moving echo gets further away.
    Leaving,
    /// No reliable answer.
    Unknown,
}

/// The latest report of one UID and when the daemon received it (`CLOCK_BOOTTIME` ns).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SonarObservation {
    /// The verdict.
    pub verdict: SonarVerdict,
    /// Receive time, `CLOCK_BOOTTIME` nanoseconds.
    pub received_ns: u64,
}

/// The latest report per reporting UID, at most [`MAX_SONAR_REPORTERS`] UIDs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SonarInbox {
    /// Most recently reporting last.
    entries: Vec<(u32, SonarObservation)>,
}

impl SonarInbox {
    /// An empty inbox.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Keeps `observation` as the latest report of `uid`, evicting the least recently reporting
    /// UID beyond [`MAX_SONAR_REPORTERS`].
    pub fn record(&mut self, uid: u32, observation: SonarObservation) {
        self.entries.retain(|(known, _)| *known != uid);
        if self.entries.len() >= MAX_SONAR_REPORTERS {
            self.entries.remove(0);
        }
        self.entries.push((uid, observation));
    }

    /// The latest report of `uid`.
    #[must_use]
    pub fn latest(&self, uid: u32) -> Option<SonarObservation> {
        self.entries
            .iter()
            .find(|(known, _)| *known == uid)
            .map(|(_, observation)| *observation)
    }

    /// Reporting UIDs remembered.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no UID is remembered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Why the camera samples on this tick. Logged as an enum, never with a level or a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CameraReason {
    /// No report from the owner's UID.
    NoReport,
    /// The latest report is older than [`SONAR_REPORT_STALE_MS`] or dated in the future.
    Stale,
    /// The sonar has no reliable answer.
    Unknown,
    /// The sonar sees an empty room: the camera confirms before any lock (#811 rule).
    Absent,
    /// The sonar sees someone leave: the camera confirms before any lock (#811 rule).
    Leaving,
    /// The sonar sees someone come closer: the camera looks.
    Approaching,
    /// The camera has not matched the owner in this period yet, or its last sample missed.
    NotConfirmed,
    /// The camera last matched the owner `sonar_max_unconfirmed_s` ago or more.
    ConfirmationDue,
}

impl CameraReason {
    /// Stable log spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoReport => "no_report",
            Self::Stale => "stale",
            Self::Unknown => "unknown",
            Self::Absent => "absent",
            Self::Leaving => "leaving",
            Self::Approaching => "approaching",
            Self::NotConfirmed => "not_confirmed",
            Self::ConfirmationDue => "confirmation_due",
        }
    }
}

/// What the absence watch does with the camera on this tick. There is no other outcome: the
/// sonar can only let the camera stay off, never lock, never grant anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraPlan {
    /// The camera samples, as without the sonar.
    Sample(CameraReason),
    /// The camera may stay off this tick: no sample, nothing recorded in the absence watch.
    StayOff,
}

/// The pure hybrid scheduler of one followed unlocked period.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SonarScheduler {
    max_unconfirmed_ns: u64,
    stale_ns: u64,
    /// `CLOCK_BOOTTIME` of the last camera sample, when it matched the owner; `None` at the
    /// start of a period and after a camera miss.
    confirmed_ns: Option<u64>,
}

impl SonarScheduler {
    /// A scheduler letting the camera stay off at most `max_unconfirmed` after a camera match.
    #[must_use]
    pub fn new(max_unconfirmed: Duration) -> Self {
        Self {
            max_unconfirmed_ns: u64::try_from(max_unconfirmed.as_nanos()).unwrap_or(u64::MAX),
            stale_ns: SONAR_REPORT_STALE_MS.saturating_mul(1_000_000),
            confirmed_ns: None,
        }
    }

    /// The bound.
    #[must_use]
    pub const fn max_unconfirmed(&self) -> Duration {
        Duration::from_nanos(self.max_unconfirmed_ns)
    }

    /// Forgets the camera confirmation (a new unlocked period, the watch reset).
    pub fn reset(&mut self) {
        self.confirmed_ns = None;
    }

    /// Whether the camera may stay off at `now_ns` (`CLOCK_BOOTTIME`) given the latest report of
    /// the owner's UID.
    #[must_use]
    pub fn plan(&self, now_ns: u64, latest: Option<SonarObservation>) -> CameraPlan {
        let Some(observation) = latest else {
            return CameraPlan::Sample(CameraReason::NoReport);
        };
        match now_ns.checked_sub(observation.received_ns) {
            Some(age) if age <= self.stale_ns => {}
            _ => return CameraPlan::Sample(CameraReason::Stale),
        }
        match observation.verdict {
            SonarVerdict::Present => {}
            SonarVerdict::Absent => return CameraPlan::Sample(CameraReason::Absent),
            SonarVerdict::Leaving => return CameraPlan::Sample(CameraReason::Leaving),
            SonarVerdict::Approaching => return CameraPlan::Sample(CameraReason::Approaching),
            SonarVerdict::Unknown => return CameraPlan::Sample(CameraReason::Unknown),
        }
        match self.confirmed_ns.map(|at| now_ns.checked_sub(at)) {
            Some(Some(since)) if since < self.max_unconfirmed_ns => CameraPlan::StayOff,
            Some(Some(_)) => CameraPlan::Sample(CameraReason::ConfirmationDue),
            // Never confirmed in this period, or a confirmation dated in the future.
            _ => CameraPlan::Sample(CameraReason::NotConfirmed),
        }
    }

    /// Folds in one camera sample of the absence watch taken at `now_ns` (`CLOCK_BOOTTIME`): a
    /// match confirms the owner, any miss clears the confirmation (the camera then samples on
    /// every due tick until it matches again).
    pub fn record_camera(&mut self, now_ns: u64, sample: WatchSample) {
        self.confirmed_ns = match sample {
            WatchSample::Seen => Some(now_ns),
            WatchSample::Missed(_) => None,
        };
    }
}
