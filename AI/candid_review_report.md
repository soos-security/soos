# Candid Review Report

- **Date**: 2026-12-18
- **Target Branch**: `feat/soos-app-entry-point`
- **Base (merge-base)**: `9f9e15de`
- **Reviewed-Diff-Fingerprint**: `5acf48f069ecbe7bba44e4a7b738fe20ad0b060816bf9bfde94e50b3185aed16`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/443_soos_app_entry_point.md`, `Docs/GUI_APPLICATION.md`, `Docs/NIXOS.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/README.md`, `README.md`, `crates/gui/Cargo.toml`, `crates/gui/src/args.rs`, `crates/gui/src/entry_point.rs`, `crates/gui/src/lib.rs`, `crates/gui/src/main.rs`, `crates/gui/tests/it/entry_point_tests.rs`, `crates/gui/tests/it/main.rs`, `nix/package.nix`, `packaging/arch/PKGBUILD`, `packaging/desktop/io.github.soos_security.soos.desktop`, `packaging/desktop/io.github.soos_security.soos.metainfo.xml`, `packaging/rpm/soos.spec`, `scripts/install.sh`, `scripts/setup.sh`, `scripts/uninstall.sh`, `tests/docker/pam_rollback_test.sh`, `tests/docker/push_sender_system_unit_test.sh`, `tests/invariants/src/app_entry_point_contract.rs`, `tests/invariants/src/desktop_metadata_contract.rs`, `tests/invariants/src/installer_contract.rs`, `tests/invariants/src/lib.rs`, `tests/invariants/src/lockscreen_installer_contract.rs`, `tests/invariants/src/onboarding_packaging_contract.rs`, `tests/invariants/src/polkit_actions_contract.rs`, `tests/invariants/src/push_sender_system_contract.rs`, `tests/invariants/src/readme_contract.rs`, `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/setup_deps_contract.rs`, `tests/invariants/src/setup_user_phase_contract.rs`

## 1. Executive Summary

GitHub #832 PR 1 renames the program of the `soos-gui` package to `soos` (`autobins = false`, one
`[[bin]] name = "soos"`) and keeps `soos-gui` as a deprecated alias: a relative symbolic link
`soos-gui -> soos` made by `install.sh` (new journaled `tracked_symlink`), the PKGBUILD, the RPM
spec and the Nix package. The desktop entry, AppStream `<binary>`, `uninstall.sh`, the
`setup.sh` up-to-date check, the Docker staging scripts and the contract fixtures follow. The GUI
logs a one-time notice when `argv[0]` ends in `soos-gui`; the check gates nothing else.

No CRITICAL or MAJOR defect found. Two MINOR robustness notes and one SUGGESTION are listed in
section 4; none blocks the merge.

Verification run by this reviewer (shared target, build lock held): `bash -n` on the five changed
shell scripts (all OK); `cargo test -p soos-gui --test it -- entry_point` (3 passed);
`cargo test -p soos-invariants --lib` with filters `app_entry_point` (7 passed), `installer`
(76 passed), `desktop_metadata` (10 passed), `readme_contract onboarding_packaging` (22 passed).

## 2. Test Changes

Mechanical listing (frozen patch): one removed assertion line,
`desktop_metadata_contract.rs` `assert_eq!(binaries, ["soos-gui"])` replaced by
`assert_eq!(binaries, ["soos"])`. No `#[ignore]`, `should_panic`, tolerance or inline test module
change.

Per changed test file:
- `desktop_metadata_contract.rs`: `REQUIRED` artifact list, DSK1 `Exec`, DSK2 `<binary>` now
  `soos`. Same strength (exact equality), required by the rename (ADR 2026-12-18, AEP8).
- `installer_contract.rs`: `REQUIRED_ARTIFACTS` and the expected staged path/mode
  `usr/bin/soos` 0755 (same strength); four helpers made `pub(crate)` for reuse, no logic change.
- `lockscreen_installer_contract.rs`: fixture list; LKI2 now deletes the `soos` artifact to prove a
  required artifact stays mandatory (same assertion, renamed artifact); setup stubs stage `soos` and
  create the alias link so `system_up_to_date` sees a current install.
- `onboarding_packaging_contract.rs`: RPM `%install`/`%files` and PKGBUILD needles now name `soos`.
  The `soos-gui` `%files` entry and link are asserted by the new AEP6, so coverage is kept.
- `polkit_actions_contract.rs`, `push_sender_system_contract.rs`, `setup_contract.rs`,
  `setup_deps_contract.rs`, `setup_user_phase_contract.rs`: fixture artifact names and stub
  installers (`soos` plus `ln -sfn soos .../soos-gui`). Setup-only changes, no assertion touched.
- `readme_contract.rs`: needle `soos-gui` -> "the `soos` app" in `COMPANION_DEFAULT_NEEDLES`; same
  count and strength, required because the README security section now names the app `soos`.
