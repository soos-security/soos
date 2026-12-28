# Candid Review Report

- **Date**: 2026-12-28
- **Target Branch**: `feat/soos-cli-setup-style`
- **Base (merge-base)**: `565c788d`
- **Reviewed-Diff-Fingerprint**: `d8bac5b5ad167205397f28938d7955ecb23fce8872e101c78c22c122dcd53921`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_soos_cli_setup_style.md`, `AI/walkthroughs/510_soos_cli_setup_style.md`, `Docs/SOOS_CLI_CRATE.md`, `crates/cli/src/{elevate,input,lib,menu,padlock,privilege,report,slats,style,terminal,ui}.rs`, `crates/cli/tests/it/{elevate,input,menu,report,screen,terminal}_tests.rs`, `crates/cli/tests/it/main.rs`, `tests/invariants/src/soos_cli_contract.rs`

## 1. Executive Summary

Third review. The three findings of the second review (fingerprint `b8751b39…`) are corrected, and each correction was replayed. No critical or
major defect is open. Two minor findings remain; both are limits that do not lose data or give a right.

How it was checked: the difference between the two frozen patches was read in full with its surroundings, and the `Drop` of the
ratatui-core 0.1.2 terminal. Run on this state: `cargo test --locked -p soos-cli` (64 passed), the 12 invariants whose name holds
`soos_cli`, clippy with `-D warnings` on the crate, `cargo fmt --all -- --check`: all pass. The debug binary was run on a pseudo-terminal inside
`bwrap`, with a stand-in mounted over `/usr/bin/sudo` and fake sibling programs.
Not run by the reviewer: the full workspace gate, the real `sudo` and a real enrolment (SCM12, pending for the owner).

| Second finding | State |
|---|---|
| 1 Ctrl-Z during the setup wizard (MAJOR) | Corrected. Replayed from bash: the menu and the wizard stop, the shell answers, `fg` goes on with both, and the menu ends normally |
| 2 SIGHUP sent by hand | Corrected. Replayed at the password: the menu stays until `sudo` ends, the next shell line goes to the shell, the echo is back |
| 3 Full rewriting of the running page | Corrected. 3 s at 100 x 34: 33 KB instead of 266 KB; the cursor is shown once per second and hidden again before the page is written |

## 2. Test Changes

No assertion is removed, and there is no new `#[ignore]`, `should_panic` or tolerance, and no inline test module. No test changed
since the second review.

- `tests/invariants/src/soos_cli_contract.rs`, SCL11: relaxed on purpose, justified by item (3) of ADR 2026-12-28 (owner decision).
  `elevate.rs` may hold one `Command::new` and the two absolute `sudo` paths; every ban still applies to it.
- `crates/cli/tests/it/menu_tests.rs`: its header comment only.
- `AI/VERIFICATION_MATRIX.md`: SCL4 is scoped to a menu without `sudo`; SCL15 (pending) moves its root part to SCM12 (pending).
- New: `elevate_tests.rs`, `report_tests.rs`, `screen_tests.rs`, `terminal_tests.rs`, two cases in `input_tests.rs`.

## 3. Deep Reasoning Audit

### Logic & Architecture

- `handed`: set only around `.status()`; the default action comes before the `stop` flag, which `back_to_keys` clears, so no old
  Ctrl-Z acts on a later run: PASS. Without a shell: FINDING 1.
- `terminal_is_gone`: a SIGHUP alone leaves the terminal writable, so the wait goes on; after a real hang-up the write fails: PASS (both replayed).
- `watch` with a program as root and SIGTERM: the menu waits, the program keeps the keyboard and its question, then the menu ends: PASS (replayed).
- `watch` with a program of the user and SIGTERM: the program is ended and waited for, the terminal is given back: PASS (replayed).
- Tiny windows, resizing, `Report::rows`: unchanged since the second review: PASS.

### PAM Concurrency & Deadlines

No PAM code is touched. PASS.

### Panic Safety & Fail-Closed

- Terminal closed (its other side is closed) on the menu, the running page, a live program as root, the password, the setup
  wizard and a result: exit 129 each time, within 0.5 s, no process left and no panic text: PASS (replayed).
- `repaint` shows the cursor on the old terminal first, so its `Drop` writes nothing; when that write fails, the error reaches
  `drive` and `leave` does not drop it: PASS.
- Ctrl-C at the password goes back to the menu and starts nothing: PASS (replayed).

### Test Integrity & Anti-Weakening

PASS for the contracts. The signal paths have few automatic tests: FINDING 2.

### Memory, Bounds & Secrets

No change since the second review: the password is read by `sudo` only, the capture is bounded, its layout is linear. PASS.

### Supply Chain & Automation

No dependency, workflow or script changes. PASS.

### English-Only Policy

PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `crates/cli/src/terminal.rs:616` (`hand_over`) — when no shell started the menu (a terminal window that runs `soos-cli` itself), a
   Ctrl-Z during the setup wizard stops the menu for good, since its handler sends SIGSTOP, while the kernel stops nothing else. The wizard goes on,
   but at its end the window answers no more and must be closed. Read, not replayed. The code records this limit with its upgrade path, but
   `Docs/SOOS_CLI_CRATE.md` section 3.1 does not. Not blocking: no package installs `soos-setup`, and closing the window ends the menu.
2. **[MINOR]** `crates/cli/tests/it/terminal_tests.rs` — Ctrl-Z, a hang-up and SIGTERM during a run have no automatic test, although three rounds
   of review found defects there. They do not need `sudo`: the test bench on a pseudo-terminal can already send signals. A closed terminal
   and SIGTERM during a run would be the two cheapest. Not blocking.

## 5. Final Verdict

**VERDICT: APPROVED**
