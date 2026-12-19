//! ONNX Runtime eye-state backend of the presence intent gesture (GitHub #680, ADR 2026-12-19
//! "Eye-State Model for the Double-Blink Intent Signal").
//!
//! The model is Google's MediaPipe Face Landmarker v2 bundle (`face_landmarker.task`,
//! Apache-2.0), attested in the repository's opt-in models manifest. Two of its TFLite graphs are used:
//! Face Mesh V2 (`face_landmarks_detector.tflite`: a 256x256 RGB face in `[0, 1]` to 478
//! landmarks and a face-presence logit) and Blendshape V2 (`face_blendshapes.tflite`: 146 of
//! those landmarks as `(x, y)` pixels to 52 blendshape scores in `[0, 1]`). Both are converted
//! to ONNX in memory by `soos-tflite-onnx`, and the converted bytes must equal the SHA-256
//! values pinned below, so a converter change is a reviewed graph change.
//!
//! Input: the 112x112 RGB24 face crop the vision pipeline aligns on the SCRFD keypoints
//! ([`crate::eye_state::check_eye_state_input`]), resized bilinearly to 256x256. Output: per eye
//! `1 - eyeBlink` (blendshapes 9 `eyeBlinkLeft` and 10 `eyeBlinkRight`, the subject's left and
//! right eye). Fail closed: a face-presence score below [`MIN_FACE_PRESENCE`], a non-finite
//! value or a score outside `[0, 1]` is [`InferenceError::EyeStateFailed`]. No crop, landmark
//! or score is ever logged; the input tensor and every ORT output are wiped after use.

#![allow(
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::indexing_slicing,
    reason = "Bounded image resampling and fixed-size tensor indexing checked by get()"
)]

use std::sync::{Mutex, MutexGuard};

use ort::session::Session;
use zeroize::Zeroizing;

use crate::error::InferenceError;
use crate::eye_state::{check_eye_state_input, EyeOpenness, EyeStateEstimator};
use crate::manifest::ModelManifest;
use crate::outputs::ZeroizingOutputs;
use crate::registry::ModelRegistry;

/// Manifest id of the attested bundle (opt-in models manifest).
pub const FACE_LANDMARKER_MODEL_ID: &str = "mediapipe_face_landmarker_v2";
/// Bundle member holding Face Mesh V2.
pub const LANDMARKS_MEMBER: &str = "face_landmarks_detector.tflite";
/// Bundle member holding Blendshape V2.
pub const BLENDSHAPES_MEMBER: &str = "face_blendshapes.tflite";
/// SHA-256 of the ONNX conversion of [`LANDMARKS_MEMBER`] of the attested bundle.
pub const LANDMARKS_ONNX_SHA256: &str =
    "792abe1a9aeb8c54037527e8cb6b9f9bcff1a311952412c54561e5e7d57f77cf";
/// SHA-256 of the ONNX conversion of [`BLENDSHAPES_MEMBER`] of the attested bundle.
pub const BLENDSHAPES_ONNX_SHA256: &str =
    "6ef8d0196ba78ea673a0bede8fa240693bceefc6407566add64558e695adc919";
/// Edge of the square Face Mesh input.
pub const MESH_INPUT_EDGE: usize = 256;
/// Landmarks of Face Mesh V2 (468 face points and 10 iris points), `(x, y, z)` each.
pub const MESH_LANDMARKS: usize = 478;
/// Blendshape scores of Blendshape V2.
pub const BLENDSHAPE_COUNT: usize = 52;
/// Lowest accepted face-presence probability of the mesh (MediaPipe's default threshold).
pub const MIN_FACE_PRESENCE: f32 = 0.5;
/// Index of `eyeBlinkLeft` in the blendshape output.
pub const EYE_BLINK_LEFT: usize = 9;
/// Index of `eyeBlinkRight` in the blendshape output.
pub const EYE_BLINK_RIGHT: usize = 10;

/// The 146 mesh landmarks Blendshape V2 reads, in order (MediaPipe
/// `face_blendshapes_graph.cc` `kLandmarksSubsetIdxs`, v0.10.14, Apache-2.0).
pub const BLENDSHAPE_LANDMARK_SUBSET: [usize; 146] = [
    0, 1, 4, 5, 6, 7, 8, 10, 13, 14, 17, 21, 33, 37, 39, 40, 46, 52, 53, 54, 55, 58, 61, 63, 65,
    66, 67, 70, 78, 80, 81, 82, 84, 87, 88, 91, 93, 95, 103, 105, 107, 109, 127, 132, 133, 136,
    144, 145, 146, 148, 149, 150, 152, 153, 154, 155, 157, 158, 159, 160, 161, 162, 163, 168, 172,
    173, 176, 178, 181, 185, 191, 195, 197, 234, 246, 249, 251, 263, 267, 269, 270, 276, 282, 283,
    284, 285, 288, 291, 293, 295, 296, 297, 300, 308, 310, 311, 312, 314, 317, 318, 321, 323, 324,
    332, 334, 336, 338, 356, 361, 362, 365, 373, 374, 375, 377, 378, 379, 380, 381, 382, 384, 385,
    386, 387, 388, 389, 390, 397, 398, 400, 402, 405, 409, 415, 454, 466, 468, 469, 470, 471, 472,
    473, 474, 475, 476, 477,
];

