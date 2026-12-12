# Architect Spec — Setup Phase Model: Retry a Phase Alone (GitHub #707.8, First PR)

Branch `feat/setup-phase-model`, walkthrough 401, matrix SET45–SET47 and STW21–STW22, ADR
2026-12-12 "Setup Phase Model: Explicit Phase Inputs and an Enumerated `--only-phase` Allow-List".
Builds on the third slice (`AI/architect_spec_setup_phase_retry.md`, PR #806, `--only-phase
enrollment`). Owner decision of 2026-12-12 on #707: restructure `scripts/setup.sh` so that any
phase can be retried on its own from the wizard, not only the enrollment.

## 1. Phase inventory

Each phase of `scripts/setup.sh`, what it reads, what it leaves for later phases, and whether it
can run alone. "Tail" means: when it fails, every other phase of the run has already finished, so
running it alone finishes the setup.

| Phase | Runs as | Inputs | Leaves for later phases | Alone |
|---|---|---|---|---|
| packages | root (escalation 1) | package groups (`check_build_deps.sh`), companion plan (companion group) | installed packages | no (plan, §5) |
| toolchain | build user | `cargo_path` | cargo | no (plan, §5) |
| build | build user | checkout, `CARGO_TARGET_DIR` | `target/release` artifacts | no: building without installing changes nothing; SET44 refuses `build` |
| system | root | artifacts of **this run's** build | installed files, unit, key, models | no (plan, §5) |
| access | root | `--user` | `soos` group membership | no (plan, §5) |
| presence | root | `--presence` | `<sysconfdir>/soos/presence.disable` | no (plan, §5) |
| lock widget | root | `--lock-widget` | `<sysconfdir>/soos/lockwidget.disable` | no (plan, §5) |
| push sender | root | companion plan (`--push-sender on`) | `soos-push-sender@<uid>.socket` enabled | no: part of the companion's root half (§5) |
| camera view (daemon) | root | companion plan (`--camera-view on`) | `<sysconfdir>/soos/daemon.toml` `[preview]` | no: same |
| verify | root | installed daemon | `CAMERA_OK` | inside `enrollment` (PR #806) |
| enrollment | root | installed daemon, local seat | template | **yes** (PR #806) |
| lock screen | session owner | lockers on `PATH`, the lock-widget state | GNOME extension enabled | **yes** (this PR) |
| companion | session owner | companion options, `remote.toml`, push sender socket, daemon `[preview]` | `remote.toml`, user units | **yes** (this PR) |

The enrollment (exit 3) and the companion (exit 5) are the two tail phases: `setup.sh` reaches
them only after every earlier phase finished, and their failure keeps everything else. The lock
screen never fails a run (its step only prints a command when `gnome-extensions enable` is refused),
but it has the fewest dependencies of all, and a user who logs out and back in for GNOME Shell to
load the system extension runs it again by itself.

## 2. The three couplings of ADR "Setup Wizard Retries Face Enrollment Alone", resolved

1. **The companion plan decides whether the root half enables the push sender.** The companion
   phase run alone computes its plan again in the same run (`resolve_companion`, unchanged), so
   nothing has to be persisted. What it cannot do is the root work: it never escalates. The
   root-side outputs it needs become preconditions (§3.3 P6, P7), checked read-only before any
   change.
2. **The lock-screen step reads the lock-widget answer.** The answer is already persisted by the
   root half in a root-owned file: `<sysconfdir>/soos/lockwidget.disable` (the file the GNOME
   extension reads; `lock_widget` in `setup.json` mirrors it). The lock screen run alone refuses
   `--lock-widget` and reads only that flag (`lock_widget_will_be_off`, unchanged). A flag that
   exists, or is a link, means off: the safe direction (setup then enables nothing).
3. **The system phase compares what is installed against this run's build.** Unchanged: the system
   phase stays refused alone (§5), so `system_up_to_date` and `install.sh` always see the artifacts
   of the same run. No artifact path is ever persisted or re-used across runs.

## 3. `scripts/setup.sh`

### 3.1 Allow-list

`--only-phase <PHASE>`: a `case` on the exact value, `enrollment|companion|lockscreen`; anything
else exits 2 ("--only-phase takes enrollment, companion or lockscreen"). The allow-list is the
`case` label and nothing else.

### 3.2 Options allowed with each phase (anything else exits 2 before any change)

| Phase | Allowed besides the directory options, `--yes`, `--dry-run`, `--user`, `--distro` |
|---|---|
| enrollment | `--enroll-other-user` (unchanged, SET44) |
| companion | `--tailscale-login`, `--rp-id` and the feature options (`--funnel` … `--ring`) |
| lockscreen | nothing more |

Refused for every phase: `--no-enroll`, `--reinstall`, `--skip-packages`, `--presence`,
`--lock-widget`, `--no-remote`, the internal options. `companion` and `lockscreen` are refused when
setup is started as root (they run as the session owner, never as root) and with `--system-phase`
(they have no root half). `--system-phase --only-phase` takes only `enrollment`.

### 3.3 `--only-phase companion` (user half only; no escalation)

Detection and preflight as in a full run, read-only. No package group is queried (no package
step). The build-side preflight **stays** (build user, cargo target directory owner, cargo
configuration ancestors): `install_remote.sh` builds `soos-remote` with cargo as the build user.
Preconditions (exit 2, nothing changed, message "…: run setup without --only-phase first"):

- P1 `<prefix>/bin/soos-enroll` is executable (soos installed; the message of SET44).
- P2 not started as root (parse time, §3.2).
- P3 `resolve_companion` decides the companion runs (`COMPANION_RUN=true`); otherwise "the phone
  companion would be skipped (<reason>): nothing to retry". With a companion option the existing
  `companion_skip` preflight failure applies first.
- P4 the target user is in the `soos` group (the access phase ran).
- P5 cargo exists for the build user (the toolchain phase ran).
- P6 push on (`PUSH_SENDER_PLAN=on`): `soos-push-sender@<uid>.socket` is enabled and active, unless
  its units are not installed (`sender_units_missing`: the full run then skips push as well).
- P7 camera view on (`CAMERA_DAEMON=on`): the daemon side is not `absent` and not `unreadable`
  (only the root half creates or reads it; `elsewhere`, `link` and `manual` are reports only, as in
  a full run).

Plan: `[PLAN] other phases: not run (--only-phase companion) - …`, then `print_companion_plan`
unchanged. Dry run, confirmation and `--yes` as in a full run. Then `run_companion_phase` unchanged
(its own journal, rollback and signal traps), `print_companion_guide` on success. Exit codes: 0, 2,
5, 129–143. The root state file is not read or written (no root half).

### 3.4 `--only-phase lockscreen` (user half only; no escalation)

Detection and preflight as for `enrollment` (no package group, no build user, no target
directory). Preconditions: P1, P2. Plan: `[PLAN] other phases: not run (--only-phase lockscreen)`,
then `print_lockscreen_plan` unchanged. Then `run_lockscreen_step` unchanged; exit 0 (2 on a
refusal). Idempotent: an enabled extension is `already done`.

### 3.5 Full run

Unchanged. The only edits on the full-run path are guards of the form "this phase builds
something" (`phase_builds`: no `--only-phase`, or `companion`) in place of "no `--only-phase`",
which are equivalent without `--only-phase`, and the re-indentation of the plan block that the user
phases do not print (`git diff -w` shows it is a pure re-indentation). The existing contracts
(`setup_contract`, `setup_user_phase_contract`, `setup_deps_contract`, `lockscreen_installer_contract`,
`setup_scanner_contract`) stay green without any edit.

## 4. Wizard (`soos-setup-tui`)

- `command::companion_retry_args(&Answers) -> Result<Vec<String>, WizardError>`: `--yes
  --only-phase companion`, a validated `--user`, then exactly the companion options of
  `setup_args` (same order, same validators, `check_consistency` first). `companion = false`
  yields `WizardError::CompanionOff` (no companion-only run without the companion).
  `setup_args` is refactored to share the companion part; its output is unchanged (STW tests).
- `RetryScope::Companion`: when the flow waits on `Step::Companion` after exit 5
  (`SetupOutcome::CompanionFailed`, every other phase finished) and the companion is not answered
  off. Otherwise unchanged (`Enrollment` after exit 3, else `FullRun`).
- Retry in the `Companion` scope runs `Action::Run(companion_retry_args)`; the full command stays
  in `last_args`. A new exit 5 is a new attempt of the same step; exit 0 finishes; any other exit
  (2 on a precondition, 1, 70 …) gives the full-run retry. Caps unchanged (3 attempts per step,
  `MAX_FAILED_RUNS`). A skip after exit 5 ends without a run (unchanged).
- UI: "Retry the phone companion only (the other steps are kept)".
- The lock screen never fails a run, so the wizard never offers a lock-screen-only retry; a failed
  root `lock widget` phase (exit 1, rolled back with the rest of the root journal) keeps the full
  retry.

## 5. Plan for the rest (later PRs of #707.8)

1. **Root flag phases (access, presence, lock widget).** Each is idempotent, but a failure rolls
   back the whole root journal of the run (`fail_and_rollback`), so the phases before it are undone
   and those after it never ran: retrying one alone cannot finish the setup. PR 2 would add
   `--only-phase access|presence|lock-widget` with a journal scoped to the one phase, the state file
   rewritten as by the enrollment-only run, and a wizard "continue" step: after a successful
   phase-only run with later steps still pending, the wizard shows the full command again
   (Review screen, no way back to the questions) instead of finishing. Owner decision needed: is a
   second confirmation acceptable there, or should the wizard chain the full run itself?
2. **Packages, toolchain.** First phases: the full retry already starts with them, and the package
   groups depend on the companion plan. A phase-only run gains nothing but would need the
   companion plan persisted; kept refused unless the owner wants a "packages only" entry point.
3. **System.** Needs the build of the same run (`system_up_to_date`, `install.sh --artifact-dir`).
   A system-only run would have to persist an artifact path and re-verify it, which reopens the
   time-of-check gap the same-run rule closes; kept refused. `--reinstall` with the full command
   is its retry.
4. **Push sender, camera view (daemon).** Root halves of the companion. PR 3 could let
   `--only-phase companion` escalate once for exactly these two root steps (journal, rollback),
   instead of refusing on P6/P7. Owner decision needed: one more escalation path in the companion
   retry.
5. **Verify.** Read-only and already inside `--only-phase enrollment`; a standalone entry point
   is only useful with item 1's wizard "continue" step.

## 6. Auditor constraints

- C1 The allow-list is one `case` on the exact value; an unknown phase, a missing value or a
  refused combination exits 2 before anything runs (read-only calls only).
- C2 `companion` and `lockscreen` never escalate and never run as root; they run no package
  manager, no `install.sh`, no `soos-admin`, no `systemctl` other than the read-only queries and the
  companion's own user units, and never `soos-enroll`.
- C3 No privilege or integrity check is relaxed: the companion keeps the build-side preflight
  (build user, target directory owner, cargo configuration ancestors) because it runs cargo; the
  system phase is never run alone; preconditions only add refusals.
- C4 Every precondition is read-only and runs before any change; the refusal names the missing
  phase and the fix ("run setup without --only-phase first").
- C5 Persisted inputs are the existing ones only: the root-owned lock-widget flag (read with `-e`/`-L`,
  never followed, any doubt means off) and the user-owned `remote.toml` (validated on read by
  `classify_remote_config` and `parse_user_remote_config`, unchanged). No new state file, no new key.
- C6 Wizard: no `unwrap`/`expect`/`panic!` in `src/`; the companion retry emits only options that
  `setup_args` emits, validated the same way.

## 7. Tests

- SET45 `setup_user_phase_contract`: companion alone after exit 5 (no escalation, no package, no
  `install.sh`, no root call; config and units set up), idempotent second run (`already done`,
  nothing changed), refused combinations (exit 2, nothing changed), preconditions P1, P2, P3, P4, P6
  (exit 2, nothing changed); dry run changes nothing.
- SET46 `lockscreen_installer_contract`: lock screen alone (enables the GNOME extension as the
  user, no escalation, no root call), idempotent, reads the root-owned flag (flag present: nothing
  enabled), refused combinations and preconditions P1, P2.
- SET47 static: the allow-list is exactly `enrollment|companion|lockscreen`, `--help` documents the
  three phases, and the full-run escalation line is unchanged.
- STW21 `phase_retry_tests`: `companion_retry_args`; exit 5 retries the companion alone; a new
  exit 5 is a new attempt; exit 0 finishes; a refusal (exit 2) or exit 1 gives the full retry; caps.
- STW22: the result screen after exit 5 shows "Retry the phone companion only".
