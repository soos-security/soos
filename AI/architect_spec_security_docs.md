# Architect Spec — Security Documentation Corrections (review 2026-11-10, batch 6)

- **Issue**: GitHub #483 (batch 6 of tracking issue #477), no `AI/BACKLOG.md` id
- **Branch**: `chore/security-docs`
- **Base commit**: `3f7fbf5` (synced onto `0cd12be`, a dependency-only commit)
- **Kind**: documentation, procedures and one installer hint; no Rust production code changes.
  Per `.agents/skills/dev-workflow/SKILL.md` §1, phases 1–4 are condensed into this written plan;
  the contract tests are still written first and must fail before the documents change.

## 1. Findings and the element that resolves each one

| Finding | Severity | Resolution in this PR | Contract test |
|---|---|---|---|
| #636 XDOC-01 | MEDIUM | `Docs/REMOTE_COMPANION.md` §2a: ordered revocation procedure whose first step always works (`soos-remote passkeys remove N`), then `allow_unlock = false` / `allow_funnel = false` and a restart; states that removing the **phone** from the tailnet and editing `allowed_logins` do not affect Funnel; new §2l "Revocation and incident response" (lost or stolen phone, compromised passkey account, lost or stolen PC, what the kill switch does not stop); README security section links it | SDC1 |
| #541 G304-01 | LOW | `Docs/DISTRIBUTION_DEPLOYMENT.md` §2.1 items 3 and 6: "gate" means **every** `required`/`requisite` auth rule before the first credential module whatever its module; names `pam_u2f.so` (`with-pam-u2f-2fa`) as a rule to copy and `pam_deny.so` (`with-smartcard-required`) as making face login pointless on that stack; tells the administrator to check `authselect current` first; the "skips" paragraph no longer reads as a complete list | SDC2 |
| #542 G304-02 | LOW | Every fixed-feature `authselect select ... --force` command in README, `Docs/`, `tests/physical/`, the installer hint and the RPM spec comment either carries the features of `authselect current --raw` over or is replaced by the recorded profile (`/etc/soos/authselect.previous`); the `sssd` and bare `local --force` alternatives are removed; Debian `pam-auth-update --force` alternatives are removed and the interactive override is labelled as dropping hand-added lines | SDC3 |
| #618 SECR-04 | LOW (accepted residual) | Root `SECURITY.md` (GitHub private vulnerability reporting, what to include, coordinated disclosure, supported versions); README "Contributing and security" links it; ADR amends ADR 2026-10-17 item (5)/Q6. Enabling private vulnerability reporting is a repository setting reserved to the owner (owner question) | SDC4 |
| #639 XDOC-04 | LOW | `Docs/NETWORK_LOCK.md` §7, `Docs/PAM_MODULE.md` hardware note: the socket-activated helper exists from polkit 127 and only while `polkit-agent-helper.socket` is enabled; with the setuid helper (polkit < 127 on Debian 12, Ubuntu 24.04, Fedora 40, RHEL 9, or a masked socket) the face can answer polkit prompts and the network lock prompt; ADR (8) of 2026-10-13 and the hardware note (4) of the 2026-09-30 follow-ups carry an amendment note. No code change: the code behaviour is intended (LSB10); a service-scoped deny list belongs to batch 9 (#486, owner decision pending) | SDC5 |
| #543 G304-03 | INFO | `Docs/DISTRIBUTION_DEPLOYMENT.md` §5.5 and `Docs/REMOTE_COMPANION.md` §3: keep the idle (`timeout`) and suspend (`before-sleep 'swaylock -f'` with `swayidle -w`) locks; add the presence events, never replace them; never call the wrapper from `before-sleep`; the `unlock` hook matches the locker name exactly (`pkill -x -USR1 swaylock`), so it never signals the `swaylock-presence` wrapper itself (whose process name also contains `swaylock`; CH-LOCAL-05); the wrapper clears `LockedHint` on exit through a `trap` | SDC6 |
| #544 G304-04 | INFO | `tests/physical/screensaver_test.md` Test Case 6: precondition is an external monitor (logind applies `HandleLidSwitchDocked`, default `ignore`); no `HandleLidSwitch=ignore`; a single-screen run uses a drop-in that the procedure removes at the end | SDC7 |
| #545 G304-05, #578 PSTK-05, #580 PSTKB-02 | INFO | The "universal" example blocks of `AI/ARCHITECTURE.md` §5, `Docs/PAM_MODULE.md` §5, `Docs/PACKAGING_AND_PROVISIONING.md` §4 and `tests/physical/screensaver_test.md` §2 are replaced by the `Docs/DISTRIBUTION_DEPLOYMENT.md` §2 form (the distribution's password rule unchanged, success jump widened by one, event line before `pam_faillock.so authfail` / `pam_deny.so`) and point to the verbatim per-distribution stacks; "enforce"/"universal" claims dropped; the ARCHITECTURE Debian row no longer claims a stock `pam_faillock` | SDC8 |
| #594 RCAMB-03 | INFO | `Docs/REMOTE_COMPANION.md` §2f: "Double opt-in" sentence says both sides are off in the code defaults and that `scripts/setup.sh` turns both on unless `--camera-view off`; the owner-step list is labelled "Manual setup (without `scripts/setup.sh`)" and no longer says the installer never changes `daemon.toml` | SDC9 |
| #638 XDOC-03 | INFO | `AI/ARCHITECTURE.md` §2: remote assets and remote actors (Internet/Funnel caller, lost or stolen phone, synced-passkey cloud account, compromised tailnet account or `tailscaled` header handling, same-UID malware, coerced or sleeping owner), pointing to RC-1..RC-5 (§13) and `Docs/REMOTE_COMPANION.md` §8; "Phase 1" scope wording replaced; §13 "default deployment stays tailnet-only" reworded (off in code, on in the setup-generated `remote.toml`, publication needs the owner's `tailscale funnel` command); README security section no longer says the password is the root of trust: face, presence and the phone passkey are each sufficient alternatives, so the weakest enabled path sets the level | SDC10 |

