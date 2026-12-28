# 509: The app never asks for the password in a terminal

GitHub #1047, matrix DUI164.

## Why

On the PC of the owner four administrator actions of the app failed on 2026-12-28, and the password was asked for in the
terminal that the app was started from. The polkit agent of the session was running, but a system update had restarted
`polkitd` 0.1 s after the agent had registered, so polkit no longer knew it. `pkexec` then used its own text agent, which
failed with "No session for cookie".

## What changed

- `privileged::pkexec_command` is the only place that starts `pkexec`, with `--disable-internal-agent`.
- The start of the standard error of `pkexec` is read by a thread. When it says that there is no agent, the app says that
  the password window is not available and what to do. Any other 127 keeps its words, "The system did not allow it".
- The arguments after `pkexec` are the same: the tests that pin them are unchanged.

## Tests

`crates/gui/tests/it/password_window_tests.rs`, with a shell script in the place of `pkexec`: the option, the single
place, the three refusals, and a program that writes a lot or leaves a child behind.

## Not covered

An agent that polkit has forgotten is not started again by soos: it belongs to the desktop.
