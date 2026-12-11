# Candid Review Report

- **Date**: 2026-12-11
- **Target Branch**: `fix/p3-setup-remote-gui-batch` (GitHub #565 PLOC-02, #624 SETAC-01, #553 GUI-08 part A)
- **Base (merge-base)**: `63a8baac`
- **Reviewed-Diff-Fingerprint**: `18c9c26468b38076f6bfe9279c4a87d32a87c48c41549a289133ad5a0a93799c`
- **Audited Files**: `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`,
  `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/331_camera_ownership_wording.md`,
  `AI/walkthroughs/333_setup_display_session_fallback.md`,
  `AI/walkthroughs/334_gui_lazy_profile_load.md`, `Docs/CAMERA_V4L_CRATE.md`, `Docs/DAEMON.md`,
  `Docs/GUI_APPLICATION.md`, `Docs/LOCKSCREEN_WIDGET.md`, `Docs/PACKAGING_AND_PROVISIONING.md`,
  `Docs/SECURITY_AND_QUALITY_GUIDELINES.md`, `crates/camera-v4l/src/v4l_impl.rs`,
  `crates/gui/src/app.rs`, `crates/gui/src/app/capture.rs`, `crates/gui/src/lib.rs`,
  `crates/gui/src/profiles_load.rs`, `crates/gui/tests/profiles_lazy_load_tests.rs`,
  `scripts/setup.sh`, `tests/invariants/src/camera_ownership_contract.rs`,
  `tests/invariants/src/lib.rs`, `tests/invariants/src/lockscreen_installer_contract.rs`,
  `tests/invariants/src/setup_contract.rs`

## 1. Executive Summary

Three P3 fixes, each matching the bold owner recommendation of 2026-12-10:

- **#565** (Q1 a, Q2 a, Q4 a, Q5 a): documentation-only rewording of the camera ownership claim
  (`AGENTS.md` "Camera" line, ARCHITECTURE row, crate docs, new ADR), plus a journal-only `EBUSY`
  warning that names the auto-standby resume context (`StandbyResume`, `device_busy_warning`);
  no `/proc` scan, no udev rule, no change of the capture path itself.
- **#624** (Q1 a, Q2 option 2, Q3 a, Q4 a): `detect_local_seat` falls back to the operator's own
  `Display` session (`id -un`, validated by `valid_user_name`) instead of the `--user` target's,
  and only when stdin is a terminal; an unattended run records `SEAT_NOTE` and prints the
  enrollment command. `gnome_enable_blocker` refuses `gnome-extensions enable` for another
  account. SET13 amended under Q3 a.
- **#553 part A** (Q1 a, Q2 a): `SoosApp::new` no longer calls `refresh_profiles()`; a pure
  `ProfilesLoadGate` submits the Polkit list once, on the first frame the Profiles tab is shown;
  until a list is known the guided-enrollment Save always asks for the explicit second click
  (`save_needs_confirmation(.., None, ..)`), so the #547 replacement guard is not skipped.

No CRITICAL or MAJOR finding.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

Test files touched: `crates/gui/tests/profiles_lazy_load_tests.rs` (new),
`tests/invariants/src/camera_ownership_contract.rs` (new), `tests/invariants/src/lib.rs`
(module registration only), `tests/invariants/src/lockscreen_installer_contract.rs` (stub lines
for a `bob` account plus the new SDF3 test), `tests/invariants/src/setup_contract.rs` (stub
`STUB_NO_DISPLAY_USER`, `Harness::run_attended`, SET13 amended, new SDF1/SDF2), inline
`mod tests` of `crates/camera-v4l/src/v4l_impl.rs` (new COW5-COW7).

Removed/changed assertion lines: one, in `setup_contract.rs` SET13,
`assert!(text(&out).contains("[DETECT] session: local seat"))`. It is re-asserted verbatim
(with a diagnostic message) on the same scenario run through `run_attended` instead of `run`.
The amendment is authorised by owner decision #624 Q3 a (amend SET13 and the reading of
ADR 2026-10-13 item (3), required by Q2 option 2): an unattended run must no longer fall back.
The former unattended case is kept as a new, stricter block (remote verdict, the
`unattended run` note, the exact command printed, no `loginctl show-user`, no `soos-enroll`).
The root-start block is unchanged. No other assertion was removed or loosened.

New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): none. Inline test modules
added/removed: none (tests added inside the existing `mod tests`).

## 3. Deep Reasoning Audit

### Logic & Architecture
- **#624, wrong account queried**: with `--user bob --enroll-other-user` from a sessionless
  attended shell, the fallback queries `loginctl show-user alice` (operator), never bob (SDF1);
  bob at his own desk with the operator sessionless yields "remote" and the printed command
  (SDF1 second half). PASS.
