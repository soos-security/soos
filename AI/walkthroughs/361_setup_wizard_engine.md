# Walkthrough 361 — Setup wizard engine and non-interactive `soos-setup` (first slice of #707)

- **Date**: 2026-12-12
- **Issue**: GitHub #707 (one interactive setup wizard, epic) — **Branch**: `feat/setup-tui-wizard-slice`
- **Decisions**: the owner decision file of 2026-12-10 has no section for #707; the open choices were made under the
  owner's delegation (follow the issue's recommendation, otherwise the safest option); owner decision of 2026-12-02 on
  the Normal and Advanced setup modes; ADR 2026-12-12 "Setup Wizard Crate Drives `scripts/setup.sh` (First Slice)"
- **Matrix criteria**: STW1–STW12

## 1. Context

Setting soos up from the command line takes several scripts and manual steps. #707 asks for one command that
installs, configures and enrolls end to end, in a full-screen terminal UI, with a non-interactive mode for CI and
the package matrix, safe failure (retry, skip, abort), the root/user privilege split kept, its own crate, and a
migration plan for the existing `setup_*_contract` tests.

The issue is an epic. This slice delivers its foundation: the engine and the non-interactive mode. The full-screen
front end and the new behaviour (PAM selection, companion wait, final verification) build on it in later slices.

## 2. Decisions taken

- **Migration plan (a): the wizard drives `scripts/setup.sh`.** Every phase, rollback, exit code and existing
  contract stays where it is; the root half still runs only through `sudo` inside `setup.sh`. This is the smallest
  change and adds no new privileged code.
- **Own crate** `crates/setup-tui` (`soos-setup-tui`, binary `soos-setup`), light dependencies, no dependent.
- **Never root**: an effective uid 0 or an unreadable uid is refused.
- **An absent answer emits no option**: the wizard never turns a feature back on by default; `setup.sh` keeps its
  rules for every key the answers file does not name.
- **Explicit contradictions are refused** before anything runs.
- **Retry bounded to 3 attempts; the core steps (toolchain, build, system install, socket access, daemon check)
  are never skippable.**
- **NixOS**: pointed to the flake module, nothing changed.

## 3. Change

- `crates/setup-tui/` (new): `answers` (strict bounded TOML, regular file only), `decisions` (14 decisions with the
  `setup.sh` defaults, Normal/Advanced question sets, consistency), `command` (`setup_args`, validators mirroring
  `setup.sh`, `SetupOutcome` for every documented exit code), `steps` (11 steps in phase order), `flow`
  (retry/skip/abort), `platform` (NixOS, effective uid), `error` (fixed English texts) and `src/main.rs`
  (`soos-setup --answers <FILE> [--print-command] [--setup-script <PATH>]`).
- Workspace: member `crates/setup-tui`; business crate list 18 → 19.
- Docs: `Docs/SETUP_TUI_CRATE.md` (indexed in `Docs/README.md`), workspace trees of `AGENTS.md` and
  `AI/ARCHITECTURE.md`, project facts, ADR, matrix component `setup-tui`, backlog section #707, architect spec
  `AI/architect_spec_setup_wizard.md` (with the auditor constraints C1–C9).

## 4. Tests (written first, red before the implementation)

- `crates/setup-tui/tests/it/` (one test binary): STW1–STW11. The binary tests run `soos-setup` against a stub
  script written by the test, which records its arguments and exits with a chosen code or a signal; no real
  `setup.sh`, `sudo` or `systemctl` is ever run. On a root or NixOS runner the binary tests assert the host refusal
  instead.
- `tests/invariants/src/setup_tui_crate_contract.rs`: STW12, including the drift guard that every option the crate
  emits is a `case` label parsed by `scripts/setup.sh` and never an internal system-phase option. The contract
  failed (4 of 5 tests) before the crate existed.

No existing test assertion was changed.

## 5. Remaining on #707

The full-screen `ratatui` front end, per-step phase execution with enrollment retried inside its step, PAM service
selection with rollback, the companion passkey wait with the Funnel version gate and `tailscale funnel status`, the
final live verification and summary, the NixOS user-level steps, packaging of `soos-setup` and the one-line README
install.
