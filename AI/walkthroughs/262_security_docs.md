# Walkthrough 262 — Security Documentation Corrections (Review 2026-11-10, Batch 6)

- **Date**: 2026-11-20
- **Issue**: GitHub #483 (batch 6 of tracking issue #477), no backlog id — **Branch**: `chore/security-docs`
- **Findings**: #636 XDOC-01, #541 G304-01, #542 G304-02, #618 SECR-04, #639 XDOC-04,
  #543 G304-03, #544 G304-04, #545 G304-05, #578 PSTK-05, #580 PSTKB-02, #594 RCAMB-03,
  #638 XDOC-03
- **Matrix criteria**: SDC1–SDC11 (SDC12 owner setting, SDC13 owner hardware check)
- **ADR**: "[2026-11-20] Security Documentation Corrections" (amends ADR 2026-10-13 "Opt-In
  polkit Wi-Fi Lock" item (8), ADR 2026-09-30 "Session Policy Hardening Follow-ups" note (4)
  and ADR 2026-10-17 "README Restructure" item (5)/Q6)

## 1. Context & Objectives

The 2026-11-10 review found documents that tell the owner a protection exists when it does not
(revoking remote unlock by removing the phone from the tailnet, polkit always asking for the
password, the camera view needing a root edit, a local-only threat model) and copy-paste commands
or examples that silently weaken the host (fixed-feature `authselect select ... --force`, forced
`pam-auth-update`, generic stacks without failure accounting, a GDM recipe that skips a U2F
second factor, a presence recipe without idle or suspend locks, a lid-switch change never
reverted). This batch corrects the documents; no production code changes, except one installer
hint string and one RPM comment.

## 2. Phases (condensed for a documentation change, `dev-workflow` §1)

- **Architect** (`AI/architect_spec_security_docs.md`): one resolution and one contract test per
  finding, the deferred items with their reason, and the existing pins the edits must respect
  (the activation literal of `test_fedora_authselect_activation_and_rollback_are_scripted`, the
  README security needles and RDM10 wording, CWD3, NLK11, the §6 base-stack rules).
- **Plan evaluation** (`AI/plan_evaluator_report.md`): facts checked against the code (Funnel
  class never reads `allowed_logins`; empty list refuses to start; installer records
  `authselect current --raw`; `pkill` pattern also matches the `swaylock-presence` wrapper;
  private vulnerability reporting disabled). Verdict APPROVED, with the observation that needle
  tests cannot prove wording is not misleading: the candid review must read the sections.
- **Tester** (red): `tests/invariants/src/security_docs_contract.rs`, SDC1–SDC11. At the base
  commit ten tests failed, each on its finding's defect; the helper self-test passed.
- **Auditor constraints**: (A1) nothing about any owner host (paths, logins, enabled features,
  versions) in the public repository; (A2) the incident text must not promise more than the
  code gives (the kill switch does not stop `soos-remote`, tracked by #637 in batch 4); (A3)
  every command given is non-destructive and correct as written (no forced regeneration, no
  fixed profile, no logind setting left behind); (A4) `scripts/install.sh` changes one quoted
  `info` string only; (A5) no existing test modified; (A6) English only.
- **Developer** (green): the document edits below; the full `soos-invariants` suite passes.

## 3. Changes

- **Revocation and incident response** (`Docs/REMOTE_COMPANION.md` §2a, new §2l, README
  security section): passkey removal first (it stops unlock and camera view on every path and
  ends that passkey's Funnel sessions), then `allow_unlock = false` / `allow_funnel = false` and
  a restart, or stopping the user unit. Removing the phone from the tailnet and editing
  `allowed_logins` are stated as not affecting Funnel. §2l has a lever table (what each action
  stops and does not stop) and procedures for a lost or stolen phone (from away: the PC's
  `funnel` attribute or node in the Tailscale admin console), a compromised passkey account and a
  lost or stolen PC (public keys only on the PC, push key, templates readable without full-disk
  encryption).
- **Threat model** (`AI/ARCHITECTURE.md` §2 and §13): remote assets and actors, same-UID
  malware, the non-consenting owner, RC-1..RC-5; §13 no longer says the default deployment stays
  tailnet-only. README: every enabled path is sufficient alone; the weakest one sets the level.
- **`SECURITY.md`**: private vulnerability reporting, no public issue with details, supported
  versions, coordinated disclosure; linked from the README.
- **polkit** (`Docs/NETWORK_LOCK.md` §7, `Docs/PAM_MODULE.md`): the socket-activated helper
  (polkit 127+, socket active) keeps the password; the setuid helper (older polkit, masked
  socket) lets the face answer, the network lock prompt included.
- **PAM commands**: README, `Docs/DISTRIBUTION_DEPLOYMENT.md` §3.2/§4.3/§4.4/§7,
  `Docs/PACKAGING_AND_PROVISIONING.md`, `tests/physical/screensaver_test.md` §6, the installer
  hint and the RPM comment carry the `authselect current --raw` features over or restore
  `/etc/soos/authselect.previous`; the fixed `sssd`/`local` selections and forced
  `pam-auth-update` runs are gone.
- **GDM manual recipe** (§2.1 items 3 and 6): every `required`/`requisite` rule is copied,
  `pam_u2f.so` and `pam_deny.so` named, `authselect current` checked first.
- **Generic PAM examples**: the four summaries follow `Docs/DISTRIBUTION_DEPLOYMENT.md` §2 (the
  password rule unchanged, failure accounting kept) and point to the verbatim stacks.
- **wlroots presence** (§5.5, companion §3): idle lock through `loginctl lock-session`, suspend
  lock `swaylock -f` with `swayidle -w`, `pkill -x -USR1 swaylock`, wrapper `EXIT` trap.
- **Camera view** (§2f): setup turns both sides on unless `--camera-view off`; manual setup
  labelled.
- **Lid switch** (Test Case 6): rely on `HandleLidSwitchDocked`; never change `HandleLidSwitch`.

## 4. Deferred, with reasons

- `soos-remote passkeys remove --all`: a CLI change in `crates/remote`, which batches 1 (#478)
  and 4 (#481) are changing; per-passkey removal already revokes everything a passkey reaches.
- XDOC-04 code options (a `network-lock status` setuid warning, a service-scoped face deny
  list): depend on batch 9 (#486, owner decision), not being done.
- A generated manual GDM block from `soos-admin gdm`: code; batch 10 (#487) owns the
  `success=done` path.
- A presence wrapper that waits for the lock (`--ready-fd`): needs the pending hardware
  validation PAU21.

## 5. Owner actions

- Enable GitHub private vulnerability reporting in the repository settings (SDC12); until then
  `SECURITY.md` tells reporters to ask for a private contact without details.
- Confirm the maintainer-side disclosure rule written in `SECURITY.md` (fixes first, details
  after the merge).
- Run SDC13 together with PAU21 on a wlroots host.

## 6. Verification

```bash
CARGO_TARGET_DIR=... cargo test --locked -p soos-invariants -- --test-threads=4
cargo fmt --all -- --check
cargo clippy --locked -p soos-invariants --all-targets -- -D warnings
```
