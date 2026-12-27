# Architect Spec: P2 "Activity" of the phone page (GitHub #921, umbrella #904)

Date: 2026-12-26. Base: `feat/remote-interface-rework` at `ce5d4854` (draft PR #923).
Revision 5: two reviews (section 13), the review of step S1 (section 14), step S2 as built
(section 15), then step S3 as built (section 16).

Amends ADR 2026-10-05 "Remote Companion" item (4) (reading of the lock) and ADR 2026-12-12
(web session on the tailnet). One new ADR: "History of Locks and Unlocks in Memory".

Paths are relative to the repository. Nothing was built or run when this spec was written.

**Status.** S1 (crate `soos-activity`, #1007) and S2 (the question to the daemon, #1011) are on `main`.
S3 (`soos-remote`, #1016) is built on top of them, not on #923: it has no code of the page. S4 to S6 are
not started; S6, the checks on real hardware, is #1030. The owner accepted decision 5 on 2026-12-26. For the other decisions the recommendation applies until the owner says otherwise.

## 1. Goal and scope

A signed-in phone sees since when the PC is open or locked, the opens of the last 24 hours, and
how each one was made **when soos knows it**.

Owner decisions (2026-12-26):

- The history lives in memory only. This feature never writes it to the disk (limits: 2.4).
- Whether a phone may read that lost mode is on (decision D) is open. Nothing here reads or
  states lost mode. One indirect sign remains and is written in 2.4.

### Design in ten lines

1. `soos-remote` reads the lock every 5 s while the switch is on, right after waking, and once for each
   `GET /api/activity`.
2. A new pure crate, `soos-activity`, turns readings into at most 64 locks and unlocks.
3. Only a change of logind `LockedHint` seen by `soos-remote` makes an event. A "yes" of the
   daemon never does: it proves only that a check passed.
4. When `soos-remote` sees an unlock, it asks the daemon **once**: "what was your last yes for my
   account?" There is no second try.
5. The daemon keeps **one slot per account**, in memory, and never serves it after 30 s.
6. Unlocks from the phone are remembered in `soos-remote` itself.
7. A yes carries the time **before** the act. It names an unlock only if it came after the PC was
   seen locked and at most 10 s before the unlock was seen. Otherwise the event says "Unlocked".
8. Any break in watching empties the history and starts a new `watching_since`.
9. The answer needs a web session, on the tailnet too, and never extends that session.
10. The switch is `unlock_history` in `remote.toml`, off by default.

### Left out, on purpose

| Left out | Why |
|---|---|
| Lost mode on the page | Decision D is open |
| "Forget everything?" sheet and its passkey route | It was written for a file. Turning the switch off already erases the memory (decision 2) |
| A `gap` or `unknown` event kind | Replaced by rule 8 |
| A list in the daemon, a setting of the daemon | One question per unlock is enough |
| Any reason for a lock (walk-away, absence, key removed) | A reason could reveal lost mode |
| Feeding the history from the event-stream poller | It saves less than one read per 5 s and would touch RMC11 |
| Notifications of locks and unlocks | Out of the ticket |
| Drawing the open or locked line behind an attempt | Prototype detail, about 1 kB. The thread is true without it |
| A new switch action in the desktop app | The row with its command is enough until D6 of #920 (6.4) |

## 2. What the person sees

### 2.1 Conditions used by the texts

- **timed**: the PC answers, `activity.state === latest.state` and `since_unix_ms` is not null.
- **watched**: the PC answers, both states are equal, `since_unix_ms` is null and
  `watching_since_unix_ms` is not null.
- **recent**: attempts whose `last_unix_ms` is at or after `since_unix_ms`. A group of attempts that
  crosses the limit counts as recent.
- When no row of 2.2 has its condition met, every text of P1 stays exactly as it is.

### 2.2 The answer

| Case | Title / text |
|---|---|
| Locked, timed, recent attempts waiting | "2 attempts, still locked" / "Wrong passwords on the lock screen at 19:12. The PC has been locked since 18:41." The place is the one of the newest record. With older ones: "1 more before that, with sudo." |
| Locked, timed, only older attempts | "1 attempt to look at" / "With sudo at 14:03." |
| Open, timed, every waiting attempt at or before `since` | "2 attempts, then unlocked at 19:20" / "Opened with your face." |
| Open, timed, at least one waiting attempt after `since` | "2 attempts to look at" / place and time, then "The PC is unlocked now." The Annex has no row for this case: a `sudo` mistake on an open PC is not "then unlocked" |
| Locked, timed, nothing waiting | "Nothing to report" / "Locked since 18:41, and nobody typed a wrong password." |
| Locked, **watched**, nothing waiting, `unseenText()` null | "Nothing seen since 18:41" (`watching_since_unix_ms`) / "This PC was not watching before." |
| Open, timed, nothing waiting | "Unlocked since 18:41" or "Unlocked since yesterday" / "Opened with your face.", or the P1 text "No failed password to look at." when the method is not known |
| Nobody signed in, PC silent, history not read | P1 texts. Never "still locked", "Locked since" or "Unlocked since" |

Two guards on these texts:

- "nobody typed a wrong password" needs alerts `active`, the lock screen monitored, `since` less than
  24 h old, and **no acknowledged record** at or after `since`. Otherwise: "Locked since 18:41. No
  failed password to look at."
- When `unseenText()` is not null, its sentence is kept. "Nothing to report" is then never written.

### 2.3 The thread

- **One line per open period.**
  - Title: "Unlocked" plus "with your face", "when you arrived", "by tapping the paired phone",
    "with a security key", "with a USB stick", "from a phone" or "from a phone, over the Internet".
    Plain "Unlocked" when the method is null or a word the page does not know.
  - Under it: "Until 17:06, 4 h 22 min", or "42 min so far" / "just now" for the present one.
- **One line "Locked" for the present state only.** Past locked periods have no line.
- While the PC is silent and the page stays visible, the list stays, but the newest line shows its
  start time only, without "so far".
- **After the oldest opening**, only when the answer holds 64 events: "Older ones are not kept."
- **Last line**: "soos keeps the time, the place and the count, never what was typed. Any program of
  your account can change the locks and unlocks shown here."
- The page never says "with your password" and never comments on a missing method.

One note under the thread, by state of the history:

| History | Note |
|---|---|
| Read, `watching_since` less than 24 h old, PC open or locked | "This PC has been watching since 19:05; nothing is known before." |
| `disabled` | "Who opened the PC is not remembered. See `unlock_history` in `remote.toml`." This stays true whether or not the row of the desktop app exists |
| Session needed and absent, or refused with `403` | "Sign in to see who opened the PC" and a button |
| `503`, or no answer | "Locks and unlocks cannot be read right now." |
| Still on its way | none |
| No `rp_id` (`session_required` is false) | none: the page of P1 |

"Nothing was recorded lately." is written only when the attempts and the offline periods were read
**and** the history was answered with `200`, or when the PC has no `rp_id`.

### 2.4 Known limits, to be written in the ADR and in `Docs/REMOTE_COMPANION.md`

**What can be missed**

- Two changes between two readings: 5 s awake, up to 20 s when readings fail.
- The history of the day, after a sleep with the PC open before and after it (3.3).
- The oldest events beyond 64, so more than 32 openings in 24 h (2.3 says it on the page).
- Desktops whose locker never sets `LockedHint` (plain `swaylock` or `hyprlock` without the documented
  wrapper) never show an event. The page keeps the P1 texts and claims nothing.
- The history is empty after a logout (no linger), an update, a crash, or a restart of `soos-remote`
  that follows a change of `remote.toml`.
- A text console login of the same account becomes the selected session (`select_session` prefers the
  active one). It empties the history, and so does its end. The note "watching since" shows it.

**What can be wrong**

- `LockedHint` can be changed by any program of the account. The history is information, never proof.
- A yes that opened nothing, or that opened the PC before a new lock that no reading saw, can name an unlock
  made next with a typed password. The bound is **10 s**, sleep included, not less. It also holds for PAM services outside the elevation list, such as
  `doas`, `login` or `sshd`.

**What "in memory only" means**

- This feature writes nothing itself. The system journal already holds dated lines for an arrival, an
  accepted tap and an unlock from the phone. That does not change.
- When the account already uses both its connections to the daemon (camera view plus another client), the
  question is refused and the daemon writes its usual line, "Non-Auth message on the auth-reserved connection",
  at that time. When the reserved connection is taken too, the line is "Connection limit reached".
- A hibernation image contains the memory of `soos-remote` and of the daemon. `MemorySwapMax=0` works
  only when the memory controller is delegated to the user manager. The advice is the one of the camera
  view: encrypted swap, or no hibernation.
- The size of the encrypted answer grows with the number of events.

**What the session does not hide**

- On the tailnet, `/api/status` and `/api/events` need no session. An allowed login can watch them live
  and build its own list. Other accounts of the PC can read `LockedHint` from logind. Both exist today.
- A page that stays visible keeps what it already read until its next request is refused.
- While lost mode is on, the daemon refuses faces, keys, taps and arrivals, so new unlocks lose their
  method. A signed-in phone can **suspect** lost mode from this. It is no proof: a covered camera or a
  stopped daemon looks the same. The owner must know this when deciding D.

## 3. Crate `soos-activity` (`crates/activity`)

Pure, `std` only, no dependency, `#![forbid(unsafe_code)]`, no clock, no log, no panic path.
Target: under 350 lines in `src/`.

### 3.1 Types

```rust
/// Events kept; the oldest leaves first.
pub const MAX_EVENTS: usize = 64;
/// An open or locked period leaves once it ended this long ago.
pub const RETENTION_MS: u64 = 86_400_000;
/// Time between two readings.
pub const READ_INTERVAL_MS: u64 = 5_000;
/// Longest awake time between two good readings; beyond it the watch was broken.
pub const WATCH_GAP_MAX_MS: u64 = 20_000;
/// Difference between the two clocks that says the PC slept.
pub const SLEEP_MIN_MS: u64 = 1_000;
/// Longest delay between a yes and the change of `LockedHint`
/// (same value as `UNLOCK_CONFIRM_TIMEOUT_MS` of `soos-presence-core`).
pub const CONFIRM_MS: u64 = 5_000;
/// Oldest yes that can name an unlock, counted from the reading that saw it.
pub const GRANT_AGE_MAX_MS: u64 = CONFIRM_MS + READ_INTERVAL_MS;

/// CLOCK_BOOTTIME and CLOCK_MONOTONIC, taken when the reading ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample { pub boot_ms: u64, pub mono_ms: u64 }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method { Face, Arrival, Tap, SecurityKey, UsbStick, Phone, PhoneInternet }
impl Method {
    /// "face", "arrival", "tap", "security_key", "usb_stick", "phone", "phone_internet"
    pub const fn word(self) -> &'static str;
}

/// One good reading. The id is at most 64 bytes (`MAX_SESSION_ID_LEN`, checked by the caller).
pub enum Seen<'a> { Locked(&'a str), Unlocked(&'a str), NoSession }

/// `boot_ms` is read before the act, never after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grant { pub method: Method, pub boot_ms: u64 }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State { Locked, Unlocked, NoSession }

#[derive(Clone, Copy)] // no Debug: it says when a person was in front of the PC
pub struct EventView { pub locked: bool, pub unix_ms: u64, pub method: Option<Method> }

pub struct View {
    pub state: State,
    pub since_unix_ms: Option<u64>,          // time of the newest event
    pub watching_since_unix_ms: Option<u64>, // None only with NoSession
    pub events: Vec<EventView>,              // newest first, at most MAX_EVENTS
}

#[derive(Default)]
pub struct History { /* private; no Debug */ }
impl History {
    pub fn observe(&mut self, at: Sample, seen: Seen<'_>);
    /// An unlock made by soos-remote itself. Names the newest unlock when that one has no method
    /// and the yes is in its window; otherwise waits for the next reading.
    pub fn note_own(&mut self, grant: Grant);
    /// True once per unlock without a method. The question counts as used from this call on.
    pub fn take_question(&mut self) -> bool;
    /// The daemon's answer for the newest unlock. Ignored when it has a method by now.
    pub fn answer(&mut self, grant: Grant);
    pub fn view(&self, boot_ms: u64, unix_ms: u64) -> View;
}
```

### 3.2 Rules

1. **First reading.** Stores the state and `watching_since`. It makes no event, because nobody saw the
   change.
2. **Date of a lock**: the last reading that still said "unlocked". So an attempt typed in the first
   seconds of a lock counts as made since the lock.
3. **Date of an unlock**: `max(time of the joined yes, last locked reading)`. Without a yes: the reading
   that saw it. An unlock is never dated before a reading that still saw the PC locked.
4. Dates never go backwards: each is at least the date of the event before.
5. **Join.** Call `F` the first reading that saw the PC locked, `S` the reading that saw it open and `G`
   the time of the yes. The yes names the unlock only if `G > F`, `G <= S` and
   `S - G <= GRANT_AGE_MAX_MS`, all on the boot clock.
   - `G > F` stops a yes given before the lock, and a yes already used for the unlock before.
   - The age limit stops a yes from before a sleep of more than 10 s, and one that the locker ignored longer
     ago than that.
   - A very quick unlock right after a lock can lose its method. "Unlocked" stays true.
   - An own yes known by then is tried first. The daemon is asked only without one.
   - `observe` drops an own yes older than `GRANT_AGE_MAX_MS`.
   - The window is kept with the newest unlock, for a yes that is published after the reading.
6. **Events alternate** locked and unlocked, and the newest one is always the present state. So `since`
   is the time of `events[0]`, and is null exactly when `events` is empty.
7. **Retention.** An event leaves when the event after it is older than 24 h. The newest event never
   leaves. More than 64: the oldest leaves.
8. **Times are stored on the boot clock** and converted at each view: `unix_ms - (boot_ms - at)`,
   saturating.

### 3.3 Special cases

| Case | Result |
|---|---|
| Clock of the PC changed | All times move together with the new clock. Their order against past attempts, which keep the old clock, can be wrong until those attempts leave (24 h) |
| Sleep, locked before and after | Still one period. The monotonic clock stops, so the watch is not broken |
| Sleep (the clocks differ by more than 1 s), open before and after | Empties the history. Many PCs lock for a sleep, and one opened just after waking would look open all night |
| Sleep, another state after | "Locked" is dated before the sleep, "unlocked" after it. A yes from before a sleep of more than 10 s is too old to name it |
| Restart of `soos-remote` | Empty, new `watching_since` |
| Missed readings, 20 s or less since the last good one | Nothing changes. The age limit of a yes does not grow |
| More than 20 s awake without a good reading, or the monotonic clock going back | The next good reading empties the history |
| Nobody signed in | Empties the history. State `NoSession`, both times null |
| Another session id selected (new login, text console of the same account) | Empties the history. `select_session` keeps its rule |
| Another person's session in front | The owner's session stays selected: no effect |

## 4. Where each event and method comes from

### 4.1 Sources

| Method | Known by | Time of the yes | Published when |
|---|---|---|---|
| `face` | daemon, PAM path | just before the answer is written | after `write_response` succeeded |
| `security_key`, `usb_stick` | daemon, `KeyUnlock::run` | the same | the same |
| `arrival` | daemon, presence worker | the existing `unlock_boot_ns`, read just before the call | after `UnlockSession` returned `Ok(())` |
| `tap` | daemon, tap driver | read just before the call | after `UnlockSession` returned `Ok` or timed out |
| `phone`, `phone_internet` | `soos-remote`, `unlock_flow` | read where `sent` is set | after `Ok` or a timeout (both `202` answers). `PathClass` gives the word |
| anything else, a password included | nobody for certain | none | never. The event has `method: null` |

- **Time before, publication after.** A call that times out can return 2 or 3 s after the screen opened.
  Dated after the call, the true yes would fall outside its window.
- **Recording after the write matters.** If PAM gave up, the write fails on the closed socket and nothing
  is recorded. The password typed next is then not called a face.
- **Order of the factor.** If the key relay ran, only the factor that it returned counts, and nothing is
  recorded when it returned none. `face_outcome` is used only when no relay ran, because it reads every
  `Allow` as a face. With `key_and_face` the word is the key or the stick, which decided last.
- A permit given to `soos-remote` is not an unlock and is never recorded.
- A `PasswordSucceeded` event is never used: it proves "a credential that is not soos", not a password.

### 4.2 Lock screen or `sudo`

- The daemon records only when `!soos_protocol::service::is_elevation_service(&req.service)`. This
  reuses an existing function: no new list of lockers to keep up to date.
- The join does the rest. Without a change of `LockedHint` in the window, the slot names nothing. That
  covers `soos-admin test-pam` and logins.
- The remaining limit is the 10 s case of 2.4.

### 4.3 Not proven

On GNOME, whether the unlock worker runs in the scope of the session, so whether the daemon gives a face
yes there at all, needs real hardware (`tests/physical/screensaver_test.md` §3.3). If it does not, the
page says "Unlocked". That is true either way.

## 5. Protocol addition

A truthful design needs one request. Without it, only unlocks from the phone would have a method. The
journal and a file under `/run/soos` were already rejected in ADR 2026-12-19 item (15).

### 5.1 `crates/protocol/src/types.rs`

```rust
RequestKind::LastUnlock = 10 // appended; CURRENT_VERSION stays 1

/// First varint byte above 0x7F, so no `Response` decodes as this answer, nor the reverse.
pub const LAST_UNLOCK_MARKER: u16 = 0x4C55;
pub const LAST_UNLOCK_RESPONSE_MAX_PAYLOAD: usize = 48; // 1 + 32 + 3 + 1 + 1 + 10

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnlockMethod { Face, Arrival, Tap, SecurityKey, UsbStick } // 0..=4

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnlockGrant { pub method: UnlockMethod, pub boot_ms: u64 } // CLOCK_BOOTTIME

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastUnlockResponse {
    pub version: u8,
    pub request_id: RequestId,
    pub marker: u16,
    pub grant: Option<UnlockGrant>,
}
// is_current(): version and marker; matches_request(): as the other answers.
```

`LostModeSignResponse` carries its marker at the same place, so `is_current()` of both must be checked
before use. ACT8 tests it.

### 5.2 Daemon side

The table is pure, so it goes in `soos-admission` (`crates/admission/src/unlock_grants.rs`). That crate
already depends on `soos-protocol`, and no dependency list changes. No log, no clock inside.

```rust
/// A yes older than this is never served.
pub const GRANT_TTL_MS: u64 = 30_000;
/// Accounts remembered; the oldest slot leaves.
pub const GRANT_MAX_ACCOUNTS: usize = 16;

#[derive(Clone, Default)]
pub struct UnlockGrants { /* Arc<Mutex<BTreeMap<u32, UnlockGrant>>> */ }
impl UnlockGrants {
    pub fn record(&self, uid: u32, method: UnlockMethod, boot_ns: u64);
    /// None when absent, expired or on a poisoned lock. Drops what expired.
    pub fn view(&self, uid: u32, now_boot_ns: u64) -> Option<UnlockGrant>;
}
```

`crates/daemon` keeps only the wiring:

- **One record site in `handle_connection`** for face, key and stick: boot clock read before
  `write_response`, record after it returned `Ok`. A failed clock records nothing.
  - `ProcessedOutput` gains `session_uid: Option<u32>`: set for an `Auth` request with a service that is
    not elevation. The method follows the order of 4.1.
- `KeyUnlock::run` takes `opened_by: &mut Option<UnlockMethod>` and writes the factor there, on `Allow` only.
- One record line in the presence worker and one in the tap driver. In the driver it comes after the
  existing `board.record(` line, under the name `grants`, so PTN12 to PTN14 stay true.
- **Handler `handle_last_unlock`**: after `SO_PEERCRED`, before `.authorize_auth(`, next to
  `LostModeSign`, under the same `lock_state_limiter`. Beyond the quota: `ProtocolError/RateLimited`.
- The handler reads neither the lost-mode latch nor the key mode, and never answers `Verdict::Allow`.
- Who may ask: the existing rule. An account for itself, root for any.
- The clock is the existing `boot_clock_fn` seam of the dispatcher.

### 5.3 Compatibility, and no trace of unlocks in the journal

A daemon that does not know kind 10 closes the connection and logs a dated `warn!`. Asked at each unlock,
it would write the time of every unlock to the journal, against the decision of the owner. So:

- `soos-remote` starts with "the daemon does not answer this question" and sends **one probe** when the
  history starts. The answer of a probe is thrown away.
- Only after a valid answer is the question asked at an unlock.
- `ExchangeError::Closed` at any time puts it back to "does not answer".
- In that state, the periodic task sends one probe every 10 minutes (`GRANT_PROBE_MS = 600_000`), a time
  that no unlock decides. `GET /api/activity` never sends a probe.
- The question counts as used before the exchange starts, so a request that is cut never asks again.

| Pair | Result |
|---|---|
| Old daemon, new `soos-remote` | "Unlocked" without a method. One line per 10 minutes in the journal, never one per unlock |
| New daemon, old `soos-remote` | The request is never sent |
| Current daemon, no connection left for the account | No method for this unlock, one journal line (2.4), then a pause until the next probe. No pause when the reserved connection is taken too: the client cannot tell this from an absent daemon, so the next unlock may leave a line as well |
| `pam_soos.so` | No change |

### 5.4 Latency of authentication

Before the answer is written: one clock read. After it: one short mutex, no await. PAM never waits for
the record.

### 5.5 Size of the daemon

`crates/daemon/src` had 19,730 lines and the BL7 limit is 20,000. With the table in `soos-admission`, this
step adds 132 lines: 19,862. **Rule:** if the finished step passes 19,950 lines, an
extraction PR comes first. Tests go to `crates/daemon/tests/it`, never into `src/`.

## 6. `soos-remote`

### 6.1 Modules

- `crates/remote/src/unlock_grant.rs`: `UnlockGrantSource` (test seam) and the daemon client on
  `DaemonRequest::exchange`, on the model of `tap_notice.rs`. Root peer only, 250 ms to connect, 500 ms
  to read (the existing `TAP_NOTICE_*` constants). It names no logind item.
- `crates/remote/src/unlock_history.rs`: what needs no `Shared`: the `History` in a `std::sync::Mutex`,
  never held over an await, the state of 5.3, and the JSON view. The name avoids the existing "activity
  notices" of Web Push.
- `crates/remote/src/server/activity_handlers.rs`: the periodic task, `tick()` and the route. They are in
  a child module of `server` because `fresh_read` is private to `Shared`, like the ring handlers.
- **`tick()`**, one at a time behind a Tokio mutex:
  1. `fresh_read`, then a `ClockSample` from the existing `OfflineClock` seam.
  2. `select_session`, then `observe`.
  3. If `take_question()` and the daemon answers this question: one exchange, then `answer`.
- **`unlock_flow`**: reads the boot clock where it sets `sent`, keeps it in an atomic beside `sent`, and
  calls `note_own` at `Ok`, at the timeout of the call and at the deadline of the flow. It touches only
  the first mutex, so it can never miss its 2 s deadline because of a reading.

### 6.2 The slow reading and its cost

- The task is spawned in the supervised set only when the switch is on, on the model of the offline
  watcher. The interval is `READ_INTERVAL_MS`.
- With the switch off there is no task, no bus traffic and no probe, so RMC11 and its poller test stay
  word for word.
- Cost per reading: one `ListSessions` and one `GetAll` per own session, about 2 to 4 bus calls, 17,280
  readings a day. No camera, no disk, no network. Memory: under 5 KiB.
- Nothing runs while the PC sleeps. It also reads once right after waking, so that a PC still locked then
  keeps its history. Without that reading, a face at the first second would empty it. The pause between two
  readings is a kernel timer on `CLOCK_BOOTTIME`, which goes on during a sleep: after a sleep longer than
  the pause it fires at once. (Revision 5: this replaces the logind signal `PrepareForSleep`. No signal
  match, no bus connection that stays open, no text to parse.)
- **Measured on 2026-12-26** (walkthrough 497): 64 ms over 10 minutes with no page open, for the service and
  `systemd-logind` together, switch on compared with switch off. The ticket asks for "no measurable processor use
  over 10 minutes"; here that means under 600 ms, 0.1 % of one core.

### 6.3 Route `GET /api/activity`

```json
{
  "state": "unlocked",
  "since_unix_ms": 1798300860000,
  "watching_since_unix_ms": 1798272000000,
  "events": [
    { "kind": "unlocked", "unix_ms": 1798300860000, "method": "face" },
    { "kind": "locked", "unix_ms": 1798297200000, "method": null }
  ]
}
```

- `state`: `disabled`, `locked`, `unlocked` or `no_session`. With `disabled` and `no_session` both times
  are null and `events` is empty.
- Newest first, 64 at most. `method` is a word of 3.1 or null, and always null for `locked`.
- It never carries a session id, account, phone name, score, PAM service, reason of a lock or lost mode.

| Order | Condition | Answer |
|---|---|---|
| 1 | Cross-site read (`check_read_fetch_metadata`) | `403 forbidden` |
| 2 | Funnel, or tailnet with `rp_id`, without a web session (dispatcher) | `403 login_required` |
| 3 | No `rp_id` (handler, because the dispatcher skips this case) | `403 passkeys_not_configured` |
| 4 | Handler sees no web session | `403 login_required` (second lock, never expected) |
| 5 | Switch off | `200`, state `disabled` |
| 6 | The reading fails, or takes over 2,500 ms in all | `503 unavailable` |
| 7 | Otherwise | `200` |

- Another method gives `405`. `HEAD` works as on the other reads.
- Over the Internet it follows the wrong-password alerts: a session is needed, no extra key. It is
  **not** added to `is_funnel_public`.
- **It never extends the session.** The dispatcher validates it with `Touch::Keep` on both paths. The page
  asks by itself when the state changes, so a refresh would keep a forgotten page signed in for 8 hours
  instead of 15 minutes.
- Each request makes one reading, so the answer matches the state just received on the event stream.
- It writes no audit line: a line with a time would copy the history to the journal.

### 6.4 The switch

| Item | Value |
|---|---|
| Key | `unlock_history` in `remote.toml`, boolean, above any table |
| Default | `false` |
| Where the value lives | `ServiceOptions` of `main.rs` and a builder `with_unlock_history(..)` on `ServerState`, like the gates and `locate`. `RemoteConfig` gains no field, so none of its literals in the tests changes |
| Row in the desktop app | "Remember who opened this PC", group Alerts, with its state and its command |
| Without `rp_id` | Treated as off, with one fixed `warn!` at start, not a refusal to start: nobody could read the history |
| Turning it off | `soos-remote` restarts, so its whole history is gone. The daemon slot does not depend on the switch (decision 5) |

- **The slot of the daemon, exactly:** one method and one time per account. It is never given out after
  30 s, but stays in the memory of the daemon until it is read late, replaced by the next yes, or the
  daemon restarts.
- **Who writes the key:** the person, by a command, as for the other `remote.toml` keys that have only a
  row in the catalogue. A switch inside the app comes with D6 of #920. Nothing is added to `RemoteSwitch`,
  `RemoteKeys` or `Feature`.
- `scripts/setup.sh` keeps the value: the key joins `CARRIED_SETTING_KEYS` (not `CARRIED_KEYS`, whose
  exact text is a contract), the parser lists and the boolean case of `carried_value`. Setup never turns
  it on.
- `scripts/install_remote.sh` gets a commented `# unlock_history = false`.
- **Going back to an older version:** `soos-remote` refuses unknown keys (exit 78). The documentation says
  to remove the line first.

## 7. The page

### 7.1 When it asks

One view, `activityView` (null until answered), one flag, `activityDue`, and one number that says which
request is the newest.

- **May it ask?** Only with `access.session === true`, or over the Internet while no `403` was received
  since the last `showApp`. Otherwise nothing is sent.
- **`accept`**, after `answering = true` and before `render(view, true)`: if `changed` or `activityDue`,
  then the flag goes down, `activityView = null` and `fetchActivity()` is called. It is a direct call,
  because `accept` does not run `missed` on the return of a silent PC. The pinned start and end of
  `accept` stay.
- **`activityDue` goes up** in `showApp` (load, return, sign-in, new try), in `onerror` of the event
  stream, and at each status poll of a browser without a stream. So an answer received before an
  interruption never gives a "since", even when the state looks the same.
- At load, the first status asks and the second does not: one request.
- **`fetchActivity`** goes through `getJson(…, fetchActivity)`. An answer that is not the one of the newest
  request, or that arrives signed out, is thrown away.

### 7.2 When it forgets

`forgetActivity()` empties the view, raises the flag, makes the request on its way worthless and draws the
thread again. It is called:

- when the page becomes hidden, and at `pagehide`, as for the position;
- in `showApp` when the state gives no right to ask (session expired or revoked on the tailnet);
- in `forgetAnswers`, at sign-out;
- on a `403`.

### 7.3 Refusals

- **`403`**: `access.session = false`, `fetchActivity` leaves `missed`, `forgetActivity()`,
  `renderFunctions()`, and the line "Sign in to see who opened the PC". It never opens the sign-in screen
  by itself. One refused request, then none.
- **`503` or no answer**: the view becomes "not read", the note of 2.3 is shown and the P1 texts stay. The
  reader stays in `missed` like every other one: asked again with the next status, 15 s at most. This does
  not extend the session (6.3).

### 7.4 Drawing

- `activityLines()` is appended after `.concat(offlineLines())`. Lines carry `data-minutes`, so `scene.js`
  needs no change.
- Use `LABELS.locked` and `LABELS.unlocked`: PHI8 allows the whole strings "Locked" and "Unlocked" once
  each.
- One table of seven endings serves both "Unlocked ..." and "Opened ...".
- "so far" is redrawn from the existing one-second tick, only when the minute changes. No new timer, no
  motion, no new id.
- The sign-in button uses the existing `withSession`.
- Two colour roles: `--open-line` (`#0047BB` light, `#6F9BFF` dark) and `--locked-line` (`#E59BDC`).
  Widths 22 px and 4 px.

### 7.5 Budget of bytes

| | Bytes |
|---|---|
| First load today | 259,933 of 260,000 (67 left) |
| P2, measured on the first draft | +6,222 (app.js 5,480, index.html 333, style.css 409, scene.js 0) |
| Not in the draft: notes of 2.3, minute redraw, attempts after the unlock, acknowledged rule, 7.1 to 7.3 | about +1,300, estimate |
| **Ceiling for P2** | **+7,800** |
| To remove first, in its own commit | at least 7,800 |

- There is no dead code to remove. The room comes from comments: 29,760 bytes in app.js, style.css and
  scene.js.
- Comments that give a security reason stay, or move to `Docs/REMOTE_COMPANION.md`. The marks read by
  contracts stay.
- The limit of 260,000 does not change (decision 4).

## 8. Failures

| Failure | Result |
|---|---|
| logind does not answer | `503`, no event. After 20 s awake the next good reading starts again empty |
| Clock cannot be read | Companion: a failed reading. Daemon: nothing recorded, "nothing" answered |
| Daemon absent, old, busy or over quota | Event without a method |
| Request of the phone cut during the question | This unlock keeps no method. It is never asked again |
| Poisoned mutex | Daemon: nothing recorded. Companion: `503` |
| History task panics | `TaskPanicked` ends `serve` and systemd restarts it, like the other supervised tasks |
| Any of these | No effect on PAM, on a verdict, on an alert, on the alarm or on an unlock |

## 9. Matrix rows: rules and tests

ACT5 to ACT18, ACT24 and ACT25 are the security and privacy invariants. No `ACT` row exists today.

| # | Criterion | Test |
|---|---|---|
| ACT1 | First reading makes no event; events alternate; `since` equals the time of `events[0]` and is null when empty | `crates/activity/tests/history_tests.rs::test_act1_since_only_after_a_seen_change` |
| ACT2 | Dates: a lock at the last open reading; an unlock at the yes, never before the last locked reading; never backwards; a clock change moves all; a sleep of a locked PC breaks nothing | `::test_act2_dates_clock_change_and_sleep` |
| ACT3 | More than 20 s awake without a reading, a sleep with the PC open before and after, no session, or another session id empties everything; 20 s or less without a reading does not | `::test_act3_a_broken_watch_starts_again_empty` |
| ACT4 | At most 64 events; an ended period leaves after 24 h; the newest never leaves (property test on random readings) | `::test_act4_bounds_and_retention` |
| ACT5 | A method only inside the window. Refused: a yes before the first locked reading (`doas` just before a lock), older than 10 s, from before a longer sleep, ignored by the locker, after missed readings, used twice. A yes published after the reading still joins. No word names a password | `::test_act5_a_method_is_joined_only_in_its_window` |
| ACT6 | The daemon records only after the answer was written; a closed peer records nothing; exact word for a face, and for a key and a stick in `key_only`, `fallback` and `key_and_face` where the mode allows them | `crates/daemon/tests/it/last_unlock_tests.rs::test_act6_a_delivered_face_is_noted`, `::test_act6_an_undelivered_yes_is_not_noted`; `hwkey_unlock_tests.rs::test_act6_the_word_is_the_factor_that_decided`, `::test_act6_a_refused_key_or_a_failed_clock_notes_nothing` |
| ACT7 | `sudo`, `su`, `runuser`, `polkit-1`, their aliases, a refusal and a permit record nothing | `last_unlock_tests.rs::test_act7_only_the_yes_for_a_session_is_noted` |
| ACT8 | Kind 10 has index 10; both answer forms fit in 48 bytes; no answer is accepted as another kind | `crates/protocol/tests/last_unlock_tests.rs::test_act8_wire_shape_and_exclusivity` |
| ACT9 | An account reads only its own slot; the slot is not served after 30 s; the shared quota applies; 16 accounts at most | `last_unlock_tests.rs::test_act9_own_account_while_it_is_recent`, `::test_act9_the_lock_screen_quota_is_shared`, table tests in `crates/admission/tests/unlock_grants_tests.rs` |
| ACT10 | The answer has the same form with lost mode on and off, and the handler names no lost-mode item | `last_unlock_tests.rs::test_act10_the_answer_says_nothing_of_lost_mode_or_of_the_key_mode` |
| ACT11 | Presence records after `Ok` only; the tap after `Ok` or a timeout; both with the time before the call | `last_unlock_tests.rs::test_act11_an_arrival_is_noted_after_the_unlock_call`, `tap_unlock_notice_tests.rs::test_act11_a_tap_is_noted_after_the_unlock_call` |
| ACT12 | Without a session: `403 login_required` on the tailnet and over Funnel; without `rp_id`: `403 passkeys_not_configured`; cross-site refused | `crates/remote/tests/it/unlock_history_tests.rs::test_act12_only_a_web_session_reads_it` |
| ACT13 | Exact keys and words of the JSON; no id, account, phone, score, service or reason | `::test_act13_exact_answer` |
| ACT14 | No `since`, `watching_since` or method in the status, the event stream or `auth/state`, switch on or off | `::test_act14_nothing_leaks_into_open_routes` |
| ACT15 | Switch off (the default) or no `rp_id`: zero bus reads, zero daemon requests; on: one read per 5 s, and one right after waking | `::test_act15_off_reads_nothing` |
| ACT16 | An own unlock is joined with its word for both `202` answers, also when the reading came before the end of the call; `unlock_flow` never waits for a reading | `::test_act16_own_unlocks` |
| ACT17 | No file is written and nothing is logged by the crate, the runtime, the client, the table and the handler | `tests/invariants/src/phone_activity_contract.rs::test_act17_memory_only_and_silent` |
| ACT18 | The history decides nothing: its types are named only by its runtime, its route and `note_own`; the PAM crate never names the kind | `::test_act18_information_only` |
| ACT19 | `setup.sh` keeps the value and never turns it on; the template names the key | `setup_deps_contract::test_act19_setup_keeps_the_choice` |
| ACT20 | Page: request only with a session, state equality before any "since", every caller of `forgetActivity`, exact texts, "password" absent from the endings, bytes at most 260,000 | `phone_activity_contract::test_act20_page_shape` |
| ACT21 | Browser: see the list below | `tests/browser`, new spec `activity.spec.mjs` |
| ACT22 | Desktop row: text, state read from the file, command for on and for off, every value accepted by the real parser | `crates/settings` tests, `crates/remote/tests/it/settings_catalogue_tests.rs` |
| ACT23 | Hardware: face on GNOME, KDE and hyprlock with the wrapper; password; phone; closing and opening the lid; processor time | Owner check, pending until done |
| ACT24 | A daemon that closes: ten unlocks open no connection beside the probes, one per 10 minutes. A `Closed` answer stops the questions until a probe succeeds. A cut request never asks twice | `unlock_history_tests.rs::test_act24_an_unlock_leaves_no_trace_in_an_old_daemon` |
| ACT25 | Repeated `GET /api/activity` does not move the idle end of a session, on the tailnet and over Funnel | `::test_act25_the_history_keeps_no_session_alive` |

**ACT21 covers:**

- every row of 2.2, every note of 2.3, the line for 64 events, every method and an unknown one;
- no session: no request sent;
- session that expires, or is revoked, while the page is open: one refused request, then none, and no line
  of the history left;
- session that expired while the page was hidden, and a page given back by the browser cache: no line left;
- unlock then lock while the page is hidden, and during a cut of the stream: the old time never appears;
- PC silent, then back in the same state: the thread shows the unlocks again without waiting for the next
  status;
- `503`, sign-out, one request at load, "so far" after a minute, open PC with a recent start of the watch.

**What the tests can inject:** `UnlockGrantSource`, `OfflineClock`, `SessionSource` with its read counter,
the boot clock of the dispatcher, paused Tokio time.

## 10. Contracts to migrate

### Lists that grow by the new item, nothing else

| Step | Contract | Change |
|---|---|---|
| S1 | `test_business_crates_forbid_unsafe_code`, `scripts/candid_review.sh` | the new crate |
| S2 | `wire_exclusivity_tests.rs` | the new kind in the random requests. The new answer has its own exclusivity tests (ACT8) |
| S3 | RMC-S4 (`remote_companion_contract.rs`) and `REMOTE_FAMILY_SRC_DIRS` | `soos-activity`; 11 becomes 12 |
| S3 | RBS-S6 (`remote_battery_contract.rs`) | `soos-activity` in the exact dependency set |
| S3 | SPL2 `REMOTE_SOOS_DEPS` (`crate_split_contract.rs`) | 15 becomes 16. The crate is new, not extracted, so `EXTRACTED` is untouched (precedent `soos-intruder`) |
| S3 | RTSR1 (`tailnet_session_tests.rs`) | `Route::Activity` joins `guarded`. The two locate routes, missing from both lists today, are added at the same time: this makes the test stronger |
| S3 | Route tables in `routes_tests.rs`, `self_origin_tests.rs` (`ROUTES`), `owner_reachability_tests.rs` | the new read |
| S4b | PHI8 (`test_phi8_what_was_missed_is_asked_again`) | `fetchActivity` in the list of readers |
| S4b | PHI9 (`test_phi9_the_thread_shows_real_records`) | the condition of "Nothing was recorded lately." also asks for the history. Stronger: "nothing" is said only when every list was read |
| S4b | `ROLES` (54 to 56) and the fill-only list of RMC-S47 | the two colour roles |
| S4b | RPW-S3 | the new browser file and its titles |
| S4b | README fixtures (`readme_fixture_tests.rs`, `readme_capture_locale_tests.rs`, `readme_fixed_clock_tests.rs`) | the route, answering `disabled` in the two existing scenes, so the present checks and pictures keep their subject |
| S5 | `crates/settings/tests/catalogue.txt`, `crates/settings/tests/parsers/remote.txt` | the row, its accepted values, its line in "every default" |
| S5 | `crates/settings/tests/it/catalogue_tests.rs` | 93 rows become 94 |

The S5 lines were read on the branch of #922. They are checked again once it is merged.

### Change of shape

- `hwkey_unlock_tests.rs`, one line of the helper near line 900: the call of `run` passes `&mut None`,
  because `run` also names the factor. Every assertion stays.

### Must stay untouched

RMC11 and `test_rmc_poller_runs_only_while_a_stream_is_open` (the ticket allowed a change; none is needed),
PTN12 to PTN14, PXY21 (the word "proximity" is not used outside its files), PAU11, HWK40, HWK45, LMV14 to
LMV16, LKS14 to LKS16, PAU29, PHI4, PHI7, PHI10, `test_srd_ia_carried_keys_list_the_alarm_keys_last`, the
literals of `RemoteConfig` and of `RemoteKeys`.

## 11. Delivery

Security audit of this spec first. Each step follows the usual cycle, is green on its own, and stays under
about 700 changed lines, tests excluded.

| Step | Content | Documents | Rows |
|---|---|---|---|
| S1 | Crate `soos-activity`. No consumer. Its own two contracts: `phone_activity_contract::test_act17_history_crate_is_pure` and `::test_act18_only_the_companion_may_hold_the_history` | ADR, `Docs/ACTIVITY_CRATE.md`, `Docs/README.md`, workspace trees of `AGENTS.md` and `AI/ARCHITECTURE.md` | ACT1 to ACT5, the part of ACT17 and ACT18 about the crate |
| S2 | Request kind 10, table in `soos-admission`, record sites. Line count of the daemon stated | `Docs/IPC_PROTOCOL.md`, `Docs/DAEMON.md` §3, `Docs/ADMISSION_CRATE.md`, size figures | ACT6 to ACT11 |
| S3 | `soos-remote`: client, runtime, route, key, setup and installer, measure of cost | `Docs/REMOTE_COMPANION.md`: route, key, limits of 2.4 | ACT12 to ACT19, ACT24, ACT25 |
| S4a | Comments shortened, no line of code changed, bytes before and after | the reasons that move to `Docs/REMOTE_COMPANION.md` | none |
| S4b | The page, fixtures, browser bench | `Docs/REMOTE_COMPANION.md`: the page | ACT20, ACT21 |
| S5 | Desktop row: `crates/settings/src/sections/alerts.rs` only | the page of the desktop settings | ACT22 |
| S6 | Hardware check | results | ACT23 |

- Every step adds its matrix rows and its walkthrough.
- S1 has no consumer and goes to `main` before #923. S2 and S3 did not need #923 either, S4 follows its merge. S5 needs #922 and S3 merged, so that the row never shows a key the
  service would refuse. S4b and S5 can come in any order.
- S2 before or after S3 both work: without the daemon part the page says "Unlocked".

## 12. Differences from the ticket, for the ADR

1. JSON names follow the house style: `since_unix_ms`, `watching_since_unix_ms`, `unix_ms`.
2. The daemon records when the yes is **delivered**, not when it is decided.
3. "For the lock screen only" is enforced by refusing elevation services and by the join, not by a list of
   lockers.
4. A new row for attempts made after the unlock.
5. 24 h of retention, which the ticket does not state.
6. No "Forget everything?" sheet, and no lost-mode field.
7. "No measurable processor use" gets a number: under 0.6 s over 10 minutes.
8. The page also says since when the PC watches when the PC is open, not only when it is locked.

## 13. Points of the reviews that are not kept as proposed

Every other point is corrected in the text above.

| Point | Why not |
|---|---|
| No method at all after a missed reading | The 10 s age limit already gives the same protection, whatever the gap |
| Refuse a yes older than 5 s before the reading | The reading itself can be 5 s late, so true faces would lose their name. The real bound is written instead |
| Stop asking the daemon until `soos-remote` restarts | One busy moment would remove every method until the next login. A probe every 10 minutes says nothing about unlocks |
| Erase the slot of the daemon with a timed task | More code in a root process for one word and one time. The text now says exactly how long it stays (decision 5) |
| Limit the retries after a `503` | They no longer extend the session, and every other reader of the page behaves the same way |
| `fetchActivity` called on `changed` alone | It misses a return to the same state after an unlock and a lock. The flag `activityDue` covers both |
| Migrate the exhaustive `match` and the `RemoteKeys` literals of the desktop tests | The design no longer adds a `RemoteSwitch`. The list of 22 keys already omits newer keys such as `allow_lock`, and never sees this one |
| Merge S5 before S4b | The line of the page no longer promises a row in the desktop app |
| Close the status and the event stream on the tailnet | It exists today and is outside P2. Written as a limit |

**Not checked:** no code was compiled, the byte figures come from a draft made before this revision, and the
line count of the daemon is an estimate.

**Main risk:** `crates/daemon/src` stays about 140 lines under its hard limit, so another daemon change
merged first may force an extraction before S2.

## 14. Review of step S1

| Finding | Answer |
|---|---|
| Open before and after a sleep was "still one period": a PC that locks for the sleep and is opened just after waking looked open all night | A new watch starts (3.3). S3 reads right after waking, which keeps the history of a PC still locked then. Two kinds of PC still lose it at a sleep: one that does not lock for it, and one whose locker sets `LockedHint` only after that reading |
| Several limits were worded too strongly | Corrected in 2.4, 3.2 and section 9 |
| "Three missed readings do not empty the history" was not true in use: with 5 s between two readings, three misses already last 20 s, and a little more with the time each one takes | No number of misses is promised, only the limit of 20 s |
| A phone unlock published late could replace a newer one that still waits | Kept: it needs two unlocks from the phone within seconds, and the event then says "Unlocked" |

## 15. Security audit of step S2

Who could gain something from this step, and what stops them.

| Risk | Answer | Test |
|---|---|---|
| The question opens something | Its answer is never a verdict. It is read at one place, the answer itself. The PAM module and the policy crate do not know it | ACT8, ACT18 |
| The question falls into the face check: the daemon treats any kind that is not routed as an `Auth` (seen when the tests were written) | Routed before the session policy and the pipeline, pinned by a contract | ACT10 |
| The note delays or changes an unlock | One clock read before the answer, one short mutex after it. A failed clock or a poisoned lock notes nothing and changes no verdict | ACT6 |
| Another account reads when somebody opened the PC | The `SO_PEERCRED` rule of `Auth`: own account only, root any | ACT9 |
| A program of the account asks all the time | The quota of the lock screen, shared; `debug` log only | ACT9 |
| A phone learns lost mode or the key mode from the answer | The same bytes in every state. What a **missing** method suggests stays a limit (2.4) | ACT10 |
| `sudo` is called an unlock | Elevation services and their aliases are never noted | ACT7 |
| The word says face when the key decided | The relay names its own factor, on `Allow` only | ACT6 |
| A tap that times out hides a face given meanwhile, or a reader erases a yes that was just noted (review) | An older yes never replaces a newer one; a yes dated after the clock of the reader is kept | ACT9 |
| Memory grows, or keeps a past | One slot per account, 16 accounts, not served after 30 s | ACT9 |
| The time of an opening reaches the disk | No log and no `Debug` on the table. A hibernation image and the lines that the journal already has stay limits (2.4) | ACT17 |

**Accepted.** The `service` word comes from the client. A program of the account can ask for a face check
under any name, and so have its **own** slot say "face" at that time, if the owner is in front of the
camera. It learns and opens nothing by it, and the history needs a real change of the lock as well.

## 16. Security audit of step S3

Who could gain something from this step, and what stops them.

| Risk | Answer | Test |
|---|---|---|
| Somebody on the tailnet, or a program of another account, reads when the owner was at the PC | A web session is needed on both paths, so a passkey with user verification. The handler checks it again. Without `rp_id` nobody reads it, and the task does not even run | ACT12 |
| Another web site reads it through the browser of the owner | The fetch-metadata rule of the reads, before any work | ACT12 |
| The history slips into an answer that is open on the tailnet | Its own route. Status, event stream and `auth/state` do not name it | ACT14 |
| It records without a decision of the owner | Off by default. Off means no task, no bus call and no question to the daemon | ACT15, ACT19 |
| The page asks by itself, so a forgotten phone stays signed in | The session is checked with `Touch::Keep` on both paths | ACT25 |
| The time of an unlock reaches the journal | No log line in the client, the runtime and the handler; no `Debug` on the history; no audit line. An old daemon is probed at times that no unlock decides | ACT17, ACT24 |
| It reaches the disk | No file. The body of the answer is wiped after it is written, as for every answer | ACT17 |
| The history, or a wrong word of the daemon, opens something | It is read at one place, the answer. `unlock_flow` only writes to it, after `UnlockSession` was sent | ACT18 |
| A slow bus or daemon delays an unlock from the phone | `unlock_flow` takes one short lock that is never held over an await | ACT16 |
| A program poses as the daemon | Peer uid 0 before any byte is sent; answer bound to a random request id; closed list of words | ACT24 |
| Many requests load logind | One reading at a time. A request waits 2,500 ms at most, then `503`. Only a signed-in phone gets there, under the connection limits that exist | ACT12, ACT13 |
| Memory grows | 64 events, 24 h, one session, a session id of 64 bytes at most | ACT4 |
| Lost mode is guessed | **Stays a limit (2.4).** While it is on, new unlocks have no method, like with a password: a suspicion, not a proof. An opening with a method says that lost mode was off at that moment. A web session is enough to see this, also a copied cookie; before this step it took a fresh passkey check. Without a session nothing new is learned, and no file of the history reads lost mode | ACT12, LMV16 |

**Accepted.** A program of the same account can read the memory of `soos-remote`, change `LockedHint`, or turn
the key on in `remote.toml`. It can already watch the lock by itself, so it gains nothing.

## Decisions for the owner

| # | Question | Recommendation | Until answered |
|---|---|---|---|
| 1 | Is the history off by default? | Yes, off. It tells when you are in front of the PC, and comparable phone functions start off | Off |
| 2 | Drop the sheet "Forget everything?" of the approved texts? | Yes. Turning the switch off erases the history of `soos-remote`, and this feature puts nothing on the disk | The sheet is not built |
| 3 | Keep only the last 24 hours? | Yes, like the wrong passwords. Without a limit of time, a quiet PC could show a week of your presence | 24 hours |
| 4 | Shorten comments of the page to make room, or raise the limit of 260,000 bytes? | Shorten, and keep the limit. The map (P3) will need room too and must bring its own plan | The limit stays. S4a and S4b wait; S1 to S3 can go on |
| 5 | The daemon keeps one word and one time per account, your last way of opening, even when the switch is off. It never gives them out after 30 seconds, but they stay in its memory until the next opening or its restart. Accept? | Yes. A setting of the daemon would need the administrator for a personal choice | S2 waits. The rest can go on, and the page then names only the unlocks made from a phone |
| 6 | Until step D6 of the desktop app, the row "Remember who opened this PC" shows the state and gives the command to turn it on or off, without a direct switch. Accept? | Yes. A direct switch now would be written once here and again in D6 | The row shows the command |

Decision D (lost mode on the phone) is not asked here and blocks nothing. When you take it, know that the
history already lets a signed-in phone suspect lost mode, because new unlocks then lose their method (2.4).
