# Candid Review Report

- **Date**: 2026-12-18
- **Target Branch**: `feat/hwkey-gui-row`
- **Base (merge-base)**: `c3b00c45`
- **Reviewed-Diff-Fingerprint**: `1ee49da67671c4d72234ffbd8c5fa87c7f262ca80d53e06bb1cc32fd2a7e96ed`
- **Audited Files**: AI/DECISIONS.md AI/VERIFICATION_MATRIX.md AI/walkthroughs/441_hwkey_gui_row_and_setup_minors.md Docs/DAEMON.md Docs/GUI_APPLICATION.md Docs/PACKAGING_AND_PROVISIONING.md Docs/SETUP_TUI_CRATE.md crates/daemon/src/hwkey.rs crates/daemon/tests/it/hwkey_removal_tests.rs crates/gui/src/app.rs crates/gui/src/app/capture.rs crates/gui/src/hwkey_status.rs crates/gui/src/lib.rs crates/gui/tests/it/hwkey_status_tests.rs crates/gui/tests/it/main.rs crates/setup-tui/src/decisions.rs crates/setup-tui/tests/it/key_unlock_tests.rs scripts/setup.sh tests/invariants/src/setup_contract.rs 

## 1. Executive Summary

This change follows up on the #864 review MINORs (foreign drop-in marker check, a failed restore
reported "NOT restored" with the journal entry kept for the rollback, a warning that a key mode
needs an enrolled key, the wizard plain-stick rule). It also adds the GUI `Key Unlock:` /
`Key Removal Lock:` rows and gives the daemon's `hwkey-status` file the runtime directory
group. The shell, GUI reader and fchown changes hold up. One MAJOR: the new warning, its docs and
its matrix row tell the owner that `key_only` / `key_and_face` stop presence auto-unlock.
The daemon does not do that: the presence worker is started from `[presence]` alone and never
consults `[hwkey]`, so the owner is told a face-only unlock path is off while it stays on.

Verification (shared target, build lock held): `bash -n scripts/setup.sh` OK; `-p soos-gui
--test it -- hwkey` 4 passed; `-p soos-setup-tui` 71 passed; `-p soos-daemon --test it -- hwk`
33 passed (HWK37 included); invariants `--lib -- setup_contract hw absence_lock` 108 passed.

## 2. Test Changes (mechanical listing, with justification)

- No removed or changed assertion: the patch has no `-` line with `assert`, `#[test]` or
  `proptest!`, and adds no `#[ignore]` / `should_panic` / tolerance.
- `tests/invariants/src/setup_contract.rs` harness stubs: the soos-admin stub's
  `STUB_KEY_UNLOCK_RC` line moved below the new `STUB_DROP_BACKUPS` line, unchanged otherwise
  (same exit code and output). The fake daemon's `--check-config` keeps `STUB_CHECK_CONFIG_RC`
  and gains the optional backup removal. Existing HWU4/ABL assertions untouched. Not weakened.
- New: HWU7–HWU10, ABL14 (setup), HWG1–HWG4 (GUI), HWK37 (daemon), setup-tui key unlock
  additions.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Kept journal entry: on a failed restore `*_abort` returns 1 and leaves the entry in place.
  The phase then returns 1, `fail_and_rollback` runs `rollback_journal` once in reverse order
  and clears `JOURNAL`, so the restore is retried once and cannot loop. No later step runs after
  the failed phase. The backups are kept until the EXIT trap, which runs after the rollback.
  They hold the state from before this step, so the retry never restores a stale copy. The rc=3
  path (foreign drop-in that appeared after the pre-check) aborts: if the restore works it
  reports SKIP and goes on; if not it fails with the entry kept. No daemon-reload was issued
  yet, so systemd's view is unchanged. PASS.
- `key_dropin_foreign`: a non-regular file, a link, or a file without the marker counts as
  foreign and is never touched. A marked older copy is replaced. This matches uninstall.sh.
  PASS.
- Wizard: `key_plain_stick = true` with a mode other than `key_and_face` is refused before any
  run; `false` stays allowed. PASS.
- **Warning content (FINDING, MAJOR)**: `decide()` returns `KeyMissing` only on the PAM
  dispatcher path. The presence worker (`crates/daemon/src/main.rs:434`, started on
  `config.presence.enabled` only) has no `[hwkey]` reference anywhere in
  `crates/daemon/src/presence`, `crates/presence-core` or `crates/admission`. Presence
  auto-unlock therefore keeps unlocking with the face alone in `key_only` and `key_and_face`.

### PAM Concurrency & Deadlines
- No PAM change. PASS.

### Panic Safety & Fail-Closed
- GUI reader: `unwrap_or(u64::MAX)` only, no panic path. Anything it cannot read or does not
  recognise maps to `Unknown`/`Invalid`.
- Daemon `fchown` is best effort. If it fails, the file keeps the creator's group (root in
  production, since the daemon runs as root) at mode 0640, which never widens access. The
  directory gid is read before the temp file is created; the write stays O_NOFOLLOW + rename.
  PASS.

### Test Integrity & Anti-Weakening
- See section 2. However, HWU9 (`setup_contract.rs:6042`) asserts the wrong claim
  "presence unlock included", so it pins the MAJOR defect. It has to change with the fix: this
  is a new test of this branch, not an existing contract.

### Memory, Bounds & Secrets
- GUI `read_removal_status`: O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC, regular-file check after the
  open (a FIFO is refused without blocking), read capped at 65 bytes, decoded to an enum.
  `daemon.toml` goes through the existing bounded reader. Rows show fixed strings only: no key
  id, UUID, path or raw value. The 2 s poll keeps the UI thread cost negligible. PASS.

### Supply Chain & Automation
- No dependency change. PASS.

### English-Only Policy
- PASS.

## 4. Detailed Findings & Action Items

- **[MAJOR]** `scripts/setup.sh:4366` (with `Docs/DAEMON.md:1179`,
  `Docs/PACKAGING_AND_PROVISIONING.md:63`, `AI/DECISIONS.md:310`,
  `AI/VERIFICATION_MATRIX.md:4644` HWU9, `AI/walkthroughs/441_hwkey_gui_row_and_setup_minors.md:38`,
  `tests/invariants/src/setup_contract.rs:6042`): the warning says that until a key is enrolled
  "the face alone no longer unlocks, presence unlock included". The presence auto-unlock worker
  (`crates/daemon/src/main.rs:434`) does not depend on `[hwkey] mode`, so presence still
  unlocks with the face alone in `key_only` and `key_and_face`, enrolled key or not. This is a
  false security statement the owner will rely on. Correct the warning, docs, ADR and HWU9 to
  say that presence auto-unlock is not covered by the key mode (turn presence off, or gate it).
  Whether presence should be gated by the key mode is a separate decision to record for the
  owner. Relatedly, the GUI label `key only (the face is not used)`
  (`crates/gui/src/hwkey_status.rs:210`) should say the face is not used for PAM unlock only.
- **[SUGGESTION]** `scripts/setup.sh:4128-4132`: the `absence_lock_abort` comment says the
  backup is dropped on success, but the function does not remove it (the EXIT trap does). Align
  the comment.

## 5. Final Verdict

**VERDICT: CHANGES_REQUESTED**
