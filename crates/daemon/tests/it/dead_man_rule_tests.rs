//! Contract tests of the opt-in dead-man rule of lost mode (security review 2026-11-10,
//! PPHY-02 / GitHub #570, batch 9 / GitHub #486; ADR 2026-12-11 "Opt-In Dead-Man Rule Arms
//! Lost Mode"; matrix DMR1–DMR12).
//!
//! The rule arms the existing lost-mode latch once `[lost_mode] auto_arm_after_hours` have
//! passed on the boot clock without a successful owner authentication. These tests drive it
//! with an injected boot clock; the dispatcher and presence clauses are in
//! `face_service_scope_tests.rs` and `dead_man_presence_tests.rs`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions and unwrap"
)]

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use soos_daemon::config::DaemonConfig;
use soos_daemon::dead_man::{BootClock, DeadManRule, DEAD_MAN_STAMP, MAX_AUTO_ARM_AFTER_HOURS};
use soos_daemon::error::DaemonError;
use soos_daemon::lost_mode::LostMode;

const HOUR_NS: u64 = 3_600_000_000_000;

fn assert_toml_rejected(toml: &str, expected_setting: &str) {
    match DaemonConfig::from_toml_str(toml) {
        Err(DaemonError::Config(msg)) => assert!(
            msg.contains(expected_setting),
            "error for `{toml}` must name `{expected_setting}`: {msg}"
        ),
        Err(other) => panic!("`{toml}` must yield DaemonError::Config, got {other:?}"),
        Ok(_) => panic!("`{toml}` must be refused, but was accepted"),
    }
}

fn accepted(toml: &str) -> DaemonConfig {
    DaemonConfig::from_toml_str(toml)
        .unwrap_or_else(|e| panic!("`{toml}` must be accepted, got {e:?}"))
}

/// A settable boot clock; `fail` makes every read an error.
#[derive(Clone, Default)]
struct TestClock {
    now: Arc<AtomicU64>,
    fail: Arc<AtomicBool>,
}

impl TestClock {
    fn at(now: u64) -> Self {
        let clock = Self::default();
        clock.now.store(now, Ordering::SeqCst);
        clock
    }

    fn set(&self, now: u64) {
        self.now.store(now, Ordering::SeqCst);
    }

    fn boot_clock(&self) -> BootClock {
        let now = Arc::clone(&self.now);
        let fail = Arc::clone(&self.fail);
        Arc::new(move || {
            if fail.load(Ordering::SeqCst) {
                Err(DaemonError::Clock("injected".into()))
            } else {
                Ok(now.load(Ordering::SeqCst))
            }
        })
    }
}

fn rule(dir: &std::path::Path, hours: u64, clock: &TestClock) -> DeadManRule {
    DeadManRule::open_with_clock(
        LostMode::new(dir.to_path_buf()),
        Duration::from_secs(hours * 3600),
        clock.boot_clock(),
    )
}

// ---------------------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------------------

/// DMR1: the rule is off by default: no file, an empty file, an empty table and an explicit
/// `0` all leave it off.
#[test]
fn test_dmr1_rule_is_off_by_default() {
    assert_eq!(DaemonConfig::default().lost_mode.auto_arm_after, None);
    for toml in [
        "",
        "[lost_mode]\n",
        "[lost_mode]\nauto_arm_after_hours = 0\n",
    ] {
        let config = accepted(toml);
        assert_eq!(config.lost_mode.auto_arm_after, None, "`{toml}`");
        assert!(
            config.warnings.is_empty(),
            "`{toml}`: {:?}",
            config.warnings
        );
    }
}

/// DMR2: a value in `1..=8760` hours enables the rule with that window, without a warning.
#[test]
fn test_dmr2_hours_in_range_enable_the_rule() {
    for hours in [1_u64, 48, u64::from(MAX_AUTO_ARM_AFTER_HOURS)] {
        let toml = format!("[lost_mode]\nauto_arm_after_hours = {hours}\n");
        let config = accepted(&toml);
        assert_eq!(
            config.lost_mode.auto_arm_after,
            Some(Duration::from_secs(hours * 3600)),
            "`{toml}`"
        );
        assert!(
            config.warnings.is_empty(),
            "`{toml}`: {:?}",
            config.warnings
        );
    }
}

/// DMR3: out-of-range, negative and non-integer values are hard config errors naming the key.
#[test]
fn test_dmr3_invalid_hours_are_hard_errors() {
    for raw in ["8761", "-1", "100000000000", "\"48\"", "1.5", "true"] {
        let toml = format!("[lost_mode]\nauto_arm_after_hours = {raw}\n");
        assert_toml_rejected(&toml, "auto_arm_after_hours");
    }
}

/// DMR4: an unknown key of `[lost_mode]` is a warning naming the key path (GitHub #522 rule).
#[test]
fn test_dmr4_unknown_lost_mode_key_is_a_warning() {
    let config = accepted("[lost_mode]\nauto_arm_after_hourz = 2\n");
    assert_eq!(config.lost_mode.auto_arm_after, None);
    assert!(
        config
            .warnings
            .iter()
            .any(|w| w.contains("lost_mode.auto_arm_after_hourz")),
        "{:?}",
        config.warnings
    );
}

