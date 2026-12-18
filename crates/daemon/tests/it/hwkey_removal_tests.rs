//! Contract tests of the security key lock on removal in `soos-daemon` (GitHub #817; ADR
//! 2026-12-12 "Physical Security Key Transport and Enrolment"; matrix HWK22): `[hwkey]` is off
//! by default, a `Lock` step calls the dedicated lock action exactly once, `unknown` never
//! locks and is written to the status file, and the runner stops cleanly.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite uses direct assertions"
)]

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use soos_daemon::hwkey::{encode_status, spawn_removal_runner, RemovalStepper, HWKEY_STATUS_FILE};
use soos_daemon::{DaemonConfig, LockFailure, SessionLocker};
use soos_hwkey::RemovalAction;
use soos_hwkey_adapter::{ArmChange, RemovalStatus, StepReport};

#[derive(Clone, Default)]
struct CountingLocker {
    calls: Arc<AtomicUsize>,
}

impl SessionLocker for CountingLocker {
    async fn lock_seat_sessions(&self) -> Result<usize, LockFailure> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(1)
    }
}

/// Plays a script of steps, then repeats the last one.
struct Script {
    steps: Arc<Mutex<VecDeque<StepReport>>>,
    last: StepReport,
    polls: Arc<AtomicUsize>,
}

impl RemovalStepper for Script {
    fn step(&mut self, _now_ms: u64) -> StepReport {
        self.polls.fetch_add(1, Ordering::SeqCst);
        if let Some(next) = self.steps.lock().unwrap().pop_front() {
            self.last = StepReport {
                action: RemovalAction::None,
                change: ArmChange::None,
                ..next
            };
            return next;
        }
        self.last
    }
}

fn report(status: RemovalStatus, action: RemovalAction, change: ArmChange) -> StepReport {
    StepReport {
        status,
        action,
        change,
    }
}

fn script(steps: Vec<StepReport>) -> (Script, Arc<AtomicUsize>) {
    let polls = Arc::new(AtomicUsize::new(0));
    (
        Script {
            steps: Arc::new(Mutex::new(steps.into())),
            last: report(
                RemovalStatus::Disarmed,
                RemovalAction::None,
                ArmChange::None,
            ),
            polls: Arc::clone(&polls),
        },
        polls,
    )
}

