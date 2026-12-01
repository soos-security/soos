# Candid Review Report

- **Date**: 2026-12-01
- **Target Branch**: `chore/security-docs`
- **Base (merge-base)**: `f7d7697`
- **Reviewed-Diff-Fingerprint**: `d1fd308b52ec2b17168b29a2c55efc1523f7cc856161d690b07668f63d1f0c82`
- **Audited Files**: `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_security_docs.md`, `AI/walkthroughs/262_security_docs.md`,
  `Docs/DISTRIBUTION_DEPLOYMENT.md`, `Docs/NETWORK_LOCK.md`, `Docs/PACKAGING_AND_PROVISIONING.md`,
  `Docs/PAM_MODULE.md`, `Docs/REMOTE_COMPANION.md`, `README.md`, `SECURITY.md`,
  `packaging/rpm/soos.spec`, `scripts/install.sh`, `tests/invariants/src/lib.rs`,
  `tests/invariants/src/security_docs_contract.rs`, `tests/physical/screensaver_test.md`

## 1. Executive Summary

Batch 6 of the 2026-11-10 security review (GitHub #483; findings #636, #541, #542, #618, #639,
#543, #544, #545, #578, #580, #594, #638). The change is documentation only, plus one `info`
string in `scripts/install.sh` and one comment in the RPM spec, and a new static contract
`security_docs_contract` (SDC1–SDC11). No production Rust code, no PAM path, no daemon or
companion behaviour changes.

Every finding of the batch has a resolution in the diff, and each claim the new text makes about
the code was checked against the code: passkey removal ends the Funnel web sessions of that
passkey (`WebSessions::retain_credentials`, called from `auth.rs`); `soos-remote push list|remove
N` exists (`main.rs`); the journal lines named in §2l are the `audit.rs` events
`login_accepted`, `unlock_requested`, `passkey_registered`; Funnel with `allow_funnel = false`
returns `FunnelDisabled`; the kill switch `/etc/soos/disabled` is read by the presence worker and
not by `crates/remote`; `scripts/setup.sh` has `--camera-view` and prints (never runs) the
`tailscale funnel` command, matching the reworded ARCHITECTURE §13 sentence. The full
`soos-invariants` suite passes (935 tests), `cargo fmt --check` and `cargo clippy -p
soos-invariants --all-targets -D warnings` are clean. No CRITICAL or MAJOR finding.

**Re-review after the rebase onto `origin/main` `5cdd9c8`.** The batch was first approved on
base `0cd12be`. The rebase resolved real conflicts with main's batch 10 (#575: local-only
authselect hint, no `--force` on a managed host), batch 2 (#583 PTSN-02: push-device revocation
text in `Docs/REMOTE_COMPANION.md` §2a, pinned by RTI6) and batch 1 (#569/#585: same-uid
residual). A per-file comparison of the changed lines of the old and new branch diffs shows
differences only in the merged hunks:
- `scripts/install.sh` `authselect_activation_hint`: main's `local|minimal` branch keeps
  `${features}` (the recorded features minus `with-faillock`) and no `--force`; the batch only
  appends "carries over the other features ...; a feature left out is turned off". The empty
  profile and directory-profile branches are main's, unchanged. `bash -n` clean. PASS.
- `packaging/rpm/soos.spec` comment: main's command without `--force` and the "never on an sssd,
  winbind or nis host" sentence kept, the batch's carry-over wording merged in. PASS.
- `Docs/DISTRIBUTION_DEPLOYMENT.md` §4.3 and `Docs/PACKAGING_AND_PROVISIONING.md`: the batch's
  feature list (`without-nullok`, `with-pamaccess`, `with-pam-u2f-2fa`) is combined with main's
  "`--force` only when authselect does not manage the host yet" and the local-only warnings;
  nothing contradicts §4.1. PASS.
- `Docs/REMOTE_COMPANION.md` §2a: main's same-uid residual paragraph (#569, #585, including "the
  passkey outlives the process and a password change" and the dedicated-uid follow-up) is kept
  verbatim; the ordered revocation now has three steps, passkey removal first, capability off
  second, and main's PTSN-02 notification-device text as step 3 with `push list`, `push remove N`,
  `push reset` and `#583` after the "To revoke the capability at once" anchor, so RTI6 still holds.
  The order never puts a non-revoking lever first, and the tailnet/`allowed_logins` caveat stays.
  PASS.
- Registers (`AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`): changed lines identical to the
  approved diff; no conflict markers anywhere. PASS.
`soos-invariants` passes (967 tests, reported by the integrator); `cargo fmt --all --check` clean.

