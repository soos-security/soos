# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/presence-double-blink`
- **Base (merge-base)**: `e2699446` (rebased onto #807; the code diff is unchanged, only two hunk offsets in `AI/VERIFICATION_MATRIX.md` moved)
- **Reviewed-Diff-Fingerprint**: `bd888edfc3e92c2a379a1c14bbae1dd0c0780e5440247a9029c9976d29dfea2e`
- **Audited Files**: `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/MOCK_STRATEGY.md`,
  `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_presence_double_blink.md`,
  `AI/walkthroughs/402_presence_double_blink_intent.md`, `Cargo.lock`, `Cargo.toml`,
  `Docs/DAEMON.md`, `Docs/INFERENCE_ORT_CRATE.md`, `Docs/INTENT_CRATE.md`, `Docs/IPC_PROTOCOL.md`,
  `Docs/LOCKSCREEN_WIDGET.md`, `crates/daemon/Cargo.toml`, `crates/daemon/src/config.rs`,
  `crates/daemon/src/consensus.rs`, `crates/daemon/src/intent_burst.rs`,
  `crates/daemon/src/lib.rs`, `crates/daemon/src/lock_state.rs`, `crates/daemon/src/main.rs`,
  `crates/daemon/src/presence/worker.rs`, `crates/daemon/tests/common/mod.rs`,
  `crates/daemon/tests/it/main.rs`, `crates/daemon/tests/it/presence_intent_tests.rs`,
  `crates/inference-ort/src/error.rs`, `crates/inference-ort/src/eye_state.rs`,
  `crates/inference-ort/src/lib.rs`, `crates/inference-ort/src/mock.rs`,
  `crates/inference-ort/tests/eye_state_tests.rs`, `crates/lock-widget/src/{font,layout,palette,scene}.rs`,
  `crates/lock-widget/tests/lock_widget_{render,scene}_tests.rs`,
  `crates/lockstatus/src/{format,shared,view}.rs`,
  `crates/lockstatus/tests/lockstatus_{cli,client}_tests.rs`,
  `crates/protocol/fuzz/fuzz_targets/decode_lock_state.rs`, `crates/protocol/src/types.rs`,
  `crates/protocol/tests/lock_state_tests.rs`, `models/manifest.toml`,
  `tests/invariants/src/intent_crate_contract.rs`, `tests/invariants/src/lock_state_contract.rs`

## 1. Executive Summary

The diff wires the double-blink presence intent gesture of GitHub #680 (opt-in,
`presence_intent = "none"` by default) behind a new `EyeStateEstimator` trait. It adds the
`AwaitingIntent` lock state on wire byte 3, a bounded burst in the presence worker after the
consensus `Allow`, and a fail-closed start-up path with no backend, because no model ships.

I tried to break the security invariant along every path out of `run_intent_burst` and step 12b
of `PresenceWorker::scan`. Only `IntentBurstEnd::Confirmed` falls through to the unchanged
re-checks and to `UnlockSession`. Every other end returns a non-unlocking `ScanOutcome`.
`"none"` leaves the path unchanged: the burst is skipped, the floor and the hold add 0, the scan
publishes `Scanning`, and the only other change is a later template `drop`.

No CRITICAL or MAJOR defect was found. Four MINOR findings and two SUGGESTIONs are listed in §4.
All of them fail closed, or are already accepted by an ADR or deferred to slice 2b with the
real model.

Targeted runs:
- `cargo test -p soos-daemon --test it presence_intent`: 15 passed.
- The protocol, lockstatus, lock-widget, inference-ort and invariants filters: green (§3).

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:
- **Removed or changed `assert`, `#[test]` or `proptest!` lines (`^-`)**: none.
- **New escape hatches** (`#[ignore]`, `should_panic`, tolerance or epsilon): none.
- **Inline `mod tests` changes**: none.

Changed assertions (the changed line is an expected value or a loop range):
- `crates/protocol/tests/lock_state_tests.rs` `test_lks_unknown_state_byte_is_a_decode_error`:
  the loop goes from `3u8..=255` to `4u8..=255`. This is required, because byte 3 is now
  `AwaitingIntent`. Byte 3 is positively covered by the extended `ALL_STATES` round trip in
  `test_lks_widget_state_wire_values` and by the new `assert_eq!(AwaitingIntent as u8, 3)`.
  Justified (DBI22).
- `ALL_STATES` and `arb_state` in the same file gain the new state. These are additions.
- `tests/invariants/src/lock_state_contract.rs` `test_lks_widget_state_has_exactly_the_owner_approved_values`:
  the exact list gains `("AwaitingIntent", 3)` and the message is extended. The check stays an
  exact equality, so it is not weakened, and the change follows the owner decisions of 2026-12-12
  on #680.
- `crates/lockstatus/tests/lockstatus_cli_tests.rs` `test_lka6_once_prints_each_state`: a new
  case, and the exhaustive `match` arm becomes `Scanning | AwaitingIntent => SCANNING_STATIC_GLYPH`.
  The existing expectations are unchanged.
