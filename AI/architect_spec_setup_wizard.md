# Architect Spec — Setup Wizard Engine, First Slice (GitHub #707)

Branch `feat/setup-tui-wizard-slice`, walkthrough 361, matrix STW1–STW12, ADR 2026-12-12
"Setup Wizard Crate Drives `scripts/setup.sh` (First Slice)".

## 1. Scope

GitHub #707 is an epic: one interactive full-screen terminal wizard that installs, configures and
enrolls end to end. The owner decision file of 2026-12-10 has no section for #707, so the open
choices follow the issue's own recommendations and, where several options remain, the safest one
(fail closed, no new attack surface, smallest change).

This first slice delivers the **engine** and the **non-interactive mode** of the wizard:

1. A new crate `crates/setup-tui` (package `soos-setup-tui`, binary `soos-setup`), as the issue
   asks ("its own crate, must not grow `admin-cli`").
2. Migration plan, option (a) of the issue: **the wizard drives the existing `scripts/setup.sh`
   phases**. Every `setup_*_contract` and `readme_contract` keeps its coverage unchanged, and the
   root/user privilege split of `setup.sh` (user half, `sudo` for `--system-phase`) is reused as
   is. The wizard itself never runs as root.
3. A strict answers file (TOML, unknown keys refused) is the non-interactive input; it is mapped
   to exactly the `setup.sh` options it names, always with `--yes`.
4. The step catalogue, the decision catalogue (recommended default, explanation, Normal/Advanced
   mode of the owner decision of 2026-12-02) and the retry/skip/abort state machine that the
   full-screen front end of the next slice drives.

