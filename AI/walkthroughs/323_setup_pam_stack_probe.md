# Walkthrough 323 — Setup reports an already activated PAM stack

- **Date**: 2026-12-10
- **Issue**: GitHub #623 (review finding SETAB-03, tracking #477; no backlog id) — **Branch**: `fix/setup-pam-stack-probe`
- **Matrix criteria**: SPS1 to SPS10

## 1. Context & Objectives

`scripts/setup.sh` printed "PAM is not activated by this version" in its usage text and summary, and
`[PLAN] later: not in this version - PAM activation` in its plan, on every run. It never read a PAM stack.
On a host where the owner had already put `pam_soos.so` into `system-auth` or `common-auth` by hand, a face
enrolled by setup (`--user` for a second account, or after the template was deleted) is a credential for
`sudo`, `su` and every other caller at once, while setup said the opposite. Severity INFO: misleading risk
messaging only. Objective: a bounded, read-only probe that parses (never runs) the family's stack and drives
the detection, plan, enrollment and summary lines, with the result recorded in the state file.

## 2. Architect Design

- New `scripts/pam_stack_probe.sh --sysconfdir <abs dir> --family <arch|debian|fedora>`: prints one line,
  `active<TAB><file>`, `notify-only<TAB><file>`, `unreadable<TAB><file>` or `inactive`; exit 2 on usage
  errors. Files: Arch `pam.d/system-auth`; Debian `pam.d/common-auth`; Fedora `pam.d/system-auth`,
  `pam.d/password-auth`, `authselect/system-auth`, `authselect/password-auth`. Bounds: four files at most,
  regular files only, `MAX_STACK_BYTES` = 65536 per file through `head -c`.
- Parsing follows Linux-PAM: `#` to end of line is a comment, a trailing backslash joins lines, the type is
  case-insensitive with an optional `-`, a bracketed control may span words. An `auth` rule whose module
  basename is `pam_soos.so` is the face rule unless it has the argument `event=password-failed` (the
  password-failure hook, which never authenticates); see section 7 for the exact line assembly.
- `setup.sh`: `PAM_PROBE_TIMEOUT_S` = 5, `probe_pam_stack` (runs the probe under `run_bounded`, validates the
  answer grammar, else `unchecked`), `pam_stack_detected`. The user half probes in its detection block; the
  root half (`--system-phase`) probes again after `resolve_pam_dir`. Optional state key `"pam_stack": "active"`,
  written only while active (a default `setup.json` keeps its format-1 bytes), accepted by `read_state` with
  that single value.
- Invariants touched: SET3 (no `/pam.d` literal in `setup.sh`) is kept unchanged, which is why the parser is
  a separate script with its own read-only contract (SPS1). ADR 2026-12-10 "Setup Reports an Already
  Activated PAM Stack Through a Separate Read-Only Probe".

## 3. Plan Evaluation

Checked against ADR 2026-10-13 "One-Command Setup" item (9) (PAM activation stays out of setup: unchanged,
the probe only reads) and SET3 (would have rejected an inline probe: avoided by the separate script, not by
editing SET3). Rejected alternatives are listed in the ADR (`authselect current`, a raw `grep`, following
includes into per-service files). Verdict: approved.

## 4. Tester Contract

`tests/invariants/src/setup_contract.rs`:

| Test | Criterion |
|---|---|
| `test_sps1_probe_is_bounded_read_only_and_never_runs_pam_tools` | SPS1 |
| `test_sps2_probe_parses_the_family_stack_like_linux_pam` | SPS2 |
| `test_sps3_probe_bounds_reads_and_skips_non_regular_files` | SPS3 |
| `test_sps4_active_stack_is_reported_and_never_called_not_activated` | SPS4 |
| `test_sps5_inactive_stack_keeps_the_not_activated_wording` | SPS5 |
| `test_sps6_documentation_and_traceability` | SPS6 |
| `test_sps7_probe_continuations_comments_and_event_value_follow_linux_pam` | SPS7 (review round 1) |
| `test_sps8_unchecked_probe_has_its_own_summary_wording` | SPS8 (review round 1) |
| `test_sps9_probe_reports_a_gdm_only_face_rule` | SPS9 (review round 2) |
| `test_sps10_gdm_only_stack_is_reported_and_never_called_not_activated` | SPS10 (review round 2) |

