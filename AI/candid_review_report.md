# Candid Review Report

- **Date**: 2026-12-24
- **Target Branch**: `fix/proximity-le-only-link`
- **Base (merge-base)**: `e74b2915` (rebased onto #918, earlier onto #906 `d8d2f6f7`; first review against `ee8c17b3`)
- **Reviewed-Diff-Fingerprint**: `6b3d911fcb239828a5f45fb9e918463f87485b2433e0ceae34985e693e54d26b`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_proximity_le_only_link.md`, `AI/walkthroughs/480_proximity_le_only_link.md`, `Cargo.lock`, `Docs/PROXIMITY_CRATE.md`, `Docs/PROXIMITY_PAIRING.md`, `Docs/PROXIMITY_TAP_UNLOCK.md`, `crates/bluez-pairing/src/zbus_client.rs`, `crates/daemon/Cargo.toml`, `crates/daemon/src/main.rs`, `crates/daemon/src/proximity/bluez.rs`, `crates/daemon/src/proximity/gatt_link.rs`, `crates/daemon/src/proximity/mod.rs`, `crates/proximity/src/gatt_profile.rs`, `crates/proximity/src/lib.rs`, `crates/proximity/src/link.rs`, `crates/proximity/tests/it/gatt_profile_tests.rs`, `crates/proximity/tests/it/link_tests.rs`, `crates/proximity/tests/it/main.rs`, `tests/invariants/src/lib.rs`, `tests/invariants/src/proximity_le_link_contract.rs`

## 1. Executive Summary

**Rebind after the second rebase (same day)**: the branch was rebased onto `e74b2915` (#918). The patch still touches the same 22 files. In `Docs/PROXIMITY_TAP_UNLOCK.md`, `Docs/PROXIMITY_PAIRING.md`, `AI/VERIFICATION_MATRIX.md`, `AI/DECISIONS.md` and `tests/invariants/src/lib.rs` the branch hunks only add lines; none removes a line and none has a conflict marker. #918 changes only the Android-side text in the two docs: token resume, the quiet tap sheet and the steady notice. That text sits next to this branch's PC-side sections ("The Bluetooth link: LE only" and "After pairing: phone calls and media audio") and neither duplicates nor contradicts them. The PLE section follows the existing matrix sections. No crates/ or tests/ source of the branch changed, so the verdict stands.

**Rebind after rebase (same day)**: the branch was rebased onto `d8d2f6f7` (#906). The new patch touches the same 22 files. #906 overlaps them only in `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md` and `tests/invariants/src/lib.rs`, and in all three this branch only appends: one ADR entry, the PLE section with its 15 rows after the #901 section, and one `mod` line with its doc comment. The patch has no conflict markers and no removed lines in those hunks, and the fixes from the earlier re-review are still in place. No code changed, so the verdict stands.

**Re-review (same day)**: the delta from the earlier diff `fb2231d5…` was checked in the new patch. Findings 1–3 and suggestion 5 are RESOLVED: `Link::open` now creates the `MessageStream` before `tokio::spawn` and passes it to `serve`; the ADR names `soos_proximity::gatt_profile::{Registrar,dispatch}` (no `soos_gatt_profile` left) and describes `Release` as "acknowledged, no effect"; the `main.rs` comment now says one bounded unregister is tried within the stop budget and closing the connection drops the profile; the `serve` doc says it ends on the first stream error. Suggestion 4 is open (it would need new tests). The delta adds no new defect, and the PLE12 needles (`dispatch(&call, is_bluez)`, `MessageStream` only in `gatt_link.rs`) still hold.


GitHub #917: the daemon stops calling `org.bluez.Device1.Connect` on the tap path, reads
`Device1.Connected` instead (fail closed unless `Some(true)`), and, only while tap unlock runs,
registers one static GATT profile application with BlueZ so BlueZ arms kernel LE auto-connect.
The pure part (dispatch table, registrar, fixed log texts, link decision) lives in
`soos-proximity` (std only); the adapter `gatt_link.rs` builds replies by hand on a
`zbus::MessageStream`. The review found no fail-open path, no panic path in production code, no
unbounded call, no sensitive logging and no edited pre-existing test. Three MINOR findings (a
start-up race that contradicts a documented rule but self-heals, two doc/ADR claims that do not
match the code, a shutdown comment that overstates the guarantee) and two suggestions.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Test files touched: `crates/proximity/tests/it/gatt_profile_tests.rs` (new),
  `crates/proximity/tests/it/link_tests.rs` (new), `crates/proximity/tests/it/main.rs` (two
  `mod` lines added), `tests/invariants/src/lib.rs` (one `mod proximity_le_link_contract;` line
  plus its doc comment), `tests/invariants/src/proximity_le_link_contract.rs` (new).
- Removed/changed assertions (`^-` with assert/#[test]/proptest/should_panic): **none**.
- New escape hatches (`#[ignore]`, `cfg(any())`, `should_panic`, tolerance, epsilon): **none**.
- Inline `mod tests` added/removed: **none**.
- Pre-existing tests whose subject changed: `bluez.rs::test_ptu31_cache_hit_is_verified_before_use`
  slices `tap_characteristic` up to `"\n    }\n"`; the new 8-space-indented `if ... { return }`
  block does not end the slice early and every needle it asserts still sits in order. No existing
  contract named `"Connect"` or `AlreadyConnected` in the daemon (grep of `tests/invariants/src`,
  `crates/daemon/tests`, `crates/bluez-pairing`), so removing them breaks no existing test.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tap path (`bluez.rs` `tap_characteristic`): `Properties.Get(Device1, Connected)` through the
  bounded `self.call` helper; transport error → `adapter_failure`; non-bool / absent → `None` →
  `LinkStep::Wait` → `Err(BluezError::Call)` before any characteristic lookup. Tried: reply of a
  wrong type, missing property, `false` → all fail the step. PASS.
- `Registrar`: failures 0..5 give 1, 2, 4, 8, 16, 32 s via `checked_shl`, failures > 5 give 60 s;
  success resets and verifies every 15 s; `Recovered`/`Registered`/`Reregistered`/`Failing`
  emitted once per change; `saturating_add` everywhere. Matches docs and PLE10/PLE11. PASS.
- `keep_link` loop: a failure drops the `Link` (connection closed, serving task aborted via
  `Drop`), so BlueZ drops any half-registered app and the next attempt uses a fresh unique name;
  `GetNameOwner` is re-asked before each attempt, so a restarted `bluetoothd` (new unique name)
  is accepted before `RegisterApplication`. `is_registered()` and `link.is_some()` stay
  consistent (both cleared together on `Failed`). PASS.
- Start-up ordering: the serving task creates its `MessageStream` inside the spawned task
  (`gatt_link.rs:195`), not before `register()` runs. zbus 6 keeps the unfiltered receiver
  inactive with `set_await_active(false)` until a stream exists, so a message arriving before the
  spawned task is first polled is dropped. If BlueZ's `GetManagedObjects` lands in that window,
  `RegisterApplication` times out (2 s), the link is dropped and retried 1 s later; it self-heals
  but contradicts the documented rule "the serving task starts before the first registration".
  FINDING (MINOR 1).
- Pairing client: `Connect` only when `Connected == Some(false)`; `None` skips it and the
  existing bounded `ServicesResolved` loop follows. PASS.
- Scope: no new BlueZ experimental API, config key, unit/sandbox change or D-Bus policy file;
  `futures-core` is already in the lock file (same `"0.3"` form as `soos-bluez-pairing`). PASS.

### PAM Concurrency & Deadlines
- `crates/pam` untouched. Daemon side: connection build under `DBUS_CONNECT_TIMEOUT_MS`,
  `GetNameOwner`/`UnregisterApplication` under 500 ms, `RegisterApplication` under 2 s (plus the
  connection `method_timeout`), every reply send under 500 ms, queue bounded at 16 (zbus blocks
  the reader rather than growing). PASS.
- Shutdown (`main.rs` ~710–723): the tap task is aborted, then the link task is awaited under
  `PROXIMITY_STOP_BUDGET` (500 ms) and aborted otherwise; worst case adds 500 ms to stop. The
  inner `UnregisterApplication` bound is also 500 ms and the link task may be inside a 2 s
  `RegisterApplication` when stop arrives (the `select!` does not cover it), so the unregister is
  often cut; harmless (closing the connection drops the application) but the comment "unregisters
  ... within its call bound" overstates it. FINDING (MINOR 3).

### Panic Safety & Fail-Closed
- No `unwrap`/`expect`/`panic!`/indexing in the new production code; `unwrap_or(u64::MAX)`,
  `.ok()?`, `unwrap_or_default()`; `Mutex::lock` poisoning handled with `if let Ok` / `.ok()`.
  `NonZeroUsize` constant built with a `match`. PASS.
- No path from an error to an unlock: `Wait` and every adapter failure end the step; the GATT
  profile handlers read nothing, unlock nothing and connect nothing. PASS.

### Test Integrity & Anti-Weakening
- No pre-existing test edited (section 2). New tests can fail against plausible wrong code
  (e.g. `link_step(None) == Use`, a backoff without cap, dispatch answering a non-BlueZ sender,
  `Connect` reintroduced in the daemon → PLE4). PASS.
- PLE3's second half (`Debug` of a copied `LinkStep`) asserts nothing about behaviour, and PLE12
  pins needles but not the ordering "stream before register" nor that argument parsing is gated
  on `is_bluez`. SUGGESTION 1.

### Memory, Bounds & Secrets
- Argument bodies parsed only for the BlueZ owner and only up to 1,024 bytes, signatures
  `s`/`ss`/`ssv` only; everything else gets empty args and a fixed error. Signals, returns and
  `NO_REPLY_EXPECTED` calls are never answered. Error replies carry a fixed name and no text. PASS.
- Logs: four fixed `&'static str` lines; no address, path, UUID or identity logged. Exported data
  is the public service UUID. No MAC address, user or host name in the diff. PASS.

### Supply Chain & Automation
- One direct dependency (`futures-core 0.3`), already resolved in `Cargo.lock`; no new crate in
  the graph, no `deny.toml`, CI or script change. PASS.

### English-Only Policy
- Code, comments, docs, ADR, matrix and walkthrough are in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR, RESOLVED]** `crates/daemon/src/proximity/gatt_link.rs:123` and `:195` — the `MessageStream` is
  created inside the spawned `serve` task, so it may not be active when BlueZ calls
  `GetManagedObjects` in reply to `RegisterApplication` (zbus 6 drops messages while the receiver
  is inactive). Self-heals through the 1 s retry but breaks the documented rule "the serving task
  starts before the first registration" (ADR item (4), `Docs/PROXIMITY_CRATE.md`). Fix: build
  `let stream = zbus::MessageStream::from(&connection);` in `Link::open` before `tokio::spawn`
  and pass it to `serve`.
