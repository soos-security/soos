# Plan Evaluation Report
- **Date**: 2026-12-23
- **Issue**: Tap unlock and remote unlock share one rate limit, ADR 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired Phone" open point (11)(e) (GitHub #684)
- **Branch**: `feat/tap-unlock-shared-rate-limit`
- **Base commit**: `99f0eb33`
- **Spec**: `AI/architect_spec_tap_unlock_shared_rate_limit.md` (owner decision of 2026-12-23, option A)

## 1. Coverage Matrix
| Owner rule / acceptance line | Spec element | Status |
|---|---|---|
| A1: one 2 s interval between two `UnlockSession` calls, shared by the tap and remote paths | §3 `UnlockArbiter`, `note_external_attempt`, §4 driver feeds | **PARTIAL**: the recorded tap time can be seconds older than the tap's `UnlockSession`, and the board is read and written in separate steps (Finding 1) |
| A2: a tap lockout also refuses the remote unlock | §3 tap mirror `locked_until`, §4 `LockedOut` → `Unavailable`/`RateLimited` | OK |
| A3: a remote caller's failures stay with that caller | §3 last paragraph, §5 (no `fail_unlock` on the new arms) | OK (only an authenticated request that would unlock reaches kind 8, `server.rs:2496-2597`) |
| A4: new permit kind, "rate limited" and "locked out" answers, no new write surface, fail closed, fallback only for an older daemon | §2 kind 8, §5 client | **PARTIAL**: a new daemon can push the client into the kind-5 fallback (Finding 2) |
| A5: `tap_unlock = false` leaves the remote unlock exactly as today | §4 handler steps 1-2 (no arbiter → kind-5 answers), §5 | OK with a new daemon. During version skew, see Finding 4 |
| PTS1-PTS12 | §7 | Mapped. PTS7 relies on a test double that does not match the phone (Finding 3) |

## 2. Facts Verified Against Code
| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| Tap interval 2 s, lockout 5 tries / 5 min | `crates/proximity/src/tap.rs:50,53,55` | 2_000 / 5 / 300_000 | yes |
| `verify` order: duplicate, context, lockout, interval | `tap.rs:477-497` | as stated | yes |
| Remote interval 2 s, pinned equal by PTU21 | `crates/remote/src/lib.rs:171`, `proximity_tap_unlock_contract.rs:59` | 2000 | yes |
| The permit is the last step before `UnlockSession` | `server.rs:3158-3174` | yes | yes |
| Kind 5 handler body pinned by HWK45 (contains-checks) | `hwkey_setup_contract.rs:350-359`, `dispatcher.rs:2621` | as stated | yes |
| Kind 8 step fits between the permit and notice steps (PTN12) | `dispatcher.rs:1736-1747`, `tap_unlock_notice_contract.rs:139-161` | `permit < notice < session policy` | yes |
| An older daemon closes the connection on an unknown kind without answering | `dispatcher.rs:1196-1212` | yes (decode error closes the connection) | yes |
| `ExchangeError::Io` covers connect, peer uid, write, EOF and timeout | `crates/remote/src/daemon_request.rs:63-119` | yes, all of these | yes. This is why Finding 2 applies |
| A new daemon also closes connections unanswered | `dispatcher.rs:938-950` (per-UID cap), `dispatcher.rs:1163-1166,1233` (auth-reserve connection refuses any non-Auth kind) | `DEFAULT_MAX_CONNECTIONS_PER_UID = 2` (`crates/admission/src/limits.rs:29`) | **not covered by the spec** (Finding 2) |
| Driver clock is `start.elapsed()`, taken once per tick | `crates/daemon/src/proximity/tap_unlock.rs:497,512` | yes | yes |
| Awaits between the tick clock and `UnlockSession` | `tap_unlock.rs:322-327` (3 s), `347-352` (2 s), `396-423` (0.5 s + 3 s) | up to ~8.5 s | **not covered by the spec** (Finding 1) |
| `current_monotonic_nanos` exists | `crates/daemon/src/pipeline.rs:157` | `pub fn … -> Result<u64, DaemonError>` | yes |
| The phone hands out an answer for one read only | ADR item (8), (13)(d), (14)(a) | "served for at most one read" | **contradicts spec §3 "delayed, not lost"** (Finding 3) |
| SO_PEERCRED rule | `crates/daemon/src/peercred.rs:48` | root or `peer == uid_hint` | yes |
| PXY21: only wiring files name "proximity" | `proximity_adapter_contract.rs:99-131` | dispatcher and main are wiring files | yes |
| PTN12: the board is named in exactly 5 files; `board.record(` has 1 call site | `tap_unlock_notice_contract.rs:207-252` | closed lists | Compatible if the new code avoids both strings (Finding 6) |