**Re-review after the rebase onto `origin/main` `a018b15`.** The batch was approved at `8786e0e`
on base `5cdd9c8`; main gained only #658 (batch 7, install lifecycle: RPM `%post`/`%preun`,
`scripts/uninstall.sh`, packaging scripts, `Docs/DISTRIBUTION_DEPLOYMENT.md` §4.3 rollback notes,
`install_lifecycle_contract`). The changed lines (context, hunk headers and blank-only lines
excluded, the two reports excluded) of `git diff 5cdd9c8 8786e0e` and `git diff origin/main HEAD`
are identical (1195 lines each). The only numstat difference is one extra removed line in
`AI/DECISIONS.md`: main's trailing empty line, dropped by the follow-up commit that keeps the ADR
register without blank lines between entries; each branch entry appears once. Auto-merged hunks
checked for semantic clashes with batch 7:
- `packaging/rpm/soos.spec`: the batch's two-line carry-over wording sits inside batch 7's
  `%post` comment, which now also documents the temp-file/sync/rename record (#534); the comment
  reads coherently and no shell line differs. PASS.
- `Docs/DISTRIBUTION_DEPLOYMENT.md` §4.3: batch 7's rollback rules (uninstall keeps `custom/soos`
  when the record is unusable; `%preun` stock-profile fallback warning) agree with the batch's
  "restore the recorded profile and its features" and the removal of `authselect select local`;
  no remaining `select local` recommendation in the docs. Emergency restore (§8) consistent. PASS.
- `Docs/PACKAGING_AND_PROVISIONING.md`, `README.md`, `Docs/REMOTE_COMPANION.md`: hunks unchanged
  in content, no overlap with batch 7's edits. PASS.
`soos-invariants` passes on the rebased tree (992 tests); findings carried over
unchanged.

**Re-review after the rebase onto `origin/main` `a143503`.** Main gained #660 (batch 4, GitHub
#481: camera view only while locked, kill switch `/etc/soos/disabled` honoured by `soos-remote`,
per-caller lock gate, per-session unlock limits, single-instance wlroots wrapper). Its documentation
edits conflicted with this batch; each resolved hunk was read against the code of `crates/remote`:
- `Docs/REMOTE_COMPANION.md` §2a: the batch's ordered revocation is kept (passkey removal first,
  the "To revoke the capability at once" anchor RTI6 relies on, notification devices with `push
  list`/`push remove N`/`push reset`/#583). Batch 4's kill-switch lever becomes step 2 (optional,
  root, no restart), stated with its side effects (face PAM and presence off for every user;
  status, lock, alerts and push keep working); the configuration switches move to step 3 and the
  notification devices to step 4. Passkey removal still precedes `allow_unlock = false` (SDC1).
  Batch 4's per-session limiter and pool wording (auto-merged, #607) is present. Checked:
  `kill_switch_engaged` is called only in `unlock_options`, `unlock_route`, `unlock_flow`,
  `camera_options`, `camera_start`, `camera_stream` and the running-view check
  (`CAMERA_SESSION_CHECK_MS` = 5 s), so "sign-in, status, lock, alerts and push keep working" and
  "a running view ends within 5 s" hold. PASS.
- `Docs/REMOTE_COMPANION.md` §2l: the batch's statement that the kill switch does not cover
  `soos-remote` was true on the old base and is false after #660. The lever-table row now lists
  remote unlock and the camera view under "Stops" and sign-in, status, events, lock, alerts and
  push under "Does not stop"; the paragraph says the switch refuses unlock and the camera view
  but does not stop `soos-remote` itself. SDC1's needle (a sentence with `/etc/soos/disabled`,
  "does not" and `soos-remote`) still holds with accurate content; the test is unchanged. PASS.
- `README.md` security section (auto-merged, not a textual conflict): the batch's "the kill switch
  does not stop the companion" contradicted batch 4's kill-switch lines; reworded to "refuses phone
  unlock and the camera view but does not stop the companion itself". PASS.
