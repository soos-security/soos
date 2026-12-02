# Walkthrough 263 — Uninstall, Purge and Update Lifecycle (Security Review Batch 7)

- **Date**: 2026-11-20
- **Issue**: GitHub #484 (security review 2026-11-10, batch 7; tracking issue #477), findings
  #534 `G205-01`, #535 `G205-02`, #536 `G205-03`, #556 `INST-01`, #557 `INST-02`,
  #576 `PSTK-03`, #599 `RCFG-04`, #606 `RPSHC-01`, #643 `XFSR-02` (no backlog id) —
  **Branch**: `fix/install-lifecycle`
- **Matrix criteria**: ILC1–ILC12
- **ADR**: "[2026-11-20] Uninstall, Purge and Update Lifecycle"
- **Spec**: `AI/architect_spec_install_lifecycle.md`

## 1. Context & Objectives

The review found that the lifecycle around the install was weaker than the install itself:
`scripts/uninstall.sh` could publish an empty PAM file when `grep` failed, ignored fsync
failures, edited a file whose including parent counts its modules in a `success=N` jump,
restored stale `*.soos-backup` copies over later PAM changes, fell back to an authselect profile
without the recorded features, and printed "cleanly uninstalled" while the per-user remote
companion kept unlocking the PC over Tailscale and Funnel. A Debian purge left both keys and every
template on disk, and no update path restarted the running push sender or companion. The batch
defuses attack chains CH-REMOTE-01 and CH-LOCAL-01 (the documented response no longer hides a
running companion) and CH-LOCAL-10 (a Debian purge destroys the keys and the templates).

## 2. Plan evaluation

