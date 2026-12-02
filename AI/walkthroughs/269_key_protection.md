# Walkthrough 269 — Key Rotation, No Silent Key Minting and Root CLI Page Locking

- **Date**: 2026-12-02
- **Issue**: GitHub #494 (security review 2026-11-10, batch 17; tracking #477); findings #635
  `XCRY-01` and #572 `PPHY-04` fixed, #501 `BSTO-03` fixed on the documentation side only (the
  opt-in TPM sealing is a follow-up). No backlog id — **Branch**: `feat/store-key-protection`
- **Spec**: `AI/architect_spec_key_protection.md`; plan gate `AI/plan_evaluator_report.md`
  (APPROVED)
- **Matrix criteria**: KPR1–KPR19 (new, component `key-protection`)
- **ADR**: "[2026-12-02] Key Rotation, No Silent Key Minting and Root CLI Page Locking"

## 1. Context

The review found that the two long-lived keys of the system (`/var/lib/soos/master.key` for
templates, `/var/lib/soos/evidence.key` for intrusion snapshots) had no rotation path. One key
covers every user, so deleting one user can never be crypto-erased while others stay enrolled,
and a key exposed once keeps decrypting everything written afterwards (#635). A deleted key was
also re-minted silently at the next daemon start. The memory-protection page named hibernation
as a threat without saying that `mlockall` does not cover it, and the root CLIs that hold the
key did not lock their memory at all (#572). The documentation and the `delete` message did not
say that encryption at rest protects nothing once the disk or a backup is read, because the key
sits next to the data (#501).

## 2. Owner Decisions (2026-12-02)

- **D1**: seal the keys at rest with `systemd-creds --with-key=host+tpm2`, no PCR binding, as an
  explicit opt-in (`soos-enroll keys seal --tpm2` / `keys unseal`); plain files stay the
  default. Delivered in a follow-up PR; #501 stays open until then.
- **D2**: `delete` only suggests `rekey` (it runs from the GUI while the daemon is up).
- **D3**: this branch delivers everything that does not depend on D1, with the plug-in points
  for the sealing.

## 3. Tests First (Red)

| Rows | Suite | Red reason |
|---|---|---|
| KPR1–KPR6 | `crates/biometric-store/tests/key_rotation_tests.rs` | `rekey_template_store`, `KeyLock`, `load_or_create_for_store` and the new error variants did not exist |
| KPR7–KPR10 | `crates/evidence-store/tests/key_rotation_tests.rs` | `rekey_snapshot_store`, `load_or_create_for_store` missing |
| KPR11–KPR13 | `crates/enrollment-cli/tests/rekey_tests.rs` | `run_rekey`, `open_store_for_write`, `DELETE_SUCCESS_MESSAGE`, memory warning missing |
| KPR14 | `crates/daemon/tests/key_rotation_guard_tests.rs` | the daemon minted keys and took no lock |
| KPR15–KPR19 | `tests/invariants/src/key_protection_contract.rs` | docs, wiring, purge lists and ADR missing |

Every red failure was a missing specified API or a missing document line; no existing test was
changed. During the green phase, the first version of KPR17 (written in this branch) forbade the
literal `MasterKey::load_or_create(` in `initialize_pipeline` and `build_full_service_with_notes`,
which contradicts the existing contract SORT-S4 (`system_onnxruntime_contract`: that call must
follow the ONNX Runtime provider check). SORT-S4 was left untouched; the production code now calls
the explicit guard `MasterKey::refuse_mint_over_data` right before `load_or_create`, and KPR17
was corrected to assert the stricter order "shared key lock, then guard, then load, lock kept
with the store" in all three builders.

## 4. Audit Constraints (Phase 3, CLEARED)

1. No `unwrap`/`expect`/`panic` in the new production code; every error is typed.
2. No key byte in any error, log line, `Debug` output or summary (`KeyLock` debug prints
   `KeyLock`, reports carry counts, errors carry paths).
3. Every file created with `O_CREAT | O_EXCL` (staged key, temporary files) or validated on the
   open descriptor (lock file: `O_NOFOLLOW`, regular, owner root or euid, no group/other bit);
   symlinks never followed.
4. Listings and probes bounded (`MAX_ENROLLMENT_PROBE_ENTRIES`, `MAX_KEY_PROBE_ENTRIES`); a
   reached bound fails closed.
5. Plaintext in `Zeroizing` buffers; keys `ZeroizeOnDrop`.
6. The old key stays on disk until every file is verified under the new one; the staged key of a
   refused pre-flight is destroyed, a resumed staged key is never removed.
7. `#![forbid(unsafe_code)]` kept: `mlockall` through `nix::sys::mman`.
8. No new path can make PAM succeed: every error stops the daemon start or a CLI command.

## 5. Implementation

- **`soos-biometric-store`**: `keys.rs` (`KeyLock` shared/exclusive `flock` on
  `<key dir>/.keys.lock`, `key_lock_path`, `staged_key_path`, `rotation_pending`); `rekey.rs`
  (`rekey_template_store`, `KeyRotationReport`); `crypto.rs` (`load_or_create_for_store`, the
  rotation open with a retained handle, staged-key creation, one shared descriptor validation);
  `store.rs` (`with_key_lock`, bounded `store_may_hold_templates`); new error variants
  `MissingKeyWithData`, `KeyRotationInProgress`, `KeyInUse`, `RekeyUndecryptable`,
  `RekeyIncomplete`.
- **`soos-evidence-store`**: `rekey.rs` (`rekey_snapshot_store`: each resealed snapshot is read
  back and decrypted under the new key before its rename), `load_or_create_for_store`,
  `EvidenceStore::open` no longer mints over snapshots, the same error variants (without
  `KeyInUse`).
- **`soos-enrollment-cli`**: `rekey` subcommand (`run_rekey`, exit 75 with the stop/start
  commands while a key holder runs, counts-only summary, reminder about earlier backups);
  `open_store_for_write` (shared key lock before the key, refuse an unfinished rotation, no
  minting) used by both store builders; `DELETE_SUCCESS_MESSAGE`; `memory` module with the
  safe `mlockall` called for every subcommand after the root check.
- **`soos-gui`**: the system store takes the key lock, refuses an unfinished rotation, never
  mints over templates and, as root, locks its memory.
- **`soos-daemon`**: `acquire_daemon_key_lock` (shared lock within `DAEMON_KEY_LOCK_WAIT` = 30 s,
  refuse a staged key) before `load_or_create_for_store` for both keys; the lock lives as long
  as the template store.
- **Scripts and packaging**: purge lists, removal hints and the secret scan cover
  `*.key.next`. The daemon unit is unchanged (`ReadWritePaths=/var/lib/soos`).
- **Docs**: "What encryption at rest does not protect" in the biometric store, evidence store
  and packaging pages; `soos-enroll rekey` reference and the all-or-nothing erasure scope in
  `Docs/ENROLLMENT_CLI.md`; the hibernation sentence and the root CLI layer in
  `Docs/MEMORY_PROTECTION_AND_SWAP.md`.

## 6. Residuals

- Without full-disk encryption the keys are read together with the data from a disk, image or
  backup; the TPM sealing of D1 narrows this for opted-in hosts (follow-up).
- A backup taken before a rotation stays decryptable with the old key it holds.
- Hibernation images contain locked pages: encrypted swap/resume or no hibernation is required.
- A root `soos-gui` session holds the key lock and blocks `rekey` until it is closed.

## 7. Verification

Scoped gates on the changed crates (`--all-features`): `cargo test` and `cargo clippy -D
warnings` for `soos-biometric-store`, `soos-evidence-store`, `soos-enrollment-cli`, `soos-gui`,
`soos-daemon`; `cargo test -p soos-invariants`; `cargo fmt --all --check`.
