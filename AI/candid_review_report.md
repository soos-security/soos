# Candid Review Report

- **Date**: 2026-11-20
- **Target Branch**: `fix/install-lifecycle`
- **Base (merge-base)**: `0cce947`
- **Reviewed-Diff-Fingerprint**: `5ff2de8c0e47e10fa4dd5eac4f599e6a3a90df953bafb3214c248ca40655af6e`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_install_lifecycle.md`, `AI/walkthroughs/263_install_lifecycle.md`,
  `Docs/DISTRIBUTION_DEPLOYMENT.md`, `Docs/PACKAGING_AND_PROVISIONING.md`,
  `Docs/REMOTE_COMPANION.md`, `README.md`, `packaging/arch/soos.install`,
  `packaging/debian/postinst`, `packaging/debian/postrm`, `packaging/rpm/soos.spec`,
  `scripts/install_remote.sh`, `scripts/uninstall.sh`, `tests/docker/test_packages.sh`,
  `tests/invariants/src/install_lifecycle_contract.rs`, `tests/invariants/src/lib.rs`

## 1. Executive Summary

Security review batch 7 (GitHub #484; findings #534, #535, #536, #556, #557, #576, #599, #606,
#643). Most of the fixes are correct and respect the fix-design caveats of the finding issues:
the RPM `%preun` keeps a stock fallback (rpm deletes `custom/soos` next, #145) but announces it;
the Debian purge destroys the keys first and keeps `state/pam-backup`; the uninstaller never
drives a user manager or Tailscale; `install_remote.sh` prints and never runs the Tailscale
teardown. The new contract (ILC1-ILC12, 22 tests) is green on the branch, and 19 of its 22
tests fail when the six production files are reverted to `origin/main`.

Two defects block the merge:

1. **MAJOR**: the stale-backup check of #576 refuses the hand-made Arch `system-auth.soos-backup`
   that `Docs/DISTRIBUTION_DEPLOYMENT.md` §5.2 tells users to create. The documented soos edit
   widens two existing jumps, so the documented Arch uninstall now always ends with exit 1, and the
   recovery hint it prints leaves those jumps widened. The docs claim the opposite.
2. **MAJOR**: #606 is only partly fixed. The deferral rationale (PSS11 pins `install.sh`) does not
   cover `scripts/setup.sh`, which the finding names and which is the main source-install update
   path. The deferral is also called an "owner decision", but no such decision is on record.

**VERDICT: CHANGES_REQUESTED.**

## 2. Test Changes (mechanical listing from step 3)

- Test files touched: `tests/docker/test_packages.sh` (additions only: a Debian `dpkg --purge`
  case after the existing `dpkg -r`), `tests/invariants/src/install_lifecycle_contract.rs` (new
  file), `tests/invariants/src/lib.rs` (one new `mod` line plus doc comment).
- Removed or changed assertions (`^-.*assert|#[test]|...`): **none**.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): **none**.
- Inline `mod tests` changes: **none**.
- No existing test was modified. The batch-3 default-migration exception is not used.
- Red check: with `scripts/uninstall.sh`, `scripts/install_remote.sh`,
  `packaging/rpm/soos.spec`, `packaging/debian/{postrm,postinst}` and `packaging/arch/soos.install`
  reverted to `origin/main`, 19 of the 22 ILC tests fail. The three that pass are
  `ilc3_substack_and_jump_free_parents_do_not_block` and `ilc5_uninstaller_never_drives_the_user_manager`
  (negative guards that were already true) and `ilc12_docs_adr_and_walkthrough` (it checks the
  docs only). The tests go green again once the branch files are restored.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **#576 stale backups**: the strip-then-subsequence rule is correct for the
  `soos-admin gdm enable` backup. The current file is the backup plus a managed block, so it is
  restored. It is also correct for an added gate, which is refused. **FINDING** for the
  documented Arch flow: I reproduced `Docs/DISTRIBUTION_DEPLOYMENT.md` §5.2 in a `--destdir`
  sandbox, with the stock pambase stack as `system-auth.soos-backup` and
  `packaging/pam/arch/system-auth` as `system-auth`. Edits 3 and 4 of §5.2 change
  `pam_systemd_home.so` from `success=2` to `success=3` and `pam_unix.so` from `success=1` to
  `success=2`. After the `pam_soos.so` lines are removed, those two rules differ from the backup,
  so the backup is refused as "stale". The residual loop then refuses the file because of the
  pending backup. Result: exit 1, `pam_soos.so` kept, both files kept. The printed recovery
  ("remove the soos lines from system-auth by hand, delete the backup, run again") leaves the
  widened jumps in place. A user who follows it gets an Arch stack whose `pam_unix` jump overshoots
  `pam_permit.so`. Section 5.2 of the docs, edited in this diff, still says the backup "is restored
  automatically as long as the only later change to `system-auth` is the soos edit below".
