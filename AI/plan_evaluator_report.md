# Plan Evaluation — One Command, One Screen (`./setup.sh`)

- **Issue**: GitHub #901 — **Branch**: `feat/setup-single-screen`
- **Plan**: `AI/architect_spec_setup_single_screen.md`
- **Evaluated by**: the session that wrote the plan, against the code. The independent check is the candid review.

## 1. Findings

| # | Severity | Finding | Resolution |
|---|---|---|---|
| F1 | MAJOR | A Rust screen cannot open before Rust is installed | The whole screen is bash; section 1 of the spec lists the refused options |
| F2 | MAJOR | `scripts/setup.sh` exits 0 on `[SKIP] pam`, so its exit code does not prove that the lock screen is prepared | The screen checks the `[DONE] pam` marker (SSC9, SSC21) |
| F2b | MAJOR | Owner decision after the first real run: no face in the setup. The app does not activate the PAM profile, and a PC without a camera was never "healthy" | The `pam` phase runs without a template for this screen; `wait_daemon_ready.sh --optional-camera` accepts a PC without a camera (SSC9, SSC10) |
| F3 | MAJOR | The engine takes the desk session only with a terminal on its standard input (GitHub #624) | The engine keeps the terminal on standard input; only its output goes to the log |
| F4 | MAJOR | The Tailscale link and the pairing code must never be in a log | They go straight to the terminal (SSC12) |
| F5 | MINOR | A stale package index is the most common first failure on a new PC | One refresh and one retry on debian and fedora, never on Arch (SSC14, SSC15) |
| F6 | MINOR | A `sudo` ticket kept alive during a build is reachable by build scripts | Accepted and recorded in the ADR, item (6); dropped on every exit |

## 2. Alignment

No change to PAM code, IPC, the daemon, the edit made by the PAM activation script (only its signal handling) or the privilege split of the engine. The daemon still
owns the camera; the enrollment moves to the app. No new dependency.

No CRITICAL or MAJOR finding remains open.

VALIDATION_VERDICT: APPROVED
