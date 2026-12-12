//! Per-phone threshold calibration at pairing (GitHub #682; ADR 2026-12-12 "Proximity Pairing,
//! Calibration and the Phone Contract").
//!
//! `soos-admin proximity pair` samples the bonded phone's RSSI for a few seconds while it lies on
//! the desk. [`calibrate`] turns those samples into [`RssiThresholds`]: `near` sits
//! [`NEAR_MARGIN_DB`] below the desk median (so the desk itself reads `Near`) and `away`
//! [`CALIBRATED_HYSTERESIS_DB`] below `near`, both clamped to safe ranges. A desk weaker than
//! [`MIN_DESK_DBM`] is refused: the phone would read `Away` while on the desk.

use std::fmt;

use crate::config::{ProximityConfig, MIN_HYSTERESIS_DB, RSSI_MAX_DBM, RSSI_MIN_DBM};

/// Fewest valid samples a calibration needs.
pub const MIN_CALIBRATION_SAMPLES: usize = 5;
/// Most samples a calibration accepts (the caller bounds its buffer to this).
pub const MAX_CALIBRATION_SAMPLES: usize = 64;
/// Weakest desk median accepted (dBm).
pub const MIN_DESK_DBM: i16 = -82;
/// Gap between the desk median and the `Near` threshold (dB).
pub const NEAR_MARGIN_DB: i16 = 8;
/// Gap between the calibrated `Near` and `Away` thresholds (dB).
pub const CALIBRATED_HYSTERESIS_DB: i16 = 12;
/// Lowest accepted `Near` threshold (dBm).
pub const NEAR_DBM_MIN: i16 = -90;
/// Highest accepted `Near` threshold (dBm): a stronger one would read `Away` a step from the desk.
pub const NEAR_DBM_MAX: i16 = -45;
/// Lowest accepted `Away` threshold (dBm).
pub const AWAY_DBM_MIN: i16 = NEAR_DBM_MIN - CALIBRATED_HYSTERESIS_DB;
/// Highest accepted `Away` threshold (dBm).
pub const AWAY_DBM_MAX: i16 = NEAR_DBM_MAX - CALIBRATED_HYSTERESIS_DB;

/// A refused calibration. Carries no RSSI value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalibrationError {
    /// Fewer than [`MIN_CALIBRATION_SAMPLES`] valid samples.
    TooFewSamples,
    /// More than [`MAX_CALIBRATION_SAMPLES`] samples.
    TooManySamples,
    /// The desk median is weaker than [`MIN_DESK_DBM`].
    SignalTooWeak,
}

impl fmt::Display for CalibrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooFewSamples => {
                "the phone was not heard often enough at the desk to calibrate the thresholds"
            }
            Self::TooManySamples => "too many calibration samples",
            Self::SignalTooWeak => {
                "the phone signal at the desk is too weak to calibrate the thresholds"
            }
        })
    }
}

impl std::error::Error for CalibrationError {}

/// Calibrated `Near` / `Away` thresholds of one phone, always inside the clamps and at least
/// [`MIN_HYSTERESIS_DB`] apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RssiThresholds {
    near_dbm: i16,
    away_dbm: i16,
}

impl RssiThresholds {
    /// Checked thresholds; `None` outside `NEAR_DBM_MIN..=NEAR_DBM_MAX`,
    /// `AWAY_DBM_MIN..=AWAY_DBM_MAX`, or with a gap below [`MIN_HYSTERESIS_DB`].
    #[must_use]
    pub fn new(near_dbm: i16, away_dbm: i16) -> Option<Self> {
        let ok = (NEAR_DBM_MIN..=NEAR_DBM_MAX).contains(&near_dbm)
            && (AWAY_DBM_MIN..=AWAY_DBM_MAX).contains(&away_dbm)
            && near_dbm.saturating_sub(away_dbm) >= MIN_HYSTERESIS_DB;
        ok.then_some(Self { near_dbm, away_dbm })
    }

    /// `Near` threshold (dBm).
    #[must_use]
    pub const fn near_dbm(&self) -> i16 {
        self.near_dbm
    }

    /// `Away` threshold (dBm).
    #[must_use]
    pub const fn away_dbm(&self) -> i16 {
        self.away_dbm
    }

    /// `config` with these two thresholds; every other field is kept.
    #[must_use]
    pub const fn apply(&self, config: ProximityConfig) -> ProximityConfig {
        ProximityConfig {
            near_dbm: self.near_dbm,
            away_dbm: self.away_dbm,
            ..config
        }
    }
}

/// Thresholds from desk samples: see the module documentation.
///
/// # Errors
/// [`CalibrationError`] for too few valid samples, too many samples or a too weak desk.
pub fn calibrate(samples: &[i16]) -> Result<RssiThresholds, CalibrationError> {
    if samples.len() > MAX_CALIBRATION_SAMPLES {
        return Err(CalibrationError::TooManySamples);
    }
    let mut valid = [0_i16; MAX_CALIBRATION_SAMPLES];
    let mut count = 0_usize;
    for &sample in samples {
        if (RSSI_MIN_DBM..=RSSI_MAX_DBM).contains(&sample) {
            if let Some(slot) = valid.get_mut(count) {
                *slot = sample;
                count = count.saturating_add(1);
            }
        }
    }
    if count < MIN_CALIBRATION_SAMPLES {
        return Err(CalibrationError::TooFewSamples);
    }
    let used = valid
        .get_mut(..count)
        .ok_or(CalibrationError::TooFewSamples)?;
    used.sort_unstable();
    // Lower (weaker) middle for an even count, like `RssiFilter`.
    let median = used
        .get(count.saturating_sub(1) / 2)
        .copied()
        .ok_or(CalibrationError::TooFewSamples)?;
    if median < MIN_DESK_DBM {
        return Err(CalibrationError::SignalTooWeak);
    }
    let near = median
        .saturating_sub(NEAR_MARGIN_DB)
        .clamp(NEAR_DBM_MIN, NEAR_DBM_MAX);
    let away = near.saturating_sub(CALIBRATED_HYSTERESIS_DB);
    RssiThresholds::new(near, away).ok_or(CalibrationError::SignalTooWeak)
}
