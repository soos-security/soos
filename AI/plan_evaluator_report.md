# Plan Evaluation Report
- **Date**: 2026-11-20
- **Issue**: GitHub #483 — security review 2026-11-10, batch 6 (revocation procedure, incident guide, threat model, `SECURITY.md`, corrected PAM examples and deployment recipes); no `AI/BACKLOG.md` id
- **Branch**: `chore/security-docs`
- **Base commit**: `3f7fbf5` (synced onto `0cd12be`, a dependency-only commit)
- **Spec**: `AI/architect_spec_security_docs.md`

## 1. Coverage Matrix

| Acceptance line (finding, verifier fix) | Spec element | Status |
|---|---|---|
| #636 ordered revocation, first step always works, tailnet/`allowed_logins` do not affect Funnel, incident section | §1 row XDOC-01, SDC1 | Covered; `remove --all` deferred (§2) |
| #541 name `pam_u2f.so` / `pam_deny.so`, every required/requisite rule, no `with-mfa` | §1 row G304-01, SDC2 | Covered |
| #542 carry features over, recorded profile for rescue, no `sssd` / bare `local --force`, installer hint | §1 row G304-02, SDC3 | Covered |
| #618 `SECURITY.md` with a private channel, README link | §1 row SECR-04, SDC4 | Covered; repository setting is an owner question |
| #639 polkit 127, socket condition, setuid case, ADR notes | §1 row XDOC-04, SDC5 | Covered (docs); code options deferred to batch 9 |
| #543 keep `timeout` / `before-sleep 'swaylock -f'`, never the wrapper in `before-sleep` | §1 row G304-03, SDC6 | Covered |
| #544 drop `HandleLidSwitch=ignore`, restore step | §1 row G304-04, SDC7 | Covered |
| #545 / #578 / #580 replace the generic blocks | §1 row PSTK, SDC8 | Covered |
| #594 qualify "off by default on both sides", label manual setup | §1 row RCAMB-03, SDC9 | Covered |
| #638 remote actors and assets in §2, §13 wording, README root of trust | §1 row XDOC-03, SDC10 | Covered |

## 2. Facts Verified Against Code

| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| Funnel class never reads `allowed_logins` | `crates/remote/src/identity.rs` `classify_request` | `allowed` used only on the tailnet branch | Yes |
| Empty `allowed_logins` refuses to start | `crates/remote/src/config.rs` `NoAllowedLogins` | exit 78, `RestartPreventExitStatus=78` | Yes |
| Passkey removal ends the Funnel sessions it opened | `Docs/REMOTE_COMPANION.md` §2b | at the next request or keep-alive | Yes |
| Kill switch `/etc/soos/disabled` does not stop the companion | finding #637 (batch 4) | true at base | Yes: the incident text must say so, not promise it |
| Installer records `authselect current --raw` | `scripts/install.sh` | `/etc/soos/authselect.previous`, not written when already `custom/soos*` | Yes |
| Installer hint proposes a fixed feature set | `scripts/install.sh` `info "Activate with: ..."` | `custom/soos with-faillock --force` | Yes, to fix |
| Existing pin of the activation literal | `tests/invariants/src/lib.rs` `test_fedora_authselect_activation_and_rollback_are_scripted` | literal required in DISTRIBUTION and PACKAGING | Constraint recorded (spec §3) |
| `pkill PATTERN` matches the process name as a regular expression | procps `pkill(1)` | `swaylock` also matches the wrapper `swaylock-presence` (a script runs under its own name) | Yes: `-x` needed |
| Presence and the remote status need `LockedHint`; plain `swaylock -f` never sets it | `Docs/DISTRIBUTION_DEPLOYMENT.md` §5.5 | as stated | Yes |
| Private vulnerability reporting on the repository | GitHub repository setting | disabled | Owner action needed |

## 3. Pillar Analysis

### Pillar 1 — Architecture & threat model
- Failure scenario considered: the new incident text tells the owner that `/etc/soos/disabled`
  stops everything; with the companion still running, a stolen phone still unlocks. The spec
  requires the incident section to say the kill switch does not stop the companion and to stop
  the user unit instead. PASS.
- Failure scenario considered: "remove the device from the tailnet" kept as a from-away step
  without saying which device. The text must say the **phone** does nothing for Funnel and the
  **PC** node (or its `funnel` attribute) does. PASS.
- Observation: from away the owner has no soos-side lever; the only from-away actions are in the
  Tailscale admin console and in the passkey provider account. Stated, not hidden.

### Pillar 2 — PAM deadline & concurrency
- Not touched: no PAM code. The PAM examples only change in documents. PASS.

### Pillar 3 — Panic safety & fail-closed
- Failure scenario considered: a carry-over one-liner run when the current profile is already
  `custom/soos` duplicates the profile id. The plan tells the reader to read
  `authselect current --raw` (or `/etc/soos/authselect.previous`) and append the listed features
  by hand instead of an unchecked substitution. PASS.
- Failure scenario considered: the wrapper killed by a signal leaves `LockedHint` true. A `trap`
  on `EXIT` plus `-x` on the `unlock` hook covers the signal sent by the hook; `SIGKILL` remains
  uncatchable (recorded). PASS with residual.

### Pillar 4 — Dependencies
- None added. PASS.

### Pillar 5 — Data confidentiality
- Failure scenario considered: the incident guide or walkthrough names a host path, login or
  enabled feature of an owner machine. Forbidden by the spec; reviewers check the diff. PASS.

### Pillar 6 — Test integrity
- No existing test is modified. Every new test reads current documents and must fail at the
  base commit on its defect (checked in the red run). The SDC3 window rule keeps the existing
  activation literal legal only next to a carry-over instruction, so it cannot pass with the
  old README line. PASS.
- Observation: documentation contracts are needle based; misleading wording can still satisfy
  them. The candid review must read the new sections, not only the test output.

## 4. Verdict

VALIDATION_VERDICT: APPROVED
