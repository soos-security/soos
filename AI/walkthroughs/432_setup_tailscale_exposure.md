# Walkthrough 432 — Setup Exposes the Phone Companion Through Tailscale

- **Date**: 2026-12-18
- **Issue**: GitHub #362 PR B and #707 (owner decisions of 2026-10-23: OD-T1, OD-Q1, OD-Q2, OD-Q3; migrations
  M4–M7, M15–M17) — **Branch**: `feat/setup-tailscale-exposure`
- **ADR**: 2026-12-18 "Setup Exposes the Phone Companion Through Tailscale" (amends ADR 2026-10-13 "One-Command
  Setup" item (8) and ADR 2026-10-15 "Setup User Phase" item (4))
- **Spec**: `AI/architect_spec_one_command_setup.md` §7, §17–§20
- **Docs**: new `Docs/REMOTE_COMPANION.md` section 2q "Funnel does not answer" (the spec's §2m letter was
  already taken twice)
- **Matrix criteria**: STX1–STX24 (new); SET20, SDP-S2, SDP-S3 and the user-phase harness migrated (M3, M6, M7,
  M16, M18)

## 1. Context

Until now setup printed the `tailscale serve` or `tailscale funnel` command for the owner to run and needed the
Tailscale login and node name as options. The owner decided that setup may install, start and sign in to Tailscale,
publish the companion with serve or Funnel (one escalation), and verify the result. Spike 6.b (2026-12-18) showed the
node reaches its own Funnel ingress, so the verification runs automatically.

## 2. Design

- **`scripts/setup_exposure.sh`** is the only file that changes Tailscale. Modes: `detect` (read-only, as the
  user), `fetch-key` (user), `prepare` and `expose` (root), `probe` (user, re-entered with `runuser` and a cleared
  environment when called from root), `hint` (prints only). Every external call has a fixed form and a named bound.
- **`setup.sh`** detects the node, fills a missing identity from it (Y/n when interactive), decides the exposure
  (`decide_exposure`, `decide_recovery`), prints it in the plan, asks y/N before the first Funnel exposure, fetches
  the repository key as the user, and passes only the decisions to the root half. The root half runs
  `phase_expose` last, after `setup.json`. The user half then judges the live state (`exposure_outcome`), computes
  the exit code (`final_exit_code`, new `EXIT_FUNNEL=8`) and shows the enrollment code (`show_enroll_code`).
- **`--no-tailscale`** keeps the former behaviour; `--no-tailscale-recover` refuses the one reconnection.

## 3. Tests (red, then green)

- `tests/invariants/src/setup_exposure_contract.rs`: static forms (STX-S1–S4) and a stub harness for the helper
  (scripted `tailscale` state files, `curl`, `dig`, `gpg`, `runuser`, package managers; real `jq`).
- `tests/invariants/src/setup_user_phase_contract.rs`: full setup runs with a running stub node (dry run,
  detected identity, configured identity wins, `--no-tailscale`), and function-level tests of the decision table,
  the y/N question, the outcome and exit precedence, and the enrollment code guards.
- All 24 STX tests failed against `main` with the helper absent, and pass with the implementation.

## 4. Deviations recorded in the ADR

Exit code 8 (6 is the PAM phase), no `tailscale` package group, apt keyring under `<sysconfdir>/apt/keyrings`, the
sign-in link printed by Tailscale and never captured, a missing identity skips the companion for this run (re-run
after sign-in), migration M18 (approved by the owner on 2026-12-18), spike items 6.c, 6.d, 6.e and the second 6.f source
pending with fallbacks.

## 5. Candid review fixes

- Fedora: dnf is pointed at the verified key copy (`--setopt=tailscale-stable.gpgkey=file://…`), so it never
  imports what the repository's `gpgkey` URL serves; the root half refuses a key file over 64 KiB.
- Probe windows and waits are bounded by elapsed monotonic time; the sign-in stops polling when `up` fails.
- An N to the Funnel question is saved as `allow_funnel = false`; an empty login skips every Tailscale step.
- `soos-setup` maps exit 8 to `FunnelUnverified` (STX26); key fingerprint confirmed by three sources (6.f DONE).
