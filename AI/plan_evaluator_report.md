# Plan Evaluation Report
- **Date**: 2026-12-02
- **Issue**: Security review 2026-11-10, batch 17 — protect `master.key` and `evidence.key` at rest and add a rekey path (GitHub #494; findings #501, #572, #635; no `AI/BACKLOG.md` id)
- **Branch**: `feat/store-key-protection`
- **Base commit**: `ee96b13`
- **Spec**: `AI/architect_spec_key_protection.md` (Part A; owner decisions D1-D3 of 2026-12-02)

## 1. Coverage Matrix

| Acceptance line (issue regression test or fix line) | Spec element | Status |
|---|---|---|
| #501: `delete` message must not claim residual copies are protected | §3.1 `DELETE_SUCCESS_MESSAGE`, invariant | Covered |
| #501: "does not protect" paragraph in `Docs/BIOMETRIC_STORE_CRATE.md` (+ packaging page) | §3.1 | Covered |
| #501: sealing with systemd-creds / TPM | §4 (decided D1, follow-up PR) | Deferred by owner decision; issue stays open (`Refs`) |
| #572: memory doc states `mlockall` does not cover hibernation | §3.2, invariant | Covered |
| #572: `mlockall` in `soos-enroll` and `soos-gui` store mode | §3.2 safe `nix` wrapper | Covered |
| #635: a rekey command for `master.key` / `evidence.key` | §3.5, §3.6 | Covered |
| #635 regression: uid 2 still verifies after `delete 1` + `rekey`, old key gone, saved uid-1 copy fails under the current key | §3.6 steps 4-6 | Covered (store-level test with the same assertions) |
| #635: refuse to mint a key while templates exist | §3.3 | Covered (daemon, CLI, GUI, evidence) |
| #635: docs say key destruction is all-or-nothing and rekey does not protect earlier backups | §3.1 | Covered |
| Task: crash-safe, old key kept until verified | §3.6 steps 2-6, resume | Covered |
| Task: keys never logged, safe modes, no TOCTOU | §3.4, §3.6, §3.7 | Covered |
| Task: PAM fail-closed not weakened | §5 | Covered |

## 2. Facts Verified Against Code

- `MasterKey::load_or_create` mints when the file is missing (`crates/biometric-store/src/crypto.rs:74`, evidence twin): confirmed; `read_existing_key` validates on the descriptor (owner, mode, length).
- The daemon loads both keys in `initialize_pipeline` (`crates/daemon/src/pipeline.rs:605/616`) and keeps `PipelineComponents` (all `Arc`) for its lifetime: a lock guard attached to `BiometricStore` lives as long as the daemon.
- Writers of templates: `BiometricStore::enroll`/`enroll_if_absent`/`delete`/migration under the directory `flock` (`lock_store`); the daemon writes evidence only (`store_record`); evidence migration and retention use the base-directory `flock`.
- `write_template(template, expected)` already implements temp + `fsync` + identity-checked rename + directory `fsync` + best-effort overwrite; `migrate_snapshot_file` the evidence equivalent: the rotation reuses both patterns.
- `soos-gui` depends on `soos-enrollment-cli` (Cargo.toml), so one `memory` helper serves both CLIs.
- `nix 0.29` exposes a safe `sys::mman::mlockall` behind the `mman` feature: no `unsafe` in the `forbid(unsafe_code)` crates.
- `packaging/soos-daemon.service` `ReadWritePaths=/var/lib/soos`: `.keys.lock` and `*.key.next` need no unit change.
- `install_lifecycle_contract` ILC8 lists the purged names: adding `*.key.next` to the purge list does not change any assertion.
- `GuiStore::System(_)` is matched by `crates/gui/tests/import_privacy_tests.rs:162`: the spec attaches the lock to `BiometricStore` (`with_key_lock`) instead of changing the variant, so no existing test changes.

## 3. Pillar Analysis

- **Fail-closed**: missing key with data, unfinished rotation and lock timeout stop the daemon before the socket is bound (`PAM_IGNORE`); no path reaches `Allow`. PAM code untouched.
- **Crash safety**: both keys stay on disk until the rename of `K.next`; every file is readable with one of them at every instant; the pre-flight aborts before any write on an unreadable file.
- **Concurrency**: the exclusive key lock excludes every key holder that can write (daemon evidence, CLI and GUI templates); the store locks serialize file writes, and the identity checks keep a swapped file as found. `migrate` without the key lock cannot write under a stale key (it fails to decrypt first).
- **Secrets**: no new log line or output field carries key bytes; `KeyLock` and reports contain no key.
- **Bounds**: probes and listings bounded (`MAX_KEY_PROBE_ENTRIES`, `MAX_ENROLLMENT_PROBE_ENTRIES`, existing evidence listing); bound reached = fail closed.
- **Latency**: no change on the auth path; the 30 s lock wait is start-time only and below `TimeoutStartSec=60`.

## 4. Findings

- F1 (accepted, documented): a root `soos-gui` session holds the shared key lock for its lifetime and blocks `rekey`; the hint names it.
- F2 (accepted): a daemon refusing to start on an unfinished rotation also stops presence and the companion features until `rekey` is re-run; this is the explicit fail-closed outcome and the error names the command.
- F3 (note for the ADR): ADR 2026-09-30 "Swap Protection Is `mlockall` Only" is amended, not replaced: page locking now also covers the two root CLIs through the safe wrapper; `LockedBuffer` stays unwired.

## 5. Verdict

VALIDATION_VERDICT: APPROVED
