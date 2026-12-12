# Architect Spec — Presence Double-Blink Intent (GitHub #680, slices 2 to 4)

## 1. Scope

Slice 1 (walkthrough 355) delivered the pure gesture machine `soos-intent`. This slice wires it
into the presence path, behind an eye-state backend trait, with the owner decisions of
2026-12-12 on #680: the gesture is a **double blink**, the default is `presence_intent = "none"`
(opt-in), and a new 1 to 4 MB eye-state model is acceptable.

Delivered now:

- `soos-inference-ort`: the `EyeStateEstimator` trait, the `EyeOpenness` value (redacted
  `Debug`), the bounded input contract and a hardware-free `MockEyeStateEstimator`;
- `soos-daemon`: `[presence] presence_intent = "none" | "double_blink"` (unknown values and the
  not-offered `"long_close"` refused, naming the key, never the value), a bounded intent burst
  after the presence PAD consensus `Allow`, the worker wiring, and the lock-screen state;
- `soos-protocol`: `LockWidgetState::AwaitingIntent = 3`; `soos-lockstatus` and `soos-lock-widget`
  render it as "Blink twice to unlock" (the GNOME Shell extension stays unchanged in this change
  set, invariant LKG7, and drops the unknown word; follow-up).

Pending (no fake data): the real eye-state ONNX model (licence, provenance, SHA-256, size,
manifest entry, `Ort` backend), the RGB and IR checks and the measured false-confirm and success
rates. Until the model lands, `presence_intent = "double_blink"` fails closed: no presence scan
unlocks, and the daemon says so at start-up.

## 2. Types

### `crates/inference-ort/src/eye_state.rs`

```rust
pub const EYE_STATE_INPUT_EDGE: u32 = 112; // the aligned face crop of the vision pipeline
pub struct EyeOpenness { pub left: f32, pub right: f32 } // Debug prints "<redacted>"
pub trait EyeStateEstimator: Send + Sync {
    fn eye_openness(&self, aligned_face_rgb: &[u8], width: u32, height: u32)
        -> Result<EyeOpenness, InferenceError>;
}
pub fn check_eye_state_input(len: usize, width: u32, height: u32) -> Result<(), InferenceError>;
```

The input is the 112x112 RGB24 crop aligned on the five SCRFD keypoints (`PipelineOutput::
aligned_crop_rgb`): the eyes sit at fixed canonical points, so a backend crops its eye patches
without new geometry, and the input is bounded (exactly 37 632 bytes). `InferenceError::
EyeStateFailed(String)` is the backend failure.

`MockEyeStateEstimator` (`mock.rs`): `new_constant(EyeOpenness)`, `new_timeline(Vec<(u64,
EyeOpenness)>)` (phases in milliseconds since the first call, the last phase holds), `set_fail_next`,
`calls()`, `restart()`. It checks the same input contract.

### `crates/daemon/src/intent_burst.rs`

```rust
pub const INTENT_BURST_BUDGET_MS: u64 = INTENT_WINDOW_MS + DEFAULT_INFERENCE_ESTIMATE_MS + FRAME_POLL_INTERVAL_MS;
pub struct IntentBurstContext<'a> { camera, vision, inference, eye_state, thresholds, clock, uid, min_face_ratio }
pub enum IntentBurstEnd { Confirmed, NotConfirmed(IntentOutcome), Preempted, Aborted(ReasonClass) }
pub async fn run_intent_burst(ctx, template, gesture) -> IntentBurstEnd;
```

Per fresh camera frame, until the machine is terminal or the budget ends: background priority
(preempted by a PAM request), `process_frame_with_min_face_ratio`, cosine match against the same
owner template, classification with the presence thresholds (`PadAggregator::classify`), then the
eye state on the aligned crop. A passing capture is `FaceCheck::Matched(SubjectTag(uid))`; a
spoof capture is `PadFailed`; any other capture (no face, several faces, no match, quality gate,
too far) is `NotMatched`. The machine needs every frame matched (no identity change, no missing
face). A frame with an unknown timestamp (0) is `Rejected(NonMonotonicTime)`. An inference or
eye-state error is `Aborted` (never a fallback to "no intent required"). A burst that ends pending
is `Expired`.

### `crates/daemon/src/config.rs`

`DaemonConfig::presence_intent: soos_intent::PresenceIntent` (default `None`), key
`[presence] presence_intent`, parsed with `PresenceIntent::parse` (exact strings), `long_close`
refused (owner decision: double blink only). The key joins `KNOWN_DAEMON_KEYS`.

### Worker (`crates/daemon/src/presence/worker.rs`)

`PresenceWorker::with_intent(gesture: Option<IntentGesture>, eye_state: Option<Arc<dyn
EyeStateEstimator>>)`. With a gesture:

- the scan begins with `LockStateBoard::begin_intent_scan` (`AwaitingIntent` while running) and
  an extra reveal floor of `INTENT_BURST_BUDGET_MS`; `post_scan_hold` grows by the same amount;
- without an eye-state backend the scan returns `Aborted(ModelUnavailable)` before the camera wake
  (fail closed);
- after the consensus `Allow` and the absence arm, the burst runs; `Confirmed` continues to the
  unchanged re-check and unlock (`MAX_ALLOW_TO_UNLOCK_MS` is measured from the end of the burst);
  `Rejected(PadFailed)` is `SpoofVetoed` (same back-off and cap as a consensus veto); every other
  non-confirmation is `ScanOutcome::IntentNotConfirmed` (counted like a non-match, read as
  `NotRecognized`); one value-free line per lock period and outcome logs the enum only.

Without a gesture (`"none"`) nothing changes: no burst, no eye-state call, `Scanning`, same floor.

## 3. Lock screen

`LockWidgetState::AwaitingIntent = 3` replaces `Scanning` for the whole running phase of an intent
scan, from its begin, whatever the consensus decides: the prompt never reveals that the face
matched or passed PAD (GitHub #380 timing rule). Old readers decode byte 3 as an error and render
`Unavailable`, drawn exactly like `Idle`: never as a success. `soos-lockstatus` maps it to
`ViewState::AwaitingIntent` / `Presented::AwaitingIntent`, text "Blink twice to unlock", the
scanning glyphs, JSON and cache word `awaiting_intent`; the lock widget draws it like `Scanning`
with the new label; the GNOME Shell extension is a follow-up change set (LKG7).

## 4. Invariants

- `"none"` = unchanged behaviour (regression test).
- Never an unlock without `IntentOutcome::Confirmed` when the gesture is on; any error fails closed.
- No frame, aligned crop, embedding or eye-openness value is logged; `EyeOpenness` and
  `IntentFrame` redact their values in `Debug`.
- The gesture is an intent signal, not anti-spoofing: PAD runs on every burst frame.
- PAM path untouched: only the presence worker runs a burst; `pam_soos.so` and the dispatcher do
  not change.
- `ort` CPU only, no OpenCV; bounded input (112x112x3), bounded burst (`MAX_BURST_FRAMES`,
  `INTENT_BURST_BUDGET_MS`).
