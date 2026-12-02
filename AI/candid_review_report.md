# Candid Review Report

- **Date**: 2026-12-02
- **Target Branch**: `feat/store-key-sealing`
- **Base (merge-base)**: `f345d23`
- **Reviewed-Diff-Fingerprint**: `ef3b062c864d8e9b1ef2ae14813fdc2822c7aa454031c4f33414b63ccdcb3e7b`
- **Audited Files**: AI/ARCHITECTURE.md, AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md,
  AI/architect_spec_key_sealing.md, AI/walkthroughs/273_key_sealing.md,
  Docs/BIOMETRIC_STORE_CRATE.md, Docs/ENROLLMENT_CLI.md, Docs/EVIDENCE_STORE_CRATE.md,
  Docs/PACKAGING_AND_PROVISIONING.md, Docs/VISION_CRATE.md,
  crates/biometric-store/src/{crypto,error,keys,lib,rekey,sealing}.rs,
  crates/biometric-store/tests/{key_sealing_tests,systemd_creds_adapter_tests}.rs,
  crates/daemon/src/pipeline.rs, crates/daemon/tests/{key_sealing_guard_tests,systemd_hardening_tests}.rs,
  crates/enrollment-cli/src/{args,keys,lib,main,rekey,service}.rs,
  crates/enrollment-cli/tests/key_sealing_cli_tests.rs,
  crates/evidence-store/src/{lib,rekey}.rs, crates/gui/src/store_mode.rs,
  packaging/arch/soos.install, packaging/debian/postrm, packaging/rpm/soos.spec,
  packaging/soos-daemon.service, scripts/secret_scan.sh, scripts/uninstall.sh,
  tests/invariants/src/{key_sealing_contract,lib}.rs

## 1. Executive Summary