const MESH_INPUT_SHAPE: [i64; 4] = [1, 256, 256, 3];
const MESH_OUTPUT_SHAPES: [&[i64]; 3] = [&[1, 1, 1, 1434], &[1, 1, 1, 1], &[1, 1]];
const BLENDSHAPES_INPUT_SHAPE: [i64; 3] = [1, 146, 2];
const BLENDSHAPES_OUTPUT_SHAPE: [i64; 1] = [52];

fn failed(detail: &str) -> InferenceError {
    InferenceError::EyeStateFailed(detail.to_string())
}

fn corrupted(detail: String) -> InferenceError {
    InferenceError::ModelCorrupted {
        id: FACE_LANDMARKER_MODEL_ID.to_string(),
        message: detail,
    }
}

/// The two ONNX graphs converted from an attested bundle.
pub struct ConvertedFaceLandmarker {
    /// Face Mesh V2 as ONNX (input `input_0` `[1, 256, 256, 3]`).
    pub landmarks_onnx: Vec<u8>,
    /// Blendshape V2 as ONNX (input `input_0` `[1, 146, 2]`).
    pub blendshapes_onnx: Vec<u8>,
}

/// Extracts and converts both graphs of a `face_landmarker.task` bundle, then checks that each
/// conversion has its pinned SHA-256 ([`LANDMARKS_ONNX_SHA256`], [`BLENDSHAPES_ONNX_SHA256`]).
///
/// # Errors
/// [`InferenceError::ModelCorrupted`] for a malformed bundle, an unsupported graph or a
/// conversion whose digest differs from the pin.
pub fn convert_face_landmarker(bundle: &[u8]) -> Result<ConvertedFaceLandmarker, InferenceError> {
    let convert = |member: &str, pinned: &str| -> Result<Vec<u8>, InferenceError> {
        let tflite = soos_tflite_onnx::bundle_member(bundle, member)
            .map_err(|e| corrupted(format!("{member}: {e}")))?;
        let onnx = soos_tflite_onnx::tflite_to_onnx(tflite)
            .map_err(|e| corrupted(format!("{member}: {e}")))?;
        let digest = ModelManifest::sha256_hex(&onnx);
        if digest != pinned {
            return Err(corrupted(format!(
                "{member}: converted graph SHA-256 {digest} differs from the pinned {pinned}"
            )));
        }
        Ok(onnx)
    };
    Ok(ConvertedFaceLandmarker {
        landmarks_onnx: convert(LANDMARKS_MEMBER, LANDMARKS_ONNX_SHA256)?,
        blendshapes_onnx: convert(BLENDSHAPES_MEMBER, BLENDSHAPES_ONNX_SHA256)?,
    })
}

/// Input and output tensor dimensions of a session.
type SessionDims = (Vec<Vec<i64>>, Vec<Vec<i64>>);

fn session_dims(session: &Session) -> Result<SessionDims, InferenceError> {
    let dims = |dtype: &ort::value::ValueType| {
        dtype
            .tensor_shape()
            .map(|shape| shape.to_vec())
            .ok_or_else(|| corrupted("a graph value is not a dense tensor".to_string()))
    };
    let inputs = session
        .inputs()
        .iter()
        .map(|i| dims(i.dtype()))
        .collect::<Result<Vec<_>, _>>()?;
    let outputs = session
        .outputs()
        .iter()
        .map(|o| dims(o.dtype()))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((inputs, outputs))
}

fn check_dims(
    what: &str,
    session: &Session,
    input: &[i64],
    outputs: &[&[i64]],
) -> Result<(), InferenceError> {
    let (actual_in, actual_out) = session_dims(session)?;
    let in_ok = actual_in.len() == 1 && actual_in.first().is_some_and(|d| d.as_slice() == input);
    let out_ok = actual_out.len() == outputs.len()
        && actual_out
            .iter()
            .zip(outputs)
            .all(|(a, e)| a.as_slice() == *e);
    if in_ok && out_ok {
        Ok(())
    } else {
        Err(InferenceError::ModelShapeMismatch {
            id: FACE_LANDMARKER_MODEL_ID.to_string(),
            detail: format!("{what}: inputs {actual_in:?}, outputs {actual_out:?}"),
        })
    }
}