Deferred (later slices of #707): the full-screen `ratatui` front end; per-step execution of the
`setup.sh` phases (today one `setup.sh` run executes them all); PAM service selection with a
rollback (setup never activates PAM today); companion passkey wait and `tailscale funnel status`
check; the final live verification; the NixOS user-level steps; packaging of `soos-setup`; the
README one-line install.

## 2. Crate

| Item | Rule |
|---|---|
| Package / binary | `soos-setup-tui` / `soos-setup` (`src/main.rs`) |
| Dependencies | `serde`, `toml`, `thiserror` (workspace); no Tokio, egui, `ort`, zbus, no soos crate |
| Unsafe | `#![forbid(unsafe_code)]` in `lib.rs` and `main.rs`; business crate list (18 → 19) |
| Consumers | none: no crate depends on `soos-setup-tui` |
| I/O | `answers::load_answers` (one bounded read) and `main.rs` (os-release, `/proc/self/status`, one `Command` spawn without a shell) only |

## 3. Types

### 3.1 `error::WizardError` (fixed English texts, no user content echoed)

`AnswersTooLarge { max }`, `AnswersNotRegularFile`, `AnswersUnreadable`, `AnswersInvalid`,
`InvalidValue { field }`, `Conflict { dependent, requirement }`, `CompanionOff`,
`ChoiceUnavailable`, `NotAwaitingChoice`, `NotRunning`.

### 3.2 `answers`

- `MAX_ANSWERS_BYTES` = 16384.
- `Mode { Normal (default), Advanced }`, lowercase in TOML.
- `Answers`: every field optional, `deny_unknown_fields`: `mode`, `user`, `enroll`, `presence`,
  `lock_widget`, `companion`, `tailscale_login`, `rp_id`, `funnel`, `remote_unlock`,
  `password_alerts`, `push`, `offline_alerts`, `camera_view`, `camera_view_funnel`, `ring`.
- `parse_answers(&str)`: longer than the bound → `AnswersTooLarge`; not TOML, a wrong type or an
  unknown key → `AnswersInvalid`.
- `load_answers(&Path)`: `symlink_metadata` must be a regular file (a symbolic link, directory or
  FIFO → `AnswersNotRegularFile`, never opened); at most `MAX_ANSWERS_BYTES + 1` bytes read; not
  UTF-8 or unreadable → `AnswersUnreadable`.

### 3.3 `decisions`

`Decision` (14 variants: `Companion`, `TailscaleLogin`, `RpId`, `Funnel`, `RemoteUnlock`,
`Enroll`, `Presence`, `LockWidget`, `PasswordAlerts`, `Push`, `OfflineAlerts`, `CameraView`,
`CameraViewFunnel`, `Ring`) with `key()` (answers-file key), `recommended()`
(`Recommended::{On, Off, Ask}`), `explanation()` (one English sentence), `advanced_only()`.
Recommended values are those of `setup.sh` (owner decision: every companion feature on except
remote unlock and the camera view over Funnel; the text inputs are asked).
`questions(Mode)`: Normal = `Companion`, `TailscaleLogin`, `RpId`, `Funnel`, `RemoteUnlock`,
`Enroll`; Advanced = all 14 in catalogue order.
`check_consistency(&Answers)` refuses only explicit contradictions:
push on + password alerts off; offline alerts on + push off; camera view over Funnel on +
camera view off or Funnel off; `companion = false` with any companion key set (`CompanionOff`).

### 3.4 `command`

- `setup_args(&Answers) -> Result<Vec<String>, WizardError>`: `check_consistency` first; output
  always starts with `--yes`; then `--user`, `--no-enroll` (only for `enroll = false`),
  `--presence`, `--lock-widget`, then `--no-remote` (companion off, nothing else of the
  companion) or `--tailscale-login`, `--rp-id`, `--funnel`, `--remote-unlock`,
  `--password-alerts`, `--push`, `--offline-alerts`, `--camera-view`, `--camera-view-funnel`,
  `--ring`. **A key absent from the answers file emits no option**, so `setup.sh` keeps its own
  rules (a feature already turned off stays off; idempotent re-run).
- Validators mirror `setup.sh` and are stricter where it is free: `valid_user_name`
  (`^[a-z_][a-z0-9_-]*[$]?$`, 1–32, not `root`), `valid_tailscale_login`
  (`^[A-Za-z0-9._%+@-]+$`, 1–254, no leading `-`), `valid_rp_id` (lowercase, ≤ 253, ends with
  `.ts.net`, at least two labels before it, each `^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$`; no
  trailing dot, no upper case: the wizard does not normalise).
- `SetupOutcome::from_exit(Option<i32>)` maps every documented `setup.sh` exit code (0, 1, 2, 3,
  4, 5, 40, 70, 129, 130, 131, 143, a signal = `None`) to a fixed English `summary()`; any other
  code is `Unknown`. `retry_makes_sense()` is true for 1, 3, 5, 40, 70 and interrupts.

### 3.5 `steps` and `flow`

`Step` (11, in `setup.sh` order): `Packages`, `Toolchain`, `Build`, `System`, `Access`,
`Presence`, `LockScreen`, `DaemonCheck`, `Enrollment`, `Companion`, `PamStatus`; `title()`,
`explanation()`, `skippable()` (true only for `Packages`, `Presence`, `LockScreen`,
`Enrollment`, `Companion`, `PamStatus`).

`Flow` (`MAX_ATTEMPTS` = 3): `Running(step)` → `step_succeeded` (next step or `Finished`) or
`step_failed` → `AwaitingChoice { step, attempts }`. `choices()`: `Retry` while attempts <
`MAX_ATTEMPTS`, `Skip` only for a skippable step, `Abort` always. `choose` refuses a choice that
is not offered (`ChoiceUnavailable`) or outside `AwaitingChoice` (`NotAwaitingChoice`);
`Abort` → `Aborted(step)`, final. `step_*` outside `Running` → `NotRunning`. Skipped steps are
recorded for the final summary.

### 3.6 `platform`

`platform_from_os_release(&str) -> Platform::{NixOs, Other}` (`ID=nixos` or `nixos` in
`ID_LIKE`, quotes stripped); `effective_uid_from_status(&str) -> Option<u32>` (second field of the
`Uid:` line); `NIXOS_HINT` points to `nix/module.nix` and `Docs/NIXOS.md`.

### 3.7 Binary `soos-setup`

`soos-setup --answers <FILE> [--print-command] [--setup-script <PATH>]`, `-h`.
Order: parse arguments (error → exit 2); read `/proc/self/status`: euid 0 or unknown → refuse,
exit 2 (fail closed: the UI never runs as root); `/etc/os-release` (then `/usr/lib/os-release`)
says NixOS → print `NIXOS_HINT`, exit 2; no `--answers` → "the interactive wizard is not
available yet" message, exit 2; load answers and build the arguments (error → its fixed text,
exit 2); print the step list and the exact command; `--print-command` stops there (exit 0);
otherwise the script (default `scripts/setup.sh`, must be a regular file) is spawned directly
(no shell) with inherited stdio, and the wizard prints the `SetupOutcome` summary and exits with
the script's code (a signal → 128 + signal).

## 4. Security invariants and auditor constraints

- C1 No `unwrap`/`expect`/`panic!` in `src/` (tests only).
- C2 Every read bounded (`MAX_ANSWERS_BYTES + 1`, os-release and status 64 KiB).
- C3 The answers file is checked with `symlink_metadata` before it is opened (a symbolic link, a
  directory or a FIFO is never opened) and the opened file is checked again. Accepted residual: a
  path swapped between the check and the open is followed; only the invoking user, who runs the
  wizard on their own file, can do that, and the worst case is a self-inflicted hang on a FIFO
  (no new privilege: the wizard runs as that user).
- C4 No shell: `Command::new(script)` with an argument vector; every value is validated against a
  character set that cannot start an option (`-`) or contain a space or a quote.
- C5 No root: the wizard refuses euid 0 and an unknown euid.
- C6 No secret handled: the answers file holds no password, key or code (the schema has no such
  key; unknown keys are refused).
- C7 Fixed English errors; no answers-file content is echoed in an error.
- C8 No PAM, systemd, network or `/etc` write by the wizard itself; `setup.sh` keeps its own
  rollback and exit codes.
- C9 Drift guard: every option the crate emits is parsed by `scripts/setup.sh` (STW12).
