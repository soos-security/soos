# Candid Review Report

- **Date**: 2026-12-18
- **Target Branch**: `feat/soos-cli-more`
- **Base (merge-base)**: `90920e60` (equal to `origin/main` after `git fetch`)
- **Reviewed-Diff-Fingerprint**: `62f7cffbd9813875c58d31bb23d9c0eca919e9f0f7f66750b8d4ddba3e288e2c`
- **Reviewed Commits**: `efb16087` (feature) and `5a159962` (review fix-up); this is the second review round, over the full diff
- **Audited Files**: `nix/package.nix`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/445_soos_cli_setup_lights_lockstatus.md`, `Docs/SOOS_CLI_CRATE.md`, `README.md`, `crates/cli/Cargo.toml`, `crates/cli/src/{args,forward,lib,main,menu,terminal,ui}.rs`, `crates/cli/tests/it/{forward_binary_tests,forward_tests,main,menu_tests,more_tools_tests}.rs`, `tests/invariants/src/lib.rs`, `tests/invariants/src/soos_cli_forward_contract.rs`

## 1. Executive Summary

GitHub #832 PR 3: `soos-cli setup|lights|lockstatus ARGS` forward to the sibling `soos-setup`, `soos-lights`, `soos-lockstatus` on the unchanged PR 2 rule (directory of `/proc/self/exe`, `execv`, raw `OsString` arguments, 127/126). The menu grows from 10 to 13 entries (`lockstatus --once`, `lights probe list`, setup wizard with the new `Privilege::User`). No PATH, cwd or environment lookup was added to the forwarding path. Root never runs the setup wizard (menu refusal plus `soos-setup`'s own euid check). Tests pass locally (`soos-cli` 34/34, invariants `soos_cli` 10/10). Round 1 raised two MINOR findings (a documentation claim that was false for the Nix package, and the cwd dependence of the setup entry). Both are resolved in `5a159962` (see Round 2 below). No CRITICAL or MAJOR findings remain.

### Round 2 (fix-up `5a159962`)
I reviewed the fix-up delta `a9a14e37..5a159962` in full:
- **`nix/package.nix`**: `postInstall` now runs `rm -f "$out/bin/soos-setup"`. `postInstall` runs inside `installPhase`, after `cargoInstallHook` has copied the release programs, so the removal takes effect. Nothing wraps or links `soos-setup` afterwards, and `flake.nix` does not mention it. The build stays `--workspace`. Round-1 finding 1 is resolved.
- **SCF7** now also checks three things: that `cargoBuildFlags` is `--workspace`, that the exact `rm -f` line is present, and that every line of every file in `nix/` naming `soos-setup` is either a comment or that removal. It fails if the removal disappears, or if a later `install`, `cp` or `ln` brings the program back. It is not vacuous: it reads the real files and asserts the removal line exists.
- **`crates/cli/src/terminal.rs` `run_program`**: for `Tool::Setup` only, the "running …" line appends ` in <current_dir>`. It does not panic (`match` on the `Result`), and when `current_dir` fails it falls back to the old line. It only prints, and changes no path resolution, so the sibling rule is untouched. Round-1 finding 2 (the optional hardening) is addressed.
- **Docs, ADR, walkthrough and matrix wording**: they now state the Nix removal, which matches the code. The ADR line is still the amendment line that SCF8 checks.
- **Tests**: no test assertion was removed or weakened in the delta; SCF7 only gained checks.
- **Re-run**: `cargo test -p soos-cli --all-features` passed 34/34, and invariants `--lib soos_cli` passed 10/10.

## 2. Test Changes (mechanical listing)

Test files touched: `crates/cli/tests/it/{forward_binary_tests,forward_tests,main,menu_tests,more_tools_tests}.rs`, `tests/invariants/src/{lib,soos_cli_forward_contract}.rs`.

Removed or changed assertions (exactly two):
- `forward_tests.rs` SCL2: `assert_eq!(Tool::ALL, [Admin, Enroll])` became the five-tool array. This is required: `Tool::ALL` is the subject of the PR. It is still an exact equality, so nothing is weakened. Declared in the matrix SCL2 row and ADR item (5).
- `menu_tests.rs` SCL3: `(4..=12)` became `(4..=16)`. This is required, because 13 entries exceed 12. The bound is still finite and still "small", and the other SCL3 checks are unchanged. Declared in the matrix SCL3 row and ADR item (5).

No new `#[ignore]`, `should_panic`, tolerance or `cfg(any())`. No inline test module changed. Everything else is additions: SCF1–SCF4 in the crate and SCF5–SCF8 in invariants.

## 3. Deep Reasoning Audit