/// MediaPipe Face Landmarker eye-state backend.
pub struct OrtEyeStateEstimator {
    mesh: Mutex<Session>,
    blendshapes: Mutex<Session>,
}

impl OrtEyeStateEstimator {
    /// Loads the backend from the attested bundle of `registry`: the manifest hash must equal the
    /// compiled pin ([`crate::pinned::pinned_model_hashes`]) whether or not the caller ran
    /// [`ModelRegistry::verify_pinned`], the bytes are the hashed file, both graphs are converted and checked
    /// against their pinned digests, the mesh session is checked against the manifest entry and
    /// both sessions against the fixed I/O shapes.
    ///
    /// # Errors
    /// Any attestation, conversion, session or shape error; nothing is loaded on error.
    pub fn from_registry(registry: &ModelRegistry) -> Result<Self, InferenceError> {
        let meta = registry
            .manifest()
            .get_model(FACE_LANDMARKER_MODEL_ID)
            .ok_or_else(|| InferenceError::ModelNotFound {
                id: FACE_LANDMARKER_MODEL_ID.to_string(),
                path: registry.config().models_dir.clone(),
            })?
            .clone();
        let pins = crate::pinned::pinned_model_hashes()?;
        let pinned = pins
            .get(FACE_LANDMARKER_MODEL_ID)
            .is_some_and(|pin| pin.eq_ignore_ascii_case(&meta.sha256));
        if !pinned {
            return Err(InferenceError::ModelCorrupted {
                id: FACE_LANDMARKER_MODEL_ID.to_string(),
                message: "the manifest hash differs from the compiled pin".to_string(),
            });
        }
        let bundle = Zeroizing::new(registry.take_verified_model_bytes(FACE_LANDMARKER_MODEL_ID)?);
        let converted = convert_face_landmarker(&bundle)?;
        drop(bundle);
        let mesh = registry.build_session(FACE_LANDMARKER_MODEL_ID, &converted.landmarks_onnx)?;
        let (inputs, outputs) = session_dims(&mesh)?;
        meta.validate_session_shapes(&inputs, &outputs)?;
        let blendshapes =
            registry.build_session(FACE_LANDMARKER_MODEL_ID, &converted.blendshapes_onnx)?;
        Self::from_sessions(mesh, blendshapes)
    }

    /// Wraps two sessions after checking their I/O shapes: mesh `[1, 256, 256, 3]` to
    /// `[1, 1, 1, 1434]`, `[1, 1, 1, 1]`, `[1, 1]`; blendshapes `[1, 146, 2]` to `[52]`.
    ///
    /// # Errors
    /// [`InferenceError::ModelShapeMismatch`] for any other shape.
    pub fn from_sessions(mesh: Session, blendshapes: Session) -> Result<Self, InferenceError> {
        check_dims("face mesh", &mesh, &MESH_INPUT_SHAPE, &MESH_OUTPUT_SHAPES)?;
        check_dims(
            "blendshapes",
            &blendshapes,
            &BLENDSHAPES_INPUT_SHAPE,
            &[&BLENDSHAPES_OUTPUT_SHAPE],
        )?;
        Ok(Self {
            mesh: Mutex::new(mesh),
            blendshapes: Mutex::new(blendshapes),
        })
    }

