# Candid Review Report

- **Date**: 2026-12-02
- **Target Branch**: `feat/store-key-protection`
- **Base (merge-base)**: `37e1ddf`
- **Reviewed-Diff-Fingerprint**: `eb8d12490acaa70409746dbfa3e1fa8ee57b3bfebb255369d0cf5aae20d73130`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/architect_spec_key_protection.md, AI/walkthroughs/269_key_protection.md, Docs/{BIOMETRIC_STORE_CRATE,ENROLLMENT_CLI,EVIDENCE_STORE_CRATE,MEMORY_PROTECTION_AND_SWAP,PACKAGING_AND_PROVISIONING}.md, crates/biometric-store/src/{crypto,error,keys,lib,rekey,store}.rs, crates/biometric-store/tests/key_rotation_tests.rs, crates/daemon/src/pipeline.rs, crates/daemon/tests/key_rotation_guard_tests.rs, crates/enrollment-cli/Cargo.toml, crates/enrollment-cli/src/{args,lib,main,memory,rekey,service}.rs, crates/enrollment-cli/tests/rekey_tests.rs, crates/evidence-store/src/{crypto,error,lib,rekey,store}.rs, crates/evidence-store/tests/key_rotation_tests.rs, crates/gui/src/store_mode.rs, packaging/arch/soos.install, packaging/debian/postrm, packaging/rpm/soos.spec, scripts/secret_scan.sh, scripts/uninstall.sh, tests/invariants/src/{key_protection_contract,lib}.rs

## 1. Executive Summary