## 3. Pillar Analysis
### Pillar 1: Architecture and threat model
- Failure scenario 1 (interval): a tap step starts at T (the clock is read once). `seat_lock` and `read_answer` take 1.5 s, and `verify` grants with `now = T`. The spec calls `note_tap(uid, T)`. `confirm` then takes 0.6 s, and `UnlockSession` runs at T+2.1 s. A remote permit at T+2.2 s sees a tap attempt 2.2 s old → `Open` → a second `UnlockSession` 0.1 s after the tap's. **FINDING 1 (MAJOR)**
- Failure scenario 2 (race): the driver reads `last_remote_permit` = none, a kind-8 `Open` lands, then the driver calls `verify` and `note_tap`. Both paths unlock within milliseconds, because read, verify and write are not one critical section. **FINDING 1 (MAJOR)**
- Failure scenario 3 (bounded table): `MAX_ARBITER_UIDS = 16` with "the oldest entry goes". Distinct UIDs, for example subordinate UIDs (admitted as one account, `dispatcher.rs:912`, each passing `peer == uid_hint`), can send 16 kind-8 requests within 2 s. That evicts the owner's fresh entry, so a tap within 2 s of the owner's remote unlock passes. **FINDING 5 (MINOR)**
- UID scoping: the tap mirror is keyed on `candidate.uid` and the remote entries on `uid_hint`, so other accounts are unaffected. PASS.

### Pillar 2: PAM deadline and concurrency
- PAM untouched; kind 8 is never sent by PAM; the board is one `std` mutex with no await. PASS. Holding that mutex across the synchronous `verify` call is acceptable (ECDSA verify, no I/O) and is part of the fix for Finding 1.

### Pillar 3: Panic safety and fail closed
- Failure scenario (new daemon pushed into the fallback): `soos-remote` starts. The owner's `soos-lockstatus` and the companion's own notice poller hold the two per-UID connections. The first kind-8 request is admitted on the auth-reserve connection, and the daemon closes it unanswered as non-Auth (`dispatcher.rs:1163`) → `ExchangeError::Io` → "never served" → one kind-5 request a few ms later, once a slot is free → `Allow` with no tap lockout and no shared interval check. The spec describes this residual as "overload". In fact the trigger is the ordinary 2-connection cap of the owner's own account, and a process of the owner's UID can cause it on purpose. **FINDING 2 (MAJOR)**
- A poisoned lock, a clock failure or a malformed answer all refuse: PASS. `stamp_response` turns an `Allow` without a clock into `Unavailable`, which the client maps to a protocol error: PASS.

### Pillar 4: Dependencies
- No new crate or dependency. `soos-proximity` stays `std`-only (PXY13), `soos-remote` does not take `soos-proximity` (RMC-S4, PTN12 manifest check). PASS.

### Pillar 5: Data confidentiality
- `debug!` only, fixed text, no session id, key or nonce. The 429 answer only reaches a caller who already proved the passkey (`server.rs:2548-2597`). Timing is the same on every kind-8 branch (no I/O). PASS.

### Pillar 6: Test integrity
- No existing test edited. `UnlockPermit` gains variants, but no existing test matches on it exhaustively (`unlock_permit_server_tests.rs`, `unlock_permit_ipc_tests.rs` only build values). HWK42 builds the dispatcher without an arbiter (`crates/daemon/tests/it/remote_unlock_permit_tests.rs:87-94`). The new docs row must be `` | `RequestKind::RemoteUnlockGate` | 8 | `` (`protocol_codec_contract.rs:257-268`). PASS.
- Test power: PTS7 `test_pts7_remote_permit_delays_the_tap` uses `PhoneGatt::read_answer`, which returns the same answer on every read (`crates/daemon/tests/it/remote_unlock_gate_tests.rs:293-295`). The real phone serves an answer once, so the test checks a behaviour the hardware cannot have. **FINDING 3 (MINOR)**