- **#535 include parents**: `pam_included_by_jumping_parent` follows `include`/`@include` upwards
  through `/etc/pam.d`, `/usr/lib/pam.d` and `/usr/etc/pam.d`, ignores `substack`, and fails
  closed when it reaches the 8-round bound. I tried a jump-free child, a direct jumping parent, a
  two-level `@include` chain and a substack parent; ILC3 exercises all of them. The exact-snapshot
  branch is still exempt from the parent check. The verifier lists this as a residual, and the
  SHA256SUMS verify step warns about it. PASS.
- **#643/#536**: grep status above 1 is fatal, a line-count check covers a short write, the copy
  lives in the PAM directory, and `atomic_replace` checks both fsyncs, with every caller testing
  its status. PASS.
- **#534**: `uninstall.sh` keeps `custom/soos` when no usable record exists. Because the
  authselect files in `/etc/pam.d` are symlinks that still load `pam_soos.so`, the rollback is
  marked incomplete and `pam_soos.so` is kept (exit 1). RPM `%post` writes through a temporary
  file, `sync` and a rename, and warns with the manual command. `%preun` tries the recorded
  selection with stderr visible and announces any stock fallback as feature-less. This follows the
  caveat. PASS.
- **#556**: Debian purge destroys the keys first (a symlink is unlinked and never followed), keeps
  `state/pam-backup` and removes an empty `/etc/soos`. Arch and RPM print the kept data and the
  wipe command. `uninstall.sh --purge-data` destroys the keys first, and `--dry-run` exits before
  any change (line 187). PASS.
- **#557**: companion detection only tests whether files exist. It reads homes from
  `<destdir>/etc/passwd` plus a regex-validated `SUDO_USER` and ends with exit 2. Exit 1 for an
  incomplete PAM rollback takes precedence. No caller in `scripts/` treats the uninstaller's exit
  status. PASS.
- **#599**: `try-restart` follows `daemon-reload` and never enables a unit. `--uninstall` prints
  the Tailscale teardown and never runs it. PASS.
- **#606**: the package hooks restart only `soos-push-sender@<digits>` instances whose socket is
  enabled (the socket is `WantedBy=sockets.target`), on upgrade paths only. **FINDING**: the
  source-install update path is not fixed (see section 4).

### PAM Concurrency & Deadlines

No Rust PAM code changed. The shell changes add no blocking call to any PAM path. PASS.

### Panic Safety & Fail-Closed

No `crates/pam` change. No path turns an error into `PAM_SUCCESS`. Every new uninstall failure
path keeps `pam_soos.so`, which degrades to `PAM_IGNORE`. One gap: the unchecked
`mktemp` at `scripts/uninstall.sh:431` and `:623` aborts the script under `set -e` without the
INCOMPLETE summary. MINOR. Before this diff, line 623 called an unchecked `mktemp` in `/tmp`.

### Test Integrity & Anti-Weakening

