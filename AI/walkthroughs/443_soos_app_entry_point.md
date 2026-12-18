# Walkthrough 443 — The desktop app is `soos` (GitHub #832 PR 1)

- **Date**: 2026-12-18
- **Issue**: GitHub #832 (PR 1 of 4) — **Branch**: `feat/soos-app-entry-point`
- **ADR**: 2026-12-18 "Two User-Facing Entry Points: `soos` and `soos-cli`"
- **Matrix criteria**: AEP1–AEP9 (AEP10 stays pending: owner desktop check)

## 1. Context

The owner asked for two user-facing entry points: `soos`, the graphical app, and `soos-cli`, one
terminal program for every other option. The issue left three questions open; under the owner's
standing instruction the safest option was taken for each and recorded in the ADR: the
non-interactive subcommands stay (scripts, units, the GUI's `pkexec` calls and the docs use them),
every old command name stays as a deprecated alias for at least one release, and the TUI reuses
the `crates/setup-tui` stack instead of an ncurses binding. The ADR also lists the plan of PRs.
This PR is the first one: the GUI becomes `soos`.

## 2. Change

- **Program name** (`crates/gui/Cargo.toml`): `autobins = false` and one `[[bin]] name = "soos"`.
  The package keeps its name `soos-gui`: renaming it would touch every `-p soos-gui`, the readme
  capture generator id and about thirty contracts for no user-visible gain. Thread names, the IPC
  preview `service` string and the audit `SYSLOG_IDENTIFIER` stay `soos-gui`. clap names the
  program `soos` in `--help` and `--version`.
- **Deprecation notice** (`crates/gui/src/entry_point.rs`): `started_through_deprecated_alias`
  compares the last component of `argv[0]` with `soos-gui`; `main` logs
  `DEPRECATED_ALIAS_NOTICE` once when it matches, before parsing the arguments. Nothing else
  changes for the alias.
- **Alias link everywhere**: `soos-gui` is a relative symbolic link to `soos`.
  `scripts/install.sh` (and the Debian package, which runs it with `--destdir`) has a new
  `tracked_symlink`, the link twin of `tracked_install`: it saves a previous file or link for the
  rollback, journals a new one, and renames a temporary link into place. The link is made only
  when `soos` was installed, and the epilogue gains a step 7 "Open the app: soos".
  `scripts/uninstall.sh` removes both names. The PKGBUILD and the RPM
  spec `ln -s soos` (both names in `%files`); the Nix package links `$out/bin/soos-gui` to the
  wrapped `soos` and sets `mainProgram = "soos"`. `scripts/setup.sh` `system_up_to_date` compares
  `soos` and requires the link, so a host with an older `soos-gui` program is reinstalled.
- **Metadata**: `Exec=soos` in the desktop entry (its `Name` was already `soos`), AppStream
  `<binary>soos</binary>`.
- **Docs**: README (feature table, quick start, screenshot captions, security section),
  `Docs/GUI_APPLICATION.md` (program-name paragraph, example commands),
  `Docs/PACKAGING_AND_PROVISIONING.md` (§4 preflight list, §7 formats, §7.6, §9.3),
  `Docs/NIXOS.md` §2.6, `Docs/README.md`, the workspace trees of `AGENTS.md` and
  `AI/ARCHITECTURE.md`. Prose elsewhere that names the app `soos-gui` (setup messages, the web
  app tour, the GUI's own refusal messages, crate pages) is the wording sweep of PR 4.

## 3. Planned contract migrations

The binary is renamed by the issue, so each assertion that pinned the old program name moves to
the new one; no assertion is removed and every test count is unchanged:

| Contract | Old | New |
|---|---|---|
| `installer_contract::REQUIRED_ARTIFACTS` | `soos-gui` | `soos` |
| `installer_contract::test_install_stages_every_artifact_with_expected_modes` | `("soos-gui", "usr/bin/soos-gui", 0o755)` | `("soos", "usr/bin/soos", 0o755)` |
| `REQUIRED` of `lockscreen_installer_contract`, `polkit_actions_contract`, `push_sender_system_contract`, `desktop_metadata_contract` | `soos-gui` | `soos` |
| `lockscreen_installer_contract` stub cargo, stub install and the "required artifact stays mandatory" removal | `soos-gui` artifact | `soos` artifact (+ `ln -sfn soos .../soos-gui` in the stub install, `chmod` of `soos`) |
| `setup_contract`, `setup_deps_contract`, `setup_user_phase_contract` stub cargo, stub install, fixture artifact list | `soos-gui` | `soos` (+ the alias link in the stub install) |
| `desktop_metadata_contract` DSK entry keys | `("Exec", "soos-gui")` | `("Exec", "soos")` |
| `desktop_metadata_contract` metainfo binaries | `["soos-gui"]` | `["soos"]` |
| `onboarding_packaging_contract::test_rpm_and_arch_recipes_ship_soos_gui` | `target/release/soos-gui %{buildroot}%{_bindir}/soos-gui`, `%{_bindir}/soos-gui`, PKGBUILD `target/release/soos-gui" "${pkgdir}/usr/bin/soos-gui"` | the same with `soos` |
| `readme_contract::COMPANION_DEFAULT_NEEDLES` | `soos-gui` | ``the `soos` app`` |
| `tests/docker/pam_rollback_test.sh` (D0, D6), `tests/docker/push_sender_system_unit_test.sh` | stage `soos-gui` | stage `soos`; D0 also checks that no `/usr/bin/soos` is left behind |

`installer_contract`'s `run_script`, `staging_args` and `combined` became `pub(crate)` for the new
contract. The uninstall test of `lib.rs` still creates a regular `usr/bin/soos-gui` and expects it
removed: unchanged, and it now covers the upgrade from an older install.

## 4. Verification

- `cargo test --locked -p soos-gui --all-features --test it` (AEP1, AEP2).
- `cargo test --locked -p soos-invariants --lib` filtered on every touched contract, then the
  whole library.
- `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets --all-features
  -- -D warnings`, the i686 check of `soos-gui`, `bash -n` of the changed scripts.
- Not run locally: the Docker packaging tests (CI).
