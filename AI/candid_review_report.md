# Candid Review Report

- **Date**: 2026-12-28
- **Target Branch**: `feat/gui-one-save`
- **Base (merge-base)**: `e7dfc7f8`
- **Reviewed-Diff-Fingerprint**: `3e28cd242faa2aa6a490c3850cb8584b7025fb028a4c70805f939447ede20a1e`
- **Audited Files** (all 58 files of the patch): `AI/architect_spec_desktop_interface.md`, `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/506_one_save_for_the_pc.md`, `Cargo.lock`, `crates/admin-cli/Cargo.toml`, `crates/admin-cli/src/args.rs`, `crates/admin-cli/src/config_write.rs`, `crates/admin-cli/src/error.rs`, `crates/admin-cli/src/lib.rs`, `crates/admin-cli/src/main.rs`, `crates/admin-cli/src/programs.rs`, `crates/admin-cli/src/settings_apply.rs`, `crates/admin-cli/src/settings_text.rs`, `crates/admin-cli/tests/it/main.rs`, `crates/admin-cli/tests/it/settings_apply_tests.rs`, `crates/admin-cli/tests/it/settings_text_tests.rs`, `crates/gui-onboarding/src/draft.rs`, `crates/gui-onboarding/src/feature_control.rs`, `crates/gui-onboarding/src/lib.rs`, `crates/gui-onboarding/src/own_settings.rs`, `crates/gui-onboarding/src/settings_state.rs`, `crates/gui/src/app.rs`, `crates/gui/src/app/capture.rs`, `crates/gui/src/app/settings_page.rs`, `crates/gui/src/app/tests.rs`, `crates/gui/src/interface.rs`, `crates/gui/src/interface/settings.rs`, `crates/gui/src/interface/settings/row.rs`, `crates/gui/src/lib.rs`, `crates/gui/tests/it/draft_tests.rs`, `crates/gui/tests/it/feature_control_tests.rs`, `crates/gui/tests/it/feature_restart_check_tests.rs`, `crates/gui/tests/it/interface_profiles_tests.rs`, `crates/gui/tests/it/interface_settings_tests.rs`, `crates/gui/tests/it/main.rs`, `crates/gui/tests/it/remote_android_edit_tests.rs`, `crates/gui/tests/it/remote_pending_restart_tests.rs`, `crates/gui/tests/it/settings_state_tests.rs`, `crates/settings/src/change.rs`, `crates/settings/src/edit.rs`, `crates/settings/src/known.rs`, `crates/settings/src/lib.rs`, `crates/settings/src/request.rs`, `crates/settings/src/sections/mod.rs`, `crates/settings/src/sections/needs.rs`, `crates/settings/tests/catalogue.txt`, `crates/settings/tests/it/main.rs`, `crates/settings/tests/it/request_tests.rs`, `crates/settings/tests/it/state_tests.rs`, `Docs/DAEMON.md`, `Docs/GUI_APPLICATION.md`, `Docs/GUI_ONBOARDING_CRATE.md`, `Docs/SETTINGS_CRATE.md`, `nix/package.nix`, `packaging/polkit/org.soos.policy`, `tests/invariants/src/settings_crate_contract.rs`

## 1. Executive Summary

