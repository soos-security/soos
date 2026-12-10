//! Request bounds (spec sections 3.1 and 12, matrix RNG1, invariant RNG-S9).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::time::Duration;

use proptest::prelude::*;
use soos_ring::{
    RequestError, RingRequest, DEFAULT_DURATION_S, DEFAULT_VOLUME_PERCENT, MAX_DURATION_S,
    MAX_VOLUME_PERCENT, MIN_DURATION_S, MIN_VOLUME_PERCENT,
};

#[test]
fn test_rng_bound_constants_are_the_owner_decisions() {
    assert_eq!(MIN_VOLUME_PERCENT, 1);
    assert_eq!(MAX_VOLUME_PERCENT, 100);
    // Owner decision of 2026-12-10 (GitHub #741): 100 % was too loud with the PASS-style tone.
    assert_eq!(DEFAULT_VOLUME_PERCENT, 60);
    assert_eq!(MIN_DURATION_S, 5);
    assert_eq!(MAX_DURATION_S, 120);
    assert_eq!(DEFAULT_DURATION_S, 30);
}

#[test]
fn test_rng_bounds_table() {
    // (volume, duration, expected)
    type Row = (u64, u64, Result<(u8, u64), RequestError>);
    let table: [Row; 16] = [
        (1, 5, Ok((1, 5))),
        (100, 120, Ok((100, 120))),
        (50, 30, Ok((50, 30))),
        (1, 120, Ok((1, 120))),
        (100, 5, Ok((100, 5))),
        (0, 30, Err(RequestError::VolumeOutOfRange)),
        (101, 30, Err(RequestError::VolumeOutOfRange)),
        (200, 30, Err(RequestError::VolumeOutOfRange)),
        (255, 30, Err(RequestError::VolumeOutOfRange)),
        (256, 30, Err(RequestError::VolumeOutOfRange)),
        (u64::MAX, 30, Err(RequestError::VolumeOutOfRange)),
        (50, 0, Err(RequestError::DurationOutOfRange)),
        (50, 4, Err(RequestError::DurationOutOfRange)),
        (50, 121, Err(RequestError::DurationOutOfRange)),
        (50, 65_536, Err(RequestError::DurationOutOfRange)),
        (50, u64::MAX, Err(RequestError::DurationOutOfRange)),
    ];
    for (volume, duration, expected) in table {
        let got = RingRequest::new(volume, duration)
            .map(|r| (r.volume_percent(), r.duration().as_secs()));
        assert_eq!(got, expected, "volume {volume} duration {duration}");
    }
}

#[test]
fn test_rng_zero_is_never_default_never_off() {
    assert_eq!(
        RingRequest::new(0, 30),
        Err(RequestError::VolumeOutOfRange),
        "volume 0 is out of range, not 'default' and not 'off'"
    );
    assert_eq!(
        RingRequest::new(50, 0),
        Err(RequestError::DurationOutOfRange),
        "duration 0 is out of range, not 'default'"
    );
}

#[test]
fn test_rng_over_range_is_refused_never_clamped() {
    assert!(RingRequest::new(101, 30).is_err());
    assert!(RingRequest::new(50, 121).is_err());
    // A clamped value would let the phone believe the ring was quieter or shorter.
    for v in [101_u64, 150, 1_000, 65_536] {
        assert!(RingRequest::new(v, 30).is_err(), "volume {v}");
    }
}

#[test]
fn test_rng_default_request_is_60_percent_30_seconds() {
    // GitHub #741: the default volume is 60 % (was 100 %).
    let d = RingRequest::default_request();
    assert_eq!(d.volume_percent(), 60);
    assert_eq!(d.duration(), Duration::from_secs(30));
    assert_eq!(RingRequest::new(60, 30), Ok(d));
}

#[test]
fn test_rng_request_error_messages_are_fixed_text() {
    assert_eq!(
        RequestError::VolumeOutOfRange.to_string(),
        "volume out of range"
    );
    assert_eq!(
        RequestError::DurationOutOfRange.to_string(),
        "duration out of range"
    );
}

proptest! {
    #[test]
    fn prop_rng_request_never_panics_and_never_clamps(volume in any::<u64>(), duration in any::<u64>()) {
        let volume_ok = (u64::from(MIN_VOLUME_PERCENT)..=u64::from(MAX_VOLUME_PERCENT)).contains(&volume);
        let duration_ok = (u64::from(MIN_DURATION_S)..=u64::from(MAX_DURATION_S)).contains(&duration);
        match RingRequest::new(volume, duration) {
            Ok(r) => {
                prop_assert!(volume_ok && duration_ok);
                prop_assert_eq!(u64::from(r.volume_percent()), volume);
                prop_assert_eq!(r.duration(), Duration::from_secs(duration));
            }
            Err(RequestError::VolumeOutOfRange) => prop_assert!(!volume_ok),
            Err(RequestError::DurationOutOfRange) => prop_assert!(volume_ok && !duration_ok),
        }
    }
}
