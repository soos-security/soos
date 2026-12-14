//! The engine side of the phone-set intruder alarm threshold (GitHub #839, architect spec
//! `AI/architect_spec_intruder_threshold_phone.md` D-1, D-4, §4.2, §4.4; test contract §10
//! tests 34 to 39; matrix ITA68).
//!
//! The effective threshold is the threshold file's value while it is readable and valid, else
//! the `remote.toml` value (here `config.intruder.threshold`); the engine re-reads the file
//! every tick and applies a change to the next failure, never firing on the change itself.
//!
//! Timing rule as in 1b: the scripted ring double ([`AlarmControl`]) and paused tokio time; no
//! test plays sound, starts a real ring or touches a file outside its temp directory.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use crate::common::harness;

use crate::common::ring;

use crate::common::intruder;

use std::time::Duration;

use harness::*;
use intruder::*;
use ring::{assert_result, capture_logs, count_lines};
use soos_intruder::{ALARM_DURATION_S, ALARM_VOLUME_PERCENT};

/// The part of the captured journal written after `mark` (a byte offset of an earlier text).
fn since(text: &str, mark: usize) -> &str {
    &text[mark.min(text.len())..]
}

/// The lines of `text` that contain every needle.
fn lines_with_all<'a>(text: &'a str, needles: &[&str]) -> Vec<&'a str> {
    text.lines()
        .filter(|l| needles.iter().all(|n| l.contains(n)))
        .collect()
}

/// ITA68 (test 34, D-4): threshold 5, armed, locked, three failures; the phone sets 3 → no ring
/// starts (the count becomes 2); the next failure rings once at volume 100 for 30 s.
#[tokio::test(start_paused = true)]
async fn test_ita68_lowered_threshold_fires_at_next_failure_not_at_change() {
    let rig = start_intruder(IntruderSpec {
        threshold: 5,
        ..IntruderSpec::default()
    })
    .await;
    rig.ready_locked().await;
    rig.typos(3).await;
    assert_eq!(rig.status().await["count"], 3);
    assert_result(
        &rig.set_threshold_now(&Via::Tailnet, 3).await,
        200,
        "threshold_set",
    );
    rig.ticks(3).await;
    rig.quiet().await;
    assert_eq!(rig.double().start_count(), 0, "the change never rings");
    let s = rig.status().await;
    assert_eq!(s["threshold"], 3, "{s}");
    assert_eq!(s["count"], 2, "count = threshold - 1: {s}");
    assert_eq!(s["state"], "watching", "{s}");
    rig.typos(1).await;
    assert!(rig.wait_starts(1).await, "the next failure rings");
    let starts = rig.double().starts();
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0].volume_percent(), ALARM_VOLUME_PERCENT);
    assert_eq!(starts[0].volume_percent(), 100);
    assert_eq!(
        starts[0].duration(),
        Duration::from_secs(u64::from(ALARM_DURATION_S))
    );
    assert_eq!(starts[0].duration(), Duration::from_secs(30));
}

/// ITA68 (test 35, D-4): threshold 3, two failures, the phone sets 5 → failures 3 and 4 do not
/// ring, the fifth does.
#[tokio::test(start_paused = true)]
async fn test_ita68_raised_threshold_needs_more_failures() {
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    rig.typos(2).await;
    assert_eq!(rig.status().await["count"], 2);
    assert_result(
        &rig.set_threshold_now(&Via::Tailnet, 5).await,
        200,
        "threshold_set",
    );
    rig.ticks(1).await;
    assert_eq!(rig.status().await["count"], 2, "the count is kept");
    rig.typos(2).await;
    rig.quiet().await;
    assert_eq!(
        rig.double().start_count(),
        0,
        "failures 3 and 4 do not ring"
    );
    assert_eq!(rig.status().await["count"], 4);
    rig.typos(1).await;
    assert!(rig.wait_starts(1).await, "the fifth rings");
    assert_eq!(rig.double().start_count(), 1);
}

/// ITA68 (test 36, D-1): a rig started with a valid threshold file 4 and config 3 says 4 from
/// its first status, before any tick; no `changed` and no `unreadable` line at start.
#[tokio::test(start_paused = true)]
async fn test_ita68_threshold_survives_restart() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec {
        threshold_file: Some(threshold_document(4)),
        ..IntruderSpec::default()
    })
    .await;
    assert_eq!(rig.status().await["threshold"], 4, "the first status");
    rig.ready_locked().await;
    rig.ticks(3).await;
    assert_eq!(rig.status().await["threshold"], 4);
    let text = logs.text();
    assert_eq!(
        count_lines(&text, "intruder alarm threshold changed"),
        0,
        "{text}"
    );
    assert_eq!(
        count_lines(&text, "intruder alarm threshold file unreadable"),
        0,
        "{text}"
    );
    // The value is used: three failures do not ring, the fourth does.
    rig.typos(3).await;
    rig.quiet().await;
    assert_eq!(rig.double().start_count(), 0);
    rig.typos(1).await;
    assert!(rig.wait_starts(1).await, "the fourth failure rings");
}

