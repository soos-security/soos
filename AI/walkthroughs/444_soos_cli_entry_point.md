# Walkthrough 444 — `soos-cli`, the terminal entry point (GitHub #832 PR 2)

- **Date**: 2026-12-18
- **Issue**: GitHub #832 (PR 2 of 4) — **Branch**: `feat/soos-cli`
- **ADR**: 2026-12-18 "`soos-cli`, the Terminal Entry Point" (PR 2 of, and amending, "Two
  User-Facing Entry Points: `soos` and `soos-cli`")
- **Matrix criteria**: SCL1–SCL14 (SCL15 stays pending: owner terminal check)
- **Crate page**: `Docs/SOOS_CLI_CRATE.md`

## 1. Context

PR 1 (#867) made the desktop app `soos`. This PR adds the terminal half: one program,
`soos-cli`, that reaches every option of `soos-admin` and `soos-enroll` and opens a small menu
when started alone. The ADR planned to move the logic of both programs behind library entry
points; this PR forwards by `exec` instead (decision 1 below) and records it as an amendment.

## 2. Decisions

1. **Forward by `exec` of the sibling program.** `soos-cli admin ARGS` and
   `soos-cli enroll ARGS` replace the process with `<dir>/soos-admin` or `<dir>/soos-enroll`,
   `<dir>` being the directory of `/proc/self/exe`. No `PATH` lookup, no environment read, the
   arguments pass through as `OsString`, `argv[0]` is the bare program name. Exit code, signals,
   terminal and privileges are the program's own by construction; a failed exec exits 127
   (missing) or 126 (other) with the absolute path in the message. Linking was rejected: the
   `main` logic of both programs (about 880 and 520 lines) lives in their binaries, moving it
   would churn two large crates and link the camera, security-key, BLE and ONNX adapters into
   `soos-cli`, and polkit's `exec.path` must keep naming the real programs.
2. **No new privilege.** 0755, never setuid, no polkit action. `pkexec soos-cli` matches no
   `org.soos.*` action.
3. **Menu on the setup wizard's stack, not on its crate.** ratatui with crossterm, a key reader
   thread with one read per request, `signal-hook` flags and the same full-screen handling as
   `soos-setup`; the `soos-setup-tui` crate is not a dependency because contract STW12 keeps it
   without dependents (changing that contract would weaken it). Pure model (`menu`), pure
   rendering (`ui`, tested on `TestBackend`), thin driver (`terminal.rs`, binary only). Root
   entries run only when the menu runs as root; otherwise the exact `sudo soos-cli …` command is
   shown and nothing runs. Without a terminal and without arguments: usage, exit 2.
4. **Old names unchanged, no deprecation notice.** `soos-admin` and `soos-enroll` remain the real
   programs run by the GUI, `scripts/setup.sh` and polkit; a notice would print on every
   internal call.
5. **Optional artifact of `install.sh`.** Same pattern as `soos-lights` (`CLI_ARTIFACT`): installed
   0755 and journaled when built, skipped with a notice otherwise. The required-artifact list,
   the fixture lists of the installer contracts and the Docker packaging tests stay unchanged.
6. **Business crate.** `#![forbid(unsafe_code)]` in lib and bin, `"cli"` added to
   `test_business_crates_forbid_unsafe_code` (40 crates).

## 3. Change

- `crates/cli`: `args` (first argument decides), `forward` (sibling rule, `command`, `exec`, exit
  code mapping), `menu` (ten entries), `ui`, `input` (`Key`, `KeyReader`, `parse_keys`),
  `privilege` (effective uid), `main.rs` and `terminal.rs`. Tests in one `tests/it` binary.
- Workspace: member `crates/cli`; the comments of the `ratatui` and `signal-hook` workspace
  entries name the menu.
- Packaging: `scripts/install.sh` (`CLI_ARTIFACT`, preflight notice, journaled install, header,
  next step 8), `scripts/uninstall.sh` (`rm -f <bindir>/soos-cli`), `scripts/setup.sh`
  (`system_up_to_date` compares `soos-cli` when built), PKGBUILD, RPM spec (`%files`), a Nix
  comment (the workspace build already installs it in `$out/bin`). The Debian package goes
  through `install.sh`.
- Docs: `Docs/SOOS_CLI_CRATE.md` (new), `Docs/README.md` index, README feature table and quick
  start, `Docs/PACKAGING_AND_PROVISIONING.md` (§1 table, uninstall cleanup, upgrade list), the
  workspace trees of `AGENTS.md` and `AI/ARCHITECTURE.md`, the dev-workflow project facts, the
  ADR amendment and matrix rows SCL1–SCL15.

## 4. Contract migrations

None. No existing assertion was changed: `soos-cli` is an optional artifact, so
`installer_contract::REQUIRED_ARTIFACTS`, the stub artifact lists of `setup_contract`,
`setup_deps_contract`, `setup_user_phase_contract`, `lockscreen_installer_contract` and the
Docker packaging tests stay as they are, and `setup_tui_crate_contract` (STW12) is untouched
because `soos-cli` does not depend on `soos-setup-tui`. The only edit to an existing test file
is the addition of `"cli"` to the business crate list and the new module
`soos_cli_contract` (SCL9–SCL14).

## 5. Verification

- `cargo test --locked -p soos-cli --all-features` (SCL1–SCL8).
- `cargo test --locked -p soos-invariants --lib` filtered on `soos_cli_contract`,
  `app_entry_point_contract`, `installer_contract`, `setup_tui_crate_contract`, then the whole
  library.
- `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets --all-features
  -- -D warnings`, the i686 check of `soos-cli`, `bash -n` of the changed scripts.
- Not run locally: the Docker packaging tests (CI); the owner terminal check SCL15.

## 6. Left for PR 3 and PR 4

- PR 3: `soos-setup`, `soos-lights` and the user-facing modes of `soos-lockstatus` reached from
  `soos-cli` (new subcommands on the same forwarding rule, new menu entries).
- PR 4: the wording sweep (prose naming the app `soos-gui`; docs and messages that could
  mention `soos-cli admin|enroll` next to the old commands).
