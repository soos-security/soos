# Candid Review Report

- **Date**: 2026-12-19
- **Target Branch**: `feat/blink-eye-state-wiring`
- **Base (merge-base)**: `9641d8ce` (rebased after #878 and #879; reviewed commits `27dbbcb7` + `288b5671`)
- **Reviewed-Diff-Fingerprint**: `910e99d53ae27888adb3e2181f01a0412aa03692c5df825f1df079947017934d`
- **Audited Files**: `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/453_blink_eye_state_wiring.md`, `Docs/DAEMON.md`, `Docs/INFERENCE_ORT_CRATE.md`,
  `Docs/INTENT_CRATE.md`, `crates/admin-cli/src/lib.rs`, `crates/admin-cli/src/main.rs`,
  `crates/admin-cli/src/presence_intent.rs`, `crates/admin-cli/tests/it/main.rs`,
  `crates/admin-cli/tests/it/presence_intent_status_tests.rs`,
  `crates/daemon/src/eye_state_backend.rs`, `crates/daemon/src/lib.rs`,
  `crates/daemon/src/main.rs`, `crates/daemon/tests/it/eye_state_backend_tests.rs`,
  `crates/daemon/tests/it/main.rs`, `tests/invariants/src/intent_crate_contract.rs`

## 1. Executive Summary

The change wires the opt-in MediaPipe eye-state backend (GitHub #680) into `soos-daemon`. A new
module selects `NotRequested` / `ModelMissing` / `LoadFailed` / `Ready`; only `Ready` hands a
backend to `PresenceWorker::with_intent`, and the worker's existing guard
(`crates/daemon/src/presence/worker.rs:1190`) aborts every scan with
`Aborted(ModelUnavailable)` when a gesture is configured without a backend. No fail-open path was
found. The loader runs on the blocking pool after the socket is bound, a join error (panic) maps
to `LoadFailed`, and the separate registry applies the same `verify_pinned` and root-owned store
checks as `initialize_pipeline`; `from_registry` hashes the very bytes it converts. `soos-admin
status` gains a bounded, fixed-word `Presence Intent:` line. Targeted tests pass (daemon
`--test it -- eye_state_backend presence_intent`: 26 passed; admin-cli `--test it --
presence_intent`: 9 passed; invariants `--lib -- dbi intent`: 11 passed). No CRITICAL or MAJOR
finding; two MINOR remarks, the first fixed by `58139a2e`.

Re-review after rebase: `git range-diff` shows `38a033fe = c811e42a` (identical content); the
follow-up `58139a2e` only touches `crates/admin-cli/src/presence_intent.rs`, its integration test,
the DBI26 row, `Docs/DAEMON.md` §6.5 and walkthrough 453. `soos-admin-cli --test it --
presence_intent`: 10 passed after the fix.

Second rebase onto `9641d8ce` (#879): the added and removed lines of `9641d8ce..288b5671` are
byte-identical to those of `f488559d..58139a2e` (1,122 lines, `diff` empty), so the range-diff
differences are context only. `AI/DECISIONS.md` carries the wiring ADR exactly once and
`AI/VERIFICATION_MATRIX.md` carries DBI16 and DBI23–DBI27 exactly once each; no duplicate ADR
title remains.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:

- Test files touched: `crates/admin-cli/tests/it/main.rs` (module added),
  `crates/admin-cli/tests/it/presence_intent_status_tests.rs` (new),
  `crates/daemon/tests/it/eye_state_backend_tests.rs` (new), `crates/daemon/tests/it/main.rs`
  (module added), `tests/invariants/src/intent_crate_contract.rs` (DBI23 migrated, DBI26/DBI27
  added).
- Removed/changed assertion lines (`^-...assert`): none on single lines. Multi-line inspection of
  `intent_crate_contract.rs` shows the DBI23 migration: the two removed predicates
  (`.with_intent(config.presence_intent.gesture(), None)` and the "no eye-state model is installed
  yet" warning) were bound to the pre-model state that the ADR 2026-12-19 "Eye-State Model for the
  Double-Blink Intent Signal" item (6) retires (matrix DBI23 text updated). They are replaced by
  stronger checks: the `None` call must be **absent**, the call must pass
  `eye_state.estimator()`, the selection must go through `load_eye_state_backend`, and
  `eye_state_backend.rs` must keep the `NotRequested` / `ModelMissing` / `LoadFailed` early
  returns and `verify_pinned`. Justified, not weakened.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): none.
- Inline test modules: none changed.
- `58139a2e` adds `test_dbi26_gesture_with_presence_off_reads_presence_off` only (no assertion
  removed): `enabled = false` reads `double blink (presence off: ...)` with seams that panic if
  the manifest or file is touched, `enabled = true` still reads attested, and a non-boolean
  `enabled` reads `unknown (...)`.
- `test_dbi25_real_bundle_loads_when_attested` returns early (printing a SKIPPED line) when
  `SOOS_MODELS_DIR` is unset; this follows the existing real-model gating convention and the
  matrix row says "real bundle run locally".

## 3. Deep Reasoning Audit

### Logic & Architecture
- Gesture set, manifest lacks the entry → `ModelMissing` → `estimator()` is `None` → worker guard
  aborts before the camera wakes. PASS.
- Gesture set, manifest refused (pin mismatch, non-root-owned store) → `open_registry` error →
  `LoadFailed`, no backend. PASS.
- Gesture set, entry attested but file altered or missing → the pipeline's `verify_integrity`
  already refuses to start the daemon; independently `from_registry` fails → `LoadFailed`. PASS.
- `presence.enabled = false` → loader never runs (inside the presence branch). PASS.
- Estimator runtime error during a burst: handled by the pre-existing `run_intent_burst`
  (`Aborted` / `NotConfirmed`), unchanged by this diff; no path maps an error to `Confirmed`. PASS.
- The removed start-up warning is replaced by `startup_notice()`, logged once. PASS.

### PAM Concurrency & Deadlines
- `crates/pam` untouched; the PAM path never uses the burst. PASS.
- Start-up: the blocking load is awaited in `crates/daemon/src/main.rs` inside the presence
  branch, after `bind_socket` and the spawned accept task, so PAM requests are not delayed. The
  load is a size-bounded manifest read, one hash of the 3.76 MB bundle, an in-memory conversion
  and two session builds: no network, no unbounded wait. PASS.

### Panic Safety & Fail-Closed
- `spawn_blocking(...).await.unwrap_or(EyeStateBackend::LoadFailed)`: a panic in the loader
  becomes `LoadFailed` (release profile keeps `panic = "unwind"`). PASS.
- No `unwrap` / `expect` / indexing in `eye_state_backend.rs` or `presence_intent.rs`. PASS.
- Registry parity: `open_registry` performs `ModelRegistry::new(registry_config_for(config))`,
  `verify_pinned`, `verify_store_owner_for_euid(geteuid)`, the same sequence as
  `crates/daemon/src/pipeline.rs:817-823`. `from_registry` re-checks the compiled pin and calls
  `take_verified_model_bytes`, which on this fresh registry reads and hashes once
  (`read_verified_model`) and converts those same zeroized bytes: no verify-then-reopen TOCTOU.
  PASS.

### Test Integrity & Anti-Weakening
- DBI24 tests cover every selection arm, including "load is never called without attestation"; a
  plausible wrong implementation (a backend or "no intent required" on failure) fails them. DBI25
  covers a missing file, wrong bytes and a missing manifest without panics. PASS.

### Memory, Bounds & Secrets
- Logs: fixed strings plus the `InferenceError` display (ids and paths, no frames, crops or eye
  values); `Debug` prints the variant name only. PASS.
- Admin parser on a hostile `daemon.toml` or manifest: both read through `read_daemon_config_text`
  (O_PATH pin, regular-file check, 1 MiB bound); an invalid `presence_intent` is a fixed
  `unknown (...)`, never echoed; the manifest `filename` must be a single plain component (no `/`,
  `.`, `..`, NUL) before it is joined. A hostile `models_dir` only redirects a read-only check of
  a root-run CLI that prints fixed words. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change. N/A.

### English-Only Policy
- Code, comments, docs, walkthrough and ADR in English. PASS.
- ADR register: no new duplicate title (only the two pre-existing ones). Matrix IDs DBI24–DBI27
  unique. The ADR states the code thresholds accurately (0.3 / 0.6,
  `crates/intent/src/lib.rs:39,42`) and marks them "not yet checked on real frames", keeping DBI16
  open: no overclaim.

## 4. Detailed Findings & Action Items

- **[MINOR, RESOLVED in `58139a2e`]** `crates/admin-cli/src/presence_intent.rs` — the line
  reported `attested` with `[presence] enabled = false`. Now `double blink (presence off: ...)`,
  without reading the manifest; `enabled` defaults to true (matching
  `soos-presence-core` `DEFAULT_PRESENCE_ENABLED`) and a non-boolean value reads `unknown`. The
  values are fixed words, nothing from the file is echoed. Residual (SUGGESTION): the daemon also
  skips presence when the active-session rule is off; the line does not reflect that, which is
  harmless (no unlock path either way).
- **[MINOR]** `crates/daemon/src/eye_state_backend.rs:166-172` — the second registry means the
  bundle is hashed twice at start-up (documented in ADR item (2), about 10 ms). Acceptable;
  threading the pipeline's registry through later would remove the duplicate read.

## 5. Final Verdict

**VERDICT: APPROVED**
