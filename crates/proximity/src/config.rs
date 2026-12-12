//! Validated proximity configuration: RSSI thresholds with hysteresis, dwell times and the
//! absence timeout.

use std::fmt;

/// Weakest RSSI a BLE controller reports (dBm).
pub const RSSI_MIN_DBM: i16 = -127;
/// Strongest RSSI a BLE controller reports (dBm).
pub const RSSI_MAX_DBM: i16 = 20;
/// Smallest gap between the `Near` and `Away` thresholds (dB).
pub const MIN_HYSTERESIS_DB: i16 = 5;
/// Largest moving-median window (samples); the buffer is a fixed array of this size.
pub const MAX_WINDOW: usize = 15;
/// Shortest accepted dwell time (ms).
pub const MIN_DWELL_MS: u64 = 500;
/// Longest accepted dwell time (ms).
pub const MAX_DWELL_MS: u64 = 300_000;
/// Shortest accepted absence timeout (ms).
pub const MIN_SAMPLE_TIMEOUT_MS: u64 = 1_000;
/// Longest accepted absence timeout (ms).
pub const MAX_SAMPLE_TIMEOUT_MS: u64 = 600_000;

/// Thresholds and timings of [`crate::ProximityMachine`]. Defaults are starting points; the
/// thresholds are calibrated per device at pairing (ADR 2026-12-12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProximityConfig {
    /// A median at or above this value (dBm) counts towards `Near`.
    pub near_dbm: i16,
    /// A median at or below this value (dBm) counts towards `Away`.
    pub away_dbm: i16,
    /// Moving-median window, `1..=MAX_WINDOW` samples.
    pub window: usize,
    /// How long a strong median must hold before `Near` (ms).
    pub near_dwell_ms: u64,
    /// How long a weak median must hold before `Away` (ms).
    pub away_dwell_ms: u64,
    /// No valid sample for this long (adapter healthy) gives `Away` (ms); at least
    /// `away_dwell_ms`.
    pub sample_timeout_ms: u64,
}

impl Default for ProximityConfig {
    fn default() -> Self {
        Self {
            near_dbm: -65,
            away_dbm: -80,
            window: 5,
            near_dwell_ms: 2_000,
            away_dwell_ms: 10_000,
            sample_timeout_ms: 15_000,
        }
    }
}

/// A refused configuration value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigError {
    /// A threshold is outside `RSSI_MIN_DBM..=RSSI_MAX_DBM`.
    RssiOutOfRange,
    /// `near_dbm - away_dbm` is below `MIN_HYSTERESIS_DB`.
    HysteresisTooSmall,
    /// The window is outside `1..=MAX_WINDOW`.
    WindowOutOfRange,
    /// A dwell time is outside `MIN_DWELL_MS..=MAX_DWELL_MS`.
    DwellOutOfRange,
    /// The timeout is outside `MIN_SAMPLE_TIMEOUT_MS..=MAX_SAMPLE_TIMEOUT_MS`.
    TimeoutOutOfRange,
    /// The timeout is shorter than the away dwell time.
    TimeoutShorterThanAwayDwell,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::RssiOutOfRange => "proximity threshold outside the BLE RSSI range -127..=20 dBm",
            Self::HysteresisTooSmall => {
                "proximity near threshold must exceed the away threshold by at least 5 dB"
            }
            Self::WindowOutOfRange => "proximity median window must be 1..=15 samples",
            Self::DwellOutOfRange => "proximity dwell time must be 500..=300000 ms",
            Self::TimeoutOutOfRange => "proximity sample timeout must be 1000..=600000 ms",
            Self::TimeoutShorterThanAwayDwell => {
                "proximity sample timeout must not be shorter than the away dwell time"
            }
        };
        f.write_str(text)
    }
}

impl std::error::Error for ConfigError {}

impl ProximityConfig {
    /// Checks every bound; the machine never runs with an unchecked configuration.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let rssi = RSSI_MIN_DBM..=RSSI_MAX_DBM;
        if !rssi.contains(&self.near_dbm) || !rssi.contains(&self.away_dbm) {
            return Err(ConfigError::RssiOutOfRange);
        }
        if self.near_dbm.saturating_sub(self.away_dbm) < MIN_HYSTERESIS_DB {
            return Err(ConfigError::HysteresisTooSmall);
        }
        if !(1..=MAX_WINDOW).contains(&self.window) {
            return Err(ConfigError::WindowOutOfRange);
        }
        let dwell = MIN_DWELL_MS..=MAX_DWELL_MS;
        if !dwell.contains(&self.near_dwell_ms) || !dwell.contains(&self.away_dwell_ms) {
            return Err(ConfigError::DwellOutOfRange);
        }
        if !(MIN_SAMPLE_TIMEOUT_MS..=MAX_SAMPLE_TIMEOUT_MS).contains(&self.sample_timeout_ms) {
            return Err(ConfigError::TimeoutOutOfRange);
        }
        if self.sample_timeout_ms < self.away_dwell_ms {
            return Err(ConfigError::TimeoutShorterThanAwayDwell);
        }
        Ok(())
    }
}
