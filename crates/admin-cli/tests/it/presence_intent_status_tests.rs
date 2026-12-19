//! Contract tests of the `Presence Intent:` line of `soos-admin status` (GitHub #680 wiring
//! change, matrix DBI26): the double-blink gesture is reported with the state of its opt-in
//! eye-state model, so an operator who turned it on without the model reads "double blink: model
//! missing" instead of wondering why presence never unlocks. Only fixed words are printed,
//! never a raw value of either file.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::path::Path;

use soos_admin_cli::presence_intent::{
    presence_intent_summary, presence_intent_summary_from, EYE_STATE_MODEL_ID,
};

const ATTESTED_MANIFEST: &str = "[manifest]\nversion = \"2.0.0\"\n\n\
    [models.mediapipe_face_landmarker_v2]\nid = \"mediapipe_face_landmarker_v2\"\n\
    filename = \"face_landmarker.task\"\nsha256 = \"00\"\n";

const SHIPPED_MANIFEST: &str = "[manifest]\nversion = \"2.0.0\"\n\n\
    [models.scrfd_500m_kps]\nid = \"scrfd_500m_kps\"\nfilename = \"scrfd_500m_kps.onnx\"\n";

fn blink(models_dir: Option<&str>) -> String {
    let mut text = String::from("[presence]\npresence_intent = \"double_blink\"\n");
    if let Some(dir) = models_dir {
        text.push_str(&format!("[pipeline]\nmodels_dir = \"{dir}\"\n"));
    }
    text
}

/// DBI26: the default and `"none"` read off; the manifest is never read then.
#[test]
fn test_dbi26_off_without_the_gesture() {
    for text in [
        "",
        "[presence]\nenabled = true\n",
        "[presence]\npresence_intent = \"none\"\n",
    ] {
        let summary = presence_intent_summary_from(text, |_| panic!("manifest read"), |_| true);
        assert_eq!(summary, "off");
    }
}

/// DBI26: a value soos-daemon refuses is reported as such, never echoed.
#[test]
fn test_dbi26_invalid_values_are_unknown_and_never_echoed() {
    for text in [
        "[presence]\npresence_intent = \"long_close\"\n",
        "[presence]\npresence_intent = \"SECRET-VALUE\"\n",
        "[presence]\npresence_intent = 1\n",
        "[presence]\npresence_intent = [\"double_blink\"]\n",
        "not toml = = =",
    ] {
        let summary = presence_intent_summary_from(text, |_| panic!("manifest read"), |_| true);
        assert!(summary.starts_with("unknown ("), "{text}: {summary}");
        assert!(!summary.contains("SECRET") && !summary.contains("long_close"));
    }
}

/// DBI26: the gesture without the attested model says "double blink: model missing" and how
/// to install it.
#[test]
fn test_dbi26_gesture_without_model_is_model_missing() {
    let summary = presence_intent_summary_from(
        &blink(None),
        |_| Ok(SHIPPED_MANIFEST.into()),
        |_| panic!("no file check without an entry"),
    );
    assert!(
        summary.starts_with("double blink: model missing"),
        "{summary}"
    );
    assert!(summary.contains("scripts/download_models.sh --with-optional"));
    assert!(summary.contains("never unlocks"));
}

/// DBI26: the manifest is read from `[pipeline] models_dir`, `/var/lib/soos/models` by default.
#[test]
fn test_dbi26_manifest_path_follows_models_dir() {
    let mut seen = Vec::new();
    for (text, expected) in [
        (blink(None), "/var/lib/soos/models/manifest.toml"),
        (blink(Some("/srv/models")), "/srv/models/manifest.toml"),
    ] {
        let _ = presence_intent_summary_from(
            &text,
            |path| {
                seen.push(path.to_path_buf());
                Ok(ATTESTED_MANIFEST.into())
            },
            |_| true,
        );
        assert_eq!(seen.pop().unwrap(), Path::new(expected));
    }
}

/// DBI26: an attested entry whose file is missing stops soos-daemon at start-up.
#[test]
fn test_dbi26_attested_entry_without_file() {
    let mut checked = None;
    let summary = presence_intent_summary_from(
        &blink(None),
        |_| Ok(ATTESTED_MANIFEST.into()),
        |path| {
            checked = Some(path.to_path_buf());
            false
        },
    );
    assert_eq!(
        checked.unwrap(),
        Path::new("/var/lib/soos/models/face_landmarker.task")
    );
    assert!(
        summary.starts_with("double blink: model file missing"),
        "{summary}"
    );
}

