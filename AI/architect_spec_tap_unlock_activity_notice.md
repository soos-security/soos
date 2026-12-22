# Architect Spec — GitHub #684: Activity Notice of a Proximity Tap Unlock

Branch `feat/tap-unlock-activity-notice`. Amends ADR 2026-12-19 "Proximity Tap Unlock: Signed
Challenge From the Paired Phone" (new item (14), closes open point (11)(a)) and ADR 2026-11-20
"Passkey-Set Notices, Funnel Unlock Notices and Attributed Audit Lines" item (3). Matrix
PTN1–PTN14. Walkthrough 470. The feature stays **off by default**
(`[proximity] tap_unlock = false`). The shared rate limit of open point (11)(e) is **not** part
of this change.

Revision 2 (2026-12-23): the nine findings of `AI/plan_evaluator_report.md` are folded in (F1
section 10, F2 sections 5.2, 6 and 7, F3 section 7, F4 section 9, F5 section 8, F6 section 5.2,
F7 section 5.1, F8 section 5.3).

## 1. Goal and constraints

When `soos-daemon` unlocks the owner's session after a verified tap, the owner's devices
subscribed to Web Push in `soos-remote` are told by the activity notice (the notice that already
reports a Funnel unlock, ADR 2026-11-20). The parts of that notice defined so far carry counts
only; the tap part defined here also carries a time and a fingerprint, as the issue asks.

- The daemon stays root, `soos-remote` stays a user service. No new listening socket.
- Bounded sizes and rates on both sides.
- The notice carries a count, the time of the newest tap unlock and a 32-bit fingerprint of the
  paired phone's random device id. Never a key, a signature, a nonce, an address, an RSSI value
  or a session id.
- With `tap_unlock = false` no notice state exists. Two things stay reachable: one fixed refusal
  in the dispatcher for the new kind, and one request per 60 s from a `soos-remote` whose Web
  Push is active.
- A failed, slow or missing `soos-remote` never blocks or delays an unlock decision. Nothing on
  this path can turn an error into an unlock: the path only reads.

## 2. Channel decision

**Chosen: a new bounded request kind on the existing daemon socket, polled by `soos-remote`.**
`soos-remote` already sends two short-lived, bounded requests there (`LostMode` and
`RemoteUnlockPermit`, `crates/remote/src/daemon_request.rs`; its camera view holds a connection
for as long as it runs), checks that the peer is root, and the daemon already applies the
`SO_PEERCRED` rule (a peer only for its own UID).

Rejected:

1. **The daemon's audit line read from the journal** (open point (11)(a) named it as an
   example). The existing follower's `journalctl` argument vector is pinned to the `authpriv`
   facility; the daemon's line is not `authpriv`, so a second `journalctl` child would run for
   every user, feature on or off. It needs journal read access (the `systemd-journal` group),
   which the IPC path does not, and it couples the notice to the text of a `tracing` line.
2. **A status file under `/run/soos`.** `/run/soos` is `0750 root:soos`: every member of the
   socket group would read the time and the device fingerprint of the owner's unlocks. The
   request kind answers a peer only for its own UID.

## 3. Wire (`soos-protocol`, precedent GitHub #894: a new kind, nothing existing changes)

```rust
// crates/protocol/src/types.rs
pub enum RequestKind { /* 0..=6 unchanged */ TapUnlockNotice = 7 }

/// 1 (version) + 32 (request id) + 10 + 10 (u64 varints) + 5 (u32 varint).
pub const TAP_UNLOCK_NOTICE_RESPONSE_MAX_PAYLOAD: usize = 58;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TapUnlockNoticeResponse {
    pub version: u8,
    pub request_id: RequestId, // bound to the request, like `Response`
    pub sequence: u64,         // accepted tap unlocks of `uid_hint` since the daemon started; 0 = none
    pub last_unix_ms: u64,     // PC wall clock of the newest one; 0 when `sequence` is 0
    pub phone: u32,            // first four bytes (big endian) of the paired phone's device id; 0 when none
}
impl TapUnlockNoticeResponse {
    pub fn is_current(&self) -> bool;
    pub fn matches_request(&self, request_id: &RequestId) -> bool;
}
```

