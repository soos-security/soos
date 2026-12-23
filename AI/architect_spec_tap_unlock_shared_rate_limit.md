# Architect Spec: Rate Limit Shared by the Tap Unlock and the Remote Unlock (GitHub #684)

Branch `feat/tap-unlock-shared-rate-limit`. Closes open point (11)(e) of ADR 2026-12-19 "Proximity
Tap Unlock: Signed Challenge From the Paired Phone" (item (7): "a combined budget is an open
point"). Owner decision of 2026-12-23, **option A** (binding):

1. The 2 s minimum interval between two `UnlockSession` calls is shared by the tap path and the
   remote unlock.
2. A tap lockout (5 suspicious answers lock the tap path for 5 minutes) also refuses the remote
   unlock for that time.
3. A remote caller's failures stay with that caller (per-caller lockout of #584/#607 unchanged)
   and never count against the tap path.
4. The daemon arbitrates through a new permit kind next to `RemoteUnlockPermit`, answering
   "rate limited" and "locked out". No new write surface from `soos-remote` to the daemon. Fail
   closed. An older daemon makes `soos-remote` fall back to today's behaviour (precedent #894,
   #905: a new request kind, no existing test or pin edited).
5. With `tap_unlock = false` the remote unlock behaves exactly as today.

Matrix rows PTS1–PTS12, walkthrough 471, ADR 2026-12-19 new item (16).

## 1. Feasibility check (done before any code)

- The remote unlock already asks the daemon for a permit as its **last** step before its one
  `UnlockSession` (`unlock_flow`, `crates/remote/src/server.rs`; HWK45): only an authenticated,
  passkey-verified request that would otherwise unlock reaches the daemon. That request is
  therefore the remote "attempt" the daemon can count, without any new write request.
- The tap limiter lives in the pure `soos_proximity::TapUnlock`, owned by the daemon's tap
  driver task. The dispatcher (another task) cannot borrow it; a small shared mirror is needed.
- Both live in the root daemon, so one monotonic clock (`CLOCK_MONOTONIC`) can serve both.
- Pins that bound the change and stay untouched: HWK45 (`unlock_flow` shape, the `KeyRequired`
  and `Err` arms, `.send(RequestKind::RemoteUnlockPermit)`, `handle_remote_unlock_permit` body,
  `.with_unlock_permit(Arc::new(DaemonUnlockPermitClient::new(` in `main.rs`), HWK42/HWK43
  (kind 5 tests), PTU21 (interval equality), PTU22 (driver shape: one `self.sessions.unlock(`,
  no `unwrap()`/`expect(`), PTN12 (permit step before the notice step, one mention of
  `RequestKind::TapUnlockNotice`), PXY13 (proximity `std` only), PXY14, SPL20, RMC-S4.
- Conclusion: option A is buildable as stated.

## 2. Wire: `RequestKind::RemoteUnlockGate = 8` (`crates/protocol/src/types.rs`)

Appended after `TapUnlockNotice = 7`; no index moves. A plain `Request` from `soos-remote` for its
own UID; answered with a plain `Response` (bound to the request id, fresh stamps):

| Answer (`verdict` / `reason_class`) | Meaning |
|---|---|
| `Allow` / `PolicyRefused` | permitted (never a biometric match); the daemon has recorded this remote attempt |
| `Deny` / `PolicyRefused` | `[hwkey] mode` requires the security key (same as kind 5) |
| `Deny` / `RateLimited` | the shared 2 s interval: the tap path (or a remote permit) of this UID made an attempt less than 2 s ago |
| `Unavailable` / `RateLimited` | the tap path of this UID is locked out |
| anything else (`Unavailable` / `InternalError` on a clock failure, ...) | protocol error: refused, no fallback |

An older daemon fails to decode kind 8 and closes the connection unanswered (verified:
`decode_client_message` error → `DaemonError::Protocol`, no reply).

## 3. Pure logic: `soos_proximity::arbiter` (new module, `std` only, PXY13 unchanged)

