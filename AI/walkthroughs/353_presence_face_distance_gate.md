# Walkthrough 353 — Presence unlock only when the face is close to the screen

- **Date**: 2026-12-12
- **Issue**: GitHub #685 (no backlog id) — **Branch**: `feat/presence-face-distance-gate`
- **Matrix criteria**: PFD1–PFD16
- **ADR**: 2026-12-12 "Presence Face Distance Gate"

## 1. Context

Presence unlock fired as soon as the owner's face was matched anywhere in the camera view. The owner
walking behind the desk, or sitting back across the room, could unlock the PC by accident. The only
size floor was the 48 px image-quality floor of #218, which is not a distance. #632 had already added
the opposite bound: a face so close to the lens that the PAD context window disappears.

## 2. Decisions

The owner decisions file of 2026-12-10 has no section for #685, so the issue's recommended design was
followed and its open questions were decided under the owner's standing instruction (safest option),
recorded in the ADR:

1. **On by default at `0.10`** (smaller face-box side / frame width): about a 64 px face on a 640 px
   wide capture, roughly 1.2 m from a common 60-degree webcam. A seated owner, even leaning back,
   passes; an owner across the room does not. The issue's example `0.18` is too strict without a
   calibration step. `0.0` is the off value; otherwise `0.05..=0.6`; anything else refuses to start.
2. **PAM lock-screen path unchanged**: the user typing is already interacting.
3. **One global value now**; the calibration helper is deferred.

## 3. Change

- `crates/vision/src/distance.rs` (new): `face_frame_ratio`, `FaceDistanceBand { min_face_ratio,
  min_pad_context_scale }` (lower bound #685, upper bound #632, one check), `MIN_FACE_RATIO_OFF`.
- `crates/vision/src/error.rs`: `VisionError::FaceTooFar`, a unit variant (no value can reach a log).
- `crates/vision/src/pipeline.rs`: `process_frame_with_min_face_ratio`; `process_frame` delegates with
  the off value; the #632 check now goes through the band (behaviour unchanged).
- `crates/daemon/src/presence/config.rs`: `PresenceFaceDistanceConfig` and its constants and
  validation; `crates/daemon/src/config.rs`: the `[presence] min_face_ratio` key.
- `crates/daemon/src/consensus.rs`: `ConsensusContext::min_face_ratio` (the PAM dispatcher always
  passes `MIN_FACE_RATIO_OFF`); `FaceTooFar` is an unusable capture, counted in
  `ConsensusRun::Decided::too_far_captures`, never logged per capture.
- `crates/daemon/src/presence/worker.rs`: `with_min_face_ratio` (default `0.10`) passed through the
  consensus context, one value-free `info` line per lock period; `crates/daemon/src/main.rs` wires the
  configured value.
- Docs: `Docs/DAEMON.md` §1.7 and §6 step 10, `Docs/VISION_CRATE.md` §2.6.2 (what the gate protects
  against and what it does not).

## 4. Security notes (auditor)

- Fail closed: invalid geometry, a zero frame width or a non-finite or negative threshold refuses the
  face; the config refuses a non-finite or out-of-range value at startup.
- A far face is never a pass, never a spoof veto (so it cannot arm the escalating back-off) and never
  an absence observation (so it cannot arm the "absence seen" signal).
- No new lock-screen state: the scan ends as `NoMatch` / `NotRecognized`, so no new oracle.
- No face size or ratio is logged; the refusal is logged at most once per lock period.
- Not an anti-spoofing control: a photo held close to the lens passes it; PAD and the consensus stay
  the defences.

## 5. Tests

TDD red: `face_distance_band_tests` failed to compile (missing `distance` module, `FaceTooFar`,
`process_frame_with_min_face_ratio`) before the implementation.

```sh
cargo test --locked -p soos-vision --all-features --test face_distance_band_tests
cargo test --locked -p soos-daemon --all-features --test presence_face_distance_tests --test presence_logging_tests
cargo test --locked -p soos-invariants --all-features pfd
```

No existing test assertion changed. Setup only: the five `ConsensusContext` literals of
`consensus_suspend_gap_tests.rs`, `consensus_face_too_close_tests.rs`, `presence_consensus_tests.rs` and
`presence_wake_settle_consensus_tests.rs` gain `min_face_ratio: soos_vision::MIN_FACE_RATIO_OFF`. `presence_logging_tests.rs` gains the new PFD12 test (its binary installs a log subscriber in every test, so the thread-local capture is reliable).

## 6. Remaining (follow-up slices of #685)

- Calibration helper (enrollment or `soos-gui`): record the owner's face ratio at the normal seat and
  suggest a threshold below it; optionally a per-user value.
- Optional application of the gate to the PAM lock-screen path.
- Sharing the burst of frames with the attention check of #686.
