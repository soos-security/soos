//! The match and PAD thresholds `soos-enroll enroll` and `soos-enroll verify` apply
//! (GitHub #525, ENRL-02; ADR 2026-12-11 "CLI Enrollment and Verification Apply the Daemon
//! Thresholds").
//!
//! They are the thresholds `soos-daemon` authenticates with: the `[pipeline.thresholds]` of
//! `daemon.toml`, parsed by the shared `soos-policy` parser and validated with the same
//! security floor, or the built-in defaults when the file or the section is absent. A file
//! that exists but whose thresholds cannot be applied is refused (fail closed): soos-daemon
//! refuses to start with it, and enrolling or verifying under other thresholds would
//! misrepresent what the daemon accepts.

use std::fmt;
use std::path::Path;

use soos_camera_v4l::daemon_config::{read_daemon_config_text, DaemonConfigError};
use soos_policy::ThresholdConfig;
use soos_vision::VisionPipelineConfig;

use crate::error::EnrollmentCliError;

/// Where the applied thresholds come from, as the enrollment summary and the verification
/// report print it. Paths are sanitized for display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThresholdSource {
    /// No daemon configuration file: the built-in defaults soos-daemon also runs with.
    BuiltInDefaults,
    /// The daemon configuration at this path has no `[pipeline.thresholds]`: the defaults.
    DaemonConfigDefaults(String),
    /// `[pipeline.thresholds]` of the daemon configuration at this path.
    DaemonConfig(String),
    /// The vision pipeline was supplied by the caller of the library (tests, embedding).
    Caller,
}

impl fmt::Display for ThresholdSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BuiltInDefaults => {
                f.write_str("built-in defaults (no soos-daemon configuration file)")
            }
            Self::DaemonConfigDefaults(path) => {
                write!(f, "built-in defaults ({path} has no [pipeline.thresholds])")
            }
            Self::DaemonConfig(path) => write!(f, "{path} [pipeline.thresholds]"),
            Self::Caller => f.write_str("vision pipeline supplied by the caller"),
        }
    }
}

/// The thresholds to apply and their source.
#[derive(Debug, Clone, PartialEq)]
pub struct EnrollmentThresholds {
    /// Validated match and PAD thresholds.
    pub thresholds: ThresholdConfig,
    /// Where they come from.
    pub source: ThresholdSource,
}

/// Reads the thresholds of the daemon configuration at `config_path` with the shared bounded
/// reader. See [`enrollment_thresholds_from_read`].
///
/// # Errors
///
/// [`EnrollmentCliError::InvalidDaemonThresholds`] as described there.
pub fn read_enrollment_thresholds(
    config_path: &Path,
) -> Result<EnrollmentThresholds, EnrollmentCliError> {
    enrollment_thresholds_from_read(config_path, &read_daemon_config_text(config_path))
}

/// The thresholds of one read of the daemon configuration at `config_path`.
///
/// A missing file yields the built-in defaults; a readable file without
/// `[pipeline.thresholds]` yields the defaults too; a present section is merged over the
/// defaults and validated with the daemon's security floor.
///
/// # Errors
///
/// [`EnrollmentCliError::InvalidDaemonThresholds`] when the file exists but cannot be read
/// (not a regular file, unreadable, too large, not UTF-8) or its thresholds cannot be applied
/// (not TOML, mistyped section, value outside the domain or below the security floor). The
/// message names the file and the key, never a line of the file.
pub fn enrollment_thresholds_from_read(
    config_path: &Path,
    read: &Result<String, DaemonConfigError>,
) -> Result<EnrollmentThresholds, EnrollmentCliError> {
    let shown = soos_camera_v4l::diagnostics::sanitize_display_text(&config_path.to_string_lossy());
    let text = match read {
        Err(DaemonConfigError::NotFound) => {
            return Ok(EnrollmentThresholds {
                thresholds: ThresholdConfig::default(),
                source: ThresholdSource::BuiltInDefaults,
            });
        }
        Err(err) => {
            return Err(EnrollmentCliError::InvalidDaemonThresholds(format!(
                "soos-daemon configuration {shown} {err}"
            )));
        }
        Ok(text) => text,
    };
    match soos_policy::pipeline_thresholds_from_toml(text) {
        Ok(None) => Ok(EnrollmentThresholds {
            thresholds: ThresholdConfig::default(),
            source: ThresholdSource::DaemonConfigDefaults(shown),
        }),
        Ok(Some(thresholds)) => Ok(EnrollmentThresholds {
            thresholds,
            source: ThresholdSource::DaemonConfig(shown),
        }),
        Err(err) => Err(EnrollmentCliError::InvalidDaemonThresholds(format!(
            "soos-daemon configuration {shown}: {err}"
        ))),
    }
}

/// The vision pipeline configuration of `soos-enroll`: the applied match and PAD thresholds,
/// and the shared defaults for every other setting (as `soos-daemon` builds it).
#[must_use]
pub fn enrollment_pipeline_config(thresholds: &ThresholdConfig) -> VisionPipelineConfig {
    VisionPipelineConfig {
        match_threshold: thresholds.match_threshold(),
        pad_threshold: thresholds.pad_threshold(),
        ..VisionPipelineConfig::default()
    }
}
