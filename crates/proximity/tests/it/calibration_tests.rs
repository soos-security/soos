//! PXY32: per-phone threshold calibration at pairing (GitHub #682, ADR 2026-12-12 "Proximity
//! Pairing, Calibration and the Phone Contract").

use proptest::prelude::*;
use soos_proximity::{
    calibrate, CalibrationError, ProximityConfig, RssiThresholds, AWAY_DBM_MAX, AWAY_DBM_MIN,
    CALIBRATED_HYSTERESIS_DB, MAX_CALIBRATION_SAMPLES, MIN_CALIBRATION_SAMPLES, MIN_DESK_DBM,
    MIN_HYSTERESIS_DB, NEAR_DBM_MAX, NEAR_DBM_MIN, NEAR_MARGIN_DB,
};

/// PXY32: the documented constants.
#[test]
fn test_pxy32_constants() {
    assert_eq!(MIN_CALIBRATION_SAMPLES, 5);
    assert_eq!(MAX_CALIBRATION_SAMPLES, 64);
    assert_eq!(MIN_DESK_DBM, -82);
    assert_eq!(NEAR_MARGIN_DB, 8);
    assert_eq!(CALIBRATED_HYSTERESIS_DB, 12);
    assert_eq!((NEAR_DBM_MIN, NEAR_DBM_MAX), (-90, -45));
    assert_eq!((AWAY_DBM_MIN, AWAY_DBM_MAX), (-102, -57));
}

/// PXY32: a typical desk reading gives near = median − 8 and away = near − 12.
#[test]
fn test_pxy32_desk_median_sets_the_thresholds() {
    let t = calibrate(&[-60, -62, -61, -59, -63, -60, -61]).unwrap();
    assert_eq!(t.near_dbm(), -61 - NEAR_MARGIN_DB);
    assert_eq!(t.away_dbm(), t.near_dbm() - CALIBRATED_HYSTERESIS_DB);
    // An even count takes the lower (weaker) middle, like `RssiFilter`.
    let t = calibrate(&[-50, -52, -54, -56, -58, -60]).unwrap();
    assert_eq!(t.near_dbm(), -56 - NEAR_MARGIN_DB);
}

/// PXY32: a very strong desk reading is clamped to `NEAR_DBM_MAX`, a weak one to `NEAR_DBM_MIN`.
#[test]
fn test_pxy32_thresholds_are_clamped() {
    let strong = calibrate(&[-20; 8]).unwrap();
    assert_eq!(strong.near_dbm(), NEAR_DBM_MAX);
    assert_eq!(strong.away_dbm(), NEAR_DBM_MAX - CALIBRATED_HYSTERESIS_DB);
    let weak = calibrate(&[MIN_DESK_DBM; 8]).unwrap();
    assert_eq!(weak.near_dbm(), NEAR_DBM_MIN);
    assert_eq!(weak.away_dbm(), AWAY_DBM_MIN);
    // The desk itself always reads Near after calibration.
    for desk in MIN_DESK_DBM..=0 {
        let t = calibrate(&[desk; 5]).unwrap();
        assert!(
            desk >= t.near_dbm(),
            "desk {desk} below near {}",
            t.near_dbm()
        );
    }
}

/// PXY32: too few valid samples, too many samples and a desk weaker than −82 dBm are refused;
/// samples outside the BLE RSSI range are ignored, never used.
#[test]
fn test_pxy32_refusals() {
    assert_eq!(calibrate(&[]), Err(CalibrationError::TooFewSamples));
    assert_eq!(calibrate(&[-60; 4]), Err(CalibrationError::TooFewSamples));
    // 127 is BlueZ's "no RSSI" value, -128 is below the range: both are dropped.
    assert_eq!(
        calibrate(&[-60, -60, -60, -60, 127, -128, 21]),
        Err(CalibrationError::TooFewSamples)
    );
    assert_eq!(
        calibrate(&[-60; MAX_CALIBRATION_SAMPLES + 1]),
        Err(CalibrationError::TooManySamples)
    );
    assert!(calibrate(&[-60; MAX_CALIBRATION_SAMPLES]).is_ok());
    assert_eq!(
        calibrate(&[MIN_DESK_DBM - 1; 10]),
        Err(CalibrationError::SignalTooWeak)
    );
    let t = calibrate(&[-60, -60, -60, -60, -60, 127, 127, 127, 127, 127, 127]).unwrap();
    assert_eq!(t.near_dbm(), -68);
}

/// PXY32: `CalibrationError` names no value.
#[test]
fn test_pxy32_errors_carry_no_value() {
    for error in [
        CalibrationError::TooFewSamples,
        CalibrationError::TooManySamples,
        CalibrationError::SignalTooWeak,
    ] {
        let shown = format!("{error} {error:?}");
        assert!(!shown.contains("-8") && !shown.contains("-6"), "{shown}");
    }
}

/// PXY32: `RssiThresholds::new` enforces the clamps and the hysteresis; the defaults pass;
/// `apply` replaces only the two thresholds and keeps a valid configuration.
#[test]
fn test_pxy32_thresholds_validation_and_apply() {
    let defaults = ProximityConfig::default();
    assert!(RssiThresholds::new(defaults.near_dbm, defaults.away_dbm).is_some());
    assert!(RssiThresholds::new(NEAR_DBM_MAX + 1, -70).is_none());
    assert!(RssiThresholds::new(NEAR_DBM_MIN - 1, AWAY_DBM_MIN).is_none());
    assert!(RssiThresholds::new(-60, AWAY_DBM_MAX + 1).is_none());
    assert!(RssiThresholds::new(-90, AWAY_DBM_MIN - 1).is_none());
    assert!(RssiThresholds::new(-70, -70 - MIN_HYSTERESIS_DB + 1).is_none());
    let t = RssiThresholds::new(-70, -70 - MIN_HYSTERESIS_DB).unwrap();
    let applied = t.apply(defaults);
    assert_eq!((applied.near_dbm, applied.away_dbm), (-70, -75));
    assert_eq!(applied.window, defaults.window);
    assert_eq!(applied.near_dwell_ms, defaults.near_dwell_ms);
    assert_eq!(applied.away_dwell_ms, defaults.away_dwell_ms);
    assert_eq!(applied.sample_timeout_ms, defaults.sample_timeout_ms);
    assert_eq!(applied.validate(), Ok(()));
}

proptest! {
    /// PXY32: whatever the samples, a calibration is either refused or valid, inside its clamps,
    /// and applies to a valid configuration.
    #[test]
    fn test_pxy32_calibration_is_always_clamped(
        samples in proptest::collection::vec(any::<i16>(), 0..80)
    ) {
        if let Ok(t) = calibrate(&samples) {
            prop_assert!((NEAR_DBM_MIN..=NEAR_DBM_MAX).contains(&t.near_dbm()));
            prop_assert!((AWAY_DBM_MIN..=AWAY_DBM_MAX).contains(&t.away_dbm()));
            prop_assert_eq!(t.near_dbm() - t.away_dbm(), CALIBRATED_HYSTERESIS_DB);
            prop_assert_eq!(t.apply(ProximityConfig::default()).validate(), Ok(()));
        }
    }
}
