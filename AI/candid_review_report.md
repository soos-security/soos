# Candid Review Report

- **Date**: 2026-12-18
- **Target Branch**: `feat/setup-pam-activation`
- **Base (merge-base)**: `54c66dc8`
- **Reviewed-Diff-Fingerprint**: `b11c46a1034f4c0e1cc4dd14c6bd5ff3ec0b9e8191d94d71f0173973ef1bc92b`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/431_setup_pam_activation.md`, `Docs/DISTRIBUTION_DEPLOYMENT.md`,
  `Docs/PACKAGING_AND_PROVISIONING.md`, `README.md`, `scripts/pam_activate.sh` (new),
  `scripts/setup.sh`, `tests/invariants/src/setup_contract.rs`

## 1. Executive Summary

This is the second review of the default PAM activation (GitHub #707). The first review asked
for changes, with one MAJOR finding on the Debian rollback and four MINOR findings. Commit
`a6106b89` addresses all of them:

- **Debian.** The rollback now runs `pam-auth-update --package --remove` before the byte
  restore. It removes only `soos` when the notification profile was already on, and it deletes
  any `common-*` file the tool created. A failed removal is reported as INCOMPLETE (exit 4).
- **Debian, customised stack.** When `pam-auth-update` leaves a customised stack unchanged, the
  helper removes the selection the tool recorded and reports a skip.
- **Fedora.** The rollback restores `authselect.previous` from the private copy, or removes it
  when this step created it.
- **Arch.** The backup flag is now set before the write, and only a backup that holds the
  private copy, or a prefix of it, is removed.
- **Exit codes.** A failed enrollment keeps exit 3 over exit 6.

The Arch, Fedora and setup behaviour accepted in the first review is unchanged. No CRITICAL or
MAJOR finding remains.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- **SET2, SET3, SET47, SPS4, SPS5, SPS8 and SPS10.** These changes are the same as in the first
  review and were justified there:
  - SET2 now skips the word `pam`, which is also the phase name.
  - SET3 changed only its doc comment, plus three tools added to `SAFE_TOOLS`. Its banned
    needles are unchanged.
  - SET47 adds `pam` to the allow-list.
  - The SPS changes migrate the wording of the not-activated summary and plan lines.
- **SPA2.** This test was added on this branch. Two of its needles now name the new constant:
  `/etc` became `${PAM_TOOL_SYSCONFDIR}`. A new needle pins `readonly PAM_TOOL_SYSCONFDIR="/etc"`,
  so the contract is unchanged.
- **`ActivateDir` harness.** The harness now rewrites that constant only in its scratch copy of
  the helper, so the Debian and Fedora paths can run under a temporary directory.
- **SPA9.** The traceability list gains SPA10 to SPA12.
- **New tests SPA10, SPA11 and SPA12.** They use stub `pam-auth-update` and `authselect` tools
  and assert:
  - the exact tool call log;
  - the exit codes 0, 1, 3 and 4;
  - the bytes restored;
  - that a created file is removed;
  - that the record file is restored or removed;
  - the exit-code precedence.

  Each would fail against the implementation from the first review.
- No `#[ignore]`, tolerance or escape hatch was added.

## 3. Deep Reasoning Audit

### Logic & Architecture

**Debian**

- **Rollback order.** The rollback runs `--remove` first, then the byte restore, then a `cmp`
  check of every file.
  - **Scenario:** the post-check fails after a successful `--enable`.
  - **Result:** both the tool selection and the bytes are back, as SPA10 shows. PASS.
- **Notification profile already on.** When the probe reported `notify-only`, `DEBIAN_REMOVE`
  is only `soos`, so the profile that was already enabled is kept. Covered by SPA10. PASS.
- **Customised stack refused.** `debian_unchanged` runs after `--enable`, then `--remove`, then
  `debian_unchanged` again, and the result is a skip (exit 3) with no file changed. PASS.
- **File created by the tool.** A `common-*` file that did not exist before is deleted only if
  it is a regular file and not a link. PASS.

**Fedora**

- `RECORD_WRITTEN` is set before `atomic_replace`.
- If the rename did not happen, the restore rewrites the same original bytes, or removes a file
  that does not exist. Both are harmless.
- The original record is copied with `cp -p`, so the restore keeps its mode. PASS.

**Arch**

- `BACKUP_CREATED` is set before the write that uses `set -C`.
- **Scenario:** a foreign backup appears between the check and the write.
  - `set -C` refuses to overwrite it.
  - The restore removes a backup only when it is byte-identical to a prefix of the private
    copy.
  - A foreign file is therefore kept, and is lost only if it happens to be such a prefix. A
    zero-byte file counts as one, so a zero-byte foreign backup would be removed, which is
    harmless.
- If `stat` fails, `cmp` fails too, and the backup is kept, which fails safe. PASS.

**setup.sh exit codes**

`finish_pam_failed` keeps exit 3 when the enrollment failed. The help text documents this, and
SPA12 covers it. PASS.

### PAM Concurrency & Deadlines

There is no change to `crates/pam`. Every new tool call goes through `bounded`, with a 60 s
limit plus `--kill-after`. PASS.

### Panic Safety & Fail-Closed

- The password rule is still checked before and after the edit.
- Every failure path either restores and verifies, or exits 4 with exact manual steps. The
  Debian steps now include `--remove`.
- No path reports `done` without the post-check. PASS.

### Test Integrity & Anti-Weakening

- The changes are listed and justified in section 2.
- Test runs:

  | Command | Passed |
  |---|---|
  | `cargo test --locked -p soos-invariants --all-features --lib setup` | 202 (includes SPA10 to SPA12) |
  | `... --lib pam` | 119 |

PASS.

### Memory, Bounds & Secrets

There is no new unbounded read. `head -c` in the prefix check is limited to the size of the
backup. No secret is involved. PASS.

### Supply Chain & Automation

There is no dependency or CI change, and no `eval`. PASS.

### English-Only Policy

The `candid_review.sh` English audit passes, and a manual scan of the new lines found nothing.
PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `scripts/pam_activate.sh`, Debian skip path: the signal traps are cleared before
  `debian_remove`.
  - If a signal arrives during that removal, the files are already unchanged.
  - The selection `pam-auth-update` recorded may still list soos.
  - The run stops with an interrupt instead of a skip.
  - Suggested fix: keep the traps armed until the removal returns.
- **[SUGGESTION]** On Arch, the restore removes a foreign `.soos-backup` that appeared during
  the step if it is a byte prefix of the private copy. This needs a race in `/etc/pam.d`, a
  root-only directory, and it is harmless.

## 5. Final Verdict

**VERDICT: APPROVED**
