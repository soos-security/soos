# Architect Spec — One Command, One Screen (`./setup.sh`)

- **Issue**: GitHub #901 (completes the goal of #707 and #362) — **Branch**: `feat/setup-single-screen`
- **Owner decisions of 2026-12-23**: one simple command after the clone; it is the only thing the user interacts
  with; it never leaves its screen for compiler output; it ends only when soos works; password, camera and phone
  questions are fine as long as they stay in that screen; the start on a blank PC must stay fast, light and secure.
- **Owner decision of 2026-12-23, after the first real run**: the setup never asks for a face, because soos is also a
  security companion for a PC without a camera. It ends by opening the soos app, where the face is added.
- **Matrix**: SSC1–SSC28

## 1. The screen on a blank PC

A Rust screen cannot run before Rust is installed. Options considered:

| Option | Verdict |
|---|---|
| Download a prebuilt `soos-setup` | refused: a new binary to publish, pin and trust; there is no release today; needs the network before the first screen |
| Small shell splash, then the Rust wizard | refused: two interfaces, a visible hand-over, still a build before the real screen |
| `whiptail`, `dialog` or Python curses | refused: not present on every supported distribution |
| **The whole screen in bash** | **chosen**: bash is present on every supported distribution and `scripts/setup.sh` already needs it. It opens at once, adds no dependency, no download and no trust decision |

## 2. Structure

- `setup.sh` (repository root, executable): the screen. It holds no installation logic.
- `scripts/setup.sh`: the engine, unchanged in its phases, privilege split, rollback and exit codes. Additions:
  1. `--progress` (internal): the workspace build reports `done/total` without a terminal
     (`CARGO_TERM_PROGRESS_WHEN=always` and `CARGO_TERM_PROGRESS_WIDTH=80`, passed to that build only). The cargo
     command is the one of today.
  2. a failed package install on the debian and fedora families refreshes the package index once and tries again;
     apt waits for its lock (`-oDPkg::Lock::Timeout=600`). Arch is not refreshed (a partial upgrade is unsupported):
     the screen offers a full update as an explicit choice. Ctrl-C there never starts the second try.
  3. with `--progress`, root is asked with `sudo -n` or `doas -n`: a lost ticket is an error, never a question hidden
     by the progress bar. The screen then asks for the password again.
  4. with `--progress`, the `pam` phase needs no face template: the app adds the face later, and does not activate the
     PAM profile itself. `scripts/setup.sh` alone keeps the rule (SPA6).
  5. a companion that waits for its Tailscale identity installs the packages that read it (`jq`).
- `scripts/wait_daemon_ready.sh --optional-camera <DIR>`: a daemon that lacks only its camera is ready, at once when DIR
  holds no `video*` node, else at the end of the wait with a warning. The installer and the engine pass `/dev`.

`./setup.sh` accepts `--help` and the five directory options of the engine. Any other option exits 2 and names
`scripts/setup.sh`, which stays the scriptable entry point.

## 3. Flow

| # | Step shown | What runs |
|---|---|---|
| — | Welcome | Enter starts, `q` quits; nothing has changed yet |
| — | Your password | `sudo -v` reads it on the terminal, inside the screen |
| 1–4 | Check this PC, Install the tools, Build soos, Install soos | engine `--yes --progress --no-enroll --no-remote` |
| 5 | Prepare the lock screen | the `pam` phase of the same run; when it is not `[DONE]`, engine `--only-phase pam`; a `[SKIP] pam` line is a problem to show, not a success |
| 6 | Connect your phone | optional, section 4 |
| — | Ready | shown as ready only when step 5 passed; "Open soos" starts the app, detached, through `sg soos` while the new group is not in the session yet |

The engine runs in the foreground with its output in the log, so Ctrl-C reaches it and its own rollback runs. A
painter process draws the progress from the log's `[DONE]`/`[INFO]` markers and cargo's counter, and never writes to it.

**Problems.** One plain sentence, the engine's reason, then: Try again, Skip (steps 5 and 6 only), Show details (the
last log lines, in the screen), Quit. Typed-ahead keys are discarded before every question.

## 4. Phone (optional)

"Later" is the default. "Set up" asks one question: only the user's Tailscale devices (default) or also from the
Internet (`--funnel on`). Then:
1. Tailscale missing or stopped: a full engine run installs and starts it (no companion option: it would be refused
   without an identity).
2. Not signed in: "Sign in" or "Skip", then `scripts/setup_exposure.sh prepare --action login --sign-in yes`, in the foreground, its link printed
   straight to the terminal.
3. Engine `--no-enroll --funnel on|off`: the node name and account come from Tailscale.
4. Pairing: `soos-remote phone` prints the QR code straight to the terminal; the screen waits for the new passkey.
   A PC that already has a passkey skips this.

An existing `remote.toml` skips the questions: the companion is only brought up to date.

## 5. Security constraints (audit)

- **C1** the password is read by `sudo`/`doas` only: no `sudo -S`, no askpass, no variable.
- **C2** the sign-in link and the pairing code never reach the log, a variable or a file.
- **C3** the log is `${XDG_STATE_HOME:-~/.local/state}/soos/setup.log`, created 0600 under umask 077, never through a
  symbolic link.
- **C4** the screen never runs as root and never edits `/etc`; every privileged change stays in the engine or the
  exposure helper. The only direct package command is Arch's full update, after an explicit choice.
- **C5** the `sudo` ticket is kept alive while the screen runs, and dropped (`sudo -k`) on every exit path but C10. Accepted
  exposure: a build script of a dependency could use the ticket. That code is also linked into the daemon that runs as
  root, and `Cargo.lock` pins it, so the ticket gives it nothing it could not already get.
- **C6** log text shown on the screen is reduced to printable ASCII and cut to the width.
- **C7** no `eval`; every wait is bounded; the terminal is restored on every exit path.
- **C8** "ready" is never shown when the daemon is not ready or the PAM profile is not active.
- **C10** a PAM stack that could not be restored ends the setup on "Do not log out or restart yet": no new try, no skip.
  The `sudo` ticket is then kept, because the repair needs it and the password may no longer be accepted. A Ctrl-C never
  stops the restore nor hides its result.
- **C9** the engine keeps its local-seat rule (GitHub #624): the screen needs a terminal on both ends and refuses SSH.

## 6. Out of scope

Removing `crates/setup-tui` (`soos-setup`), superseded by this screen: its own pull request. NixOS (`nix/module.nix`).
