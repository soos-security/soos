//! The thresholds the preview judges with (GitHub #251, #215, #920): the ones of the daemon.

#![forbid(unsafe_code)]

use std::path::Path;

use soos_enrollment_cli::{enrollment_pipeline_config, read_enrollment_thresholds};
use soos_policy::ThresholdConfig;
use soos_vision::VisionPipelineConfig;

use crate::proximity_status::{RowTone, StatusRow};

/// Said in the analysis while the thresholds of the daemon are not known.
pub const DEFAULT_THRESHOLDS: StatusRow = StatusRow {
    label: "Thresholds",
    value: "Default",
    note: "Default thresholds. The settings of this PC could not be read.",
    tone: RowTone::Warning,
};

/// Said while the file of the daemon holds other thresholds than at the start of the app.
pub const CHANGED_THRESHOLDS: StatusRow = StatusRow {
    label: "Thresholds",
    value: "Before the change",
    note:
        "The thresholds of this PC changed since soos was opened. Close soos and open it again to \
           judge with the new ones.",
    tone: RowTone::Warning,
};

/// Whether `now`, read again from the file of the daemon, is not what `config` judges with.
#[must_use]
pub fn thresholds_changed(config: &VisionPipelineConfig, now: Option<&ThresholdConfig>) -> bool {
    now.is_some_and(|now| enrollment_pipeline_config(now) != *config)
}

/// The pipeline settings of the daemon configured at `path`, and whether its thresholds could be
/// read. When they could not, the built-in ones stand in for them, and the window says so: the
/// daemon refuses to start with such a file.
pub fn daemon_pipeline_config(path: &Path) -> (VisionPipelineConfig, bool) {
    match read_enrollment_thresholds(path) {
        Ok(applied) => (enrollment_pipeline_config(&applied.thresholds), true),
        Err(cause) => {
            tracing::warn!("the preview uses the default thresholds: {cause}");
            (
                enrollment_pipeline_config(&ThresholdConfig::default()),
                false,
            )
        }
    }
}