SPS4 and SPS5 are the issue's regression test: setup run against a fake `--sysconfdir` whose
`pam.d/system-auth` calls `pam_soos.so` must not print "PAM is not activated". Red evidence: with the
`origin/main` `setup.sh` put back, SPS1 fails (no bounded probe call), SPS4 on the missing
`[DETECT] PAM: active in` line and SPS5 on the missing `[DETECT] PAM: not activated` line (3 of 6 failed;
SPS2, SPS3 and SPS6 exercise the new probe and documents only). Harness change (setup only, no assertion touched): the fake
checkout of `Harness::new` also copies `scripts/pam_stack_probe.sh`. No existing test changed.

## 5. Auditor Constraints

1. The probe never writes and never runs a PAM tool: no `>` redirection other than `>&2`, no `rm`, `mv`,
   `cp`, `ln`, `touch`, `chmod`, `chown`, `install`, `tee`, `mkdir`, `truncate`, `dd`, `sed -i`, `eval`,
   `source`, `authselect`, `pam-auth-update`, `pamtester` (SPS1).
2. Bounded: four files, 64 KiB each through `head -c`, regular files only (FIFOs and devices are never
   opened), the whole probe under a 5 s `run_bounded` (SPS1, SPS3).
3. Fail safe: an unreadable file gives `unreadable` (summary "PAM: unknown"), never "inactive"; a missing or
   failing probe, or an answer outside the grammar (control characters, relative path), gives `unchecked`
   and changes no decision (SPS3).
4. No secret: stack files hold no secret; only a path is printed and the state key holds no path.
5. `setup.sh` keeps every existing invariant: no `/pam.d` literal (SET3), `bash` is already in
   `REQUIRED_TOOLS`, no `eval`.

## 6. Implementation

