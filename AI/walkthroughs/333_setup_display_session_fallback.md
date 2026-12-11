# Walkthrough 333 — Setup local-seat fallback uses the operator's own desk session, attended runs only

- **Date**: 2026-12-11
- **Issue**: GitHub #624 (review finding SETAC-01, severity LOW, tracking #477; no backlog id) — **Branch**: `fix/setup-display-session-fallback`
- **Owner decision**: 2026-12-10, Q1 a (items a, b and c), Q2 option 2, Q3 a (SET13 and ADR 2026-10-13 item (3) amended), Q4 a
- **Matrix criteria**: SET13 (amended), SDF1–SDF3

## 1. Context

Face enrollment in `scripts/setup.sh` runs only from a local seat. When logind did not know the shell's own session
(a terminal started by the user service manager, `systemd-run --user --pty`, a tmux pane of a user service), the user
half fell back to `loginctl show-user "${TARGET_USER}" --property=Display`. Three gaps remained after GitHub #620
(`--enroll-other-user`):

- (a) the fallback read the `--user` target's desk session, not the operator's;
- (b) the GNOME lock-screen step ran `gnome-extensions enable` in the operator's own session and printed
  "enabled for <target>";
- (c) an operator in a sessionless remote shell borrowed their own desk session, and with `--yes` and no terminal
  `soos-enroll --yes` saved whatever face sat at that desk, with no prompt.

## 2. Change

- `scripts/setup.sh` `detect_local_seat`: the fallback now needs a terminal on stdin (`[[ -t 0 ]]`), so the root
  half's `soos-enroll` keeps its own `[y/N]` prompt; it queries `loginctl show-user "$(id -un)"` (validated with
  `valid_user_name`), never `TARGET_USER`. An unattended run records `SEAT_NOTE`, and the detection line reads
  `[DETECT] session: remote or no local seat (own session unknown to logind; an unattended run never borrows the desk
  session)`; the plan and the run then print the exact enrollment command.
- `scripts/setup.sh` `gnome_enable_blocker`: a target that is not the user of this session blocks the enable
  (`<target> is not the user of this session`); the plan says `printed only (...)` and the summary prints the command
  for that account's own GNOME session.
- `AI/DECISIONS.md`: ADR 2026-12-11 "Setup Local-Seat Fallback Uses the Operator's Own Desk Session, Attended Runs
  Only", amending ADR 2026-10-13 item (3).
- `Docs/PACKAGING_AND_PROVISIONING.md` (Local seat paragraph, lock-screen step row) and `Docs/LOCKSCREEN_WIDGET.md`.

A positive `Remote=yes` or seatless answer is still final, a root start still never falls back, and the #620 gate is
unchanged. Residual: an attended operator in a sessionless shell away from the PC still borrows their own desk
session, but then answers `soos-enroll`'s `[y/N]` prompt.

## 3. Tests

- `tests/invariants/src/setup_contract.rs`: new harness method `run_attended`, which runs setup.sh under `script`
  (util-linux) so stdin is a terminal while stdout stays a plain file; the `loginctl` stub gains
  `STUB_NO_DISPLAY_USER` (default unchanged).
  - SET13 `test_set_seat_falls_back_to_the_display_session_in_the_user_half` amended (owner Q3 a): the attended run
    still falls back and enrolls `alice`; the unattended run now detects "remote or no local seat", never calls
    `loginctl show-user` and prints the command; the root case is unchanged.
  - SDF1 `test_sdf1_fallback_reads_the_operator_session_not_the_target`, SDF2
    `test_sdf2_unattended_run_never_borrows_a_desk_session`.
- `tests/invariants/src/lockscreen_installer_contract.rs`: `bob` added to the `id` and `getent` stubs (setup only);
  SDF3 `test_sdf3_gnome_enable_never_runs_for_another_account`.

Red phase: the four tests failed against `origin/main` (the unattended run enrolled `alice`, `show-user bob` was
queried, and the GNOME step reported "enabled for bob").

## 4. Verification

- `cargo test --locked -p soos-invariants --all-features`
- `cargo fmt --all -- --check`, `cargo clippy --locked -p soos-invariants --all-targets --all-features -- -D warnings`
- `bash -n scripts/setup.sh` (shellcheck runs in CI)
