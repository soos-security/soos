//! The operator `[pipeline.thresholds]` section of `daemon.toml` (GitHub #525, ENRL-02).
//!
//! `soos-daemon` and `soos-enroll` both apply this section, so its parser lives here, once:
//! it parses a string and performs no I/O (the callers read the file with the shared bounded
//! reader of `soos-camera-v4l`). Every present value goes through
//! [`ThresholdConfigBuilder::build_with_security_floor`](crate::ThresholdConfigBuilder::build_with_security_floor).

use core::fmt;

use serde::Deserialize;

use crate::error::PolicyError;
use crate::threshold::ThresholdConfig;

/// The keys of `[pipeline.thresholds]`. An absent key keeps the base value it is merged over.
///
/// Unknown keys are ignored, exactly as `soos-daemon` has always ignored them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
pub struct ThresholdConfigFile {
    /// Cosine match threshold override.
    pub match_threshold: Option<f32>,
    /// PAD liveness threshold override.
    pub pad_threshold: Option<f32>,
}

impl ThresholdConfigFile {
    /// Merges the present keys over `base` and validates the result against the security
    /// floor (GitHub #170, PAD-04).
    ///
    /// # Errors
    ///
    /// [`PolicyError::InvalidThreshold`] naming the key when a value is NaN, infinite, outside
    /// `[0.0, 1.0]` or below its security floor.
    pub fn apply_with_security_floor(
        self,
        base: ThresholdConfig,
    ) -> Result<ThresholdConfig, PolicyError> {
        ThresholdConfig::builder()
            .match_threshold(self.match_threshold.unwrap_or(base.match_threshold))
            .pad_threshold(self.pad_threshold.unwrap_or(base.pad_threshold))
            .build_with_security_floor()
    }
}

/// Why `[pipeline.thresholds]` could not be applied. The text names the section and never
/// echoes a line of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThresholdFileError {
    /// The text is not TOML.
    Malformed,
    /// `pipeline` is not a table.
    PipelineNotATable,
    /// `[pipeline.thresholds]` is not a table, or one of its keys is not a number.
    ThresholdsMistyped,
    /// A value fails the threshold domain or the security floor.
    Invalid(PolicyError),
}

impl fmt::Display for ThresholdFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed => f.write_str("the file is not valid TOML"),
            Self::PipelineNotATable => f.write_str("[pipeline] is not a table"),
            Self::ThresholdsMistyped => f.write_str(
                "[pipeline.thresholds] is not a table of numbers (match_threshold, pad_threshold)",
            ),
            Self::Invalid(err) => write!(f, "Invalid [pipeline.thresholds]: {err}"),
        }
    }
}

impl std::error::Error for ThresholdFileError {}

/// Reads `[pipeline.thresholds]` from the text of a `daemon.toml`.
///
/// Returns `Ok(None)` when the section is absent (the built-in defaults apply), and
/// `Ok(Some(_))` with the section merged over [`ThresholdConfig::default`] and validated
/// when it is present (an empty section yields the defaults). The other keys of the file
/// are not looked at.
///
/// # Errors
///
/// A [`ThresholdFileError`] when the text is not TOML, `pipeline` is not a table, the section
/// has the wrong shape or type, or a value fails the security floor. Callers fail closed.
pub fn pipeline_thresholds_from_toml(
    text: &str,
) -> Result<Option<ThresholdConfig>, ThresholdFileError> {
    let table: toml::Table = text.parse().map_err(|_| ThresholdFileError::Malformed)?;
    let pipeline = match table.get("pipeline") {
        None => return Ok(None),
        Some(toml::Value::Table(pipeline)) => pipeline,
        Some(_) => return Err(ThresholdFileError::PipelineNotATable),
    };
    let Some(section) = pipeline.get("thresholds") else {
        return Ok(None);
    };
    if !section.is_table() {
        return Err(ThresholdFileError::ThresholdsMistyped);
    }
    let file: ThresholdConfigFile = section
        .clone()
        .try_into()
        .map_err(|_| ThresholdFileError::ThresholdsMistyped)?;
    // Validated through `build_with_security_floor()`, the constructor operator input needs.
    file.apply_with_security_floor(ThresholdConfig::default())
        .map(Some)
        .map_err(ThresholdFileError::Invalid)
}
