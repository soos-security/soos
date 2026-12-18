# Candid Review Report

- **Date**: 2026-12-18
- **Target Branch**: `feat/soos-cli`
- **Base (merge-base)**: `a0f56e01`
- **Reviewed-Diff-Fingerprint**: `4d7b7b130d06ea026d612d19a54534e82cfeff02e2bbdcaa1f0588fc38e82d6c`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/444_soos_cli_entry_point.md`, `Cargo.lock`, `Cargo.toml`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/README.md`, `Docs/SOOS_CLI_CRATE.md`, `README.md`, `crates/cli/Cargo.toml`, `crates/cli/src/{args,forward,input,lib,main,menu,privilege,terminal,ui}.rs`, `crates/cli/tests/it/{args_tests,forward_binary_tests,forward_tests,input_tests,main,menu_tests,privilege_tests,ui_tests}.rs`, `nix/package.nix`, `packaging/arch/PKGBUILD`, `packaging/rpm/soos.spec`, `scripts/install.sh`, `scripts/setup.sh`, `scripts/uninstall.sh`, `tests/invariants/src/lib.rs`, `tests/invariants/src/soos_cli_contract.rs`

## 1. Executive Summary

New business crate `crates/cli` (`soos-cli`): `admin|enroll ARGS` exec the sibling
`soos-admin`/`soos-enroll` of `/proc/self/exe` with raw `OsString` arguments and a bare
`argv[0]`; a 10-entry ratatui menu without arguments on a terminal; usage and exit 2 without a
terminal. Optional install artifact wired into install.sh (journaled `tracked_install`),
uninstall.sh, PKGBUILD, RPM `%files`, Nix (workspace build) and the setup.sh up-to-date check.
No setuid, no polkit action, no PAM or daemon change. No existing test assertion changed. No
CRITICAL or MAJOR finding; three SUGGESTION-level items.

Verified locally (shared target, build lock): `cargo test -p soos-cli --all-features` (26 tests
pass), `cargo clippy -p soos-cli --all-targets --all-features -D warnings` clean, invariants
`--lib` filters `soos_cli` (6), `installer` (76), `business_crates`, `setup_tui` (STW12, 5),
`packag`, `rpm`, `arch`, `nix`, `uninstall`, `app_entry`, `workspace`, `tree`, `crate`, `docs`,
`setup_sh` all green; `bash -n` on install.sh, setup.sh, uninstall.sh and PKGBUILD.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:
- Test files touched: the eight new files under `crates/cli/tests/it/`, new
  `tests/invariants/src/soos_cli_contract.rs`, and `tests/invariants/src/lib.rs`.
