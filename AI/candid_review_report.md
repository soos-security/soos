# Candid Review Report

- **Date**: 2026-12-29
- **Target Branch**: `fix/provision-key-sealed-store`
- **Base (merge-base)**: `1697fd6e`
- **Reviewed-Diff-Fingerprint**: `01916516e1ae8192cdbe987dc57065fdcfacb6245fc9a4463f69b876a9a5a189`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/518_provision_key_sealed_store.md`, `Docs/BIOMETRIC_STORE_CRATE.md`, `Docs/NIXOS.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `crates/biometric-store/src/error.rs`, `crates/biometric-store/tests/key_sealing_tests.rs`, `packaging/rpm/soos.spec`, `scripts/install.sh`, `scripts/provision_master_key.sh`, `scripts/setup.sh`, `tests/invariants/src/key_sealing_contract.rs`, `tests/invariants/src/quality_followups.rs`, `tests/invariants/src/setup_contract.rs`

## 1. Executive Summary

The change does what GitHub #933 asks. In every attempt below, the helper never created a plain key
beside a sealed or staged form, nor over a template in `<state dir>/biometrics`, and it still created
the first key of an empty host. No CRITICAL or MAJOR finding. Three MINOR findings (two test gaps
against the wording of the matrix, one undocumented limit) and four suggestions.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Test files touched: `crates/biometric-store/tests/key_sealing_tests.rs`,
  `tests/invariants/src/key_sealing_contract.rs`, `tests/invariants/src/quality_followups.rs`,
  `tests/invariants/src/setup_contract.rs`.
- Removed or changed assertions: none. The only removed line in a test file is an import that was
  widened (`use crate::remote_companion_contract::read;`).
- New escape hatches (`#[ignore]`, `should_panic`, tolerances): none. KSL21 skips the two permission
  cases when the test runs as root, which reads every directory; the skip is explained in the test.
- New tests: KSL20 to KSL27.

## 3. Deep Reasoning Audit

### Logic & Architecture

Attempted with the real helper on temporary directories:

- Sealed, staged, dangling link, and a directory named `master.key.cred`: no key, exit 0. PASS
- Odd names: `-x y.cbor.enc` counts as a template; hidden and `.cbor.enc.tmp` entries do not; a
  directory named `1.cbor.enc` next to a real template does not hide it. PASS
- State directory reached through a symbolic link, absent state directory, 12,000 entries. PASS
- Eight helpers at once: one key, seven "appeared concurrently". PASS
- 200 runs against a simulated seal (credential linked, then plain file removed): no failure and no
  stray key. By reading, unseal and both rotation commits also leave no gap, because the new form is
  published before the old one is removed and `ln` never replaces a file. PASS
- Same checks under a French locale: the report text is a fixed string of the script. PASS
- `install.sh` and the parsed report: it always runs the helper of its own checkout, so an older helper
  cannot answer; KSL23 fails if the wording changes on one side only. A failing helper stops the run
  with its own exit code and journals nothing. An interrupt right after the key is published leaves the
  key without a journal entry (reproduced; stated in section 4 of the walkthrough). PASS
- First install: Debian, RPM, Arch, `install.sh` (and so `setup.sh`) create an empty `biometrics`
  before the helper, the NixOS module does the same in `ExecStartPre`; the key is created. The Docker
  package tests remove their template before they delete the key and reinstall, so they still expect
  the right result (read, not run). PASS
- `setup.sh`: a host with both forms and a stopped daemon is not "up to date", because the unit must be
  active; a staged credential alone and a dangling credential link are not a key. PASS
- RPM: an upgrade from a `%ghost` build still restores the copy, a sealed store keeps the copy aside, a
  store with a stray plain key ends with equal files and the copy removed. PASS
- `[pipeline] biometrics_dir` set to another directory: FINDING M3.

### PAM Concurrency & Deadlines

No PAM code in the diff. PASS

### Panic Safety & Fail-Closed

Only error texts change in Rust. Without a key the daemon refuses to start and PAM falls back to the
password. No path leads to `Allow`. PASS

### Test Integrity & Anti-Weakening

- The new invariant tests were run against the files of `origin/main`: KSL20, 21, 23, 24, 25 and 26
  fail, KSL22 passes, as the walkthrough says. KSL27 was not run against the old texts.
- Sixteen wrong versions of the scripts were bound over the real ones in a sandbox (tree unchanged).
  Thirteen are caught. Three survive: FINDINGS M1 and M2, and suggestion S4.

### Memory, Bounds & Secrets

The key is still `0600` from inception and published with a hard link. Reports and errors hold paths
only. PASS

### Supply Chain & Automation

No dependency or workflow change. `bash -n` passes on both installers and `busybox sh -n` on the
helper. PASS

### Error Texts