- **#624, silent enrollment**: `--yes` with stdin not a terminal returns before any `loginctl
  show-user` call; the plan reads `skipped (remote session or no local seat)` and no
  `soos-enroll` runs (SDF2, SET13 amended). The root half passes `--yes` to `soos-enroll` only
  without a terminal, and an attended run always reaches the `[y/N]` prompt of
  `crates/enrollment-cli/src/main.rs:187`, so the comment's claim holds. PASS.
- **#624, positive remote answers**: SSH variables and `Remote=yes`/seatless verdicts still
  return before the new code; a root start still calls `detect_local_seat false`. PASS.
- **#624 (b)**: `gnome_enable_blocker` checks `session_user != TARGET_USER` after the root check
  and before the seat check; the existing printed-command paths (`scripts/setup.sh:1606`,
  `:1643`) produce the SDF3 strings. PASS.
- **#553**: the default tab is `AppTab::LiveInspection` (`crates/gui/src/app.rs:254`), so the
  gate does not fire at start-up; the capture app pre-marks the gate as listed so screenshots
  never submit. A local/dev store is still read in process at start-up. Refresh and
  post-enrollment reloads call `note_requested`, so the first open does not duplicate a pending
  request. A dismissed Polkit dialog is not re-shown automatically (GLP2). PASS.
- **#553, replacement guard**: with an unknown list the first Save for a UID always arms and
  warns; `replacing` stays `false` in that case but only drives the post-save message
  (`crates/gui/src/app.rs:2071`), and `import --yes` already overwrites deliberately. See
  SUGGESTION below.
- **#565**: `StandbyResume::entered()` is set on wake from standby, cleared on `Suspend` and on
  any error after a published frame; a busy retry keeps it (COW7). The plain branch keeps the
  previous behavior minus the false "only owner" claim. PASS.

### PAM Concurrency & Deadlines
- No file of `crates/pam` changed. The camera change only alters a log string in the capture
  thread. PASS.

### Panic Safety & Fail-Closed
- New production code (`StandbyResume`, `device_busy_warning`, `ProfilesLoadGate`,
  `save_needs_confirmation`) has no `unwrap`/`expect`/indexing. In `setup.sh` every new failure
  (`id -un` failing, invalid name, `loginctl` failing or timing out via `run_bounded`) leaves
  `LOCAL_SEAT=false`: fail safe. No path turns an error into enrollment or `PAM_SUCCESS`. PASS.

### Test Integrity & Anti-Weakening
- See §2. New tests fail against plausible wrong implementations: SDF1 fails if the target is
  queried, SDF2 fails if the terminal check is missing, SDF3 fails if `gnome-extensions enable`
  runs for bob, GLP5 fails if the constructor calls `refresh_profiles(`, COW8 ties the
  supervisor to the helper.
- **Privileged host commands**: the setup and lock-screen harnesses run `setup.sh` with
  `env_clear()`, a stub `PATH` and fake `--prefix/--sysconfdir/--localstatedir/--runstatedir`
  roots; `systemctl`, `loginctl`, `sudo`, `pkexec`, `id`, `gnome-extensions` and `soos-enroll`
  are stubs logging to the harness log. `run_attended` only adds the real util-linux `script`
  binary to allocate a pty (unprivileged, typescript to `/dev/null`). GUI and camera tests are
  pure. No test reaches the host system bus, `pkexec` or `sudo`. PASS.

### Memory, Bounds & Secrets
- The new journal lines name the device path and backoff only; no frame, embedding or holder
  identity, no `/proc` scan. `SEAT_NOTE` is a fixed string. No new allocation on untrusted
  input. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/` or hook change. `scripts/setup.sh` is root-reachable
  shell: the new code runs in the user half only (`detect_local_seat true`), every expansion is
  quoted, the user name is validated before it reaches `loginctl`, and the call is bounded by
  `LOGINCTL_TIMEOUT_S`. PASS.

### English-Only Policy
- All code, comments, docs, walkthroughs and test messages are in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `tests/invariants/src/setup_contract.rs:781` — `Harness::run_attended` requires the
  util-linux `script` binary at `/usr/bin/script` or `/bin/script` and a working pty; the
  attended SET13/SDF1 cases panic on a runner without them. Present on the GitHub Ubuntu runners
  and Arch; keep it in mind if the invariants ever run in a minimal container.
- **[MINOR]** `AI/DECISIONS.md:220`, `AI/DECISIONS.md:221`, `AI/VERIFICATION_MATRIX.md`
  (component headings `camera-ownership-wording`, `gui-lazy-profile-load`) — the ADR and matrix
  entries name the planned branches `fix/camera-ownership-wording`,
  `fix/setup-display-session-fallback` and `fix/gui-polkit-profiles-prompt`, while the work lands
  on `fix/p3-setup-remote-gui-batch`. Traceability only; correct at the next edit.
- **[SUGGESTION]** `crates/gui/src/app.rs:1996` — with no list known in Polkit mode, `replacing`
  is `false` even when the confirmed second click overwrote an existing template, so the
  post-save message may not say "replaced". The overwrite itself is explicitly confirmed.
- **[SUGGESTION]** Walkthrough numbering skips 332 (331, 333, 334); harmless if 332 belongs to a
  parallel branch.

## 5. Final Verdict

**VERDICT: APPROVED**
