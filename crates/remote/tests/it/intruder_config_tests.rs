//! Configuration of the intruder alarm (GitHub #743, architect spec
//! `AI/architect_spec_intruder_alarm.md` §1b.3; test contract §1b.11 test 14, finding F12;
//! matrix ITA5). Pure parsing over text, plus the bounded file load whose errors the binary
//! maps to `EXIT_CONFIG` (78).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use soos_intruder::Threshold;
use soos_remote::config::{load_config, parse_config, ConfigError, IntruderConfig, RemoteConfig};
use soos_remote::EXIT_CONFIG;

const RUNTIME_DIR: &str = "/run/user/1000";
const LOGINS: &str = "allowed_logins = [\"owner@example.com\"]\n";
const RP: &str = "rp_id = \"pc.tail1234.ts.net\"\n";
/// Both prerequisites of the alarm.
const PREREQ: &str = "password_alerts = true\nring = true\n";

fn parse(extra: &str) -> Result<RemoteConfig, ConfigError> {
    parse_config(
        &format!("{LOGINS}{RP}{extra}"),
        Some(Path::new(RUNTIME_DIR)),
    )
}

fn threshold(n: u64) -> Threshold {
    Threshold::new(n).unwrap()
}

/// ITA5 (test 14): absent keys mean off with threshold 3.
#[test]
fn test_ita5_intruder_alarm_off_by_default() {
    let config = parse("").unwrap();
    assert_eq!(
        config.intruder,
        IntruderConfig {
            enabled: false,
            threshold: Threshold::default_threshold(),
        }
    );
    assert_eq!(IntruderConfig::default().threshold.get(), 3);
    assert!(!IntruderConfig::default().enabled);
    assert!(!parse(PREREQ).unwrap().intruder.enabled);
    assert!(
        !parse(&format!("{PREREQ}intruder_alarm = false\n"))
            .unwrap()
            .intruder
            .enabled
    );
}

/// ITA5 (test 14): on with both prerequisites, the threshold is read.
#[test]
fn test_ita5_intruder_alarm_on_with_prerequisites() {
    let config = parse(&format!("{PREREQ}intruder_alarm = true\n")).unwrap();
    assert_eq!(
        config.intruder,
        IntruderConfig {
            enabled: true,
            threshold: threshold(3),
        }
    );
    for n in [1_u64, 2, 5, 10] {
        let config = parse(&format!(
            "{PREREQ}intruder_alarm = true\nintruder_alarm_threshold = {n}\n"
        ))
        .unwrap();
        assert!(config.intruder.enabled);
        assert_eq!(u64::from(config.intruder.threshold.get()), n);
    }
}

/// ITA5 (test 14): the two prerequisite errors, password alerts checked first.
#[test]
fn test_ita5_intruder_alarm_prerequisites() {
    assert_eq!(
        parse("ring = true\nintruder_alarm = true\n").map(|c| c.intruder),
        Err(ConfigError::IntruderAlarmRequiresPasswordAlerts)
    );
    assert_eq!(
        parse("password_alerts = false\nring = true\nintruder_alarm = true\n").map(|c| c.intruder),
        Err(ConfigError::IntruderAlarmRequiresPasswordAlerts)
    );
    assert_eq!(
        parse("password_alerts = true\nintruder_alarm = true\n").map(|c| c.intruder),
        Err(ConfigError::IntruderAlarmRequiresRing)
    );
    assert_eq!(
        parse("password_alerts = true\nring = false\nintruder_alarm = true\n").map(|c| c.intruder),
        Err(ConfigError::IntruderAlarmRequiresRing)
    );
    assert_eq!(
        parse("intruder_alarm = true\n").map(|c| c.intruder),
        Err(ConfigError::IntruderAlarmRequiresPasswordAlerts),
        "password alerts first, then ring"
    );
    assert_eq!(
        ConfigError::IntruderAlarmRequiresPasswordAlerts.to_string(),
        "intruder_alarm requires password_alerts"
    );
    assert_eq!(
        ConfigError::IntruderAlarmRequiresRing.to_string(),
        "intruder_alarm requires ring"
    );
}