- Removed/changed assertion lines (`^-` with assert/#[test]/proptest/should_panic): **none**.
- New escape hatches (`#[ignore]`, `cfg(any())`, `should_panic`, tolerance/epsilon): **none**.
- Inline `mod tests` changes: none.
- `tests/invariants/src/lib.rs`: only additions (`"cli"` in the `test_business_crates_forbid_unsafe_code`
  list, and the `mod soos_cli_contract` declaration). The whole patch has six `-` lines, all in
  docs/comments (project-facts crate count sentence, AGENTS tree line, Cargo.toml comments,
  README command list). No contract migration needed; the claim holds.

## 3. Deep Reasoning Audit

### Logic & Architecture
- `args::parse`: only the first argument is inspected; `admin`/`enroll` must match exactly;
  `--help admin` is Unknown (exit 2). PASS.
- `sibling_path`: relative path → None; `/soos-cli` (dir `/`) → None; `" (deleted)"` suffix only
  affects the file name, the directory is reused. PASS.
- Exit codes: NotFound → 127, other exec errors → 126 (ENOEXEC, EACCES); test SCL7 covers both
  on the real binary with PATH decoys. PASS.
- Menu catalogue: I checked every entry against the clap definitions: `status`, `logs`,
  `camera list`, `pam check`, `lost-mode status`, `proximity status`, `key list` exist in
  `crates/admin-cli/src/args.rs`; `enroll`, `verify`, `list` in `crates/enrollment-cli/src/args.rs`.
  `soos-enroll enroll` without `--username` resolves `SUDO_UID`/`PKEXEC_UID`, so the
  "Enrol my face" doc claim is correct. PASS.
- STW12: `soos-cli` depends on `ratatui` and `signal-hook` only, never on `soos-setup-tui`;
  STW12 invariants pass. PASS.
- Crate registration (AGENTS.md): `Docs/SOOS_CLI_CRATE.md`, AGENTS and ARCHITECTURE trees,
  project facts, forbid-unsafe list, `#![forbid(unsafe_code)]` in lib and bin. PASS.

### PAM Concurrency & Deadlines
- No change to `crates/pam`, the daemon or the IPC. Not applicable. PASS.

### Panic Safety & Fail-Closed / Privilege
- No `unwrap`/`expect`/`panic!`/indexing in `src/` (slice access through `get`).
- Root entries: `Menu::handle` returns `Run` for a `Privilege::Root` entry only when
  `is_root`; `is_root` is true only when `/proc/self/status` is readable (64 KiB bound) and
  its effective uid field is 0; unreadable → not root. The menu never calls sudo/pkexec. A
  non-root menu cannot cause a privileged action; the forwarded programs enforce their own
  checks anyway. PASS.
- No untrusted input reaches a command: menu arguments are `&'static` constants; forwarded
  CLI arguments go to `execv` without a shell. PASS.
- Exec path security scenarios:
  - `sudo soos-cli admin …` with `secure_path`: `/usr/bin/soos-cli` → `/usr/bin/soos-admin`. PASS.
  - `/usr/bin/soos-cli` as a symbolic link to another directory: the kernel resolves it, so the
    siblings are taken next to the real file (packages install all three in one directory).
    Not a hijack vector (a user-made symlink resolves back to the root-owned directory). PASS.
  - Copy or hard link of `soos-cli` in a user-writable directory, run by root: the sibling is
    then taken from that directory. For a copy, the attacker could equally replace `soos-cli`
    itself, so it is no worse than running any program from that directory. For a hard link the
    file content stays genuine (a checksum matches) while the sibling is attacker-chosen; this
    needs `fs.protected_hardlinks=0` (or the user owning/writing the file) and the same file
    system, and root running a binary out of a user directory. Not worse in practice than
    running by path, but undocumented → SUGGESTION 1.
  - procfs missing: `read_link` fails → 127 with message, no fallback. PASS.
- Terminal restoration: `Restore` guard drops on every return path, panic hook restores before
  the previous hook, signals only set flags (raw mode turns Ctrl-C into byte 0x03 → Quit). The
  guard and terminal are dropped before a forwarded program runs and re-entered afterwards; the
  key reader has no read pending during the run (a `Run` only follows `Poll::Keys`, which
  clears `pending`). SIGTERM/SIGHUP during a run end the menu after the child exits. PASS.
- Forward mode registers no signal handler; std's `exec` resets SIGPIPE to default, so
  `soos-cli admin logs | head` behaves as `soos-admin`. PASS.

### Test Integrity & Anti-Weakening
- No existing assertion changed (section 2). New tests can fail against plausible wrong code:
  SCL7 puts decoys first on `PATH` and checks byte-exact non-UTF-8 argv and the sibling's exit
  code; SCL4 checks the root entry returns `None` action and a `sudo soos-cli …` notice when not
  root. SCL3's "names existing subcommands" only checks the `soos-cli <sub>` prefix, not the
  target clap trees → SUGGESTION 2.

### Memory, Bounds & Secrets
- Bounded reads: `/proc/self/status` 64 KiB, key reader 256-byte chunks with a 64 interrupted
  reads cap, Enter wait 1 KiB. No logging of credentials, frames or embeddings; output is the
  command line of fixed menu entries and exec error paths. PASS.

### Supply Chain & Automation
- No new external crate (ratatui and signal-hook already in Cargo.lock for setup-tui; lock
  adds only the workspace package). Installer: `tracked_install` journals new files and backs up
  replaced ones, so rollback removes or restores `soos-cli`; optional artifact skipped with an
  info line; uninstall removes it; setup.sh compares it only when built. Debian goes through
  install.sh. No workflow change. PASS.

### English-Only Policy
- All code, comments, docs and walkthrough in English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `Docs/SOOS_CLI_CRATE.md:48` (rule in `crates/cli/src/forward.rs:79`) — the
  sibling rule trusts the directory of the binary. State the trust assumption: a copy or hard
  link of `soos-cli` placed in a directory others can write forwards to whatever `soos-admin`/
  `soos-enroll` sits there, so root should only run the packaged one (as with any program).
- **[SUGGESTION]** `crates/cli/tests/it/menu_tests.rs:27` — the test name claims the entries name
  existing subcommands but only checks the `soos-cli <sub>` prefix; a renamed `soos-admin`
  subcommand would only fail at run time. An invariant reading the clap enums of
  `crates/admin-cli/src/args.rs` and `crates/enrollment-cli/src/args.rs` would pin it (manually
  verified correct today).
- **[SUGGESTION]** `crates/cli/src/terminal.rs:176` — keys after the first action in one chunk
  are dropped, and bytes beyond the 256-byte chunk stay in std's global `Stdin` buffer where the
  forwarded child cannot see them (type-ahead only; harmless).

## 5. Final Verdict

**VERDICT: APPROVED**
