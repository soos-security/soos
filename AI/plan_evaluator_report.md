# Plan Evaluation Report (revision 3 of the spec)
- **Date**: 2026-12-03
- **Issue**: GitHub #678 — feat(remote): ring the PC from the phone at a forced volume ("find my PC")
- **Spec evaluated**: `AI/architect_spec_remote_ring.md` at commit 251a211 (revision 3, sections 19b and 20)
- **Previous evaluations**: 12 findings (68675a5), then A to F (e15281f)
- **Branch**: `feat/remote-ring`

## 1. Resolution of findings A to F (checked against the code)

| # | Finding | Verification | Status |
|---|---|---|---|
| A | Contract migration list; false "compile unchanged" sentence | I grepped the code myself. `ActivityNotice {` literals: `activity_push_tests.rs:34` and `server.rs:954` (production, no `..Default`) and `server.rs:2452` (has it); §20 items 1 to 3 cover all three. The exact key-set assertion (`activity_push_tests.rs:76-86`) is item 2. `passkey_visibility_server_tests.rs` reads single keys only (item 4, correct). Fixtures: `tests/fixtures/setup/{remote,remote_android,remote_carried}.toml` (item 5). `BOOL_KEYS`/`[bool; 7]`: `setup_user_phase_contract.rs:35,831`, `setup_deps_contract.rs:53,1261,2457,2460` (items 6, 7). `COMPANION_EXPOSURE_KEYS`, README and PACKAGING text (items 8 to 10). `crates/gui/src/feature_control.rs:388` reads seven named keys and ignores any other key, so it is unaffected as stated. **Incomplete and partly wrong** (finding 1) | Partly resolved |
| B | Abort-flag lifecycle; single anchor rule | The lifecycle is now defined (§3.5): raised only in `Starting`, cleared in the same critical section that dequeues a `Start`, `closing` latched. The anchor rule ("recorded iff the restore record was persisted") is consistent in §3.3, §3.5, §7 item 4, T3 and RNG-F11. One race hole remains (finding 2) and one stale table row (finding 3) | Resolved with notes |
| C | Unlock during `Starting` | Removed from T14, `Aborted` and RNG-F11. Replaced by `test_rng_unlock_between_start_and_first_poll_stops_at_first_poll` | Resolved (stale text in finding 3) |
| D | Challenge pool formula | **The architect is right and my "6 ×" was wrong.** See section 3 | Resolved |
| E | Upgrade turns `ring` on | §8.8 states it as deliberate (owner Q1), sets a `FEATURE_NOTE`, summary and plan line, and names `test_rng_installer_upgrade_adds_ring_and_says_so`. `resolve_features` (`setup.sh:597-640`) does turn any absent non-asked key on, so the claim is accurate | Resolved |
| F | API gaps and stale text | `Clock { now, wait_signal(&Signal, Duration) -> bool }`, opaque `Signal`, `pub(crate) Command`, `ManualClock::new() -> Arc<Self>`, `advance(&self, Duration)` are given and are enough to write the tests. §8.6 and §17 are fixed. One stale row remains (finding 3) | Resolved with a note |

## 2. Facts verified in this pass

| Fact | Code location | Actual | Match |
|---|---|---|---|
| Production `ActivityNotice` literal without default | `server.rs:954-958` | three fields, no `..Default` | Yes (§20 item 3) |
| Exact payload key set | `activity_push_tests.rs:76-86` | `[funnel_unlocks, kind, passkeys_added, passkeys_removed, v]` | Yes (item 2) |
| `SDP14` expectation tables are `[bool; 7]` with fail-safe cases | `setup_deps_contract.rs:1630-1650`, `:2175-2180` (`escapedkey`: `[false; 7]`, every key off), `:2753` (`managed(LOGIN, [false; 7], ..)`) | several expected arrays are all-false on purpose | **Item 7's rule is wrong for them** (finding 1) |
| `RDM12` asserts the exact exposure set | `readme_contract.rs` (`test_rdm_companion_opt_out_names_dependent_keys`): `assert_eq!(on, vec!["allow_funnel", "camera_view"], ..)` | exact vector over `COMPANION_EXPOSURE_KEYS` | Not in §20 (finding 1) |
| `pool_of` today | `challenge.rs:160-195` | `Caller` for `(Tailnet, Unlock\|CameraView, Tailnet)`; `Authenticated` for `(Tailnet, Register)`, `(Tailnet, Unlock\|CameraView, None)`, `(Funnel, CameraView)`; `PerSession` for `(Funnel, Unlock)`; `Anonymous` for login | Yes |
| `PerSession` total cap constant | `challenge.rs:276-285` | `MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES` for any purpose | The spec changes it to pick by purpose (§14); correct and necessary |
| No test sums the pools | grep over `crates/remote/tests`, `tests/invariants` | none | Yes |

## 3. Challenge pool formula (finding D, who is right)