    fn lock(session: &Mutex<Session>) -> Result<MutexGuard<'_, Session>, InferenceError> {
        session
            .lock()
            .map_err(|_| failed("eye-state session mutex poisoned"))
    }

    /// Resizes the 112x112 crop to the 256x256 mesh input, RGB in `[0, 1]`, half-pixel centres.
    fn mesh_input(rgb: &[u8], edge: usize) -> Zeroizing<Vec<f32>> {
        let out_edge = MESH_INPUT_EDGE;
        let mut data = Zeroizing::new(vec![0.0f32; out_edge * out_edge * 3]);
        let scale = edge as f32 / out_edge as f32;
        let max = (edge - 1) as f32;
        for y in 0..out_edge {
            let fy = ((y as f32 + 0.5) * scale - 0.5).clamp(0.0, max);
            let y0 = (fy.floor() as usize).min(edge - 1);
            let y1 = (y0 + 1).min(edge - 1);
            let dy = fy - y0 as f32;
            for x in 0..out_edge {
                let fx = ((x as f32 + 0.5) * scale - 0.5).clamp(0.0, max);
                let x0 = (fx.floor() as usize).min(edge - 1);
                let x1 = (x0 + 1).min(edge - 1);
                let dx = fx - x0 as f32;
                for c in 0..3 {
                    let px = |yy: usize, xx: usize| {
                        rgb.get((yy * edge + xx) * 3 + c)
                            .map_or(0.0, |v| f32::from(*v))
                    };
                    let value = px(y0, x0) * (1.0 - dx) * (1.0 - dy)
                        + px(y0, x1) * dx * (1.0 - dy)
                        + px(y1, x0) * (1.0 - dx) * dy
                        + px(y1, x1) * dx * dy;
                    if let Some(slot) = data.get_mut((y * out_edge + x) * 3 + c) {
                        *slot = value / 255.0;
                    }
                }
            }
        }
        data
    }

    /// Runs the mesh and returns the 146 `(x, y)` landmarks Blendshape V2 reads, after the
    /// face-presence check.
    fn blendshape_points(&self, input: &[f32]) -> Result<Zeroizing<Vec<f32>>, InferenceError> {
        let tensor =
            ort::value::TensorRef::from_array_view((MESH_INPUT_SHAPE.map(|d| d as usize), input))
                .map_err(|e| InferenceError::Ort(e.to_string()))?;
        let mut session = Self::lock(&self.mesh)?;
        let outputs = ZeroizingOutputs::new(
            session
                .run(ort::inputs![tensor])
                .map_err(|e| InferenceError::Ort(e.to_string()))?,
        );
        let mut values = outputs.values();
        let landmark_value = values
            .next()
            .ok_or_else(|| failed("face mesh returned no landmark tensor"))?;
        let landmarks = landmark_value
            .try_extract_tensor::<f32>()
            .map_err(|e| InferenceError::Ort(e.to_string()))?
            .1;
        let presence_value = values
            .next()
            .ok_or_else(|| failed("face mesh returned no presence tensor"))?;
        let presence_logit = presence_value
            .try_extract_tensor::<f32>()
            .map_err(|e| InferenceError::Ort(e.to_string()))?
            .1
            .first()
            .copied()
            .ok_or_else(|| failed("empty presence tensor"))?;
        if !presence_logit.is_finite() {
            return Err(failed("face presence is not finite"));
        }
        let presence = 1.0 / (1.0 + (-presence_logit).exp());
        if presence < MIN_FACE_PRESENCE {
            return Err(failed("no face in the eye-state crop"));
        }
        if landmarks.len() != MESH_LANDMARKS * 3 {
            return Err(failed("face mesh landmark tensor has the wrong length"));
        }
        let mut points = Zeroizing::new(Vec::with_capacity(BLENDSHAPE_LANDMARK_SUBSET.len() * 2));
        for &index in &BLENDSHAPE_LANDMARK_SUBSET {
            for axis in 0..2 {
                let v = *landmarks
                    .get(index * 3 + axis)
                    .ok_or_else(|| failed("landmark index out of range"))?;
                if !v.is_finite() {
                    return Err(failed("a landmark is not finite"));
                }
                points.push(v);
            }
        }
        Ok(points)
    }

    fn blinks(&self, points: &[f32]) -> Result<(f32, f32), InferenceError> {
        let tensor = ort::value::TensorRef::from_array_view((
            BLENDSHAPES_INPUT_SHAPE.map(|d| d as usize),
            points,
        ))
        .map_err(|e| InferenceError::Ort(e.to_string()))?;
        let mut session = Self::lock(&self.blendshapes)?;
        let outputs = ZeroizingOutputs::new(
            session
                .run(ort::inputs![tensor])
                .map_err(|e| InferenceError::Ort(e.to_string()))?,
        );
        let score_value = outputs
            .values()
            .next()
            .ok_or_else(|| failed("blendshapes returned no tensor"))?;
        let scores = score_value
            .try_extract_tensor::<f32>()
            .map_err(|e| InferenceError::Ort(e.to_string()))?
            .1;
        if scores.len() != BLENDSHAPE_COUNT {
            return Err(failed("blendshape tensor has the wrong length"));
        }
        let left = scores.get(EYE_BLINK_LEFT).copied().unwrap_or(f32::NAN);
        let right = scores.get(EYE_BLINK_RIGHT).copied().unwrap_or(f32::NAN);
        Ok((left, right))
    }
}

impl EyeStateEstimator for OrtEyeStateEstimator {
    fn eye_openness(
        &self,
        aligned_face_rgb: &[u8],
        width: u32,
        height: u32,
    ) -> Result<EyeOpenness, InferenceError> {
        check_eye_state_input(aligned_face_rgb.len(), width, height)?;
        let input = Self::mesh_input(aligned_face_rgb, width as usize);
        let points = self.blendshape_points(&input)?;
        drop(input);
        let (blink_left, blink_right) = self.blinks(&points)?;
        let openness = EyeOpenness {
            left: 1.0 - blink_left,
            right: 1.0 - blink_right,
        };
        let valid = |v: f32| v.is_finite() && (0.0..=1.0).contains(&v);
        if !valid(openness.left) || !valid(openness.right) {
            return Err(failed("eye openness outside [0, 1]"));
        }
        Ok(openness)
    }
}
