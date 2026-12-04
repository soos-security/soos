# Walkthrough 291 — Per-User Presence Opt-In, Absence Arm That Fails Safe in Poor Light, Honest Second-Factor Statement and Lost Mode From the Phone

- **Date**: 2026-12-03
- **Issue**: GitHub #486 (remediation batch 9 of the security review of 2026-11-10; tracking
  issue #477). Findings closed here: #516 (DPRS-02), #518 (DPRSC-01); #570 (PPHY-02) advances (remote half) but stays open.
  No backlog id.
- **Branch**: `fix/presence-lost-mode-v2` (continues the unreviewed WIP commit of `fix/presence-defaults-lost-mode`, merged with `origin/main` `b893040`)
- **Matrix criteria**: DPRS02-1..DPRS02-7, DPRSC01-1, RMCLM-1..RMCLM-5 (component
  `presence-defaults-and-remote-lost-mode`); FSS13 and FSS14 moved from `⬜ Pending` to `✅ Verified`
- **ADR**: amendment of 2026-12-03 to "[2026-10-02] Presence Auto-Unlock Through logind" (risk
  (d) extended, accepted risks (a) and (c) narrowed)
- **Owner rulings of 2026-12-03** (not revisited): #516 is a per-user opt-in, default off for new
  enrollments **only**, existing enrollments never flipped, and the absence arm must fail safe in
  poor light; #518 takes the review's "clearer minimum", not the name-based heuristic; #570's
  remote half is finished (passkey assertion, audited, reversible only locally).

## 1. Decisions and rejected alternatives

| Question | Decision | Rejected alternative and why |
|---|---|---|
| Where is the per-user choice stored? | An empty marker `<uid>.presence-off` next to the template; absent = allowed | A flag inside the encrypted template (CBOR schema and format bump, a rekey and migration concern, and a legacy template would need a default anyway). A new default-on field "on" marker written for every existing user at upgrade (a migration that writes into the store; the owner forbade flipping existing enrollments, and "absent = allowed" needs no migration at all). |
| How do existing enrollments stay on? | No marker, no migration: `presence_enabled` is `true` when nothing exists at the path | Writing opt-in markers at daemon start. |
| Who applies the default for new enrollments? | The enrollment paths (`soos-enroll enroll`/`import`, GUI direct store) through `*_with_presence_default`; the plain `enroll`/`enroll_if_absent` stay neutral | Changing `enroll` itself: it would flip every library caller and rewrite the contract of ~40 existing daemon presence tests. |
| Absence signal | `ABSENCE_ARM_CAPTURES` (3) consecutive zero-face captures **of a usable scene**, per lock period, in memory | A single zero-face capture (a missed detection of a seated owner would arm it). Counting every zero-face capture (a covered lens or dusk would arm it: the exact bypass the owner ruled out). |
| What is "usable"? | Mean luma 40..=230 and a p10-p90 spread of at least 12 over an 8 x 8 grid of block means (`soos_vision::scene`) | A global luma threshold alone (the amplified noise of a covered lens passes it). A neural "is this a room" model (new dependency, no calibration data). |
| Does the arm apply to existing enrollments? | Yes: it is a property of the unlock, not of the opt-in. It is the one behavioural change for existing installs (locking while seated no longer unlocks until the room was seen empty) | Gating the arm on the new opt-in only (it would leave every legacy user on the weaker behaviour; flagged to the owner in the PR). |
| #518 | Statement in the ADR, `Docs/DAEMON.md` §6, the GUI text and the `presence on` message, plus a `setup.sh` warning | The name-based scan of `pam_u2f` / `pam_yubico` / `pam_oath` (same limits as the faillock scan, and it would disable presence on hosts that use U2F only for `sudo`). |
| How does `setup.sh` learn the authselect features? | It reads `<sysconfdir>/authselect/authselect.conf` | Running `authselect current --raw`: contract SET3 (`setup.sh must never run authselect`) forbids running the tool, and a file read works against fixture roots. |
| Remote clear of lost mode | None, by design | A passkey-asserted "disarm" route: a stolen session plus a stolen passkey would then remove the restriction; the owner ruled it reversible only locally. |
| Remote arming gates | Not gated by `allow_unlock`, the kill switch or the lock gates; tailnet and a logged-in Funnel session | Reusing the `Unlock` challenge purpose (an unlock assertion could then arm lost mode and a lost-mode assertion could unlock). A new `ChallengePurpose::LostMode` keeps the pools separate. |