Security batch 17 part B (GitHub #501, parent #494): opt-in sealing of `master.key` and
`evidence.key` into `systemd-creds` credentials (`--with-key=host+tpm2 --tpm2-pcrs=`, named
`soos-<file>`), `soos-enroll keys seal --tpm2` / `keys unseal`, sealed-first key loading in the
daemon, the enrollment CLI and the GUI, rekey of a sealed store through a `RotationKeyCustody`
abstraction (staged `<key>.cred.next`), unit `DeviceAllow=/dev/tpmrm0 rw`, and purge/secret-scan
coverage. The review found no CRITICAL or MAJOR defect. Seal/unseal transitions keep at least
one readable copy of the key at every instant, every failure on a key-load path stops the key
holder (fail closed, PAM falls back to the password), and a sealed store never reaches the
minting path. Three MINOR items and two suggestions are listed below; none blocks the merge.
Build and tests were not run during the first review (owner RAM limit); `cargo fmt --all --check`
passes, and the developer gate plus CI are authoritative.

**Re-review (commit `7b11621` on top of the approved `5f206a0`).** The owner asked for MINOR 1 to
be fixed before the merge. The new commit only touches `crates/biometric-store/src/sealing.rs`,
two biometric-store test files (additions only) and `Docs/BIOMETRIC_STORE_CRATE.md`. MINOR 1 is
FIXED, MINOR 2 is FIXED, SUGGESTION 5 is DONE; MINOR 3 and SUGGESTION 4 are carried over
unchanged. The re-review found no new defect. `cargo test -p soos-biometric-store` (147 passed,
0 failed), `cargo clippy -p soos-biometric-store --all-targets -- -D warnings` and
`cargo fmt --all --check` pass; the KSL15 invariant needles (`.take(limit)`, `child.kill()`,
`Zeroizing`, no `unsafe`/logging) were checked by grep.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:

- Test files touched: `crates/biometric-store/tests/key_sealing_tests.rs` (new),
  `crates/biometric-store/tests/systemd_creds_adapter_tests.rs` (new),
  `crates/daemon/tests/key_sealing_guard_tests.rs` (new),
  `crates/enrollment-cli/tests/key_sealing_cli_tests.rs` (new),
  `tests/invariants/src/key_sealing_contract.rs` (new), `tests/invariants/src/lib.rs` (module
  registration only), `crates/daemon/tests/systemd_hardening_tests.rs` (modified).
- Removed/changed assertion lines (`^-` with assert/#[test]): none matched by the grep. A
  per-file listing of every removed line in the touched test files gives exactly one line:
  `node.starts_with("char-video4linux") || node.starts_with("/dev/video"),` in
  `test_unit_keeps_peer_proc_and_camera_access`, replaced by the same disjunction plus
  `|| v == "/dev/tpmrm0 rw"`. This is the OWNER-APPROVED amendment recorded as matrix row KSL19
  (decision Q1, 2026-12-02). It accepts exactly the full value `/dev/tpmrm0 rw` (not a prefix,
  not `/dev/tpm0`, not another access mode); every other allowance still fails, and the other
  checks of the test (no ProtectProc/ProcSubset, no PrivateDevices=yes, DevicePolicy=closed,
  camera group present) are unchanged. Justified.
- New escape hatches (`#[ignore]`, `cfg(any())`, `should_panic`, tolerance/epsilon): none.
- Inline `mod tests` changes: none.
- Other pre-existing unit-file tests (`systemd_test.rs`, `hardening_tests.rs`) use `contains`
  checks and are untouched.

- Re-review commit `7b11621`: `crates/biometric-store/tests/key_sealing_tests.rs` and
  `crates/biometric-store/tests/systemd_creds_adapter_tests.rs` gain three tests and lose no
  line (`git diff 5f206a0 7b11621 -- crates/biometric-store/tests` has no `-` line):
  `test_ksl10_runner_reads_into_one_preallocated_buffer` (capacity is exactly bound + 1 after a
  32-byte and a full-size read; fails against `read_to_end` into an empty `Vec`),
  `test_ksl10_runner_does_not_wait_for_a_grandchild_holding_the_output` (fails against the
  unbounded join: the old code returned `Ok` after 6 s), and
  `test_ksl8_undecryptable_staged_credential_names_the_file_and_the_remedy` (also asserts the
  staged file is kept). All three were observed red before the fix.

## 3. Deep Reasoning Audit

### Re-review of commit `7b11621`
- Finding 1: `read_output` allocates `vec![0u8; max_output + 1]` once inside `Zeroizing` and
  `read(2)`s straight into its unfilled tail through `Read::take(limit)`; there is no
  `read_to_end` probe buffer and no growth, so no stack or freed-heap copy of the key remains in
  user space. `truncate` never reallocates and zeroize 1.9 clears the full capacity, spare part
  included, on drop. Downstream: `unseal` moves the same buffer, `unseal_to_key` copies into a
  `Zeroizing` array. Scenario: 32-byte key, exact-bound output, bound + 1 flood (EPIPE after the
  pipe drop, refused as "output exceeds"), `EINTR` (retried), read error (buffer zeroized on the
  early return). PASS.
- Finding 2: the reader is detached and reports through a `sync_channel(1)`; after the child
  exits the caller waits at most the remaining deadline plus `OUTPUT_DRAIN_GRACE` (1 s) and then
  fails with `CredentialCommand` (fail closed). On a timeout kill the error is returned without
  waiting for the reader at all. A detached reader ends when the pipe closes, its buffer zeroized
  on drop; `send` to a dropped receiver is ignored. The writer join stays unbounded but cannot
  block: the input is at most a 16 KiB credential, below the pipe buffer. PASS.
- Finding 5: `read_staged_bytes` (resume path only) appends a hint naming `<key>.cred.next` to
  decryption and length errors; I/O and file-validation errors are unchanged, and
  `create_staged_bytes` verifies through the private `verify_staged_bytes` (no hint, the file
  is discarded there). Error variants and the rekey/seal protocols are unchanged; nothing is
  removed automatically. The hint tells the operator to re-run first (a transient TPM or
  `systemd-creds` failure) and warns that removal makes templates already re-encrypted with the
  staged key unreadable. PASS.
- No PAM file, no dependency, no `unsafe`, no logging; error texts hold only the program path,
  `io::ErrorKind`, sizes and the staged path. English only. PASS.


### Logic & Architecture
- Seal, plain path: key read through `open_key_for_rotation` (validated, handle kept), sealed,
  `<key>.cred.tmp` written `O_CREAT|O_EXCL|O_NOFOLLOW` 0600 and fsynced, read back through the
  same safe reader and decrypted, compared to the key, published with `link(2)` (never replaces),
  directory synced, then the plain key unlinked, directory synced and its inode overwritten.
  Crash at any point: before the link → plain only (tmp leftover destroyed on the next run);
  after the link → both forms → `KeySealIncomplete` for every holder; a re-run compares both and
  retires the plain key only on equality. PASS.
- Unseal is symmetric (`<key>.unseal.tmp` → `link` → retire credential); the incomplete state is
  resolved by either command only when both forms hold the same key. PASS.
- Sealed rotation: `SealedKeyCustody` refuses a plain key or plain `.next` next to the
  credential, stages `<key>.cred.next` exclusively with decrypt verification, commits with
  `rename` over `<key>.cred`; `rotation_pending` now also covers `<key>.cred.next`, so the daemon,
  the CLI and the GUI refuse to start during an unfinished sealed rotation (KSL8, KSL12). The part
  A protocol body of `rekey_*_store_with` is unchanged apart from the custody calls. PASS.
- Consumers: every production key load (`pipeline.rs` master and evidence, `service.rs`
  `open_store_for_write[_with]`, `build_full_service_with_notes`, `open_template_store_checked`,
  `open_evidence_store_for_migration`, `gui/store_mode.rs`) goes through
  `unseal_key_if_sealed` first. `EvidenceStore::open` has no production caller. PASS.
- Locking: `keys seal/unseal` take the exclusive key lock (daemon, enroll and GUI hold it
  shared) and check pending rotations of both keys before any change. PASS.

### PAM Concurrency & Deadlines
- `crates/pam` depends on neither store crate; the threads and child process of `run_bounded`
  live only in the daemon, the CLI and the GUI. No PAM file changed. PASS.
- Daemon start: at most two decrypts of at most 10 s each (20 s worst case) inside
  `TimeoutStartSec=60`. PASS.

### Panic Safety & Fail-Closed
- No `unwrap/expect/panic!/indexing` in the new production code (`unwrap_or(u64::MAX)` and
  `unwrap_or_else` only). Decrypt failure, wrong length, missing program, symlink, bad owner or
  mode, oversized credential, both forms present → error → daemon does not start → PAM password
  fallback; no path reaches `Allow`/`PAM_SUCCESS`. A sealed store returns before
  `refuse_mint_over_data`/`load_or_create`, so no plain key can be minted (asserted in KSL12).
  PASS.

### Test Integrity & Anti-Weakening
- See §2. New tests use an in-memory fake sealer whose blob embeds the name, so a wrong-name or
  skipped verification would fail; the corrupt-seal flag exercises the read-back mismatch; the
  daemon test uses a garbage credential and requires the start to fail with no plain key minted.
  The only pre-existing assertion change is the owner-approved KSL19 amendment. PASS.

### Memory, Bounds & Secrets
- Child: absolute path from `/usr/bin` or `/bin` only, argv only, `env_clear` plus fixed `PATH`
  and `LC_ALL=C`, stderr to null, stdout capped at 64 KiB + 1 (excess → error), 10 s kill
  deadline, stdin copy in `Zeroizing`, stdout returned in `Zeroizing`; error texts carry only the
  program path, `io::ErrorKind` or sizes. Credential file capped at 16 KiB, validated on the
  descriptor. Temp files 0600 `O_EXCL|O_NOFOLLOW`. No new `unsafe`; `#![forbid(unsafe_code)]`
  kept. PASS with MINOR 1 and 2 below.
- Unit: only `DeviceAllow=/dev/tpmrm0 rw` added; `DevicePolicy=closed`, `ProtectSystem=strict`,
  the inaccessible `io.systemd.Credentials` socket, `RestrictAddressFamilies=AF_UNIX`,
  `CapabilityBoundingSet` and `SystemCallFilter` unchanged, consistent with batch 15. Real-TPM
  behaviour under this sandbox is KSL18 (pending, owner hardware). PASS.
- Purge/scan: `uninstall.sh` and Debian `postrm` destroy `.cred`, `.cred.next`, `.cred.tmp` and
  `.unseal.tmp`; RPM/Arch hints and `secret_scan.sh` cover them. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml` or workflow change; script changes are list extensions only. PASS.

### English-Only Policy
- Code, comments, docs, walkthrough and ADR are in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR — FIXED in `7b11621`]** `crates/biometric-store/src/sealing.rs:442-447` — the reader reads the decrypted
  key into `Zeroizing::new(Vec::new())`. With zero capacity, `read_to_end` first uses std's
  32-byte stack probe buffer and then grows the `Vec` by reallocation; the probe buffer and the
  freed smaller allocations are not zeroized, leaving copies of the 32-byte key in the reader
  thread stack or freed heap of a root process. Suggested fix: pre-size the buffer
  (`Vec::with_capacity(max_output + 1)`), which avoids both the probe and the reallocation.
- **[MINOR — FIXED in `7b11621`]** `crates/biometric-store/src/sealing.rs:467-470` — after the deadline kill,
  `reader.join()` waits for EOF on the child's stdout; a grandchild inheriting that pipe would
  keep it open indefinitely. `systemd-creds` does not fork, so this is theoretical; consider
  documenting it or bounding the join.
- **[MINOR — open, carried over]** `crates/daemon/src/pipeline.rs:735-745` — with a sealed `master.key` and evidence
  enabled for the first time afterwards (no `evidence.key`, empty evidence directory), the daemon
  mints a plain `evidence.key` (still guarded by `refuse_mint_over_data`). Not a fail-open, but
  the store is then half sealed until `keys seal --tpm2` is re-run; worth a sentence in
  `Docs/PACKAGING_AND_PROVISIONING.md`.
- **[SUGGESTION — open, carried over]** `Docs/VISION_CRATE.md:167-173` — the CRR23 uniform-frame wording is unrelated
  to key sealing (documentation catch-up for #665); acceptable since KSL17 pins it, but out of
  scope.
- **[SUGGESTION — DONE in `7b11621`]** `crates/biometric-store/src/sealing.rs:857-877` — a crash during the write of
  a staged credential leaves an unreadable `.cred.next` that blocks the rotation until removed by
  hand (same as part A for `.next`); an operator hint in the error text would help.

## 5. Final Verdict

**VERDICT: APPROVED**
