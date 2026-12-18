# Candid Review Report

- **Date**: 2026-12-18
- **Target Branch**: `feat/setup-absence-lock`
- **Base (merge-base)**: `383e66e5`
- **Reviewed-Diff-Fingerprint**: `11a58a5c4e8b1f92c356aaaa77f0e028ddc16e84cc40d64f1123c7f6cc23a3d0`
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

- **[MINOR]** `crates/admin-cli/src/main.rs:722` — `run_absence_lock` was inserted between the doc
  comment of `run_feature_switch` and its function: `run_absence_lock` now carries the stale line
  "`soos-admin face|presence enable|disable` (GitHub #758) ..." and `run_feature_switch` (line 749)
  lost its doc comment. Move line 722 back above `run_feature_switch`.
- **[MINOR]** `scripts/setup.sh:4059` — `absence_lock_restore` restores with `cat backup >
  "${DAEMON_TOML}"`: truncate-then-write (an interruption mid-restore leaves a partial file) and it
  follows a symbolic link placed at the path after the step started. `/etc/soos` is root-owned so
  this is not exploitable by another user; an atomic restore (copy the backup to a sibling with
  the original mode, then `mv -f`) would match the writer's guarantees.
- **[MINOR]** `scripts/setup.sh:4112` — `JOURNAL+=(absence_lock_written)` is appended only after
  soos-admin returned and the `cmp` ran. A signal in that window leaves the edited (valid,
  soos-admin-checked, user-requested) file in place without restore, and the EXIT trap deletes the
  backup. Same pattern as `phase_preview`; arming the journal entry before calling soos-admin
  (restore is idempotent) would close it.
- **[MINOR]** `crates/admin-cli/src/absence_lock_config.rs:175` — `on` then `off` on a file without
  a final newline is not byte-identical (the added `\n` stays). Documented and tested, and setup's
  own failure path restores from the backup, but the module doc and ADR say `off` gives "the
  earlier bytes"; state the exception or drop the added newline on `off`.
- **[SUGGESTION]** `tests/invariants/src/setup_contract.rs:5273` — add a case where `systemctl
  restart` / readiness fails after a passing check, asserting the byte-exact restore and that no
  backup remains.
- **[SUGGESTION]** `crates/admin-cli/src/ir_emitter.rs:547` — the re-wrapped doc line "loads it;
  the new text" breaks the paragraph flow; reflow.

## 5. Final Verdict

**VERDICT: APPROVED**
