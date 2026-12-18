# Candid Review Report

- **Date**: 2026-12-18
- **Target Branch**: `feat/hwkey-gui-row`
- **Base (merge-base)**: `c3b00c45`
- **Reviewed-Diff-Fingerprint**: `acbbb3ac45577d4d1b64995fdae3ad8efacc701d5ed9c86c4ce88c739e3aee25`
- **Audited Files**: AI/DECISIONS.md AI/VERIFICATION_MATRIX.md AI/walkthroughs/441_hwkey_gui_row_and_setup_minors.md Docs/DAEMON.md Docs/GUI_APPLICATION.md Docs/HWKEY_CRATE.md Docs/PACKAGING_AND_PROVISIONING.md Docs/SETUP_TUI_CRATE.md crates/daemon/src/hwkey.rs crates/daemon/src/main.rs crates/daemon/src/presence/worker.rs crates/daemon/tests/it/hwkey_removal_tests.rs crates/daemon/tests/it/main.rs crates/daemon/tests/it/presence_key_mode_tests.rs crates/gui/src/app.rs crates/gui/src/app/capture.rs crates/gui/src/hwkey_status.rs crates/gui/src/lib.rs crates/gui/tests/it/hwkey_status_tests.rs crates/gui/tests/it/main.rs crates/hwkey/src/mode.rs crates/hwkey/tests/it/mode_tests.rs crates/presence-core/src/skip_reason.rs crates/setup-tui/src/decisions.rs crates/setup-tui/tests/it/key_unlock_tests.rs scripts/setup.sh tests/invariants/src/hwkey_setup_contract.rs tests/invariants/src/setup_contract.rs 

## 1. Executive Summary

This is a re-review of the full branch after fix d8b1b340, which answers the MAJOR of the
previous report (7f51ad7c): the setup warning claimed presence auto-unlock stops in the key
modes, which was false. The fix makes the claim true. `KeyMode::allows_presence_unlock` is an
exhaustive match (`off` and `fallback` allow; `key_only` and `key_and_face` refuse).
`main.rs` wires it into the presence worker with `with_key_mode`. The worker skips a tick
with a locked session before any template read, attempt or camera wake, and checks the mode
again right before the single `UnlockSession` call. The absence lock and walk-away lock are
unchanged. The warning, docs, ADR item (g), GUI labels and HWU9/HWG3 now describe the real
behaviour. Everything from the first pass of this branch (setup MINOR follow-ups, GUI rows,
`hwkey-status` group) still stands as reviewed in 7f51ad7c. One MINOR about the wording remains.

Verification (shared target, build lock held): `-p soos-daemon --test it -- presence hwk` 291
passed (HWK39 included); `-p soos-hwkey` 57 passed (HWK38); invariants `--lib -- hw
setup_contract presence` 163 passed (HWK40, HWU7–HWU10). Earlier pass of this branch:
`-p soos-gui --test it -- hwkey` 4, `-p soos-setup-tui` 71, `bash -n scripts/setup.sh` OK.

### Delta 194d0b9b..63d9a9d1 (CI SPL4 fix of HWK40)

The "no other `.unlock_session(` call" scan in HWK40 used to walk `crates/daemon/src` only. It
now iterates `daemon_family_rust_files()` (daemon, `soos-admission`, `soos-presence-core`, minus
the family's registered test-only files), with the same two exclusions
(`presence/worker.rs`, `presence/logind.rs`) and the same assertion. Coverage is a strict
superset of before. Dropping whole `//` lines only removes comments: a real call can never sit
on such a line, so no real call is hidden; a `/* */` block mention would only make the check
stricter. The unused `walk` helper is removed. Confirmed: `-p soos-invariants --lib -- hwk40
spl4` 2 passed (the coordinator also ran the whole lib, 1543 passed, plus clippy and fmt). No
other file changed. PASS, no new finding.

## 2. Test Changes (mechanical listing, with justification)

- No `-` line in the patch against origin/main removes or changes an assertion of an existing
  contract, and no `#[ignore]`, `should_panic` or tolerance is added.
- Inside the branch, delta 7f51ad7c..d8b1b340 rewords HWU9 (setup warning text) and HWG3 (GUI
  labels). Both are new tests of this branch, and the change follows the corrected behaviour;
  the old text pinned a false claim. Not a weakening: the new HWU9 asserts more (face alone
  refused, presence off, only the password until enrolment, password kept, `fallback` silent).
- The harness stub change from the first pass (`STUB_KEY_UNLOCK_RC` line moved,
  `STUB_DROP_BACKUPS` added) behaves as before.
- New tests: HWK38 (decision table), HWK39 (daemon with a mock camera: no wake, attempt or
  `UnlockSession` in the key modes; unlocks in off and fallback; the absence watch still
  locks), HWK40 (static: the unlock call is guarded, has a single call site, and the match has
  no wildcard).

## 3. Deep Reasoning Audit

### Logic & Architecture
- Other paths that can unlock a session, searched in production sources for
  `unlock_session(` / `UnlockSession`:
  - The daemon has one call, `presence/worker.rs` `scan()`, now guarded by the key-mode check
    placed after the proximity re-check. The intent/blink confirmation and the lost-mode and
    proximity gates are all inside that scan, so the guard covers them. Proximity (#683/#684)
    and lost mode only gate or lock; neither unlocks.
  - `crates/remote/src/server.rs`: the companion's opt-in remote unlock (user service,
    passkey-authenticated, off by default). It is a separate owner-enabled factor, not a face
    path, and it does not read `[hwkey]`; see MINOR-1 for the wording.
- Config reload: the daemon has no runtime reload (no SIGHUP handler). The mode is fixed at
  start, and setup restarts the daemon after a change.
- TOCTOU between the tick skip and the scan: the flag is an immutable field set at
  construction, and the scan re-checks it right before the unlock. No window. PASS.
- Unknown mode: `KeyMode::parse` fails and the daemon refuses to start; the match is
  exhaustive (HWK40 forbids a wildcard). Default `true` applies only when `with_key_mode` is
  not called, and the production construction in `main.rs` always calls it. PASS.
- Lock side: step 5b sits after the unlocked-session branch (absence watch), so locking is
  unaffected (HWK39). PASS.

### PAM Concurrency & Deadlines
- No PAM change. PASS.

### Panic Safety & Fail-Closed
- No new panic path. The refusal is published as `NotRecognized`, and the log line carries the
  mode name only. PASS.

### Test Integrity & Anti-Weakening
- See section 2. PASS.

### Memory, Bounds & Secrets
- Unchanged from the first pass (GUI reader bounded and enum-only, `fchown` never widens
  access, setup symlink, marker and backup handling). PASS.

### Supply Chain & Automation
- No dependency change. PASS.

### English-Only Policy
- PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `scripts/setup.sh` (key unlock warning), `Docs/DAEMON.md` section 8c: "until a
  key is enrolled ... only the password unlocks". When the owner has enabled the soos-remote
  companion's opt-in remote unlock (passkey), that path also unlocks, whatever the key mode.
  Say "only the password (and the companion remote unlock, if you enabled it)", or record the
  owner decision on whether a key mode should also gate remote unlock.

## 5. Final Verdict

**VERDICT: APPROVED**