/// ITA68 (test 37, D-1, §4.4): a hand edit to 6 applies within one tick with one
/// `changed source=file threshold=6` line; a deletion goes back to the config value 3 within
/// one tick with one `changed source=remote_toml threshold=3` line.
#[tokio::test(start_paused = true)]
async fn test_ita68_hand_edit_and_delete_apply_within_one_tick() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    assert_eq!(rig.status().await["threshold"], 3);
    rig.write_threshold_file(6);
    rig.ticks(1).await;
    assert_eq!(
        rig.status().await["threshold"],
        6,
        "applied within one tick"
    );
    rig.ticks(3).await;
    let text = logs.text();
    let lines = lines_with_all(&text, &["intruder alarm threshold changed source=file"]);
    assert_eq!(lines.len(), 1, "{text}");
    assert!(lines[0].contains("threshold=6"), "{}", lines[0]);
    assert!(lines[0].contains("INFO"), "{}", lines[0]);

    std::fs::remove_file(rig.threshold_path()).unwrap();
    rig.ticks(1).await;
    assert_eq!(
        rig.status().await["threshold"],
        3,
        "deleted: remote.toml again"
    );
    rig.ticks(3).await;
    let text = logs.text();
    let lines = lines_with_all(
        &text,
        &["intruder alarm threshold changed source=remote_toml"],
    );
    assert_eq!(lines.len(), 1, "{text}");
    assert!(lines[0].contains("threshold=3"), "{}", lines[0]);
    assert_eq!(
        count_lines(&text, "intruder alarm threshold changed"),
        2,
        "{text}"
    );
    assert_eq!(
        count_lines(&text, "intruder alarm threshold file unreadable"),
        0,
        "a missing file is not unreadable: {text}"
    );
}

/// ITA68 (test 38, D-1, §4.4): corrupt, symlinked and `threshold: 11` files give the config
/// value with exactly one `threshold file unreadable` WARN over five ticks; a valid file 4
/// (config 3) turning corrupt gives that WARN plus exactly one `changed source=remote_toml
/// threshold=3` line; a valid file 3 (config 3) turning corrupt gives the WARN only; repairing
/// it with 5 applies 5 with one `changed source=file` line.
#[tokio::test(start_paused = true)]
async fn test_ita68_unreadable_threshold_file_falls_back_once() {
    let (logs, _guard) = capture_logs();
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    let path = rig.threshold_path();

    // Part 1: three unreadable shapes in a row, one WARN.
    let mark = logs.text().len();
    write_raw_threshold_file(&path, "{not json");
    rig.ticks(1).await;
    assert_eq!(rig.status().await["threshold"], 3);
    rig.ticks(2).await;
    std::fs::remove_file(&path).unwrap();
    let target = rig.state_dir().join("elsewhere.json");
    write_raw_threshold_file(&target, &threshold_document(7));
    std::os::unix::fs::symlink(&target, &path).unwrap();
    rig.ticks(1).await;
    assert_eq!(rig.status().await["threshold"], 3, "a symlink is refused");
    std::fs::remove_file(&path).unwrap();
    write_raw_threshold_file(&path, &threshold_document(11));
    rig.ticks(1).await;
    assert_eq!(
        rig.status().await["threshold"],
        3,
        "11 is refused, never clamped"
    );
    rig.ticks(1).await;
    let text = logs.text();
    let part = since(&text, mark);
    let warns = lines_with_all(part, &["intruder alarm threshold file unreadable"]);
    assert_eq!(warns.len(), 1, "one WARN per transition: {part}");
    assert!(warns[0].contains("WARN"), "{}", warns[0]);
    assert_eq!(
        count_lines(part, "intruder alarm threshold changed"),
        0,
        "{part}"
    );

    // Part 2: a valid 4 (config 3) turning corrupt → the WARN and one changed line with 3.
    rig.write_threshold_file(4);
    rig.ticks(1).await;
    assert_eq!(rig.status().await["threshold"], 4);
    let mark = logs.text().len();
    write_raw_threshold_file(&path, "{not json");
    rig.ticks(5).await;
    assert_eq!(rig.status().await["threshold"], 3);
    let text = logs.text();
    let part = since(&text, mark);
    assert_eq!(
        count_lines(part, "intruder alarm threshold file unreadable"),
        1,
        "{part}"
    );
    let changed = lines_with_all(
        part,
        &["intruder alarm threshold changed source=remote_toml"],
    );
    assert_eq!(changed.len(), 1, "{part}");
    assert!(changed[0].contains("threshold=3"), "{}", changed[0]);
    assert_eq!(
        count_lines(part, "intruder alarm threshold changed"),
        1,
        "{part}"
    );

    // Part 3: a valid 3 (config 3) turning corrupt → the WARN only.
    rig.write_threshold_file(3);
    rig.ticks(1).await;
    assert_eq!(rig.status().await["threshold"], 3);
    let mark = logs.text().len();
    write_raw_threshold_file(&path, "{not json");
    rig.ticks(5).await;
    let text = logs.text();
    let part = since(&text, mark);
    assert_eq!(
        count_lines(part, "intruder alarm threshold file unreadable"),
        1,
        "{part}"
    );
    assert_eq!(
        count_lines(part, "intruder alarm threshold changed"),
        0,
        "{part}"
    );

    // Part 4: repaired with 5 → applied, one changed source=file line.
    let mark = logs.text().len();
    rig.write_threshold_file(5);
    rig.ticks(5).await;
    assert_eq!(rig.status().await["threshold"], 5);
    let text = logs.text();
    let part = since(&text, mark);
    let changed = lines_with_all(part, &["intruder alarm threshold changed source=file"]);
    assert_eq!(changed.len(), 1, "{part}");
    assert!(changed[0].contains("threshold=5"), "{}", changed[0]);
    assert_eq!(
        count_lines(part, "intruder alarm threshold file unreadable"),
        0,
        "{part}"
    );
}

