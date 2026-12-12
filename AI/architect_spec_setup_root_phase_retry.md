# Architect Spec — Setup Root Phases Retried Alone (GitHub #707.8, Second PR)

Branch `feat/setup-root-phase-retry`, walkthrough 404, matrix SET48–SET52 and STW23–STW25, ADR
2026-12-12 "Setup Root Flag Phases Retried Alone With a Phase-Scoped Journal". Builds on the first
PR (`AI/architect_spec_setup_phase_model.md`, PR #807) and implements item 1 of its section 5.

Owner decisions of 2026-12-12 on #707:

1. The root phases are retried alone (PAM access, presence, lock widget), each with a rollback
   journal of its own. After such a retry succeeds, the wizard runs the rest of the setup itself,
   with no second confirmation.
2. The companion retry never escalates: its root parts (push sender, camera view) stay refused,
   and the message sends the user to the full setup.

## 1. Allow-list

`--only-phase <PHASE>` stays one `case` label on the exact value:
`enrollment|companion|lockscreen|access|presence|lock-widget`; anything else exits 2 ("--only-phase
takes enrollment, companion, lockscreen, access, presence or lock-widget"). The phase name
`lock-widget` is the name of its option (`--lock-widget`) and of its phase marker (`lock widget`).
Still refused: `packages`, `toolchain`, `build`, `system`, `verify`, `state`, `push-sender`,
`camera-view` (spec of the first PR, section 5, items 2–4; owner decision 2 for the last two).

## 2. Options allowed with each root phase (anything else exits 2 before any change)

| Phase | Allowed besides the directory options, `--yes`, `--dry-run`, `--user`, `--distro` |
|---|---|
| access | nothing more |
| presence | `--presence on\|off` (without it the phase reports the current state) |
| lock-widget | `--lock-widget on\|off` (without it the phase reports the current state) |

Refused for each: `--no-enroll`, `--enroll-other-user`, `--reinstall`, `--skip-packages`,
`--no-remote`, every companion option, the option of the other flag phase, the internal options
except under `--system-phase`. A root start (`sudo ./scripts/setup.sh --only-phase access --user
alice`) runs the root half directly, as for `enrollment`. `--system-phase --only-phase` takes
`enrollment`, `access`, `presence` and `lock-widget`, never `--artifact-dir`.

## 3. Preconditions (read-only, before any change)

"Installed and verified" is the part of `system_up_to_date` that does not need a build of the same
run (the build comparison is the system phase's own same-run rule, which a phase-only run never
relaxes or re-uses):

- R1 `soos-enroll`, `soos-admin` and `soos-daemon` are executable at their installed paths;
- R2 the `soos` group exists (`getent group soos`);
- R3 the installed models verify (`download_models.sh --check-only`, the checksum check of the
  system phase);
- R4 `soos-daemon.service` is enabled.

The user half checks them in its preflight (exit 2, "…: run setup without --only-phase first;
nothing was changed"); the root half checks them again as root before arming its journal (exit 4
through the user half, 2 in a root start, the existing `STATE_REFUSE_CODE` rule). `root_preflight`
(state file and symbolic links) runs unchanged in the root half.

## 4. Root half: one phase, its own journal

`run_root_phase_only`: R1–R4 again, then `JOURNAL=()`, `ROLLBACK_ARMED=true`, the one phase
function unchanged (`phase_access`, `phase_presence` or `phase_lock_widget`), and on failure
`fail_and_rollback "<phase>"` (exit 1). The journal holds only the entries of that phase, so a
failure undoes only that phase (for example the `presence.disable` flag and the `/etc/soos`
directory it created); the phases of earlier runs (the group added by an earlier full run, the
other flag) are never journaled and never undone. The signal traps are those of the full root
half. On success `finish_with_state 0`: the state file is rewritten as by the enrollment-only run
(sticky keys kept by `read_state`, the rest recomputed from the live system), so an access retry
records `group_added_by_setup` and a presence retry `presence_flag_created_by_setup`.

No other phase runs: no `install.sh`, no package, no cargo, no push sender, no camera view, no
verify, no enrollment, no lock-screen or companion step.

## 5. User half

The root phases build nothing (`phase_builds` false: no build user, no target directory, no cargo
configuration check) and escalate once (`phase_escalates` true). The plan prints
`[PLAN] other phases: not run (--only-phase <phase>) - …`, the plan line of that phase (the full
run's own lines, moved into functions without change) and the state line. The escalation passes
`--system-phase --yes --only-phase <phase> --user … --local-seat … --distro … --pam-dir …` and the
directory options, plus `--presence` or `--lock-widget` when given; never `--artifact-dir`.

## 6. Full run

Unchanged: same phases in the same order, one root journal for the whole run, same arguments of
the escalation. The edits on its path are the extraction of three plan blocks into functions
(identical output) and an extra line in `fail_and_rollback` that only a phase-only run prints.

## 7. Companion retry (owner decision 2) and the review findings of the first PR

- The push sender and camera view (daemon) stay refused alone and are not added to
  `--only-phase companion`: its refusal tells the user to run the full setup.
- `daemon.toml` present but unreadable by the user: the companion-only run cannot check its
  `[preview]` section, and a full run does not make it readable, so the old message ("run setup
  without --only-phase first") sent the user round in a loop. The new message says the file is
  not readable, that `--only-phase companion` cannot check it, and to retry the whole setup
  (without `--only-phase`), whose system phase reads it as root. Absent keeps the old message.
- Tests for the "no cargo" and "camera view with unreadable `daemon.toml`" refusals (SET52).
- ADR wording of the first PR: the lock-screen step reads the flag as the session owner, with
  `-e`/`-L`; when `<sysconfdir>/soos` is not searchable by that user the flag reads as absent
  (widget on), which is what the GNOME extension, reading as the same user, sees too.

## 8. Wizard (`soos-setup-tui`)

- `command::RootPhase { Access, Presence, LockWidget }` with `only_phase()` (`access`,
  `presence`, `lock-widget`), `step()` (`Step::Access`, `Step::Presence`, `Step::LockScreen`) and
  `of_step`.
- `command::root_phase_retry_args(&Answers, RootPhase)`: `--yes --only-phase <phase>`, a validated
  `--user`, then `--presence on|off` (presence) or `--lock-widget on|off` (lock widget) when
  answered; `check_consistency` first; nothing else.
- `RetryScope::RootPhase(RootPhase)`: when the run exited 1 (`SetupOutcome::Failed`) and its own
  report's first failed step is that phase's step, with the flow waiting on it. Otherwise the
  scopes of the first PR.
- Retry in that scope runs `root_phase_retry_args`; the full command stays in `last_args`.
  - Exit 0: the step succeeds in the flow and the wizard queues the full command (`last_args`)
    as a continuation, with no confirmation (owner decision 1); `Wizard::take_continuation`
    hands it to the binary, which runs it right away. The full run is the safer continuation:
    the later phases include the push sender and camera view, which cannot run alone, and the
    system phase keeps its same-run build check; every finished phase is `already done`.
  - Exit 1 with the same phase failed: a new attempt of the same step. Any other exit (2 on a
    precondition, 4, 129–143) gives the full retry.
  - Caps unchanged: `MAX_ATTEMPTS` per step, `MAX_FAILED_RUNS` per session; no continuation is
    queued once the session cap is reached.
- UI: "Retry socket access only, then the rest of setup", "Retry presence auto-unlock only, then
  the rest of setup", "Retry the lock-screen widget only, then the rest of setup".

## 9. Auditor constraints

- C1 The allow-list is one `case` label; an unknown phase or a refused combination exits 2 before
  anything runs (read-only calls only).
- C2 The root phases escalate exactly once, run no package manager, no cargo, no `install.sh`, no
  `soos-enroll`, no `systemctl` other than read-only queries, and pass no `--artifact-dir`.
- C3 No privilege or integrity check is relaxed: the system phase never runs alone, R1–R4 only
  add refusals, `root_preflight` and the state-file checks are unchanged, and the root half
  re-checks R1–R4 as root.
- C4 The journal of a phase-only run holds only that phase's entries; a failure or a signal
  undoes only them.
- C5 Wizard: no `unwrap`/`expect`/`panic!` in `src/`; the root-phase retry emits only options
  `setup_args` emits, validated the same way; the continuation is the exact full command the user
  confirmed on the review screen (or the one a skip derived from it).

## 10. Tests

- SET48 access alone: after a full run that failed in access (`soos-admin add-user` refused, exit
  1), `--only-phase access` adds the group with one escalation and no other phase, records it in
  the state file; idempotent; the continuation full run then finishes.
- SET49 presence alone: after a full run failed in presence, the presence-only retry creates the
  flag and nothing else; a failure of the retry undoes only the presence changes of that run
  (flag and `/etc/soos` it created), never the group of the earlier run, and leaves the state file
  as it was; idempotent.
- SET50 lock widget alone: same shape for `--only-phase lock-widget --lock-widget off`.
- SET51 refusals: combinations (exit 2, read-only calls), preconditions R1–R4 in the user half
  (exit 2) and R4 in the root half (`--system-phase`, exit 2 as a root start of the internal
  option is refused the same way: the root half exits `STATE_REFUSE_CODE`), and the allow-list
  update of SET47.
- SET52 companion refusals: no cargo; camera view with an unreadable `daemon.toml` (new message,
  no loop).
- STW23 `root_phase_retry_args`.
- STW24 retry after exit 1 in a root phase, continuation after exit 0, new attempt, full retry on
  another exit, caps.
- STW25 result screen labels.
