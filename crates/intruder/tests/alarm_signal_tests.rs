//! Contract of the runtime alarm signal file `soos-intruder-alarm.json` (GitHub #743,
//! architect spec `AI/architect_spec_intruder_alarm.md` §2.2; test contract §2.6 tests 1 to 5;
//! matrix ITA26), migrated to signal v2 by Part 2b (§2b.3, §2b.7 tests 6 to 9, §2b.9; matrix
//! ITA33). Test 5b (the fsync counter) is a unit test inside
//! `crates/intruder/src/state_file.rs`.
//!
//! Every file lives in a `TempDir` made 0700.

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

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use soos_intruder::alarm_signal::{
    parse_alarm_signal, write_alarm_signal, AlarmSignal, ALARM_SIGNAL_FILE_NAME,
    ALARM_SIGNAL_REFRESH_MS, ALARM_SIGNAL_SKEW_MS, ALARM_SIGNAL_TTL_MS, ALARM_SIGNAL_VERSION,
    MAX_ALARM_SIGNAL_BYTES,
};
use soos_intruder::{StateFileError, ALARM_DURATION_S};

fn uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn is_root() -> bool {
    nix::unistd::geteuid().is_root()
}

/// A 0700 temporary runtime directory and the signal path inside it.
fn dir() -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    fs::set_permissions(d.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let path = d.path().join(ALARM_SIGNAL_FILE_NAME);
    (d, path)
}

fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

const S: u64 = 1_765_450_000_000;

// ---------------------------------------------------------------------------------------
// Test 1 — constants (Part 2b test 6: signal v2)
// ---------------------------------------------------------------------------------------

/// ITA26/ITA33 (Part 2b test 6): signal v2; the TTL is 35 s, `ALARM_DURATION_S * 1000 +
/// 5000`, now bounding the time since the last refresh; the heartbeat is 10 s and three missed
/// heartbeats fit in the TTL; the other constants.
#[test]
fn test_ita26_alarm_signal_constants() {
    assert_eq!(ALARM_SIGNAL_TTL_MS, 35_000);
    assert_eq!(
        ALARM_SIGNAL_TTL_MS,
        u64::from(ALARM_DURATION_S) * 1000 + 5000
    );
    assert_eq!(ALARM_SIGNAL_FILE_NAME, "soos-intruder-alarm.json");
    assert_eq!(ALARM_SIGNAL_VERSION, 2);
    assert_eq!(ALARM_SIGNAL_REFRESH_MS, 10_000);
    assert!(
        ALARM_SIGNAL_REFRESH_MS
            .checked_mul(3)
            .is_some_and(|missed| missed < ALARM_SIGNAL_TTL_MS),
        "three missed heartbeats are tolerated"
    );
    assert_eq!(ALARM_SIGNAL_SKEW_MS, 1000);
    assert_eq!(MAX_ALARM_SIGNAL_BYTES, 256);
}

// ---------------------------------------------------------------------------------------
// Test 2 — wire form (Part 2b test 7)
// ---------------------------------------------------------------------------------------

/// A refresh time 20 s after `S`.
const R: u64 = S + 20_000;

/// ITA26/ITA33 (Part 2b test 7): `flashing(s, r)` serializes to exactly
/// `{"v":2,"flash":true,"since_unix_ms":s,"refreshed_unix_ms":r,"until_unix_ms":r+35000}`
/// (key order, names).
#[test]
fn test_ita26_ringing_signal_wire_form() {
    let signal = AlarmSignal::flashing(S, R);
    assert_eq!(
        signal,
        AlarmSignal {
            v: 2,
            flash: true,
            since_unix_ms: S,
            refreshed_unix_ms: R,
            until_unix_ms: R + 35_000,
        }
    );
    assert_eq!(
        serde_json::to_string(&signal).unwrap(),
        format!(
            "{{\"v\":2,\"flash\":true,\"since_unix_ms\":{S},\"refreshed_unix_ms\":{R},\"until_unix_ms\":{}}}",
            R + 35_000
        )
    );
}