```rust
pub const MAX_ARBITER_UIDS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteGate { Open, RateLimited, LockedOut }

#[derive(Debug, Clone, Default)]
pub struct UnlockArbiter { /* tap mirror: Option<(uid, last_attempt, locked_until)>;
                              remote: Vec<(uid, last_permit_mono_ms)>, at most MAX_ARBITER_UIDS */ }

impl UnlockArbiter {
    pub fn new() -> Self;
    /// Mirror of the tap limiter after a verification of an answer for the session of `uid`.
    pub fn note_tap(&mut self, uid: u32, last_attempt_mono_ms: Option<u64>,
                    locked_until_mono_ms: Option<u64>);
    /// The remote unlock of `uid` at `now_mono_ms`: LockedOut when the tap mirror is of `uid`
    /// and locked at `now`; RateLimited when the last tap attempt of `uid` or the last remote
    /// permit of `uid` is less than MIN_TAP_ATTEMPT_INTERVAL_MS before `now` (a time after
    /// `now` counts as 0 ms: refused); otherwise Open and the permit of `uid` is recorded at
    /// `now` (the oldest entry goes when MAX_ARBITER_UIDS UIDs are recorded).
    pub fn remote_permit(&mut self, uid: u32, now_mono_ms: u64) -> RemoteGate;
    /// The newest remote permit of `uid` (the tap driver feeds it into its limiter).
    pub fn last_remote_permit(&self, uid: u32) -> Option<u64>;
}
```

`TapUnlock` gains three methods (no existing signature or behaviour changes):

- `last_attempt_at(&self) -> Option<u64>`: the monotonic time of the last verified attempt.
- `locked_until(&self) -> Option<u64>`: end of the current or last lockout.
- `note_external_attempt(&mut self, at_mono_ms: u64)`: an unlock attempt on another path at
  `at_mono_ms` (a remote permit); the last attempt becomes the later of the two, so `verify`
  answers `RateLimited` within the interval with its existing order (duplicate, context,
  lockout, interval). The answer is not consumed: the next step retries it while the challenge
  lives (5 s), so an honest tap right after a remote unlock is delayed, not lost.

The remote permit records an attempt but never a failure and never touches the tap lockout
counter (rule 3).

## 4. Daemon

- New `crates/daemon/src/proximity/unlock_arbiter.rs`: `UnlockArbiterBoard`
  (`Arc<std::sync::Mutex<UnlockArbiter>>`, `Clone`), methods `note_tap(uid, last, until)`,
  `remote_permit(uid, now_ms) -> Option<RemoteGate>` (`None` on a poisoned lock),
  `last_remote_permit(uid) -> Result<Option<u64>, ()>`-like (`None` = poisoned). One short `std`
  mutex, no await, no logging. Re-exported from `proximity/mod.rs`.
- `TapUnlockDriver::with_unlock_arbiter(board)`. In `step`, right before `self.tap.verify(`:
  read the newest remote permit of the candidate UID and call `note_external_attempt`; a
  poisoned board refuses the answer as `RateLimited` (fail closed, not consumed). Right after
  `verify` returns (any outcome but `Duplicate`, which is not an attempt): `note_tap(candidate.uid,
  tap.last_attempt_at(), tap.locked_until())`.
- One clock: `TapUnlockDriver::run` takes `now_mono_ms` from `CLOCK_MONOTONIC`
  (`crate::pipeline::current_monotonic_nanos() / 1_000_000`; a failed read skips the step) instead
  of `start.elapsed()`; the dispatcher uses its `clock_fn` (`CLOCK_MONOTONIC` in production)
  `/ 1_000_000`. Only differences are compared, so the epoch change is neutral.
- `ConnectionDispatcher::with_unlock_arbiter(board)`; field `unlock_arbiter:
  Option<UnlockArbiterBoard>`, `None` by default.
