# Candid Review Report

- **Date**: 2026-12-01
- **Target Branch**: `fix/install-lifecycle`
- **Base (merge-base)**: `5cdd9c8`
- **Review round**: 4 (fresh review after the rebase onto `origin/main` `5cdd9c8`, which brought
  batch 10 into the same RPM `%post` block; the round 3 fingerprint `13bc288c...` is void)
- **Reviewed-Diff-Fingerprint**: `69055370215961af3159be83454c7b29294853f12bb2c695f7e661b3d91522c8`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_install_lifecycle.md`, `AI/walkthroughs/263_install_lifecycle.md`,
  `Docs/DISTRIBUTION_DEPLOYMENT.md`, `Docs/PACKAGING_AND_PROVISIONING.md`,
  `Docs/REMOTE_COMPANION.md`, `README.md`, `packaging/arch/soos.install`,
  `packaging/debian/postinst`, `packaging/debian/postrm`, `packaging/rpm/soos.spec`,
  `scripts/install_remote.sh`, `scripts/setup.sh`, `scripts/uninstall.sh`,
  `tests/docker/test_packages.sh`, `tests/invariants/src/install_lifecycle_contract.rs`,
  `tests/invariants/src/lib.rs`

## 1. Executive Summary

Security review batch 7 (GitHub #484; findings #534, #535, #536, #556, #557, #576, #599, #606,
#643). The diff is confined to installer, uninstaller and packaging shell code, one new
invariant test module (ILC1-ILC12), one added Debian purge case in the Docker package test, and
documentation. No Rust production crate, no PAM module code and no IPC code is touched.

Each of the nine findings maps to a concrete change and to at least one ILC test. I re-ran the
whole `soos-invariants` suite (949 passed) and the `soos-admin-cli` shell tests that drive
`uninstall.sh` (`network_lock_shell_tests`, `gdm_tests`: all pass). To check that the new tests
are real contracts, I temporarily restored the `origin/main` versions of the seven changed
script and packaging files and re-ran the ILC module: 21 of 25 tests fail, and the 4 that pass
are by design negative controls or checks that do not depend on the fix (ILC3 substack and
jump-free controls, ILC4 documented Arch backup restore which `origin/main` also restored, ILC5
static "never drives the user manager", ILC12 docs). The working tree was restored afterwards.

No CRITICAL or MAJOR finding. Three MINOR observations are recorded below.

**Round 4 (rebase onto `5cdd9c8`).** I compared the added/removed lines of every file of this
diff with those of the round 3 diff (`0cd12be..5d95371`): they are identical for every file
except `packaging/rpm/soos.spec` (and the two review reports). The only substantive change is
the conflict resolution in RPM `%post`, which merges batch 10 (local-accounts-only comment,
`sssd`/`winbind`/`nis` warning, PSK10b: no warning when `authselect current` succeeds with an
empty output) with this batch's durable record (ILC7). The outer test is now
`if current="$(authselect current --raw 2>/dev/null)"; then`: in POSIX `sh` and `bash` the
status of an assignment-only command is that of its command substitution, so the `else`
branch (warning "'authselect current' failed; nothing was recorded for the rollback.") runs
only on a failing `authselect current`. I extracted the macro-expanded fragment and ran it
under `sh` and `bash` with a stub: `local with-faillock` -> recorded, silent; empty output with
status 0 -> nothing recorded, silent (PSK10b); failing `current` -> nothing recorded, warning
(ILC7); `custom/soos with-faillock` -> nothing recorded, silent; `sssd with-sudo` -> recorded
and the directory-host warning. Every run exits 0 (an RPM scriptlet failure cannot abort the
transaction), no `--force` is run in `%post`, and `%preun`/`%postun` are byte-identical to
round 3. One documentation drift was fixed in this round: `AI/architect_spec_install_lifecycle.md`
§3 still described the pre-rebase `&& [ -n "${current}" ]` test; it now states that an empty
selection records nothing without a warning (batch 10). No test file changed in the rebase.

## 2. Test Changes (mechanical listing from step 3)

- Round 4: the test files of this diff (`tests/docker/test_packages.sh`,
  `tests/invariants/src/install_lifecycle_contract.rs`, `tests/invariants/src/lib.rs`) carry
  exactly the same added/removed lines as in round 3; the rebase changed no test. The
  invariants suite passed on the rebased tree (981 tests, run after the conflict resolution), PSK10b and ILC7 included.
- Test files touched: `tests/docker/test_packages.sh` (12 lines added),
  `tests/invariants/src/install_lifecycle_contract.rs` (new file, 1349 lines),
  `tests/invariants/src/lib.rs` (7 lines added: module registration).
- Removed or changed assertions (`^-` lines with `assert`, `#[test]`, `proptest!`,
  `#[should_panic]`): **none**.
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance, epsilon):
  **none**. The two hits of the grep are prose ("jump tolerance" in the ADR and in a test
  name), not escape hatches.