/// ITA26/ITA33 (Part 2b test 7): `idle()` is `flash: false` with zero times, version 2;
/// exactly 79 bytes.
#[test]
fn test_ita26_idle_signal_wire_form() {
    let signal = AlarmSignal::idle();
    assert_eq!(
        signal,
        AlarmSignal {
            v: 2,
            flash: false,
            since_unix_ms: 0,
            refreshed_unix_ms: 0,
            until_unix_ms: 0,
        }
    );
    let text = serde_json::to_string(&signal).unwrap();
    assert_eq!(
        text,
        r#"{"v":2,"flash":false,"since_unix_ms":0,"refreshed_unix_ms":0,"until_unix_ms":0}"#
    );
    assert_eq!(text.len(), 79, "the v2 idle line is 79 bytes");
}

/// ITA26/ITA33 (Part 2b test 7): the expiry saturates instead of overflowing; the form with
/// every time at `u64::MAX` is exactly 135 bytes, under `MAX_ALARM_SIGNAL_BYTES`.
#[test]
fn test_ita26_ringing_signal_saturates() {
    let signal = AlarmSignal::flashing(S, u64::MAX - 1);
    assert_eq!(signal.v, 2);
    assert!(signal.flash);
    assert_eq!(signal.since_unix_ms, S);
    assert_eq!(signal.refreshed_unix_ms, u64::MAX - 1);
    assert_eq!(signal.until_unix_ms, u64::MAX);
    let worst = AlarmSignal {
        v: 2,
        flash: true,
        since_unix_ms: u64::MAX,
        refreshed_unix_ms: u64::MAX,
        until_unix_ms: u64::MAX,
    };
    let text = serde_json::to_string(&worst).unwrap();
    assert_eq!(text.len(), 135, "the worst case is 135 bytes: {text}");
    assert!(text.len() <= MAX_ALARM_SIGNAL_BYTES);
    assert_eq!(
        AlarmSignal::flashing(u64::MAX, u64::MAX),
        worst,
        "every time saturates at u64::MAX"
    );
}

// ---------------------------------------------------------------------------------------
// Test 3 — the reader rule (Part 2b test 8: relative to the last refresh)
// ---------------------------------------------------------------------------------------

/// ITA26/ITA33 (Part 2b test 8): live exactly on `[r - 1000, r + 35_000)`, whatever `since`;
/// an old `since` with a fresh `r` is live.
#[test]
fn test_ita26_is_live_window() {
    let signal = AlarmSignal::flashing(S, R);
    for now in [R - 1000, R, R + 34_999] {
        assert!(signal.is_live(now), "live at {now} (r = {R})");
    }
    for now in [R - 1001, R + 35_000, 0, u64::MAX] {
        assert!(!signal.is_live(now), "not live at {now} (r = {R})");
    }
    // `since` does not matter: a flash that began an hour ago, refreshed now, is live.
    let old = AlarmSignal::flashing(S - 3_600_000, R);
    for now in [R - 1000, R, R + 34_999] {
        assert!(old.is_live(now), "old since, fresh refresh: live at {now}");
    }
    assert!(!old.is_live(R + 35_000));
    // A since in the future of the refresh does not matter either.
    let ahead = AlarmSignal::flashing(R + 100_000, R);
    assert!(ahead.is_live(R + 10_000), "since is informational");
}

/// ITA26/ITA33 (Part 2b test 8): `idle()` is never live; another version (including v1) is
/// never live; `flash: false` with live-looking times is not live.
#[test]
fn test_ita26_is_live_needs_version_and_ringing() {
    for now in [0, 1, S, R, u64::MAX] {
        assert!(!AlarmSignal::idle().is_live(now), "idle at {now}");
    }
    for v in [0, 1, 3, u32::MAX] {
        let other = AlarmSignal {
            v,
            flash: true,
            since_unix_ms: S,
            refreshed_unix_ms: R,
            until_unix_ms: R + 35_000,
        };
        assert!(!other.is_live(R), "v: {v} is never live");
    }
    let off = AlarmSignal {
        v: 2,
        flash: false,
        since_unix_ms: S,
        refreshed_unix_ms: R,
        until_unix_ms: R + 35_000,
    };
    assert!(!off.is_live(R), "flash: false is never live");
    // A refresh too close to zero must not underflow the skew.
    let early = AlarmSignal::flashing(0, 10);
    assert!(early.is_live(0), "r - 1000 saturates at 0");
    assert!(early.is_live(10));
}

// ---------------------------------------------------------------------------------------
// Test 4 — parse (Part 2b test 9)
// ---------------------------------------------------------------------------------------

