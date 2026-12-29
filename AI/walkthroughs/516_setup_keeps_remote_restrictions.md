# Walkthrough 516 — Running setup again keeps the restrictions of the phone companion

- **Date**: 2026-12-29
- **Issues**: #934, #935 (audit of 2026-12-24, findings F-033 and F-037) — **Branch**: `fix/setup-remote-config`
- **ADR**: 2026-12-29 "Running Setup Again Never Widens the Phone Companion Unasked"
- **Matrix criteria**: SRD13 to SRD17, SSC39, SSC40 (new)

## 1. Problem

- `./setup.sh` asked nothing about the phone as soon as a `remote.toml` existed. For a file without an
  `allow_funnel` line, the engine then turned Funnel on: the sign-in page was published on the Internet.
- Since GitHub #920 setup carries `device_bound_actions`, `allow_lock` and `allow_lock_funnel` over, but a
  spelling it cannot read, such as a list over several lines, was still dropped with a note in a log.
  Nothing made a new key of `soos-remote` join the list.

## 2. Design

- **Screen**: the questions are skipped only for a file that setup wrote, with its Funnel answer in it. The
  answer goes to both engine calls of the phone step.
- **No file yet**: the first call, before the sign-in, still carries no answer, because SSC12 pins that the
  first call with `--funnel off` comes after the sign-in. The engine closes the gap: with `--progress` it keeps
  Funnel off unless `--funnel` or the file says otherwise.
- **Engine, before Tailscale is there**: a companion option without an identity was refused, so the first
  call could not carry the answer. With `--progress`, the option of the screen, it now waits for the next run.
- **Engine, a file it keeps** (two accounts, for example): a `--funnel` that agrees with the file is
  accepted; another one is refused instead of being ignored.
- **Restrictions**: five keys (`KEPT_OR_STOP_KEYS`) stop the preflight when setup cannot carry them: over
  several lines, twice, with a TOML escape in the key or the value, or with the wrong type. `camera_max_view_s`
  is one of them, because the default, 120 s, may be longer than the limit of the owner.
- The written defaults (`allow_lock = true`) are carried like any other value.

## 3. Tests

Six tests were written first and failed. SRD17 came later, when the full run showed the conflict with SSC12. No existing test was edited. SRD14 already found every key of
`FileConfig` classified; it failed only on the new list, and it fails for the next key added.

## 4. Limits

- Issue #934 asks that the first engine call always carries the answer. With no `remote.toml` it does not (see
  section 2). Doing it needs an owner decision to change the line order that SSC12 checks.
- SRD12 pins four values that are dropped and named, not refused: `allow_lock = "true"`,
  `camera_max_view_s` out of range, and a `device_bound_actions` list with a repeated or an unknown action.
  `soos-remote` refuses to start with them, so no restriction in force is lost, but a list with a typing
  mistake is replaced by no policy. Stopping there too needs an owner decision to change SRD12.
- "Later" is the default answer. For a hand-written file it leaves the companion at its old version, and the
  last page then says that the phone is not connected.
- `scripts/setup.sh --yes`, run without the screen, still turns Funnel on for a user file that does not say.
- Only the test harness ran setup, with stubs: no real `remote.toml`, Tailscale or Funnel. ShellCheck,
  cargo-deny and the Docker PAM matrix are not installed on the development PC; CI runs them.
