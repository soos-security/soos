# Candid Review Report

- **Date**: 2026-11-20
- **Target Branch**: `fix/install-lifecycle`
- **Base (merge-base)**: `0cce947`
- **Review round**: 2 (after the round 1 CHANGES_REQUESTED of fingerprint `5ff2de8c...`)
- **Reviewed-Diff-Fingerprint**: `d534e3f381d6e3d7dd87289cdcb86130592a88194fa08fb6484fa6a08eabdd63`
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
#643). Round 1 raised two MAJOR findings: the documented Arch `system-auth.soos-backup` was
always refused as stale (#576), and #606 left the `scripts/setup.sh` update path unfixed with a
deferral wrongly called an owner decision. Round 2 fixes both:

- `scripts/uninstall.sh` adds `backup_differs_only_by_soos_jumps`, a second, narrower acceptance
  rule. It accepts a backup only when the non-soos rules match one for one, in order, with the
  same shape once the bracketed `=<digits>` are masked, and every differing jump lands, in both
  files, on the same rule, never on a `pam_soos.so` rule. A managed block or any
  `include`/`substack`/`@include` line refuses the tolerance. The recovery hint now names the
  jump values, and both PAM-directory `mktemp` calls are checked (round 1 MINOR).
- `scripts/setup.sh` try-restarts every enabled `soos-push-sender@<digits>` instance right after a
  successful (or not-ready, exit 70) `install.sh` run, with bounded calls and a non-fatal warning.
  The `install.sh`-alone half is recorded as an open owner question (PSS11) in the ADR,
  walkthrough, matrix and docs.

The new tests fail on the round 1 code (checked) and pass on the branch. No existing test was
modified. I found no CRITICAL or MAJOR defect.

**VERDICT: APPROVED.**

## 2. Test Changes (mechanical listing from step 3)

- Test files touched: `tests/docker/test_packages.sh` (additions only: a Debian `dpkg --purge`
  case), `tests/invariants/src/install_lifecycle_contract.rs` (new file),
  `tests/invariants/src/lib.rs` (one new `mod` line and its doc comment).
- Removed or changed assertions (`^-.*assert|#[test]|...`): **none**.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): **none** (the two grep
  hits are prose in the ADR and a test name, not escape hatches).
- Inline `mod tests` changes: **none**.
- The batch-3 default-migration exception is not used.
- Red check for round 2: with `scripts/uninstall.sh` and `scripts/setup.sh` taken from the round 1
  commit (`HEAD~1`), `test_ilc4_documented_arch_edit_backup_is_restored`,
  `test_ilc4_jump_tolerance_never_discards_a_later_change` and
  `test_ilc10_setup_restarts_running_sender_instances_after_install` fail. Once the branch files are
  restored, all 948 `soos-invariants` tests pass (`--test-threads=4`).

## 3. Deep Reasoning Audit

### Logic & Architecture

- **#576 jump tolerance**: I extracted `backup_differs_only_by_soos_jumps` and ran it against
  synthetic stacks:
  - the documented widening (`success=1` to `success=2` over an inserted `pam_soos.so`) is
    accepted (0);
  - a retargeted jump (`success=3`, which skips one more real module) is refused (1);
  - a widened jump whose soos rule sits after the next module but still lands on the same real
    rule is accepted (0). This is correct, because the behaviour is identical;
  - `auth` and `account` rules interleaved are accepted (0). Jumps count rules of their own type
    only, which matches Linux-PAM stacks;
  - a backslash continuation line is refused (1);
  - an absolute-path `pam_soos.so` is recognised (0);
  - a backup that itself loads `pam_soos.so` is refused (1);
  - a jump past the end of the stack is refused (1).

  Rule count and order must match, so an added, removed or reordered rule cannot pass this
  path. Control-keyword order and non-numeric values are part of the masked shape. Any read or
  parse error fails closed (refused, both files kept, exit 1). The program also runs under
  `gawk --posix`. ILC4 rebuilds the stock stack from `packaging/pam/arch/system-auth` and checks
  that it is restored with exit 0. It also checks that a retarget, an added rule and an include
  line keep the backup stale. PASS.
- **`Docs/DISTRIBUTION_DEPLOYMENT.md` §5.2** now matches the behaviour, including the manual
  recovery of the jump values. PASS.
- **#606 setup path**: `restart_running_senders` runs only after `install.sh` returns 0 or 70,
  never on the "already done" skip. It globs `${SYSCONFDIR}/systemd/system/sockets.target.wants`,
  the same directory setup uses for every other unit check, and accepts dangling links. It keeps
  only `^[0-9]+$` instances, so `abc`, `1;x` and an empty name are skipped (ILC10). Every
  `systemctl try-restart` goes through `run_bounded "${SENDER_UNIT_TIMEOUT_S}"`. A failure
  prints the manual command and the loop continues. The restart is idempotent and needs no
  rollback journal entry. With a non-default `--sysconfdir` the glob finds nothing, which matches
  setup's existing "not applied" convention for that case. PASS.
- **Unchanged parts from round 1** (#534, #535, #536, #556, #557, #599, #643): re-read in the
  frozen patch with no regression. PASS.

### PAM Concurrency & Deadlines

No Rust PAM code changed. The shell changes add no call on any PAM authentication path. PASS.

### Panic Safety & Fail-Closed

No `crates/pam` change and no path to `PAM_SUCCESS`. Each new failure path (a `mktemp`
failure, a refused tolerance, an awk error) keeps the PAM file and `pam_soos.so`, sets
`PAM_ROLLBACK_INCOMPLETE` and exits 1. A kept module degrades to `PAM_IGNORE`. PASS.

### Test Integrity & Anti-Weakening

Section 2 shows no removed or changed assertion. The new cases are behavioural: they run the real
`uninstall.sh` on a `--destdir` stage, and the real `restart_running_senders` body against a stub
`systemctl`. Each new case fails against a plausible wrong implementation (round 1 code). PASS.

### Memory, Bounds & Secrets

Temporary files are created by `mktemp` in the root-only PAM directory and removed on every path
(ILC4 asserts no leftovers). The awk check holds two small PAM files in memory. Nothing secret is
printed. PASS.

### Supply Chain & Automation

No `Cargo.*`, `deny.toml`, `.github/` or hook change. `cargo fmt --check` and
`cargo clippy -p soos-invariants --all-targets -D warnings` are clean. ShellCheck is not installed
on the review host, so it was not run here. CI runs it. PASS.

### English-Only Policy

All added text is English. The only non-ASCII characters are typographic (`§`, `—`, `✅`). The
only home path is the fixture `/home/alice`. No host-specific or private review material is
included. Findings are referenced only by public issue numbers. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** (carried over, recorded as an owner question in walkthrough 263 §6)
  `packaging/rpm/soos.spec`: a host with no authselect configuration still gets a two-line
  WARNING on every `%post`. Wording it as information would change the new ILC7 assertion, so it
  is left to the owner. Not blocking.
- **[SUGGESTION]** (carried over) RPM `%preun`: retry the recorded features one at a time before
  falling back to a bare stock profile.
- **[SUGGESTION]** `scripts/uninstall.sh` `backup_differs_only_by_soos_jumps`: it is only
  exercised under the host awk (gawk) in CI. A Debian-image run of ILC4 under `mawk` would pin
  portability. The program uses only POSIX awk constructs, so this is low risk.

## 5. Final Verdict

**VERDICT: APPROVED**
