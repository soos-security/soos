# Candid Review Report

- **Date**: 2026-12-18
- **Target Branch**: `feat/hwkey-setup`
- **Base (merge-base)**: `88e94263`
- **Reviewed-Diff-Fingerprint**: `62da953fdfc9a31ed48e8f247dfc31a4a6ab5645203bf0eb582a39ea1d512d9e`
- **Audited Files**: AI/DECISIONS.md AI/VERIFICATION_MATRIX.md AI/walkthroughs/440_hwkey_setup_advanced_mode.md Docs/DAEMON.md Docs/HWKEY_ADAPTER_CRATE.md Docs/PACKAGING_AND_PROVISIONING.md Docs/SETUP_TUI_CRATE.md crates/admin-cli/src/args.rs crates/admin-cli/src/error.rs crates/admin-cli/src/key_unlock_config.rs crates/admin-cli/src/lib.rs crates/admin-cli/src/main.rs crates/admin-cli/tests/it/key_command_tests.rs crates/admin-cli/tests/it/key_unlock_config_tests.rs crates/admin-cli/tests/it/main.rs crates/daemon/tests/it/hwkey_unlock_tests.rs crates/hwkey-adapter/src/stick.rs crates/hwkey-adapter/src/store_file.rs crates/hwkey-adapter/tests/it/stick_tests.rs crates/hwkey/src/mode.rs crates/hwkey/src/record.rs crates/setup-tui/src/answers.rs crates/setup-tui/src/command.rs crates/setup-tui/src/decisions.rs crates/setup-tui/src/progress.rs crates/setup-tui/src/ui.rs crates/setup-tui/src/wizard.rs crates/setup-tui/tests/it/decisions_tests.rs crates/setup-tui/tests/it/key_unlock_tests.rs crates/setup-tui/tests/it/main.rs crates/setup-tui/tests/it/wizard_tests.rs scripts/setup.sh scripts/uninstall.sh tests/invariants/src/daemon_check_config_contract.rs tests/invariants/src/hwkey_sandbox_contract.rs tests/invariants/src/hwkey_setup_contract.rs tests/invariants/src/hwkey_stick_contract.rs tests/invariants/src/lib.rs tests/invariants/src/setup_contract.rs 

## 1. Executive Summary

GitHub #817 PR 5 second part: the plain-stick rotation lock is keyed on the stick volume
(`.stick-lock-<sha256("soos-hwkey-stick-lock-v1\0"||UUID)>`), `lock_named` re-checks the
inode after `flock`, a new `soos-admin key-unlock` writer of a managed `[hwkey]` block,
`scripts/setup.sh --key-unlock/--key-plain-stick` with transactional drop-in install, the
uninstall of marked drop-ins, and the Advanced-only wizard questions. No CRITICAL or MAJOR
defect found after an adversarial pass over the root file edits, the restore paths, the lock
logic, the config writer and every migrated assertion. Five MINOR/SUGGESTION items below.

Verification run (shared target, build lock held): `bash -n scripts/setup.sh scripts/uninstall.sh`
OK; `cargo test -p soos-hwkey -p soos-hwkey-adapter -p soos-setup-tui --all-features` all green
(56 + 78 + 70 + others); admin-cli `--test it -- key_unlock key_command` 19 passed;
invariants `--lib -- hw setup_contract daemon_check_config` 103 passed (includes the HWU4
runtime setup harness: apply, five failure/restore paths, options, symlink and sysconfdir).

## 2. Test Changes (mechanical listing, with justification)

- `crates/hwkey-adapter/tests/it/stick_tests.rs`: `stick_lock(&kid(n))` → `stick_lock(&volume())`
  / `other_volume(..)` (HWS5, HWS6, HWP1, HWP1 timeout): API change of the lock key, same
  assertions. HWP3 prune count 2 → 3: one extra planted per-key-id legacy file, asserted removed
  in a new assertion; every former assertion kept (enrolled kept, stale removed, held kept,
  legacy removed, second prune 1). Not weakened. New HWU1, HWU2.
- `crates/admin-cli/tests/it/key_command_tests.rs` HWP3 purge: lock name built with
  `stick_lock_name(&VolumeId)`; same `exists`/purge assertions.
- `crates/daemon/tests/it/hwkey_unlock_tests.rs` HWS9/HWP5: `stick_key_id()` → `stick_volume()`
  (the enrolled fixture UUID `ABCD-1234`); verdict assertions unchanged.
- `crates/setup-tui/tests/it/wizard_tests.rs` STW14: 15 → 17 cap, Advanced count 15 → 16 and
  dependent count 12 → 13: exactly one new question asked when `key_unlock` is kept
  (`key_plain_stick` only applies after `key_and_face`). Equivalent strength.
- `crates/setup-tui/tests/it/decisions_tests.rs` STW3: two new rows (Off) and keys; the
  answers-file probe value for `key_unlock` is a string. Additive.
- `tests/invariants/src/daemon_check_config_contract.rs` DCC9: total `--check-config` calls
  2 → 3 plus a new per-function assertion (exactly 1 in `phase_key_unlock`). Still pins every
  call site. Justified by the ADR amendment.
- `tests/invariants/src/hwkey_sandbox_contract.rs` HWP7 and `hwkey_stick_contract.rs` HWS10:
  anchors follow the renamed argument; the HWP7 ordering locate < claim < lock < read is kept
  and one anchor added (`stick_lock_name(volume)`). HWS10 anchor now matches the enrolment's
  `match store.stick_lock(request.volume)`; the unlock lock-before-read order is still asserted.