- `Docs/REMOTE_COMPANION.md` §3 and troubleshooting: the batch's full `swayidle -w timeout …
  before-sleep 'swaylock -f'` line is kept with batch 4's `-x` rationale (`swaylock-plugin`
  variant, stale `Locked`, `409 already_locked`); the troubleshooting row keeps batch 4's cause
  ("an unanchored `pkill` also killed the wrapper") and pointer to §5.5. PASS.
- `Docs/DISTRIBUTION_DEPLOYMENT.md` §5.5: the wrapper takes batch 4's form (`flock -n` single
  instance, `EXIT` trap, `HUP INT TERM USR1` trapped, no `exec` of the locker) under both comments;
  the `swayidle` block is the batch's idle/suspend line, and the `pkill -x` bullet merges batch 4's
  15-character `swaylock-presen` explanation and the `swaylock-plugin` variant; the `hyprlock`
  sentence keeps the batch's `before-sleep` reminder. Both RPR9 (`remote_reach_contract`) and SDC6
  hold. Tried: does trapping `USR1` change the batch's analysis? No: with `pkill -x` the wrapper is
  never signalled by the unlock hook, and a stray `USR1` now runs the `EXIT` trap. PASS.
- `tests/physical/screensaver_test.md`: main's wlroots intro (with the #517 sentence) kept, so
  batch 4's Test Case 1b (double lock) and the batch's Test Case 6 lid-switch and §2/§5 changes
  are all present. No test case dropped. PASS.
- Registers: `AI/DECISIONS.md` holds both 2026-11-20 entries ("Remote Passkey Reach…" then
  "Security Documentation Corrections"), each once, no blank line between entries (165 entries =
  main's 164 + 1); `AI/VERIFICATION_MATRIX.md` holds the RPR and SDC sections, each preceded by a
  blank line; `tests/invariants/src/lib.rs` registers both `remote_reach_contract` and
  `security_docs_contract`. The ADR and walkthrough 262 keep their historical wording ("tracked by
  batch 4, #637"), which records the state when the batch was written. PASS.
`soos-invariants` passes on the rebased tree (996 tests); `cargo fmt --all --check` clean;
findings carried over unchanged.

**Re-review after the rebase onto `origin/main` `f7d7697`.** The batch was approved at `121ca74`
on base `a143503`. Main gained only #661 (batch 15, GitHub #492: unit sandboxing, core-dump
protection, `crates/remote` process guard, packaging units, docs). Textual conflicts were limited
to the registers and the two report files. Checks:
- Branch delta: `git diff a143503 121ca74` and `git diff origin/main HEAD`, both without the two
  reports and with context, `@@`, `index`, header and blank-only lines dropped, are identical
  (1200 lines each). The only extra commit, `7bcdf54`, deletes one blank line in
  `AI/DECISIONS.md`. PASS.
- Registers: `AI/DECISIONS.md` holds 166 entries (main's 165 + this batch's "Security
  Documentation Corrections", once, after #661's "Unit Sandboxing and Core-Dump Protection"), no
  blank line between entries; `AI/VERIFICATION_MATRIX.md` keeps the UHD section and appends the
  SDC section once; `tests/invariants/src/lib.rs` registers both `unit_hardening_contract` and
  `security_docs_contract`. PASS.
- Auto-merged documents touched by both sides: `Docs/PACKAGING_AND_PROVISIONING.md` (#661 edits
  the §8.1 daemon sandbox table and adds the UID-0 bus residual; the batch edits §4 ordering, the
  Fedora authselect feature carry-over and the reinstall command) and `Docs/REMOTE_COMPANION.md`
  (#661 adds the camera-view swap/core residual, the `remote.toml` ownership check with its
  troubleshooting row, and the §8 user-unit sandbox residual; the batch edits §2a revocation,
  §2l incident response, the camera-view setup wording and the wlroots recipe). The hunks are in
  distinct sections and do not contradict: §2a/§2l's "removing the only login makes the service
  refuse to start" matches the exit-78 `allowed_logins is empty` row; #661's "setup.sh writes the
  file 0600" is consistent with the batch's "setup.sh writes `camera_view`"; #661's statement
  that even a full sandbox leaves the passkey store and logind reachable reinforces, rather than
  contradicts, the batch's passkey-first revocation order. README's "sandboxed root daemon" line
  predates both and is not touched by the batch. PASS.
`soos-invariants` passes on the rebased tree (1001 tests); `cargo fmt --all --check` clean;
findings carried over unchanged.

## 2. Test Changes (mechanical listing)

- Test files touched: `tests/invariants/src/lib.rs` (adds one `mod security_docs_contract;`
  registration, nothing removed), `tests/invariants/src/security_docs_contract.rs` (new),
  `tests/physical/screensaver_test.md` (manual procedure, not an automated test).
- Removed or changed assertions (`^-` with `assert`/`#[test]`/`proptest!`/`should_panic`): one grep
  hit, patch line 63, which is prose in `AI/ARCHITECTURE.md` §13 ("assertion with user
  verification"), not a test. No assertion was removed or changed.
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance, epsilon): none.
- Inline `mod tests` changes: none.
- The new contract is additive. Its one exemption (`Docs/PAM_DOCKER_TEST_MATRIX.md` from the
  `pam-auth-update --force` ban) is documented in the test and justified (disposable container).
- Existing pins honoured: `test_fedora_authselect_activation_and_rollback_are_scripted` still
  finds the activation literal (kept next to the carry-over text), README needles, RDM10, CWD3,
  NLK11; all pass.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tried: does the revocation text still offer a step that does not stop Funnel? §2a now orders
  passkey removal first and states that removing the phone from the tailnet and editing
  `allowed_logins` do not affect Funnel; checked against `identity.rs` (Funnel class reads neither).
  PASS.