`AI/plan_evaluator_report.md` verified every fact cited by the spec against `0cce947` (each
defect was present) and applied the verifier caveats of the findings: the RPM `%preun` cannot
keep `custom/soos` (rpm deletes the profile files right after it, GitHub #145), only
`include`/`@include` parents count (a `substack` is skipped as one unit), callers never rely on
`set -e` after a failed `atomic_replace`, keys are destroyed first and the PAM snapshot is kept,
the uninstaller never drives another user's manager or Tailscale, and `install_remote.sh` prints
the Serve/Funnel teardown instead of running it. Verdict APPROVED; Revision 1 (developer phase)
re-evaluated the two changes in §4.

## 3. Design

- **`scripts/uninstall.sh`**
  - `atomic_replace`: temporary file in the target directory, checked `sync` of the file,
    rename, checked `sync` of the directory; every caller turns a failure into an incomplete
    rollback (file and `pam_soos.so` kept, exit 1) (#536).
  - Residual `pam_soos.so` lines: the stripped copy lives in the PAM directory, the `grep`
    status is checked and the line count must match the original's non-`pam_soos.so` lines
    (#643); a jump-free file is edited only when no `include`/`@include` parent (followed upwards
    in `/etc/pam.d`, `/usr/lib/pam.d`, `/usr/etc/pam.d`, at most 8 rounds, the bound fails closed)
    holds a numeric jump (#535); a file whose backup was refused is never half-edited.
  - Backups: restored only when the current file without the soos rules (the
    `soos-admin gdm enable` managed block and every `pam_soos.so` line) keeps its active rules,
    in order, in the backup, or when it differs from the backup only by those soos rules and by
    numeric jump values that land on the same rules in both files (the widened jumps of the
    documented Arch `system-auth` edit; no tolerance with the managed block or an include or
    substack line); otherwise both files are kept, the hint asks to restore the original jump
    values too, and the run exits 1; an orphan backup is not resurrected (#576).
  - authselect: a missing or unusable record keeps `custom/soos` with the manual command (#534).
  - `--purge-data`: the keys are destroyed first (`shred -u`, `rm -f` fallback, a link removed,
    never followed) (#556).
  - Remote companion: existence test of the companion unit and binary in every home of
    `<destdir>/etc/passwd` and of a valid `SUDO_USER`; the warning names
    `scripts/install_remote.sh --uninstall`, `tailscale serve reset` /
    `tailscale funnel --https=443 off` and the kept `~/.config/soos` stores; exit 2 instead of
    "cleanly uninstalled" (exit 1 dominates). No `systemctl --user`, `runuser` or Tailscale
    command is run (#557).
- **Packages**: Debian `postrm purge` destroys the keys, then the state (keeping
  `state/pam-backup` when present) and removes an empty `/etc/soos`; the Arch `post_remove` and
  the RPM `%postun` (erase) print the kept data and the wipe command (#556). The RPM `%post`
  writes the authselect record through a temporary file, `sync` and a rename and warns on
  failure; `%preun` tries the record with its errors visible and announces a feature-less
  fallback (#534). Debian `postinst configure <old>`, RPM `%postun` (upgrade) and Arch
  `post_upgrade` `try-restart` every enabled `soos-push-sender@<digits>` instance (#606).
- **`scripts/setup.sh`**: the root half `try-restart`s every enabled `soos-push-sender@<digits>`
  instance right after its `scripts/install.sh` run replaced the files (exit 0 or 70), bounded by
  `SENDER_UNIT_TIMEOUT_S`; a failure is a warning with the manual command; a skipped system
  phase restarts nothing (#606, main source-update path).
- **`scripts/install_remote.sh`**: `try-restart` of both user units after `daemon-reload` (never
  an enable); `--uninstall` prints the Serve/Funnel teardown and names the kept stores (#599).

## 4. Tests

- **Contract** `tests/invariants/src/install_lifecycle_contract.rs` (ILC1–ILC12): the real
  `uninstall.sh` in a `--destdir` staging tree with `PATH` stubs (a `grep` failing only on the
  strip, a failing `sync`), RPM scriptlet fragments extracted between fixed anchors and run
  against a stub `authselect`, the Debian `postrm` with the literal paths substituted by
  temporary directories, `install_remote.sh` with stub `cargo` and `systemctl`, plus static
  checks of every update path. The behaviours were absent at `0cce947` (plan report §2).
- **Docker**: a `dpkg --purge` case in `tests/docker/test_packages.sh` (keys, templates,
  evidence and models gone).
- **Revision 1**: byte equality for the stale-backup rule (the verifier's first proposal) broke
  the existing contract `tests::test_uninstall_restores_pam_config` (#26.3: a backup whose
  comment differs is restored). The subsequence rule keeps that contract unchanged and still
  refuses every added, changed or reordered rule. The same contract then exposed an `awk` defect
  of the first implementation: with a current file that has no rule left, `NR == FNR` also held
  for the backup's lines; the comparison now tests `FILENAME == ARGV[1]`.
- **Revision 2 (candid review round 1)**: two new ILC4 cases build the stock pambase stack from
  `packaging/pam/arch/system-auth` (the documented edit undone) and assert the restore with
  exit 0, and that a retargeted jump, an added rule or an include still make the backup stale
  with the jump hint; a new ILC10 case runs the `setup.sh` restart helper against stub
  `systemctl` (digit-only names, a failure reported and the loop continued) and pins its place
  after the `install.sh` call. The new cases fail on the round 1 code.
- **No existing test was modified.**

## 5. Verification

`cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets --all-features --
-D warnings`, `cargo test --locked -p soos-invariants` (whole suite green), `bash -n` and
ShellCheck of the touched scripts and package hooks. The Docker package matrix runs in CI.

## 6. Accepted residuals and deferrals

- **#606, `scripts/install.sh` run on its own (open owner question)**: it does not restart
  running sender instances, because the existing contract PSS11 forbids any `systemctl` call on
  the sender in `install.sh`; changing that contract needs the owner. The docs give the manual
  `sudo systemctl try-restart 'soos-push-sender@*.service'`; the package paths and
  `scripts/setup.sh` (the main source-update path) are fixed.
  An idle exit of the sender (deeper hardening) is a follow-up.
- **#576**: a rule the administrator removed after the backup was taken is put back by the
  restore (no gate is dropped). A jump value changed after the backup is reverted only when it
  still lands on the same rule (no change of behaviour is lost).
- **Minor review items not done**: downgrading the RPM `%post` warning for a host without an
  authselect configuration would change the existing ILC7 assertion (`WARNING` when
  `authselect current` fails), so it is left as an owner question; the optional `%preun` retry
  of the recorded features one at a time is not implemented (suggestion).
- **#556**: overwriting keys is best effort on journaling filesystems and SSDs; only full-disk
  encryption or a full disk wipe protects a disposed disk. pacman and rpm have no purge, so they
  only print the wipe command.
- **#557**: a companion installed under a non-default `XDG_CONFIG_HOME` is not detected; the
  system uninstaller never removes the companion itself.