- Dispatcher step for kind 8, after the `RemoteUnlockPermit` step and before the
  `TapUnlockNotice` step (after wire validation and the `SO_PEERCRED` check, before any pipeline
  step), handler `handle_remote_unlock_gate(peer_uid, uid_hint, request_id)`:
  1. `!self.key_mode.allows_remote_unlock()` → `Deny`/`PolicyRefused` (no state touched).
  2. no arbiter (tap unlock off, the default) → `Allow`/`PolicyRefused`: exactly kind 5.
  3. clock error → `Unavailable`/`InternalError`.
  4. poisoned board → `Unavailable`/`InternalError`.
  5. `RemoteGate::LockedOut` → `Unavailable`/`RateLimited`; `RateLimited` → `Deny`/`RateLimited`;
     `Open` → `Allow`/`PolicyRefused`.
  `debug!` lines only, fixed text, no UID beyond `peer_uid`/`target_uid` as in kind 5.
- `main.rs`: `let unlock_arbiter = proximity_settings.tap_unlock.then(UnlockArbiterBoard::new);`
  wired into the dispatcher and the driver next to the notice board. Tap off: nothing built.

UID scope: the arbiter compares UIDs, so the tap path only ever constrains the remote unlock of
the account whose session it verified answers for (the `tap_unlock_user` owner), and only the
remote permits of that account delay the tap path. Other accounts' remote unlocks are unchanged.

## 5. `soos-remote` (`crates/remote/src/unlock_permit.rs`, `server.rs`, `main.rs`)

- `UnlockPermit` gains `RateLimited` (the shared interval) and `LockedOut` (the tap lockout).
- `DaemonUnlockPermitClient::with_tap_gate(self) -> Self` (opt-in; `new` keeps the kind-5-only
  behaviour that HWK43 tests). With it, `check` sends `RequestKind::RemoteUnlockGate`:
  - `Allow`/`PolicyRefused` → `Permitted` and the client remembers that the daemon serves kind 8
    (`AtomicBool`, never reset);
  - `Deny`/`PolicyRefused` → `KeyRequired`; `Deny`/`RateLimited` → `RateLimited`;
    `Unavailable`/`RateLimited` → `LockedOut` (each also marks the kind as served);
  - `ExchangeError::Protocol` or any other answer → `Err(Protocol)` (fail closed, no fallback);
  - `ExchangeError::Io` (an older daemon closes the connection unanswered; also no daemon): when
    the daemon has never served kind 8 to this process, one fallback request of kind 5 with
    today's mapping; once it has, `Err(Io)` (fail closed: a served daemon cannot be pushed back
    to kind 5 by a dropped connection).
- `main.rs`: `.with_unlock_permit(Arc::new(DaemonUnlockPermitClient::new(path, uid).with_tap_gate()))`
  (the HWK45 substring is kept).