- `crates/protocol/fuzz/.../decode_lock_state.rs`: the `matches!` gains the new variant. This
  is required because the enum grew.
- `crates/daemon/tests/common/mod.rs`: `CountingExtractor::other_identity` is a new opt-in
  switch (default `false`), so existing tests are unaffected.

New tests: `presence_intent_tests.rs` (15 tests), `eye_state_tests.rs`, DBI22 tests in
lockstatus and lock-widget, and DBI23 invariants.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Scenario: the gesture is set and the backend is missing.** The scan returns
  `Aborted(ModelUnavailable)` before the camera wakes (`worker.rs` early check). Step 12b only
  runs `if let (Some(gesture), Some(eye_state))`, and that early check is what prevents a skip.
  It holds today because neither field changes during a scan (see SUGGESTION S1). PASS.
- **Scenario: a burst end other than `Confirmed`.**
  - `Preempted` maps to `ScanOutcome::Preempted`.
  - `Aborted(r)` maps to `Aborted(r)`.
  - `Rejected(PadFailed)` maps to `SpoofVetoed`, with the back-off and the cap.
  - Any other `NotConfirmed` maps to `IntentNotConfirmed`, which is counted as `NoMatch` and
    ends as `NotRecognized`.

  None of them reach step 13. PASS.
- **Scenario: the burst loop runs out of budget.** It falls through to
  `NotConfirmed(Expired)`. PASS.
- **Scenario: a frame without a timestamp.** It is rejected with `NonMonotonicTime`. A
  duplicate sequence is skipped. A stale frame (`MAX_FRAME_AGE_NS`) is skipped and never fed
  to the machine. PASS.
- **Scenario: a missing face, an identity change or a PAD failure mid-burst.** Every burst
  frame goes through `process_frame_with_min_face_ratio`, so the presence distance gate is
  included, and then through `CaptureClassifier` with the consensus' own thresholds.
  - `Passing` maps to `Matched`.
  - `Spoof`, `PadFailed` or `IrLivenessGateFailed` map to `PadFailed`.
  - No face, several faces, no match, or a quality or distance refusal map to `NotMatched`,
    which the machine rejects.

  `SubjectTag` is always the uid, so continuity rests on each frame matching the owner
  template. That is the same identity criterion as the consensus. PASS.
- **Scenario: the allow-to-unlock window after a long burst.** `allow_ns` and `allow_boot_ns`
  are sampled after the burst, so the existing `MAX_ALLOW_TO_UNLOCK_MS` window and every
  re-check still apply: session, seat, user name, account guard, lid, kill switch and camera
  identity epoch. PASS.
- **Config.** Only `"none"` and `"double_blink"` are accepted. `"long_close"`, other spellings
  and non-strings are refused, and the error names the key, not the value. PASS.
- `CaptureClassifier` keeps the only `PadAggregator` construction inside `consensus.rs`
  (PAU10). PASS.

### PAM Concurrency & Deadlines

`crates/pam` is untouched, and the burst runs only in the presence worker. The burst checks
`interactive_demand()` before every inference and uses `try_acquire_background`, so it never
queues ahead of PAM, and a PAM request preempts it. PASS.

### Panic Safety & Fail-Closed

- `intent_burst.rs` has `#![forbid(unsafe_code)]` and no `unwrap`, `expect` or indexing.
- The cosine similarity error maps to `0.0`, which means no match.
- A job panic or cancellation becomes `Aborted(InternalError)`.
- Eye-state and vision inference errors become `Aborted(ModelUnavailable)`.
- Non-finite or out-of-range eye scores are rejected by the machine with `InvalidEyeScore`.

No error path leads to `Confirmed`. PASS.

### Test Integrity & Anti-Weakening

See §2. I checked whether each of the 15 tests in `presence_intent_tests.rs` would fail against
a plausible wrong implementation:
- **An implementation that skips the burst** fails DBI20 unlock (it requires
  `eye.calls() >= 5` and more than 3 inferences), and the identity, missing-face, single-blink,
  timeout and non-finite tests (they expect `IntentNotConfirmed`, not `Unlocked`).
- **Mapping a PAD failure to a non-match** fails the veto test, which expects `SpoofVetoed`.
- **Ignoring a missing backend** fails the no-model test, which expects `Aborted` and 0
  inferences.
- **Not growing the floor or the hold** fails both DBI21 tests.
- **Publishing `Scanning` instead of the prompt** fails DBI20 unlock, and the `"none"`
  regression test pins `Scanning`, 3 inferences and 0 eye calls.

The `"none"` regression and the PAM-scope claims are therefore tested, not only asserted.
None of the 15 tests is vacuous. A preemption test for the burst is missing (SUGGESTION S2).

### Memory, Bounds & Secrets

- **Bounds.** The burst is bounded by `INTENT_BURST_BUDGET_MS` (3 090 ms), by the machine's
  `MAX_BURST_FRAMES` (192) and by one frame per poll (10 ms). It makes no per-burst allocation
  beyond the pipeline's own zeroizing `PipelineOutput`. The template is still zeroized on drop,
  now after the burst.
