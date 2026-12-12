# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/vision-presence-gates-batch`
- **Base (merge-base)**: `fe353bf5`
- **Reviewed-Diff-Fingerprint**: `c18674d0ce3fbf3bf020238babadc42438dc98f16400dda18e1cbfd22bbc6004`
- **Audited Files**: .agents/skills/dev-workflow/references/project-facts.md, AGENTS.md, AI/ARCHITECTURE.md, AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/architect_spec_presence_attention.md, AI/walkthroughs/353_presence_face_distance_gate.md, AI/walkthroughs/354_presence_attention_gate.md, AI/walkthroughs/355_presence_intent_gesture_machine.md, Cargo.lock, Cargo.toml, Docs/DAEMON.md, Docs/INTENT_CRATE.md, Docs/POLICY_CRATE.md, Docs/README.md, Docs/VISION_CRATE.md, crates/daemon/src/config.rs, crates/daemon/src/consensus.rs, crates/daemon/src/dispatcher.rs, crates/daemon/src/lock_state.rs, crates/daemon/src/main.rs, crates/daemon/src/presence/config.rs, crates/daemon/src/presence/worker.rs, crates/daemon/tests/consensus_face_too_close_tests.rs, crates/daemon/tests/consensus_suspend_gap_tests.rs, crates/daemon/tests/presence_attention_tests.rs, crates/daemon/tests/presence_consensus_tests.rs, crates/daemon/tests/presence_face_distance_tests.rs, crates/daemon/tests/presence_logging_tests.rs, crates/daemon/tests/presence_wake_settle_consensus_tests.rs, crates/intent/Cargo.toml, crates/intent/src/lib.rs, crates/intent/src/machine.rs, crates/intent/src/mode.rs, crates/intent/tests/machine_tests.rs, crates/policy/src/attention.rs, crates/policy/src/error.rs, crates/policy/src/lib.rs, crates/policy/tests/attention_tests.rs, crates/vision/src/distance.rs, crates/vision/src/error.rs, crates/vision/src/lib.rs, crates/vision/src/pipeline.rs, crates/vision/tests/face_distance_band_tests.rs, tests/invariants/src/intent_crate_contract.rs, tests/invariants/src/lib.rs, tests/invariants/src/presence_face_distance_contract.rs

## 1. Executive Summary

Batch of three presence features plus an integration fix-up: #685 presence face distance gate
(`[presence] min_face_ratio`, default `0.10`, `0.0` off, `0.05..=0.6`), #686 opt-in attention
gate on head pose (`[presence] attention = "head"`, off by default), and #680 first slice, the
pure leaf crate `soos-intent` (not wired into the daemon). Every new gate only removes unlocks:
`FaceTooFar` maps to an unusable capture, a held-back PAD `Allow` becomes
`Pending(Some(Passing))`, and the default-off paths reproduce the previous consensus exactly.
The PAM dispatcher always passes `MIN_FACE_RATIO_OFF` and never uses the gated loop. No CRITICAL
or MAJOR finding; two MINOR items and one SUGGESTION below.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:

- Removed or changed assertions (`^-...assert|#[test]|proptest!|should_panic`): **none**.
- New escape hatches (`#[ignore]`, `cfg(any())`, `should_panic`, tolerance/epsilon): **none**.
- Inline `mod tests` changes: **none**.
- Existing test files touched (setup only, one added line per `ConsensusContext` literal,
  `min_face_ratio: soos_vision::MIN_FACE_RATIO_OFF`, the value that reproduces the previous
  behaviour): `consensus_face_too_close_tests.rs`, `consensus_suspend_gap_tests.rs` (2 literals),
  `presence_consensus_tests.rs`, `presence_wake_settle_consensus_tests.rs`. Required by the new
  public struct field; no assertion altered.
- `tests/invariants/src/lib.rs`: `"intent"` appended to `test_business_crates_forbid_unsafe_code`
  (strengthens), two new contract modules registered.
- New test files: `presence_attention_tests.rs`, `presence_face_distance_tests.rs`,
  `presence_logging_tests.rs`, `intent/tests/machine_tests.rs`, `policy/tests/attention_tests.rs`,
  `vision/tests/face_distance_band_tests.rs`, `intent_crate_contract.rs`,
  `presence_face_distance_contract.rs`.

## 3. Deep Reasoning Audit

### Logic & Architecture
- *Gated Allow without attention*: `consensus_loop` breaks on `Allow` only when `attending`
  (consensus.rs:663); at the deadline `run_face_consensus_gated` rewrites a surviving `Allow` to
  `Pending(Some(Passing))` unless `tracker.is_attending()` (consensus.rs:347). `Attending`
  requires the same capture to be `Passing` (subject is `Some(uid)` only then), and PAD `Allow`
  requires trailing passing captures, so the two cannot be satisfied on different captures. PASS.
