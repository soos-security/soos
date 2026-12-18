# Candid Review Report

- **Date**: 2026-12-18
- **Target Branch**: `feat/setup-absence-lock`
- **Base (merge-base)**: `383e66e5`
- **Reviewed-Diff-Fingerprint**: `2dd17cb0117249cdcac9fcccce9c9a5ac91a41884e63ee0e686057274a58b81a`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/436_setup_absence_lock.md`, `Docs/DAEMON.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/SETUP_TUI_CRATE.md`, `crates/admin-cli/src/absence_lock_config.rs`, `crates/admin-cli/src/args.rs`, `crates/admin-cli/src/config_write.rs`, `crates/admin-cli/src/error.rs`, `crates/admin-cli/src/ir_emitter.rs`, `crates/admin-cli/src/lib.rs`, `crates/admin-cli/src/main.rs`, `crates/admin-cli/src/presence_mode.rs`, `crates/admin-cli/tests/it/absence_lock_config_tests.rs`, `crates/admin-cli/tests/it/main.rs`, `crates/setup-tui/src/answers.rs`, `crates/setup-tui/src/command.rs`, `crates/setup-tui/src/decisions.rs`, `crates/setup-tui/src/progress.rs`, `crates/setup-tui/src/wizard.rs`, `crates/setup-tui/tests/it/absence_lock_tests.rs`, `crates/setup-tui/tests/it/decisions_tests.rs`, `crates/setup-tui/tests/it/main.rs`, `crates/setup-tui/tests/it/wizard_tests.rs`, `scripts/setup.sh`, `tests/invariants/src/absence_lock_contract.rs`, `tests/invariants/src/daemon_check_config_contract.rs`, `tests/invariants/src/setup_contract.rs`

## 1. Executive Summary

The change offers the existing presence absence lock in the setup Advanced mode only (GitHub #811,
remaining setup part). A new root command `soos-admin absence-lock on [--delay-s N] | off
[--config PATH]` edits a marked block of `daemon.toml`; the atomic, symlink-refusing file
replacement of `camera ir-emitter configure` is moved verbatim into a shared
`config_write.rs`. `scripts/setup.sh` gains `phase_absence_lock` (0600 backup, write through
soos-admin, `soos-daemon --check-config`, restart, byte-exact restore on failure, journal entry
for rollback and signals) and the options `--absence-lock` / `--absence-lock-delay`; the wizard
gains an Advanced-only question, recommended off, asked only when presence is not off.

No CRITICAL or MAJOR defect was found. Four MINOR robustness / documentation findings are
recorded below. Local evidence (shared target, build lock): `cargo test -p soos-admin-cli
--all-features --test it absence` 7/7, `cargo test -p soos-setup-tui --all-features` 66/66,
`soos-invariants --lib` filters `absence_lock` 7, `daemon_check_config` 5, `setup_contract` 72,
`setup_tui` 5, `onboarding_packaging` 10, all green; `cargo clippy -p soos-admin-cli -p
soos-setup-tui --all-targets --all-features -- -D warnings` clean; `cargo fmt --all -- --check`
clean.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

Test files touched: `crates/admin-cli/tests/it/{absence_lock_config_tests.rs (new), main.rs}`,
`crates/setup-tui/tests/it/{absence_lock_tests.rs (new), decisions_tests.rs, main.rs,
wizard_tests.rs}`, `tests/invariants/src/{absence_lock_contract.rs, daemon_check_config_contract.rs,
setup_contract.rs}`. No `#[ignore]`, `should_panic`, tolerance or inline `mod tests` change.

Removed / changed assertions:
- `wizard_tests.rs` `keep_all`: `asked <= 14` → `<= 15`; STW14 `question_position() == (1, 14)` →
  `(1, 15)`, `keep_all == 14` → `15`, `asked.len() == 11` → `12`. Required: the issue adds
  exactly one Advanced question (`Decision::AbsenceLock`), which applies when presence is not off,
  so both the total and the dependent-question count grow by one. Same strictness.
- `decisions_tests.rs` STW3: one row `(AbsenceLock, Recommended::Off)` and one key added to the
  exhaustive lists. Additive; required by the new decision.
- `daemon_check_config_contract.rs` DCC9: `calls(&script) == 1` → `2`, plus a new assertion of
  exactly one call inside `phase_absence_lock`. Required: the issue's design validates the edited
  file with the daemon's own loader before any restart; the assertion stays exact (no `>=`) and
  is strengthened by pinning where the second call lives. The `phase_preview` count (1) and AS-U2
  ("exists and setup never edits it") are unchanged; `phase_preview` still never edits an
  existing file.