- `unlock_flow`: two new arms in the existing `match permit.check().await {`:
  `Ok(UnlockPermit::RateLimited)` → `debug!` + `429 rate_limited` (the wording and status of the
  companion's own 2 s gate); `Ok(UnlockPermit::LockedOut)` → `debug!` + throttled
  `audit_unlock_refused(class)` + `429 rate_limited` (the wording of the per-caller lockout).
  Neither records the companion's own gate nor counts a caller failure (rule 3). The web app
  already shows `rate_limited`; no asset changes.

## 6. Security invariants and bounds

- Fail closed everywhere: no daemon, a malformed or stale answer, a clock failure or a poisoned
  lock refuses the remote unlock; a poisoned board refuses the tap answer (not consumed).
- No new write surface: kind 8 is the permit request the companion already sends, with the
  recorded side effect limited to "an attempt of this UID at this time", which only ever
  *delays* the owner's tap path by at most 2 s. Any process of the owner's UID (`SO_PEERCRED`)
  can send kind 8 in a loop and keep the owner's tap path rate limited; the same process can
  already arm lost mode (kind 4), which switches the tap path off entirely, so no new capability.
  Stated as a residual.
- Remote failures (passkey rejected, device-bound refusal, body errors) never reach the daemon;
  only an authenticated request that would unlock does. The tap lockout counter is touched only
  by tap answers.
- Bounded memory: `MAX_ARBITER_UIDS` = 16 entries; one tap mirror.
- No oracle: the companion answers both new refusals with the existing `429 rate_limited`, the
  body of its own interval and of the per-caller lockout, after the same authenticated path; the
  answer is only ever returned to a caller who already proved the owner's passkey.
- Logs: `debug!` in the daemon (kind 5 rule: a local loop cannot flood the journal), the existing
  fixed-text audit line in the companion. Never a key, nonce, session id or address.
- PAM untouched; no Tokio in PAM; no new dependency.
- Residual: the fallback to kind 5 before the first served answer: a daemon that drops the very
  first kind-8 connection of a companion's life (overload) lets that one request use kind 5,
  without the tap check. The tap lockout remains in force for the tap path itself.

## 7. Tests (new files only; existing files only gain `mod` lines)

- `crates/protocol/tests/remote_unlock_gate_tests.rs` (PTS1): wire value 8, earlier indices
  unchanged, tagged request decodes as a `Request` and validates.
- `crates/proximity/tests/it/arbiter_tests.rs` (PTS2–PTS4): interval both ways, lockout scope by
  UID and expiry, clock skew refuses, bounded table, remote permits never touch the lockout;
  `TapUnlock::note_external_attempt` gives `RateLimited` without consuming the answer, and the
  same answer passes after the interval; accessors.
- `crates/daemon/tests/it/remote_unlock_gate_tests.rs` (PTS5–PTS7): dispatcher answers (tap off =
  kind 5 answers; key mode first; interval between two permits; lockout via the board; UID
  scope; `SO_PEERCRED` rule); driver: a remote permit refuses a tap answer within 2 s then lets
  it through, a tap attempt refuses a remote permit, a tap lockout refuses the remote unlock.
- `crates/remote/tests/it/unlock_gate_tests.rs` (PTS8–PTS10): the client with `with_tap_gate`
  (kind 8 mapping, fallback to kind 5 on a closed connection only before a served answer, no
  fallback on a protocol error or after a served answer); the server answers `429 rate_limited`
  for both refusals, records neither the companion gate nor a caller failure.
- `tests/invariants/src/tap_unlock_shared_limit_contract.rs` (PTS11–PTS12): static shape
  (dispatcher step order, handler order key mode → arbiter, `main.rs` wiring of both sides and
  of `with_tap_gate`, driver feeds the board around the one `verify`) and docs/ADR/matrix/
  walkthrough.

## 8. Docs

`Docs/PROXIMITY_TAP_UNLOCK.md` (header, §2 "Rate limit", §6), `Docs/IPC_PROTOCOL.md` (kind table
and a new section), `Docs/DAEMON.md`, `Docs/REMOTE_COMPANION.md`, `Docs/PROXIMITY_CRATE.md`,
`AI/DECISIONS.md` (item (16) of the tap ADR; item (7) and (15)(h) pointers), matrix PTS1–PTS12,
walkthrough `AI/walkthroughs/471_tap_unlock_shared_rate_limit.md`.

## 9. Revision 1 (plan evaluation of 2026-12-23, REVISION_REQUIRED; supersedes sections 3 to 7 where they differ)

1. **Atomic tap step and unlock in flight (finding 1, MAJOR).** The pure arbiter gains
   `UnlockArbiter::verify_tap(&mut self, tap: &mut TapUnlock, uid, answer, context, now_unix_ms,
   now_mono_ms, verifier)`: feed the newest remote permit of `uid` (`note_external_attempt`),
   `TapUnlock::verify`, mirror (`note_tap`), and on a grant mark "tap unlock in flight" since
   `now_mono_ms`. The daemon runs it under the board's lock (`UnlockArbiterBoard::with_arbiter`,
   no await inside), so no remote permit can slip between the read and the write. While in flight,
   `remote_permit(uid)` answers `RateLimited`. After the grant's path (`confirm`, then `unlock`)
   the driver calls `end_tap_unlock(uid, now_mono_ms + started.elapsed())` (tokio `Instant` taken
   at the start of the step), which clears the mark and starts the interval at the end of the
   `UnlockSession` call. A mark never ended (driver aborted mid-unlock) stops counting after
   `MAX_TAP_UNLOCK_IN_FLIGHT_MS` = 15 000 ms; a `const` assertion in the driver pins the whole
   post-grant path plus a stale step clock below it (`ACCOUNT_CHECK_TIMEOUT_MS + 3 ×
   TAP_LOGIND_TIMEOUT_MS + 2 × TAP_CALL_TIMEOUT_MS` = 13 500 ms). A poisoned board refuses the answer
   (`RateLimited`). The PTU22 window before `self.sessions.unlock(` is untouched.