Followed literally as a tired administrator: both texts name the two files and tell to delete neither;
`keys seal` and `keys unseal` change nothing when the keys differ; the repair moves the plain file and
moves it back on failure. With the plain file away the credential still blocks any new key. No step
destroys the real key. PASS

### English-Only Policy

PASS

## 4. Detailed Findings & Action Items

- **[MINOR]** M1 `tests/invariants/src/key_sealing_contract.rs` (KSL22) — the only linked template
  points to nothing, so removing `&& [ ! -L "${entry}" ]` from `scripts/provision_master_key.sh:95`
  passes every KSL2x test. A link to an existing file would then block the first key, unlike
  `store_may_hold_templates`. Point the link to an existing file.
- **[MINOR]** M2 `tests/invariants/src/key_sealing_contract.rs` (KSL21) — only a dangling `biometrics`
  link is tested, while the matrix says "a biometrics directory that is a link". Removing
  `[ -L "${dir}" ]` at `scripts/provision_master_key.sh:91` passes every KSL2x test. Add a link to an
  existing empty directory.
- **[MINOR]** M3 `scripts/provision_master_key.sh:87` — the helper looks only at
  `<state dir>/biometrics`. With `biometrics_dir` set elsewhere in `daemon.toml`, the default key path
  and a lost key, it still creates a key and the daemon starts with one that decrypts nothing. This is
  the behaviour before the change and the issue asks for this directory only, but neither the ADR nor
  the limits of the walkthrough say it. State the limit.
- **[SUGGESTION]** S1 `scripts/provision_master_key.sh:104` — "purge the store" is also printed when
  the directory merely cannot be read, and when an RPM copy `.master.key.upgrade` still holds the key
  that `%posttrans` is about to restore. Say to check these two first.
- **[SUGGESTION]** S2 `scripts/provision_master_key.sh:79` — with a staged form and no current key, the
  daemon answers `KeyRotationInProgress` and `soos-enroll rekey` skips the store ("no master key"). The
  line reads as normal; a warning would fit better.
- **[SUGGESTION]** S3 `Docs/PACKAGING_AND_PROVISIONING.md` section 7.3.1 — a downgrade to an older
  package runs the older helper and creates the stray key again; one sentence would help. The section
  also does not say what to do when face unlock still fails after the file was moved back.
- **[SUGGESTION]** S4 `packaging/rpm/soos.spec:331` — the two `-L` tests are not covered by KSL24.

Not checked: a real dpkg, rpm or pacman transaction, `systemd-creds` or a TPM2, NixOS, the Docker tests,
ShellCheck (not installed here), and the full workspace gate. Only the KSL tests of both crates and the
related invariant groups were run, and they pass.

## 5. Final Verdict

**VERDICT: APPROVED**

## 6. Second Independent Review

- **Second-Review-Fingerprint**: `01916516e1ae8192cdbe987dc57065fdcfacb6245fc9a4463f69b876a9a5a189`

The reader coordinates this work and wrote the brief of the change, not its code; it knows nothing of the first
reader's notes. It read the production diff and the documents, and ran the real helper as a normal user on fourteen
temporary state directories.

Scenarios attempted:

- Helper, key created (32 bytes, mode 0600): empty state directory, empty `biometrics`, a foreign file, a directory
  named like a template, a hidden temporary template, a French locale.
- Helper, no key and exit status 0: `.cred`, `.cred.next`, `.next`, a dangling `.cred` link, a template, `biometrics`
  that cannot be listed, that can be listed but not entered, or that is a symbolic link.
- `install.sh`: under `set -euo pipefail` a failing helper still stops the run. The journal entry depends on the text
  "master key generated at", which only the branch that published the key prints, in no locale-dependent form. A key
  that appeared meanwhile or existed before is never journaled. The former code journaled the path before the helper
  ran, so a run on a sealed host could announce a plain key.
- `setup.sh`: a sealed key counts as present; a dangling credential does not, and only makes the system phase run.
- RPM: an old plain copy is not restored beside a sealed key. Beside `.next` alone it still is, which is right: the
  current key and its staged successor are the state a rotation resumes from.
- Messages: `KeySealIncomplete` names both files, forbids deleting either and names commands that compare them.
  Following `SealedKeyMismatch` step by step never deletes a file.
- Tests: only an import line of an existing test module changed.

Findings:

- **[MINOR]** `crates/biometric-store/src/error.rs:127`, `Docs/PACKAGING_AND_PROVISIONING.md` 7.3.1: when the plain
  file turns out to be the real key, "move the file back" returns to the state with both files, in which the daemon
  still refuses to start. The text does not say that the credential is then the one to move aside. Nothing is lost.
- **[MINOR]** `scripts/provision_master_key.sh:86`: the helper looks for templates in the state directory only. With
  `[pipeline] biometrics_dir` relocated and the key lost, it still creates a key; the only effect is that the daemon
  does not report the missing key.

**SECOND_VERDICT: APPROVED**