- **Logging.** Only enums and error texts are logged. `EyeOpenness` has a redacting `Debug`,
  and `note_intent` logs `IntentOutcome` only. The DBI23 invariant scans the burst's tracing
  calls for banned fields.
- **Eye-state input.** The input is checked to be exactly 112x112x3 before any backend work.

The budget is soft by one inference (MINOR M1). Otherwise PASS.

### IPC Fail-Safety for Old Readers

`AwaitingIntent` is byte 3, and `CURRENT_VERSION` is unchanged. The new rule is documented in
`Docs/IPC_PROTOCOL.md` §14 ("Intent prompt", "Old readers").
- **Pre-#680 `soos-lockstatus` and lock widget.** These clients decode byte 3 as an error,
  which renders "unavailable", drawn like Idle.
- **GNOME extension.** It is reverted to main and was verified in
  `packaging/gnome-shell/.../extension.js`: `parseLine` returns `null` for an unknown `state`,
  and `_consume` drops the line and keeps the last view.

There is no success value on the wire, so no reader can show a success. PASS (UX gap: MINOR M4).

### Timing Side Channels

- **Prompt.** An intent scan publishes `AwaitingIntent` from `begin_intent_scan` at the scan
  start, before the camera wake, so the prompt itself says nothing about a match.
- **Reveal floor and hold.** Both grow by `INTENT_BURST_BUDGET_MS` for every scan of a worker
  with a gesture, a no-match scan included. `post_scan_hold` uses the same `scan_extra_ms`, so
  an early veto or abort during the burst is hidden, which the hold test proves.
- **Residual leak.** A burst that overruns its budget is revealed at its end (MINOR M1). That
  is the "presence refusal after a match" case the ADR already accepts.

### Supply Chain & Automation

The only dependency change is the workspace path dependency `soos-intent` in `soos-daemon`. It
adds no external crate and no lockfile entry beyond the path crate. `models/manifest.toml` gets
only a comment: there is no entry and no placeholder digest, which DBI23 enforces. PASS.

### English-Only Policy

I scanned every added line for non-English text and found none. Code, comments, docs and test
names are in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** M1, `crates/daemon/src/intent_burst.rs` (the loop in `run_intent_burst`): the
  budget is checked only at the top of each iteration. A job is started without comparing
  `ctx.inference.estimate()` with the remaining budget, so a burst can run past 3 090 ms by up
  to one real inference (the vision pipeline plus the eye model; the estimate may reach
  `MAX_INFERENCE_ESTIMATE_MS`). The budget margin assumes `DEFAULT_INFERENCE_ESTIMATE_MS` = 80 ms.
  - Effect: an expired burst of a matched owner may be revealed slightly after the floor.
  - Accepted risk: this is a post-match refusal, which the ADR accepts.
  - Fix before the real backend lands (slice 2b): gate each start on
    `remaining >= estimate`, as the consensus does with `can_start_at`.
- **[MINOR]** M2, `crates/daemon/src/intent_burst.rs`: unlike the consensus (GitHub #532), the
  burst has no boot-clock or suspend check, and its budget uses `Instant` (`CLOCK_MONOTONIC`,
  which stops during suspend).
  - Mitigations: every burst frame must match the owner and pass PAD, the machine's 100 ms frame
    gap rejects a resume discontinuity, and step 13 re-checks the session and lid after the burst.
  - Fix: add the same suspended check for defence in depth.
- **[MINOR]** M3, feasibility, deferred to DBI16 and slice 2b: `MAX_FRAME_GAP_MS` = 100 ms is
  measured between processed burst frames. With one full pipeline plus the eye model per frame on
  a real CPU, the gap may exceed 100 ms and every burst would be rejected with `FrameGap`. That
  fails closed, but the gesture could become unusable. Measure it when the model lands.
- **[MINOR]** M4, UX: with `"double_blink"` set and no model (the shipped state), every presence
  scan still publishes "Blink twice to unlock" for floor plus burst and then "Not recognized",
  even though it can never confirm. On GNOME Shell, no prompt shows at all until the extension is
  updated (LKG7, documented). Neither unlocks anything. Consider publishing `Scanning`, or
  nothing, while no backend exists.
- **[SUGGESTION]** S1, `crates/daemon/src/presence/worker.rs` step 12b: make the burst match
  exhaustive (`(Some(_), None) => return ScanOutcome::Aborted(ReasonClass::ModelUnavailable)`),
  so the fail-closed rule does not depend only on the early check before the camera wake.
- **[SUGGESTION]** S2: add a test where a PAM `register_interactive` during the burst yields
  `ScanOutcome::Preempted` with no unlock.

## 5. Final Verdict

There are no CRITICAL or MAJOR findings. The security invariant, PAD and identity checks on
every burst frame, the fail-closed missing model, the old-reader safety of byte 3 and the
additions-only test changes all hold under review and under the targeted test runs. The
remaining findings fail closed, or are already accepted by an ADR or deferred to slice 2b with
the real model.

**VERDICT: APPROVED**
