//! Contract of the two additive `soos-intruder` functions of the lights (GitHub #743 part 3,
//! architect spec `AI/architect_spec_intruder_alarm.md` §3.6; test contract §3.11 test 12;
//! matrix ITA36, ITA38, ITA41): the bounded, owner-checked `read_alarm_signal` and the step
//! table `strobe::steps`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::PathBuf;

use soos_intruder::alarm_signal::{
    read_alarm_signal, write_alarm_signal, AlarmSignal, ALARM_SIGNAL_FILE_NAME,
    MAX_ALARM_SIGNAL_BYTES,
};
use soos_intruder::strobe::steps;
use soos_intruder::{strobe_on, STROBE_PERIOD_MS};

const S: u64 = 1_765_450_000_000;

fn uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn dir() -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    fs::set_permissions(d.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let path = d.path().join(ALARM_SIGNAL_FILE_NAME);
    (d, path)
}

/// ITA41 (test 12): a file written by `write_alarm_signal` reads back equal.
#[test]
fn test_ita41_read_alarm_signal_round_trips_the_writer() {
    let (d, _) = dir();
    let signal = AlarmSignal::flashing(S, S + 10_000);
    write_alarm_signal(d.path(), uid(), &signal).unwrap();
    assert_eq!(read_alarm_signal(d.path(), uid()), Some(signal));
}

/// ITA41 (test 12): a missing file reads as `None`.
#[test]
fn test_ita41_read_alarm_signal_missing_is_none() {
    let (d, _) = dir();
    assert_eq!(read_alarm_signal(d.path(), uid()), None);
}

/// ITA41 (test 12): a file owned by another uid than the expected one is refused.
#[test]
fn test_ita41_read_alarm_signal_refuses_another_owner() {
    let (d, _) = dir();
    write_alarm_signal(d.path(), uid(), &AlarmSignal::flashing(S, S)).unwrap();
    assert_eq!(read_alarm_signal(d.path(), uid().wrapping_add(1)), None);
}

/// ITA41 (test 12): a group- or other-writable file is refused (mode check).
#[test]
fn test_ita41_read_alarm_signal_refuses_a_writable_mode() {
    let (d, path) = dir();
    write_alarm_signal(d.path(), uid(), &AlarmSignal::flashing(S, S)).unwrap();
    assert!(read_alarm_signal(d.path(), uid()).is_some(), "0600 is read");
    for mode in [0o620, 0o602, 0o666] {
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        assert_eq!(
            read_alarm_signal(d.path(), uid()),
            None,
            "mode {mode:o} must be refused"
        );
    }
}

/// ITA41 (test 12): a symlink to a valid signal file is never followed.
#[test]
fn test_ita41_read_alarm_signal_refuses_a_symlink() {
    let (d, path) = dir();
    let other = tempfile::tempdir().unwrap();
    fs::set_permissions(other.path(), fs::Permissions::from_mode(0o700)).unwrap();
    write_alarm_signal(other.path(), uid(), &AlarmSignal::flashing(S, S)).unwrap();
    symlink(other.path().join(ALARM_SIGNAL_FILE_NAME), &path).unwrap();
    assert_eq!(read_alarm_signal(d.path(), uid()), None);
}

/// ITA41 (test 12): a FIFO is refused without blocking.
#[test]
fn test_ita41_read_alarm_signal_refuses_a_fifo_without_blocking() {
    let (d, path) = dir();
    nix::unistd::mkfifo(&path, nix::sys::stat::Mode::from_bits_truncate(0o600)).unwrap();
    let started = std::time::Instant::now();
    assert_eq!(read_alarm_signal(d.path(), uid()), None);
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
}

/// ITA41 (test 12): a file above `MAX_ALARM_SIGNAL_BYTES` is refused, even when its JSON is
/// valid (padded with spaces).
#[test]
fn test_ita41_read_alarm_signal_refuses_an_oversized_file() {
    let (d, path) = dir();
    let json = serde_json::to_string(&AlarmSignal::flashing(S, S)).unwrap();
    let at_bound = format!("{json:<width$}", width = MAX_ALARM_SIGNAL_BYTES);
    assert_eq!(at_bound.len(), MAX_ALARM_SIGNAL_BYTES);
    fs::write(&path, &at_bound).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(
        read_alarm_signal(d.path(), uid()).is_some(),
        "exactly the bound is read"
    );
    fs::write(&path, format!("{at_bound} ")).unwrap();
    assert_eq!(read_alarm_signal(d.path(), uid()), None);
}

/// ITA41 (test 12): malformed content is `None`, never a panic.
#[test]
fn test_ita41_read_alarm_signal_malformed_is_none() {
    let (d, path) = dir();
    fs::write(&path, b"{\"v\":2,").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(read_alarm_signal(d.path(), uid()), None);
}

/// ITA38 (test 12): the strobe table, exactly, summing to the period of 760 ms.
#[test]
fn test_ita38_steps_strobe_table() {
    assert_eq!(
        steps(false),
        &[
            (true, 60),
            (false, 60),
            (true, 60),
            (false, 60),
            (true, 60),
            (false, 460)
        ]
    );
    assert_eq!(steps(false).iter().map(|s| s.1).sum::<u64>(), 760);
    assert_eq!(STROBE_PERIOD_MS, 760);
}

/// ITA38 (test 12): the reduced table is the 1 Hz pulse, summing to 1000 ms.
#[test]
fn test_ita38_steps_reduced_table() {
    assert_eq!(steps(true), &[(true, 500), (false, 500)]);
    assert_eq!(steps(true).iter().map(|s| s.1).sum::<u64>(), 1000);
}

/// ITA38 (test 12): `steps(false)` agrees with `strobe_on` at every millisecond of a period
/// (one source for every reader).
#[test]
fn test_ita38_steps_agree_with_strobe_on() {
    let table = steps(false);
    assert!(!table.is_empty());
    for ms in 0..STROBE_PERIOD_MS {
        let mut start = 0;
        let mut on = None;
        for &(step_on, len) in table {
            if ms >= start && ms < start + len {
                on = Some(step_on);
            }
            start += len;
        }
        assert_eq!(
            on,
            Some(strobe_on(std::time::Duration::from_millis(ms))),
            "at {ms} ms"
        );
    }
}