- Tried: does "the Funnel sessions that passkey opened end" hold? `retain_credentials` drops every
  web session whose credential hash is no longer in the store. PASS.
- Tried: wrapper correctness in POSIX `sh`. `trap 'hint false' EXIT` plus `trap 'exit 1' HUP INT
  TERM` runs the EXIT trap on normal end and on those signals; `pkill -x -USR1 swaylock` matches
  only the comm `swaylock`, not the wrapper's `swaylock-presen` comm, so the untrapped `SIGUSR1`
  default action can no longer kill the wrapper before it clears `LockedHint` (CH-LOCAL-05). PASS.
- Tried: `swayidle -w timeout ... before-sleep 'swaylock -f'` keeps idle and suspend locks; the doc
  states honestly that the suspend lock has no presence or lock status. PASS.
- Tried: generic PAM examples. No example ends on `[success=done default=bad] pam_unix.so`; the
  summaries keep `pam_faillock.so authfail` after the event line, consistent with the success jump
  widened by one in `Docs/DISTRIBUTION_DEPLOYMENT.md` §2. PASS.
- Tried: authselect commands. Every fixed-feature `select` sits next to the `authselect current`
  carry-over; the `sssd`/`local --force` alternatives and forced `pam-auth-update` regenerations are
  gone from operator documents; rescue uses `/etc/soos/authselect.previous`. PASS.
- Tried: polkit statements. Both documents and both ADR lines are now conditional on polkit 127 and
  an active `polkit-agent-helper.socket`; the version boundary follows the finding's cited public
  downstream changelogs (not re-verified offline; see S1). PASS.
- Lid switch: Test Case 6 now relies on `HandleLidSwitchDocked` (default `ignore` with more than one
  display) and skips the lid part without an external monitor; this is stricter than the spec's
  "drop-in removed at the end" alternative and leaves nothing behind. PASS.
- §2l lever table, `allow_funnel = false` row: it names `camera_view_funnel` but not the
  `[android]` table that §2a says must also be removed; a reader using only the table can make
  `soos-remote` refuse the file (exit 78), which stops the service (fail-closed, not fail-open).
  FINDING M1 (MINOR).

### PAM Concurrency & Deadlines
- No change to `crates/pam` or any PAM runtime path; the examples keep `timeout_ms=20` on the
  event line. PASS (not applicable beyond documentation).

### Panic Safety & Fail-Closed
- No production code. The documentation never maps an error to success; the incident text does
  not over-promise (after #660 the kill switch is described as refusing remote unlock and the
  camera view only, never as stopping `soos-remote`). PASS.

### Test Integrity & Anti-Weakening
- Step 3 output reviewed above: no existing test touched. The new SDC tests would fail on the
  base documents (stale needles such as `polkit ≥ 126`, `pkill -USR1`, `success=done` pam_unix,
  `authselect select sssd`). The plan evaluator's caveat stands: needle tests cannot prove that
  prose is not misleading, which is why each section was read here. PASS.

### Memory, Bounds & Secrets
- No code path. `SECURITY.md` tells reporters never to send passwords, passkeys, cookies, face
  images, templates or keys. No host-specific material (paths, user names, versions of the owner's
  machine) appears in the diff (`grep` for home paths and user names: none). PASS.

### Supply Chain & Automation
- `scripts/install.sh`: one quoted `info` string changed, no logic. RPM spec: comment only. No
  dependency, workflow or hook change. PASS.

### English-Only Policy
- All added text is English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR] M1** `Docs/REMOTE_COMPANION.md` §2l lever table, row `allow_funnel = false`: add "and
  remove any `[android]` table" as §2a does, so the table alone does not lead to an exit-78
  refusal. Fail-closed; does not block.
- **[SUGGESTION] S1** `Docs/NETWORK_LOCK.md` §7 / `Docs/PAM_MODULE.md`: the "polkit 127" boundary
  rests on downstream changelogs cited by #639; the owner hardware rows LSB8/DSF5 remain the
  confirmation.
- **[SUGGESTION] S3** `Docs/DISTRIBUTION_DEPLOYMENT.md` §4.3 code block: the example line
  `sudo authselect select custom/soos with-faillock --force` (context from main) still carries
  `--force` although the comment above it limits `--force` to unmanaged hosts; a follow-up could
  drop it from the example. Not introduced by this batch.
- **[SUGGESTION] S2** `tests/physical/screensaver_test.md` Test Case 6 differs from the spec's
  single-screen drop-in alternative (it skips instead); the walkthrough could record that choice.

## 5. Final Verdict

**VERDICT: APPROVED**
