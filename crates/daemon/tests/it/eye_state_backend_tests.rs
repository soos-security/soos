//! Contract tests of the eye-state backend wiring of the double-blink presence intent (GitHub
//! #680 wiring change, ADR 2026-12-19 "Eye-State Model for the Double-Blink Intent Signal" item
//! (6), matrix DBI24 and DBI25): `soos-daemon` builds the MediaPipe eye-state backend only when
//! `[presence] presence_intent = "double_blink"` and the deployed manifest attests
//! `mediapipe_face_landmarker_v2`; otherwise it keeps the fail-closed path (no backend, every
//! presence scan `Aborted(ModelUnavailable)`) with one clear start-up message, never a panic and
//! never a fallback to "no intent required".

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::print_stdout,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use soos_daemon::config::PipelineConfig;
use soos_daemon::eye_state_backend::{
    load_eye_state_backend, select_eye_state_backend, EyeStateBackend, StartupNotice,
};
use soos_inference_ort::{
    EyeOpenness, EyeStateEstimator, InferenceError, MockEyeStateEstimator, FACE_LANDMARKER_MODEL_ID,
};
use soos_intent::IntentGesture;

const BLINK: Option<IntentGesture> = Some(IntentGesture::DoubleBlink);

fn mock() -> Arc<dyn EyeStateEstimator> {
    Arc::new(MockEyeStateEstimator::new_constant(EyeOpenness {
        left: 0.9,
        right: 0.9,
    }))
}

fn repo_file(rel: &str) -> String {
    std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(rel),
    )
    .unwrap()
}

/// The `[models.mediapipe_face_landmarker_v2]` table of `models/optional_models.toml`.
fn optional_eye_state_table() -> String {
    let optional = repo_file("models/optional_models.toml");
    let header = format!("[models.{FACE_LANDMARKER_MODEL_ID}]");
    let start = optional.find(&header).expect("optional eye-state table");
    let rest = &optional[start..];
    let end = rest[1..].find("\n[").map_or(rest.len(), |i| i + 1);
    rest[..end].to_string()
}

fn pipeline_config(models_dir: &Path) -> PipelineConfig {
    PipelineConfig {
        models_dir: models_dir.to_path_buf(),
        ..Default::default()
    }
}

// ---------------------------------------------------------------------------------------
// DBI24: the selection rule (pure, injected loader)
// ---------------------------------------------------------------------------------------

/// DBI24: without a gesture nothing is loaded, whatever the manifest attests.
#[test]
fn test_dbi24_no_gesture_loads_nothing() {
    for attested in [false, true] {
        let calls = Cell::new(0);
        let backend = select_eye_state_backend(None, attested, || {
            calls.set(calls.get() + 1);
            Ok(mock())
        });
        assert!(matches!(backend, EyeStateBackend::NotRequested));
        assert!(backend.estimator().is_none());
        assert_eq!(
            calls.get(),
            0,
            "the model is never loaded without the gesture"
        );
        assert_eq!(backend.status(), "off");
        assert!(backend.startup_notice().is_none());
    }
}

/// DBI24: the gesture without an attested model keeps the fail-closed path and says why.
#[test]
fn test_dbi24_gesture_without_attested_model_is_model_missing() {
    let calls = Cell::new(0);
    let backend = select_eye_state_backend(BLINK, false, || {
        calls.set(calls.get() + 1);
        Ok(mock())
    });
    assert!(matches!(backend, EyeStateBackend::ModelMissing));
    assert!(
        backend.estimator().is_none(),
        "no backend: scans fail closed"
    );
    assert_eq!(calls.get(), 0, "an unattested model is never read");
    assert_eq!(backend.status(), "double blink: model missing");
    let Some(StartupNotice::Warn(text)) = backend.startup_notice() else {
        panic!("a missing model is a start-up warning");
    };
    for needle in [
        "double blink: model missing",
        FACE_LANDMARKER_MODEL_ID,
        "scripts/download_models.sh --with-optional",
        "never unlocks",
        "password and face unlock without presence are unchanged",
    ] {
        assert!(text.contains(needle), "warning names `{needle}`: {text}");
    }
}

/// DBI24: an attested model that fails to load refuses the gesture (no fallback).
#[test]
fn test_dbi24_load_failure_refuses_the_gesture() {
    let backend = select_eye_state_backend(BLINK, true, || {
        Err(InferenceError::EyeStateFailed("conversion refused".into()))
    });
    assert!(matches!(backend, EyeStateBackend::LoadFailed));
    assert!(
        backend.estimator().is_none(),
        "no backend: scans fail closed"
    );
    assert_eq!(backend.status(), "double blink: model load failed");
    let Some(StartupNotice::Warn(text)) = backend.startup_notice() else {
        panic!("a load failure is a start-up warning");
    };
    assert!(text.contains("double blink: model load failed"));
    assert!(text.contains("never unlocks"));
}