- Inline test modules (`mod tests` lines added or removed): **none**.
- `tests/docker/test_packages.sh`: purely additive; the existing `dpkg -r soos` step and its
  checks are unchanged; a new install + `dpkg --purge` step asserts that `master.key`,
  `evidence.key`, `biometrics`, `evidence` and `models` are gone.

No existing test was modified, weakened or deleted.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **#643 / #536 (`atomic_replace`, strip copy)**: the temporary file is created in the target
  directory, `sync` of the file and `mv` are checked, the directory `sync` is the function's
  return status. Every caller (backup restore, snapshot restore, jump-free strip) is now in an
  `if` and marks `PAM_ROLLBACK_INCOMPLETE` on failure; none relies on `set -e`. The strip copy
  moved from `/tmp` to the PAM directory, its `grep` status (above 1 is an error) and its line
  count (`grep -cvE` of the original vs `grep -c ''` of the copy) are compared. Scenario: a
  `grep` stub that exits 2 with no output -> ILC1 shows the file and `pam_soos.so` kept, exit 1.
  Scenario: a `sync` stub that always fails -> ILC2 shows the file untouched, no
  `.soos-rollback.*` left. PASS.
- **#576 (stale backups)**: `strip_soos_rules` removes the `soos-admin gdm enable` managed
  block (markers pinned to `crates/admin-cli/src/gdm.rs` by ILC4) and active `pam_soos.so`
  lines, failing on an unbalanced block. `backup_keeps_current_rules` is a correct greedy
  subsequence test on normalized active rules (an empty current file is handled via
  `FILENAME`). The jump-tolerance path `backup_differs_only_by_soos_jumps` requires equal rule
  shape (with `=<digits>` masked) in number and order, refuses any managed block,
  `include`/`substack`/`@include` or unparsable line, and checks that every differing jump
  lands on the same non-soos rule in both files (`land()` counts same-type rules; a jump past
  the end fails). Scenarios tried: an administrator jump retargeted, a rule added next to the
  soos line, a rule reordered -> all refused (ILC4 jump tolerance test); the documented Arch
  `system-auth` edit -> restored. A backup whose original is gone is no longer resurrected.
  Accepted residual (documented in the ADR): a rule removed by the administrator after the
  backup comes back; no gate is dropped. PASS.
- **#535 (include parents)**: `pam_included_by_jumping_parent` follows `include` and
  `@include` upwards across `/etc/pam.d`, `/usr/lib/pam.d` and `/usr/etc/pam.d` for at most 8
  rounds and fails closed at the bound; `substack` parents are excluded (correct: a parent jump
  skips a substack as one module). Associative-array subscripts come from file content but
  are not re-evaluated in bash associative arrays, so there is no injection. A jump inside a
  comment over-approximates in the fail-closed direction. PASS.