/// ITA5 (test 14): the ring's own check (`rp_id`) runs before the alarm checks.
#[test]
fn test_ita5_intruder_alarm_checks_run_after_ring_check() {
    let text = format!("{LOGINS}password_alerts = true\nring = true\nintruder_alarm = true\n");
    assert_eq!(
        parse_config(&text, Some(Path::new(RUNTIME_DIR))).map(|c| c.intruder),
        Err(ConfigError::RingRequiresRpId)
    );
}

/// ITA5 (test 14): integers outside 1..=10 are `IntruderThreshold`, feature on or off.
#[test]
fn test_ita5_intruder_threshold_out_of_range() {
    for n in ["0", "-1", "11", "255", "9223372036854775807"] {
        for feature in ["intruder_alarm = true\n", ""] {
            assert_eq!(
                parse(&format!(
                    "{PREREQ}{feature}intruder_alarm_threshold = {n}\n"
                ))
                .map(|c| c.intruder),
                Err(ConfigError::IntruderThreshold),
                "{n} ({feature:?})"
            );
        }
    }
    assert_eq!(
        ConfigError::IntruderThreshold.to_string(),
        "intruder_alarm_threshold out of range (1..=10)"
    );
}

/// ITA5 (test 14, F12): a float or string threshold and a non-bool `intruder_alarm` are
/// `Syntax`.
#[test]
fn test_ita5_intruder_type_errors_are_syntax() {
    for bad in [
        "intruder_alarm = true\nintruder_alarm_threshold = 2.5\n",
        "intruder_alarm = true\nintruder_alarm_threshold = \"3\"\n",
        "intruder_alarm = \"yes\"\n",
        "intruder_alarm = 1\n",
    ] {
        assert_eq!(
            parse(&format!("{PREREQ}{bad}")).map(|c| c.intruder),
            Err(ConfigError::Syntax),
            "{bad}"
        );
    }
}

/// ITA5 (test 14): a valid threshold with the feature off is accepted and unused.
#[test]
fn test_ita5_intruder_threshold_with_feature_off_is_accepted() {
    let config = parse("intruder_alarm_threshold = 5\n").unwrap();
    assert!(!config.intruder.enabled);
    assert_eq!(config.intruder.threshold.get(), 5);
}

/// ITA5 (test 14): the file load refuses the same configurations (the binary exits
/// `EXIT_CONFIG` = 78 on every `ConfigError`).
#[test]
fn test_ita5_intruder_config_errors_exit_78() {
    assert_eq!(EXIT_CONFIG, 78);
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let path = dir.path().join("remote.toml");
    for (extra, error) in [
        (
            "ring = true\nintruder_alarm = true\n",
            ConfigError::IntruderAlarmRequiresPasswordAlerts,
        ),
        (
            "password_alerts = true\nintruder_alarm = true\n",
            ConfigError::IntruderAlarmRequiresRing,
        ),
        (
            "intruder_alarm_threshold = 0\n",
            ConfigError::IntruderThreshold,
        ),
    ] {
        fs::write(&path, format!("{LOGINS}{RP}{extra}")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(
            load_config(&path, Some(Path::new(RUNTIME_DIR))).map(|c| c.intruder),
            Err(error),
            "{extra}"
        );
    }
    fs::write(
        &path,
        format!("{LOGINS}{RP}{PREREQ}intruder_alarm = true\nintruder_alarm_threshold = 4\n"),
    )
    .unwrap();
    let loaded = load_config(&path, Some(Path::new(RUNTIME_DIR))).unwrap();
    assert!(loaded.intruder.enabled);
    assert_eq!(loaded.intruder.threshold.get(), 4);
}
