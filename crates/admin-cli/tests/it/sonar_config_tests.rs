//! `soos-admin sonar on|off` and the `Sonar:` status line (GitHub #819 PR 4, ADR 2026-12-19
//! "Experimental Ultrasonic Sonar Presence Sensing", amendment "PR 4"; matrix SSW5–SSW6).
//! Everything runs against temporary files: no root, no daemon, no audio.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite uses assertions, unwrap and indexing"
)]

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use clap::Parser;
use soos_admin_cli::absence_lock_config::{render_absence_lock, AbsenceLockRequest};
use soos_admin_cli::args::{Cli, Commands, SonarAction};
use soos_admin_cli::presence_mode::parse_absence_lock;
use soos_admin_cli::sonar_config::{
    parse_sonar, render_sonar, sonar_summary, write_sonar, SonarOutcome, SonarRequest,
    SonarSettings, DEFAULT_DAEMON_CONFIG, SONAR_BLOCK_BEGIN, SONAR_BLOCK_END, SONAR_USER_STEPS,
};

const ON: SonarRequest = SonarRequest::On {
    max_unconfirmed_s: None,
};

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("soos_sonar_cfg_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A file with the absence lock on, written by `soos-admin absence-lock on`.
fn with_absence_lock(original: &str) -> String {
    render_absence_lock(original, AbsenceLockRequest::On { delay_s: None })
        .unwrap()
        .unwrap_or_else(|| original.to_string())
}

fn without_sonar_keys(text: &str) -> toml::Table {
    let mut root: toml::Table = text.parse().unwrap();
    if let Some(toml::Value::Table(presence)) = root.get_mut("presence") {
        presence.remove("sonar_enabled");
        presence.remove("sonar_max_unconfirmed_s");
    }
    root
}

/// SSW5: `on` needs the absence lock (the daemon's startup rule) and is refused otherwise,
/// whatever else the file holds; nothing is written then.
#[test]
fn test_ssw5_on_needs_the_absence_lock() {
    for original in [
        "",
        "[pipeline]\ncamera_device = \"/dev/video2\"\n",
        "[presence]\nabsence_lock = \"off\"\n",
    ] {
        let error = render_sonar(original, ON).unwrap_err().to_string();
        assert!(error.contains("absence-lock on"), "{error}");
    }
    let dir = scratch("needs");
    let path = dir.join("daemon.toml");
    assert!(write_sonar(&path, ON).is_err());
    assert!(!path.exists(), "on never creates a file");
    assert_eq!(
        write_sonar(&path, SonarRequest::Off).unwrap(),
        SonarOutcome::Unchanged
    );
    assert!(!path.exists(), "off on a missing file creates nothing");
}

/// SSW5: `on` adds a managed block inside `[presence]` (after the absence lock block when that
/// block holds the header), writes no default bound, keeps every other key, and is idempotent;
/// `off` restores the earlier text.
#[test]
fn test_ssw5_on_and_off_edit_only_the_managed_block() {
    for base in [
        "[pipeline]\ncamera_device = \"/dev/video2\"\n",
        "[presence]\nenabled = true\n\n[pipeline]\ncamera_device = \"/dev/video2\"\n",
    ] {
        let original = with_absence_lock(base);
        let text = render_sonar(&original, ON).unwrap().expect("changed");
        assert!(text.contains(SONAR_BLOCK_BEGIN) && text.contains(SONAR_BLOCK_END));
        assert!(!text.contains("sonar_max_unconfirmed_s"), "{text}");
        assert_eq!(
            parse_sonar(&text),
            Some(SonarSettings {
                enabled: true,
                max_unconfirmed_s: 60
            })
        );
        assert!(parse_absence_lock(&text).unwrap().on);
        assert_eq!(without_sonar_keys(&text), without_sonar_keys(&original));
        // The blocks never nest.
        let sonar_begin = text.find(SONAR_BLOCK_BEGIN).unwrap();
        let absence_end = text.find("# END soos-admin presence.absence_lock").unwrap();
        let absence_begin = text
            .find("# BEGIN soos-admin presence.absence_lock")
            .unwrap();
        assert!(
            sonar_begin > absence_end || sonar_begin < absence_begin,
            "{text}"
        );
        assert_eq!(render_sonar(&text, ON).unwrap(), None, "idempotent");
        let off = render_sonar(&text, SonarRequest::Off)
            .unwrap()
            .expect("changed");
        assert_eq!(off, original);
        assert_eq!(render_sonar(&off, SonarRequest::Off).unwrap(), None);

        let bounded = render_sonar(
            &original,
            SonarRequest::On {
                max_unconfirmed_s: Some(120),
            },
        )
        .unwrap()
        .unwrap();
        assert!(bounded.contains("sonar_max_unconfirmed_s = 120"));
        assert_eq!(parse_sonar(&bounded).unwrap().max_unconfirmed_s, 120);
    }
}

/// SSW5: the bound is checked against the daemon's range; keys set by hand outside the block
/// with other values, misplaced sonar keys and broken markers are refused.
#[test]
fn test_ssw5_refusals() {
    let original = with_absence_lock("");
    for bound in [0, 9, 301, 10_000] {
        assert!(render_sonar(
            &original,
            SonarRequest::On {
                max_unconfirmed_s: Some(bound)
            }
        )
        .is_err());
    }
    for bound in [10, 300] {
        assert!(render_sonar(
            &original,
            SonarRequest::On {
                max_unconfirmed_s: Some(bound)
            }
        )
        .is_ok());
    }
    let by_hand = "[presence]\nabsence_lock = \"on\"\nsonar_enabled = true\n";
    assert_eq!(render_sonar(by_hand, ON).unwrap(), None);
    assert!(render_sonar(by_hand, SonarRequest::Off).is_err());
    let broken = format!("{original}{SONAR_BLOCK_BEGIN}\n");
    assert!(render_sonar(&broken, SonarRequest::Off).is_err());
    assert_eq!(parse_sonar("[sonar]\nenabled = true\n"), None);
    assert_eq!(parse_sonar("[presence]\nSonar_Enable = true\n"), None);
    assert_eq!(parse_sonar("[presence]\nsonar_enabled = \"yes\"\n"), None);
    assert_eq!(
        parse_sonar("[presence]\nsonar_max_unconfirmed_s = 5\n"),
        None
    );
    assert_eq!(
        parse_sonar(""),
        Some(SonarSettings {
            enabled: false,
            max_unconfirmed_s: 60
        }),
        "off by default"
    );
}

/// SSW5: while the sonar is on, `soos-admin absence-lock` refuses any change (the daemon would
/// refuse the sonar without the watch); an unchanged request still passes.
#[test]
fn test_ssw5_absence_lock_changes_wait_for_the_sonar() {
    let on = render_sonar(&with_absence_lock(""), ON).unwrap().unwrap();
    let error = render_absence_lock(&on, AbsenceLockRequest::Off)
        .unwrap_err()
        .to_string();
    assert!(error.contains("soos-admin sonar off"), "{error}");
    assert!(render_absence_lock(&on, AbsenceLockRequest::On { delay_s: Some(20) }).is_err());
    assert_eq!(
        render_absence_lock(&on, AbsenceLockRequest::On { delay_s: None }).unwrap(),
        None
    );
    let off = render_sonar(&on, SonarRequest::Off).unwrap().unwrap();
    assert!(render_absence_lock(&off, AbsenceLockRequest::Off)
        .unwrap()
        .is_some());
}

/// SSW5: the command parses, writes atomically with the mode kept, and prints the owner's
/// user-side steps (never run) with the audibility warning.
#[test]
fn test_ssw5_command_and_file_write() {
    let cli =
        Cli::try_parse_from(["soos-admin", "sonar", "on", "--max-unconfirmed-s", "90"]).unwrap();
    match cli.command {
        Commands::Sonar(args) => {
            assert_eq!(
                args.action,
                SonarAction::On {
                    max_unconfirmed_s: Some(90)
                }
            );
            assert_eq!(args.config, PathBuf::from(DEFAULT_DAEMON_CONFIG));
        }
        other => panic!("{other:?}"),
    }
    assert!(Cli::try_parse_from(["soos-admin", "sonar", "maybe"]).is_err());
    assert!(Cli::try_parse_from(["soos-admin", "sonar", "calibrate"]).is_err());

    let dir = scratch("write");
    let path = dir.join("daemon.toml");
    std::fs::write(&path, with_absence_lock("")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
    assert_eq!(write_sonar(&path, ON).unwrap(), SonarOutcome::Updated);
    assert_eq!(write_sonar(&path, ON).unwrap(), SonarOutcome::Unchanged);
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o640
    );
    assert!(
        parse_sonar(&std::fs::read_to_string(&path).unwrap())
            .unwrap()
            .enabled
    );
    for needle in [
        "pets",
        "--calibrate",
        "systemctl --user enable",
        "not as root",
    ] {
        assert!(SONAR_USER_STEPS.contains(needle), "{needle}");
    }
}

fn summary_of(text: Option<&str>) -> String {
    let dir = scratch("summary");
    let path = dir.join("daemon.toml");
    if let Some(text) = text {
        std::fs::write(&path, text).unwrap();
    }
    sonar_summary(&path)
}

/// SSW6: the `Sonar:` line shows the mode and the bound only: off by default, on with the
/// absence lock, unknown when the daemon would refuse the settings.
#[test]
fn test_ssw6_status_line() {
    assert_eq!(summary_of(None), "off (experimental)");
    assert_eq!(summary_of(Some("")), "off (experimental)");
    let on = render_sonar(
        &with_absence_lock(""),
        SonarRequest::On {
            max_unconfirmed_s: Some(45),
        },
    )
    .unwrap()
    .unwrap();
    let line = summary_of(Some(&on));
    assert!(line.starts_with("ON (experimental;"), "{line}");
    assert!(line.contains("every 45 s"), "{line}");
    let line = summary_of(Some("[presence]\nsonar_enabled = true\n"));
    assert!(
        line.starts_with("unknown") && line.contains("absence_lock"),
        "{line}"
    );
    let line = summary_of(Some("[presence]\nsonar_enabled = 7\n"));
    assert!(line.starts_with("unknown (invalid"), "{line}");
    assert!(!line.contains('7'), "never a raw value: {line}");
}
