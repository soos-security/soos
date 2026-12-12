//! PXY3: validated proximity configuration (thresholds, hysteresis, dwell, timeout).

use soos_proximity::{
    ConfigError, ProximityConfig, MAX_DWELL_MS, MAX_SAMPLE_TIMEOUT_MS, MAX_WINDOW, MIN_DWELL_MS,
    MIN_HYSTERESIS_DB, RSSI_MAX_DBM, RSSI_MIN_DBM,
};

/// PXY3: the defaults are valid and keep the documented hysteresis.
#[test]
fn test_pxy3_defaults_are_valid() {
    let config = ProximityConfig::default();
    assert_eq!(config.validate(), Ok(()));
    assert!(config.near_dbm - config.away_dbm >= MIN_HYSTERESIS_DB);
    assert!(config.sample_timeout_ms >= config.away_dwell_ms);
    assert!((1..=MAX_WINDOW).contains(&config.window));
}

/// PXY3: every out-of-range field is refused with a specific error.
#[test]
fn test_pxy3_invalid_configs_are_refused() {
    let base = ProximityConfig::default();
    let cases = [
        (
            ProximityConfig {
                near_dbm: RSSI_MAX_DBM + 1,
                ..base
            },
            ConfigError::RssiOutOfRange,
        ),
        (
            ProximityConfig {
                away_dbm: RSSI_MIN_DBM - 1,
                ..base
            },
            ConfigError::RssiOutOfRange,
        ),
        (
            ProximityConfig {
                near_dbm: -70,
                away_dbm: -70 - MIN_HYSTERESIS_DB + 1,
                ..base
            },
            ConfigError::HysteresisTooSmall,
        ),
        (
            ProximityConfig {
                near_dbm: -80,
                away_dbm: -60,
                ..base
            },
            ConfigError::HysteresisTooSmall,
        ),
        (
            ProximityConfig { window: 0, ..base },
            ConfigError::WindowOutOfRange,
        ),
        (
            ProximityConfig {
                window: MAX_WINDOW + 1,
                ..base
            },
            ConfigError::WindowOutOfRange,
        ),
        (
            ProximityConfig {
                near_dwell_ms: MIN_DWELL_MS - 1,
                ..base
            },
            ConfigError::DwellOutOfRange,
        ),
        (
            ProximityConfig {
                away_dwell_ms: MAX_DWELL_MS + 1,
                ..base
            },
            ConfigError::DwellOutOfRange,
        ),
        (
            ProximityConfig {
                sample_timeout_ms: MAX_SAMPLE_TIMEOUT_MS + 1,
                ..base
            },
            ConfigError::TimeoutOutOfRange,
        ),
        (
            ProximityConfig {
                away_dwell_ms: 20_000,
                sample_timeout_ms: 19_999,
                ..base
            },
            ConfigError::TimeoutShorterThanAwayDwell,
        ),
    ];
    for (config, expected) in cases {
        assert_eq!(config.validate(), Err(expected), "{config:?}");
        assert!(!expected.to_string().is_empty());
    }
}
