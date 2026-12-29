# Walkthrough 520 — No exception left for a restriction or for the Funnel answer

- **Date**: 2026-12-29
- **Issues**: #934, #935 — **Branch**: `fix/setup-strict-restrictions`
- **ADR**: 2026-12-29 "No Exception Left for a Restriction or for the Funnel Answer"
- **Matrix criteria**: SSC12, SRD18 (extended)

## 1. Problem

Walkthrough 516 left one criterion of each issue open, because an existing test pinned the opposite:

- with no `remote.toml`, the first engine call of the phone step carried no Funnel answer (SSC12);
- five values of `allow_lock`, `camera_max_view_s` and `device_bound_actions` were dropped and named instead of
  stopping setup (SRD12).

## 2. Test changes agreed by the owner

On 2026-12-29 the owner agreed to change these two tests, only to make them stricter.

- **SSC12** took the first call with `--funnel off` for the one that publishes. It now requires exactly two
  engine calls for the phone, both with `--funnel off`, one before the sign-in and one between it and the
  pairing. Its other assertions are unchanged.
- **SRD12**: the five values moved from "dropped and named" to "stops": exit 2, `remote.toml` byte for byte
  unchanged, no backup, the key named, the value never printed. The five other cases of its list are unchanged.

Both failed before the fix. No other assertion changed; the comment of SRD18 that named the exception is corrected.

## 3. Design

- `setup.sh` passes the same `FUNNEL_ARGS` to both calls.
- `scripts/setup.sh` loses `carry_stops`: a key of `KEPT_OR_STOP_KEYS` that cannot be carried always stops the run.
- The engine rule that keeps Funnel off under `--progress` without an answer stays. This call no longer needs it,
  but it still covers a file that says nothing about Funnel, and SRD17 pins it.

## 4. Limits

- SRD15 checks with a dry run that the engine accepts the answer with no account, plans the install of Tailscale
  and writes no `remote.toml`. The install itself was not run with the option.
- Only the test harness ran setup, with stubs. ShellCheck, cargo-deny and the Docker PAM matrix are not installed
  on the development PC; CI runs them.