/// ITA26/ITA33 (Part 2b test 9): serialize then parse gives back the same signal.
#[test]
fn test_ita26_parse_round_trip() {
    for signal in [
        AlarmSignal::flashing(S, R),
        AlarmSignal::idle(),
        AlarmSignal::flashing(S, u64::MAX - 1),
    ] {
        let bytes = serde_json::to_vec(&signal).unwrap();
        assert_eq!(parse_alarm_signal(&bytes), Some(signal), "{signal:?}");
    }
    let literal = format!(
        "{{\"v\":2,\"flash\":true,\"since_unix_ms\":{S},\"refreshed_unix_ms\":{R},\"until_unix_ms\":{}}}",
        R + 35_000
    );
    assert_eq!(
        parse_alarm_signal(literal.as_bytes()),
        Some(AlarmSignal::flashing(S, R))
    );
}

/// ITA26/ITA33 (Part 2b test 9): a v1 document (unknown field `ringing`), an unknown field,
/// bad JSON, 257 bytes and a string time give `None`.
#[test]
fn test_ita26_parse_refuses_bad_input() {
    let v1 = format!(
        "{{\"v\":1,\"ringing\":true,\"started_unix_ms\":{S},\"until_unix_ms\":{}}}",
        S + 35_000
    );
    assert_eq!(parse_alarm_signal(v1.as_bytes()), None, "a v1 document");
    let unknown = format!(
        "{{\"v\":2,\"flash\":true,\"since_unix_ms\":{S},\"refreshed_unix_ms\":{R},\"until_unix_ms\":{},\"x\":1}}",
        R + 35_000
    );
    assert_eq!(
        parse_alarm_signal(unknown.as_bytes()),
        None,
        "unknown field"
    );
    for bad in [
        &b""[..],
        b"{",
        b"not json",
        b"[]",
        b"{\"v\":2,\"flash\":true}",
    ] {
        assert_eq!(
            parse_alarm_signal(bad),
            None,
            "bad JSON {:?}",
            String::from_utf8_lossy(bad)
        );
    }
    let string_time = format!(
        "{{\"v\":2,\"flash\":true,\"since_unix_ms\":{S},\"refreshed_unix_ms\":\"{R}\",\"until_unix_ms\":{}}}",
        R + 35_000
    );
    assert_eq!(
        parse_alarm_signal(string_time.as_bytes()),
        None,
        "string time"
    );

    // A valid document padded with whitespace to exactly 256 bytes parses; 257 does not.
    let valid = serde_json::to_string(&AlarmSignal::flashing(S, R)).unwrap();
    let at_limit = format!("{valid:<width$}", width = MAX_ALARM_SIGNAL_BYTES);
    assert_eq!(at_limit.len(), 256);
    assert_eq!(
        parse_alarm_signal(at_limit.as_bytes()),
        Some(AlarmSignal::flashing(S, R)),
        "256 bytes are accepted"
    );
    let over = format!("{valid:<width$}", width = MAX_ALARM_SIGNAL_BYTES + 1);
    assert_eq!(over.len(), 257);
    assert_eq!(parse_alarm_signal(over.as_bytes()), None, "257 bytes");
}

// ---------------------------------------------------------------------------------------
// Test 5 — write
// ---------------------------------------------------------------------------------------

/// ITA26 (test 5): the written file is a regular file of mode 0600 owned by the uid, whose
/// content is the serialized signal; no temp file is left.
#[test]
fn test_ita26_write_mode_0600_and_content() {
    let (d, path) = dir();
    for signal in [AlarmSignal::flashing(S, R), AlarmSignal::idle()] {
        assert_eq!(write_alarm_signal(d.path(), uid(), &signal), Ok(()));
        let meta = fs::symlink_metadata(&path).unwrap();
        assert!(meta.file_type().is_file());
        assert_eq!(meta.mode() & 0o777, 0o600);
        assert_eq!(meta.uid(), uid());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            serde_json::to_string(&signal).unwrap()
        );
        assert_eq!(parse_alarm_signal(&fs::read(&path).unwrap()), Some(signal));
    }
    assert_eq!(
        entries(d.path()),
        [ALARM_SIGNAL_FILE_NAME],
        "no temp file left"
    );
}