- **[MINOR, RESOLVED]** `AI/DECISIONS.md:328` — (a) item (7)(b) says `Release`'s "only effect is scheduling
  a re-registration"; the code acknowledges it and does nothing (the periodic check covers it, as
  `gatt_profile.rs` `Reply::Released` says). (b) Items (4) and (7)(b) name
  `soos_gatt_profile::Registrar` / `soos_gatt_profile::dispatch`, a crate that does not exist
  (dropped in revision 3); it is `soos_proximity::gatt_profile`. Fix the wording.
- **[MINOR, RESOLVED]** `crates/daemon/src/main.rs:714` — the comment says the link task unregisters
  "within its call bound"; with a 500 ms unregister bound equal to the 500 ms outer budget, and a
  possible in-flight 2 s `RegisterApplication`, the unregister is frequently aborted. Harmless
  (connection close drops the app); reword the comment, or select on `shutdown` around
  `register()` and give the unregister a bound shorter than the budget.
- **[SUGGESTION, OPEN]** `crates/proximity/tests/it/link_tests.rs:31` — the `Debug`-copy half of PLE3
  is tautological; a new PLE12-style needle could pin that `MessageStream::from` precedes the
  first `register()` and that body parsing is behind `!is_bluez` (new test only, no edit of
  existing ones).
- **[SUGGESTION, RESOLVED]** `crates/daemon/src/proximity/gatt_link.rs` `serve` — `while let Some(Ok(_))`
  ends the serving task on the first stream error while the `Link` stays cached until the next
  registration fails; acceptable (the next attempt times out and reconnects), worth one comment.

## 5. Final Verdict

No CRITICAL or MAJOR finding: the tap path fails closed, every D-Bus call is bounded, only the
BlueZ owner is answered, no sensitive data is logged and no existing test was weakened. The
three MINOR items are resolved in the re-reviewed diff.

**VERDICT: APPROVED**