2. **The permit kind carries the limit (findings 2 and 4, MAJOR).** With a board (tap unlock on),
   `handle_remote_unlock_permit` applies the same shared limit after its key-mode decision, through
   one helper `shared_unlock_limit` used by both kinds. So a companion that asks with kind 5 (an
   older companion still running, or the fallback after a connection a new daemon closed at its
   per-UID connection cap or on its auth-reserve connection) cannot pass a tap lockout; an older
   companion reads the new answers as errors and answers `503` (fail closed). Without a board both
   kinds answer exactly as before (HWK42/HWK43 unchanged; HWK45 needles kept). "Fallback to
   today's behaviour" therefore holds for an older **daemon** only; ADR item (16) says so.
3. **Client fallback** (findings 2, 4 and 7): `soos-remote` falls back to kind 5 only on
   `ExchangeError::Closed` (connection closed before the first byte of a reply; a new variant of
   the crate-private `ExchangeError`, mapped to `Io` by the other callers), never on a connect
   error, timeout or protocol error. No "served once" memory is kept: a daemon downgrade keeps
   working, and the fallback cannot skip the limit (item 2). Both kinds map their answers with one
   function `permit_of` (the four answers of section 2); since `Closed` comes quickly, the two
   exchanges stay inside `UNLOCK_FLOW_DEADLINE_MS`.
4. **A rate-limited tap answer is refused, not delayed (finding 3).** The phone serves each answer
   for one read (ADR items (8), (13)(d), (14)(a)), so the owner taps again after the interval, as
   for today's tap-after-tap rate limit. The test double models it (the second read is empty).
5. **Bounded table (finding 5).** `remote_permit` first drops entries older than the interval;
   with `MAX_ARBITER_UIDS` fresh entries of other accounts left, a new account is refused
   (`RateLimited`, fail closed) instead of evicting a fresh entry.
6. **Pins (finding 6)** the developer respects: PTN12 (one `board.record(` in the driver, none
   elsewhere; `TapNoticeBoard` named in its 5 files; `RequestKind::TapUnlockNotice` once in the
   dispatcher), PTU22 (no `unwrap()`/`expect(` in the driver, `bounded(` within 120 bytes before
   each pinned call), HWK45 (handler and client needles), PTN14 (section 6 of the tap unlock page
   still contains "A rate limit shared with the remote unlock": the page moves the delivered item
   to a new section 7 "Delivered since the first slice", after section 6, so no test changes),
   `Docs/IPC_PROTOCOL.md` row `` | `RequestKind::RemoteUnlockGate` | 8 | ``.
7. **Residuals** (ADR item (16)): any process of the owner's UID can keep the owner's tap path or
   remote unlock rate limited with a loop of permit requests (the same process can already arm
   lost mode); 16 local accounts asking within 2 s refuse a 17th account's remote unlock for 2 s;
   an older companion still running against a new daemon answers `503` instead of `429` for the
   two new refusals until it is restarted; the interval is measured at the daemon (from the remote
   permit, microseconds before the companion's `UnlockSession`, and from the end of the tap's
   `UnlockSession` call).
