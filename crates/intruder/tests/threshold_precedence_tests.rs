//! Contract of the threshold precedence rule (GitHub #839, architect spec
//! `AI/architect_spec_intruder_threshold_phone.md` D-1, §3.2 `effective_threshold`; test
//! contract §10 tests 11 to 14; matrix ITA65).
//!
//! The D-1 table: a readable, valid file gives its value (source `Phone`); a missing file
//! gives the `remote.toml` value (source `RemoteToml`); an unreadable or invalid file gives
//! the `remote.toml` value too, flagged `file_unreadable`.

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

use proptest::prelude::*;

use soos_intruder::{
    effective_threshold, EffectiveThreshold, StateFileError, Threshold, ThresholdSource,
};

fn threshold(n: u64) -> Threshold {
    Threshold::new(n).unwrap()
}

/// Every `StateFileError` variant (the reader never returns `UnsafeDir`, but the rule is
/// total).
const ERRORS: [StateFileError; 7] = [
    StateFileError::NotRegular,
    StateFileError::WrongOwner,
    StateFileError::InsecureMode,
    StateFileError::TooLarge,
    StateFileError::Malformed,
    StateFileError::UnsafeDir,
    StateFileError::Io,
];

/// ITA65 (test 11): no file → the `remote.toml` value, source `RemoteToml`, not flagged.
#[test]
fn test_ita65_effective_missing_file_is_remote_toml() {
    for config in [1_u64, 5, 10] {
        assert_eq!(
            effective_threshold(threshold(config), Ok(None)),
            EffectiveThreshold {
                threshold: threshold(config),
                source: ThresholdSource::RemoteToml,
                file_unreadable: false,
            },
            "config {config}"
        );
    }
}

/// ITA65 (test 12): a valid file wins over `remote.toml`, also when equal, lower or higher.
#[test]
fn test_ita65_effective_valid_file_wins() {
    for (config, file) in [(5_u64, 4_u64), (3, 3), (2, 9), (10, 1)] {
        assert_eq!(
            effective_threshold(threshold(config), Ok(Some(threshold(file)))),
            EffectiveThreshold {
                threshold: threshold(file),
                source: ThresholdSource::Phone,
                file_unreadable: false,
            },
            "config {config}, file {file}"
        );
    }
}

/// ITA65 (test 13): every `StateFileError` gives the `remote.toml` value, flagged; never the
/// default 3 when the config says otherwise, never a "last good" value.
#[test]
fn test_ita65_effective_unreadable_file_is_remote_toml_flagged() {
    for error in ERRORS {
        for config in [1_u64, 5, 10] {
            assert_eq!(
                effective_threshold(threshold(config), Err(error)),
                EffectiveThreshold {
                    threshold: threshold(config),
                    source: ThresholdSource::RemoteToml,
                    file_unreadable: true,
                },
                "{error:?}, config {config}"
            );
        }
    }
}

/// The file outcome of the proptest.
fn any_file() -> impl Strategy<Value = Result<Option<Threshold>, StateFileError>> {
    prop_oneof![
        Just(Ok(None)),
        (1_u64..=10).prop_map(|n| Ok(Some(Threshold::new(n).unwrap()))),
        (0_usize..ERRORS.len()).prop_map(|i| Err(ERRORS[i])),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// ITA65 (test 14): for every config 1..=10 and file outcome, the result equals the D-1
    /// table.
    #[test]
    fn test_ita65_effective_precedence_proptest(config in 1_u64..=10, file in any_file()) {
        let expected = match file {
            Ok(Some(t)) => EffectiveThreshold {
                threshold: t,
                source: ThresholdSource::Phone,
                file_unreadable: false,
            },
            Ok(None) => EffectiveThreshold {
                threshold: threshold(config),
                source: ThresholdSource::RemoteToml,
                file_unreadable: false,
            },
            Err(_) => EffectiveThreshold {
                threshold: threshold(config),
                source: ThresholdSource::RemoteToml,
                file_unreadable: true,
            },
        };
        prop_assert_eq!(effective_threshold(threshold(config), file), expected);
    }
}
