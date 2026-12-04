//! Request bounds (spec section 3.1). Nothing is clamped: an out-of-range value is refused.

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
    pub fn new(volume_percent: u64, duration_s: u64) -> Result<Self, RequestError> {
        let volume = u8::try_from(volume_percent)
            .ok()
            .filter(|v| (MIN_VOLUME_PERCENT..=MAX_VOLUME_PERCENT).contains(v))
            .ok_or(RequestError::VolumeOutOfRange)?;
        let duration = u16::try_from(duration_s)
            .ok()
            .filter(|d| (MIN_DURATION_S..=MAX_DURATION_S).contains(d))
            .ok_or(RequestError::DurationOutOfRange)?;
        Ok(Self {
            volume_percent: volume,
            duration: Duration::from_secs(u64::from(duration)),
        })
    }

    #[must_use]
    pub const fn default_request() -> Self {
        Self {
            volume_percent: DEFAULT_VOLUME_PERCENT,
            duration: Duration::from_secs(DEFAULT_DURATION_S as u64),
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
