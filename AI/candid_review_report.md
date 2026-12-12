# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/attention-calibration`
- **Base (merge-base)**: `e660b7a5`
- **Reviewed-Diff-Fingerprint**: `9e72c249e5c86d36b93a6c45e51198c72493565982042736a51592944018bca9`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_attention_calibration.md`, `AI/walkthroughs/394_presence_attention_calibration.md`, `Cargo.lock`, `Docs/DAEMON.md`, `Docs/ENROLLMENT_CLI.md`, `Docs/POLICY_CRATE.md`, `crates/enrollment-cli/Cargo.toml`, `crates/enrollment-cli/src/args.rs`, `crates/enrollment-cli/src/attention_calibration.rs`, `crates/enrollment-cli/src/error.rs`, `crates/enrollment-cli/src/lib.rs`, `crates/enrollment-cli/src/main.rs`, `crates/enrollment-cli/src/service.rs`, `crates/enrollment-cli/tests/presence_attention_calibration_tests.rs`, `crates/policy/src/attention_calibration.rs`, `crates/policy/src/lib.rs`, `crates/policy/tests/attention_calibration_tests.rs`, `tests/invariants/src/lib.rs`, `tests/invariants/src/presence_attention_calibration_contract.rs`

## 1. Executive Summary

The diff adds `soos-enroll presence calibrate-attention` (GitHub #686): a root-only CLI step that
records 5..=60 camera frames, turns each into at most one 5-point head pose, and prints a suggested
`[presence] attention*` snippet computed by the pure `soos_policy::suggest_attention_window`. It
never writes `daemon.toml`, never touches the PAM module, the daemon or the gate itself, and adds
only a dev-dependency edge (`toml`, already a workspace dependency). The pure function is total,
bounded (5..=120 samples), rejects non-finite input, uses a robust median/MAD centre and spread,
clamps by integer search, and builds the result through `AttentionConfig::new`. The tests are new
files only and are not vacuous. No CRITICAL or MAJOR finding; two MINOR notes and one suggestion.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Test files touched: `crates/enrollment-cli/tests/presence_attention_calibration_tests.rs` (new),
  `crates/policy/tests/attention_calibration_tests.rs` (new),
  `tests/invariants/src/presence_attention_calibration_contract.rs` (new),
  `tests/invariants/src/lib.rs` (one added `mod` declaration).
- Removed or changed assertions (`^-` with assert/test/proptest): **none**.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): **none** (the only matches
  are matrix rows in `AI/VERIFICATION_MATRIX.md`, not code).
- Inline `mod tests` changes: **none**.
- Conclusion: purely additive; no existing contract weakened.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Even sample counts: `lower_median` takes index `(len - 1) / 2` after `sort_by(f32::total_cmp)`;
  for 10 samples it picks index 4, a real sample, documented as the lower median. MAD reuses the
  same routine. PASS.
- Outliers: 8 still samples plus 3 outliers at up to 50 degrees keep median and MAD at the still
  value (PACAL3 asserts the exact window). Just under half the samples can be outliers. PASS.
- Clamping: the yaw target is always at least 10, so `ceil_yaw` lands in `10..=45` (45 when above);
  `floor_pitch` / `ceil_pitch` stay in `-60..=60`. Strict `min < max` required by
  `AttentionConfig::new`: the margin is at least 10, so the unclamped window is at least 20 wide;
  when a clamp collapses it (median pitch above 60 or below -60) the explicit `inside` check refuses
  first, and any residual `AttentionConfig::new` error maps to `NotFacingTheScreen`, never to a
  default window. PASS.
- Overflow / huge values: `f32::MAX` samples give an infinite deviation, so the MAD is infinite and
  the result is `TooMuchSpread`; `ceil_yaw(inf)` returns 45 and the `inside` check refuses. No
  float-to-integer cast exists. PASS (also covered by `prop_pacal7_suggestion_is_total` over
  `any::<f32>()`).
- Pose convention: the helper maps `soos_vision::estimate_head_pose` as `yaw_deg: pose.yaw,
  pitch_deg: pose.pitch`, the exact mapping of the daemon's gate in `crates/daemon/src/consensus.rs`
  (lines 564-568). A sign mismatch would have produced a mirrored pitch window; there is none. PASS.
- Printed keys match the daemon parser (`attention = "head"`, `attention_max_yaw_deg`,
  `attention_min_pitch_deg`, `attention_max_pitch_deg`; `crates/daemon/src/config.rs`,
  `crates/presence-core/src/config.rs`). PACAL12 parses the lines with `toml` and validates them
  with `AttentionConfig::new`. PASS.
- Sample selection: exactly one face, finite score at or above `min_face_confidence`, keypoints
  present; two faces are ambiguous and dropped. PASS.

### PAM Concurrency & Deadlines

- `crates/pam` is not touched. Daemon and gate behaviour are unchanged. PASS (not applicable).

### Panic Safety & Fail-Closed

- No `unwrap`, `expect`, `panic!` or indexing in the new production code; only `values.get(..)` and
  `find(..).unwrap_or(..)`. `usize::try_from(u32)` is mapped to a typed error.
- Every refusal is a typed error with exit code 1; detector errors propagate with `?` (PACAL10
  asserts that a detector failure is an error, not a missing face). No path yields a suggestion
  from an error. PASS.

### Test Integrity & Anti-Weakening

- PACAL2/3/9/11 assert exact integer windows (yaw 9 gives 19, pitch 8 gives -2..=18, MAD 2 gives
  14), so an implementation using the mean, the wrong rounding direction, a missing MAD term or a
  truncating cast would fail.
- PACAL7 property: valid config, within bounds, and the `AttentionTracker` really attends to the
  median pose; the only tolerated error is `NotFacingTheScreen`. The totality property covers NaN,
  infinities and 0..=130 samples.
- PACAL10's root assertion is skipped when the tests run as root (the existing suites' pattern);
  the production path is additionally guarded by `check_privileges(true)` at the top of `run()`.
- No test was modified or removed. PASS.

### Memory, Bounds & Secrets

- The loop is bounded by `--frames` (clap parser and a second range check in the service, 5..=60);
  each `acquire_frame_after` call is bounded by `FIRST_FRAME_TIMEOUT_MS` /
  `ENROLL_FRESH_FRAME_TIMEOUT_MS`. `poses` is pre-sized to `frames`; the pure function refuses more
  than 120 samples before allocating its two copies. PASS.
- The RGB conversion is wrapped in `Zeroizing`; no frame is stored or written.
- Output: only the suggested window and the frame counts (table and JSON; the JSON key set is
  asserted exactly in PACAL11). `AttentionCalibrationError` carries a count at most, and PACAL6
  asserts that the angle refusals contain no digit. No per-frame pose is printed, logged or stored;
  the PACAL13/14 invariants scan the modules for print, log and write calls. PASS.
- Privilege / abuse: `run()` calls `check_privileges(true)` before dispatch and the service checks
  again; the command reads no template, writes nothing, and its only effect is opening the camera,
  which root can do anyway. No new privileged write path. PASS.
- Camera ownership: see MINOR-1.

### Supply Chain & Automation

- `toml = { workspace = true }` is added under `[dev-dependencies]` of `soos-enrollment-cli`; the
  crate is already a workspace dependency in the lockfile, so `Cargo.lock` gains a single
  dependency edge and no new package, version or source. No script, CI or `deny.toml` change. PASS.

### English-Only Policy

- Code, comments, docs, ADR, matrix rows and walkthrough are in English; the non-ASCII characters
  are typographic dashes and the matrix status marks the file already uses. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/enrollment-cli/src/service.rs` (`calibrate_attention`) — the command does not
  itself detect a running `soos-daemon`; like `enroll`, `verify` and `calibrate-distance`, it relies
  on the device being busy (`EBUSY`, reported as `CameraBusy`). Under ADR 2026-12-11 the daemon
  holds the camera exclusively only while it streams, so during auto-standby the command can open
  the camera next to a running daemon; a presence or PAM scan started in that window fails closed
  (no fail-open, no security impact). This is the established pattern of every camera subcommand,
  and the docs tell the owner to stop the daemon first. Optional follow-up shared by all camera
  subcommands: refuse when the daemon socket or unit is active.
- **[MINOR]** `Docs/ENROLLMENT_CLI.md` (camera ownership paragraph, a pre-existing sentence that
  this diff extends) — "`soos-daemon` is the exclusive owner of the camera while it runs ... cannot
  open the device (`EBUSY`)" is stricter than ADR 2026-12-11 ("exclusively only while it streams").
  Pre-existing wording; align it in a later docs pass.
- **[SUGGESTION]** `Docs/ENROLLMENT_CLI.md` — "no median ... is printed" is literally true, but for
  a still owner the printed window reveals the median pose to within a degree; the ADR already
  accepts printing the window on purpose. Optional rewording.

## 5. Final Verdict

**VERDICT: APPROVED**