/// ITA68 (test 39, F3, D-4): a threshold change never touches the arm state: the armed-state
/// file's bytes, `armed` and the flash are unchanged, armed, disarmed or flashing.
#[tokio::test(start_paused = true)]
async fn test_ita68_threshold_change_never_touches_arm_state() {
    // Armed and watching.
    let rig = start_intruder(IntruderSpec::default()).await;
    rig.ready_locked().await;
    let before = std::fs::read(&rig.state_path).unwrap();
    assert_result(
        &rig.set_threshold_now(&Via::Tailnet, 4).await,
        200,
        "threshold_set",
    );
    rig.ticks(2).await;
    assert_eq!(std::fs::read(&rig.state_path).unwrap(), before);
    let s = rig.status().await;
    assert_eq!(s["armed"], true, "{s}");
    assert_eq!(s["state"], "watching", "{s}");
    assert_eq!(s["threshold"], 4, "{s}");

    // Disarmed.
    let off = start_intruder(IntruderSpec {
        armed: Some(false),
        ..IntruderSpec::default()
    })
    .await;
    off.ready().await;
    let before = std::fs::read(&off.state_path).unwrap();
    assert_result(
        &off.set_threshold_now(&Via::Tailnet, 6).await,
        200,
        "threshold_set",
    );
    off.ticks(2).await;
    assert_eq!(std::fs::read(&off.state_path).unwrap(), before);
    let s = off.status().await;
    assert_eq!(s["armed"], false, "{s}");
    assert_eq!(s["state"], "disarmed", "{s}");

    // Flashing after the siren ended: the flash and `armed` stay.
    let fired = start_intruder(IntruderSpec::default()).await;
    fired.ready_locked().await;
    fired.typos(3).await;
    assert!(fired.wait_starts(1).await, "the alarm starts");
    assert_result(
        &ring::ring_stop(&fired.h, &Via::Tailnet).await,
        200,
        "stopped",
    );
    fired.ticks(2).await;
    assert_eq!(fired.status().await["state"], "flashing");
    let before = std::fs::read(&fired.state_path).unwrap();
    assert_result(
        &fired.set_threshold_now(&Via::Tailnet, 2).await,
        200,
        "threshold_set",
    );
    fired.ticks(2).await;
    assert_eq!(std::fs::read(&fired.state_path).unwrap(), before);
    let s = fired.status().await;
    assert_eq!(s["armed"], true, "{s}");
    assert_eq!(s["state"], "flashing", "{s}");
    assert_eq!(s["threshold"], 2, "{s}");
    assert_eq!(fired.double().start_count(), 1, "no new ring");
}