- *Suspend during a gated run*: `decided()` still rewrites `Allow` to `Pending(None)` when
  suspended, before the gated wrapper; the wrapper never turns a `Pending` into `Allow`. PASS.
- *Gate off*: `is_none_or` yields `true`, so `Allow => break` as before; the worker calls the
  ungated `run_face_consensus` when `attention` is `None`. PASS.
- *FaceTooFar as absence*: `scene_usable` matches only `NoFaceDetected`, so a far face never arms
  the #516 absence period. PASS.
- *Distance band*: `check_lower` rejects a NaN ratio, zero width, non-finite or negative threshold
  (`min > 0.0 && passes_min`); the upper bound (#632) logic is moved verbatim. PASS.
- *Config*: `min_face_ratio` validated in `DaemonConfig::validate` (NaN, negative, out of range
  rejected, message names the key and bounds, never the value); attention keys parsed as `i64`
  and converted with `TryFrom` and `AttentionConfig::new`, so a negative or overflowing value is
  a key-named error; `"head_and_eyes"` refused at load time; new keys added to
  `KNOWN_DAEMON_KEYS`. PASS.
- *Timing oracle (#380)*: the dwell is added to the scan budget, to the lock-state reveal floor
  (`begin_scan_with_extra_floor`) and to the worker hold, so an early veto stays hidden. PASS.
- *Default 0.10 behaviour change*: refusal-only for existing installs (presence can only unlock
  less often; PAM and password paths untouched; the worker also defaults to 0.10 when
  `with_min_face_ratio` is not called); documented in ADR 2026-12-12 "Presence Face Distance
  Gate" item (3a) and in `Docs/DAEMON.md` key table and §6 step 10. Acceptable.

### PAM Concurrency & Deadlines
- `crates/pam` not touched. The dispatcher's `ConsensusContext` passes `MIN_FACE_RATIO_OFF`
  and `process_frame` delegates with the off value, which is the previous behaviour. PASS.

### Panic Safety & Fail-Closed
- No `unwrap/expect/panic!/indexing` added in production code of daemon, policy, vision or intent.
  Counters use `saturating_*`. A pose from NaN landmarks stays NaN (clamp keeps NaN) and is
  refused as `NonFinitePose`. No path from a refusal, error or missing component to `Allow`. PASS.

### Test Integrity & Anti-Weakening
- See §2. New tests cover the fail-open shapes (Allow held back, deadline rewrite, off parity,
  value-free logging, invalid config). PASS.

### Memory, Bounds & Secrets
- `AttentionTracker` and `IntentMachine` hold constant state (no `Vec`); `evaluate` iterates over
  a caller slice. `VisionError::FaceTooFar` carries no value; the worker logs a value-free line
  once per lock period; attention logs only the refusal enum; `AttentionPose` `Debug` is redacted.
  No frame, embedding, face size or pose logged. PASS.

### Supply Chain & Automation
- `soos-intent` has no dependencies (dev: `proptest`, already in the tree), workspace licence and
  `publish = false`; `Cargo.lock` adds only the package entry. Registration complete:
  `Docs/INTENT_CRATE.md`, `Docs/README.md`, AGENTS.md and `AI/ARCHITECTURE.md` trees,
  `#![forbid(unsafe_code)]`, entry in `test_business_crates_forbid_unsafe_code`, ADR. PASS.

### English-Only Policy
- No non-English text in added lines; code, docs and messages in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/daemon/src/presence/worker.rs:999-1005` — `note_too_far` was inserted
  between the doc comment of `note_absence` ("Arms the lock period ...") and its function, so
  rustdoc attaches both paragraphs to `note_too_far` and `note_absence` loses its doc. Move the
  "Arms the lock period" block back above `fn note_absence`.
- **[MINOR]** `crates/daemon/src/consensus.rs:663` — with the attention gate on, the loop keeps
  evaluating captures after the PAD `Allow`; each extra capture is another chance for a PAD false
  positive to `SpoofVetoed` the genuine owner and escalate the face back-off of #507. Refusal-only
  (fail closed), but worth listing in the ADR residuals or measuring with PATN11.
- **[SUGGESTION]** `crates/vision/src/pose.rs:64-87` (pre-existing estimator, now used by the
  gate) — degenerate landmarks (eye distance or face height at most 1 px) yield yaw/pitch `0.0`,
  i.e. "facing". The face-size and keypoint-consistency gates make this unreachable in practice,
  and the gate only removes unlocks, but the attention gate could treat such an estimate as
  `NoPose`.

## 5. Final Verdict

**VERDICT: APPROVED**