- `sequence` restarts when the daemon restarts (a lower value starts a new epoch).
- **Exclusivity** (strict codec). After the version byte and the 32 id bytes the payload holds
  exactly three varints; a `Response` holds four. Neither decodes as the other. The payload is at
  least 36 bytes, so it never decodes as a `LockStateResponse` (≤ 13), a
  `LockStateFaceResponse` (≤ 14) or a `StatusResponse` (≤ 21), and none of them decodes as it.
- An older daemon cannot decode kind 7 and closes the connection.

## 4. Daemon

### 4.1 Pure ledger: `soos_proximity::notice` (new module, `std` only)

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TapNoticeRecord { pub sequence: u64, pub last_unix_ms: u64, pub phone: u32 }

#[derive(Debug, Clone, Default)]
pub struct TapNoticeLedger { /* one slot: (uid, record) */ }
impl TapNoticeLedger {
    pub const fn new() -> Self;
    /// One accepted tap unlock of `uid` by `device` at `now_unix_ms`. `sequence` saturates.
    /// Another UID than the stored one replaces the slot and starts at 1 (one owner account).
    pub fn record(&mut self, uid: u32, device: &DeviceId, now_unix_ms: u64);
    /// The record of `uid`; the neutral record (all zero) for any other UID.
    pub fn view(&self, uid: u32) -> TapNoticeRecord;
}
/// First four bytes of the device id, big endian (the 8 hex digits the daemon logs).
pub fn phone_fingerprint(device: &DeviceId) -> u32;
```

One slot, no history: memory is constant. No clock, no I/O, no logging (PXY13 holds).

### 4.2 Board and desk: `crates/daemon/src/proximity/tap_notice.rs` (new, pattern of `SonarBoard`)

```rust
pub const TAP_NOTICE_MAX_REQUESTS_PER_SEC: u32 = 2;
pub const TAP_NOTICE_RATE_WINDOW_NS: u64 = 1_000_000_000;
pub const TAP_NOTICE_MAX_TRACKED_UIDS: usize = 16;

#[derive(Debug, Clone, Default)]
pub struct TapNoticeBoard { /* Arc<std::sync::Mutex<TapNoticeLedger>> */ }
impl TapNoticeBoard {
    pub fn new() -> Self;
    pub fn record(&self, uid: u32, device: &DeviceId, now_unix_ms: u64); // poisoned lock: nothing
    pub fn view(&self, uid: u32) -> TapNoticeRecord;                     // poisoned lock: neutral
}

/// Dispatcher side: the board and the per-peer-UID quota. Exists only when tap unlock is on.
#[derive(Debug)]
pub struct TapNoticeDesk { /* board, tokio::sync::Mutex<RateLimiter> */ }
impl TapNoticeDesk {
    pub fn new(board: TapNoticeBoard) -> Self;
    /// `None` beyond the quota of `peer_uid`; otherwise the record of `uid_hint`.
    pub async fn read(&self, peer_uid: u32, uid_hint: u32, now_ns: u64) -> Option<TapNoticeRecord>;
}
```

### 4.3 Driver (`TapUnlockDriver`)

- New field `notice: Option<TapNoticeBoard>` (`None` from `from_settings`, whose signature does
  not change) and `#[must_use] pub fn with_notice_board(self, board: TapNoticeBoard) -> Self`.
