//! The preview judges with the thresholds of the daemon (GitHub #920, matrix DUI38).

#![allow(
    clippy::unwrap_used,
    clippy::float_cmp,
    reason = "Contractual integration tests use assertions on exact values"
)]

use std::fs;

use soos_enrollment_cli::read_enrollment_thresholds;
use soos_gui::thresholds::{
    daemon_pipeline_config, thresholds_changed, CHANGED_THRESHOLDS, DEFAULT_THRESHOLDS,
};
use soos_vision::VisionPipelineConfig;

/// The values of the file are used; without a file or a section the built-in ones are the daemon's.
#[test]
fn test_dui38_the_preview_uses_the_thresholds_of_the_daemon() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");
    let built_in = VisionPipelineConfig::default();

    assert_eq!(daemon_pipeline_config(&path), (built_in.clone(), true));
    fs::write(&path, "[preview]\nenabled = true\n").unwrap();
    assert_eq!(daemon_pipeline_config(&path), (built_in.clone(), true));

    fs::write(
        &path,
        "[pipeline.thresholds]\nmatch_threshold = 0.6\npad_threshold = 0.95\n",
    )
    .unwrap();
    let (config, known) = daemon_pipeline_config(&path);
    assert!(known);
    assert_eq!((config.match_threshold, config.pad_threshold), (0.6, 0.95));
    let rest = VisionPipelineConfig {
        match_threshold: built_in.match_threshold,
        pad_threshold: built_in.pad_threshold,
        ..config
    };
    assert_eq!(rest, built_in, "nothing else changes");
}

/// A file the daemon refuses gives the built-in thresholds, never the refused ones, and says so.
#[test]
fn test_dui38_a_file_that_cannot_be_used_is_said() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");
    for text in [
        "[pipeline\n",
        "[pipeline.thresholds]\nmatch_threshold = \"low\"\n",
        // Under the security floor.
        "[pipeline.thresholds]\nmatch_threshold = 0.01\n",
        "[pipeline.thresholds]\npad_threshold = 0.01\n",
        "[pipeline.thresholds]\npad_threshold = nan\n",
    ] {
        fs::write(&path, text).unwrap();
        assert_eq!(
            daemon_pipeline_config(&path),
            (VisionPipelineConfig::default(), false),
            "{text}"
        );
    }
    // Not a file at all.
    assert!(!daemon_pipeline_config(dir.path()).1);
    assert_eq!(
        DEFAULT_THRESHOLDS.note,
        "Default thresholds. The settings of this PC could not be read."
    );
}

/// The program reads them where the daemon does, and only the synthetic mode keeps the built-in ones.
#[test]
fn test_dui38_the_program_reads_the_file_of_the_daemon() {
    let main = include_str!("../../src/main.rs");
    assert!(main.contains("daemon_pipeline_config(Path::new(DAEMON_CONFIG_PATH))"));
    assert!(main.contains("app.note_default_thresholds()"));
    assert_eq!(main.matches("VisionPipelineConfig::default()").count(), 1);
}

/// DUI120: the app judges a picture without colour as the daemon of the same build does, from the
/// same file, and that rule is not a change of the thresholds.
#[test]
fn test_dui120_a_picture_without_colour_follows_the_rule_of_the_daemon() {
    use soos_camera_v4l::{applied_sensor_preference, SensorPreference};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");
    for (text, asked) in [
        ("", false),
        ("[pipeline]\nsensor_preference = \"prefer_ir\"\n", false),
        (
            "[pipeline]\nsensor_preference = \"prefer_ir\"\nallow_infrared = true\n",
            true,
        ),
    ] {
        fs::write(&path, text).unwrap();
        let (config, known) = daemon_pipeline_config(&path);
        let rule = applied_sensor_preference(Some(SensorPreference::PreferIr), asked);
        assert!(known, "{text}");
        assert_eq!(config.allow_monochrome, rule.allows_infrared(), "{text}");
        assert!(asked || !config.allow_monochrome, "{text}");
        let lab = soos_vision::VisionPipelineConfig {
            allow_monochrome: true,
            ..config
        };
        let now = read_enrollment_thresholds(&path).unwrap().thresholds;
        assert!(!thresholds_changed(&lab, Some(&now)), "{text}");
    }
}

/// DUI115: the pipeline keeps the thresholds of the start. When the file changes meanwhile, the window
/// says that it still judges with the ones from before.
#[test]
fn test_dui115_thresholds_changed_since_the_start_are_said() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");
    let read = |text: &str| {
        fs::write(&path, text).unwrap();
        read_enrollment_thresholds(&path).ok().map(|t| t.thresholds)
    };
    let start = "[pipeline.thresholds]\nmatch_threshold = 0.6\n";
    let same = read(start);
    let (config, _) = daemon_pipeline_config(&path);
    assert!(!thresholds_changed(&config, same.as_ref()));
    assert!(
        !thresholds_changed(&config, None),
        "not known is not changed"
    );
    let other = read("[pipeline.thresholds]\nmatch_threshold = 0.7\n");
    assert!(thresholds_changed(&config, other.as_ref()));
    let gone = read("");
    assert!(thresholds_changed(&config, gone.as_ref()));
    assert!(CHANGED_THRESHOLDS
        .note
        .contains("Close soos and open it again"));
}
