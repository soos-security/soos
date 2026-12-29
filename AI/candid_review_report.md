# Candid Review Report

- **Date**: 2026-12-29
- **Target Branch**: `fix/enroll-store-paths`
- **Base (merge-base)**: `d53e09d8`
- **Reviewed-Diff-Fingerprint**: `25fd35efae8c0ad3f65caf52ae373a2ef20636f266a6a3406f1ac13ef35181c7`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/515_enroll_store_paths.md`, `Docs/BIOMETRIC_STORE_CRATE.md`, `Docs/ENROLLMENT_CLI.md`, `Docs/EVIDENCE_STORE_CRATE.md`, `crates/biometric-store/{src/error.rs,src/lib.rs,src/rekey.rs,tests/key_rotation_tests.rs}`, `crates/camera-v4l/{src/daemon_config.rs,tests/daemon_store_paths_tests.rs}`, `crates/daemon/tests/it/config_tests.rs`, `crates/enrollment-cli/src/{args,error,keys,lib,main,rekey,service,store_paths}.rs`, `crates/enrollment-cli/tests/{key_sealing_cli_tests,store_paths_tests}.rs`, `crates/evidence-store/{src/error.rs,src/lib.rs,src/rekey.rs,tests/key_rotation_tests.rs}`

## 1. Executive Summary

Third pass, after `main` (`d53e09d8`) was merged: the added and removed lines are identical to those reviewed at
`0161c8fe`, and the setup change of `main` touches no `soos-enroll` call, store path or key; nothing was built again.

Second round by the first reader, on the complete diff after commit `0161c8fe`. The five findings of the
previous round are closed; the two that lost data were reproduced again and now change nothing. No run was
found that replaces a key while the configured stores still need it, except with one contrived name for the
evidence key (MINOR). The documented ways out were run with the real binary in a private mount namespace.
Two MINOR findings remain; neither blocks.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Removed or changed assertions: none. New `#[ignore]` or tolerance: none.
- Lines removed from test files that exist on the base: three `use` lists, extended with new imports.
- `test_ksl14_seal_unseal_store_build_and_rekey_on_a_sealed_store`: nine lines added to its setup (one
  snapshot stored), no assertion touched. Matches walkthrough 515 section 3.
- New: ESP1 to ESP13 and ESP15 to ESP17.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Findings of the previous round:
  - one key file for both stores: refused, key bytes unchanged. CLOSED
  - store under `/srv`: the error names the key and the file; the bind mount works. CLOSED
  - claims about what the CLI refuses: now limited to the four keys and their tables. CLOSED
  - symbolic-link partition beside a real one: refused with `--allow-empty evidence` too. CLOSED
  - ESP10 and `migrate`: both builders run on relocated stores. CLOSED
- Key comparison: same path, hard link, credential link, link in a parent directory, link loop, evidence key
  named like the staged file of the other key. PASS; temporary names are not compared. **FINDING (MINOR)**
- `keys seal` and `keys unseal` with one path under two spellings: sealed once, restored byte for byte. PASS
- Sealed shared key with an unfinished rotation: no documented way out. **FINDING (MINOR)**
- Newly refused without any loss before: one path for both keys while no key exists yet ("nothing to rotate"
  before, an error now). Documented, with a way out. Accepted.
- Bind mount missing or already removed: the empty directory is refused, key kept. PASS
- CLI and daemon reading of `daemon.toml`: same reader, same defaults, equality test run. PASS

### PAM Concurrency & Deadlines
No file of `crates/pam` changes. PASS

### Panic Safety & Fail-Closed
No `unwrap`, `expect` or indexing in the new production code. A comparison that fails is a refusal. PASS

### Test Integrity & Anti-Weakening
ESP15 to ESP17 compare file contents before and after, so they fail if the guards are absent (by reading).
The second check before the commit still has no test, as the walkthrough says. PASS

### Memory, Bounds & Secrets
Messages carry paths only. The new directory walk is bounded by `MAX_KEY_PROBE_ENTRIES` inside the
partitions. Comparison uses metadata only and never reads a key. PASS