- `tests/docker/*.sh`: staging names and the rollback leftover list (adds `/usr/bin/soos`, keeps
  `/usr/bin/soos-gui`): strengthened.
- New: `crates/gui/tests/it/entry_point_tests.rs` (AEP1–AEP2) and
  `tests/invariants/src/app_entry_point_contract.rs` (AEP3–AEP9). They fail against plausible wrong
  implementations (a copied binary instead of a link, an absolute link target, a missing `%files`
  entry, a substring alias match such as `xsoos-gui`).

No test weakening found.

## 3. Deep Reasoning Audit

### Logic & Architecture
- `tracked_symlink` (`scripts/install.sh:960`): mirrors `tracked_install`. Existing directory at
  `soos-gui` -> refused, `return 1` under `set -e` triggers the rollback (PASS). Existing regular file
  or link -> `cp -a` backup (copies the link itself, not its target) and journaled restore (PASS).
  New path -> `JOURNAL_FILES`, removed on rollback (PASS). Link made under a temp name in the same
  directory and renamed with `mv -fT`, so a link-to-directory at the destination is replaced, not
  entered (PASS). Target is the bare relative `soos`, correct under any `--destdir`/`--prefix`
  because both files live in `TARGET_BIN_DIR` (PASS, AEP3 checks `read_link == "soos"`).
- Rollback restore over the new link: `mv -f` of the restored regular file onto a link to a regular
  file (or a dangling link if `soos` was already removed) replaces the link (PASS).
- `--allow-missing` without the `soos` artifact: the link is skipped, no dangling alias (PASS).
- `setup.sh system_up_to_date`: compares `soos` and requires `readlink == soos`, so an older install
  with a `soos-gui` program is reinstalled (PASS, AEP7).
- Old-name consumers searched: polkit `exec.path` names only `soos-admin`/`soos-enroll` (unchanged);
  no systemd unit, autostart entry, CI workflow, Docker file, `build_*.sh`, Debian rules (uses
  `install.sh`) or capture script invokes the `soos-gui` program; `cargo -p soos-gui` callers keep
  working (package name unchanged). In-tree `GuiArgs::try_parse_from(["soos-gui", ...])` calls only
  pass argv[0] to clap and are unaffected. IPC `service` and audit `SYSLOG_IDENTIFIER` stay
  `soos-gui` by design (documented) (PASS).
- Nix: `wrapProgram "$out/bin/soos"` then `ln -s soos "$out/bin/soos-gui"`; makeWrapper's
  `exec -a "$0"` keeps argv[0] so the notice still fires through the alias; `.soos-gui-wrapped`
  style names are covered as negatives in AEP2 (PASS).
- Package upgrades: file-to-symlink type changes are handled by pacman, rpm and dpkg (PASS).

### PAM Concurrency & Deadlines
No change to `crates/pam` or the daemon. N/A (PASS).

### Panic Safety & Fail-Closed
`started_through_deprecated_alias` uses `Path::file_name` equality, no indexing or unwrap; an empty
or non-UTF-8 argv[0] is "not the alias". It only selects a `tracing::warn!` after the logging
subscriber is installed and gates no behavior, so trusting argv[0] is harmless (PASS).

### Test Integrity & Anti-Weakening
See section 2. All migrations are required by the rename and keep or raise strength (PASS).

### Memory, Bounds & Secrets
The notice is a constant string naming no path, user or argument (asserted, AEP2). No new I/O
(PASS).

### Supply Chain & Automation
No dependency, `deny.toml` or workflow change. Shell changes pass `bash -n` (PASS).

### English-Only Policy
All code, comments and documentation in the diff are English (PASS).

## 4. Detailed Findings & Action Items

- **[MINOR]** `tests/docker/pam_rollback_test.sh:252` — the leftover check uses `[[ ! -e ... ]]`,
  which is true for a dangling symbolic link; a rollback that removed `/usr/bin/soos` but left the
  `soos-gui` link behind would pass. Use `[[ ! -e x && ! -L x ]]` for the leftover list in a later
  change (the current journal logic does remove the link, so no shipped defect).
- **[MINOR]** `AI/VERIFICATION_MATRIX.md` AEP4 says "journaled, restored by the rollback", but
  `test_aep4_install_sh_replaces_an_older_soos_gui_program` only checks the forward path; no
  automated test forces a failure after `tracked_symlink` and checks the older `soos-gui` program
  is restored. The code path is the same journal as `tracked_install` and reads correct; consider a
  rollback case in a follow-up.
- **[SUGGESTION]** `scripts/uninstall.sh:815`, `scripts/install.sh:1111` — `/usr/bin/soos` is a
  generic name; `install.sh` overwrites (with a rollback backup) and `uninstall.sh` removes whatever
  file is there, without checking it is ours. The same pattern already applies to every other soos
  binary and package managers detect file conflicts, and no known distribution package ships
  `/usr/bin/soos`; worth a sentence in the ADR if a collision is ever reported.

## 5. Final Verdict

**VERDICT: APPROVED**