## 4. Findings
1. **[MAJOR] The shared 2 s interval is not enforced between the tap's `UnlockSession` and a remote permit (rule A1).**
   - Evidence: `tap_unlock.rs:512` reads the clock once per tick. `verify` runs after up to 5 s of awaits (`:322-356`) and `UnlockSession` after up to 3.5 s more (`:365-369`, `:396-423`). Spec §4 records `note_tap(..., tap.last_attempt_at(), ...)`, which is that stale tick time. The board is read (`last_remote_permit`), then `verify` runs, then the board is written (`note_tap`), in three separate steps, so a kind-8 `Open` can land in between.
   - Fix:
     - (a) One board call covers read, verify and write under the same lock, for example `UnlockArbiterBoard::tap_verify(uid, |last_remote| { tap.note_external_attempt(..); tap.verify(..) })` or a guard, with no await inside.
     - (b) On a grant, the arbiter marks the owner's UID "tap unlock in flight": `remote_permit` answers `RateLimited` while the mark is set. Clear the mark after the `bounded(... self.sessions.unlock(` call returned, with a `note_tap` at a fresh time. Compute that time as `now_mono_ms + step_started.elapsed()` from `tokio::time::Instant`, so paused-time tests stay deterministic.
     - Place the new code outside the 120-byte window before the `bounded(` call, so PTU22 still holds.
     - Add tests: a remote permit during `confirm` is refused, and a remote permit 1 s after the tap's `UnlockSession` is refused even when that call ran 3 s after the tick.
2. **[MAJOR] A new daemon can push the companion into the kind-5 fallback, which skips the tap lockout (rules A2/A4, fail closed).**
   - Evidence: `dispatcher.rs:938-950` and `:1163-1166` close connections unanswered. The per-UID cap is 2 (`admission/src/limits.rs:29`), and the companion's notice poller already uses one of them (ADR (15)(d)). The client turns every `Io` into a kind-5 fallback until it has seen one served answer (spec §5).
   - Preferred fix: when an arbiter is wired (`tap_unlock = true`), the daemon also checks the arbiter in the kind-5 step, before `handle_remote_unlock_permit`, and answers `Unavailable`/`RateLimited` for both refusals. Today's kind-5 client maps that answer to `Err(Protocol)`, so the companion answers `503 unavailable`.
     - This makes the fallback safe whichever daemon answers it, and closes the old-companion skew of Finding 4.
     - It does not touch HWK42/43 (no arbiter wired) or HWK45 (contains-checks on the handler body; the new code sits in its own step before it, after `if req.kind == RequestKind::RemoteUnlockPermit {`, or in a helper called first).
     - State it in ADR item (16) as part of option A rule 4 ("fallback to today's behaviour" applies to an older daemon only).
   - Minimum fix, if the owner refuses kind-5 arbitration: fall back only after a kind-8 retry that also ends in EOF after a full write, never on a connect error, a peer-uid mismatch or a timeout. Restate the residual precisely: the 2-connection cap, the auth-reserve rejection, and a process of the owner's UID can trigger it.
3. **[MINOR] Spec §3 says a rate-limited honest tap "is delayed, not lost". The phone serves an answer once (ADR (8), (13)(d), (14)(a)), so the next read is empty and the owner must tap again.**
   - Effect: PTS7's double re-serves the answer, so the test checks behaviour the hardware cannot have.
   - Fix, either of:
     - keep the one refused answer in the driver (one 207-byte slot, dropped when its challenge expires or on any context reset) and re-verify it on the next step; or
     - drop the claim, document "tap again", and make the PTS7 double serve each answer once (empty on later reads), with the grant coming from a second tap on a new challenge.
4. **[MINOR] Version skew.**
   - A new daemon with an old, still running user `soos-remote` (user units are not restarted by a package upgrade) sends kind 5 and bypasses option A until the companion restarts.
   - A daemon downgrade after a served answer makes every remote unlock fail with `Err(Io)` until the companion restarts.
   - Fix: Finding 2's preferred fix closes the first case. Document both cases in `Docs/REMOTE_COMPANION.md` and ADR item (16).
5. **[MINOR] Bounded table evicts a fresh entry.**
   - Fix: on insert, first prune entries older than `MIN_TAP_ATTEMPT_INTERVAL_MS`. If `MAX_ARBITER_UIDS` fresh entries remain, answer `RateLimited` for the new UID (fail closed) and never evict a fresh entry. Add a PTS3 case.
6. **[MINOR] Hidden pins the developer must respect** (state them in the spec):
   - `tap_unlock.rs` keeps exactly one `board.record(`, and no other daemon-family file may contain `board.record(` (PTN12, `tap_unlock_notice_contract.rs:207-236`). Name the arbiter calls `note_tap` / `remote_permit`, never `…board.record(`.
   - The new `unlock_arbiter.rs` must not name `TapNoticeBoard` outside comments (closed list at `:242-251`).
   - The new dispatcher code must not mention `RequestKind::TapUnlockNotice` in code (count 1, `:157-161`).
   - `tap_unlock.rs` stays free of `unwrap()` and `expect(` (PTU22).
   - `Docs/IPC_PROTOCOL.md` needs the exact row `` | `RequestKind::RemoteUnlockGate` | 8 | ``.
