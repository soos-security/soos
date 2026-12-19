//! Typed errors of the helper. Every variant names a class only: no sample, level, spectrum,
//! device name or tool output is ever carried, so printing an error leaks no audio-derived
//! value (ADR 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing", item (5)).

use soos_sonar::CalibrationError;

use crate::route::RouteRefusal;

/// Why an external audio tool or stream failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioError {
    /// No accepted candidate at the fixed absolute paths (the tool is not installed, or not
    /// root-owned, or group or world writable).
    NotFound,
    /// The process could not be started or its pipes were missing.
    Spawn,
    /// A query, a start or a read passed its deadline; the child was killed and reaped.
    Timeout,
    /// A query exited with a failure status.
    Exit,
    /// A query answer was not the expected text.
    BadOutput,
    /// A query answer passed its byte bound.
    TooLarge,
    /// The capture stream ended (the tool exited or the server went away).
    EndOfStream,
    /// The run read more samples than its bound: the children are stopped and restarted.
    RunExpired,
    /// The PCM handed to the seam was out of bounds (an empty or too long ping period).
    BadEmission,
}

impl AudioError {
    /// Stable class name for the command line and the journal.
    #[must_use]
    pub const fn class(self) -> &'static str {
        match self {
            Self::NotFound => "tool-not-found",
            Self::Spawn => "spawn-failed",
            Self::Timeout => "timeout",
            Self::Exit => "tool-failed",
            Self::BadOutput => "bad-output",
            Self::TooLarge => "output-too-large",
            Self::EndOfStream => "end-of-stream",
            Self::RunExpired => "run-expired",
            Self::BadEmission => "bad-emission",
        }
    }
}

/// Why the frame alignment of a ping run failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncError {
    /// Every window was digital silence: the microphone is muted or missing.
    MicrophoneSilent,
    /// A window clipped: the input gain or the emission is too high.
    Clipped,
    /// A window had a non-finite sample or the buffer had the wrong length.
    BadFrame,
}

impl SyncError {
    /// Stable class name.
    #[must_use]
    pub const fn class(self) -> &'static str {
        match self {
            Self::MicrophoneSilent => "microphone-silent",
            Self::Clipped => "clipped",
            Self::BadFrame => "bad-frame",
        }
    }
}

/// Why the calibrated baseline kept between starts (GitHub #819 PR 4) could not be saved or
/// used. Every refusal means no emission and the camera-only watch until the owner calibrates
/// again (`soos-sonar-helper --calibrate`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaselineError {
    /// Neither an absolute `XDG_STATE_HOME` nor an absolute `HOME`: no place for the file.
    NoStateDir,
    /// No baseline file: the owner has not calibrated yet.
    Missing,
    /// The file or its directory is a link, not a regular file or directory, owned by another
    /// account, or open to the group or others.
    Unsafe,
    /// Larger than [`crate::baseline::MAX_BASELINE_BYTES`].
    TooLarge,
    /// Not a baseline record (magic, length, counts).
    Malformed,
    /// A record of another format version or DSP revision.
    Version,
    /// Recorded with another sonar configuration (band, chirp, fades, amplitude, range).
    ConfigChanged,
    /// Recorded on another built-in output or input.
    RouteChanged,
    /// The stored values no longer pass the calibration gates.
    Rejected,
    /// A read, write, sync or rename failed.
    Io,
}

impl BaselineError {
    /// Stable class name.
    #[must_use]
    pub const fn class(self) -> &'static str {
        match self {
            Self::NoStateDir => "no-state-dir",
            Self::Missing => "missing",
            Self::Unsafe => "unsafe-file",
            Self::TooLarge => "too-large",
            Self::Malformed => "malformed",
            Self::Version => "version",
            Self::ConfigChanged => "config-changed",
            Self::RouteChanged => "route-changed",
            Self::Rejected => "gates-refused",
            Self::Io => "io",
        }
    }
}

/// Every failure of a helper flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelperError {
    /// The default output or input is not the built-in speaker and microphone: nothing was
    /// emitted.
    Route(RouteRefusal),
    /// An audio tool or stream failed.
    Audio(AudioError),
    /// The ping run could not be aligned.
    Sync(SyncError),
    /// The calibration refused: the mode must stay off.
    Calibration(CalibrationError),
    /// The baseline kept between starts could not be saved or used (GitHub #819 PR 4).
    Baseline(BaselineError),
}

impl From<BaselineError> for HelperError {
    fn from(error: BaselineError) -> Self {
        Self::Baseline(error)
    }
}

impl From<AudioError> for HelperError {
    fn from(error: AudioError) -> Self {
        Self::Audio(error)
    }
}

impl From<SyncError> for HelperError {
    fn from(error: SyncError) -> Self {
        Self::Sync(error)
    }
}

impl From<CalibrationError> for HelperError {
    fn from(error: CalibrationError) -> Self {
        Self::Calibration(error)
    }
}

/// Stable class name of a calibration refusal.
#[must_use]
pub const fn calibration_class(error: CalibrationError) -> &'static str {
    match error {
        CalibrationError::NotEnoughFrames => "not-enough-frames",
        CalibrationError::TooManyFrames => "too-many-frames",
        CalibrationError::BadFrame => "bad-frame",
        CalibrationError::Clipped => "clipped",
        CalibrationError::MicrophoneSilent => "microphone-silent",
        CalibrationError::BandNotPassed => "band-not-passed",
        CalibrationError::EchoTooWeak => "echo-too-weak",
        CalibrationError::RoomNotStill => "room-not-still",
        CalibrationError::UnstableLatency => "unstable-latency",
    }
}

impl HelperError {
    /// Stable `<family> <class>` text for the command line and the journal.
    #[must_use]
    pub fn describe(self) -> String {
        match self {
            Self::Route(refusal) => format!("route {}", refusal.class()),
            Self::Audio(error) => format!("audio {}", error.class()),
            Self::Sync(error) => format!("sync {}", error.class()),
            Self::Calibration(error) => format!("calibration {}", calibration_class(error)),
            Self::Baseline(error) => format!("baseline {}", error.class()),
        }
    }

    /// Whether the failure is a refusal (the hardware or the route does not allow the mode),
    /// as opposed to a transient audio failure worth a retry. A baseline that is missing or
    /// unusable is a refusal (the owner must calibrate again); a baseline I/O failure is not.
    #[must_use]
    pub const fn is_refusal(self) -> bool {
        match self {
            Self::Route(_) | Self::Calibration(_) | Self::Sync(_) => true,
            Self::Baseline(error) => !matches!(error, BaselineError::Io),
            Self::Audio(_) => false,
        }
    }
}