- `scripts/pam_stack_probe.sh` (new, executable).
- `scripts/setup.sh`: constant, probe call in both halves, detection line, enrollment plan note, `[PLAN] PAM:
  already active` line, warning after a new enrollment, summary wording, state key read and write, usage
  text ("Setup never activates PAM: it only reports whether the PAM stack of the distribution already calls
  pam_soos.so").
- The state key is `pam_stack`, not `pam`: SET2 forbids any package name of `check_build_deps.sh` (Arch
  `pam`) as a shell word of `setup.sh`.
- `tests/invariants/src/setup_contract.rs`: SPS1–SPS6 and the harness copy line.
- Docs: `Docs/DISTRIBUTION_DEPLOYMENT.md` (section 2 note), `Docs/PACKAGING_AND_PROVISIONING.md` (state key
  and "PAM stack probe" paragraph); `AI/DECISIONS.md` ADR; `AI/VERIFICATION_MATRIX.md` SPS1–SPS6.

## 7. Candid Review

The first candid review (CHANGES_REQUESTED, MINOR findings only) was addressed in a follow-up commit:

- Line assembly (see section 8 for how it compares with the Linux-PAM sources): the comment is removed from each physical line
  first, so a backslash inside a comment never continues the line; blank and comment-only lines are skipped
  even inside a continuation; trailing blanks after a continuation backslash are ignored.
- Only `event=password-failed` is the notification hook; any other `event=` value is the face rule, as
  `crates/pam/src/config.rs` runs it.
- The `unchecked` status has its own summary line, `PAM: not checked (scripts/pam_stack_probe.sh did not
  answer): if the stack calls pam_soos.so, an enrolled face is accepted now by every service that includes
  it.`
- SPS3 asserts `unreadable` only when the `0o000` file really cannot be read (root bypasses the mode), like
  `setup_user_phase_contract.rs`; the assertion is unchanged where it applies.
- New contracts SPS7 (line assembly and `event=` value) and SPS8 (`unchecked` summary); with the previous
  probe every `active` layout of SPS7 and the continued `event=password-failed` rule give the wrong
  verdict, and SPS8 fails on the summary line.

## 8. Second Review Round (after the rebase onto `main`)

The second candid review approved the change with minor findings, fixed here:

- **GDM stack.** On a host where `soos-admin gdm enable` added `pam_soos.so` to `pam.d/gdm-password`
  while the shared stack has no face rule, setup said "not activated" although a face opens the GDM
  login. The probe now also reads `<sysconfdir>/pam.d/gdm-password` for every family and answers
  `gdm-active<TAB><file>` when the only face rule is there (a face rule in the shared stack still wins).
  Setup prints `active for the GDM login only in <file>` in the detection block, the plan and the
  summary, says the template is accepted at the GDM password prompt, warns after an enrollment and
  records `"pam_stack": "gdm"`. With no face rule anywhere the detection and summary lines name both
  the shared and the GDM stack. New contracts SPS9 (probe) and SPS10 (setup); before the fix SPS9 failed
  on `inactive` and SPS10 on the missing detection line.
- **Walkthrough number.** 311 to 319 are taken on `main` and 320 by the open intruder vignette pull request; 321 and 322 are the camera driver timestamp and consensus suspend-gap walkthroughs grouped in the same pull request, so this walkthrough is 323, and SPS6, the ADR and the
  matrix header follow.
- **ADR item (1) and SPS2.** Both stated the old rule (any `event=` argument makes the notification
  hook); they now state the code and SPS7: only exactly `event=password-failed` does.
- **Harness copies.** The fake checkouts of `setup_user_phase_contract.rs`, `lockscreen_installer_contract.rs`
  and `setup_deps_contract.rs` also copy `scripts/pam_stack_probe.sh` (setup only, no assertion changed),
  so those suites run setup with the probe instead of the `not checked` path.
- **Downgrade.** `Docs/PACKAGING_AND_PROVISIONING.md` and the ADR say that an older `setup.sh` refuses a
  `setup.json` holding `pam_stack`: remove the file before going back.
- **Line assembly versus Linux-PAM.** Checked against the Linux-PAM sources (1.5 `_pam_assemble_line`
  in `libpam/pam_handlers.c`; 1.6 to 1.7 `_pam_line_assemble` in `libpam_internal/pam_line.c`, the same
  file in 1.6.1, 1.7.1 and the current master). Linux-PAM ends a logical line at every physical line
  that holds a `#` after its content, even after a backslash; since 1.6 it also ends it at a blank or
  comment-only line inside a continuation, which 1.5 skips. The claim that a backslash before a trailing
  comment still continues the line is therefore not Linux-PAM's behaviour. The code is kept, and the
  assumption is documented (probe header, ADR item (4), `Docs/PACKAGING_AND_PROVISIONING.md`): in these
  cases Linux-PAM parses a broken rule that never runs `pam_soos.so`, while the probe may say `active`;
  it never says `inactive` for a stack that runs `pam_soos.so`, the safe direction for a report.

## 9. Verification Results

See the commit gate: `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets
--all-features -- -D warnings`, `cargo test --locked --workspace --all-targets --all-features`,
`cargo deny --locked check`.

## 10. Known Limitations / Follow-ups

- The probe reads only the shared stack of the family and `pam.d/gdm-password`. Another service file that
  calls `pam_soos.so` directly (without the shared stack) is not reported; `soos-admin pam check` remains the per-service report.
- `@include` and `substack` lines are not followed.
- A stack file larger than 64 KiB is read only up to the bound.
