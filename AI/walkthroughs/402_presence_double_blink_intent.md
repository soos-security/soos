# Walkthrough 402 — Presence intent gesture: the double blink wired into presence unlock

- **Date**: 2026-12-12
- **Issue**: GitHub #680 (batch 9 #486; mitigates #516 `[DPRS-02]`) — **Branch**: `feat/presence-double-blink`
- **Owner decisions** (2026-12-12, posted on #680): the gesture is a **double blink**; the default is
  `presence_intent = "none"` (opt-in); a new 1 to 4 MB eye-state model is acceptable
- **ADR**: amendment 2026-12-12 "Double Blink Wired Behind an Eye-State Trait" (amends "Deliberate Eye Gesture as the
  Presence Intent Signal: Pure State Machine First")
- **Spec**: `AI/architect_spec_presence_double_blink.md`
- **Matrix criteria**: DBI16 (updated, pending), DBI17–DBI23
- **Number**: 401 was taken by a parallel branch (`401_setup_phase_model.md`), so this walkthrough is 402.

## 1. Context

Walkthrough 355 delivered the pure `soos-intent` machine. This change delivers slices 2a, 3 and 4 of #680: the
eye-state seam in `soos-inference-ort`, the bounded burst in the daemon presence worker and the lock-screen prompt.
Slice 2b (the eye-state model itself) is **not** delivered: no candidate with a verified licence, a pinned source
revision, a SHA-256 and a size exists, and the task rules forbid inventing them. The gesture therefore fails closed
until the model lands.

## 2. Change

- `soos-inference-ort`: `eye_state.rs` with `EyeStateEstimator` (input: the 112x112 RGB24 aligned face crop,
  `check_eye_state_input`), `EyeOpenness` (redacted `Debug`), `InferenceError::EyeStateFailed`;
  `MockEyeStateEstimator` (constant, wall-time timeline, failure injection, call counter).
- `soos-protocol`: `LockWidgetState::AwaitingIntent = 3`; `soos-lockstatus` renders "Blink twice to unlock" with the
  scanning glyphs (`awaiting_intent` in JSON and the cache); `soos-lock-widget` draws it like a running scan (new
  glyphs B, k, l, u; the label half-width follows the widest label). The GNOME Shell extension is left unchanged (its change-set
  invariant LKG7 keeps an extension change apart from daemon, protocol and lockstatus changes): it drops an
  `awaiting_intent` line as malformed and keeps its last view, so it never shows a success; showing the prompt
  there is a follow-up.
- `soos-daemon`:
  - `[presence] presence_intent = "none" | "double_blink"` (`DaemonConfig::presence_intent`); `long_close` and any
    other value are refused, naming the key only.
  - `intent_burst.rs`: `run_intent_burst`, one burst of at most `INTENT_BURST_BUDGET_MS` = 3 090 ms after the
    consensus `Allow` and the absence arm; every fresh frame runs the vision pipeline at background priority, is
    classified against the same owner template (`Matched`, `NotMatched`, `PadFailed`) and fed to `IntentMachine`
    with the eye state of its aligned crop.
  - `presence/worker.rs`: `with_intent`, `ScanOutcome::IntentNotConfirmed`, a PAD failure in the burst is
    `SpoofVetoed`, a missing backend is `Aborted(ModelUnavailable)` before the camera wakes, the intent notice is
    logged once per lock period and outcome; the reveal floor and the post-scan hold grow by the burst budget.
  - `lock_state.rs`: `begin_intent_scan` publishes `AwaitingIntent` as the running state.
  - `main.rs`: passes no backend and warns at start-up when the gesture is configured.
- `models/manifest.toml`: a pending comment only, never a placeholder entry.
- Docs: `Docs/DAEMON.md` (key and §6.5), `Docs/IPC_PROTOCOL.md` §14, `Docs/LOCKSCREEN_WIDGET.md`,
  `Docs/INTENT_CRATE.md` (delivery status), `Docs/INFERENCE_ORT_CRATE.md`, `AI/MOCK_STRATEGY.md`,
  `AI/ARCHITECTURE.md` §7 (latency impact).

## 3. Security reasoning

- **Fail closed everywhere**: no backend, a model error, a non-finite or out-of-range eye value, a frame without a
  capture time, an identity change, a missing face, a frame gap or the window end never unlock, and nothing falls
  back to "no intent required".
- **No oracle**: the prompt shows from the scan start, whatever the face check decides, and the reveal floor grows by
  the burst budget, so the lock screen does not reveal a match, a PAD pass or an early veto (#380).
- **PAD on every burst frame**: a presentation attack during the gesture is a veto with the usual back-off. The
  gesture is an intent signal, not an anti-spoofing measure (a video of the owner blinking defeats it).
- **No values logged**: only the `IntentOutcome` enum; `EyeOpenness` and `IntentFrame` redact their `Debug`
  (invariant `test_dbi23_intent_burst_logs_no_values`).
- **PAM path untouched**: the burst runs only in the presence worker.

## 4. Tests

- `crates/inference-ort/tests/eye_state_tests.rs` (DBI17, DBI18).
- `crates/daemon/tests/it/presence_intent_tests.rs` (DBI19 to DBI21): config, the worker over the mock camera and the
  mock eye backend (double blink unlocks; identity change, missing face, PAD failure, single blink, timeout,
  non-finite value, model failure, no model never unlock; `"none"` unchanged), board and hold.
- Lock-screen: protocol, lockstatus, lock-widget and invariant tests (DBI22); invariants DBI23.
- Assertion changes (additions only, no weakening): the protocol unknown-byte loop starts at 4 instead of 3; the
  lock-state invariant lists `("AwaitingIntent", 3)`; the lockstatus CLI state case list gains `AwaitingIntent`.

## 5. Pending

- Slice 2b: choose the eye-state model (licence of model file and training data, pinned revision, SHA-256, size,
  provenance check of #554), add its `Ort` backend and wire it in `main.rs`.
- GNOME Shell extension: show the "Blink twice to unlock" prompt (separate change set, LKG7).
- Slice 5 (hardware): frame gap within 100 ms on real cameras, RGB and IR behaviour, false-confirm rate on natural
  viewing, success rate on deliberate double blinks, added unlock time (DBI16).
