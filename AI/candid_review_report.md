# Candid Review Report

- **Date**: 2026-12-28
- **Target Branch**: `fix/soos-cli-setup-entry`
- **Base (merge-base)**: `fdcc52d4`
- **Reviewed-Diff-Fingerprint**: `9ab3046fceb255a72b0a7c114b5d60e52a4812fdd0036b8229e91a88dfeec655`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_soos_cli_setup_style.md`, `AI/walkthroughs/512_soos_cli_without_setup_entry.md`, `Docs/SOOS_CLI_CRATE.md`, `crates/cli/src/{menu,terminal,ui}.rs`, `crates/cli/tests/it/{elevate,more_tools,screen}_tests.rs`, `tests/invariants/src/{soos_cli_contract,soos_cli_forward_contract}.rs`

## 1. Executive Summary

The change removes the "Setup wizard" entry from the `soos-cli` menu and the code that only this entry used
(`Privilege::User`, `Session::hand_over`, the `handed` signal flag). `soos-cli setup` stays a subcommand.
No CRITICAL, MAJOR or MINOR finding is open.

Second review. The first one (fingerprint `eec7ba41…`) approved the change with two MINOR findings and three SUGGESTIONS. The two
patches were compared line by line: only `soos_cli_forward_contract.rs`, `Docs/SOOS_CLI_CRATE.md`, `AI/DECISIONS.md`, the spec and
walkthrough 512 differ. `crates/cli` and `soos_cli_contract.rs` are identical to the state reviewed first.

This review is static. No cargo command was run, because another build used the machine: compilation, clippy and the
tests are not confirmed here. `rustfmt --check` passes on `crates/cli` and on the two contract files.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

The authority for every row is the owner decision of 2026-12-28, recorded in the last ADR of `AI/DECISIONS.md`.

| Test | Change | Judgement |
|---|---|---|
| SCF3 `test_scf3_menu_has_only_the_user_facing_modes_of_the_new_tools` | The expected `Setup` entry is removed | Justified: the entry is gone. The checks on service and locker modes are intact |
| SCF3 `test_scf3_setup_wizard_runs_for_a_user_and_never_from_a_root_menu` | Replaced by `test_scf3_the_setup_wizard_is_not_a_menu_entry` | Justified: the old behaviour cannot exist. The new test fails if the entry returns or if the subcommand is lost |
| SCM8 `test_scm8_the_other_entries_never_ask_for_root` | The `Privilege::User` case is removed | Justified: the variant is gone. The any-user case and the root menu case stay |
| SCM3 `test_scm3_the_selected_entry_is_drawn_in_every_window` | Index 12 becomes 11, twice | Justified: 11 is the new last entry, so the boundary is still tested |
| SCL11 | `command(&path, tool, &os_args).status()` becomes `command(&path, tool, &os_args)` | Justified: `.status()` belonged to `hand_over`. The ban on any `Command::new` in `terminal.rs` is unchanged, so every run still goes through `forward::command` or `elevate` |
| SCF6 | 13 becomes 12 entries; "every tool has an entry" becomes "every tool but `Setup`" as an equality | Justified, and stricter for `Setup`: an entry of it now fails. The accepted form `--setup-script scripts/setup.sh` of `soos-setup` is added to the list that must resolve, so its resolver proves something again |

No `#[ignore]`, no tolerance, no inline test module is touched.

## 3. Deep Reasoning Audit

### Logic & Architecture
PASS.
- *A path still needs the hand-over*: no entry is a full-screen program. `enroll enroll` and `enroll verify` use the live page, the others the report page.
- *Ctrl-Z after the removal of `register_conditional_default`*: `handed` was false except during the hand-over, so the remaining flag and `pause` behave as before.
- *Root menu*: every entry is now `AnyUser` or `Root`; both run when the menu is root. No entry needs a normal user any more.
- *List arithmetic with 12 entries*: `ENTRIES.len()` is used everywhere. At 80 x 24 the page ends one row higher, one free row, still below the four rows the padlock needs, so SCM5 is unaffected.
- *`soos-cli setup`*: `args.rs`, `forward.rs`, the usage and the missing-program hint are unchanged.
- *Dead code*: no reference to `Privilege::User`, `hand_over` or `handed` is left; every import of `terminal.rs` is still used. See section 4 for one accessor.

### PAM Concurrency & Deadlines
PASS. No PAM code is touched.

### Panic Safety & Fail-Closed
PASS. No new `unwrap`, `expect` or indexing. A missing sibling is still reported before a password is asked for.

### Test Integrity & Anti-Weakening
PASS. *`soos-setup` renames `--setup-script` or its default*: SCF6 now fails, by the accepted form. The migrations do not go beyond the owner decision. SCF7 and SCF8 read texts of the crate page and of the ADR of PR 3;
those texts are still there ("source checkout", "soos-cli setup", "not as root").

### Memory, Bounds & Secrets
PASS. The password path and the bounds of the captured text are unchanged.

### Supply Chain & Automation
PASS. No manifest, script or workflow is touched. That no package installs `soos-setup` is pinned by SCF7.

### English-Only Policy
PASS.

## 4. Detailed Findings & Action Items

No finding is open. The five of the first review:

1. **[MINOR] Corrected** `tests/invariants/src/soos_cli_forward_contract.rs` — The resolver of `soos-setup` was only asked to refuse. It now
   also has to accept the real form, and the comments no longer speak of a menu entry.
2. **[MINOR] Corrected** `Docs/SOOS_CLI_CRATE.md` (section 4.1) — SCF6 is described with the parser of `soos-lights` only, as in the matrix.
3. **[SUGGESTION] Corrected** `AI/DECISIONS.md` (last ADR) and walkthrough 512 — SCL11 is listed.
4. **[SUGGESTION] Kept as it is** `crates/cli/src/menu.rs` (`Menu::is_root`) — Only a test calls it now, but that test is the contract SCL4
   (`test_scl4_root_entry_runs_as_root`), which this decision does not cover. Keeping it is right.
5. **[SUGGESTION] Corrected** `AI/architect_spec_soos_cli_setup_style.md` (section 3) — The sentence on the third way comes after the two others.

## 5. Final Verdict

**VERDICT: APPROVED**
