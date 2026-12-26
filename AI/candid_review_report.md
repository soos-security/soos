# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `fix/elevation-allow-list`
- **Base (merge-base)**: `9b06446c`
- **Reviewed-Diff-Fingerprint**: `57bb63e741fc13514103fb0987c7a4f883378bf019cfd2d17c6e4c58d8dc5d13`
- **Audited Files**: `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_face_service_allow_list.md`, `AI/walkthroughs/501_face_service_allow_list.md`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/DAEMON.md`, `Docs/DISTRIBUTION_DEPLOYMENT.md`, `Docs/DIY_SECURITY_KEY.md`, `Docs/NIXOS.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/PAM_MODULE.md`, `README.md`, `crates/daemon/src/config.rs`, `crates/daemon/src/dispatcher.rs`, `crates/daemon/tests/it/auth_elevation_config_tests.rs`, `crates/daemon/tests/it/face_service_scope_tests.rs`, `crates/daemon/tests/it/hwkey_unlock_tests.rs`, `crates/daemon/tests/it/last_unlock_tests.rs`, `crates/daemon/tests/it/proximity_gate_tests.rs`, `crates/protocol/src/service.rs`, `tests/docker/Dockerfile.systemd`, `tests/docker/systemd_unit_acceptance_test.sh`, `tests/invariants/src/face_service_scope_contract.rs`, `tests/physical/screensaver_test.md`

## 1. Executive Summary

Under the default `[auth] elevation = "deny"`, dispatcher step 6f now accepts a face `Auth` only for an exact name of `FACE_SERVICES` or of `[auth] extra_face_services`. Every other name is refused before the key gates, the attempt reservation and the camera.

No CRITICAL or MAJOR defect was found, and no MINOR finding is open.

**Second pass**, at `4f4f2d36`. The first pass read the staged change on `00d3c555` (fingerprint `250fb646...`) and left three MINOR findings. The two frozen patches were compared line by line. The differences are: the three corrections, the walkthrough number (503 to 501) and its section 7, two line counts, the rustfmt layout of one assertion, and the new neighbour in `AI/DECISIONS.md`. No line of production code, no test logic and no line of the Docker harness differs.

**Merge**: `4f4f2d36` joins `b6c88d82` and `9b06446c` (GitHub #1031). Compared with an automatic merge, only `AI/DECISIONS.md` (both entries kept, no marker left), the spec, the walkthrough and this report differ. `AI/DECISIONS.md` equals the one of `main` plus one line. #1031 moves the preview frame preparation to `soos-vision` and does not touch the files of the policy. `crates/daemon/src` has 19,469 lines, as the walkthrough says.

**This review was made by reading only.** Nothing was compiled and no test, clippy, `cargo deny` or Docker harness was run: a full test run was in progress during both passes and its result is unknown to the reviewer. Part 7 of the systemd harness has never run anywhere; it was traced by hand.

## 2. Test Changes (mechanical listing)

- Removed or changed assertions: none. New `ignore`, `should_panic` or tolerance: none. New inline test modules: none.
- Existing fixtures changed: the `AuthConfig { elevation }` literals of four test files get `..AuthConfig::default()` for the new field; `hwkey_unlock_tests.rs` gets an `elevation` option whose default is the former value. No assertion moves.
- New: EFS1 to EFS9 in the daemon tests, unit and property tests in `service.rs`, EFS10 and EFS11 contracts.
- Existing daemon tests that send an `Auth` under the default policy use listed names (`swaylock`, `gdm-password`, `login`, `soos-admin`). The names `gdm` and `admin` in `pipeline_integration_tests.rs` belong to an event and to a status request, which step 6f does not see.

## 3. Deep Reasoning Audit

### Logic & Architecture
- `doas`, `please`, `chsh`, `chfn`, `other`, the module fallback `pam_soos`, an empty name and near misses: refused. `sudo`, `su`, `runuser`, `polkit-1` and aliases: on no list, refused. PASS.
- An alias or a privilege tool written in the extra key: `is_valid_extra_face_service` resolves aliases, the whole file is refused. PASS, with SUGGESTION 1 on the scope.
- Other consumers of the lists: `is_elevation_service` also decides the unlock history (`dispatcher.rs:1303`); the change is stated and tested (EFS7). `canonical_service` (disable flags) is unchanged. The lock and login lists of `soos-password-alerts` are all contained in `FACE_SERVICES`. PASS.
- `main.rs` passes `config.auth` to the dispatcher; both constructors default to `Deny`. PASS.
- Supported logins and lockers: the names of the project's documents are on the list. `cosmic-greeter`, `waylock`, the `hyprlock` fallback to `su` and the `kde` default were checked in upstream sources. PASS.

### PAM Concurrency & Deadlines
- `crates/pam` is untouched. The check is a bounded scan of short strings (23 names plus at most 16). PASS.

### Panic Safety & Fail-Closed
- No `unwrap`, indexing or arithmetic in the new production code. A bad key is a hard load error. An unknown name is a refusal, answered `Unavailable`/`PolicyRefused`. PASS.
- Security key: the refusal returns before 7a and 7b; its answer is not empty and `wants_key` gives `None` for it in the three modes. PASS.

### Test Integrity & Anti-Weakening
- EFS1 would fail against a longer deny list (arbitrary name), EFS2 against a removed entry, EFS4 against a prefix or case-insensitive match, EFS5 against a check placed after the reservation, EFS6 against a check placed after 7a, EFS8 against `%`. PASS.
- `prop_only_listed_names_are_face_services` compares the function with its own body: it can only fail if a rule is added. Harmless, because the unit tests carry the contract.

### Memory, Bounds & Secrets
- Names bounded to 64 bytes and 16 entries. The refused name is printed with `Debug` and the line stays under the rejection throttle. The config error never repeats the value. PASS.

### Supply Chain & Automation
- One Ubuntu package (`opendoas`, universe) in a test image; no crate, no workflow change. PASS.
- Part 7, traced line by line:
  - `set -e` is off inside `$(doas_attempt_journal)`, but each failure there ends in the readiness probe, whose explicit `fail` leaves the subshell with 1 and stops the script at `log=`. PASS.
  - `reset-failed` on an active unit clears the start-limit counter, so the two restarts cannot meet `StartLimitBurst=5`. PASS.
  - The noble package ships `/etc/pam.d/doas` and a 4755 `/usr/bin/doas`; the Debian patch replaces `system-auth` with `@include common-auth`. PASS.
  - Without a terminal, `doas` has no tty check before `pam_authenticate`; the password prompt then fails (`RPP_REQUIRE_TTY`) after `pam_soos.so` has answered. No hang, and `timeout 30` bounds it. PASS.
  - `/etc/doas.conf` is created 0600 owned by root, as the parser requires. PASS.
  - Control run: a root peer, session policy off (accepted with the mock camera only), an account with a usable password and no template: the flow reaches step 8d, which logs at `info`, the default level. PASS.

### English-Only Policy
- PASS.

## 4. Detailed Findings & Action Items

Corrected since the first pass, checked in the new diff:

- `Docs/DAEMON.md:515` — the authorization table describes the allow list and the extra key.
- `Docs/DAEMON.md:350` — the page says to create `/etc/pam.d/hyprlock` when the refused name is `su`.
- `tests/physical/screensaver_test.md:214` — the procedure describes the allow list.

Not blocking:

- **[SUGGESTION]** `crates/protocol/src/service.rs:92` — the extra key accepts `chsh`, `chfn`, `passwd` and `sshd`, although the ADR names `chsh` and `chfn` as part of the problem. This follows the six names of the owner decision; the documentation warns about it. Kept by the author for that reason.
- **[SUGGESTION]** `crates/gui/src/onboarding.rs:92` — "It is off for sudo, su and polkit" is still true but no longer complete. Left to the rework of that interface.
- **[SUGGESTION]** `AI/VERIFICATION_MATRIX.md` EFS1 to EFS10 — marked Verified while a full test run was still in progress. Confirm its result before the push. EFS11 is correctly Pending.

Not verified: the result of any test; part 7 in a real container; the service names `lxdm` and `cinnamon-screensaver` (the spec states this limit) and the other names not listed in section 3; any lock screen on real hardware; the walkthrough's account of the red phase.

## 5. Final Verdict

**VERDICT: APPROVED**
