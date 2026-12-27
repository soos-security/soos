# Architect Spec — Colour Cameras Only

- **Date**: 2026-12-26
- **Branch**: `feat/colour-camera-only`, from `origin/main` at `58ce053b`
- **Owner decisions (2026-12-26)**: no usable colour camera means the password; infrared is blocked for
  everyone, even when it is chosen in the settings, with a clear message; the plan (developer-only build
  feature, old templates kept, scope of `sudo` and login unchanged until an attack session, absence lock off
  on infrared-only machines, tests that expect infrared opt in) approved in the conversation.
- **Matrix**: CCO1–CCO20. **ADR**: 2026-12-26 "Colour Cameras Only Until Infrared Is Proven".

## 0. Goal

Only a camera classified `SensorType::Rgb` may enrol, unlock or feed presence. In every other case face
authentication is unavailable and PAM falls back to the password (`PAM_IGNORE`). No path switches to infrared.
No threshold changes.

## 1. Why

MiniFASNetV2 and SFace are trained on colour pictures. The infrared path runs them out of distribution behind
uncalibrated gates (`crates/vision/src/ir_liveness.rs`), and no liveness figure exists for it. The resolver
prefers infrared by default, and `prefer_rgb` still falls back to it.

## 2. Policy (`soos-camera-v4l`)

- Cargo feature `infrared-lab`, never a default, never named by packaging, installers or another crate's
  features or normal dependencies (dev-dependencies may, for the tests that cover infrared). It only makes the opt-in below possible.
- `SensorPreference::RgbOnly`, the new `Default`: colour candidates only, no fallback.
- `SensorPreference::enforced(self)`: `self` in an `infrared-lab` build, `RgbOnly` in every other build. The
  resolver and the capture supervisor both apply it, so no value reaching them can select infrared in an
  installed build.
- `SensorPreference::allows_infrared(self)`: `false` only for `RgbOnly`, after `enforced`.
- `applied_sensor_preference(configured, allow_infrared)`: `RgbOnly` unless the build is a lab build **and**
  `[pipeline] allow_infrared = true`; then the configured value, `PreferIr` when absent (the former behaviour).
- `ignored_infrared_settings(configured, allow_infrared) -> Option<&'static str>`: the one warning text used by
  the daemon, `soos-enroll` and the app when `prefer_ir`, `any` or `allow_infrared = true` is written but not
  applied.

The raw reading of `sensor_preference` is unchanged: the file is never rewritten and never refused.

## 3. Selection

- `explain_camera_resolution` with `RgbOnly`: the first `Rgb` candidate, else nothing selected with
  `SelectionReason::NoColourCamera` (`no_colour_camera`) when capture nodes exist, `NoCaptureNode` otherwise.
  The resolution is then the auto sentinel, so the supervisor keeps looking and a colour camera plugged in later
  is used.
- `resolve_camera_device_matching` returns nothing for a pinned type other than `Rgb` under `RgbOnly`.
- `camera_refusal(explicit, preference, enumerator) -> Option<CameraRefusal>`: why no camera can be used
  (`NoColourCamera`, or `ExplicitNotColour` when the configured device is an enumerated node of another type).
  Its `Display` is the message shown everywhere. An explicit path is never replaced.

## 4. Capture supervisor (the choke point)

Every hardware frame of every soos program passes `open_and_stream`. Before any format is set or any stream
starts, a node whose classification is not `Rgb` is refused with `CameraError::NotColour { path, found }`
(kind `CameraErrorKind::NotColour`, re-resolution allowed) unless the enforced preference allows infrared.

Shared names: both halves of a colour and infrared module often have the same by-id name and the same card
name, with `IR` in them. The supervisor used to keep an `IR` token of a shared by-id name (ADR 2026-10-01
"Capture Supervisor Keeps the By-Id IR Token on Shared Stems"), which only selected a stricter threshold; it
would now refuse the colour half. Rule: a node with a colour format whose card name is also the one of a
greyscale-only node is the colour half; the resolver uses neither name for it. When, and only when, a name
decided the classification, the supervisor asks the resolver which names are shared and classifies again
without them. The infrared half is still refused by its formats or sizes, and by section 5 otherwise.

## 5. Vision (second barrier)

`VisionPipelineConfig::allow_monochrome` (default `false`). After detection, the quality gates and the landmark
check, and before any liveness or recognition model, a frame whose modality is `Monochrome`
(`PadInputModality::for_frame_content`) returns `VisionError::NoColour`.

- Daemon: `FrameEvaluation::no_face()`, an unusable capture: never a pass, never a veto, no back-off, no
  evidence. This changes one existing outcome on purpose: a dim, greyish picture of the owner no longer counts
  as an attack (audit 2026-12-24, F-040). A black-and-white print is refused the same way, without a veto.
- An empty grey room stays `NoFaceDetected`, so absence detection is unchanged.
- `soos-enroll enroll`: an invalid candidate; when every candidate failed and one was `NoColour`, that error is
  reported. `soos-enroll verify`: `Deny` with `NO_COLOUR`.
- `analyze_frame` (app): `FaceQualityRejection::NoColour`, no liveness result, no embedding.

## 6. Absence lock

`absence_lock = "on"` treats an unavailable camera as absence and locks. On a machine whose only camera is
refused it would lock again after every unlock. Until a camera has worked once, each due sample first asks
`camera_refusal` on a blocking thread, for 1 s at most (a late answer does not hold the watch); while it is `Some`, the watch is held and its delay restarts, with one
warning. With no camera at all it is `None` and the session locks, and once a camera has worked nothing holds the
watch again, so unplugging a webcam while the daemon runs is not a way to turn the lock off.

## 7. Templates

`BiometricTemplate::colour_camera: bool` inside the authenticated payload, written only when true, `false` when
absent. It is information for the owner, never an authorization input. `soos-enroll enroll` and the app's
`import --file -` set it. `soos-enroll list` prints one `[INFO]` line on standard error per template without it;
the daemon logs one count at start.

## 8. Invariants and bounds

- No new `unsafe`, no new dependency, no new I/O except the resolver's bounded enumeration, once at daemon start,
  once per camera choice of `soos-enroll` and the app, once per open in the case of section 4, and once per due
  absence sample until a camera has worked.
- PAM module untouched. An unavailable camera already gives `Unavailable`/`CameraUnavailable`, then `PAM_IGNORE`.
- Logs name device paths and sensor types only.

## 9. Not covered

- The liveness of the colour path has never been measured on a real camera (matrix PH5, PVA9). This change does
  not make it stronger against a phone screen, and must not be described as doing so.
- A colour-looking infrared picture with enough colour noise passes the content rule and is then judged by the
  colour liveness model.
- The picture check does not look at the content of `Rgb24` frames (contract CRR18). The daemon sends the app `Rgb24`
  when it shrinks an uncompressed stream wider than 640 pixels, so the app could then enrol from a grey picture and
  mark it as colour. The default stream (640 x 480) is not concerned, and the daemon still checks its own pictures at
  each unlock.