Section 2 shows no removed or changed assertion. The new tests are behavioural: they run
`uninstall.sh` with a `--destdir` stage and PATH stubs for `grep`, `sync` and `authselect`, and
they run the RPM fragments and `postrm` in a sandbox. Gap: ILC4 has no case for the documented
Arch backup with widened jumps, which is why the first MAJOR finding went unnoticed.

### Memory, Bounds & Secrets

Temporary files are created by `mktemp` with mode 0600 in root-only directories. Keys are
destroyed with `shred -u`, with an `rm` fallback, and symlinks are never followed. No secret is
printed: the companion warning names only file paths. The include walk is bounded at 8 rounds.
PASS.

### Supply Chain & Automation

No `Cargo.*`, `deny.toml`, `.github/` or hook change. PASS.

### English-Only Policy

Everything is in English. The patch contains no accented characters. The only home path is the
fixture `/home/alice`. No host-specific or private review material is included. PASS.

## 4. Detailed Findings & Action Items

- **[MAJOR]** `scripts/uninstall.sh:429-441` (`strip_soos_rules` plus
  `backup_keeps_current_rules`) together with `Docs/DISTRIBUTION_DEPLOYMENT.md:573-575`: the
  hand-made Arch `system-auth.soos-backup` that §5.2 documents is always refused as stale. The
  documented soos edit changes the `success=N` of the `pam_systemd_home.so` and `pam_unix.so`
  rules, and those rules survive the `pam_soos.so` strip. The documented Arch uninstall now exits 1
  with `pam_soos.so` kept. The printed manual fix leaves the widened jumps behind, and the docs
  promise automatic restoration. Required: make the documented edit restorable without
  re-opening #576. One option is to compare rules with the numeric jump value of a control
  normalised only when the rest of the rule is identical and no rule was added or removed. Another
  is to accept the backup when the stripped current file equals the backup with the published
  snippet edit applied. Then add an ILC4 case built from the stock stack and
  `packaging/pam/arch/system-auth` that asserts the backup is restored with exit 0. Also correct
  the stale-backup recovery hint so that it says to restore the original jump values, or to restore
  from the backup after a manual merge.
- **[MAJOR]** `AI/walkthroughs/263_install_lifecycle.md:95-99` and `AI/DECISIONS.md` (new ADR,
  item 8): for #606, `scripts/setup.sh` is not changed. The finding names `setup.sh:2477`, and
  setup is the main source-install update path: it re-runs `install.sh`, then makes an
  `enable --now` of the socket, which does nothing for an active socket. The deferral rationale,
  "PSS11 forbids any `systemctl` call on the sender in `install.sh`", does not apply to `setup.sh`.
  The deferral is also labelled an "owner decision", but none is on record. Required: either have
  the root half of `setup.sh` `try-restart soos-push-sender@<uid>.service` after `install.sh` has
  replaced the binary (digit-only uid, bounded like the other setup `systemctl` calls, with a
  contract test), or record the remaining `install.sh`/`setup.sh` half as an open owner question.
  In the second case, reword "owner decision" in the ADR and walkthrough, and do not close #606 in
  the PR body (only partly fixed).
- **[MINOR]** `scripts/uninstall.sh:431` and `:623`: `mktemp` in `${TARGET_PAM_D}` is unchecked.
  Under `set -e` a full `/etc` aborts the uninstall halfway without the INCOMPLETE summary.
  Handle the failure as `|| { warn ...; PAM_ROLLBACK_INCOMPLETE=true; continue; }`.
- **[MINOR]** `packaging/rpm/soos.spec:174-177`: a host without an authselect configuration
  (`authselect current` fails) now prints a two-line WARNING on every install and upgrade.
  Consider wording it as information when no authselect configuration exists, because there are no
  features to lose.
- **[SUGGESTION]** RPM `%preun`: the verifier's optional step, retrying the recorded profile id
  with its features one by one before a bare stock profile, would shrink the residual of #534.

## 5. Final Verdict

**VERDICT: CHANGES_REQUESTED**
