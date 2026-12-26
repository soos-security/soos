# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `fix/denial-timing-test-flake`
- **Base (merge-base)**: `957f7d4b` (`main` merged in the branch by `1ebffd10`, `a87d843b`, then `4cea31a6`; the earlier reviews were against `b9847b5e`)
- **Reviewed-Diff-Fingerprint**: `1ebd4c3847acf88aff3a68aa12c635c710b647baaee41281a3ca7ea292f74af0`
- **Audited Files**: `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/495_denial_timing_test_flake.md`, `Cargo.toml`, `Docs/SECURITY_AND_QUALITY_GUIDELINES.md`, `tests/invariants/src/build_perf_contract.rs`, `tests/invariants/src/lib.rs`

## 1. Executive Summary

**Confirmation after the third merge of `main` (`957f7d4b`, #1013) and the renumbering commit `5b180720`.** The verdict stands. The whole new patch was read again.

- `main` now has its own walkthrough 494, so the one of this change is 495. The patch approved as `ee58e25a…` changes only in that number (file name, title, BP9 row, guidelines row), in one word group of the walkthrough ("is answered" became "can be answered", as suggested), and in blob ids.
- No reference to the old number is left. The remaining mentions of walkthrough 494 are those of #1013.
- The only conflict resolved by hand is this report. Every other file is the automatic merge result.
- #1013 makes the preview clients of `soos-gui` and `soos-remote` treat every `Response` as a refusal, and adds tests in these crates and in `soos-protocol`. It changes no `Auth` path, camera, frame, consensus or dispatcher code, no manifest and no build profile. Its new tests use no mock camera. It does not interact with this change.
- On the merged tree this review ran the already-built `soos-invariants` binary, which no source file of that crate is newer than: 1750 passed, 0 failed. `cargo fmt --all -- --check` is clean. The full workspace suite was not run again.

**Confirmation after the second merge of `main` (`aa86b661`, #1010).** The verdict stood.

- The new patch differs from the one approved as `4d241997…` by two lines, both for `AI/VERIFICATION_MATRIX.md`: the index blob ids and the hunk line number, moved by one row (SIT6) that #1010 adds above.
- Again, the only conflict resolved by hand is this report. Every other file is the automatic merge result.
- #1010 changes the issue reference that `save.sh`, `scripts/pr_loop.sh` and `scripts/sync_issue.py` write, `AGENTS.md`, two skills, their documentation and `sync_issue_contract.rs`. It touches no crate, manifest, build profile or `cargo` command, so it does not interact with this change.
- On that merged tree this review ran the already-built `soos-invariants` binary: 1750 passed, 0 failed (#1010 adds two tests). The full workspace suite was not run again.

**Confirmation after the first merge of `main` (`aadbf9dd`, #1006).** The verdict stood.

- The new patch differs from the one approved as `08494cce…` by one line: the index blob ids of `AI/VERIFICATION_MATRIX.md`, a file that #1006 also edits, in another row (LKI3).
- The merge resolved one conflict by hand, in this report. Every other file is the automatic merge result.
- #1006 changes `scripts/install.sh` (rollback of directory modes), its documentation and the fixtures of three `soos-invariants` modules. It touches no crate, manifest, build profile or `cargo build` command, so it does not interact with this change.
- On that merged tree this review ran the already-built `soos-invariants` binary: 1748 passed, 0 failed. The full workspace suite was not run again after the merge.

**Second review.** The first review approved fingerprint `d005e7f1…` with one MINOR finding and three SUGGESTIONs. The corrections rewrite parts of the walkthrough (then numbered 494), update two "rows BP1-BP9" comments and reformat one line of BP9. `Cargo.toml`, the guidelines and the verification matrix are unchanged since then. The whole new patch was read again.

The diff compiles `soos-frame` and `soos-camera-v4l` with `opt-level = 3` in dev and test builds, pins this with a new contract (BP9), and documents it. No production source, existing test or tolerance changes.

**Does it hide a real timing leak behind GitHub #631 (VPAD-01)? No.** The late denials came from the mock camera: `MockCameraManager::notify_activity` builds and wipes a 921,600-byte frame between the end of the consensus loop and the denial hold. The production `V4lCameraManager::notify_activity` only stores an `Instant`. The timing test can still see any late work of the daemon itself.

**Does it weaken a test or a security flag? No.**

A small timing residual does exist in the daemon, before and after this change: the last inference is awaited without a bound. The mocks are too fast to show it in either build. The walkthrough now states this correctly, with its rate per request.

No CRITICAL, MAJOR or MINOR finding; one SUGGESTION.

## 2. Test Changes (mechanical listing)

- Test files touched: `tests/invariants/src/build_perf_contract.rs` and `tests/invariants/src/lib.rs` (one comment). The walkthrough matches the pattern by its file name.
- Removed or changed assertions: none. The only hit of the pattern is the old text of the guidelines table row, which contains the word "assertions".
- New escape hatches (`#[ignore]`, `should_panic`, `cfg(any())`): none. The two hits for "tolerance" are walkthrough prose; `TOLERANCE_MS` is still 40.
- Inline `mod tests`: none.
- Added: `test_bp9_dev_profile_optimizes_the_crates_that_build_and_wipe_frames`.

## 3. Deep Reasoning Audit

### Logic & Architecture

Claims checked against the code:

- `dispatcher.rs`: for a service name containing `gdm`, `lock` or `screen`, `notify_activity()` runs after the verdict and just before `hold_denial_until_floor`. The test uses `swaylock`. TRUE.
- `mock.rs`: `notify_activity` synthesizes a frame and stores it; the replaced frame is wiped on drop. 640 x 480 x 3 = 921,600 bytes. TRUE.
- `v4l_impl.rs`: `notify_activity` takes a write lock and stores `Instant::now()`. TRUE.
- `consensus.rs`: a spoof veto ends the loop at the first capture, so its wake falls inside the hold. A non-match runs until the estimate no longer fits; with mocks the estimate falls to about 1 ms, so the loop ends at the floor. TRUE.
- The `zeroize` override does not reach the wipe. TRUE, checked in the machine code: before the change `Frame::drop` calls an unoptimized `Vec<u8>::zeroize` compiled in `soos-frame`; after it, the wipe is an inlined byte-store loop.

Test binaries that were already built, 20 isolated runs each, run by this review:

| Binary | Passed | Medians of the failed runs (spoof / non-match) |
|---|---|---|
| before the change | 16 of 20 | 250.5 to 251 ms / 292.5 to 308.5 ms |
| after the change | 20 of 20 | none |

These runs were made during the first review; nothing that affects the timing changed since.

The author's raw traces were recomputed:

- The run counts, the medians of the table and the "1062 tests, 10 of 10" claim match.
- "12 to 58 ms": an earlier traced run shows 12.6 to 58.0 ms around the dispatcher call, as the walkthrough now says. The first review had looked at the finest trace only.
- "In the failed runs the non-match median was 291 ms or more": the recorded failures are 291.5 and 293 ms. TRUE.
- "1 of 90 non-match requests late, by 0.09 ms": the trace holds 90 requests with slow inferences and one overrun of 90 microseconds. TRUE.

Scenario tried: a leak in the daemon that the faster build would mask. The override touches only the two frame crates. Work added to the daemon after the floor would still delay the non-match class only, and the test would still compare it with the same 40 ms tolerance. PASS.

### PAM Concurrency & Deadlines

No PAM, IPC or deadline code changes. PASS.

### Panic Safety & Fail-Closed

No production code changes. `[profile.release]` and `[profile.release-fast]` are untouched: `panic = "unwind"`, `overflow-checks` and `strip` keep their values, and BP1, BP2 and BP8 pass. A per-package `opt-level` does not change `overflow-checks` or debug assertions, which still come from `[profile.dev]`. PASS.

### Test Integrity & Anti-Weakening

- The timing test is byte-identical to `main`. Without the hold, its first assertion would still fail: a spoof would answer in a few milliseconds against a 210 ms minimum.
- BP9 can fail: a missing table panics, another `opt-level` or any extra key breaks the equality, and a missing entry in the guidelines row breaks the last assertion.
- BP9 pins the build setting, not the timing. The timing test remains the behavioural check. PASS.

### Memory, Bounds & Secrets

Scenario tried: the optimizer removing the wipe. The optimized `Frame::drop` still stores zero to every byte and to the spare capacity, because the writes are volatile. This is also what release builds already did. PASS.

### Supply Chain & Automation

No dependency, lockfile, workflow or script change. `cargo deny` did not run locally (not installed); CI runs it. PASS.

Local gate:

- Author's workspace run with `umask 022`, before the last edits: 8342 passed, 1 failed (log read by this review).
- The failure is `model_id_tests::test_camera_device_path_uses_stable_by_id`, which resolves `/dev/video2` on this laptop. The same failure appears in another worktree that does not have this change.
- On the tree before the merge, this review ran the already-built `soos-invariants` binary, newer than the last Rust edit: 1748 passed, 0 failed. It was started directly, with `CARGO_MANIFEST_DIR` set as cargo sets it; a first start without that variable failed 228 tests that read it at run time, which says nothing about the change. `cargo fmt --all -- --check` is clean.

### English-Only Policy

All added text is English. PASS.

## 4. Detailed Findings & Action Items

Findings of the first review: 1 (residual understated), 2 (figures) and 3 (stale row range) are resolved; 4 (`umask 022`) was applied.

1. **[SUGGESTION]** Follow-up — the residual of the unbounded last inference predates this change and is not fixed here, but the walkthrough names no issue for it. A denial after the floor suggests that the capture was not a spoof. Open an issue to measure it with the real models or to bound it.

The second review also suggested "can be answered after the floor" in the walkthrough; this is done.

## 5. Final Verdict

**VERDICT: APPROVED**
