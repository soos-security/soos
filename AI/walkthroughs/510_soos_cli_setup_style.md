# 510: The `soos-cli` menu in the style of `./setup.sh`

Branch `feat/soos-cli-setup-style`, matrix SCM1 to SCM12, spec `AI/architect_spec_soos_cli_setup_style.md`, ADR 2026-12-28.

## Why

The owner found that the menu had been left out of the new design, and that an action such as the daemon status left
the screen for a moment. The menu closed its full screen for every run, let the program write into the shell, waited for Enter
there and opened again.

## What changed

- The menu has the band, the opening, the page, the choice and the padlock of `./setup.sh`.
- The output of a program is read through a pipe and shown in the page. The full screen is opened once and left once.
- The five root entries ask for the password in the screen, through `sudo`, by owner decision. SCL11 banned the word
  `sudo` in the crate; it is now allowed in `elevate.rs` only.
- F-059 (signals at a result), F-060 (Ctrl-D at the prompt: the prompt is gone), F-061 (short window) and F-062 (split arrow
  key) of GitHub #965 are fixed. The other findings of that issue are not touched.

## Found on the way

- After the password, a read of the keyboard was still asked for and took the first line typed for the enrolment: "y"
  became "Nothing was saved". Only a film of the whole path showed it. Keys are now dropped only before a page that reads
  keys itself, never before a program that does, with a `debug_assert`.
- `Terminal::clear` of ratatui asks the terminal where the cursor is, and the key reader got the answer: without colours the
  menu ended with 129 after a run. `test_scm11_a_terminal_without_colours_works_the_same` failed before the fix.
- The first independent review found that SIGTERM at the password left `sudo` alive on the terminal, where it would take the next
  line typed in the shell as the password. The menu now ends after `sudo`, and after a program of root, never before.
  It also found: a `sudo` that cannot be started closed the menu without a word, Ctrl-Z stopped the menu with its screen
  open, keys typed during a run stayed on the page, and very long text was laid out in quadratic time. All are fixed.
- After a Ctrl-Z the menu stops itself only when the program is really stopped: without a shell the kernel stops nothing, and
  nobody would wake the menu up. The second review found that this first version locked the terminal when the setup
  wizard had it: there a Ctrl-Z now stops the menu as it did before.
- A terminal window closed during a run made ratatui panic when the menu dropped its old drawing surface. Every page was then
  tried with a terminal that goes away: exit 129, and no process is left.

## How it was checked

The tests of the crate, then films of the real program in a VTE terminal and replays on a pseudo-terminal, with the installed
`soos-admin`, and with stand-ins for `soos-enroll` and `sudo` (mounted over `/usr/bin/sudo` in a sandbox): wrong and
right password, three refusals, Ctrl-C at the password, enrolment with its question, a second root action without a new
password, the ticket dropped at the end, new window sizes on every page, SIGTERM at the password, a `sudo` that
cannot run, and Ctrl-Z then `fg` during a run and at the password, with and without a shell.

## Not covered

- The path with `sudo` has no automatic test: its two paths are fixed and no environment variable changes them.
- The real `sudo` and a real enrolment are for the owner (SCM12).
- `doas` is not used by the menu: the command is shown.
- "Setup wizard" still names `soos-setup`, which no package installs: the page shows the error and its hint.
