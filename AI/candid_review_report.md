# Candid Review Report

- **Date**: 2026-12-19
- **Target Branch**: `feat/proximity-tap-unlock`
- **Base (merge-base)**: `099a2df3`
- **Reviewed-Diff-Fingerprint**: `1e442a1414ae04320155a171fdafddf1e489baf9c86e58a02ed8b74cff791795`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AI/DECISIONS.md`,
  `AI/MOCK_STRATEGY.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/459_proximity_tap_unlock.md`,
  `Cargo.lock`, `Docs/DAEMON.md`, `Docs/PROXIMITY_CRATE.md`, `Docs/PROXIMITY_TAP_UNLOCK.md`,
  `Docs/README.md`, `crates/daemon/Cargo.toml`, `crates/daemon/src/config.rs`,
  `crates/daemon/src/main.rs`, `crates/daemon/src/proximity/bluez.rs`,
  `crates/daemon/src/proximity/mod.rs`, `crates/daemon/src/proximity/tap_unlock.rs`,
  `crates/daemon/tests/it/main.rs`, `crates/daemon/tests/it/proximity_tap_unlock_tests.rs`,
  `crates/proximity/src/gatt.rs`, `crates/proximity/src/lib.rs`, `crates/proximity/src/tap.rs`,
  `crates/proximity/tests/it/main.rs`, `crates/proximity/tests/it/tap_tests.rs`,
  `tests/invariants/src/hwkey_setup_contract.rs`, `tests/invariants/src/lib.rs`,
  `tests/invariants/src/presence_unlock_contract.rs`,
  `tests/invariants/src/proximity_tap_unlock_contract.rs`

## 1. Executive Summary

Second review of the branch (commits `7d307e10` + fix `a2f70d49` on `099a2df3`). The first review
(fingerprint `6ad6492a…`) returned CHANGES_REQUESTED with one MAJOR (the tap could unlock another
account's session) and four MINOR findings. The fix delta (`git diff 7d307e10 a2f70d49`) was
reviewed in full with the same security lens, on top of the first review of the whole diff.

All five findings are resolved:

1. MAJOR (cross-user unlock): a required `[proximity] tap_unlock_user` (a validated login name).
   Unset → `OwnerUnset` from the I/O-free context, before any BLE or logind call. A candidate
   session whose logind `Name` differs, or whose `User` UID is unknown → `NotOwner` before any BLE
   call (PTU25).
2. Account guard: `SystemAccountGuard` (the one presence unlock uses, which also refuses UID 0)
   runs after a grant, on the blocking pool, bounded by `ACCOUNT_CHECK_TIMEOUT_MS`; any refusal,
   panic or timeout → `AccountRefused` (PTU26).
3. TOCTOU: `TapSessions::session(id)` re-reads the session right before `UnlockSession` and
   requires the same id, locked, same `Name` and same UID, else `SessionChanged` (PTU27).
4. Owner lockout: challenges the PC dropped itself (reset or eviction) are remembered (≤ 16).
   An exact echo of one → `Withdrawn`, which is not suspicious and consumes the nonce. A forged or
   altered challenge is still `UnknownChallenge` and still counts (PTU24, PTU28).
5. Docs: a "Which session is unlocked" section; the ADR is amended (item 12).

No new CRITICAL or MAJOR defect found. Two MINOR robustness notes remain (section 4).

## 2. Test Changes (mechanical listing, with justification per change)

Removed lines in test files of the fix delta (`git diff 7d307e10 a2f70d49 -- '*tests*' tests/`):

- `crates/proximity/tests/it/tap_tests.rs` **PTU2**: `owner_set` field added to the literal
  contexts, plus one **new** assertion (`OwnerUnset` right after the feature switch). The
  `FeatureOff` and `open() → None` assertions are unchanged. Not weakened.
- `tap_tests.rs` **PTU12**: the evicted oldest challenge now expects `Err(TapRefusal::Withdrawn)`
  instead of `Err(UnknownChallenge)`. This is the intended contract change of finding 4: eviction
  is a withdrawal by the PC. It is still an exact-variant assertion that the answer is refused.
  The suspicious path is covered by the new PTU24 (forged → `UnknownChallenge` → lockout; altered
  withdrawn nonce → `UnknownChallenge`). Justified, not weakened.
- `crates/daemon/tests/it/proximity_tap_unlock_tests.rs` **PTU19**:
  `SeatLock::Locked(sid("1"))` → `SeatLock::Locked(make("1", "user", false, true))`. This follows
  the type change of `SeatLock::Locked` (it now carries the session state). Same selection
  expectation; a stranger-session case is added. Rig helpers (`Seat::locked`) are migrated to the
  new type; no assertion was removed. Not weakened.
- `tests/invariants/src/proximity_tap_unlock_contract.rs` **PTU23**: the row loop goes from
  `1..=23` to `1..=28` (stricter), and new doc/ADR needles were added (`tap_unlock_user`,
  "Which session is unlocked", account guard, `AccountGuard`, withdrawn). Stricter.
- Module doc comments (`PTU14–PTU20` → extended ranges) and import lists: no assertion content.
- New tests: PTU24 (pure), PTU25–PTU28 (daemon). Matrix rows PTU24–PTU28 exist.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none.

The two invariant migrations of the first commit (PAU call-site list, HWK40 exemption) are
unchanged; first-review judgement stands (required, exact-list / wiring-pinned).

Runs (shared target, sources touched first):
- `soos-proximity --test it -- tap ptu`: 14 passed.
- `soos-daemon --test it -- ptu tap`: 20 passed.
- `soos-invariants --lib -- ptu pau hwk40`: 33 passed.

## 3. Deep Reasoning Audit

### Logic & Architecture

- *Source of the owner comparison*: the configured name is compared with the session's
  `user_name`, which is logind's `Name` property, validated by `UserName::parse`. The UID comes
  from logind's `User` (`record.uid`) and must be present. Both are logind's view of the session,
  which an unprivileged user cannot forge. The account guard then runs on that `(name, uid)`
  pair: UID 0 refused, PAM stacks, tally and shadow. Scenario (B alone on the seat, A's phone,
  `tap_unlock_user = "a"`) → `NotOwner`, zero BLE calls (PTU25). PASS.
- *Who can set `tap_unlock_user`*: it lives in `/etc/soos/daemon.toml`. It is read through the
  same bounded loader as every other daemon setting, including `[auth] elevation` and
  `[hwkey] mode`. A non-root user can change it only if they can already write `/etc/soos`,
  i.e. already have root's trust; the fix adds no new exposure. An invalid name fails the config
  load (fail closed). PASS.
- *Race after the re-read*: the remaining window is one D-Bus round trip between
  `session(id)` and `UnlockSession(id)`. Logind session ids are not reused within a boot, so
  the id still names the owner's session; the worst case is unlocking a session the owner just
  unlocked (no-op) or relocked (the owner's own). No path to another account's session. PASS.
- *Withdrawn path as a bypass*: `Withdrawn` returns before the expiry, key and signature checks,
  but it is never `Ok`. It consumes the nonce (a second answer is `Replay`) and a rate-limit slot.
  It requires an exact echo of a challenge the PC sent; any alteration is `UnknownChallenge`
  (suspicious). It cannot grant, and it only avoids lockout counting for bytes the PC itself sent
  in clear. PASS.
- *Order*: `OwnerUnset` sits right after `FeatureOff` in `TapContext::refusal`, so it applies
  before any I/O. `NotOwner` applies after the logind listing and before BLE. Account guard and
  re-read apply after a grant and before the unlock. The nonce is consumed before the confirm
  step, so a refused confirm cannot be retried with the same answer. PASS.

### PAM Concurrency & Deadlines

- No PAM change. PASS.

### Panic Safety & Fail-Closed

- `spawn_blocking` join error (guard panic) and timeout both map to `AccountRefused`; a session
  that is missing, unlocked, or has another name or UID, and any logind failure, map to
  `SessionChanged`. No `unwrap`/`expect`/indexing added; `withdrawn.remove(0)` is length-guarded
  and `remove(at)` uses a found position. PASS.

### Test Integrity & Anti-Weakening

- See section 2. PTU25–PTU28 would fail against an implementation that skipped the owner check,
  the guard, the re-read, or counted withdrawn answers. PASS.

### Memory, Bounds & Secrets

- `withdrawn` ≤ 16 entries, the tap path cache holds 2 entries. Logs carry refusal names and the
  `owner_set` bool only; the owner name is not logged. PASS.
- **FINDING (MINOR 1)**: the cached characteristic paths are reused without re-checking their
  UUID.

### Supply Chain & Automation

- No dependency change in the delta. PASS.

### English-Only Policy

- Delta in English; the ADR amendment is inside the same ADR entry (no duplicate title). PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `crates/daemon/src/proximity/bluez.rs` `tap_characteristic` / `tap_paths`. A
   cached path is returned without confirming it still carries the expected UUID. After a GATT
   "service changed" (phone app update or restart), BlueZ can re-create handle-based paths
   (`serviceXXXX/charYYYY`) with different characteristics, and a call on the reused path may
   succeed. Two consequences: a challenge could be written to the wrong characteristic, and a
   read of the wrong one could return bytes that count as `Malformed` (suspicious), adding to the
   owner's lockout. This is not a bypass (the signature path is unchanged). Suggested fix:
   invalidate the cache on `InterfacesRemoved`/reconnect, or check the `UUID` property on a cache
   hit. Add a hardware check (open point (d)).
2. **[MINOR]** `crates/daemon/src/proximity/tap_unlock.rs` `confirm`. On timeout, the blocking
   account-guard job is not cancelled (the same pattern as presence unlock). It is bounded by the
   guard's own bounded reads, so it is acceptable; noted for completeness.

Open points carried over (non-blocking while off by default, as judged in the first review): the
activity notice must land before setup offers the feature; the rate limit is not shared with
`soos-remote`; there is no hardware validation yet.

## 5. Final Verdict

**VERDICT: APPROVED**
