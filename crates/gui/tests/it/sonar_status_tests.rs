//! SSW8 (GitHub #819 PR 4): the read-only `Sonar:` row of the Analysis tile of Live: enums from
//! `daemon.toml` only, hidden while the experimental sonar is off, never any audio.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "Contractual test suite utilizes direct assertions and unwrap"
)]

use std::time::{Duration, Instant};

use soos_gui::proximity_status::RowTone;
use soos_gui::sonar_status::{
    parse_sonar_view, read_sonar_view, shown_sonar_row, sonar_row, SonarPoll, SonarView,
};

/// SSW8: the setting maps to the view; the daemon default and a missing file are off.
#[test]
fn test_ssw8_parse_sonar_view() {
    assert_eq!(parse_sonar_view(""), SonarView::Off);
    assert_eq!(
        parse_sonar_view("[presence]\nenabled = true\n"),
        SonarView::Off
    );
    assert_eq!(
        parse_sonar_view("[presence]\nsonar_enabled = false\n"),
        SonarView::Off
    );
    assert_eq!(
        parse_sonar_view("[presence]\nabsence_lock = \"on\"\nsonar_enabled = true\n"),
        SonarView::On
    );
    assert_eq!(
        parse_sonar_view("[presence]\nsonar_enabled = true\n"),
        SonarView::OnWithoutAbsenceLock
    );
    for bad in [
        "[presence]\nsonar_enabled = \"yes\"\n",
        "presence = 3\n",
        "not toml [",
    ] {
        assert_eq!(parse_sonar_view(bad), SonarView::Unknown, "{bad}");
    }
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        read_sonar_view(&dir.path().join("daemon.toml")),
        SonarView::Off
    );
}

/// SSW8: hidden while off; on shows experimental and never unlocks; fixed texts only.
#[test]
fn test_ssw8_rows() {
    assert_eq!(shown_sonar_row(SonarView::Off), None);
    let on = shown_sonar_row(SonarView::On).unwrap();
    assert_eq!(on.label, "Ultrasonic sensing");
    assert!(on.value.contains("experimental") && on.note.contains("never unlocks"));
    assert_eq!(on.tone, RowTone::Good);
    assert_eq!(
        sonar_row(SonarView::OnWithoutAbsenceLock).tone,
        RowTone::Warning
    );
    assert_eq!(sonar_row(SonarView::Unknown).value, "Not known");
    assert!(sonar_row(SonarView::Off).value.starts_with("Off"));
}

/// SSW8: the poll reads at most every two seconds; the disabled poll never reads.
#[test]
fn test_ssw8_poll_interval() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");
    let mut poll = SonarPoll::new(path.clone());
    let t0 = Instant::now();
    assert_eq!(poll.view_at(t0), SonarView::Off);
    std::fs::write(
        &path,
        "[presence]\nabsence_lock = \"on\"\nsonar_enabled = true\n",
    )
    .unwrap();
    assert_eq!(poll.view_at(t0 + Duration::from_secs(1)), SonarView::Off);
    assert_eq!(poll.view_at(t0 + Duration::from_secs(2)), SonarView::On);
    assert_eq!(SonarPoll::disabled().view_at(t0), SonarView::Off);
}