/// DBI24: an attested model that loads is the backend the worker gets.
#[test]
fn test_dbi24_attested_model_that_loads_is_wired() {
    let backend_arc = mock();
    let expected = Arc::clone(&backend_arc);
    let backend = select_eye_state_backend(BLINK, true, move || Ok(backend_arc));
    let estimator = backend.estimator().expect("the backend is wired");
    assert!(Arc::ptr_eq(&estimator, &expected));
    assert_eq!(backend.status(), "double blink: ready");
    assert!(matches!(
        backend.startup_notice(),
        Some(StartupNotice::Info(text)) if text.contains(FACE_LANDMARKER_MODEL_ID)
    ));
}

/// DBI24: the redacted `Debug` of the selection never prints the backend.
#[test]
fn test_dbi24_debug_names_the_variant_only() {
    let ready = select_eye_state_backend(BLINK, true, || Ok(mock()));
    assert_eq!(format!("{ready:?}"), "Ready");
    assert_eq!(
        format!("{:?}", EyeStateBackend::ModelMissing),
        "ModelMissing"
    );
}

// ---------------------------------------------------------------------------------------
// DBI25: the production loader over a models directory
// ---------------------------------------------------------------------------------------

/// DBI25: without a gesture the loader never touches the models directory.
#[test]
fn test_dbi25_loader_without_gesture_touches_nothing() {
    let config = pipeline_config(Path::new("/nonexistent/soos-dbi25"));
    assert!(matches!(
        load_eye_state_backend(&config, None),
        EyeStateBackend::NotRequested
    ));
}

/// DBI25: the shipped manifest does not attest the bundle: model missing.
#[test]
fn test_dbi25_shipped_manifest_is_model_missing() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("manifest.toml"),
        repo_file("models/manifest.toml"),
    )
    .unwrap();
    let backend = load_eye_state_backend(&pipeline_config(dir.path()), BLINK);
    assert!(
        matches!(backend, EyeStateBackend::ModelMissing),
        "{backend:?}"
    );
}

/// DBI25: the optional table appended without its file is a load failure, never a panic.
#[test]
fn test_dbi25_attested_entry_without_file_is_load_failed() {
    let dir = tempfile::tempdir().unwrap();
    let manifest = format!(
        "{}\n{}",
        repo_file("models/manifest.toml"),
        optional_eye_state_table()
    );
    std::fs::write(dir.path().join("manifest.toml"), manifest).unwrap();
    let backend = load_eye_state_backend(&pipeline_config(dir.path()), BLINK);
    assert!(
        matches!(backend, EyeStateBackend::LoadFailed),
        "{backend:?}"
    );
}

/// DBI25: a file that is not the attested bundle is refused (hash check), never loaded.
#[test]
fn test_dbi25_wrong_bundle_bytes_are_load_failed() {
    let dir = tempfile::tempdir().unwrap();
    let manifest = format!(
        "{}\n{}",
        repo_file("models/manifest.toml"),
        optional_eye_state_table()
    );
    std::fs::write(dir.path().join("manifest.toml"), manifest).unwrap();
    std::fs::write(dir.path().join("face_landmarker.task"), b"not the bundle").unwrap();
    let backend = load_eye_state_backend(&pipeline_config(dir.path()), BLINK);
    assert!(
        matches!(backend, EyeStateBackend::LoadFailed),
        "{backend:?}"
    );
}

/// DBI25: an unreadable manifest is a load failure, never a panic.
#[test]
fn test_dbi25_missing_manifest_is_load_failed() {
    let dir = tempfile::tempdir().unwrap();
    let backend = load_eye_state_backend(&pipeline_config(dir.path()), BLINK);
    assert!(
        matches!(backend, EyeStateBackend::LoadFailed),
        "{backend:?}"
    );
}

/// DBI25 (real model, `SOOS_MODELS_DIR`): the attested bundle loads into a ready backend
/// whose reads stay bounded; skipped when the bundle is not installed.
#[test]
fn test_dbi25_real_bundle_loads_when_attested() {
    let Some(source) = std::env::var_os("SOOS_MODELS_DIR").map(PathBuf::from) else {
        println!("SKIPPED test_dbi25_real_bundle_loads_when_attested: SOOS_MODELS_DIR unset");
        return;
    };
    let bundle = source.join("face_landmarker.task");
    if !bundle.is_file() {
        println!("SKIPPED test_dbi25_real_bundle_loads_when_attested: no bundle");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(&bundle, dir.path().join("face_landmarker.task")).unwrap();
    std::fs::write(
        dir.path().join("manifest.toml"),
        format!(
            "[manifest]\nversion = \"2.0.0\"\n{}",
            optional_eye_state_table()
        ),
    )
    .unwrap();
    let backend = load_eye_state_backend(&pipeline_config(dir.path()), BLINK);
    let estimator = backend.estimator().expect("the attested bundle loads");
    // A faceless crop fails closed; the read is bounded.
    let started = std::time::Instant::now();
    assert!(estimator
        .eye_openness(&vec![128u8; 112 * 112 * 3], 112, 112)
        .is_err());
    assert!(started.elapsed() < std::time::Duration::from_millis(500));
}