- **#534 (authselect)**: `uninstall.sh` no longer falls back to a stock profile; an empty or
  `custom/soos*` record keeps `custom/soos` and prints the manual command (ILC6). RPM `%post`
  writes the record via `mktemp` + `sync` + `mv` and warns with the manual command on any
  failure; `%preun` tries the recorded selection with stderr visible and announces any stock
  fallback as feature-less (ILC7). Keeping a fallback in `%preun` is justified (rpm deletes the
  custom profile files right after the scriptlet, GitHub #145). PASS.
- **#556 (purge)**: Debian `postrm purge` destroys `master.key`, `evidence.key` and
  `.master.key.upgrade` first (`shred -u`, `rm -f` fallback, symlinks unlinked and never
  followed), refuses a symlinked `/var/lib/soos`, keeps only a non-symlinked
  `state/pam-backup`, then removes the rest. `uninstall.sh --purge-data` calls `destroy_keys`
  before anything else. pacman and rpm print where the data and keys remain. The best-effort
  nature of overwriting on journaling filesystems and SSDs is stated. `shred` and `find` are
  in essential packages, so `postrm purge` has its tools. PASS.
- **#557 (companion)**: `uninstall.sh` only tests the existence of four per-user marker paths
  under homes from `<destdir>/etc/passwd` and a validated `SUDO_USER`; it never runs
  `systemctl --user`, `runuser` or Tailscale (ILC5 static half). A found companion yields
  exit 2 and no "cleanly uninstalled" banner; an incomplete PAM rollback (exit 1) still
  dominates because it is checked first. Existing `--destdir` callers
  (`crates/admin-cli/tests/network_lock_*`) stage no `etc/passwd`, so they still exit 0
  (re-run: pass). PASS.
- **#599 / #606 (update restarts)**: `install_remote.sh` `try-restart`s both user units after
  `daemon-reload` (both units are always installed by the same function, so a "unit not
  found" status does not arise from a normal install; a failure only warns). Debian
  `postinst` (only with `$2` set, i.e. an upgrade), RPM `%postun` (`$1 -ge 1`), Arch
  `post_upgrade` and `setup.sh` (after a successful or not-ready `install.sh`, bounded by
  `SENDER_UNIT_TIMEOUT_S`, non-fatal) try-restart every enabled `soos-push-sender@<digits>`
  instance; non-digit names never reach `systemctl`. Stopped instances stay stopped. PASS.

### PAM Concurrency & Deadlines

`crates/pam` is not touched. No Tokio, thread or blocking call is added to the PAM module.
Shell-side `systemctl` calls in `setup.sh` are bounded by `run_bounded`. Package scriptlet
calls are `try-restart` (a no-op for a stopped unit). PASS.

### Panic Safety & Fail-Closed

No Rust production code changed, so there is no new `unwrap`/`expect` in PAM or FFI paths. No
path turns an error into `PAM_SUCCESS`. Every new uninstaller failure (write, fsync, strip,
stale backup, jumping parent, missing temporary file) keeps `pam_soos.so` (which degrades to
`PAM_IGNORE`) and exits 1. The test file uses `expect`/`unwrap` only in test code. PASS.

### Test Integrity & Anti-Weakening

The step 3 listing shows only additions. The ILC tests are red against the pre-fix scripts
(21 of 25 fail; the 4 passing ones are controls). They execute the real scripts
(`uninstall.sh` with `--destdir`, `postrm`, RPM scriptlet fragments extracted from the spec)
with stubbed `grep`, `sync`, `authselect` and `systemctl` in `PATH`, not mocks of the logic
under test. The static halves complement but do not replace the behavioral tests. PASS.

### Memory, Bounds & Secrets

No secrets are logged: the uninstaller only names companion file paths and never reads them.
Key files are destroyed, never printed. Temporary files are created with `mktemp` in
root-owned directories and removed on every path. The include walk is bounded (8 rounds).
PASS.

### Supply Chain & Automation

No `Cargo.*`, `deny.toml`, `.github/` or `.githooks/` change. The `scripts/` changes add no
download, no network access and no external tool beyond coreutils (`shred`, `sync`). PASS.

### English-Only Policy

All added code, comments, docs, the ADR, the walkthrough and the four commit messages are in
English. No owner-host data: the only home path in the diff is the synthetic `/home/alice`
test fixture; nothing comes from `target/security-review/`. Commit subjects are under 72
characters with a single scope and the required trailer. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `scripts/uninstall.sh` (residual strip loop, `-L "${pam_file}.soos-backup"`) —
  a symlinked `*.soos-backup`, which the restore loop silently ignores, now blocks the
  jump-free strip of its original and makes the rollback incomplete (exit 1). This is a
  stricter, fail-closed change and acceptable, but it is not stated in the ADR; consider a
  dedicated warning in the restore loop for a symlinked backup.
- **[MINOR]** `scripts/install.sh` (outside the diff, documented as "Not done" in the ADR) —
  running `install.sh` on its own still does not restart a running push sender because the
  existing PSS11 contract forbids it; #606 is fixed for every package path and for `setup.sh`,
  and the manual command is documented. The open owner question should stay tracked.
- **[MINOR]** `scripts/uninstall.sh` (`atomic_replace`) — after a failed directory fsync the
  new content is already in place while the caller reports a failure and keeps the backup; a
  re-run restores the same content again, so the outcome is safe, but the warning ("write or
  fsync failure") could say that the file may already hold the new content.

## 5. Final Verdict

**VERDICT: APPROVED**