## 2. Out of scope and deferred

- `soos-remote passkeys remove --all` (XDOC-01 "deeper" item, verifiers: optional hardening):
  a CLI change in `crates/remote`, which batches 1 (#478) and 4 (#481) are changing in parallel.
  Per-passkey removal already revokes unlock, camera and the Funnel sessions of that passkey
  (at most 4 passkeys). Deferred.
- XDOC-04 code options (a `network-lock status` warning on a setuid helper, a service-scoped
  face deny list): they depend on batch 9 (#486, owner decision on scoping face by PAM service),
  which is not being done. Deferred.
- G304-01 deeper option (`soos-admin gdm` printing a generated manual block): code in
  `crates/admin-cli`, beyond this documentation batch; batch 10 (#487) owns the `success=done`
  code path. Deferred.
- G304-03 deeper option (a wrapper that waits for the lock, `--ready-fd`): needs hardware
  validation (PAU21 pending). Deferred.
- The default values of `allow_unlock` and `camera_view_funnel` change in batch 3 (#480). The
  new text names them only where it already did, and phrases the setup behaviour so that it
  stays true after batch 3 (for example "unless you pass `--camera-view off`").

## 3. Constraints (security invariants touched)

- No production Rust code changes; `scripts/install.sh` changes one `info` string only.
- Zero test weakening: no existing test changes. The existing pins that constrain the edits are
  kept: `authselect select custom/soos with-faillock --force` must still appear in
  `Docs/DISTRIBUTION_DEPLOYMENT.md` and `Docs/PACKAGING_AND_PROVISIONING.md`
  (`lib.rs::test_fedora_authselect_activation_and_rollback_are_scripted`), so the carry-over is
  written next to it rather than replacing it; README `SECURITY_NEEDLES`, RDM10 wording
  (`opt-in` / `off by default` never near unlock or camera view in README), CWD3 wording,
  NLK11 needles, the §6 base-stack rules of `install_gdm_followups_contract`.
- Privacy: the repository is public; nothing about any owner host (paths, user names, enabled
  features, versions) is written. Findings are cited by public issue number and id only.
- English only.

## 4. Test plan (TDD red first)

New file `tests/invariants/src/security_docs_contract.rs`, module registered in
`tests/invariants/src/lib.rs`, tests `test_sdc1_*` … `test_sdc10_*` (one per row above) plus a
helper self-test `test_sdc_helpers`. Each test reads the documents and fails at the base commit
on the defect named in its finding.
