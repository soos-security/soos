# Candid Review Report

- **Date**: 2026-12-12 (re-review after the rebase onto `44dda00c`: #767 soos-intent, #768 soos-web-crypto, #770 soos-proximity)
- **Target Branch**: `feat/setup-tui-wizard`
- **Base (merge-base)**: `44dda00c`
- **Reviewed-Diff-Fingerprint**: `61be955dd0c5cdb1edf2216968c5343069f2b0853cc704b6770830f20d10c503`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`,
  `AI/ARCHITECTURE.md`, `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_setup_wizard.md`, `AI/walkthroughs/361_setup_wizard_engine.md`, `Cargo.lock`,
  `Cargo.toml`, `Docs/README.md`, `Docs/SETUP_TUI_CRATE.md`, `crates/setup-tui/Cargo.toml`,
  `crates/setup-tui/src/{answers,command,decisions,error,flow,lib,main,platform,steps}.rs`,
  `crates/setup-tui/tests/it/{answers,cli,command,decisions,flow,platform}_tests.rs`,
  `crates/setup-tui/tests/it/main.rs`, `tests/invariants/src/lib.rs`,
  `tests/invariants/src/setup_tui_crate_contract.rs`

## 1. Executive Summary

First slice of GitHub #707: new business crate `soos-setup-tui` (binary `soos-setup`) that reads a
strict TOML answers file, maps it to `scripts/setup.sh` options after `--yes`, refuses root and
NixOS, and runs the script through an argument vector (no shell). Plus a decision catalogue, a
step catalogue and a retry/skip/abort state machine for a later full-screen front end. No PAM,
daemon or IPC code is touched. Command construction is sound: every free-text value is validated
with rules equal to or stricter than `setup.sh`'s own validators before it reaches the argument
vector, and no value can start with `-`. No CRITICAL or MAJOR finding; four MINOR and two
SUGGESTION items below.

**Rebase check.** The `crates/setup-tui` diff is byte-identical to the pre-rebase review
(same digest of `git diff <base>...HEAD -- crates/setup-tui`). Conflict resolutions verified:
`Cargo.toml` members keep `intent`, `proximity` and add `setup-tui`; the business-crate list of
`test_business_crates_forbid_unsafe_code` has 22 unique entries (`intent`, `web-crypto`,
`proximity`, `setup-tui` once each); the AI records only add lines (no line of main removed);
the AI/ARCHITECTURE.md tree only turns the `lock-widget` corner into a tee; `project-facts.md`
says 22 crates and lists both `proximity` and `setup-tui`. No conflict marker left.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:
- Test files touched: all new — `crates/setup-tui/tests/it/*.rs` (7 files),
  `tests/invariants/src/setup_tui_crate_contract.rs`; `tests/invariants/src/lib.rs` adds
  `"setup-tui"` to `test_business_crates_forbid_unsafe_code` and registers the new module.
- Removed/changed assertions (`^-` with assert/test markers): **none**.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): **none**.
- Inline `mod tests` changes: **none**.

The CLI tests return early when the host itself refuses (root runner or NixOS); this is documented
in `host_refusal()` and the refusal path itself is asserted in `test_stw11_host_refusal_or_usage`.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Option mapping vs the `setup.sh` parser: `--yes`, `--user`, `--no-enroll`, `--presence on|off`,
  `--lock-widget on|off`, `--no-remote`, `--tailscale-login`, `--rp-id` and the eight feature
  switches `on|off` are all accepted. `--no-remote` returns early, so `setup.sh`'s "`--no-remote`
  cannot be combined with phone companion options" cannot be hit. PASS.
- Validators: `valid_user_name` equals `^[a-z_][a-z0-9_-]*[$]?$`, 1-32, not root;
  `valid_tailscale_login` is stricter (no leading `-`); `valid_rp_id` is stricter (lowercase, no
  trailing dot, no empty label, at least two labels). PASS.
- Consistency rules match `FEATURE_PREREQS` (`push -> password_alerts`, `offline_alerts -> push`,
  `camera_view_funnel -> camera_view, allow_funnel`); absent keys never conflict. PASS.
- Flow state machine: bounded attempts, unavailable choice refused, `get()` instead of indexing.
  Exit code: signal -> `128 + sig`, unknown -> 1. PASS.

### PAM Concurrency & Deadlines
- No change to `crates/pam`, no IPC. N/A, PASS.

### Panic Safety & Fail-Closed
- `src/` has no `unwrap`/`expect`/`panic!`/indexing. Root check fails closed on an unreadable
  `/proc/self/status` or missing `Uid:` line, and reads the effective uid. PASS.

### Test Integrity & Anti-Weakening
- No test runs the real `setup.sh`, `sudo` or `systemctl`: every binary run passes
  `--setup-script` to a tempdir stub, and the cases without it fail at argument or answers parsing
  first. The exact argv is asserted line by line from the stub. PASS.

### Memory, Bounds & Secrets
- Answers file: `symlink_metadata` check, open, `fstat` re-check, `take(MAX + 1)`, size refusal,
  UTF-8, `deny_unknown_fields`, fixed errors that never echo content. Host files bounded at
  64 KiB. `--setup-script` cannot escalate (never root). See MINOR-1 and MINOR-2.

### Supply Chain & Automation
- Only workspace `serde`, `toml`, `thiserror` (dev `tempfile`); `Cargo.lock` adds only the new
  package. Crate registration complete (Docs page and index, both trees, project facts, forbid in
  lib and bin, business list). The PR body must state the `cargo build --timings` critical path.
- STW12 drift guard checks all 16 emitted option literals of `command.rs` against the single
  option `case` of `setup.sh` and refuses the internal system-phase options; names only
  (SUGGESTION-1).

### English-Only Policy
- PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/setup-tui/src/main.rs:135-160` — `--setup-script` is checked with
  `fs::metadata` relative to the current directory, but `Command::new` does a `PATH` lookup when
  the path has no `/`: `--setup-script setup.sh` checks and prints `./setup.sh` but runs the first
  `setup.sh` on `PATH`. No privilege impact. Fix: `fs::canonicalize` once and use it everywhere.
- **[MINOR]** `crates/setup-tui/src/answers.rs:78-82` — check-then-open race (a FIFO swapped in
  blocks in `open`). Accepted residual in spec C3; the doc comment "never through a symbolic link,
  never a FIFO" overstates it; `O_NOFOLLOW | O_NONBLOCK` would close it.
- **[MINOR]** `AI/DECISIONS.md`, `AI/BACKLOG.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_setup_wizard.md:3`, `AI/walkthroughs/361_setup_wizard_engine.md:4` — record
  branch `feat/setup-tui-wizard-slice`; the actual branch is `feat/setup-tui-wizard`. The new ADR
  lacks the `— Status: Accepted` marker.
- **[MINOR]** `tests/invariants/src/lib.rs:666` — after the rebase the comment still says
  `(18 -> 19)`, the same count as the `proximity` line above it; the list now holds 22 entries,
  so it should read `(21 -> 22)`.
- **[SUGGESTION]** `tests/invariants/src/setup_tui_crate_contract.rs:191-227` — also assert the
  `on|off)` case of each switch and the three `readonly MAX_*_LEN=` values against `command.rs`.
- **[SUGGESTION]** `crates/setup-tui/src/main.rs:94-121` — `--help` exits 2 as root or on NixOS.

## 5. Final Verdict

**VERDICT: APPROVED**
