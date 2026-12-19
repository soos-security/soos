//! Eye-state backend of the double-blink presence intent (GitHub #680, ADR 2026-12-19
//! "Eye-State Model for the Double-Blink Intent Signal" item (6)).
//!
//! With `[presence] presence_intent = "double_blink"`, the presence worker reads the eye state of
//! every burst frame through an [`EyeStateEstimator`]. The backend is the MediaPipe Face
//! Landmarker of `soos-inference-ort` (`OrtEyeStateEstimator`), an **opt-in** model: it is
//! built only when the gesture is configured **and** the deployed models manifest attests
//! `mediapipe_face_landmarker_v2` (the compiled pin is checked again by `from_registry`).
//! Otherwise no backend is passed and every presence scan keeps ending
//! `Aborted(ModelUnavailable)` before the camera wakes: a missing or unloadable model refuses
//! the gesture, it never falls back to "no intent required". The PAM path never uses it.
//!
//! Nothing here logs a frame, a crop or an eye value; the selection's `Debug` names the variant
//! only.

#![forbid(unsafe_code)]

use std::sync::Arc;

use soos_inference_ort::{
    EyeStateEstimator, InferenceError, ModelRegistry, OrtEyeStateEstimator,
    FACE_LANDMARKER_MODEL_ID,
};
use soos_intent::IntentGesture;
use tracing::warn;

use crate::config::PipelineConfig;
use crate::pipeline::registry_config_for;

/// Start-up warning when the gesture is configured but the model is not attested.
pub const MODEL_MISSING_WARNING: &str = "[presence] presence_intent = \"double_blink\" but the \
     deployed models manifest does not attest the eye-state model mediapipe_face_landmarker_v2 \
     (double blink: model missing): presence auto-unlock never unlocks until it is installed \
     (./scripts/setup.sh --eye-model on, or by hand scripts/download_models.sh --with-optional, \
     then append its opt-in table to the deployed manifest.toml and restart soos-daemon; \
     Docs/DAEMON.md section 6.5); the password and face unlock without presence are unchanged";

/// Start-up warning when the attested model could not be loaded.
pub const MODEL_LOAD_FAILED_WARNING: &str = "[presence] presence_intent = \"double_blink\" but \
     the attested eye-state model mediapipe_face_landmarker_v2 could not be loaded \
     (double blink: model load failed): presence auto-unlock never unlocks until it loads; the \
     password and face unlock without presence are unchanged";

/// Start-up notice when the backend is ready.
pub const MODEL_READY_NOTICE: &str = "Double-blink presence intent on: eye-state model \
     mediapipe_face_landmarker_v2 loaded; presence unlock waits for a double blink";

/// What the daemon passes to the presence worker for the intent gesture.
#[derive(Clone)]
pub enum EyeStateBackend {
    /// No gesture configured: nothing is loaded.
    NotRequested,
    /// The backend that reads the burst frames.
    Ready(Arc<dyn EyeStateEstimator>),
    /// The gesture is configured but the deployed manifest does not attest the model.
    ModelMissing,
    /// The model is attested but its attestation, conversion or session failed.
    LoadFailed,
}

impl std::fmt::Debug for EyeStateBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotRequested => "NotRequested",
            Self::Ready(_) => "Ready",
            Self::ModelMissing => "ModelMissing",
            Self::LoadFailed => "LoadFailed",
        })
    }
}

/// One start-up line describing the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupNotice {
    /// Informational.
    Info(&'static str),
    /// Warning: the gesture is configured but presence never unlocks.
    Warn(&'static str),
}

impl EyeStateBackend {
    /// The backend for `PresenceWorker::with_intent`, `None` unless [`Self::Ready`].
    #[must_use]
    pub fn estimator(&self) -> Option<Arc<dyn EyeStateEstimator>> {
        match self {
            Self::Ready(backend) => Some(Arc::clone(backend)),
            Self::NotRequested | Self::ModelMissing | Self::LoadFailed => None,
        }
    }

    /// Fixed status words, for example `double blink: model missing`.
    #[must_use]
    pub fn status(&self) -> &'static str {
        match self {
            Self::NotRequested => "off",
            Self::Ready(_) => "double blink: ready",
            Self::ModelMissing => "double blink: model missing",
            Self::LoadFailed => "double blink: model load failed",
        }
    }

    /// The start-up line to log once, `None` without the gesture.
    #[must_use]
    pub fn startup_notice(&self) -> Option<StartupNotice> {
        match self {
            Self::NotRequested => None,
            Self::Ready(_) => Some(StartupNotice::Info(MODEL_READY_NOTICE)),
            Self::ModelMissing => Some(StartupNotice::Warn(MODEL_MISSING_WARNING)),
            Self::LoadFailed => Some(StartupNotice::Warn(MODEL_LOAD_FAILED_WARNING)),
        }
    }
}

/// The selection rule: `load` runs only when `gesture` is set and the manifest `attested` the
/// model; its error is logged (the error text never carries a frame or an eye value) and refuses
/// the gesture.
pub fn select_eye_state_backend<F>(
    gesture: Option<IntentGesture>,
    attested: bool,
    load: F,
) -> EyeStateBackend
where
    F: FnOnce() -> Result<Arc<dyn EyeStateEstimator>, InferenceError>,
{
    if gesture.is_none() {
        return EyeStateBackend::NotRequested;
    }
    if !attested {
        return EyeStateBackend::ModelMissing;
    }
    match load() {
        Ok(backend) => EyeStateBackend::Ready(backend),
        Err(err) => {
            warn!(error = %err, "Eye-state model not loaded; the double-blink gesture is refused");
            EyeStateBackend::LoadFailed
        }
    }
}

/// Builds the eye-state backend for `gesture` from the models directory of `config`.
///
/// Without a gesture nothing is read. Otherwise the deployed manifest is read and checked
/// against the compiled pins and, running as root, the root-owned store rule, exactly like the
/// pipeline's registry; then [`OrtEyeStateEstimator::from_registry`] reads and hashes the
/// bundle once, converts it in memory and checks the converted graphs against their pins.
/// Blocking (file read and session build): call it off the async runtime threads. Never panics;
/// any failure is [`EyeStateBackend::LoadFailed`].
#[must_use]
pub fn load_eye_state_backend(
    config: &PipelineConfig,
    gesture: Option<IntentGesture>,
) -> EyeStateBackend {
    if gesture.is_none() {
        return EyeStateBackend::NotRequested;
    }
    let registry = match open_registry(config) {
        Ok(registry) => registry,
        Err(err) => {
            warn!(error = %err, "Models manifest refused while loading the eye-state model");
            return EyeStateBackend::LoadFailed;
        }
    };
    let attested = registry
        .manifest()
        .get_model(FACE_LANDMARKER_MODEL_ID)
        .is_some();
    select_eye_state_backend(gesture, attested, || {
        OrtEyeStateEstimator::from_registry(&registry)
            .map(|backend| Arc::new(backend) as Arc<dyn EyeStateEstimator>)
    })
}

/// The deployed manifest with the production checks of `initialize_pipeline` (compiled pins,
/// root-owned store when running as root).
fn open_registry(config: &PipelineConfig) -> Result<ModelRegistry, InferenceError> {
    let registry = ModelRegistry::new(registry_config_for(config))?;
    registry.verify_pinned()?;
    registry.verify_store_owner_for_euid(nix::unistd::geteuid().as_raw())?;
    Ok(registry)
}