Rebind after rebasing onto `origin/main` `37e1ddf` (adds only #664, batch 13: `crates/remote`
alerts and docs). The branch diff against the new base is identical to the approved diff at
`27bdeb2` on `ee96b13` (`506a57e3…`), ignoring context, hunk headers and blank-only lines; the
registers (`AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `tests/invariants/src/lib.rs`) only
gain this branch's entries, each once. #664 changed only an informational `scripts/setup.sh`
message (linger) and touched no purge list, packaging script or `scripts/secret_scan.sh`, so the
`*.key.next` purge and secret-scan changes are unaffected. `cargo fmt --all --check` passes. All
findings below are carried over unchanged.


Security batch 17 part A (GitHub #494; #635 XCRY-01, #572 PPHY-04, #501 BSTO-03 documentation
side). Reviewed the frozen patch (3716 lines, 41 files) and the surrounding code of every hunk:
the per-store crash-safe rotation (`rekey_template_store`, `rekey_snapshot_store`), the key lock
(`keys.rs`), the non-minting guards, the daemon/CLI/GUI wiring, page locking, purge lists and
the contract tests. The rotation never retires the old key before every file is verified under
the new one; every failure path keeps at least one key that decrypts each file; a staged key is
destroyed only when no file can be under it. No CRITICAL or MAJOR finding.

## 2. Test Changes

- Test files touched, all **added** (`git diff --name-status` shows `A`):
  `crates/biometric-store/tests/key_rotation_tests.rs`, `crates/daemon/tests/key_rotation_guard_tests.rs`,
  `crates/enrollment-cli/tests/rekey_tests.rs`, `crates/evidence-store/tests/key_rotation_tests.rs`,
  `tests/invariants/src/key_protection_contract.rs`. `tests/invariants/src/lib.rs` only gains the
  `mod key_protection_contract;` declaration (7 added lines, 0 removed).
- Removed/changed assertions (`^-` with assert/#[test]/proptest/should_panic): **none**.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): **none**.
- Inline `mod tests` changes: **none**. No pre-existing test file or inline test module changed;
  `system_onnxruntime_contract.rs` (SORT-S4) is not in the diff.
- KPR17 was written in this branch's red phase (`9fdbe8d`) and reworded in `76ce344`: the
  original required `load_or_create_for_store(` and forbade `MasterKey::load_or_create(` in
  `initialize_pipeline` and the CLI builders, which contradicts the pre-existing SORT-S4 contract
  (it requires the literal `MasterKey::load_or_create(` after the CPU-provider check). The new
  form asserts order lock < `refuse_mint_over_data(` < `MasterKey::load_or_create(`,
  `with_key_lock(` present, and two guards in the daemon (master + evidence key). The guard is
  semantically identical to `load_or_create_for_store` (which is exactly refuse + load), so the
  security property checked is unchanged and still fails against an unguarded implementation.
  Not a weakening of a pre-existing contract.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Crash at each step of the template rotation: before staging (nothing changed); after
  `create_staged_key` (`O_CREAT|O_EXCL|O_NOFOLLOW`, 0600, file + dir fsync) → re-run resumes the
  staged key; mid-rewrite (each file temp+fsync+identity-checked rename+dir fsync) → every file
  is under old or new, the re-run classifies new-first then old; after verify, before
  `rename(K.next, K)` → resume, all files `already_current`; after the rename → K = new, no
  staged file. PASS.
- File decrypting with neither key: pre-flight returns `RekeyUndecryptable` before any write; a
  staged key of a **fresh** run is shredded and unlinked (no file can be under a freshly
  generated key); a **resumed** staged key is kept (files may already be under it). PASS.
- Failure after rewrites (`Phase::Rewrite`) → `RekeyIncomplete`, both keys kept. PASS.
- Concurrent `migrate`: it does not take the key lock, but each template migration
  (read + write) and the whole evidence migration run under the store/base-dir lock, which the
  rotation holds for its whole pass; after the commit a stale key cannot decrypt, so it never
  writes. Pre-flight `LockTimeout` on a fresh run discards a staged key no file uses. PASS.
- Evidence daily counters are plaintext (not under the key), so they need no rotation. Frame
  and opaque snapshots both end in `.enc` and are listed. PASS.
- Daemon refuses to start with `<key>.next` (master, or evidence when enabled) and on
  `MissingKeyWithData`; PAM then cannot connect → `PAM_IGNORE`. PASS.
- Every `BiometricStore::new` outside tests (daemon, `open_store_for_write`,
  `build_full_service_with_notes`, GUI system store) takes the shared lock first and attaches
  it; the GUI dev store uses its own key. PASS.

### PAM Concurrency & Deadlines
- `crates/pam` is not touched. Daemon shared-lock wait 30 s < `TimeoutStartSec=60`; `rekey`
  takes the exclusive lock in one non-blocking attempt (exit 75). Shared holders never conflict;
  no process takes both. No deadlock path found. PASS.

### Panic Safety & Fail-Closed
- No `unwrap`/`expect`/indexing in the new production code (`unwrap_or(u64::MAX)` and
  `unwrap_or_else` only). `store_may_hold_*` treats unreadable/bound-reached/non-dir as "data
  present" (no minting). PASS.

### Test Integrity & Anti-Weakening
- See §2. KPR1–KPR14 exercise real rotation, resume, undecryptable refusal, symlinked staged
  key, lock contention and daemon refusal; they fail against a no-op or a mint-anyway
  implementation. PASS.

### Memory, Bounds & Secrets
- Keys are `MasterKey` (`Zeroize`, `ZeroizeOnDrop`), plaintexts `Zeroizing`, `to_cbor` returns
  `Zeroizing`. Errors and summaries carry paths and counts only. Directory listings bounded
  (65,536). Lock file: `O_NOFOLLOW|O_CLOEXEC|O_NONBLOCK`, 0600, validated on the descriptor
  (regular, owner root/euid, no group/other bits), never written. Old key overwrite is best
  effort and documented as such. `mlockall` via `nix::sys::mman` only; no new `unsafe`
  (`#![forbid(unsafe_code)]` untouched). Purge lists and `secret_scan.sh` cover `*.key.next`.
  `ReadWritePaths=/var/lib/soos` covers `.keys.lock` and the staged keys. PASS.

### Supply Chain & Automation
- Only change: `nix` feature `mman` in `soos-enrollment-cli` (workspace crate already in use).
  No new dependency, no CI change. PASS.

### English-Only Policy
- All code, comments, docs and messages in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/biometric-store/src/rekey.rs` (commit step) and
  `crates/evidence-store/src/rekey.rs` (same) — if `sync_parent_dir` fails after the successful
  `rename(K.next, K)`, the function returns an error although the rotation is committed, and the
  best-effort overwrite of the old key inode is skipped. No data loss (all files are under the
  committed key, a re-run starts a fresh rotation), but the summary reports a failure. Optional:
  attempt the overwrite before propagating the sync error, or report "committed, directory sync
  failed".
- **[SUGGESTION]** `crates/enrollment-cli/src/memory.rs` — `MCL_FUTURE` in an environment where
  `mlockall` succeeds under a small `RLIMIT_MEMLOCK` without `CAP_IPC_LOCK` can make later large
  allocations (ONNX models) fail. Same pattern as the daemon (precedent, ADR "Swap Protection Is
  `mlockall` Only"); root normally holds `CAP_IPC_LOCK`. Keep in mind if Docker PAM matrix runs
  show allocation failures.

## 5. Final Verdict

**VERDICT: APPROVED**