The app changes the settings of root through one `pkexec soos-admin settings apply` (GitHub #920.6, step 2). What it was stacked
on is in `main` now (#1041, #922, #1042), so the fingerprint covers step 2 only:

- `c68c1a50..7fb6415b`: reviewed in depth in the first round, CHANGES_REQUESTED for F65 and F66;
- `19666d12`: the corrections of F65 to F75, second round, APPROVED;
- `8934ddb3`: the corrections of F76 to F78, third round, APPROVED;
- `787ec47f`: joined with `main`. This round checked the join only: apart from this report, `git diff e7dfc7f8 787ec47f` has the same
  files, the same modes and the same added and removed lines, in the same order, as the approved `git diff c68c1a50 f1c8550a`. So
  nothing of `main` is undone, and nothing slipped in. What `main` got below step 2 meanwhile is the GNOME lock screen of #1041, its
  pages, and one comment of a test: no Rust code of production.

F65 to F78 are corrected. The last corrections bring no new finding.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

`c68c1a50..8934ddb3`: 48 test functions added, none removed, one renamed by its new contract. No `#[ignore]`, `should_panic` or
`cfg(any())`.

| Removed or changed check | Judgment |
|---|---|
| DUI61, DUI62, DUI53, DUI116, `catalogue.txt` | follow from "change what you want, then one Save"; all listed in walkthrough 506 section 3. As strong as before or stricter |
| DUI147, helper `turn` moved out of its test and given a clock | no assertion changed |
| `test_dui161_a_text` (in `19666d12`) | the text is no longer an `Ask`, so the test asks `take_text`. Nothing at a letter, given once when the field is left, given up with Escape, never longer than the row: all kept. New: the text and the click are both there after a click on a row above, on a row below and on another section. Stricter |
| Fixtures of `remote.toml` in four suites (in `19666d12`) | files 0600 and folders 0700 in place of the umask of the shell. No assertion touched; the refusal of a file that others can write keeps its own tests |

`19666d12` adds six tests and extends four. They cover F65 to F71 and F73. Read against the old code, each new case would fail
on it; for F65 to F69 and F71 the temporary tests of the first round had shown it.

`8934ddb3` removes no assertion and adds no test function. It extends two tests: a service that comes up during the check is
restarted (F76), and a refused text stops "Save" and the close (F77). Both would fail on the code before. No weakening found.

## 3. Deep Reasoning Audit

### Logic & Architecture

| Attempt | What the code does | |
|---|---|---|
| a name, field, path, account or value outside the list; a name twice; a key without a row | the whole list is refused | PASS |
| the ultrasonic sensing on, a camera by name, the notice of the lock screen, lost mode, through the list | refused | PASS |
| the app lies about what protects less | the command works it out from its own reading | PASS |
| a stale page; `daemon.toml` changed between the reading and the rename | refused | PASS |
| the service dies with the new file; the last step fails after the restart | everything back in reverse, one more restart | PASS |
| the way back of the Wi-Fi rule while the airplane mode rule was there | only the file that was added goes; also when the installation stopped before it | PASS (F69 corrected) |
| the state cannot be read | nothing is written | PASS (F67 corrected) |
| `activating`, `reloading`, an unknown word | restarted | PASS (F67 corrected) |
| a paused service that is resumed while the new file is checked | the state is read after the check, right before the write: restarted | PASS (F76 corrected) |
| a number together with the end of its switch | the command refuses the list; the page has already taken it out of the draft. A number equal to the usual one, or written by hand, is not refused | PASS (F68 corrected) |
| a mode of the key with only a plain stick | refused, unless the new file accepts the stick | PASS (F70 corrected) |
| the stick no longer accepted while the key is required and no other key counts | refused; choosing "Never" at the same time is allowed, so nobody is held there | PASS |
| an answer taken for a success | only the exact line | PASS |
| a text typed, then Save, Discard, another row, another section, or the window closed | the text goes in the draft first, then the click is carried out | PASS (F66 corrected) |
| the window loses the focus, or Escape | the text stays, or is given up | PASS |
| a text that is refused, then "Save" or a close | the reason is shown, and neither goes on; the next click on "Save" or the next close works, so the window is never held | PASS (F77 corrected) |
| closing during a save | the waiting picture stays; no question before the PC was read again; after a success the window closes, after a failure the question comes | PASS (F73 corrected) |
| the draft shown as true | only rows of the administrator use it, each with "Not saved yet" or its warning | PASS |

`settling` always ends: it is cleared as soon as no reading runs, also when a reading could not start. Lines in `src/`: `gui`
19,439, `daemon` 19,678 (unchanged), `gui-onboarding` 8,217, `settings` 4,857, `admin-cli` 15,458: under the 20,000 of BL7.

### PAM Concurrency & Deadlines

- `crates/pam` is not in the diff: PASS.
- `pkexec` runs on the worker of the features, never on the interface thread; the command waits at most 10 s for its list, and
  each program that it runs has a limit: PASS.

### Panic Safety & Fail-Closed

- No `unwrap`, `expect`, indexing or `panic!` in the new production code. No path from an error to a success: PASS.

### Test Integrity & Anti-Weakening

- See section 2: PASS.

### Memory, Bounds & Secrets

- The command sets the mask 022 before it makes anything, and the folder of every file that it writes is checked: a real
  folder, of root, not writable by others, made 0755. An open folder of drop-ins is refused and the list goes back: PASS (F65
  corrected). The test runs itself again under `umask 0` and looks at the folders and the files.
- `O_NOFOLLOW`, owner and mode checked, candidate 0600 with `O_EXCL`, taken away on every path that returns: PASS.
- The contact is in no argument and in no log, the new lines "Perhaps so now" included; those name each change and the UID when
  not everything is back: PASS (F71 corrected).
- The programs of root have fixed paths and an empty environment: PASS.

### Supply Chain & Automation

- No crate from outside; `soos-admin-cli` uses `soos-settings`. Both new paths are moved in `nix/package.nix`: PASS.

### English-Only Policy

- PASS. No personal data in the new parts.

### Not covered

- The code of `main` below step 2, reviewed in its own pull requests. Only what the new parts touch was opened.
- `soos-admin`, `pkexec`, `soos-enroll` and the app were not started; nothing ran as root. A real Save
  on a PC was tried by the owner, as the author reports: two settings, one restart, two lines of the journal.
- The full gate is the one of the author at `8934ddb3`, read from its output: format and clippy clean, 9,010 tests pass, one
  fails, `test_camera_device_path_uses_stable_by_id`, attributed to the machine (GitHub #1027). `cargo deny` is left to CI.
- After the join no full gate was seen by this review: CI on `787ec47f` or later has to be green before the merge.
- In the later rounds nothing was built or run by the reviewer: the corrections were judged by reading, and their tests by the gate.
  That the tests pass with a umask of 002 is the word of the author.
- The deliberate breakages of the author were not repeated. The pictures of the pages were not looked at.

## 4. Detailed Findings & Action Items

No open finding of step 2. Those kept from the earlier pull requests stand in their reports.

History of the branch:

| Finding | Severity | State at `8934ddb3` |
|---|---|---|
| F65, root makes the folder of the drop-ins with the umask of the caller | MAJOR | corrected twice over, in `run` and in `safe_folder`; tested under an open mask |
| F66, a typed contact is lost with a click elsewhere | MAJOR | corrected by `take_text`, tested in the page and in the window |
| F67, an unknown state counts as paused | MINOR | corrected, tested |
| F68, a number dropped and said to be saved | MINOR | corrected on both sides, tested |
| F69, the way back removes the airplane mode rule | MINOR | corrected, tested |
| F70, a plain stick counts as any key | MINOR | corrected, tested |
| F71, an incomplete way back leaves no trace of the changes | MINOR | corrected, tested |
| F72, T10 and a terminal | SUGGESTION | T10 now says it |
| F73, closing during a save | SUGGESTION | corrected, tested |
| F74, F75, a comment and a sentence | SUGGESTION | corrected |
| F76, the state of the service was read before the check and used after it | SUGGESTION | corrected, tested |
| F77, a refused contact was passed over by "Save" and by a close | SUGGESTION | corrected, tested |
| F78, the words for a missing key | SUGGESTION | corrected |
| F63, F64, two texts of step 1 | SUGGESTION | corrected on this branch |
| the other F65, of the report of `feat/gui-own-settings` (fixtures and a umask of 002) | SUGGESTION | corrected in `19666d12` |

## 5. Final Verdict

**VERDICT: APPROVED**
