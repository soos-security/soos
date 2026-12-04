//! Request bounds (spec section 3.1). Red stub: every request is refused.

use std::time::Duration;

pub const MIN_VOLUME_PERCENT: u8 = 1;
pub const MAX_VOLUME_PERCENT: u8 = 100;
pub const DEFAULT_VOLUME_PERCENT: u8 = 100;
pub const MIN_DURATION_S: u16 = 5;
pub const MAX_DURATION_S: u16 = 120;
pub const DEFAULT_DURATION_S: u16 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RingRequest {
    volume_percent: u8,
    duration: Duration,
}

impl RingRequest {
    /// Both values are range-checked; nothing is clamped.
    pub fn new(_volume_percent: u64, _duration_s: u64) -> Result<Self, RequestError> {
        Err(RequestError::VolumeOutOfRange)
    }

    #[must_use]
    pub const fn default_request() -> Self {
        Self {
            volume_percent: 0,
            duration: Duration::ZERO,
        }
    }

    #[must_use]
    pub fn volume_percent(&self) -> u8 {
        self.volume_percent
    }

    #[must_use]
    pub fn duration(&self) -> Duration {
        self.duration
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RequestError {
    #[error("volume out of range")]
    VolumeOutOfRange,
    #[error("duration out of range")]
    DurationOutOfRange,
}