- After the single bounded `self.sessions.unlock(` call: on `Ok(())`, and on
  `Err(LockFailure::Timeout)` (logind may have executed the call; the rule of an unconfirmed
  remote unlock, GitHub #612), the driver records `(candidate.uid, grant.device(), now_unix_ms)`.
  `Unavailable` and `Refused` record nothing. Every refusal before the call records nothing
  (`account_refused` and `session_changed` after a grant included).
- Recording is one `std` mutex, no await, after the unlock call returned: it cannot delay or
  change the decision. `TapStep` values are unchanged.
- `now_unix_ms` is the time the step started: the recorded time can precede the unlock by the
  bounded calls of the step (about 8 s at most).

### 4.4 Dispatcher

- New field `tap_notice: Option<TapNoticeDesk>` (`None` in both constructors) and
  `#[must_use] pub fn with_tap_notice_board(self, board: TapNoticeBoard) -> Self`.
- New step next to the `RemoteUnlockPermit` step (after wire validation and the `SO_PEERCRED`
  check, before the local-session policy, the preview step and the pipeline):

| Condition | Answer |
|---|---|
| no desk (tap unlock off, the default) | `Response` `Deny` / `PolicyRefused`; no state read |
| monotonic clock failure | `Response` `Unavailable` / `InternalError` |
| beyond the quota of the peer UID | `Response` `ProtocolError` / `RateLimited` |
| otherwise | `TapUnlockNoticeResponse` of `uid_hint` (neutral for a UID without a tap unlock) |

  An unprivileged peer asking for another UID is refused earlier by the existing rule
  (`ProtocolError` / `UidMismatch`). Never `Allow`. Read-only: no attempt, no camera wake, no
  inference, no unlock, no session lookup. Logged at `debug` only.

### 4.5 Wiring (`crates/daemon/src/main.rs`)

`let tap_notice = proximity_settings.tap_unlock.then(TapNoticeBoard::new);` handed to
`dispatcher_builder.with_tap_notice_board` and to the driver built by
`TapUnlockDriver::from_settings(...)` through `with_notice_board`. With `tap_unlock = false`
neither exists.

## 5. `soos-remote`

### 5.1 Pure part: `soos-push-core`, private module `tap_notice` re-exported from the crate root

```rust
// crates/push-core/src/lib.rs
mod tap_notice;
pub use tap_notice::{
    tap_activity_payload, tap_activity_payload_stamped, TapNoticePoll, TapNoticeReading,
    TapNoticeStep, TapNoticeWatch, TapUnlockNotice,
};
pub const TAP_NOTICE_POLL_INTERVAL_MS: u64 = 5_000;       // while the daemon serves the kind
pub const TAP_NOTICE_IDLE_POLL_INTERVAL_MS: u64 = 60_000; // refused, never served, or no answer any more
pub const TAP_NOTICE_FAST_RETRIES: u32 = 12;              // failed polls in a row retried at 5 s

// crates/push-core/src/tap_notice.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TapUnlockNotice { pub unlocks: u32, pub last_unix_ms: u64, pub phone: u32 }
impl TapUnlockNotice {
    pub fn merge(older: &Self, newer: &Self) -> Self; // counts saturate; time and phone of the newer non-empty one
    pub const fn is_empty(&self) -> bool;             // unlocks == 0
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TapNoticeReading { pub sequence: u64, pub last_unix_ms: u64, pub phone: u32 }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapNoticePoll { Served(TapNoticeReading), NotServed, Failed }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TapNoticeStep { pub notice: Option<TapUnlockNotice>, pub next_poll_ms: u64 }
#[derive(Debug, Clone)]
pub struct TapNoticeWatch { /* started_unix_ms, seen, serving, failures */ }
impl TapNoticeWatch {
    pub const fn new(started_unix_ms: u64) -> Self;
    pub fn observe(&mut self, poll: TapNoticePoll) -> TapNoticeStep;
}
```

`TapNoticeWatch::observe`:

| Input | Notice | Next poll |
|---|---|---|
| `NotServed` (a bound refusal of the daemon) | none; the last reading is kept | idle interval |
| `Failed` (no usable answer) after a served poll, at most 12 in a row | none; the last reading is kept | poll interval |
| `Failed` otherwise (never served, after a refusal, retries spent) | none; the last reading is kept | idle interval |
| first `Served` reading, `sequence == 0` or `last_unix_ms < started_unix_ms` | none (baseline: it may have been reported by a previous run) | poll interval |
| first `Served` reading, `sequence > 0` and `last_unix_ms >= started_unix_ms` | 1 unlock | poll interval |
| `sequence` grew | the difference (saturated to `u32`) | poll interval |
| `sequence` shrank, or equal with another time or phone (the daemon restarted) | `sequence` unlocks (none when 0) | poll interval |
| unchanged | none | poll interval |

Payload: the existing activity notice (`kind: "activity"`, tag `soos-activity`, topic
`soosactivity`, no event time in `notification`), extended only when the tap part is not empty:

- Sentence, placed after the intruder alarm sentences and before the Funnel sentences:
  `PC unlocked by a tap on the paired phone {phone:08x} at {utc_minute_label}` for one,
  `{n} tap unlocks from the paired phone {phone:08x}, the last at {utc_minute_label}` for more.
  Generic previews keep "Update from your PC — Open soos for details".
- `soos` object: `tap_unlocks` (number), `tap_last_unix_ms` (number), `tap_phone` (8 lowercase
  hex digits).
- With an empty tap part the bytes equal `activity_payload_with` / `activity_payload_stamped`.
- **Size** (measured, test PTN9). The tap part adds at most 182 bytes. A stamped activity notice
  without it is at most 711 bytes plus the host name; with it, 893. `MAX_PUSH_PLAINTEXT_BYTES`
  is 1024 and a host name is at most 253 bytes. For a host of at most 131 bytes the payload
  always fits, even with every count saturated. For the longest valid host it fits while every
  count of the merged notice is below 100 (1022 bytes at 99). Beyond that a tap unlock never
  costs the other parts (candid review finding 5): the builder leaves the tap sentence out (the
  three fields stay) and, when even that does not fit, the whole tap part, which gives the bytes
  of the activity notice of before; only what does not fit without a tap part is
  `WebPushError::PlaintextTooLarge`. Nothing is ever truncated.
  Counts of one notice stay far below 100 in practice: a notice is sent at most 60 s after its
  first event, and a tap or remote unlock is accepted at most every 2 s (30 per minute).

### 5.2 Effectful part: `crates/remote/src/tap_notice.rs` (new)

```rust
pub const TAP_NOTICE_CONNECT_TIMEOUT_MS: u64 = 250; // crates/remote/src/lib.rs
pub const TAP_NOTICE_IO_TIMEOUT_MS: u64 = 500;      // crates/remote/src/lib.rs

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TapNoticeError { Io, Protocol }
pub trait TapNoticeSource: Send + Sync {
    fn poll(&self) -> Pin<Box<dyn Future<Output = Result<TapNoticePoll, TapNoticeError>> + Send + '_>>;
}
pub struct DaemonTapNoticeClient { /* socket_path, uid, expected_daemon_uid = 0, random */ }
pub(crate) async fn run_tap_notice(source: Arc<dyn TapNoticeSource>, push: Arc<PushRuntime>, started_unix_ms: u64);
```

- `DaemonTapNoticeClient::poll`: **one connection per poll, closed as soon as the answer is
  read**, of kind `TapUnlockNotice` (peer must be root, connect and I/O bounded). A current
  `TapUnlockNoticeResponse` bound to the request is `Served`; a fresh bound `Response` (any
  verdict) is `NotServed`; anything else is an error. `daemon_request.rs` gains a raw exchange
  that returns the frame and the request id; `send` keeps its behaviour.
- `run_tap_notice`: poll, `TapNoticeWatch::observe` (an error is `Failed`),
  `PushRuntime::note_tap_unlock` for a notice, sleep `next_poll_ms`. No logging. It never calls
  logind and has no unlock capability.
- `ServerState::with_tap_notice(source)`; `serve` starts the task only when a source is wired
  **and** push is active. The task joins the `supervised` set like the push dispatcher (it never
  ends `serve` on its own; a panic is `TaskPanicked`). `main.rs` always wires the daemon client.
- `PushRuntime`: the pending activity tuple gains the tap part; it is sent with the activity
  notice schedule (first at once, then one per `ACTIVITY_PUSH_MIN_INTERVAL_MS`, merged, one
  attempt per device, outside the alert budget). Dropped while push is not active.

Every subscribed device receives it, the paired phone included when it is subscribed: no link
exists between a BLE pairing and a push subscription.

### 5.3 Existing contracts the placement must keep (none is edited)

- **SPL20** (`crate_split_contract::test_spl20_push_core_owns_the_tokio_free_push_domain`): the
  top-level `pub` items of `crates/push-core/src/push.rs` are a closed list of 45 names and the
  crate has exactly the public modules `offline` and `push`. Hence a private module re-exported
  from the crate root, and only `pub(crate)` additions in `push.rs`. The same test forbids, in
  the code of every file under `crates/push-core/src`: `tracing`, `tokio`, `std::process`,
  `Command::new(`, `zbus`, `soos_remote`, `UnixStream`, `UnixListener`, `spawn`, `SystemTime`,
  `Instant`; and it pins the crate's dependency list.
- **LOC-S5** (`remote_locate_contract`): no `Fix`, `latitude`, `longitude` or `locate` in the
  code of `crates/push-core/src`.
- **RMC-S4**: the `soos-*` dependencies of `soos-remote` are a closed list (no new crate).
- **PXY13, PXY14**: `soos-proximity` stays `std` only without a banned token, and `soos-remote`
  must not depend on it (the companion takes plain integers from the wire answer).
- **PXY21**: no log in `crates/daemon/src/proximity` may carry an address, an RSSI value or a
  key; the new modules log nothing.
- **PTU22**: one `self.sessions.unlock(` call site with `bounded(` within the 120 characters
  before it; no `unwrap()` or `expect(` in the driver; `TapUnlockDriver::from_settings(` in
  `main.rs`.
- **HWK45**: the text of the permit call in `unlock_permit.rs` and `unlock_flow` is unchanged.
- The clock rule of the pure crates: the watch and the ledger take times from their callers.

## 6. Bounds

| What | Bound |
|---|---|
| Answer payload | 58 bytes |
| Daemon quota | 2 requests per second per peer UID, 16 tracked UIDs |
| Daemon state | one record |
| Connections | one per poll, a few milliseconds, out of the 2 the daemon admits per account (`DEFAULT_MAX_CONNECTIONS_PER_UID`); a facial `Auth` of the same account keeps its reserved extra connection |
| `soos-remote` polls | one per 5 s when served, one per 60 s otherwise; a failed poll after a served one is retried at 5 s at most 12 times in a row; connect 250 ms, I/O 500 ms |
| Notices | the activity schedule: at most one per 60 s per device |

## 7. Residuals (documented, not solved)

- The notice is best effort. It leaves up to 5 s after the unlock (longer after failed polls),
  with one attempt per device and no retry; a device that is offline longer than the push
  service keeps the message does not get it.
- A tap unlock that happens while `soos-remote` is not running, or before its first served poll
  after it started later than the unlock, is not notified (no persisted cursor). The same holds
  if the unlocked session stops `soos-remote` before its next poll.
- While both connection slots of the account are in use (for example a lock-screen bridge and a
  camera view), polls fail and the notice waits for a free slot. Such a poll is admitted on the
  extra connection the daemon reserves for one facial `Auth` of the account and closed there
  without an answer (the existing rule for a non-`Auth` message); a facial `Auth` of the same
  account that starts in those few milliseconds is refused and falls back to the password. The
  other non-`Auth` clients of the account already behave this way.
- Another process of the owner's UID can spend the quota of 2 answers per second; the polls of
  `soos-remote` are then refused and the notice waits.
- If the PC clock is stepped back between the service start and a tap unlock, a first reading
  can look older than the start and is then taken as the baseline (no notice).
- After the daemon restarts, a new count is derived from the new `sequence`; a restart between
  two polls can under-count merged unlocks, never drop the notice.
- A timed-out `UnlockSession` is notified although the session may still be locked.
- The displayed time is the start of the daemon step that accepted the tap, up to about 8 s
  before the unlock itself.
- Any process of the owner's UID can read the owner's record (time, count, fingerprint).

## 8. Test hooks

- `TapNoticeBoard` is public: a daemon test records and reads without a driver.
- `TapUnlockDriver::with_notice_board`. The phone and logind doubles of
  `proximity_tap_unlock_tests.rs` are private to that file, so the new daemon suite carries its
  own copies (`PhoneGatt`, and a `Seat` whose `unlock` answers a scripted `LockFailure` and
  records what the board showed when it was called).
- `TapNoticeSource` is the seam of `soos-remote`; `DaemonTapNoticeClient::with_expected_daemon_uid`
  as for the unlock permit client.
- Existing test files edited: one `mod` line in each of `crates/daemon/tests/it/main.rs`,
  `crates/proximity/tests/it/main.rs` and `crates/remote/tests/it/main.rs`, and the module
  registration in `tests/invariants/src/lib.rs`. No existing test or pin changes.

## 9. Acceptance mapping (matrix PTN)

| Row | Criterion | Test |
|---|---|---|
| PTN1 | Kind 7, payload bound 58 and tight, earlier indices unchanged | `crates/protocol/tests/tap_unlock_notice_tests.rs` |
| PTN2 | Exclusive with `Response`, lock-state and status answers; truncated and trailing refused | same |
| PTN3 | Ledger: count, newest time and fingerprint; other UID neutral; one slot | `crates/proximity/tests/it/tap_notice_tests.rs` |
| PTN4 | Tap off: fixed `Deny`/`PolicyRefused`; a board that is not wired is never read | `crates/daemon/tests/it/tap_unlock_notice_tests.rs` |
| PTN5 | Tap on: neutral, then the record; bound to the request; own UID only | same |
| PTN6 | Quota per peer UID; a failing clock never serves the record | same |
| PTN7 | Driver records one notice on unlock, written after the call returned (the double sees the neutral record during the call), and on a timeout; `Refused` and `Unavailable`, a forged signature, `account_refused` and `session_changed` record nothing; a duplicate adds nothing; nothing without a board | same |
| PTN8 | Watch, as sequences: the same reading again gives nothing; `last_unix_ms == started_unix_ms` on a first reading notifies; growth, restart, saturation, clock step; the cadence after a refusal and after failures | `crates/remote/tests/it/tap_notice_tests.rs` |
| PTN9 | Payload texts, keys, generic previews; bytes unchanged with an empty tap part; the size limit of 5.1 with a `MAX_HOST_LEN` host | same |
| PTN10 | Client: served, not served, non-root peer, silent daemon, unbound answer; the connection is closed once the answer is read | same |
| PTN11 | Server: an unchanged reading polled several times sends one push; merged later unlocks; idle cadence when not served; quick retries then idle after errors; nothing without push | same |
| PTN12 | Static shape: step order, handler never `Allow`, one record call site after the unlock, wiring, no log in the new modules | `tests/invariants/src/tap_unlock_notice_contract.rs` |
| PTN13 | Placement: private module, crate-private hook, no new `soos-*` dependency; exact fields | same |
| PTN14 | Docs, ADR 2026-12-19 item (14), ADR 2026-11-20 amendment, matrix rows, walkthrough 470 | same |

## 10. Documentation and ADR

`Docs/PROXIMITY_TAP_UNLOCK.md` (§2 "Logs and audit" and a new "Activity notice", §6),
`Docs/IPC_PROTOCOL.md` (index row, kind table, new section), `Docs/DAEMON.md` §3,
`Docs/REMOTE_COMPANION.md` section 2d, `Docs/PROXIMITY_CRATE.md`, `Docs/PUSH_CORE_CRATE.md`,
`AI/DECISIONS.md`: item (14) of ADR 2026-12-19, and an amendment of ADR 2026-11-20 item (3)
(the activity notice gains a part that carries a time and a fingerprint; the parts defined there
stay counts only). `AI/VERIFICATION_MATRIX.md`, walkthrough 470.
Crate sizes after the change stay below 20,000 lines (`daemon` 18,762, `remote` about 17,660).
