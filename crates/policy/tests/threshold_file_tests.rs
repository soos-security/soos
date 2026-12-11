//! Contractual tests for the shared `[pipeline.thresholds]` parser (GitHub #525, ENRL-02).
//!
//! `soos-daemon` and `soos-enroll` read the same operator section of `daemon.toml`. The parser
//! lives in `soos-policy` (no I/O, parse from a string), so both apply exactly the same
//! override and security floor: an absent section means the built-in defaults, a present
//! section is merged over the defaults and validated with `build_with_security_floor`, and
//! anything that cannot be read as that section is an error (fail closed).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::float_cmp,
    reason = "Contractual integration tests use expect and unwrap for test assertions"
)]

use soos_policy::{
    pipeline_thresholds_from_toml, PolicyError, ThresholdConfig, ThresholdConfigFile,
    ThresholdFileError,
};

/// ETH1: a file without `[pipeline.thresholds]` configures nothing (the defaults apply).
#[test]
fn test_eth_absent_section_is_not_configured() {
    for text in [
        "",
        "log_level = \"info\"\n",
        "[pipeline]\ncamera_device = \"/dev/video0\"\n",
        "[socket]\nsocket_mode = 432\n[pipeline]\nwarmup_frames = 3\n",
    ] {
        assert_eq!(
            pipeline_thresholds_from_toml(text).unwrap(),
            None,
            "no [pipeline.thresholds] in {text:?}"
        );
    }
}

/// ETH2: a present section overrides the defaults key by key.
#[test]
fn test_eth_present_section_overrides_the_defaults() {
    let both = pipeline_thresholds_from_toml(
        "[pipeline.thresholds]\nmatch_threshold = 0.6\npad_threshold = 0.95\n",
    )
    .unwrap()
    .expect("configured");
    assert_eq!(both.match_threshold(), 0.6);
    assert_eq!(both.pad_threshold(), 0.95);

    let pad_only = pipeline_thresholds_from_toml("[pipeline.thresholds]\npad_threshold = 0.95\n")
        .unwrap()
        .expect("configured");
    assert_eq!(
        pad_only.match_threshold(),
        ThresholdConfig::DEFAULT_MATCH_THRESHOLD
    );
    assert_eq!(pad_only.pad_threshold(), 0.95);

    let empty = pipeline_thresholds_from_toml("[pipeline.thresholds]\n")
        .unwrap()
        .expect("an empty section is still a configured section");
    assert_eq!(empty, ThresholdConfig::default());
}

/// ETH3: the other `[pipeline]` keys never change the thresholds, whatever their type.
#[test]
fn test_eth_other_pipeline_keys_are_ignored() {
    let config = pipeline_thresholds_from_toml(
        "[pipeline]\ncamera_device = 7\nwarmup_frames = \"x\"\n\
         [pipeline.thresholds]\npad_threshold = 0.9\n",
    )
    .unwrap()
    .expect("configured");
    assert_eq!(config.pad_threshold(), 0.9);
}

/// ETH4: the security floor of the daemon applies (GitHub #170): below the floor, out of
/// range or not finite is refused and names the key.
#[test]
fn test_eth_security_floor_is_enforced() {
    for (text, key) in [
        (
            "[pipeline.thresholds]\npad_threshold = 0.2\n",
            "pad_threshold",
        ),
        (
            "[pipeline.thresholds]\npad_threshold = 0.0\n",
            "pad_threshold",
        ),
        (
            "[pipeline.thresholds]\nmatch_threshold = 0.1\n",
            "match_threshold",
        ),
        (
            "[pipeline.thresholds]\nmatch_threshold = 1.5\n",
            "match_threshold",
        ),
        (
            "[pipeline.thresholds]\npad_threshold = nan\n",
            "pad_threshold",
        ),
        (
            "[pipeline.thresholds]\npad_threshold = inf\n",
            "pad_threshold",
        ),
    ] {
        match pipeline_thresholds_from_toml(text) {
            Err(ThresholdFileError::Invalid(PolicyError::InvalidThreshold { name, .. })) => {
                assert_eq!(name, key, "{text:?}");
            }
            other => panic!("{text:?} must be refused on {key}, got {other:?}"),
        }
    }
}

/// ETH5: a section of the wrong shape or type is refused, never ignored.
#[test]
fn test_eth_mistyped_section_is_refused() {
    for text in [
        "[pipeline]\nthresholds = 3\n",
        "[pipeline.thresholds]\npad_threshold = \"high\"\n",
        "[pipeline.thresholds]\nmatch_threshold = [0.5]\n",
    ] {
        assert_eq!(
            pipeline_thresholds_from_toml(text),
            Err(ThresholdFileError::ThresholdsMistyped),
            "{text:?}"
        );
    }
}

/// ETH6: a file that is not TOML, or whose `pipeline` is not a table, is refused: the
/// thresholds it holds cannot be known.
#[test]
fn test_eth_unparseable_file_is_refused() {
    assert_eq!(
        pipeline_thresholds_from_toml("[pipeline\npad_threshold = 0.9\n"),
        Err(ThresholdFileError::Malformed)
    );
    assert_eq!(
        pipeline_thresholds_from_toml("pipeline = 1\n"),
        Err(ThresholdFileError::PipelineNotATable)
    );
}

/// ETH7: the error text names the section and never echoes a file line.
#[test]
fn test_eth_error_messages_name_the_section() {
    let malformed = ThresholdFileError::Malformed.to_string();
    assert!(malformed.contains("TOML"), "{malformed}");
    let mistyped = ThresholdFileError::ThresholdsMistyped.to_string();
    assert!(mistyped.contains("[pipeline.thresholds]"), "{mistyped}");
    let not_table = ThresholdFileError::PipelineNotATable.to_string();
    assert!(not_table.contains("[pipeline]"), "{not_table}");
    let invalid = pipeline_thresholds_from_toml("[pipeline.thresholds]\npad_threshold = 0.2\n")
        .unwrap_err()
        .to_string();
    assert!(invalid.contains("pad_threshold"), "{invalid}");
    assert!(invalid.contains("security floor"), "{invalid}");
}

/// ETH8: the deserializable section merges over any base and applies the floor (the daemon
/// merges it over its current thresholds).
#[test]
fn test_eth_config_file_applies_over_a_base() {
    let base = ThresholdConfig::builder()
        .match_threshold(0.55)
        .pad_threshold(0.9)
        .build_with_security_floor()
        .unwrap();
    let file = ThresholdConfigFile {
        match_threshold: None,
        pad_threshold: Some(0.93),
    };
    let applied = file.apply_with_security_floor(base).unwrap();
    assert_eq!(applied.match_threshold(), 0.55);
    assert_eq!(applied.pad_threshold(), 0.93);

    let unset = ThresholdConfigFile::default()
        .apply_with_security_floor(base)
        .unwrap();
    assert_eq!(unset, base);

    let too_low = ThresholdConfigFile {
        match_threshold: Some(0.2),
        pad_threshold: None,
    };
    assert!(matches!(
        too_low.apply_with_security_floor(base),
        Err(PolicyError::InvalidThreshold {
            name: "match_threshold",
            ..
        })
    ));
}