## 2. Phases

- **Architect**: read the merged #674/#677 code (`lost_mode.rs`, `handle_lost_mode_request`,
  `PresenceSwitch`, the tracker, the worker tick, the consensus loop, the remote route table, the
  unlock and camera passkey routes) and fixed the shape above. Facts checked in the code: the
  daemon accepts `RequestKind::LostMode` from any peer whose `SO_PEERCRED` uid equals `uid_hint`,
  so `soos-remote` (running as the owner) needs no daemon change; `PresenceConfig` is built with
  all fields in existing tests, so no config key was added (the arm is wired by a builder).
- **Tester (red/green in one pass)**: the contract tests were written together with the code for
  this small, additive surface, then mutation-checked: removing the usability check of the
  consensus loop makes `test_dprs02h_darkness_never_arms_the_absence_signal` fail. Files:
  `crates/biometric-store/tests/presence_optin_tests.rs`, `crates/vision/src/scene.rs` unit tests,
  `crates/daemon/tests/presence_absence_arm_tests.rs`,
  `crates/enrollment-cli/tests/presence_optin_tests.rs`, `crates/remote/tests/lost_mode_server_tests.rs`,
  `crates/remote/tests/lost_mode_ipc_tests.rs`, `tests/invariants/src/presence_defaults_contract.rs`.
- **Auditor**: no `unwrap`/`expect` in production code (bounded arrays and `get`/`checked_*` in
  `scene.rs`), no new `unsafe`, no logging of frames, pixels, embeddings or credentials (the arm logs
  the session id and a value-free sentence; the remote logs a path class and the 8-hex credential
  fingerprint only), bounded memory (two 64-cell arrays; the armed set is pruned to the tracked lock
  periods every tick), every I/O bounded (`LOST_MODE_FLOW_DEADLINE_MS`), every error path fails
  closed (no `PAM_SUCCESS` path was touched: `pam_soos.so` is unchanged).
- **Developer**: see section 3.
- **Existing-test discipline**: no existing test was weakened or edited. Two existing tests keep
  their meaning because the new behaviour is opt-in at the worker (`with_absence_arm`) and neutral
  at the store (`enroll`). The one shared helper that grew is the remote test harness
  (`Options::lost_mode`, `Harness::lost_mode_options`, `Harness::post_lost_mode`), additive.

## 3. What changed

