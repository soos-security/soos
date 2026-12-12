# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/proximity-gui-status`
- **Base (merge-base)**: `eaee8bcb` (rebased from `e773f5d8`; `git range-diff` shows all nine commits identical, `=`, and the new base touches only `AI/DECISIONS.md` and `AI/VERIFICATION_MATRIX.md` among the files of this diff, with no conflict)
- **Reviewed-Diff-Fingerprint**: `1a996e02cf87f94e259b0e2e6df7823d7faeed224879644cf3f127b1b6cf7bb9`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/architect_spec_proximity_gui_status.md, AI/walkthroughs/413_proximity_status_and_review_follow_ups.md, Cargo.lock, Docs/DAEMON.md, Docs/GUI_APPLICATION.md, Docs/PROXIMITY_CRATE.md, Docs/PROXIMITY_PAIRING.md, android/app/src/main/java/org/soos/remote/ProximityService.kt, crates/admin-cli/src/proximity.rs, crates/admin-cli/tests/proximity_status_tests.rs, crates/daemon/src/proximity/bluez.rs, crates/daemon/src/proximity/status_file.rs, crates/daemon/tests/it/proximity_gate_tests.rs, crates/gui/Cargo.toml, crates/gui/src/app.rs, crates/gui/src/app/capture.rs, crates/gui/src/lib.rs, crates/gui/src/proximity_status.rs, crates/proximity/src/lib.rs, crates/proximity/src/status.rs, crates/proximity/tests/it/status_tests.rs, tests/invariants/src/android_proximity_contract.rs, tests/invariants/src/proximity_crate_contract.rs, tests/invariants/src/proximity_pairing_contract.rs

## 1. Executive Summary

This is the second pass on the last code slice of #682. The first pass (fingerprint `199134b1…`) was APPROVED with three MINOR findings and one SUGGESTION. The implementer fixed the three MINORs in three commits:

- `ee1aebc5`: Android, stale key result and `Throwable`.
- `56cc50c6`: GUI, a denied read hides the rows.
- `fb254f55`: the ADR, matrix and GUI doc record the fixes.

This pass re-reviewed the full diff against `origin/main` and those three commits in detail. No CRITICAL or MAJOR finding. Only the SUGGESTION from the first pass remains open.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:

- **Test files touched**: the same as in the first pass, plus PXA8 in `tests/invariants/src/android_proximity_contract.rs` and the new inline unit test `test_pxy45_denied_read_hides_the_rows` in `crates/gui/src/proximity_status.rs`.
- **The three new commits add tests only.** They remove or change no assertion: `git diff c696694e..HEAD` on `*.rs` has no `-` line with an assertion.
- **`ProximityView::Unreadable` stays**: it is no longer produced by `read_proximity_view`, but it keeps its rows, which are still asserted by `test_pxy45_rows` and `test_pxy45_rows_hidden_while_off`.
- **The one change against `main`** is still PXY14 `ALLOWED_CONSUMERS` 2 → 3 (adds `crates/gui/Cargo.toml`). It is narrow, the slice requires it, and the ADR documents it. **Justified.**
- **New escape hatches**: none.
  - The new GUI test returns early when the test runs as root, because root ignores the file modes. That is an environment guard, not a weakening, and CI runs as non-root.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Stale key result** (`serve()`): the new guard `if (server != null) return` sits after the `destroyed` / `STARTING` check and before `openGattServer`.
  - Replay of the scenario from the first pass: start 1, then stop (`tearDown` sets `server = null`), then start 2 (`STARTING`).
  - The executor is single-threaded and runs its tasks in order. Result 1 is served first and opens the server; result 2 finds `server != null` and returns. Exactly one server, using the same Keystore key.
  - If the first serve fails (`addService` false, or an exception), `START_FAILED` tears down and the state leaves `STARTING`, so the later results return.
  - No path leaves a second server. PASS.
- **`Throwable` in the key task**: an `Error` now becomes `null`, then `START_FAILED`, a clean stop.
  - Catching `Throwable` on a background thread whose only work is key generation is acceptable here: the task re-throws nothing, and the result is a fail-closed stop.
  - An `InterruptedException` after `shutdownNow` is also caught; the posted `serve` is then dropped by `destroyed`. PASS.
- **Denied GUI read**: `NotFound | PermissionDenied` now give `Off`, so no row is shown. Outside the socket group, `/run/soos` itself is closed, so "denied" cannot be told apart from "absent", and hiding the rows is the honest display. `soos-admin status` still reports "permission denied". The doc and the matrix PXY45 text match the behaviour. PASS.

### Previously reviewed areas (unchanged since the first pass)

- **Status file**: the `fchown` on the temp file descriptor happens before the rename, a failed chgrp keeps the narrower group, and the mode stays 0640 with enums only.
- **Ambiguity rule**: identical to `soos-bluez-pairing`.
- **3 s not-found throttle**: it only withholds a reading, so it fails closed, and reset clears it.
- **Labels moved to `soos-proximity`**: pure and std-only.
- **Admin output**: the thresholds and the pairing state, with no address or key.

All PASS, as detailed in the first-pass report.

### PAM Concurrency & Deadlines

No file under `crates/pam` changed, and `soos-proximity` gains no I/O. PASS.

### Panic Safety & Fail-Closed

- **GUI**: no new `unwrap` in production code.
- **Android**: every key failure, `Error` included, gives `START_FAILED`. PASS.

### Test Integrity & Anti-Weakening

- See §2.
- PXA8 pins three things: the `Throwable` catch, the absence of the old `catch (_: Exception) { null }`, and the guard inside `serve()` before `openGattServer`.
- The new GUI test covers both a 0000 file and a closed 0000 directory, and restores the modes so the tempdir can be cleaned up.

### Memory, Bounds & Secrets

No change to the bounds (the read is still at most 257 bytes, at most every 2 s). No address, key or RSSI value is exposed. PASS.

### Supply Chain & Automation

- **Kotlin compile risk**: `catch (_: Throwable)` and `server != null` on a `@Volatile` `BluetoothGattServer?` are both plain Kotlin. Neither adds an API-level or lint risk; `compileSdk` is 36 and `abortOnError` is true.
- No dependency change in the new commits. PASS (CI compiles the Kotlin; it was not compiled on this host).

### English-Only Policy

PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/daemon/tests/it/proximity_tests.rs` and `proximity_gate_tests.rs`: the wall-clock bounds of PXY17 and PXY26 failed once under heavy host load in the first pass, and passed 15/15 when run alone. They are outside this diff; consider them for the flaky-test tracking.

The three MINOR findings of the first pass are **resolved**.

## 5. Final Verdict

All prior MINOR findings are fixed correctly, and the fixes add tests without weakening any assertion. No CRITICAL or MAJOR finding in the full diff.

Test runs: `soos-gui` and `soos-invariants`, filtered on `pxy45`, `pxa`, `pxy46` and `pxy14`, pass (5 + 10).

**VERDICT: APPROVED**