7. **[MINOR] The fallback can double the exchange time:** kind 8 plus kind 5 can take 2 × 750 ms, inside a 2 s `UNLOCK_FLOW_DEADLINE_MS` that also covers the snapshot read (`remote/src/lib.rs:173-178`).
   - The outcome is still a refusal (503), but state it.
   - Prefer Finding 2's retry rule, so a timeout never triggers the fallback.

## 5. Verdict (first pass)
REVISION_REQUIRED (superseded by section 6).

## 6. Re-evaluation of Revision 1 (spec section 9 and the working-tree code, read only)
| Finding | Resolution checked in code | Status |
|---|---|---|
| 1 | `crates/proximity/src/arbiter.rs` `verify_tap`: the remote read, `TapUnlock::verify` and the mirror run in one call. `tap_unlock.rs` runs it under `UnlockArbiterBoard::with_arbiter`, with no await inside, and a poisoned lock gives `RateLimited`. A grant sets the in-flight mark, and `remote_permit` refuses for up to `MAX_TAP_UNLOCK_IN_FLIGHT_MS` = 15 000. A `const` assert checks the post-grant path (13 500 ms) against it. `end_tap_unlock(uid, now + started.elapsed())` runs after `confirm`/`unlock` on both arms. The PTU22 window before `bounded(` is untouched, and no `unwrap()`/`expect(` was added. Tests: `test_pts7_unlock_in_flight_refuses_the_remote_unlock`, `test_pts4_verify_tap_and_unlock_in_flight` | Resolved |
| 2, 4 | `dispatcher.rs` `shared_unlock_limit` is applied by `handle_remote_unlock_permit` after the key-mode decision, when a board exists, and by `handle_remote_unlock_gate`. Without a board, both kinds answer as before (HWK42 wires no board). The HWK45 needles are kept (`if self.key_mode.allows_remote_unlock() {`, `Verdict::Deny`, `.send(RequestKind::RemoteUnlockPermit)`, the `Permitted` mapping, the `main.rs` substring). An older companion maps `Deny`/`RateLimited` and `Unavailable`/`RateLimited` to `Protocol`, so it answers 503 (fail closed). No existing HWK43 case uses those pairs (`unlock_permit_ipc_tests.rs:152-215`) | Resolved |
| 2, 7 | `daemon_request.rs` adds `ExchangeError::Closed`: a 0-byte first read after a full write. Other callers map it to `Io` (`lost_mode.rs`, `tap_notice.rs`). `unlock_permit.rs` `gate()` falls back only on `Closed`. There is no sticky flag, and both kinds share `permit_of` | Resolved |
| 3 | Spec §9.4. The PTS7 test now empties the answer after the refused read and grants on a second tap | Resolved |
| 5 | `remote_permit` prunes entries older than the interval and refuses a new account when 16 fresh entries remain. Stated as a residual | Resolved |
| 6 | Spec §9.6 lists the pins. The driver keeps one `board.record(` and the new module does not name `TapNoticeBoard` | Resolved |

Remaining notes (MINOR, none blocking):
- **R1, stale docs:** the doc comment of `handle_remote_unlock_permit` (`dispatcher.rs`, "Read-only: no attempt") is now false when tap unlock is on (a permit records an attempt). The same applies to the `RemoteUnlockPermit` doc in `crates/protocol/src/types.rs` and the HWK42/HWK43 wording in `Docs/DAEMON.md` and `Docs/IPC_PROTOCOL.md`. Update the prose and keep the HWK45 needles.
- **R2, formatting:** two long `use` lines (`tap_unlock.rs` `soos_proximity::{…MAX_TAP_UNLOCK_IN_FLIGHT_MS…}`, `daemon/src/main.rs` `…UnlockArbiterBoard…`) and the `.with_tap_gate()` chain in `remote/src/main.rs` are not rustfmt-clean. Run `cargo fmt --all` before the gate. HWK45 needs the substring `.with_unlock_permit(Arc::new(DaemonUnlockPermitClient::new(`, and rustfmt keeps it.
- **R3, kind-8 recording:** a kind-8 request that is recorded `Open` but whose reply is lost (the connection fails after the daemon answers) leaves the next fallback or retry `RateLimited` for 2 s. This fails closed; state it in the residuals.

VALIDATION_VERDICT: APPROVED
