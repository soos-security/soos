# Walkthrough 501 — Face Only for Known Login and Lock-Screen Services

- **Date**: 2026-12-26
- **Issue**: GitHub #927 (finding F-001 of the audit of 2026-12-24) — **Branch**: `fix/elevation-allow-list`
- **Matrix criteria**: EFS1 to EFS11

## 1. Context & Objectives

The default `[auth] elevation = "deny"` keeps same-user code from getting root while the owner is in view. It refused
only `sudo`, `su`, `runuser` and `polkit-1`. The face line sits in the shared auth stack, so `doas`, `please`, `chsh`,
`chfn` and any other tool that includes the stack still got a face `Allow`.

## 2. Architect Design

Spec: `AI/architect_spec_face_service_allow_list.md`. The owner chose, on 2026-12-26, an allow list and a dedicated key for
lock screens that are not on it. The service names were read in the upstream source of each program; the two exceptions
(`lxdm`, `cinnamon-screensaver`) are stated in the spec.

## 3. Plan Evaluation

Approved after three findings, written by the same session as the spec:

- the elevation list also decides which yes opens a session, so `doas` leaves the unlock history;
- the PAM matrix talks to a mock daemon without a policy, so the `doas` case went to the systemd harness;
- the refused name becomes text chosen by the peer, so it is printed escaped.

## 4. Tester Contract

Written first, against functions that kept the old rule. Six protocol tests and ten daemon tests failed, on their
assertions: `doas` answered `(Allow, FaceMatch)` instead of `(Unavailable, PolicyRefused)`. Two new tests passed before
the change, as they should: the known lock screens (EFS2) and `"allow"` (EFS3) must not move.

Existing tests changed: four fixtures build `AuthConfig` with `..AuthConfig::default()`, because the struct has a new
field. No assertion changed.

## 5. Auditor Constraints

| # | Constraint | Met by |
|---|---|---|
| 1 | The check can only refuse, and an unknown name is refused | dispatcher step 6f; EFS1, EFS10 |
| 2 | No attempt, no key relay, no camera wake before the refusal | EFS5, EFS6 |
| 3 | A peer cannot write a journal line through the service name | `Debug` format; EFS8 |
| 4 | A privilege tool cannot enter the list through the configuration, aliases included | `is_valid_extra_face_service`; EFS9 |
| 5 | The key is bounded and its error never repeats the value | EFS9 |
| 6 | No panic path, no allocation on the hot path, no dependency | `soos-protocol` functions over constants |
| 7 | The PAM module does not change | no file of `crates/pam` in the diff |

Clearance: CLEARED.

## 6. Implementation

- `soos-protocol`: `FACE_SERVICES`, `MAX_EXTRA_FACE_SERVICES`, `is_face_service`, `is_valid_extra_face_service`; `doas` and
  `please` join `ELEVATION_SERVICES`.
- `soos-daemon`: `[auth] extra_face_services`, `AuthConfig::accepts_face`, and one condition at step 6f. The crate has
  19,473 lines in `src/` (limit 20,000).
- `tests/docker/systemd_unit_acceptance_test.sh` part 7: the packaged `doas`, the real module, the real daemon.

## 7. Candid Review

Done by a separate agent without the context of this change: approved, no defect in the code, three inexact sentences in
`Docs/DAEMON.md` and `tests/physical/screensaver_test.md`, all corrected. Kept as it is: the extra key accepts `chsh` and
`chfn`, because the owner named the six tools it refuses. See `AI/candid_review_report.md`.

## 8. Verification Results

The results of the full gate are in the pull request.

## 9. Known Limitations / Follow-ups

- Part 7 runs in CI only: the development PC has no Docker. It passed in CI run 52021993485, 2026-12-26 (EFS11).
- No lock screen was tried on real hardware for this change; the names come from upstream sources.
- The daemon knows a program only by its PAM service name (spec section 8).