- `setup_contract.rs` stub: the fake cargo build now copies a fake `soos-daemon` instead of
  writing `daemon\n`, and the fake `soos-admin` emulates `absence-lock`. Harness setup only; no
  assertion removed (the only `-` line of the file is that stub line).

Every migration is justified by the issue; none weakens a contract.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tried: `on` without a delay → writes only `absence_lock = "on"`; the default comes from
  `parse_absence_lock("")`, not a copy. PASS.
- Tried: delay range duplicated? `render_absence_lock` imports `ABSENCE_LOCK_MIN/MAX_DELAY_S` from
  `presence_mode` (made `pub(crate)`, pinned by `absence_lock_contract`); setup.sh only checks
  1–3 digits, setup-tui only 1..=999 (setup.sh's syntax). PASS.
- Tried: hand-edited keys outside the block: same values → `Unchanged` only when no managed block
  exists; other values → refused without writing. `off` on a hand-written `"on"` is refused, so
  setup never silently disables or enables anything. PASS.
- Tried: `[presence]` as inline table, dotted keys, `[presence.sub]` only, `[ presence ]`, a
  `[presence]` line inside a multi-line string: either no single plain header (refused) or the
  final read-back check (`without_absence_keys` equality plus `parse_absence_lock` result) rejects
  any result that is not exactly the request. PASS.
- Tried: block appended with its own `[presence]` header, then the admin adds keys below `# END`
  → `off` would move them into the previous table; the keeps-the-rest check refuses. PASS (fail
  closed).
- Tried: `on` with `[presence] enabled = false` → refused, matching the daemon's startup rule.
  PASS.
- `off` byte identity: restores the earlier bytes except that a file without a final newline
  keeps the newline `on` added (documented and tested); setup.sh itself restores byte-exact from
  its backup on failure. See MINOR 4.
- `ir_emitter.rs` refactor compared hunk by hunk with `config_write.rs`: identical logic (O_NOFOLLOW
  read, size bound, UTF-8, temp 0600 `create_new`, mode `& 0o644`, fchown as root, fsync, identity
  re-check, rename, directory fsync); only the error constructor is parameterised. PASS.
- Wizard: Advanced only, recommended Off, right after Presence, skipped when presence is off;
  `absence_lock = true` with `presence = false` and a delay without `on` are conflicts; skipping the
  Presence step drops both answers; `absence lock` progress marker maps to Presence. In Advanced,
  keeping the recommendation emits `--absence-lock off`, which is a no-op ("already done") unless
  the keys were hand-written with `"on"`, where it is refused (fail closed, the user explicitly
  answered off). PASS.
- Setup ordering: the step runs after the camera view, so a `daemon.toml` the camera view creates
  is backed up as an existing file; in rollback the journal unwinds absence lock first, then
  `daemon_toml_created`. PASS.

### PAM Concurrency & Deadlines
Not affected: no change under `crates/pam` or the daemon; every new setup call (`soos-admin`,
`--check-config`, `systemctl restart`) is wrapped in `run_bounded`. PASS.

### Panic Safety & Fail-Closed
- No `unwrap`/`expect`/`panic!`/indexing in the new production code of `absence_lock_config.rs`,
  `config_write.rs`, `command.rs`, `decisions.rs`, `wizard.rs`; `insert_after_presence_header`
  uses a slice pattern, `strip_managed_block` uses `get`. PASS.
- Every refusal returns `AdminCliError::AbsenceLock` before any write; a failure after the temp
  file is created removes it. PASS.
- setup.sh: soos-admin refusal → restore + `return 1` → `fail_and_rollback`; check-config failure
  → restore, journal entry dropped, no restart; restart / readiness failure → restore, second
  restart, `return 1`. The backup is removed only by the EXIT trap, after every rollback path
  (fail_and_rollback and on_signal both roll back before `exit`). PASS.

### Test Integrity & Anti-Weakening
- Section 2 reviewed; all migrations are additive or exact recounts required by the issue.
- New tests would fail against plausible wrong implementations: a copied default delay (ABL10
  appends without `absence_lock_delay_s`), a non-idempotent writer (second `on` must be `None`),
  `off` not restoring bytes, a followed symlink, a leftover temp file, a hand-written key
  overwritten, a setup that leaves a backup or does not restore after a failed check (ABL12
  covers check-config failure, creation then removal, and soos-admin refusal under
  `--only-phase presence`). The restart-failure branch of `phase_absence_lock` is not exercised
  by a test (SUGGESTION 5).

### Memory, Bounds & Secrets
- Read bounded by `MAX_DAEMON_CONFIG_BYTES` (metadata check and `take(max + 1)`); errors name
  keys and sanitized paths, never a raw value; setup prints only the first line of soos-admin's
  error. Backup created with `umask 077` + `mktemp` in the root-owned config directory. PASS.
- Restore in setup.sh uses `cat backup > daemon.toml` (non-atomic, follows a link). See MINOR 2.

### Supply Chain & Automation
No `Cargo.*`, `deny.toml`, `.github/` change. `scripts/setup.sh` quoting reviewed by hand
(shellcheck unavailable): every expansion is quoted; `unset 'JOURNAL[${#JOURNAL[@]}-1]'` follows
the existing `phase_preview` pattern; `[[ -n ... ]] && x` lists are never the last command of a
function under `set -e`; `${out%%$'\n'*}` is correct. PASS.

### English-Only Policy
Code, comments, docs, walkthrough 436 and the ADR amendment are in English. PASS.

## 4. Detailed Findings & Action Items

### Re-review of the fix commit `b2735695` (delta `967e1391..b2735695`)

The first review (fingerprint `11a58a5c…`, report commit `967e1391`) raised four MINOR findings and
two suggestions. The fix commit was reviewed with the same procedure; this report is now bound to
the full branch diff including it.

- **[RESOLVED, was MINOR]** `crates/admin-cli/src/main.rs` — the `face|presence enable|disable`
  doc line is back above `run_feature_switch`; `run_absence_lock` has only its own doc.
- **[RESOLVED, was MINOR]** `scripts/setup.sh` `absence_lock_restore` — the restore now copies the
  backup with `cp -p` to a fresh `mktemp` sibling in `<sysconfdir>/soos` and renames it over
  `daemon.toml` (`mv -f` replaces a link, never follows it); the `cmp` short-cut is skipped when
  the path is a link; the temp file is removed when the copy or rename fails. The backup is now a
  `cp -p` copy (the original's mode and owner, at most 0644 as the file itself, in the root-owned
  directory), so no confidentiality is lost; it is still removed by the EXIT trap. `cp` is added
  to `REQUIRED_TOOLS`. Tried: link planted at the path → replaced, not followed; partial restore
  on interruption → the target is either the old or the restored inode. PASS.
- **[RESOLVED, was MINOR]** `scripts/setup.sh` journal window — `absence_lock_written` is appended
  before soos-admin runs and removed on refusal and on the unchanged path, so a signal at any
  point after the backup restores the file (a no-op while unchanged). Tried: signal before the
  backup is complete → no journal entry, file untouched, backup removed by the EXIT trap; signal
  during soos-admin with a file the step would create (`ABSENCE_LOCK_EXISTED=false`) → `rm -f`
  of a file that did not exist before the step. PASS. The `unset 'JOURNAL[${#JOURNAL[@]}-1]'`
  calls remove the entry just appended (nothing is appended in between). PASS.
- **[RESOLVED, was MINOR]** `crates/admin-cli/src/absence_lock_config.rs` — the module doc (and the
  ADR amendment / walkthrough) now state the final-newline exception of `off`.
- **[RESOLVED, was SUGGESTION]** `tests/invariants/src/setup_contract.rs` — `test_abl12_setup_failures_restore_daemon_toml`
  gains a readiness-failure case (check passes, daemon not ready) asserting exit 1, the
  `did not become ready` line, the byte-exact restore and no leftover backup. Purely additive.
- **[MINOR, new]** `scripts/setup.sh` `phase_absence_lock` failure branches — the return status of
  `absence_lock_restore` is ignored, so if the restore itself fails (for example `mktemp` or `mv`
  failing on a full disk) the `[FAIL]` lines still say "nothing changed" / "restored". The run
  still fails and rolls back, so this is a reporting inaccuracy only; consider naming the backup
  path in that case.
- **[SUGGESTION, open]** `crates/admin-cli/src/ir_emitter.rs:547` — the re-wrapped doc paragraph
  ("loads it; the new text") still reads awkwardly; reflow.

Evidence for the delta (build lock, shared target): `soos-admin-cli --test it absence` 7/7;
`soos-invariants --lib` filters `setup_` 232, `absence_lock` 7, `daemon_check_config` 5,
`onboarding_packaging` 10, all green; `cargo fmt --all -- --check` clean. No assertion was removed
or changed by the delta.

## 5. Final Verdict

**VERDICT: APPROVED**