async fn wait_for(polls: &AtomicUsize, at_least: usize) {
    for _ in 0..400 {
        if polls.load(Ordering::SeqCst) >= at_least {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("the runner did not poll {at_least} times");
}

#[test]
fn test_hwk22_hwkey_is_off_by_default_and_parsed_strictly() {
    assert!(!DaemonConfig::default().hwkey.lock_on_removal);
    assert!(
        !DaemonConfig::from_toml_str("")
            .unwrap()
            .hwkey
            .lock_on_removal
    );
    let on = DaemonConfig::from_toml_str("[hwkey]\nlock_on_removal = true\n").unwrap();
    assert!(on.hwkey.lock_on_removal);
    assert!(
        on.warnings.iter().all(|w| !w.contains("hwkey")),
        "{:?}",
        on.warnings
    );
    let off = DaemonConfig::from_toml_str("[hwkey]\nlock_on_removal = false\n").unwrap();
    assert!(!off.hwkey.lock_on_removal);
    assert!(DaemonConfig::from_toml_str("[hwkey]\nlock_on_remove = true\n").is_err());
    assert!(DaemonConfig::from_toml_str("[hwkey]\nlock_on_removal = \"yes\"\n").is_err());
}

#[tokio::test]
async fn test_hwk22_lock_step_locks_exactly_once_and_unknown_never_locks() {
    let tmp = tempfile::tempdir().unwrap();
    let (stepper, polls) = script(vec![
        report(
            RemovalStatus::Present,
            RemovalAction::None,
            ArmChange::Armed,
        ),
        report(RemovalStatus::Unknown, RemovalAction::None, ArmChange::None),
        report(RemovalStatus::Unknown, RemovalAction::None, ArmChange::None),
        report(RemovalStatus::Present, RemovalAction::None, ArmChange::None),
        report(RemovalStatus::Absent, RemovalAction::None, ArmChange::None),
        report(
            RemovalStatus::Disarmed,
            RemovalAction::Lock,
            ArmChange::None,
        ),
    ]);
    let locker = CountingLocker::default();
    let calls = Arc::clone(&locker.calls);
    let runner = spawn_removal_runner(
        stepper,
        locker,
        Duration::from_millis(5),
        Some(tmp.path().to_path_buf()),
    )
    .unwrap();
    wait_for(&polls, 12).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(calls.load(Ordering::SeqCst), 1, "one removal locks once");
    let status = std::fs::read_to_string(tmp.path().join(HWKEY_STATUS_FILE)).unwrap();
    assert_eq!(status, encode_status(RemovalStatus::Disarmed));
    runner.stop(Duration::from_millis(500)).await;
    assert!(
        !tmp.path().join(HWKEY_STATUS_FILE).exists(),
        "the status file is removed at stop"
    );
}

#[tokio::test]
async fn test_hwk22_unknown_is_shown_in_the_status_file() {
    let tmp = tempfile::tempdir().unwrap();
    let (stepper, polls) = script(vec![
        report(
            RemovalStatus::Present,
            RemovalAction::None,
            ArmChange::Armed,
        ),
        report(RemovalStatus::Unknown, RemovalAction::None, ArmChange::None),
    ]);
    let locker = CountingLocker::default();
    let calls = Arc::clone(&locker.calls);
    let runner = spawn_removal_runner(
        stepper,
        locker,
        Duration::from_millis(5),
        Some(tmp.path().to_path_buf()),
    )
    .unwrap();
    wait_for(&polls, 10).await;
    let status = std::fs::read_to_string(tmp.path().join(HWKEY_STATUS_FILE)).unwrap();
    assert_eq!(status, "lock_on_removal=unknown\n");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    runner.stop(Duration::from_millis(500)).await;
}

#[test]
fn test_hwk22_status_body_is_an_enum_only() {
    for (status, body) in [
        (RemovalStatus::Disarmed, "lock_on_removal=disarmed\n"),
        (RemovalStatus::Present, "lock_on_removal=present\n"),
        (RemovalStatus::Absent, "lock_on_removal=absent\n"),
        (RemovalStatus::Unknown, "lock_on_removal=unknown\n"),
    ] {
        assert_eq!(encode_status(status), body);
    }
}

/// A stepper whose every step probes many slow devices, checking `stop` between two probes.
struct SlowProbes {
    probes: Arc<AtomicUsize>,
    stopped_early: Arc<AtomicUsize>,
}

impl RemovalStepper for SlowProbes {
    fn step(&mut self, now_ms: u64) -> StepReport {
        self.step_with_stop(now_ms, &|| false)
    }

    fn step_with_stop(&mut self, _now_ms: u64, stop: &dyn Fn() -> bool) -> StepReport {
        for _ in 0..50 {
            if stop() {
                self.stopped_early.fetch_add(1, Ordering::SeqCst);
                break;
            }
            self.probes.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(20));
        }
        report(
            RemovalStatus::Disarmed,
            RemovalAction::None,
            ArmChange::None,
        )
    }
}

/// HWK26 (review MINOR-2 of #817 PR 2): a stop is seen between two probes, so the runner
/// ends within one probe instead of one whole step.
#[tokio::test]
async fn test_hwk26_stop_is_checked_between_probes_of_one_step() {
    let probes = Arc::new(AtomicUsize::new(0));
    let stopped_early = Arc::new(AtomicUsize::new(0));
    let runner = spawn_removal_runner(
        SlowProbes {
            probes: Arc::clone(&probes),
            stopped_early: Arc::clone(&stopped_early),
        },
        CountingLocker::default(),
        Duration::from_millis(5),
        None,
    )
    .unwrap();
    wait_for(&probes, 3).await;
    let started = std::time::Instant::now();
    runner.stop(Duration::from_secs(2)).await;
    // One whole step would take 50 probes of 20 ms (1 s).
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(stopped_early.load(Ordering::SeqCst), 1);
    assert!(probes.load(Ordering::SeqCst) < 50);
}

/// HWK37 (GitHub #817 last code piece): the status file takes the group of the runtime directory
/// (`root:soos` in production, like `/run/soos`), so the socket group (`soos-gui`) reads it; the
/// mode stays `0640`. Mirrors PXY43: the directory moves to a supplementary group of the test
/// user when it has one, so the file must be re-grouped rather than inherit the creator's group.
#[test]
fn test_hwk37_status_file_takes_the_runtime_directory_group() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let temp = tempfile::tempdir().unwrap();
    let egid = nix::unistd::getegid();
    if let Some(other) = nix::unistd::getgroups()
        .unwrap_or_default()
        .into_iter()
        .find(|g| *g != egid)
    {
        nix::unistd::chown(temp.path(), None, Some(other)).unwrap();
    }
    let dir_gid = std::fs::metadata(temp.path()).unwrap().gid();
    soos_daemon::hwkey::write_status(temp.path(), RemovalStatus::Present).unwrap();
    let meta = std::fs::symlink_metadata(temp.path().join(HWKEY_STATUS_FILE)).unwrap();
    assert_eq!(
        meta.gid(),
        dir_gid,
        "the status file has the directory's group"
    );
    assert_eq!(meta.permissions().mode() & 0o7777, 0o640);
    assert_eq!(meta.uid(), nix::unistd::geteuid().as_raw());
    assert_eq!(
        std::fs::read_to_string(temp.path().join(HWKEY_STATUS_FILE)).unwrap(),
        "lock_on_removal=present\n"
    );
}
