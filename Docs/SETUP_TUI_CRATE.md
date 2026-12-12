# `soos-setup-tui` Crate — Setup Wizard Engine and `soos-setup`

## 1. Purpose

`soos-setup-tui` (`crates/setup-tui`) is the setup wizard of GitHub #707: one command that installs,
configures and enrolls soos end to end. This page describes the **first slice**: the engine and the
non-interactive mode of the binary `soos-setup`. The full-screen terminal front end is a later
slice (section 6).

The wizard **drives the existing `scripts/setup.sh`** (migration option (a) of the issue, ADR
2026-12-12 "Setup Wizard Crate Drives `scripts/setup.sh` (First Slice)"). `setup.sh` keeps every
phase, its rollback, its exit codes, its root/user privilege split (user half, `sudo` for
`--system-phase`) and every `setup_*_contract` test. The wizard adds a strict answers file, the
decision and step catalogues and the retry/skip/abort state machine; it never writes `/etc`, PAM,
systemd units or the network itself.

It is a business crate: `#![forbid(unsafe_code)]` in `src/lib.rs` and `src/main.rs`, workspace
lints, dependencies `serde`, `toml` and `thiserror` only (no Tokio, egui, `ort`, zbus or soos
crate), no shell, and no other crate depends on it (`tests/invariants/src/setup_tui_crate_contract.rs`,
matrix STW12). Architect spec: `AI/architect_spec_setup_wizard.md`.

## 2. `soos-setup`

```text
soos-setup --answers <FILE> [--print-command] [--setup-script <PATH>]
```

| Step | Behaviour |
|---|---|
| Root check | euid 0, or an unreadable `/proc/self/status`, is refused (exit 2): the UI never runs as root, `setup.sh` asks for `sudo` itself |
| NixOS | `ID=nixos` or `nixos` in `ID_LIKE` of os-release: points to `nix/module.nix` and `Docs/NIXOS.md`, exit 2, nothing changed |
| Arguments | unknown option, missing value or a repeated option: exit 2 (the option is not echoed); without `--answers` the interactive wizard is reported as not available yet (exit 2) |
| Answers | loaded and mapped by `setup_args`; any error is a fixed English text, exit 2, nothing run |
| Plan | prints the step list and `Command: <script> --yes ...` |
| `--print-command` | stops after the plan (exit 0), runs nothing |
| Run | the script (default `scripts/setup.sh`, must be a regular file) is spawned directly, without a shell, with the terminal inherited; the wizard prints the `SetupOutcome` summary and exits with the script's code (a signal gives 128 + signal) |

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
| `decisions::Decision` (14), `Recommended`, `questions(Mode)`, `check_consistency` | catalogue with `key`, `recommended` (the `setup.sh` defaults: every companion feature on except remote unlock and the camera view over Funnel; login and node name asked), `explanation`, `advanced_only`; Normal mode asks companion, login, node name, Funnel, remote unlock and enrollment, Advanced asks all; explicit contradictions refused (push without password alerts, offline alerts without push, camera view over Funnel without the camera view or Funnel, companion options with `companion = false`) |
| `command::setup_args` | answers → `setup.sh` arguments, `--yes` first, fixed order; `valid_user_name`, `valid_tailscale_login`, `valid_rp_id` mirror the `setup.sh` validators (a value can never start with `-`) |
| `command::SetupOutcome` | every documented `setup.sh` exit code (0, 1, 2, 3, 4, 5, 40, 70, 129, 130, 131, 143, signal) → fixed English `summary`, `retry_makes_sense` |
| `steps::Step` (11) | `setup.sh` phase order with `title`, `explanation`, `skippable` (packages, presence, lock screen, enrollment, companion, PAM status) |
| `flow::Flow`, `FlowState`, `Choice`, `MAX_ATTEMPTS` (3) | a failed step waits for retry (bounded), skip (optional steps only) or abort; unavailable choices are refused; skipped steps are recorded |
| `platform::platform_from_os_release`, `effective_uid_from_status`, `NIXOS_HINT` | NixOS detection and the effective uid |
| `WizardError` | fixed English errors that never echo user content |

## 5. Tests

`crates/setup-tui/tests/it/` (one test binary, STW1–STW11) and
`tests/invariants/src/setup_tui_crate_contract.rs` (STW12, including the drift guard: every option the
crate emits is a `case` label of `scripts/setup.sh`, never an internal `--system-phase` option). The
binary tests drive a stub script written by the test: no real `setup.sh`, `sudo` or `systemctl`.

## 6. Not in this slice (GitHub #707)

- The full-screen front end (`ratatui`): step list, progress, questions with the recommended
  default, retry/skip/abort on the `Flow`.
- Per-step execution of the `setup.sh` phases (one `setup.sh` run executes them all today).
- PAM service selection with a rollback (setup never activates PAM today).
- The companion passkey wait, the Tailscale Funnel version gate and `tailscale funnel status`.
- The final live verification (daemon, test PAM authentication on a non-critical service,
  companion reachable) and the summary of how to turn each part off.
- The NixOS user-level steps (enrollment, companion, passkey).
- Packaging of `soos-setup` and the one-line README install.
