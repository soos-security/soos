# Plan Evaluation Report
- **Date**: 2026-12-04
- **Issue**: GitHub #486 batch 9 findings #516 (DPRS-02), #518 (DPRSC-01), #570 (PPHY-02, remote half), part of #477
- **Branch**: `fix/presence-lost-mode-v2` (continues the unreviewed draft commit `ad0af2f`, merged with `origin/main` `b893040`)
- **Plan under evaluation**: the design recorded in walkthrough 291 section 1 and the amendment of 2026-12-03 to ADR "Presence Auto-Unlock Through logind"

## 1. Coverage Matrix

| Owner ruling | Plan element | Status |
|---|---|---|
| #516: per-user opt-in, default off for NEW enrollments only, existing enrollments never flipped | Marker `<uid>.presence-off`; absent marker = allowed; only `*_with_presence_default` enrollment paths write it; no migration | Covered; upgrade impact stated in the ADR, `Docs/DAEMON.md`, `Docs/ENROLLMENT_CLI.md` and the walkthrough |
| #516: the absence arm must fail safe in poor light | `frame_scene_usable` (mean luma 40..=230, block spread >= 12) gates every zero-face capture; darkness ends the streak | Covered; mutation-checked test `test_dprs02h_darkness_never_arms_the_absence_signal` |
| #518: documentation and warning minimum, not the name-based scan | ADR risk (d), `Docs/DAEMON.md`, GUI text, `setup.sh` reads `authselect.conf` for `with-pam-u2f-2fa` | Covered; contract `test_pdc_setup_warns_about_a_second_factor_without_scanning_pam` forbids `pam_u2f`/`pam_yubico`/`pam_oath` names in `setup.sh` |
| #570: arming from the phone needs a passkey assertion, audited, not clearable by a stolen session | `ChallengePurpose::LostMode`, two routes, audit lines, no clearing route | Covered; `test_pdc_remote_has_no_route_that_clears_lost_mode` |

## 2. Facts Verified Against Code

| Fact | Location | Match |
|---|---|---|
| Daemon accepts `RequestKind::LostMode` from any peer with `uid_hint` equal to the peer UID, so the companion needs no daemon change | `crates/daemon/src/dispatcher.rs` `handle_lost_mode_request` | Match |
| ADR 2026-12-03 "Owner Rulings on the Batch 9 Review Residuals" keeps the latch machine-wide and lets any socket peer arm it | `AI/DECISIONS.md` | Consistent: the phone route only sends the same arm request; no clear path added |
| `PresenceConfig` is built with every field in existing tests, so no config key is added; the arm is a builder (`with_absence_arm`) | `crates/daemon/src/presence/worker.rs` | Match |
| `enroll` / `enroll_if_absent` stay neutral, so existing store tests keep their contract | `crates/biometric-store/src/store.rs` | Match |

## 3. Pillar Analysis

- Architecture and threat model: PASS. Remote arming only adds a restriction; presence default is opt-in for new users; no PAM path changes.
- PAM deadline and concurrency: PASS. `pam_soos.so` is untouched; the scene check runs only on the Background (presence) priority inside the inference job.
- Panic safety and fail-closed: PASS. No `unwrap`/`expect` in production code; an unreadable marker reads as off; an unmeasurable frame is not usable.
- Dependencies: PASS. No new dependency; `soos-vision` stays free of Tokio.
- Data confidentiality: PASS. No pixel, embedding or credential is logged; the remote logs a path class and an 8-hex credential fingerprint.
- Test integrity: PASS with a note. Six exact-list contracts were extended by the new item (never loosened), listed in walkthrough 291 section 6.

## 4. Findings

None CRITICAL or MAJOR.

- **[MINOR, accepted]** The absence arm applies to existing enrollments (it is a property of the unlock, not of the opt-in): one behavioural change for users who rely on presence today, documented in the ADR and the PR.

VALIDATION_VERDICT: APPROVED