/// DBI26: an attested entry with its file reads as attested.
#[test]
fn test_dbi26_attested_entry_with_file() {
    let summary =
        presence_intent_summary_from(&blink(None), |_| Ok(ATTESTED_MANIFEST.into()), |_| true);
    assert!(
        summary.starts_with("double blink (eye-state model attested"),
        "{summary}"
    );
}

/// DBI26: a file name that is not a plain name is never joined to the directory.
#[test]
fn test_dbi26_path_like_file_name_is_unknown() {
    for name in ["../etc/passwd", "a/b.task", "", ".."] {
        let manifest = ATTESTED_MANIFEST.replace("face_landmarker.task", name);
        let summary = presence_intent_summary_from(
            &blink(None),
            |_| Ok(manifest.clone()),
            |_| panic!("a path-like name is never checked"),
        );
        assert!(
            summary.starts_with("double blink: model state unknown"),
            "{summary}"
        );
    }
}

/// DBI26: an unreadable or invalid manifest is unknown, with a fixed reason.
#[test]
fn test_dbi26_unreadable_manifest_is_unknown() {
    let denied = presence_intent_summary_from(
        &blink(None),
        |_| Err(std::io::ErrorKind::PermissionDenied),
        |_| true,
    );
    assert_eq!(
        denied,
        "double blink: model state unknown (models manifest permission denied; run as root)"
    );
    let broken = presence_intent_summary_from(&blink(None), |_| Ok("= =".into()), |_| true);
    assert_eq!(
        broken,
        "double blink: model state unknown (models manifest unreadable)"
    );
}

/// DBI26: the model id mirrors soos-inference-ort's and the file readers are bounded.
#[test]
fn test_dbi26_reads_real_files() {
    assert_eq!(EYE_STATE_MODEL_ID, "mediapipe_face_landmarker_v2");
    let dir = tempfile::tempdir().unwrap();
    let models = dir.path().join("models");
    std::fs::create_dir(&models).unwrap();
    std::fs::write(models.join("manifest.toml"), ATTESTED_MANIFEST).unwrap();
    std::fs::write(models.join("face_landmarker.task"), b"x").unwrap();
    let daemon = dir.path().join("daemon.toml");
    std::fs::write(&daemon, blink(Some(models.to_str().unwrap()))).unwrap();
    assert!(presence_intent_summary(&daemon).starts_with("double blink (eye-state model attested"));
    assert_eq!(
        presence_intent_summary(&dir.path().join("absent.toml")),
        "off"
    );
}

/// DBI26 (review MINOR 1): with `[presence] enabled = false` soos-daemon never starts presence
/// and never loads the model, so the line says presence is off, without reading the manifest;
/// a non-boolean `enabled` is refused like soos-daemon refuses it.
#[test]
fn test_dbi26_gesture_with_presence_off_reads_presence_off() {
    let text = "[presence]\nenabled = false\npresence_intent = \"double_blink\"\n";
    let summary =
        presence_intent_summary_from(text, |_| panic!("manifest read"), |_| panic!("file check"));
    assert_eq!(
        summary,
        "double blink (presence off: [presence] enabled = false, the eye-state model is not loaded)"
    );
    let on = "[presence]\nenabled = true\npresence_intent = \"double_blink\"\n";
    assert!(
        presence_intent_summary_from(on, |_| Ok(ATTESTED_MANIFEST.into()), |_| true)
            .starts_with("double blink (eye-state model attested")
    );
    let bad = "[presence]\nenabled = \"no\"\npresence_intent = \"double_blink\"\n";
    let summary =
        presence_intent_summary_from(bad, |_| panic!("manifest read"), |_| panic!("file check"));
    assert!(summary.starts_with("unknown ("), "{summary}");
}

/// EMD9 (GitHub #881): both "missing" lines name the setup step that downloads, verifies and
/// attests the model, and keep the manual path.
#[test]
fn test_emd9_missing_lines_name_the_setup_step() {
    let missing = presence_intent_summary_from(
        &blink(None),
        |_| Ok(SHIPPED_MANIFEST.into()),
        |_| panic!("no file check without an entry"),
    );
    let file_missing =
        presence_intent_summary_from(&blink(None), |_| Ok(ATTESTED_MANIFEST.into()), |_| false);
    for summary in [&missing, &file_missing] {
        assert!(
            summary.contains("./scripts/setup.sh --eye-model on"),
            "{summary}"
        );
        assert!(summary.is_ascii() && !summary.contains('\n'), "{summary}");
    }
    assert!(missing.contains("scripts/download_models.sh --with-optional"));
}