### Supply Chain & Automation
No dependency, workflow or script change. PASS

### English-Only Policy
PASS

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/enrollment-cli/src/keys.rs`, `key_files` — the temporary files of the sealing
  (`<key>.cred.tmp`, `<key>.unseal.tmp`) are not compared, although the comment says "every file that a
  command may read, replace or overwrite". With `master_key_path = ".../m.key"` and an evidence key named
  `.../m.key.cred.tmp`, `keys seal` destroys the evidence key as a leftover and reports `no_key`
  (reproduced). Nobody would choose this name by accident, hence MINOR. Add both names to the list, or
  correct the comment.
- **[MINOR]** `Docs/ENROLLMENT_CLI.md`, "Separate Key Files" — a sealed key used by both stores whose rotation
  was interrupted (possible with the previous version and both key options) has no documented way out:
  `rekey` refuses the shared key, and `keys unseal`, the first documented step, refuses the unfinished
  rotation and says to run `rekey` (reproduced). Nothing is lost. Document copying the `.cred` file, under the
  same file name, into another directory (the credential embeds that name).

Checks run: all tests of `soos-biometric-store`, `soos-evidence-store` and `soos-enrollment-cli`; ESP6 of
`soos-camera-v4l` and `soos-daemon`. With the real binary, on scratch directories mounted over the system
paths in a private namespace: the refusals, the key copy, two rotations through the bind mount, `list`.
Not run: clippy, the full workspace gate, a real TPM2, an installed system, the race before the commit, the
mutation of each guard, the way out proposed in the second finding.

## 5. Final Verdict

**VERDICT: APPROVED**

## 6. Second Independent Review

- **Second-Review-Fingerprint**: `25fd35efae8c0ad3f65caf52ae373a2ef20636f266a6a3406f1ac13ef35181c7`

The reader coordinates this work and set two of its rules (refuse by default, one confirmation per store). It wrote
none of the production code, only the nine setup lines of KSL14. For an earlier fingerprint this reader approved and
missed the shared key file that the first reader found; it knows that finding, and nothing of the first reader's notes
on this fingerprint. This pass is a reading of the production diff, the tests and the documents; nothing was executed.

Scenarios attempted:

- One key file for both stores: equal paths, one directory reached by two names, a hard link, a symbolic link, the
  credential or the staged form of one key named as the other key. `rekey` refuses each before the first store is
  touched, and refuses when a file cannot be examined. No option reaches past that check.
- `keys seal` and `keys unseal`: linked files are refused because the retired inode is overwritten; one path given
  twice only repeats a finished step.
- Relocated store, key at its default path, no option: the relocated directory is the one rotated. With a wrong option,
  a missing or empty directory is refused before a key is staged.
- One store refused after the other changed: shared key, linked snapshot and empty store are all checked before the
  first rotation.
- Foreign files only, a directory named like a template, a symbolic link as the store, more entries than the probe
  bound: the probe answers "may hold" and the rotation itself then refuses; a key staged by this run is discarded.
- A date partition or a snapshot that is a symbolic link: refused by name. A template that is a link is listed by its
  name, cannot be read, and stops the rotation.
- Interrupted rotation over an empty store: both keys kept.
- Unreadable, malformed or mistyped `daemon.toml`, empty or relative path: an error that names the setting, never the
  default path. Only a missing file gives the defaults.
- KSL14 and the other existing tests: setup lines, imports and one comment changed; no assertion removed or changed.
- Messages and summaries carry paths and counts only.

After the merge of main at `d53e09d8`: the 2061 added and removed lines are the ones read before (compared line by line),
and nothing that main brought names a store path or calls `soos-enroll`.

No finding.

Limits accepted as documented: a store under `/srv` or `/mnt` works for the daemon and is refused by the CLI; a daemon
started with `--config` on another file is not followed; not tested on an installed system.

**SECOND_VERDICT: APPROVED**