| File | Why |
|---|---|
| `crates/biometric-store/src/presence.rs`, `store.rs`, `lib.rs` | The marker API (`presence_enabled`, `set_presence_enabled`, `enroll_with_presence_default`, `enroll_if_absent_with_presence_default`), fail closed. |
| `crates/vision/src/scene.rs`, `lib.rs` | `frame_scene_usable`: the light check that makes darkness "not absence". |
| `crates/daemon/src/consensus.rs` | Counts the longest run of usable empty captures at background priority (`absence_streak`). |
| `crates/daemon/src/presence/worker.rs`, `mod.rs`, `main.rs`, `dispatcher.rs` | Opt-in check before the template read, the per-lock-period arm, `ScanOutcome::AwaitingAbsence`, `SkipReason::PresenceNotEnabled`, `with_absence_arm()` wired in `main`. |
| `crates/enrollment-cli/src/{args,audit,lib,main,service}.rs` | `soos-enroll presence on|off|status`, audited; new enrollments use the presence default. |
| `crates/gui/src/store_tasks.rs`, `onboarding.rs` | The GUI direct-store enrollment applies the default; the Presence text states the opt-in, the absence arm and the second-factor limitation. |
| `crates/remote/src/{lost_mode,routes,server,challenge,audit,lib,main}.rs`, `assets/{app.js,index.html}` | `POST /api/auth/lost-mode/options`, `POST /api/lost-mode`, the daemon client, the `LostMode` challenge purpose, the audit lines, and the phone page button. |
| `scripts/setup.sh` | Warns when `authselect.conf` lists `with-pam-u2f-2fa` and presence is requested on; tells the user a new enrollment starts with presence off. |
| `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `Docs/{DAEMON,REMOTE_COMPANION,BIOMETRIC_STORE_CRATE,ENROLLMENT_CLI,VISION_CRATE}.md` | The amendment (with the upgrade impact stated so nobody "fixes" it), the matrix rows, the documentation. |

## 4. What an existing install experiences

- **Presence stays on for every enrollment that exists today.** No marker is written, no migration
  runs, a re-enrollment keeps it, and nothing needs to be done after the upgrade.
- Only a user enrolled **after** the upgrade starts with presence off and runs
  `sudo soos-enroll presence on --username <name>` to get it.
- **One behavioural change for everyone with presence on**: locking the screen while still seated
  no longer unlocks it after the grace period. The camera must first see the room empty in usable
  light for three consecutive captures (leave the view once, in the light), or the password is
  typed. An infrared-only camera or a very dim room may never present a usable empty scene: presence
  then never unlocks there (fail closed; the password path is untouched).
- Lost mode can now be armed from the phone page; clearing stays `sudo soos-admin lost-mode clear`.

## 5. Verification and residual risks

Gate commands, differential results and the CI status are in the pull request body. Residual
risks: the scene thresholds are uncalibrated on hardware (`tests/physical`); an IR-only sensor may
never arm the signal; the presence scan keeps the camera on while a face is in view and no arm
exists; the native Android app has no lost-mode action yet; the opt-in dead-man rule of PPHY-02 is
not implemented; the daemon rate limit still counts these scans like any other presence scan.

## 6. Finish pass over the inherited draft

The first agent's session ended before any gate ran. The finishing pass found and fixed:

- `cargo clippy` (`clippy::arithmetic-side-effects`): two unchecked divisions in
  `crates/vision/src/scene.rs`, now `checked_div`.
- `cargo fmt --check`: three files were not formatted.
- Six `soos-invariants` contracts that pin exact lists rejected the legitimate additions:
  `remote_brand_contract` (`PAGE_IDS`, `BUTTON_LABELS`), `remote_motion_contract`
  (`ELEMENT_IDS`, `BUTTON_LABELS`), `remote_direct_biometric_contract` (S-2 and S-5: the lost-mode
  options handler also names the registered credentials, behind a session like unlock and camera;
  `LostModeOptions` is asserted never Funnel-public; the `getAssertion` call sites go from 3 to 4),
  and `vision_threshold_contract` (the module tree of `Docs/VISION_CRATE.md` lacked `scene.rs`).
  Every edit extends an exact list or count by the new item and adds assertions; none removes or
  loosens one. One needle of the draft's own new contract was aligned with the ADR wording
  ("darkness is never absence").
- The walkthrough number 279 was taken by `main`; renumbered to 291.

Reconciliation with the ADR of 2026-12-03 "Owner Rulings on the Batch 9 Review Residuals"
(#570 PPHY-02, walkthrough 277): its ruling (1) keeps the lost-mode latch **machine-wide** and lets
any peer allowed on the daemon socket arm it. The phone route here only sends the daemon the same
arm request as `soos-admin lost-mode arm`, behind a passkey assertion, so it neither changes the
latch semantics nor adds a clear path; its rulings (2) and (3) concern the shadow-lock check and
are untouched. Nothing there is duplicated or contradicted.