- No `#[ignore]`, `should_panic`, tolerance or removed test found.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Lock keyed on volume: unlock (`stick.rs:659`) and enrolment (`stick.rs:725`) take the same
  name, so an enrolment of a new key id on a volume of an older record serialises (HWU1). Tag is
  domain-separated SHA-256, fixed 64-hex form, the UUID never appears. PASS.
- Prune: live set from `CredentialStore::stick_volumes` (all statuses); legacy `.stick-lock`
  and per-key-id names (not a live tag) are stale; removal only under a zero-timeout lock while
  holding the store lock; rotations take stick lock then store lock with a timeout, prune takes
  store then stick non-blocking: no deadlock. PASS.
- `lock_named` inode re-check: a waiter that locked an unlinked inode drops it and reopens;
  every iteration checks the deadline, so the loop is bounded by the timeout (a zero timeout
  returns Busy at most after one reopen). PASS.
- `key-unlock` writer: mode names from `KeyMode::ALL/parse`, rule from `KeyPolicy::new`;
  refuses non-TOML, unbalanced markers, non-table `[hwkey]`, inline/dotted/duplicate headers,
  hand-set keys unless identical; full re-parse comparison of every other key; off on a missing
  file creates nothing; atomic replace via `config_write`. PASS.
- Wizard: `KEY_UNLOCK_MODES` pinned to `KeyMode::ALL` by HWU6; Advanced only; Off
  recommended; non-applicable answers cleared before Review; Presence retry clears both. PASS.
- Lock-out scenario: `key_only`/`key_and_face` without an enrolled key makes the face alone
  refuse (`mode.rs:225-240`, `KeyMissing`); PAM falls through to the password, so no
  lock-out, but see MINOR-3 on the disclosure.

### PAM Concurrency & Deadlines
- No PAM code changed. Daemon stick lock still bounded by `stick_lock_timeout`. PASS.

### Panic Safety & Fail-Closed
- No `unwrap/expect` in new production code (`unwrap_or_else(Instant::now)`,
  `let _ = write!` into a String). Unknown mode / bad config → error, file untouched; check-config
  failure → restore. No error path enables a mode. PASS.

### Test Integrity & Anti-Weakening
- Every migrated assertion listed in section 2 is justified and of equal or greater strength.
  HWU2 would fail against the old single-open implementation (third locker would succeed on a
  fresh inode). HWU4 exercises the restore with a drop-in that did not exist before (stick) and
  one that did (fido2). PASS.

### Memory, Bounds & Secrets
- setup.sh: symlink refusal on daemon.toml, the drop-in dir and both drop-ins; sysconfdir not
  /etc → not applied; backups under `<sysconfdir>/soos` with umask 077 and `cp -p`; drop-in
  temp files named `.<name>.XXXXXX` (not `*.conf`, never loaded by systemd) renamed over the
  target, 0644; all arguments passed as arrays, mode pre-filtered by `^[a-z_]{1,32}$`; journal
  entry before the write; rollback does restore + daemon-reload + try-restart; backups dropped
  in the EXIT trap after any rollback. Only root-owned directories are involved, so the
  check-then-act symlink window needs root. No PIN, pad or secret handled. PASS.
- uninstall.sh removes a drop-in only when regular, not a link, and first line is the packaged
  marker. PASS.

### Supply Chain & Automation
- No dependency, workflow or lockfile change beyond workspace-internal use of `sha2` already
  in the adapter. PASS.

### English-Only Policy
- All code, comments, docs, walkthrough 440 and messages are English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `scripts/setup.sh:4299` (`key_dropin_apply`) — an existing
  `50-soos-hwkey-{fido2,stick}.conf` is overwritten (on) or deleted (off) without the packaged
  marker check that `scripts/uninstall.sh` applies; an administrator-edited file of that name is
  lost on success (it is backed up and restored only on failure). Consider the same marker rule
  (keep and report an unmarked file).
- **[MINOR]** `scripts/setup.sh:4342` (`key_unlock_abort`) — the return code of
  `key_unlock_restore` is ignored: the FAIL lines say "restored" / "nothing changed" even if a
  restore failed, and the journal entry is dropped so no later rollback retries. Report a failed
  restore explicitly.
- **[MINOR]** `scripts/setup.sh:4326` (`key_unlock_notes`) — for `key_only` and
  `key_and_face` the notes do not say that the face alone stops unlocking until a key is
  enrolled (`crates/hwkey/src/mode.rs:225-240`, `KeyMissing`); the password still works, so
  this is a disclosure gap, not a lock-out. Add one line.
- **[SUGGESTION]** `crates/hwkey-adapter/src/store_file.rs` (`stick_lock_tag`) — `VolumeId` is
  case-sensitive, so two records of one FAT UUID written in different case would get two locks.
  Normalising case at `VolumeId::parse` (or in the tag) would close it.
- **[SUGGESTION]** `crates/setup-tui/src/decisions.rs:236` — an answers file with
  `key_plain_stick` and a `key_unlock` other than `key_and_face` passes
  `check_consistency` and only fails (rolled back) at `soos-admin key-unlock`; `key_plain_stick
  = true` could be refused early.

## 5. Final Verdict

**VERDICT: APPROVED**
