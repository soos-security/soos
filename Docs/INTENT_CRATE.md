# `soos-intent` Crate — Presence Intent Gesture

## 1. Purpose

`soos-intent` (`crates/intent`) holds the pure state machine of the opt-in presence intent signal (GitHub #680,
ADR 2026-12-12 "Deliberate Eye Gesture as the Presence Intent Signal: Pure State Machine First", matrix DBI1 to
DBI15).

Today presence unlock opens the session as soon as the camera sees the owner (#516 `[DPRS-02]`, accepted residual):
nothing says that the person in front of the PC wants it unlocked. The intent signal adds a deliberate eye gesture,
made in front of the camera during a short burst of frames, that people do not make by accident. One natural blink
(people blink 15 to 20 times a minute) never confirms.

The gesture is **not an anti-spoofing measure**. A video replay of the owner blinking defeats it; presentation
attack detection (PAD) stays mandatory on every frame of the burst, and the docs must never present the gesture as
liveness. It does make a static photo fail, because a photo cannot blink.

It is a leaf business crate: `#![forbid(unsafe_code)]`, `std` only (no dependency), no I/O, no clock (the caller
passes monotonic milliseconds), no logging and no model. Only `soos-daemon` may depend on it: its presence worker
runs the burst (`crates/daemon/src/intent_burst.rs`; `intent_crate_contract` invariants, DBI14).

## 2. Delivery status

| Slice | Content | Status |
|---|---|---|
| 1 | This crate: the gesture machine, the `presence_intent` value parser, the bounds, the tests | Delivered (walkthrough 355) |
| 2a | `soos-inference-ort` eye-state seam: `EyeStateEstimator` trait on the 112x112 aligned face crop, redacted `EyeOpenness`, `MockEyeStateEstimator` | Delivered (walkthrough 402) |
| 2b | Eye-state model: licence and provenance check, ONNX conversion, pin with SHA-256 and size, `Ort` backend, RGB and IR check | Model and backend delivered (walkthrough 450): MediaPipe Face Landmarker v2 (Apache-2.0, Google-captured training data), attested in `models/optional_models.toml`, converted in memory by `soos-tflite-onnx`, `OrtEyeStateEstimator`. Daemon wiring delivered (walkthrough 453): `soos-daemon` builds the backend when the gesture is configured and the deployed manifest attests the bundle, otherwise every presence scan fails closed. The closed/open thresholds on recorded real frames, the tight-crop comparison and the RGB and IR check are **Pending** (owner hardware check, ADR 2026-12-19 "Double-Blink Eye-State Backend Wired Into `soos-daemon`") |
| 3 | Daemon presence worker: `[presence] presence_intent = "none" \| "double_blink"` (unknown values and `long_close` refused), bounded burst after the consensus `Allow`, PAD and the same owner on every frame, unlock only on `Confirmed`, regression test for `none` | Delivered (walkthrough 402) |
| 4 | Lock-screen feedback: `LockWidgetState::AwaitingIntent` ("Blink twice to unlock"), `Docs/IPC_PROTOCOL.md`, `soos-lockstatus`, `soos-lock-widget` | Delivered (walkthrough 402); the GNOME Shell extension does not show the prompt yet (it drops the line, pending a separate change) |
| 5 | Measured false-confirm rate on natural viewing and success rate on deliberate gestures, RGB and IR | **Pending** (needs the model and hardware) |

Owner decisions of 2026-12-12 on #680: the gesture is a **double blink** (`long_close` stays in this
crate's parser and machine but the daemon refuses it), the default is `presence_intent = "none"`
(opt-in), and a 1 to 4 MB eye-state model is acceptable (the chosen bundle is 3.76 MB). Until the
wiring of slice 2b lands, the daemon has no eye-state backend: with `"double_blink"` presence never unlocks (fail closed) and the daemon warns at
start-up (`Docs/DAEMON.md` §6.5).

## 3. Gestures

| `presence_intent` | Gesture | Rule |
|---|---|---|
| `none` (default) | none | presence unlock unchanged |
| `double_blink` | two closures of both eyes | the onsets of the two closures are at least `DOUBLE_BLINK_MIN_GAP_MS` (150 ms) and less than `DOUBLE_BLINK_MAX_GAP_MS` (600 ms) apart; confirmed when the eyes reopen after the second closure |
| `long_close` | one long closure of both eyes | first to last closed frame spans `LONG_CLOSE_MIN_MS` (800 ms) to `LONG_CLOSE_MAX_MS` (2 s); confirmed when the eyes reopen |

`PresenceIntent::parse` accepts exactly `"none"`, `"double_blink"` and `"long_close"` (case-sensitive, no spaces) and
refuses anything else with `UnknownPresenceIntent` (cf. #522 `[DRUN-05]`). A wink (one eye) is never a closure: it is
harder for some people and is not offered.

## 4. The machine

`IntentMachine::new(gesture)`, then `observe(&IntentFrame) -> IntentOutcome` per frame; `evaluate(gesture, frames)`
runs a whole burst and turns a burst that ends while still pending into `Expired`. An `IntentFrame` is
`{ t_ms, face: FaceCheck, left_eye_open, right_eye_open }`, where `FaceCheck` is `Matched(SubjectTag)`, `NotMatched`
or `PadFailed`, and each eye score is an openness from `0.0` (closed) to `1.0` (open).

Each frame is judged in this order; the first failed rule ends the burst and a terminal outcome never changes:

1. frame budget: frame `MAX_BURST_FRAMES + 1` (193) is `Expired`;
2. time: a timestamp that does not increase is `Rejected(NonMonotonicTime)`; a gap above `MAX_FRAME_GAP_MS`
   (100 ms) is `Rejected(FrameGap)` (a longer gap could hide the reopening between two natural blinks and fake a
   long closure);
3. window: a frame more than `INTENT_WINDOW_MS` (3 000 ms) after the first frame is `Expired`;
4. face: `NotMatched` is `Rejected(FaceNotMatched)`, `PadFailed` is `Rejected(PadFailed)`, a subject other than the
   first frame's is `Rejected(SubjectChanged)` (no face swap mid-gesture);
5. eye scores: a score that is not finite or outside `0.0..=1.0` is `Rejected(InvalidEyeScore)` (model error);
6. eye state: both eyes below `EYE_CLOSED_BELOW` (0.3) is closed, both above `EYE_OPEN_ABOVE` (0.6) is open,
   anything else keeps the previous state (hysteresis against model jitter).

A closure counts only when it starts from an observed open state, so eyes already closed when the burst starts (a
person waking up) never count. For the double blink, a second onset less than 150 ms after the first is jitter of the
same blink and is merged into it; an onset 600 ms or more after the first starts a new candidate pair.

Only `Confirmed` may let the caller unlock. Any model, camera or rule failure is `Rejected` or `Expired`, never a
fallback to "no intent required" (fail closed).

## 5. Bounds and secrecy

- Every bound is a constant: `INTENT_WINDOW_MS` 3 000, `MAX_BURST_FRAMES` 192 (3 s at 60 frames per second),
  `MAX_FRAME_GAP_MS` 100. The machine holds a fixed set of integers and enums: it never allocates, never panics and
  does no I/O.
- No eye score is stored by the machine, and `IntentFrame`'s `Debug` prints `<redacted>` instead of the scores. The
  caller logs only the final `IntentOutcome` (no frame, eye crop or eye-state score, GitHub #680).

## 6. Accessibility

The gesture is opt-in and is not usable by everyone: people with ptosis, facial paralysis, blepharospasm or some
eyewear (thick or reflective lenses, especially under IR light) may not produce a closure the eye-state model can
read. For them the default `presence_intent = "none"` stays available, and so do the password and face unlock
without presence.

## 7. Tests

`crates/intent/tests/machine_tests.rs` (DBI1 to DBI13): configuration values, one natural blink never confirms, the
double blink and long closure confirm, the onset and duration bounds, identity change and PAD failure, window and
frame budget, invalid input, closures without a prior open state and winks, sticky outcomes, `Debug` redaction,
hysteresis, and the property tests (at most one closure onset per 600 ms never confirms a double blink; closures
shorter than 800 ms never confirm a long closure; any frame sequence ends in a non-pending outcome). Crate rules:
`soos-invariants::intent_crate_contract` (DBI14, DBI15).