// ---------------------------------------------------------------------------------------
// The rule
// ---------------------------------------------------------------------------------------

/// DMR5: a first start (no stamp) starts the countdown now and writes the stamp; inside the
/// window nothing is armed.
#[test]
fn test_dmr5_first_start_counts_from_now_and_writes_the_stamp() {
    let temp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(5 * HOUR_NS);
    let dead_man = rule(temp.path(), 2, &clock);
    assert_eq!(dead_man.last_success_ns(), 5 * HOUR_NS);
    let stamp = std::fs::read_to_string(temp.path().join(DEAD_MAN_STAMP)).unwrap();
    assert_eq!(stamp.trim(), (5 * HOUR_NS).to_string());
    clock.set(7 * HOUR_NS);
    assert!(!dead_man.enforce(), "exactly the window is not expired");
    assert!(!dead_man.latch().is_engaged());
}

/// DMR6: past the window the next evaluation arms the latch and reports it engaged.
#[test]
fn test_dmr6_expired_window_arms_the_latch() {
    let temp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(HOUR_NS);
    let dead_man = rule(temp.path(), 2, &clock);
    clock.set(3 * HOUR_NS + 1);
    assert!(dead_man.enforce());
    assert!(LostMode::new(temp.path().to_path_buf()).is_engaged());
}

/// DMR7: a recorded success restarts the countdown (and rewrites the stamp).
#[test]
fn test_dmr7_success_restarts_the_countdown() {
    let temp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(0);
    let dead_man = rule(temp.path(), 2, &clock);
    clock.set(2 * HOUR_NS);
    dead_man.record_success();
    clock.set(4 * HOUR_NS);
    assert!(!dead_man.enforce());
    assert!(!dead_man.latch().is_engaged());
    let stamp = std::fs::read_to_string(temp.path().join(DEAD_MAN_STAMP)).unwrap();
    assert_eq!(stamp.trim(), (2 * HOUR_NS).to_string());
}

/// DMR8: a daemon restart resumes the countdown from the stamp instead of restarting it.
#[test]
fn test_dmr8_restart_resumes_from_the_stamp() {
    let temp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(HOUR_NS);
    drop(rule(temp.path(), 2, &clock));
    clock.set(3 * HOUR_NS + 1);
    let restarted = rule(temp.path(), 2, &clock);
    assert_eq!(restarted.last_success_ns(), HOUR_NS);
    assert!(restarted.enforce());
}

/// DMR9: an unusable stamp (garbage, oversized, a symlink, a directory) counts from boot
/// (fail closed).
#[test]
fn test_dmr9_unusable_stamp_counts_from_boot() {
    for case in ["garbage", "oversized", "symlink", "directory"] {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(DEAD_MAN_STAMP);
        match case {
            "garbage" => std::fs::write(&path, "not a number\n").unwrap(),
            "oversized" => std::fs::write(&path, "1".repeat(64)).unwrap(),
            "symlink" => {
                let target = temp.path().join("target");
                std::fs::write(&target, "100\n").unwrap();
                std::os::unix::fs::symlink(&target, &path).unwrap();
            }
            _ => std::fs::create_dir(&path).unwrap(),
        }
        let clock = TestClock::at(3 * HOUR_NS);
        let dead_man = rule(temp.path(), 2, &clock);
        assert_eq!(dead_man.last_success_ns(), 0, "{case}");
        assert!(dead_man.enforce(), "{case}: counted from boot, expired");
    }
}

/// DMR10: a stamp from the future is clamped to now, so it cannot extend the window.
#[test]
fn test_dmr10_future_stamp_is_clamped_to_now() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(
        temp.path().join(DEAD_MAN_STAMP),
        format!("{}\n", 1000 * HOUR_NS),
    )
    .unwrap();
    let clock = TestClock::at(HOUR_NS);
    let dead_man = rule(temp.path(), 2, &clock);
    assert_eq!(dead_man.last_success_ns(), HOUR_NS);
    clock.set(3 * HOUR_NS + 1);
    assert!(dead_man.enforce());
}

/// DMR11: a clock failure arms nothing and records nothing; an armed latch stays reported.
#[test]
fn test_dmr11_clock_failure_arms_and_records_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(HOUR_NS);
    let dead_man = rule(temp.path(), 2, &clock);
    clock.set(100 * HOUR_NS);
    clock.fail.store(true, Ordering::SeqCst);
    assert!(!dead_man.enforce());
    assert!(!dead_man.latch().is_engaged());
    dead_man.record_success();
    assert_eq!(dead_man.last_success_ns(), HOUR_NS);
    dead_man.latch().arm().unwrap();
    assert!(
        dead_man.enforce(),
        "an armed latch is reported even without a clock"
    );
}

/// DMR12: a success after the latch was armed never disarms it (only root or a reboot do).
#[test]
fn test_dmr12_success_never_disarms_an_armed_latch() {
    let temp = tempfile::tempdir().unwrap();
    let clock = TestClock::at(0);
    let dead_man = rule(temp.path(), 1, &clock);
    clock.set(2 * HOUR_NS);
    assert!(dead_man.enforce());
    dead_man.record_success();
    assert!(dead_man.enforce());
    assert!(dead_man.latch().is_engaged());
}