Existing authenticated `(class, purpose)` pairs are `(Tailnet, Register)`, `(Tailnet, Unlock)`, `(Tailnet, CameraView)` and `(Funnel, CameraView)`, which is the old "4 ×". Two of those pairs (`(Tailnet, Unlock)` and `(Tailnet, CameraView)`) also carry caller-bound entries, which is the old "2 ×" tailnet term. `(Funnel, Unlock)` is the single per-session pool. With the revision-3 choice `(Funnel, Ring)` per session, the new pairs add one authenticated and one caller-bound pool (`(Tailnet, Ring)`) and one per-session pool. That gives `5 ×` authenticated, `3 ×` tailnet, `2 ×` per-session, plus the anonymous term. My earlier "6 ×" assumed the authenticated Funnel pool of revision 2, which was dropped. The architect's formula matches the real `pool_of` and capacity code. The per-session choice is also the better design (a shared 4-entry Funnel pool would let one session exhaust the others' ring challenges).

## 4. Findings

1. **[MAJOR] The §20 migration rules would make a tester weaken or break existing tests.**
   Evidence: item 7 says every `[bool; 7]` literal of `setup_deps_contract.rs` "appends `true`". Several existing expectations are all-false by design: `:2175-2180` (`escapedkey`: "setup cannot tell which, so every feature key is turned off") and `:2753` `managed(LOGIN, [false; 7], &[])`. For those cases `ring` must be `false` (an escaped key turns every feature key off, and `setup.sh` loops over all `COMPANION_KEYS`, so `ring` too); appending `true` would assert the opposite of the test's intent, a weakening. Other `SDP14` expectation rows (the tuple table starting at `:1636`, for example `[false, false, true, true, true, true, false]`) are `[bool; 7]` arrays that are not named in §20 at all. For `setup_user_phase_contract.rs` the ten `managed_remote(..)` call sites (item 6) have the same issue: the value of `ring` must follow each case's meaning. Separately, `RDM12` (`readme_contract.rs`, `assert_eq!(on, vec!["allow_funnel", "camera_view"], ..)` and its message) will see `ring` in `on` once `COMPANION_EXPOSURE_KEYS` grows and the fixture has `ring = true`; item 8 does not list this assertion. Also the README sentence "a re-run never turns on a key your file leaves out" (README ~323-329, tied to `RDM10/12` wording rules) contradicts the new upgrade rule for `ring` unless it is reworded; item 8 says only "the count wording is adjusted".
   Required change: replace "every literal appends `true`" with a per-case rule: `ring` follows the case's meaning (default-on rows `true`; rows that expect every feature key off, such as `escapedkey` and the `[false; 7]` call sites, `false`; a row where the file sets `ring` explicitly follows the file). List the `SDP14` expectation table and the `[false; 7]` sites by name, add the `RDM12` assertion (new exact vector and message) to item 8, and state the replacement wording of the "never turns on a key your file leaves out" sentence for the two asked keys only.

2. **[MINOR] A `Stop` can be lost between the last abort check and the transition to `Ringing`.**
   Evidence: T14 says `Stop`/`Shutdown` during `Starting` "raise the abort flag ... they do not wait in the queue", the last check point is after `start_playback`, and §3.5 clears the flag "when the supervisor leaves `Starting`". A `Stop(Stopped)` that sets the flag after the last check but before the transition is neither seen at a check point nor queued, so the owner's Stop is ignored and the ring runs to its deadline. `Shutdown` is covered by the latched `closing`.
   Required change: perform the final abort check inside the same phase-mutex critical section that sets `Ringing` (check-and-set), or also queue the command; add a test with a `Stop` injected at that boundary.

3. **[MINOR] Stale text remains after revision 3.**
   - §6.3 table, row `409 ring_aborted`: "a stop, shutdown or unlock arrived while the ring was starting" (unlock cannot, T14 and §3.3 say so).
   - §3.5 struct comment of `RingSupervisor` still says "command Sender" while commands now travel in a `Mutex<VecDeque<Command>>` with a `Signal`.
   - §19 (second table) still lists revision-2 text for finding 7 ("flag set directly by `stop`/`shutdown`") that §3.5 now narrows to `Starting` only.
   - `RDM10` asserts the README security section "contains `ring`" for each exposure key; the substring is also in "during", "string" and so on, so that assertion would pass vacuously. The new README sentence makes it pass honestly; the migration should say the needle is the key name as a code span (`` `ring` ``).
   Required change: fix the four lines.

## 5. Pillar summary
- Architecture and threat model: Funnel and tailnet gates, per-session ring challenge pool, push on Funnel start only, restore guarantee and shutdown inside `serve` are consistent with the code and with each other.
- PAM, daemon: untouched (RNG-S7).
- Panic safety and fail-closed: unchanged from the earlier approval of the design; the remaining hole is finding 2 (an ignored Stop, not an unsafe state).
- Dependencies: unchanged.
- Test integrity: revision 3 adds a migration list, which is the right mechanism, but finding 1 shows that applying its item 7 literally would invert fail-safe expectations.

## 6. Verdict

Revision 3 resolves B to F, and my D objection was wrong. One blocking defect remains: the migration list tells the tester to write `ring = true` into expectations that are all-off by design, and misses `RDM12` and the `SDP14` tables. Findings 2 and 3 are small and non-blocking, but fix them in the same edit.

VALIDATION_VERDICT: REVISION_REQUIRED
