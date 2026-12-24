# Walkthrough 477 — One command, one screen: `./setup.sh`

- **Date**: 2026-12-23
- **Issue**: GitHub #901 (completes the goal of #707 and #362) — **Branch**: `feat/setup-single-screen`
- **ADR**: 2026-12-23 "One Command, One Screen: `./setup.sh`"
- **Matrix criteria**: SSC1–SSC34 (new); SET, STW and RH rows still hold
- **Spec**: `AI/architect_spec_setup_single_screen.md`

## 1. Problem

The full-screen wizard `soos-setup` is a Rust program: on a new PC it had to be built before it could show anything, and
it left its screen for compiler lines before coming back for the next question. No single command took a fresh clone to
a working face unlock.

## 2. Change

- `setup.sh` (new, repository root): the whole screen, in bash. Welcome, password, progress, optional phone, and a
  last page that opens the soos app. No installation logic, and no face (section 6).
- `scripts/setup.sh`: internal `--progress` (cargo's counter through the environment of the workspace build, and
  `sudo -n`; no face template needed by the `pam` phase); `jq` installed for a companion that waits; one
  package index refresh and one retry on the debian and fedora families; apt waits for its lock.
- `scripts/wait_daemon_ready.sh --optional-camera`: a PC without a usable camera is ready.
- Documentation: `README.md` quick start, `Docs/PACKAGING_AND_PROVISIONING.md` section 3.0, a superseded note in
  `Docs/SETUP_TUI_CRATE.md`, a note on #707 in `AI/BACKLOG.md`.

## 3. How it stays in one screen

The engine runs in the foreground with its output in a private log, so Ctrl-C reaches it and its own rollback runs. A
background painter reads the log and draws the steps, the progress bar and the elapsed time. The painter is stopped
before each question, and keys typed ahead are dropped before it. Only three programs write to the terminal themselves,
inside the same screen: `sudo` for the password, the exposure helper for the Tailscale link, `soos-remote phone` for the
pairing code. None of the three reaches the log.

## 4. Tests

`tests/invariants/src/setup_screen_contract.rs` runs the real `setup.sh` and the real engine on the fake PC of the setup
contracts, through a pseudo-terminal: SSC2 to SSC12 press the keys a person presses and read the text a person sees.
They were written first and failed (15 of 16; SSC15 guards behaviour that already held).

The existing setup contracts are unchanged. Six of them fail on `main` too when the shell's umask is 002, because the
fixtures they write are then group-writable; they pass with umask 022.

## 5. What the candid review changed

The first independent review refused the change with five major findings, all fixed: the first enrollment waited for an
answer to a question written to the log; the distribution family was lost once the log was larger than a pipe; the phone
step could not read Tailscale without `jq`; it refused to pair when only Funnel was refused; a lost `sudo` ticket asked
for the password under the progress bar. The fake PC was too kind to show them. Its engine now
writes as much as a real build, its `sudo` refuses to work without a ticket, and SSC17 to SSC21 were added.

The second review found two defects in those fixes: a `sudo` ticket that existed before the start was not kept alive, and
`soos-enroll --yes` reached runs that are not `./setup.sh`, against the `[y/N]` rule of GitHub #624 (gone with section 6).

## 6. What the first real run changed

The owner ran it on their PC on 2026-12-23. The enrollment was refused as a presentation attack on the infrared camera, and
the setup had no way on. The owner then decided that the setup must not ask for a face at all: soos is also a security
companion for a PC without a camera, and the app is a better place to add a face. Two things had to follow. The app does
not activate the PAM profile, so the setup does it without a face. A PC without a camera was reported as not ready by
the readiness probe, so the installation would have stopped there.

A review before the merge also fixed four points: the progress bar went back after the build, Ctrl-Z left a silent
terminal, the Tailscale sign-in had no way out, and the full Arch update had no test.

The candid review of this change found one major defect: when a failed PAM edit could not be restored, the next run found
soos in the stack and the screen said "ready". It now stops with "Do not log out or restart yet" and keeps the
`sudo` ticket for the repair (SSC26). A second Ctrl-C could also stop the restore itself, or hide that it had failed; it
no longer can (SSC28).

Known limit: without a face, the PAM prompts still show "Looking for face..." and "Face not recognized." before the
password. The text belongs to `pam_soos.so` and is left to its own change.

The refused enrollment on that infrared camera is not explained here; it can happen in the app too.

## 7. The look

The first version was plain text on the terminal's background, which the owner found below the rest of the project. The
screen now has the look of the app: blue band, wordmark, pink star, pale page, buttons and a filled progress bar. Every
page was rendered as a picture on a fake PC, in five window sizes and in plain text, to correct what tests do not see: a
blurred logo, a sentence cut in a narrow window, `sudo`'s "Sorry, try again." stuck to the left edge. A page is now a list
of paragraphs, so that it can be drawn again when the window changes size.

The owner then tried it in a real terminal: the logo lacked definition, and the page did not follow the window. The logo
was a fixed picture of 48 x 8 pixels, a quarter too narrow. `scripts/setup_logo.awk` now draws it from the contours of
the app, at three sizes, to an eighth of a cell. The page had a fixed width of 64 columns at the top of the window, its
size was read once a second, and three pages were never drawn again. The layout now follows the window, and the signal of
a new size draws every page (SSC33). The pictures showed one more defect: the password field wrapped when the window was
made smaller between two tries. Known limit: in that case the second prompt keeps the old left margin until the next
change of size, because `sudo` holds the text of its prompt.

The owner then asked for a still sharper logo. Pictures are now taken with the real engine of GNOME Terminal (VTE 0.76),
which also draws characters cut by a slanted line. Choosing them cell by cell gave round corners here and steps there. The
contour is now moved to the points where those lines end, so neighbouring cells always meet: curves, star and diagonals
have no step. Limit: no character is as flat as the long lines of the S, so they undulate by a twelfth of a cell. Other
terminals keep the block characters.

The owner's run on Ubuntu 24.04 also showed that the lock screen step failed on every default Debian and Ubuntu PC since
GitHub #854. With the face rule in front, `pam-auth-update` writes `try_first_pass` on the password rule, and the check after the
edit took it for a damaged rule and restored the files. The stub of the tests did not write it. The check now accepts that
one word, on Debian only, and D8 of `tests/docker/pam_rollback_test.sh` runs the step with the real tool. The page also
says in plain words that the login is unchanged, instead of the message of the engine.

## 8. What automated tests do not cover

CI never runs the complete setup on a real PC: the real `sudo` prompt, a real camera, a real Tailscale account and a real
phone need a manual run.
