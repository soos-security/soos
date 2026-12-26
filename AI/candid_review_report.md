# Candid Review Report

- **Date**: 2026-12-27
- **Target Branch**: `fix/denial-release-cutoff`
- **Base (merge-base)**: `6b7cdc42`
- **Reviewed-Diff-Fingerprint**: `f7be4c33760e344d5853004e7f7699d1687de1e7076283946efafbf63c901469`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/503_denial_release_cutoff.md`, `Docs/DAEMON.md`, `Docs/IPC_PROTOCOL.md`, `Docs/POLICY_CRATE.md`, `crates/daemon/src/consensus.rs`, `crates/daemon/src/dispatcher.rs`, `crates/daemon/tests/it/denial_release_cutoff_tests.rs`, `crates/daemon/tests/it/main.rs`
- **Read for how the change lands**: `crates/daemon/src/{inference,lock_state,hwkey_unlock,intent_burst,shutdown}.rs`, `crates/daemon/src/presence/worker.rs`, `crates/daemon/src/presence/worker/absence_lock.rs`, `crates/policy/src/pad_consensus.rs`, `crates/vision/src/pipeline.rs`, ADR 2026-12-20 "Face-in-View Signal for the Lock-Screen Eyes"

## 1. Executive Summary

Fourth pass, on commit `4ae3f39a`. All seven findings of the first two passes are corrected, both suggestions of the third pass are applied, and nothing is open except S1, which is left to the owner.

Since the third pass (`b3879da5`) only two sentences changed, in `Docs/IPC_PROTOCOL.md` and `AI/DECISIONS.md`. Code and tests are identical, so the tests and measurements below, made on `b3879da5`, still hold. Nothing was run again.

A capture cut off by the deadline now gives a non-root peer the same verdict, reason, response time and face-in-view bit as a spoof veto. The bit appears at the same instant for both as long as one inference takes less than 400 ms. Above that a difference remains, which ADR 2026-12-20 already accepts and which is smaller than on `main`.

| Finding | State |
|---|---|
| F1 verdict tells a live capture from a spoof | Corrected (DRC6, DRC7) |
| F2, F3, F4 figures of the walkthrough and the ADR | Corrected |
| F5 face-in-view bit not set for a cut-off capture | Corrected (DRC8), and the empty-room effect is stated in the ADR, section 14.1 and the walkthrough |
| F6 `Docs/IPC_PROTOCOL.md`, late decisions | Corrected |
| F7 walkthrough wording | Corrected |
| S2 visible instant of a cut-off capture, section 14.1 | Applied and accurate |
| S3 pointer in ADR 2026-12-20 | Applied and accurate |
| S1 issue for the channel of ADR item (6) | Left to the owner |

## 2. Test Changes (mechanical listing)

- Test files touched: `denial_release_cutoff_tests.rs` (new, DRC1 to DRC8) and `main.rs` (one `mod` line).
- Removed or changed assertions: none. The search matches ADR prose only.
- New `ignore`, `should_panic`, tolerance or inline test module: none.

## 3. Deep Reasoning Audit

### Logic & Architecture
- The mark is made inside the loop, before the dispatcher ends the scan. A later mark would be refused by the board, and the abandoned job itself never marks, so it cannot touch a following scan. PASS
- The abandoned arm of the dispatcher applies to `Pending` only: it hides no veto and gives no `Allow`. PASS
- `Background` callers keep their behaviour and never report an abandoned inference. PASS
- Security key modes read only `CameraUnavailable` apart; unaffected. PASS

### Visibility of the face-in-view bit
Measured through the dispatcher with a mock pipeline: detection and embedding slowed, board sampled about every 0.5 ms. Times in ms from the request, rising edge of the bit. In every row the bit ends at 3240 ms, plus or minus 1.

| Detection + embedding, budget | This change: live / spoof | `main`: live / spoof |
|---|---|---|
| 20 + 100, 60 | 402 / 401 | 401 / 401 |
| 20 + 330, 200 | 401 / 401 | 401 / 401 |
| 20 + 500, 200 | 401 / 401 | 522 / 401 |
| 20 + 500, 480 | 480 / 400 | 522 / 401 |
| 450 + 150, 300 (both cut off) | 401 / 401 | 602 / 451 |
| 450 + 150, 520 | 521 / 451 | 603 / 452 |
| 20 + 600, 1000 (not cut off) | 622 / 401 | 622 / 401 |

- Inference under 400 ms: no difference, as on `main`. PASS
- Longer than 400 ms and cut off before 400 ms: the difference of `main` disappears. PASS
- Longer than 400 ms and cut off after 400 ms: the bit of the live capture appears at the deadline, that of the spoof earlier. ADR 2026-12-20 item (4) accepts that an inference above 400 ms shows its own duration, and the gap is smaller than on `main`, because the deadline comes before the end of the inference. PASS
- In all these rows the response of this change leaves at the deadline (at most 2 ms later) for both; on `main` the live one was late whenever its inference overran. PASS
- Empty room cut off: the bit is set and the answer is `ScoreBelowThreshold` instead of `NoFace`. It says nothing about presentation-attack detection. Documented. PASS

### Other channels to a non-root peer
- Scan state, sequence and status answer: no difference. PASS
- Back-off after repeated vetoes, and the veto line of the system journal: unchanged from `main`. PASS
- Busy slot and latency estimate: exists on `main` and is not worse overall (measured in the second pass; that code has not changed). ADR item (6) says so. PASS

### PAM Concurrency & Deadlines
- `crates/pam` is untouched, the wait is bounded by the floor of the hold, one blocking job at most. PASS

### Panic Safety & Fail-Closed
- No new `unwrap`, `expect` or indexing in production code; no path from a timeout to `Allow`. PASS

### Test Integrity & Anti-Weakening
- All eight DRC tests pass. Without the new mark, DRC8 fails and the seven others pass. In the second pass, with the production files of `main`, DRC1 to DRC3 and DRC5 to DRC7 failed. PASS
- The 30 existing tests of the face signal pass unchanged. PASS
- Every temporary change was restored; the sources are identical to the commit. PASS

### Memory, Bounds & Secrets
- One frame held until the job ends; nothing biometric is stored or logged. PASS

### Supply Chain & Automation
- Not touched. PASS

### English-Only Policy
- PASS

## 4. Detailed Findings & Action Items

No CRITICAL, MAJOR or MINOR finding.

The two sentences of the last commit were checked against the code:

- `Docs/IPC_PROTOCOL.md` section 14.1, "that deadline replaces the result time": right. The bit is stamped with the inference start plus 400 ms, but only when the wait ends at the deadline, so it appears at the later of the two. Measured: 401 ms with a 200 ms budget, 480 ms with a 480 ms budget. "Request deadline" means the decision deadline of the daemon (`RequestDeadline`), 50 ms before the deadline the client sent, as elsewhere in the documents of this change.
- `AI/DECISIONS.md`, ADR 2026-12-20, "counts as a hit whatever it would have found": right. The mark does not depend on any result, and only PAM (`Interactive`) runs are cut off.

## 5. Checks Not Made

- No real hardware, camera, lock screen or root command, and no Docker PAM matrix. The timings come from a mock pipeline.
- The bit was read from the board of the daemon, not through a `LockStateFace` request.
- Clippy, `cargo deny` and the workspace tests were not run by the reviewer. The author's log `gate_e.log` shows one failure, `soos-enrollment-cli` `test_camera_device_path_uses_stable_by_id`, in a crate this change does not touch; it was not run on `main`.

## 6. Final Verdict

**VERDICT: APPROVED**
