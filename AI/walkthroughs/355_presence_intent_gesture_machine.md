# Walkthrough 355 — Presence intent gesture: the pure `soos-intent` state machine

- **Date**: 2026-12-12
- **Issue**: GitHub #680 (batch 9 #486; mitigates #516 `[DPRS-02]` and part of #512 `[DIPC-04]`) — **Branch**: `feat/vision-deliberate-intent`
- **Owner decisions**: no section for #680 in the decisions of 2026-12-10; decided under the owner's standing
  instruction (safest option, smallest change), consistent with the batch 9 ruling of 2026-12-02 ("Face recognised —
  blink to confirm")
- **ADR**: 2026-12-12 "Deliberate Eye Gesture as the Presence Intent Signal: Pure State Machine First"
- **Matrix criteria**: DBI1–DBI16 (DBI16 pending, later slices)

## 1. Context

Presence unlock opens the session as soon as the camera sees the owner. #680 asks for an opt-in intent signal: the
session unlocks only after the face matches **and** the owner makes a deliberate eye gesture during the scan window.
The issue is an epic: a new eye-state model (none of the current models gives eyelid state), a pure gesture machine,
an inference backend, a daemon burst, a lock-screen state and field measurements. This walkthrough delivers the first
coherent slice, the pure machine, which every later slice depends on and which carries the security rules (one
natural blink never confirms, fail closed, bounded).

## 2. Change

- `crates/intent` (new package `soos-intent`, `std` only, `#![forbid(unsafe_code)]`):
  - `lib.rs`: the bounds (`INTENT_WINDOW_MS` 3 000, `MAX_BURST_FRAMES` 192, `MAX_FRAME_GAP_MS` 100, eye thresholds
    0.3 / 0.6, double-blink onset gap 150 to < 600 ms, long closure 800 ms to 2 s), `IntentGesture`, `SubjectTag`,
    `FaceCheck`, `IntentFrame` (manual `Debug` that redacts the eye scores), `RejectReason`, `IntentOutcome`.
  - `machine.rs`: `IntentMachine::observe` judges each frame in a fixed order (frame budget, time and gap, window,
    face, scores, eye state with hysteresis); `evaluate` runs a burst and turns a pending end into `Expired`.
  - `mode.rs`: `PresenceIntent::parse` for the future `presence_intent` key (`none`, `double_blink`, `long_close`;
    anything else refused), `as_str`, `gesture`.
- Workspace registration: `Cargo.toml` member, business-crate list in `tests/invariants/src/lib.rs` (18 → 19),
  workspace trees of `AGENTS.md` and `AI/ARCHITECTURE.md`, the project facts, `Docs/README.md`.
- `tests/invariants/src/intent_crate_contract.rs` (new): DBI14 crate rules (no dependency, no I/O, clock, logging or
  model code; only `soos-daemon` may depend on it) and DBI15 docs and ADR.
- `Docs/INTENT_CRATE.md` (new): gestures, the judging order, bounds, secrecy, accessibility and the delivery status of
  the five slices.

## 3. Design notes

- **Why a gap rule**: with two natural blinks 900 ms apart and the open frames between them lost, a long closure
  would be read from two closed frames. A gap above 100 ms therefore rejects the burst (test
  `test_dbi8_gap_cannot_fake_a_long_close`).
- **Why a prior open state**: a person waking up with eyes closed at the start of the burst would otherwise confirm a
  long closure by opening them.
- **Why confirm on the reopening**: the face is then matched (and PAD passed) before, during and after the gesture.
- **Jitter**: model jitter inside one blink (closed, one open frame, closed) is merged when the second onset is less
  than 150 ms after the first; the hysteresis band (0.3 to 0.6) absorbs half-open readings.
- **Property tests**: the generator downgrades every closed request that would break the rule (an onset less than
  600 ms after the previous one, a closure reaching 800 ms) and starts in the open state, so it counts at least the
  closures the machine counts. A mutation check (accepting onsets up to 700 ms, or long closures from 700 ms) made
  both properties fail.

## 4. Crate split cost

The crate is a leaf with no consumer and no dependency (only the `proptest` dev-dependency, already in the lock
file), so the `cargo build --timings` critical path of the workspace is unchanged; its own build is a few seconds.

## 5. What remains (DBI16)

1. Eye-state model: licence and provenance check (#554), ONNX conversion, `models/manifest.toml` pin, backend behind a
   trait in `soos-inference-ort` plus a mock backend, RGB and IR check; ADR amendment with size and latency budget.
2. Daemon presence worker: `presence_intent` key in `daemon.toml` (through `PresenceIntent::parse`), bounded burst
   after a match, PAD and match on every frame, unlock only on `Confirmed`, regression test for `none`.
3. Lock-screen `ScanState` value and wording ("Face recognised — blink twice to unlock"), `Docs/IPC_PROTOCOL.md`.
4. Measured false-confirm rate on natural viewing and success rate on deliberate gestures, RGB and IR.

## 6. Verification

- `cargo test --locked -p soos-intent --all-features`: 32 tests (28 unit, 4 property) pass.
- `cargo test --locked -p soos-invariants --all-features`.
- `cargo fmt --all -- --check`; `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`.