### Logic & Architecture
- **PATH/cwd/env lookup**: `forward.rs` only adds enum variants, names, `missing_hint` (constant strings) and `failure_message`. `resolve_sibling`/`sibling_path`/`command`/`exec` are untouched, so the program path still comes only from `/proc/self/exe`. SCF4 runs the real binary with a decoy first on `PATH` for each new tool: the sibling runs, and a missing sibling exits 127 with no decoy output. PASS.
- **Hint**: shown only on `NotFound` (a `PermissionDenied` gets none, as SCF2 asserts). It is a fixed string that names no path to try, so it adds no fallback. PASS.
- **Setup menu entry, relative `scripts/setup.sh`**: `soos-setup` checks `is_file` on `scripts/setup.sh` relative to the menu's current directory (with no `/`-less rewrite needed) and runs it. This is exactly `soos-setup`'s own default (`DEFAULT_SETUP_SCRIPT`, pinned by SCF6), so the entry adds no exposure beyond typing `soos-setup`. The sibling `soos-setup` exists only next to a checkout build (and in the Nix package, see finding 1). Running the menu from an untrusted directory and choosing "Setup wizard" runs that directory's `scripts/setup.sh` as the user, which then asks for `sudo`. It never runs as root: `Menu::handle` returns `MenuAction::None` for `Privilege::User` when `is_root` (SCF3 asserts this, and that the notice has no `sudo`), and `soos-setup` `main()` refuses euid 0 (or an unreadable euid) before it parses arguments. The docs state that the path is relative to the current directory (`Docs/SOOS_CLI_CRATE.md` §4.1). Scenario tried: root menu → Enter on setup → no run. PASS, with finding 2 (MINOR).
- **`lights probe list`**: `soos-lights` `main_with` dispatches `Invocation::Probe` before `runtime_dir`/`take_lock`. Without `--capture`, `probe::list` connects to the loopback OpenRGB server after the listener-owner check, reads the controllers and prints them (no serial or location). It writes no file and takes no lock. Also tried as root (AnyUser entry): the owner check uses the default server uid, and the command stays read-only. PASS.
- **`lockstatus` forwarding**: `execv` of the same program with the same arguments and the caller's privileges adds nothing a user cannot do by typing `soos-lockstatus`. The menu offers only `--once`. SCF3 checks that no entry uses `--watch`, `--alarm-frame`, `--alarm-svg`, `flash`, `kbd-flash` or a bare lights service. PASS.
- **Terminal handover**: the menu path is unchanged from PR 2. Before `run_program`, `drop(terminal); drop(guard)` restores raw mode, the main screen and the cursor. `KeyReader` keeps no read pending after the Enter that produced `Run`, so the child TUI (`soos-setup`) owns stdin. The forwarded CLI path is `execv`, with no terminal state. PASS.
- **Docs accuracy**: finding 1 (Nix installs `soos-setup`). The rest matches the code: usage, README, crate page §2/§4.1, matrix and ADR.

### PAM Concurrency & Deadlines
Not touched (no `crates/pam`, daemon or protocol change). PASS.

### Panic Safety & Fail-Closed
The new production code has no `unwrap`/`expect`/indexing. `failure_message` only formats. `ui.rs` uses an exhaustive `match` on `Privilege`. A failed exec still exits with a non-zero code. PASS.

### Test Integrity & Anti-Weakening
- Both migrations are required and keep an exact or bounded assertion (section 2).
- **SCF6 vacuity check**: the resolver was read in full. Menu parsing asserts at least 13 entries and that every tool appears, so a format change that drops entries fails. `resolve_clap` requires each word to be a variant of the current struct's `#[command(subcommand)]` enum, and each `--flag` to be a `long` field in scope. A variant without a tuple payload ends the chain, so an extra word fails, and unknown structs or enums panic. Negative probes (`camera lst`, `lost-mode status extra`, `status --no-such-flag`, `enrol`, `--onse`, `probe lst`, `--setup-script setup.sh`) must fail, and positive probes must resolve, so a constant `Ok` or `Err` resolver fails the test. Lights and setup are checked against the exact dispatch and constant source lines, so renaming `list` or `DEFAULT_SETUP_SCRIPT` fails. Limits: `#[command(flatten)]` fields and `#[command(\n name = ...)]` split over lines are not followed. These cases fail loudly or fall back to the kebab name, and none occurs in the current entries (SUGGESTION only).
- SCF7 checks install.sh, PKGBUILD and RPM, not `nix/package.nix` (related to finding 1).

### Memory, Bounds & Secrets
No new allocation from untrusted input beyond the PR 2 argument vectors. No secrets, frames or embeddings. `probe list` prints no serial or location. PASS.

### Supply Chain & Automation
Only the `Cargo.toml` description changed. No dependency, script, CI or hook changes. PASS.

### English-Only Policy
All code, docs, walkthrough and matrix text is in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR — RESOLVED in 5a159962]** `Docs/SOOS_CLI_CRATE.md:120`, `AI/DECISIONS.md:314` (item 1), `AI/walkthroughs/445_soos_cli_setup_lights_lockstatus.md:23`, `crates/cli/src/forward.rs:37`, `tests/invariants/src/soos_cli_forward_contract.rs:408`: the claim that `soos-setup` is "installed by no package", and that an installed `soos-cli setup` exits 127, is false for the Nix package. `nix/package.nix` builds with `cargoBuildFlags = [ "--workspace" ]`, and `buildRustPackage`'s install hook copies every executable of the release directory into `$out/bin`, `soos-setup` included. On NixOS this is harmless, because `soos-setup` refuses NixOS (`NIXOS_HINT`, exit 2) before it reads any argument. With the Nix package on another distribution, the menu's "Setup wizard" would run `./scripts/setup.sh` from the current directory instead of exiting 127. Correction: either remove `soos-setup` from `$out/bin` in `nix/package.nix` `postInstall` (and add `nix/package.nix` to SCF7), or reword the ADR, crate page, walkthrough and comment to name the Nix exception. Fix this before the ADR line is frozen.
- **[MINOR — RESOLVED in 5a159962]** `crates/cli/src/menu.rs:121`: the setup entry depends on the menu's current directory (`scripts/setup.sh` relative). This is documented and equivalent to `soos-setup`'s own default, and it never runs as root. For clarity, the run line printed by `terminal.rs` could show the resolved script directory (the current directory), so a user who launched the menu elsewhere sees which `setup.sh` is about to run. Optional hardening, not required.
- **[SUGGESTION]** `tests/invariants/src/soos_cli_forward_contract.rs` `fields`/`variants`: make the parser follow `#[command(flatten)]` fields, or explicitly reject them, so that a future menu entry using a flattened flag gets a precise error.

## 5. Final Verdict

**VERDICT: APPROVED**
