# Walkthrough 445 — `soos-cli setup`, `lights` and `lockstatus` (GitHub #832 PR 3)

- **Date**: 2026-12-18
- **Issue**: GitHub #832 (PR 3 of 4) — **Branch**: `feat/soos-cli-more`
- **ADR**: 2026-12-18 "`soos-cli` Reaches `soos-setup`, `soos-lights` and `soos-lockstatus`"
  (PR 3 of, and amending, "Two User-Facing Entry Points: `soos` and `soos-cli`")
- **Matrix criteria**: SCF1–SCF8 (SCF9 stays pending: owner terminal check)
- **Crate page**: `Docs/SOOS_CLI_CRATE.md` §4.1

## 1. Context

PR 2 (#868) made `soos-cli` the terminal entry point for `soos-admin` and `soos-enroll`, with a
forwarding rule: `exec` of the sibling program in the directory of `/proc/self/exe`, never
`PATH`, arguments unchanged, 127/126 when the exec fails. PR 3 brings the three remaining
user-facing programs under the same rule and addresses the two review suggestions of PR 2.

## 2. Decisions

1. **Same rule for all three.** `soos-cli setup|lights|lockstatus ARGS` exec the sibling
   `soos-setup`, `soos-lights` or `soos-lockstatus`. `soos-lights` and `soos-lockstatus` are
   installed next to `soos-cli` by every packaging path, so the rule holds as is.
2. **`soos-setup` is not installed: keep the sibling rule, add a hint.** The setup wizard is
   built by the workspace but installed by no package; it drives `scripts/setup.sh` of a
   checkout. The Nix package builds the whole workspace, so its `postInstall` removes
   `$out/bin/soos-setup` (review finding: otherwise `soos-cli setup` from the Nix package on a
   non-NixOS system would run a `scripts/setup.sh` of the current directory); SCF7 checks it. Searching the checkout, the current directory or `PATH` would widen what
   `soos-cli` may run, so the rule is unchanged: in a checkout `./target/release/soos-cli setup`
   runs `./target/release/soos-setup`; an installed `soos-cli setup` exits 127 with the path and
   a fixed hint (`Tool::missing_hint`). `soos-lights` and `soos-lockstatus` get an "optional
   program" hint, since `install.sh` installs them only when built.
3. **Service and locker modes are forwarded, not offered.** `soos-cli lights` (the service),
   `soos-cli lockstatus --watch`, `--alarm-frame`, `--alarm-svg` are forwarded like any
   argument list: after the `exec` the process is the same program with the same arguments and
   privileges as typing its name, so nothing is gained or lost. The user unit and the lockers
   keep calling the programs directly. The menu offers only read-only user modes:
   `lockstatus --once` and `lights probe list` (writes nothing, takes no lock).
4. **Setup wizard entry for the normal user.** `soos-cli setup --setup-script scripts/setup.sh`
   (the wizard's own default, shown in full). A new `Privilege::User`: `soos-setup` refuses
   root, so a menu running as root shows the command to type as the normal user and runs
   nothing.
5. **PR 2 review follow-ups.** The crate page now says the rule trusts the binary's own
   directory (a copy or hard link run by root from a user-writable directory runs that
   directory's siblings, as running any program from there would). The new contract SCF6
   resolves every menu entry against the real command line of its program: the clap derive of
   `soos-admin`, `soos-enroll` and `soos-lockstatus` is read from their `args.rs` (subcommand
   enum of each struct, kebab-case variant names or `name = "…"`, long flags with
   `long = "…"`), and the hand-written parsers of `soos-lights` (`probe` and its commands) and
   `soos-setup` (`--setup-script` and its default) are matched literally. The resolver is
   checked not to be vacuous (renamed words and flags fail). SCF5 pins every forwarded
   program to a `[[bin]]` of its crate.

## 3. Change

- `crates/cli`: `Tool::Setup`, `Tool::Lights`, `Tool::Lockstatus`, `Tool::missing_hint`,
  `forward::failure_message` (used by `exec` and by the menu driver); usage text; three new
  menu entries (13 in all) and `Privilege::User`; the screen marks it "your user, not root".
- Tests: `tests/it/more_tools_tests.rs` (SCF1–SCF3), two binary tests appended to
  `forward_binary_tests.rs` (SCF4), `tests/invariants/src/soos_cli_forward_contract.rs`
  (SCF5–SCF8).
- Nix: `nix/package.nix` `postInstall` removes `$out/bin/soos-setup`.
- Docs: `Docs/SOOS_CLI_CRATE.md` (synopsis, rule, trusted directory, menu table, §4.1, API,
  tests), README feature row, ADR amendment, matrix rows SCF1–SCF9 and the SCL2/SCL3 wording.

## 4. Contract migrations (setup only, assertions kept)

- SCL2 `test_scl2_tools_name_the_existing_programs`: `Tool::ALL == [Admin, Enroll]` →
  `[Admin, Enroll, Setup, Lights, Lockstatus]`. Every other assertion is unchanged.
- SCL3 `test_scl3_catalogue_is_small_and_names_existing_subcommands`: menu size bound
  `4..=12` → `4..=16` (13 entries). The rest of the test (non-empty arguments, command line
  form, the privileges of the PR 2 entries) is unchanged and holds for the new entries.

## 5. Verification

- `cargo test --locked -p soos-cli --all-features` (SCL1–SCL8, SCF1–SCF4).
- `cargo test --locked -p soos-invariants --lib` filtered on `soos_cli`, `app_entry_point`,
  `installer_contract` and `setup_tui_crate`, then the whole library.
- `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets --all-features
  -- -D warnings`, the i686 check of `soos-cli`.
- Not run locally: the Docker packaging tests (CI, packaging unchanged); the owner terminal
  check SCF9.

## 6. Left for PR 4

- The wording sweep: prose that still names the app `soos-gui` (`scripts/setup.sh` messages,
  generated `remote.toml` comments, the companion web app tour, the GUI's refusal messages,
  remaining `Docs/` pages), and the docs and messages that could mention `soos-cli <command>`
  next to the old commands, with their contracts migrated.
