//! Experimental sonar row of the Live Inspection telemetry card (GitHub #819 PR 4; ADR
//! 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing", amendment "PR 4").
//!
//! One read-only row, enums only: whether `[presence] sonar_enabled` of `daemon.toml` turns the
//! experimental sonar of the absence lock on. The GUI depends on neither `soos-sonar` nor
//! `soos-admin-cli`, plays and records nothing, and never validates a setting (soos-daemon does,
//! and refuses to start on a bad one): anything it does not recognise, or cannot read, is
//! "unknown". The row is hidden while the sonar is off, so a PC that never turned the experiment
//! on shows no sonar row at all (the rule of the security key rows).

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::proximity_status::{RowTone, StatusRow};

/// Shortest delay between two reads of `daemon.toml`.
pub const SONAR_POLL_INTERVAL: Duration = Duration::from_secs(2);

/// What `daemon.toml` says about the sonar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SonarView {
    /// `sonar_enabled` false or absent, or no `daemon.toml` (the daemon default).
    Off,
    /// `sonar_enabled = true` with `absence_lock = "on"`.
    On,
    /// `sonar_enabled = true` without the absence lock: soos-daemon refuses to start.
    OnWithoutAbsenceLock,
    /// Unreadable `daemon.toml`, invalid TOML or a value that is not a boolean.
    Unknown,
}

/// Maps the `[presence]` keys of a `daemon.toml` text to the display enum.
#[must_use]
pub fn parse_sonar_view(text: &str) -> SonarView {
    let Ok(root) = text.parse::<toml::Table>() else {
        return SonarView::Unknown;
    };
    let presence = match root.get("presence") {
        None => return SonarView::Off,
        Some(toml::Value::Table(table)) => table,
        Some(_) => return SonarView::Unknown,
    };
    match presence.get("sonar_enabled") {
        None | Some(toml::Value::Boolean(false)) => SonarView::Off,
        Some(toml::Value::Boolean(true)) => match presence.get("absence_lock") {
            Some(toml::Value::String(mode)) if mode == "on" => SonarView::On,
            _ => SonarView::OnWithoutAbsenceLock,
        },
        Some(_) => SonarView::Unknown,
    }
}

/// Reads the sonar setting of the daemon configuration at `path` through the bounded reader the
/// GUI already uses for `daemon.toml`. A missing file is the daemon default (off); any other
/// error is unknown.
#[must_use]
pub fn read_sonar_view(path: &Path) -> SonarView {
    use soos_camera_v4l::daemon_config::{read_daemon_config_text, DaemonConfigError};
    match read_daemon_config_text(path) {
        Ok(text) => parse_sonar_view(&text),
        Err(DaemonConfigError::NotFound) => SonarView::Off,
        Err(_) => SonarView::Unknown,
    }
}

/// The row of `view`.
#[must_use]
pub fn sonar_row(view: SonarView) -> StatusRow {
    let (value, note, tone) = match view {
        SonarView::Off => ("Off", "Experimental.", RowTone::Muted),
        SonarView::On => (
            "On, experimental",
            "The camera still confirms that you are there. Sound never unlocks this PC.",
            RowTone::Good,
        ),
        SonarView::OnWithoutAbsenceLock => (
            "On, needs the automatic lock",
            "The service refuses to start until Lock when I leave the camera is on.",
            RowTone::Warning,
        ),
        SonarView::Unknown => (
            "Not known",
            "The settings of the service could not be read.",
            RowTone::Muted,
        ),
    };
    StatusRow {
        label: "Ultrasonic sensing",
        value,
        note,
        tone,
    }
}

/// The row the card shows: none while the sonar is off.
#[must_use]
pub fn shown_sonar_row(view: SonarView) -> Option<StatusRow> {
    (view != SonarView::Off).then(|| sonar_row(view))
}

/// Rereads `daemon.toml` at most every [`SONAR_POLL_INTERVAL`] (one bounded read).
#[derive(Debug)]
pub struct SonarPoll {
    /// `daemon.toml`; `None`: never reads (README capture).
    path: Option<PathBuf>,
    last: Option<Instant>,
    view: SonarView,
}

impl SonarPoll {
    /// A poll of `daemon_config`; performs no I/O.
    #[must_use]
    pub fn new(daemon_config: PathBuf) -> Self {
        Self {
            path: Some(daemon_config),
            last: None,
            view: SonarView::Off,
        }
    }

    /// A poll that never reads and always answers [`SonarView::Off`] (synthetic captures).
    #[must_use]
    pub fn disabled() -> Self {
        Self {
            path: None,
            last: None,
            view: SonarView::Off,
        }
    }

    /// The view at `now`, read again when the last read is older than the interval.
    pub fn view_at(&mut self, now: Instant) -> SonarView {
        let Some(path) = self.path.as_ref() else {
            return SonarView::Off;
        };
        let due = self
            .last
            .is_none_or(|at| now.saturating_duration_since(at) >= SONAR_POLL_INTERVAL);
        if due {
            self.view = read_sonar_view(path);
            self.last = Some(now);
        }
        self.view
    }
}
