# `soos-setup-tui` Crate — Setup Wizard Engine and `soos-setup`

> **Superseded (GitHub #901).** The setup screen is now `./setup.sh` at the repository root (ADR 2026-12-23 "One Command,
> One Screen: `./setup.sh`"). `soos-setup` still builds and works until its removal in its own pull request.

## 1. Purpose

`soos-setup-tui` (`crates/setup-tui`) is the setup wizard of GitHub #707: one command that installs,
configures and enrolls soos end to end. The **first slice** delivered the engine and the
non-interactive mode of the binary `soos-setup`; the **second slice** adds the interactive
full-screen front end (section 2.1, ADR 2026-12-12 "Setup Wizard Full-Screen Front End With
ratatui"). What remains is listed in section 6.

The wizard **drives the existing `scripts/setup.sh`** (migration option (a) of the issue, ADR
2026-12-12 "Setup Wizard Crate Drives `scripts/setup.sh` (First Slice)"). `setup.sh` keeps every
phase, its rollback, its exit codes, its root/user privilege split (user half, `sudo` for
`--system-phase`) and every `setup_*_contract` test. The wizard adds a strict answers file, the
decision and step catalogues and the retry/skip/abort state machine; it never writes `/etc`, PAM,
systemd units or the network itself.

It is a business crate: `#![forbid(unsafe_code)]` in `src/lib.rs` and `src/main.rs`, workspace
lints, dependencies `serde`, `toml` and `thiserror`, plus `ratatui` (no default features, crossterm
0.29 backend only, crossterm used through `ratatui::crossterm`) and `signal-hook` for the full
screen (no Tokio, egui, `ort`, zbus or soos crate), no shell, and no other crate depends on it
(`tests/invariants/src/setup_tui_crate_contract.rs`, matrix STW12). Architect specs:
`AI/architect_spec_setup_wizard.md`, `AI/architect_spec_setup_tui_screen.md`.

## 2. `soos-setup`

```text
soos-setup [--setup-script <PATH>]                                     # interactive
soos-setup --answers <FILE> [--print-command] [--setup-script <PATH>]  # non-interactive
```

| Step | Behaviour |
|---|---|
| Script path | a `--setup-script` value without a `/` becomes `./<value>`: the file checked as a regular file is the file run, never a `PATH` lookup (both modes) |
| Root check | euid 0, or an unreadable `/proc/self/status`, is refused (exit 2): the UI never runs as root, `setup.sh` asks for `sudo` itself |
| NixOS | `ID=nixos` or `nixos` in `ID_LIKE` of os-release: points to `nix/module.nix` and `Docs/NIXOS.md`, exit 2, nothing changed |
| Arguments | unknown option, missing value or a repeated option: exit 2 (the option is not echoed); without `--answers` the interactive wizard starts (section 2.1) |
| Answers | loaded and mapped by `setup_args`; any error is a fixed English text, exit 2, nothing run |
| Plan | prints the step list and `Command: <script> --yes ...` |
| `--print-command` | stops after the plan (exit 0), runs nothing |
| Run | the script (default `scripts/setup.sh`, must be a regular file) is spawned directly, without a shell, with the terminal inherited; the wizard prints the `SetupOutcome` summary and exits with the script's code (a signal gives 128 + signal) |

### 2.1 Interactive wizard (second slice)

Without `--answers`, `soos-setup` opens a full-screen wizard. It needs a terminal on stdin and
stdout (otherwise exit 2, "the interactive wizard needs a terminal"); `--print-command` needs
`--answers` (exit 2). The setup script must be a regular file, as in the non-interactive mode.

| Screen | Content and keys |
|---|---|
| Welcome | Normal (the six essential questions, default) or Advanced (all fifteen); Up/Down, Enter, `q` quits |
| Question | the decision key, its explanation and, for a yes/no decision, **Keep the current setting** (default: no option emitted, so a re-run never turns a feature back on; first install: the recommended value), On, Off, the recommended value marked. Text decisions (`tailscale_login`, `rp_id`): printable ASCII up to the `setup.sh` bound, empty keeps the current value, an invalid value shows the fixed error and stays. Questions that no longer apply are skipped and their answers cleared (companion options when the companion is off, push when password alerts are off, offline alerts when push is off or not asked, camera view over Funnel when the camera view or Funnel is off). Esc goes back |
| Review | the exact command (`run_args`); Enter runs it, Esc goes back, `q` quits without changes |
| Running | the wizard leaves the full screen: setup's output, `sudo` prompt, enrollment guidance and passkey enrollment code appear in the terminal as today, with one `soos-setup: step N of 11, <title>: <status>` line per reported step; at the end the wizard waits for Enter |
| Result | the failed step (`[!]`), the fixed outcome summary, the attempt (at most 3 per step) and only the choices offered: `r` retry (after a failed face enrollment, exit 3: the enrollment alone, see section 2.2; otherwise the same command; never after `MAX_FAILED_RUNS` = 6 failed runs in the whole session, so two steps failing in turn cannot loop), `s` skip (optional steps only), `a` abort |
| Done | the final summary; Enter leaves |

A progress gauge shows the steps done or skipped out of 11, and the step list marks each step: `[ ]`
pending, `[x]` done, `[-]` skipped by setup, `[!]` failed, `[s]` skipped by the user.

**Progress.** One `setup.sh` run still executes every phase. The step list is filled from the
markers `setup.sh` prints (`progress::parse_marker`): `[DONE]`, `[FAIL]` or `[SKIP]` followed by
the phase label, the text before the first `:`. `packages`, `toolchain`, `build`, `system`,
`access`, `presence` and `absence lock` (presence), `lock widget` and `lock screen (GNOME)` (lock screen), `verify` (daemon
check), `enrollment`, and `companion`, `companion config`, `companion units`, `push sender`,
`camera view (daemon)` (companion). The rest of the line is never kept. Lines are bounded to
`MAX_LINE_BYTES` (4096). `progress::relay` copies every byte to the terminal at once (a prompt
without a newline included) and keeps reading after a terminal write error.

**Failure.** The failed step comes from the exit code (3 enrollment, 5 companion, 40 build, 4
system install, 70 the failed step or the daemon check), else from the first `[FAIL]` marker, else
the first step the run did not finish. A failure on a step the flow already passed restarts the
flow there. A skip turns the step off for the next run: packages → `--skip-packages`, presence
(with the absence lock answers) and lock screen → the answer dropped (current state kept), enrollment → `--no-enroll`, companion →
`--no-remote`. After exit 3 or 5 (every other step finished), for the PAM report, when the
command cannot change, or once `MAX_FAILED_RUNS` runs failed, the skip ends the wizard without a run and the summary lists the steps that
did not run.

**Signals.** SIGINT and SIGQUIT, SIGTERM and SIGHUP only set flags. A Ctrl-C during the run reaches
setup (same process group); setup rolls back while the wizard keeps reading its output to the end,
so the rollback never writes to a closed pipe. SIGTERM or SIGHUP leave the wizard after the run, or
at once outside a run; a flag already set when a run is about to start means the script is never
started. A guard restores the terminal (raw mode off, main screen, cursor) on every exit path, and a
panic hook restores it before the panic message is printed.

### 2.2 Retrying a phase alone (third slice; GitHub #707.8)

A failed step is retried without re-running the earlier phases where `setup.sh` can run that phase
alone: the face enrollment (`setup.sh --only-phase enrollment`) and the phone companion
(`setup.sh --only-phase companion`, GitHub #707.8), two tails of the run (every other phase
finished), and the root flag phases (`setup.sh --only-phase access|presence|lock-widget`, GitHub
#707.8 second PR), which are not tails: the phases after them never ran, so their successful
retry is followed by the full command, see `Docs/PACKAGING_AND_PROVISIONING.md` §3.0. `setup.sh`
also runs the lock-screen step alone (`--only-phase lockscreen`), but that step never fails a run,
so the wizard never offers it. `Wizard::retry_scope` says what a retry runs:

| Failure | `RetryScope` | Retry runs |
|---|---|---|
| exit 3 (enrollment failed, every other phase finished), the flow waits on Face enrollment | `Enrollment` | `command::enrollment_retry_args`: `--yes --only-phase enrollment` (plus `--user` when answered, never another option): the daemon check and the enrollment only |
| exit 5 (phone companion failed and rolled back, every other phase finished), the flow waits on Phone companion, the companion not answered off | `Companion` | `command::companion_retry_args`: `--yes --only-phase companion`, `--user` when answered, then exactly the companion options of `setup_args` (same order and validators, never an option of another phase): the companion alone, as the user, without escalation |
| exit 1 (a runtime failure rolled back) whose own first `[FAIL]` marker is Socket access, Presence auto-unlock or Lock screen (the root `lock widget` phase), the flow waiting on that step | `RootPhase(Access \| Presence \| LockWidget)` | `command::root_phase_retry_args`: `--yes --only-phase access\|presence\|lock-widget`, `--user` when answered, then `--presence` (presence) or `--lock-widget` (lock widget) when answered, never another option: that root phase alone, one escalation, its own rollback journal. On exit 0 the step is done and the wizard runs the full command (`last_args`) at once, with no second confirmation (owner decision of 2026-12-12): `Wizard::take_continuation` hands it to the binary once |
| any other failure (a core step, the daemon not ready after the enrollment, exit 70, a refused phase-only run, exit 2 or 4, exit 1 with the companion or another step marked failed, exit 1 without a marker) | `FullRun` | the full command again; `setup.sh` is idempotent, finished phases report "already done" |

The full command stays the base of every later full retry or skip. The result screen of the
`Enrollment` scope shows fixed camera tips (`ui::CAMERA_TIPS`: arm's length, light in front, face
uncovered, stay still, local seat) and the choice "Retry enrollment only (the other steps are
kept)"; the `Companion` scope shows "Retry the phone companion only (the other steps are kept)";
the `RootPhase` scopes show "Retry socket access only, then the rest of setup", "Retry presence
auto-unlock only, then the rest of setup" and "Retry the lock-screen widget only, then the rest of
setup". The full run chained after a root-phase retry is the safer continuation than a chain of
phase-only runs: the later phases include the push sender and the camera view daemon side, which
never run alone, and the system phase keeps its same-run build check. The caps do not change: 3
attempts per step (`Flow`), 6 failed runs in the session (`MAX_FAILED_RUNS`), phase-only runs and
the chained full run included; a skip after exit 3 or 5 still ends without a run. The binary runs
the queued full command right after the successful retry (one line says so), with the same signal
checks before the spawn, no shell, never root, and the terminal restored on every path. The other
phases cannot run alone (section 6).

**Terminal gone (hang-up).** The wizard reads its keys itself (`input::KeyReader`), never with
crossterm's event reader: crossterm 0.29 loops forever inside its `poll` when the terminal reads end
of file or fails, which left a hung-up wizard spinning at full CPU. `KeyReader` reads standard input
on a helper thread, one read per request (no read is pending while the setup script owns the
terminal, so the script gets every key), and reports end of file, a read error or 64 interrupted
reads in a row (`MAX_INTERRUPTED_READS`) once as `Poll::Closed`; `input::parse_keys` maps the
raw-mode bytes (arrows, Shift-Tab, Tab, Enter, Esc, Backspace, Ctrl-C/Ctrl-D, printable ASCII). A
closed input, a failed draw, end of file while waiting for Enter after a run, or SIGHUP (checked at
least every 200 ms, also while idle on a question) ends the wizard with `EXIT_HANGUP` (129, as
`setup.sh` on HUP), restoring the terminal as far as it can; the ratatui terminal is then not
dropped, because its `Drop` would panic writing to the dead standard error.

**Exit code.** 1 when the wizard ends before any run (nothing changed); 0 when every step finished
or was skipped; otherwise setup's last exit code (1 when there was none).

## 3. Answers file

TOML, at most 16384 bytes (`MAX_ANSWERS_BYTES`), a regular file only (a symbolic link, a directory or
a FIFO is refused before it is opened), unknown keys refused. **A key that is absent emits no
option**, so `setup.sh` keeps its own rule (current state kept, a feature turned off stays off).

| Key | Type | `setup.sh` option |
|---|---|---|
| `mode` | `"normal"` / `"advanced"` | none (question set of the interactive front end) |
| `user` | account name | `--user <NAME>` |
| `enroll` | bool | `false` → `--no-enroll` |
| `presence`, `lock_widget` | bool | `--presence`, `--lock-widget` `on`/`off` |
| `absence_lock` | bool | `--absence-lock on`/`off` (GitHub #811; `true` with `presence = false` is a conflict) |
| `eye_model` | bool | `--eye-model on`/`off` (GitHub #881): the opt-in eye-state model of the double blink, downloaded, verified against its pin and attested by `setup.sh`; `true` with `presence = false` is a conflict; the interactive wizard asks it in the Advanced mode only, after the sonar, only when `/etc/soos/daemon.toml` already sets `[presence] presence_intent = "double_blink"` (`platform::double_blink_configured`, `Wizard::with_double_blink`) and presence is not answered off; recommended on, with the size, the source and the fail-closed rule in the question |
| `key_unlock` | string | `--key-unlock <mode>` (GitHub #817 PR 5): one of `off`, `key_only`, `key_and_face`, `fallback` (`decisions::KEY_UNLOCK_MODES`, the mirror of `soos_hwkey::KeyMode::ALL` pinned by `soos-invariants` HWU6; anything else gives no command); `soos-admin key-unlock` checks it again and owns the plain-stick rule |
| `key_plain_stick` | bool | `--key-plain-stick on`/`off`; needs `key_unlock`; `true` only with `key_unlock = "key_and_face"` (`check_consistency` refuses it otherwise, HWU10); absent keeps the current value |
| `sonar` | bool | `--sonar on`/`off` (GitHub #819 PR 4): the experimental ultrasonic sonar of the absence lock; `true` with `absence_lock = false` is a conflict; asked in the Advanced mode only, after the security key questions and only when the absence lock is answered on; the question names the consent (some young people and most pets hear the tones) |
| `absence_lock_delay_s` | integer 1 to 999 | `--absence-lock-delay <s>`; needs `absence_lock = true`; the daemon's range is checked by `soos-admin absence-lock`, its default applies when absent |
| `companion` | bool | `false` → `--no-remote` (no other companion key allowed with it) |
| `tailscale_login` | login | `--tailscale-login <LOGIN>` |
| `rp_id` | `<pc>.<tailnet>.ts.net` | `--rp-id <HOST>` |
| `funnel`, `remote_unlock`, `password_alerts`, `push`, `offline_alerts`, `camera_view`, `camera_view_funnel`, `ring` | bool | the option of the same name, `on`/`off` |

Example:

```toml
mode = "normal"
companion = true
tailscale_login = "alice@example.com"
rp_id = "laptop.tail1234.ts.net"
remote_unlock = false
```

The answers file holds no secret: there is no key for a password, a key or a code.

## 4. Public API

| Item | Behaviour |
|---|---|
| `answers::Answers`, `Mode`, `parse_answers`, `load_answers`, `MAX_ANSWERS_BYTES` | strict bounded answers file (section 3) |
| `decisions::Decision` (19; `Sonar` added by GitHub #819 PR 4 after `KeyPlainStick`, recommended off, Advanced only; `EyeModel` added by GitHub #881 after `Sonar`, recommended on, Advanced only and only when the double blink is configured), `Recommended`, `questions(Mode)`, `check_consistency` | catalogue with `key`, `recommended` (the `setup.sh` defaults: every companion feature on except remote unlock and the camera view over Funnel; login and node name asked), `explanation`, `advanced_only`; Normal mode asks companion, login, node name, Funnel, remote unlock and enrollment, Advanced asks all, the absence lock (maximum security mode, recommended off, its costs in the question: the camera and its LED stay on while unlocked, CPU and battery, false locks in poor light) right after presence and only when presence is not off, then the security key unlock mode (a choice: keep the current setting, `off` recommended, `key_only`, `key_and_face`, `fallback`; `wizard::is_choice`, `choice_options`, `Wizard::choice_values`) and the plain stick (recommended off, asked only after `key_and_face`, its copy warning and "no stronger than the face alone" in the question); explicit contradictions refused (push without password alerts, offline alerts without push, camera view over Funnel without the camera view or Funnel, the absence lock with presence off, a delay without `absence_lock = true`, `key_plain_stick` without `key_unlock`, companion options with `companion = false`) |
| `command::setup_args` | answers → `setup.sh` arguments, `--yes` first, fixed order; `valid_user_name`, `valid_tailscale_login`, `valid_rp_id` mirror the `setup.sh` validators (a value can never start with `-`) |
| `command::SetupOutcome` | every documented `setup.sh` exit code (0, 1, 2, 3, 4, 5, 40, 70, 129, 130, 131, 143, signal) → fixed English `summary`, `retry_makes_sense` |
| `steps::Step` (11) | `setup.sh` phase order with `title`, `explanation`, `skippable` (packages, presence, lock screen, enrollment, companion, PAM status) |
| `flow::Flow`, `FlowState`, `Choice`, `MAX_ATTEMPTS` (3) | a failed step waits for retry (bounded), skip (optional steps only) or abort; unavailable choices are refused; skipped steps are recorded |
| `command::run_args` | `setup_args` plus `--skip-packages` right after `--yes` when the packages step was skipped |
| `command::enrollment_retry_args`, `ONLY_PHASE_ENROLLMENT` | the enrollment-only retry: `--yes --only-phase enrollment` plus a validated `--user` (section 2.2) |
| `command::companion_retry_args`, `ONLY_PHASE_COMPANION` | the companion-only retry: `--yes --only-phase companion`, a validated `--user`, then the companion options of `setup_args` (shared code); `companion = false` is `WizardError::CompanionOff` (section 2.2) |
| `command::RootPhase`, `root_phase_retry_args` | the root flag phases (`only_phase`, `step`, `of_step`) and their retry: `--yes --only-phase <phase>`, a validated `--user`, then that phase's own option when answered (the presence phase also carries `--absence-lock`, `--absence-lock-delay`, `--key-unlock` and `--key-plain-stick`; section 2.2) |
| `progress::parse_marker`, `RunReport`, `StepStatus`, `Verdict`, `LineSplitter`, `relay`, `failure_step`, `MAX_LINE_BYTES` | the progress of one run (section 2.1) |
| `wizard::Wizard`, `Key`, `Action`, `Screen`, `RetryScope`, `applies`, `is_text`, `EXIT_NOTHING_CHANGED`, `MAX_FAILED_RUNS` | the key-driven state machine of the full screen; `Action::Run` asks the binary for one run, `run_finished` records it, `take_continuation` hands over the full command queued after a successful root-phase retry |
| `ui::render`, `step_mark`, `CAMERA_TIPS` | draws the wizard into a ratatui frame; the fixed camera tips of a failed enrollment |
| `input::KeyReader`, `Poll`, `parse_keys`, `EXIT_HANGUP`, `MAX_INTERRUPTED_READS`, `READ_CHUNK` | the wizard's key input: one read per request on a helper thread, a closed or failing terminal reported once (section 2.1) |
| `platform::platform_from_os_release`, `effective_uid_from_status`, `NIXOS_HINT` | NixOS detection and the effective uid |
| `WizardError` | fixed English errors that never echo user content |

## 5. Tests

`crates/setup-tui/tests/it/` (one test binary, STW1–STW11, STW13–STW26 and ABL11; the full screen is
checked on ratatui's `TestBackend`, never on a real terminal) and
`tests/invariants/src/setup_tui_crate_contract.rs` (STW12, including the drift guard: every option the
crate emits is a `case` label of `scripts/setup.sh`, never an internal `--system-phase` option). The
binary tests drive a stub script written by the test: no real `setup.sh`, `sudo` or `systemctl`.

## 6. Not in this slice (GitHub #707)

- Per-step execution of the other `setup.sh` phases. The enrollment, the phone companion, the
  lock-screen step and the root flag phases run alone (`--only-phase
  enrollment|companion|lockscreen|access|presence|lock-widget`); packages, toolchain, build,
  system, the push sender and the camera view daemon side do not, for the reasons of ADR
  2026-12-12 "Setup Phase Model: Explicit Phase Inputs and an Enumerated `--only-phase`
  Allow-List" and ADR 2026-12-12 "Setup Root Flag Phases Retried Alone With a Phase-Scoped
  Journal". The camera preview inside the full screen is also not done.
- PAM service selection with a rollback (setup never activates PAM today).
- The companion passkey wait, the Tailscale Funnel version gate and `tailscale funnel status`.
- The final live verification (daemon, test PAM authentication on a non-critical service,
  companion reachable) and the summary of how to turn each part off.
- The NixOS user-level steps (enrollment, companion, passkey).
- Packaging of `soos-setup`, the one-line README install, and making `scripts/setup.sh` or the
  README start the wizard.