/// ITA26 (test 5, V4): a symlink planted at the path is replaced by a regular file and its
/// target is unchanged.
#[test]
fn test_ita26_write_replaces_a_planted_symlink() {
    let (d, path) = dir();
    let other = tempfile::tempdir().unwrap();
    let target = other.path().join("victim");
    fs::write(&target, b"untouched").unwrap();
    std::os::unix::fs::symlink(&target, &path).unwrap();
    assert_eq!(
        write_alarm_signal(d.path(), uid(), &AlarmSignal::flashing(S, S)),
        Ok(())
    );
    let meta = fs::symlink_metadata(&path).unwrap();
    assert!(meta.file_type().is_file(), "the link was replaced");
    assert_eq!(meta.mode() & 0o777, 0o600);
    assert_eq!(fs::read(&target).unwrap(), b"untouched", "target unchanged");
    assert_eq!(
        parse_alarm_signal(&fs::read(&path).unwrap()),
        Some(AlarmSignal::flashing(S, S))
    );
}

/// ITA26 (test 5): a group- or other-writable directory gives `UnsafeDir`, writes nothing.
#[test]
fn test_ita26_write_unsafe_dir_refused() {
    for mode in [0o770, 0o702, 0o777] {
        let (d, _path) = dir();
        fs::set_permissions(d.path(), fs::Permissions::from_mode(mode)).unwrap();
        assert_eq!(
            write_alarm_signal(d.path(), uid(), &AlarmSignal::flashing(S, S)),
            Err(StateFileError::UnsafeDir),
            "mode {mode:o}"
        );
        assert!(
            entries(d.path()).is_empty(),
            "nothing written (mode {mode:o})"
        );
    }
}

/// ITA26 (test 5): a directory owned by another uid gives `UnsafeDir`.
#[test]
fn test_ita26_write_foreign_dir_refused() {
    let (d, _path) = dir();
    assert_eq!(
        write_alarm_signal(
            d.path(),
            uid().wrapping_add(1),
            &AlarmSignal::flashing(S, S)
        ),
        Err(StateFileError::UnsafeDir)
    );
    assert!(entries(d.path()).is_empty());
}

/// ITA26 (test 5): a failed write (read-only directory) leaves no temp file and no signal;
/// skipped as root (root writes anyway).
#[test]
fn test_ita26_failed_write_leaves_no_temp_file() {
    if is_root() {
        return;
    }
    let (d, _path) = dir();
    fs::set_permissions(d.path(), fs::Permissions::from_mode(0o500)).unwrap();
    let result = write_alarm_signal(d.path(), uid(), &AlarmSignal::flashing(S, S));
    fs::set_permissions(d.path(), fs::Permissions::from_mode(0o700)).unwrap();
    assert!(result.is_err(), "the write fails: {result:?}");
    assert!(entries(d.path()).is_empty(), "no temp file left");
}

/// ITA26/ITA33 (auditor constraint C17, V2; Part 2b test 8): a forged expiry never extends
/// the window: live only while `now < min(until, refreshed + ALARM_SIGNAL_TTL_MS)`, without
/// overflow.
#[test]
fn test_ita26_is_live_caps_a_forged_expiry_at_the_ttl() {
    let forged = AlarmSignal {
        v: 2,
        flash: true,
        since_unix_ms: S,
        refreshed_unix_ms: R,
        until_unix_ms: u64::MAX,
    };
    assert!(forged.is_live(R - 1000));
    assert!(forged.is_live(R + 34_999));
    assert!(!forged.is_live(R + 35_000));
    assert!(!forged.is_live(R + 35_001), "capped at refreshed + 35 s");
    assert!(!forged.is_live(u64::MAX));
    let top = AlarmSignal {
        v: 2,
        flash: true,
        since_unix_ms: u64::MAX,
        refreshed_unix_ms: u64::MAX,
        until_unix_ms: u64::MAX,
    };
    assert!(top.is_live(u64::MAX - 1), "no overflow near u64::MAX");
    let shorter = AlarmSignal {
        v: 2,
        flash: true,
        since_unix_ms: S,
        refreshed_unix_ms: R,
        until_unix_ms: R + 10_000,
    };
    assert!(shorter.is_live(R + 9_999));
    assert!(!shorter.is_live(R + 10_000), "an earlier expiry still wins");
}
