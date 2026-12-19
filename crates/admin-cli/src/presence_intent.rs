//! The `Presence Intent:` line of `soos-admin status` (GitHub #680 wiring change, ADR 2026-12-19
//! "Eye-State Model for the Double-Blink Intent Signal" item (6)): `[presence] presence_intent`
//! of `daemon.toml` and, for `"double_blink"`, whether the deployed models manifest attests the
//! opt-in eye-state model `mediapipe_face_landmarker_v2` and its file is present. soos-daemon
//! builds the backend only then; otherwise presence never unlocks (fail closed). The hash itself
//! is checked by soos-daemon at start-up, not here. Only fixed words are printed, never a raw
//! value of either file.

use std::path::{Path, PathBuf};

use soos_camera_v4l::daemon_config::{read_daemon_config_text, DaemonConfigError};

/// Manifest id of the eye-state model, mirrored from
/// `soos_inference_ort::FACE_LANDMARKER_MODEL_ID` (soos-admin does not link ONNX Runtime; the
/// copy is pinned equal by `soos-invariants::intent_crate_contract`).
pub const EYE_STATE_MODEL_ID: &str = "mediapipe_face_landmarker_v2";

/// soos-daemon's default `[pipeline] models_dir`.
pub const DEFAULT_MODELS_DIR: &str = "/var/lib/soos/models";

const MODEL_MISSING: &str = "double blink: model missing (presence never unlocks; run \
     ./scripts/setup.sh --eye-model on, or by hand scripts/download_models.sh --with-optional, \
     then append its opt-in table to the deployed manifest.toml and restart soos-daemon; \
     Docs/DAEMON.md section 6.5)";
const MODEL_FILE_MISSING: &str = "double blink: model file missing (soos-daemon refuses to start \
     while its manifest attests a missing file; run ./scripts/setup.sh --eye-model on, or \
     scripts/download_models.sh --with-optional)";
const MODEL_ATTESTED: &str = "double blink (eye-state model attested; soos-daemon checks its \
     hash at start-up and logs whether it loaded)";
const PRESENCE_OFF: &str = "double blink (presence off: [presence] enabled = false, the eye-state \
     model is not loaded)";
const INVALID: &str = "unknown (invalid [presence] presence_intent: soos-daemon refuses to start)";

/// The line for the `daemon.toml` at `path`, reading the deployed manifest it names.
#[must_use]
pub fn presence_intent_summary(path: &Path) -> String {
    match read_daemon_config_text(path) {
        Ok(text) => presence_intent_summary_from(
            &text,
            |manifest| {
                read_daemon_config_text(manifest).map_err(|err| match err {
                    DaemonConfigError::Unreadable(kind) => kind,
                    DaemonConfigError::NotFound => std::io::ErrorKind::NotFound,
                    _ => std::io::ErrorKind::InvalidData,
                })
            },
            Path::is_file,
        ),
        Err(DaemonConfigError::NotFound) => "off".to_string(),
        Err(DaemonConfigError::Unreadable(std::io::ErrorKind::PermissionDenied)) => {
            "unknown (permission denied; run as root)".to_string()
        }
        Err(_) => "unknown (daemon.toml unreadable)".to_string(),
    }
}

/// The line for a `daemon.toml` text; `read_manifest` reads the manifest at the given path and
/// `is_file` checks the model file (test seams). Neither runs without the gesture.
pub fn presence_intent_summary_from(
    daemon_text: &str,
    read_manifest: impl FnOnce(&Path) -> Result<String, std::io::ErrorKind>,
    is_file: impl FnOnce(&Path) -> bool,
) -> String {
    let Some(models_dir) = double_blink_models_dir(daemon_text) else {
        return INVALID.to_string();
    };
    let Some(models_dir) = models_dir else {
        return "off".to_string();
    };
    let Some(models_dir) = models_dir else {
        return PRESENCE_OFF.to_string();
    };
    let manifest = match read_manifest(&models_dir.join("manifest.toml")) {
        Ok(text) => text,
        Err(std::io::ErrorKind::PermissionDenied) => {
            return "double blink: model state unknown (models manifest permission denied; run \
                    as root)"
                .to_string()
        }
        Err(_) => return unreadable(),
    };
    let Ok(root) = manifest.parse::<toml::Table>() else {
        return unreadable();
    };
    let entry = root
        .get("models")
        .and_then(toml::Value::as_table)
        .and_then(|models| models.get(EYE_STATE_MODEL_ID));
    let Some(entry) = entry else {
        return MODEL_MISSING.to_string();
    };
    let filename = entry
        .as_table()
        .and_then(|table| table.get("filename"))
        .and_then(toml::Value::as_str)
        .filter(|name| is_plain_file_name(name));
    let Some(filename) = filename else {
        return "double blink: model state unknown (invalid manifest entry)".to_string();
    };
    if is_file(&models_dir.join(filename)) {
        MODEL_ATTESTED.to_string()
    } else {
        MODEL_FILE_MISSING.to_string()
    }
}

/// `None` when soos-daemon refuses the text; `Some(None)` without the gesture;
/// `Some(Some(None))` with the gesture but `[presence] enabled = false` (soos-daemon then never
/// starts presence nor loads the model); otherwise the models directory.
fn double_blink_models_dir(text: &str) -> Option<Option<Option<PathBuf>>> {
    let root: toml::Table = text.parse().ok()?;
    let presence = match root.get("presence") {
        None => None,
        Some(presence) => Some(presence.as_table()?),
    };
    let intent = presence.and_then(|table| table.get("presence_intent"));
    match intent.map(toml::Value::as_str) {
        None | Some(Some("none")) => return Some(None),
        Some(Some("double_blink")) => {}
        Some(_) => return None,
    }
    // `[presence] enabled` defaults to true in soos-daemon; a non-boolean value is refused.
    let enabled = match presence.and_then(|table| table.get("enabled")) {
        None => true,
        Some(value) => value.as_bool()?,
    };
    if !enabled {
        return Some(Some(None));
    }
    let dir = match root.get("pipeline") {
        None => None,
        Some(pipeline) => pipeline.as_table()?.get("models_dir"),
    };
    match dir {
        None => Some(Some(Some(PathBuf::from(DEFAULT_MODELS_DIR)))),
        Some(value) => Some(Some(Some(PathBuf::from(value.as_str()?)))),
    }
}

/// A single path component other than `.` and `..`.
fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains('/') && !name.contains('\0')
}

fn unreadable() -> String {
    "double blink: model state unknown (models manifest unreadable)".to_string()
}
