# Proximity Tap Unlock (GitHub #684)

Unlock the locked PC with a tap on the paired phone. The PC side, the Android app side (section 3,
"The app"), the activity notice (section 2, "Activity notice") and the rate limit shared with the
remote unlock (section 2, "Rate limit") are built; hardware validation and Wear OS are open
(section 6).
Decision record in `AI/DECISIONS.md`:
ADR 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired Phone". Proximity alone never unlocks: a grant needs three things at
once, the owner's explicit tap on the phone (intent), a signature of the paired phone's key over
a fresh challenge of this PC (possession), and the phone `Near` when the answer is checked
(proximity).

## 1. Turning it on

The feature is **off by default**. In `/etc/soos/daemon.toml`:

```toml
[proximity]
tap_unlock = true          # default false
tap_unlock_user = "alice"  # required: the one account whose session a tap may unlock
```

**Which session is unlocked.** Only the locked graphical session of the account named in
`tap_unlock_user`, and only when it is the one local `user` session on the seat. A tap never
unlocks the session of any other account, never chooses between several sessions (fast user
switching refuses), and never unlocks a login screen, `sudo`, `su` or polkit. Without
`tap_unlock_user` every tap is refused (`owner_unset`). The pairing record has no account field
(ADR, item (12)), so the owner is set here, in the root-owned configuration.

then restart `soos-daemon`. It also needs a paired phone (`sudo soos-admin proximity pair`,
`Docs/PROXIMITY_PAIRING.md`). With `tap_unlock = false` the daemon builds no tap driver: it never
writes a challenge to the phone, never reads an answer, and no tap unlock code path can run
(matrix PTU15). `tap_unlock = true` alone starts the proximity runner too (the `Near` state is
needed); the gate stays `off` unless set.

## 2. What the PC does

One task of `soos-daemon` steps every second:

1. **Context, without I/O.** Refused (and every open challenge forgotten) when the phone is not
   `Near` (`Away`, or `Uncertain`, which includes Bluetooth off), when **lost mode** is armed
   (#570), or when `[hwkey] mode` is `key_only` or `key_and_face` (the security key is required,
   as for the remote unlock of `soos-remote`, #876). No Bluetooth or logind call is made then.
2. **Session.** logind lists the seat sessions (bounded). The candidate is the one local seat
   session of class `user`; none or several (fast user switching, a remote session) is ambiguous
   and refused, as is a candidate that is not locked. A candidate whose logind user name is not
   `tap_unlock_user` (or whose UID is unknown) is refused (`not_owner`) before any Bluetooth call.
3. **Answer.** The PC reads the phone's response characteristic (bounded). An empty value means
   no tap. A value is checked by `soos_proximity::TapUnlock::verify`.
4. **Challenge.** Without an answer, the PC writes a fresh challenge every 2 s: a 32-byte nonce
   from the OS CSPRNG (`getrandom`, never all-zero), this PC's id (random per daemon start), the
   issue time and an expiry 5 s later on the PC clock. At most four challenges are open.
5. **Confirm.** After a grant and right before the unlock: the owner's account passes the account
   guard of presence unlock (`pam_faillock`, shadow expiry, locked password, disabled account;
   bounded, an undeterminable answer refuses: `account_refused`), and logind is read again: the
   same session id must still exist, be locked, and belong to the same user name and UID
   (`session_changed` otherwise).
6. **Unlock.** A grant leads to one logind `UnlockSession` on the candidate session through the
   daemon's existing logind client (the call presence unlock makes, and the call `soos-remote`
   makes for `POST /api/unlock`). Never `SetLockedHint`, never another session.

### Refusals (`TapRefusal`)

| Refusal | When |
|---|---|
| `feature_off` | `tap_unlock` is off (pure crate check; the daemon builds nothing then) |
| `lost_mode` | lost mode is armed |
| `key_required` | `[hwkey] mode` is `key_only` or `key_and_face` |
| `session_not_locked` | no single local `user` seat session, or it is not locked |
| `away` / `not_near` | the phone is `Away` / `Uncertain` at verification time |
| `rate_limited` | less than 2 s since the last verified attempt |
| `locked_out` | 5 suspicious refusals since the last grant: 5 minutes without tap unlock |
| `zero_nonce` | the CSPRNG gave an all-zero nonce (nothing issued) |
| `malformed` | not a 207-byte v1 answer, or an invalid echoed challenge or key |
| `wrong_pc_id` | the echoed challenge names another PC |
| `owner_unset` | `tap_unlock_user` is not set |
| `not_owner` | the candidate session belongs to another account |
| `account_refused` | the owner's account is refused by the account guard |
| `session_changed` | the session vanished, was unlocked or changed owner before the unlock |
| `unknown_challenge` | never issued here, or altered |
| `withdrawn` | a challenge this PC withdrew itself (context reset, eviction): an honest late answer, not counted |
| `replay` | the nonce was already answered once (64 nonces remembered) |
| `expired` | past the 5 s lifetime on the PC clock or on the monotonic clock |
| `unpaired_key` | the answer carries another public key than the paired one |
| `bad_signature` | the ECDSA P-256 signature does not verify against the paired key |
| `duplicate` | the same answer as the last one processed: ignored, never an attempt |

Suspicious refusals (malformed, wrong PC id, unknown, replay, unpaired key, bad signature) count
towards the lockout; an honest late tap (`expired`) and an answer to a challenge the PC withdrew
itself after a one-tick `Uncertain` or a logind failure (`withdrawn`, the 16 last are remembered)
do not, so a flickering signal never locks the owner out while forged answers still do. A known nonce is consumed by its
first attempt, whatever the outcome.

### Rate limit

The tap path and the remote unlock of `soos-remote` share one budget (owner decision of
2026-12-23, option A; ADR item (16)):

- **One 2 s interval per account for both paths** (`MIN_TAP_ATTEMPT_INTERVAL_MS` =
  `MIN_UNLOCK_INTERVAL_MS` = 2000 ms, pinned by PTU21). A tap answer is refused (`rate_limited`)
  less than 2 s after a remote unlock of the owner's account; a remote unlock is refused less than
  2 s after a tap attempt, and while a granted tap's `UnlockSession` call is still running (the
  interval then starts when that call returned). The phone serves an answer once, so a refused tap
  is not retried: the owner taps again.
- **A tap lockout also refuses the remote unlock** (5 suspicious answers lock the tap path for 5
  minutes): the remote unlock of the owner's account is refused until the lockout ends.
- **A remote caller's failures never count against the tap path.** They stay with that caller
  (the per-caller lockout of `soos-remote`, GitHub #584 and #607) and never reach the daemon:
  nobody with a tailnet login or a stolen web session can switch the owner's tap unlock off. A
  remote unlock that reaches the daemon is an attempt, never a failure.

How. The daemon arbitrates. `soos-remote` already asked the daemon for a permit right before its
`UnlockSession`; it now asks with `RequestKind::RemoteUnlockGate` (`Docs/IPC_PROTOCOL.md` section
19), the permit plus this budget. The daemon keeps the shared state (`soos_proximity::UnlockArbiter`
in an `UnlockArbiterBoard`) only with `tap_unlock = true`: the tap driver verifies each answer under
its lock, and the dispatcher answers the permit from it, `Deny`/`RateLimited` for the interval and
`Unavailable`/`RateLimited` for the lockout. `soos-remote` answers both with `429 rate_limited`,
the answer of its own interval and of its per-caller lockout, without counting a failure of the
caller or using up its own interval. The older permit kind `RemoteUnlockPermit` carries the same
budget when the state exists, so a companion that still sends it cannot pass a tap lockout (it
reads the new answers as errors and refuses with `503`). With an **older daemon**, which closes
the connection on the new kind, `soos-remote` asks with `RemoteUnlockPermit` as before. With
`tap_unlock = false` nothing is kept and the remote unlock behaves exactly as before. Both paths
read the same monotonic clock; failures (no clock, an unusable state) refuse.

Limits, stated plainly:

- Any process of the owner's account can send permit requests in a loop and keep the owner's tap
  path and remote unlock rate limited; the same process can already arm lost mode, which switches
  the tap path off entirely.
- At most 16 accounts are tracked: when 16 other accounts asked within 2 s, a 17th account's remote
  unlock is refused for those 2 s.
- If the answer to a permitted request is lost on the way, the companion's retry is refused for 2 s.
- A companion older than this change, still running against a new daemon, answers `503` instead of
  `429` for the two new refusals until it is restarted.
- The interval is measured in the daemon: from the remote permit (just before the companion's
  `UnlockSession`) and from the return of the tap's `UnlockSession` call.

### Characteristic path cache

BlueZ exposes each tap characteristic as an object under the device object
(`<device>/serviceXXXX/charYYYY`). The daemon resolves it with one bounded `GetManagedObjects` and
caches the path keyed by **(device object path, characteristic UUID)**; only the current device's
entries are kept. A cached path is never used unverified: on every hit, one bounded
`Properties.Get(org.bluez.GattCharacteristic1, UUID)` (500 ms, like every BlueZ call) must succeed,
the path must be a strict child of the current device object, and the reported UUID must equal the
requested one (ASCII case-insensitive). A re-pair, another paired device or a GATT database that
BlueZ re-enumerated on reconnect fails one of these checks: the entry is dropped and the path is
resolved again from `GetManagedObjects`. A transport failure or timeout drops the connection and
the whole cache. The extra read runs inside the driver's 2 s call bound, which still caps the step
(a step over it is a failed read, no unlock).

### The Bluetooth link: LE only (GitHub #917)

The daemon needs only the LE GATT link to the phone, and it **never calls
`org.bluez.Device1.Connect`**. While tap unlock runs it registers one GATT profile application with
BlueZ (`org.bluez.GattManager1.RegisterApplication` on `hci0`): an object manager at
`/org/soos/gatt` and one `org.bluez.GattProfile1` object at `/org/soos/gatt/profile0` whose
read-only `UUIDs` lists the soos proximity service. BlueZ then marks the bonded phone for kernel
auto-connect, and the kernel reconnects it **over LE only** whenever it sees it advertise
(`Docs/PROXIMITY_CRATE.md` "GATT profile application"). Before each challenge write and answer read the tap path reads
`Device1.Connected` (one bounded `Properties.Get`): connected, it uses the link; not connected or
unknown, the step fails and the next challenge (2 s later) tries again. Nothing else is connected
from soos.

Why: `Device1.Connect` is BlueZ's "connect everything" call. In BlueZ 5.86 (`src/device.c`,
`dev_connect()`, lines 2816–2830) a call made while the LE link of a dual-mode phone is up picks
the BR/EDR bearer and connects every classic profile (A2DP, HFP, AVRCP), and a call made while
nothing is connected follows `select_conn_bearer()` (lines 2660–2706), which ties and picks BR/EDR
for a phone whose LE advertisements do not say "BR/EDR not supported" (`src/adapter.c` lines
7418–7422). The bond made by `soos-admin proximity pair` covers both transports, so the phone
accepted the classic profiles: it became a media-key input device of the PC at every lock, and,
because it is not `Trusted`, BlueZ asked the desktop's Bluetooth agent to authorize each service.
On one desktop that agent opened a keyboard-grabbing panel under the lock screen, and the lock
screen lost the keyboard. Before this change the daemon called `Connect` before every GATT call,
every 2 s while locked.

Lifecycle: the registration is re-checked every 15 s (`AlreadyExists` = still registered), so a
`bluetooth.service` restart is repaired within about 15 s and a replugged adapter within 60 s at
most (the retry backoff); an adapter power cycle and a suspend keep the kernel's auto-connect
entry. At shutdown the daemon unregisters, and
BlueZ drops the application anyway when the daemon's connection closes. Fixed log lines:
"Proximity link: GATT profile registered with BlueZ (LE auto-connect)", "... registered again",
"... registration failed; retrying with backoff", "... registration recovered".

What is left:

- A manual **Disconnect** of the phone in a desktop Bluetooth panel switches BlueZ's auto-connect
  off for that untrusted device until something calls `Device1.Connect` (`src/device.c` lines
  2316–2325). soos never does: tap unlock then waits until `bluetooth.service` or `soos-daemon`
  restarts (both register the profile again, which re-arms auto-connect), or until the phone is
  connected from the desktop panel.
- Unregistering does not clear BlueZ's auto-connect flag: after `tap_unlock = false`, a daemon stop
  or an uninstall the kernel keeps reconnecting the phone over LE (never classic) until
  `bluetooth.service` restarts or the phone is unpaired.
- `soos-admin proximity pair` disconnects the phone after reading its key, which turns BlueZ's
  auto-connect off for the untrusted phone; the `systemctl restart soos-daemon` that pairing
  already requires registers the profile again and re-arms it.
- A classic link that the phone opens itself also sets `Connected`; the GATT call then fails and
  the step is retried until the LE link is up.
- The phone-side setting of `Docs/PROXIMITY_PAIRING.md` "After pairing: phone calls and media
  audio" stays recommended: with **Phone calls**, **Media audio**, **Contact sharing** and
  **Message access** switched off for the PC entry (and any Android Auto offer declined), the phone no longer
  accepts or opens those classic services with the PC. It was confirmed on the owner's hardware on
  2026-12-24 (two locks, no desktop prompt, no classic connection in the `bluetoothd` journal).
  Tap unlock after the phone left and came back is **not yet verified** with those functions off:
  it is the case the GATT profile is meant to fix. Do not mark the phone `Trusted` on the PC to
  silence a desktop prompt: `Trusted` makes BlueZ accept every service without asking, so the
  phone can route call and media audio to the PC and act as a media remote of a locked PC.

Hardware check (the owner; `journalctl` lines are read with the usual journal permissions): with
`tap_unlock = true` and the phone paired, after each of (a) a lock, (b) the phone taken out of
range for 2 minutes and brought back while locked, (c) `systemctl restart bluetooth` while locked,
(d) a suspend and resume, (e) one hour unlocked with the phone on the desk (the link held: no
walk-away lock, no prompt), and, if available, (f) the same with an LE-only phone:

```sh
journalctl -u bluetooth --since "-5 min" | grep -E "btd_service_connect|reconnect_timeout|Hands-Free unit"
journalctl -k --since "-5 min" | grep "(AVRCP)"
journalctl -u soos-daemon --since "-5 min" | grep "Proximity link"
```

The first two must print nothing; the third shows "registered" once at start (and "registered
again" after (c)); a tap on the phone must unlock in each case.

### Logs and audit

Every accepted tap leaves one `info` line naming an 8-hex-digit fingerprint of the paired phone's
random device id (`phone_id`); every refused answer one line naming the refusal. No nonce, key,
signature, Bluetooth address or session id is logged. The owner's other devices are told through
`soos-remote` (next section).

### Activity notice

After a tap unlock, the devices subscribed to the Web Push notifications of `soos-remote`
(`Docs/REMOTE_COMPANION.md` section 2d) receive the activity notice **"PC unlocked by a tap on the
paired phone a1b2c3d4 at 2026-12-22 14:05 UTC"**. The eight hex digits are the fingerprint of the
paired phone's device id, the one the daemon logs; the time is the UTC minute of the unlock on the
PC clock. Several tap unlocks merged into one notice read "3 tap unlocks from the paired phone
a1b2c3d4, the last at 2026-12-22 14:05 UTC". With `push_previews = "generic"` the notice keeps
"Update from your PC — Open soos for details". It follows the schedule of the other activity
notices: the first at once, then at most one per minute, one attempt per device.

How it gets there. The daemon is root and has no push path; `soos-remote` runs as the owner and
has one. `soos-remote` therefore asks the daemon on its existing socket, with the request kind
`RequestKind::TapUnlockNotice` (`Docs/IPC_PROTOCOL.md` section 18):

- The daemon keeps **one record**: the number of accepted tap unlocks of the owner's account
  since it started, the time of the newest one and the phone fingerprint. The tap driver writes
  it only after the `UnlockSession` call returned (also after a call that timed out, because
  logind may still have run it). Writing never waits for anyone, so a slow, stopped or absent
  `soos-remote` cannot delay or change an unlock.
- A peer reads the record of **its own account only** (the `SO_PEERCRED` rule of the socket; root
  may read any), at most 2 answers per second per account. The answer is at most 58 bytes and
  holds the three values above: no key, signature, nonce, Bluetooth address, signal strength or
  session id.
- With `tap_unlock = false` (the default) the record does not exist and the daemon answers the
  request with one fixed refusal.
- `soos-remote` asks only while its Web Push is active, with one connection per request, closed
  as soon as the answer is read: every 5 s while the daemon serves the record, every 60 s after
  a refusal (tap unlock off) or while the daemon never answered (an older daemon, no daemon). A
  request that fails after the daemon served the record is retried every 5 s, at most 12 times
  in a row, then every 60 s. It reports each accepted tap unlock once, never again for an
  unchanged record. This path only reads: it cannot unlock anything.

Limits, stated plainly:

- The notice is best effort. It leaves up to 5 s after the unlock, with one attempt per device
  and no retry. A device that stays offline longer than the push service keeps the message does
  not get it.
- Every subscribed device gets the notice, the paired phone included when it is subscribed:
  nothing links a Bluetooth pairing to a push subscription.
- A tap unlock made while `soos-remote` is not running is not notified later (nothing is stored
  on disk), and the daemon forgets its record when it restarts.
- The daemon admits two connections per account at once. While both are in use (for example a
  lock-screen bridge and a camera view of `soos-remote`), the requests fail and the notice waits
  for a free connection. Such a request is closed, unanswered, on the extra connection the
  daemon keeps for one face authentication of the account, and the daemon logs `Non-Auth message
  on the auth-reserved connection; closing connection` at `warn` (rate-limited): that line is
  this poll, not an attack. A face authentication of the same account that starts in those few
  milliseconds falls back to the password. Another process of the owner's account can also use
  up the 2 answers per second.
- If the PC clock is set back between the start of `soos-remote` and a tap unlock, the first
  record `soos-remote` reads can look older than its own start and is then not notified.
- After a timed-out `UnlockSession` the notice is sent although the session may still be locked.
- The time shown is when the daemon accepted the tap, up to about 8 s before the unlock itself.
- With a host name longer than 131 bytes, a notice that merges very many events of every kind
  can exceed the 1024-byte push body (with the longest valid host name, 253 bytes, from 100
  events of every kind in one notice). The notice is then sent without the tap sentence, its
  three fields staying in the encrypted payload, and without the tap part when even that does
  not fit: a tap unlock never costs the other parts of the notice. In both cases the notification
  the owner sees does not mention the tap unlock (no client shows the three fields), and nothing
  records that the sentence was left out; the daemon's log line of the accepted tap remains.
- Any process running as the owner can read the owner's record (count, time, fingerprint).

## 3. The phone contract

The phone is the GATT server (the PC is the central, as for the proximity token of #682). The soos
proximity service `d9c06436-ec18-47d9-af3f-f640b35b969d` gains two characteristics, both on the
encrypted (bonded, MITM) link:

| Characteristic | UUID | Access | Value |
|---|---|---|---|
| Challenge | `56db3068-b0d3-4b45-96b9-1d28c70d815e` | write with response, encrypted MITM | one 71-byte challenge (`SOOSPX`, format of ADR 2026-12-12 "BLE Proximity Token Foundation" item (6)) |
| Response | `abb16876-2c5a-4de4-a08e-e292901e3b3e` | read, encrypted MITM | empty, or one 207-byte answer |

The answer (`soos_proximity::TapResponse`, 207 bytes):

| Offset | Length | Field |
|---|---|---|
| 0 | 6 | magic `SOOSPR` |
| 6 | 1 | version `1` |
| 7 | 71 | the challenge, byte for byte as the PC wrote it |
| 78 | 65 | the phone's public key (uncompressed SEC1 P-256, the key read at pairing) |
| 143 | 64 | raw ECDSA P-256 / SHA-256 signature (`r` then `s`, 32 bytes each) over `soos-proximity-challenge-v1\0` followed by the challenge |

The app must:

- show "Unlock <PC name>?" only while it holds a live challenge (it counts the lifetime from its
  own receipt time: `expires - issued`, at most 5 s); a new challenge replaces the old one;
- sign only after an explicit tap, with a Keystore key whose policy requires user presence or
  confirmation (StrongBox when present), so the PC can never obtain a signature silently;
- serve an answer for at most one read, then read empty;
- never sign a value that is not a well-formed `SOOSPX` challenge.

### The app (Android, GitHub #684 phone side)

The soos Android app (`android/`, package `org.soos.remote`) implements this contract inside its
proximity token (`Docs/PROXIMITY_PAIRING.md` "The phone contract"); it runs only while the owner
has turned the proximity token on, and needs Android 12 or later and a screen lock. On a phone
without a secure screen lock (PIN, pattern or password) the token does not start, and no key is
made or deleted: the service checks `KeyguardManager.isDeviceSecure` before any key work, and the
switch shows "Off: set a screen lock on this phone first (PIN, pattern or password). The key of
the proximity token needs one."

- **GATT.** `ProximityService` adds the two characteristics to the soos service next to the key
  characteristic: challenge `PROPERTY_WRITE` with `PERMISSION_WRITE_ENCRYPTED_MITM`, response
  `PROPERTY_READ` with `PERMISSION_READ_ENCRYPTED_MITM`. A challenge is taken only from a write
  with response (a long, prepared write is buffered per central, in order, at most 71 bytes); a
  malformed value is answered `GATT_FAILURE` and changes nothing. Each central has its own long
  write buffer, so another bonded central cannot discard it; the app keeps these buffers for at
  most four centrals (the oldest goes first), and a central's buffer ends with its link.
- **Strict parsing** (`TapChallenge.parse`, pure Kotlin, the rules of
  `soos_proximity::ProximityChallenge::decode`): exactly 71 bytes, magic `SOOSPX`, version 1, a
  nonce that is not all-zero, `expires - issued` (unsigned) between 1 and 5,000 ms. Nothing else
  is ever signed.
- **Lifetime.** A challenge lives `expires - issued` from the phone's own receipt time (monotonic
  clock), never from the PC's clock; a new challenge replaces the old one as the live challenge.
- **Prompt.** While a challenge is live the app shows the notification **"Unlock <PC name>?"**
  (`<PC name>` is the first label of the paired `soos-remote` origin's host, else "your PC"). It
  uses a silent low-importance channel (no sound, no pop-up: a prompt that buzzes every 2 s would
  train the owner to tap by habit), and is private on the phone's lock screen. Its only action,
  **Unlock**, opens the unexported `ProximityTapActivity`.
- **One steady notification per PC** (GitHub #913). The PC writes a new challenge about every
  2 s, each living at most 5 s. The app posts the notification once for a PC and never posts it
  again while that PC's challenges keep coming (no flashing always-on display, no re-sorting).
  It has no timeout and shows no time. It is removed only after a grace period of 8 s
  (`TapNoticeRule.GRACE_MS`) with no live challenge, after a successful unlock, when the token
  stops, or when the challenge comes from another PC (which posts that PC's notification). A tap
  during the grace period, with no live challenge, signs nothing and fails quietly. The rule is
  the pure `TapNoticeRule` in `ProximityTap.kt`, tested by `TapNoticeRuleTest` (JVM). The rule
  lives in memory: a notification left by an app process that was killed or crashed is removed
  by the first tap on it (no live challenge, and the rule of the new process shows nothing). A
  notification the owner swipes away is not posted again while that PC's challenges keep coming;
  it comes back only at the first challenge after a pause of at least the grace period (for
  example once the phone has left and come back, or after the PC was unlocked another way and
  locked again). Known limit, kept on purpose: a delete intent would need a second receiver.
- **Confirmation.** The activity asks for the owner's fingerprint (strong biometric) or device
  credential with the framework `BiometricPrompt` (`BIOMETRIC_STRONG | DEVICE_CREDENTIAL`,
  confirmation required, permission `USE_BIOMETRIC`), with the signing key's `Signature` as its
  crypto object. Only `onAuthenticationSucceeded` signs, and only the challenge that is live at
  that moment and came from the same central as the one shown; a cancelled prompt, an error or an
  expired challenge signs nothing. If the Keystore or the prompt fails in an unexpected way while
  the signer is prepared (a `RuntimeException`, for example a `ProviderException` of a StrongBox),
  the activity does not crash: nothing is signed, the exchange is cleared (the live challenge, a
  stored answer, a long read in progress, the long writes; the links keep their MTU) and the
  notification is removed.
- **Only the fingerprint sheet** (GitHub #913). `ProximityTapActivity` is transparent (theme
  `Theme.Soos.Tap`: translucent, no background, no dim, no animation) and sets no content view,
  so a tap shows the system fingerprint sheet over whatever was on screen, and nothing else. On
  success the notification is removed at once and a small label **"Unlock sent to <PC name>."**
  shows at the bottom of the screen for 1.5 s, then the activity finishes. A missing or unusable
  key shows the "pair this phone once more" text the same way, the one outcome the owner must act
  on. Every other outcome fails quietly: a cancelled or failed authentication, an expired
  challenge, Android below 12 and an unexpected failure finish at once with no page. Since the
  first real-hardware run, the earlier "Not unlocked: signing failed." text is no longer shown
  (ADR item (18)). After a cancelled or failed prompt the notification stays (it is no longer
  auto-cancelled), so the owner can tap again.
- **Key.** The Keystore key `soos-proximity-v2` (P-256, `PURPOSE_SIGN`, SHA-256, StrongBox when
  present, else the TEE) requires user authentication for **every** use
  (`setUserAuthenticationRequired(true)`, `setUserAuthenticationParameters(0, AUTH_BIOMETRIC_STRONG
  | AUTH_DEVICE_CREDENTIAL)`): the Keystore itself refuses a signature without a fresh
  authentication, so even a bug in the app cannot sign silently. A new fingerprint does not
  invalidate it (`setInvalidatedByBiometricEnrollment(false)`: the device credential is accepted
  anyway, so invalidation would add nothing but a forced re-pair). It is also the key served over
  GATT at pairing.
- **Upgrade: pair the phone again.** The first app version (#682) made `soos-proximity-v1`
  without an authentication rule. The app deletes that key when the proximity token starts and
  serves the v2 key, so the key the PC paired no longer matches offset 78 of the answers (the PC
  refuses them as `unpaired_key`). After updating the app, pair the phone again once:
  `sudo soos-admin proximity unpair`, then `sudo soos-admin proximity pair`.
- **Answer.** The DER signature of the Keystore is converted to raw `r || s` (strict DER parser),
  the 207-byte `SOOSPR` answer is built (`TapAnswer.encode`), and it is served for **one** read.
  The read at offset 0 by the central that wrote the signed challenge takes it; any other bonded
  central reads empty without consuming it and without ending a long read in progress. An answer
  expires with its challenge. A failed write or execute-write of the challenge is answered
  `GATT_FAILURE`.
- **One read, then empty.** On a link whose ATT MTU carries the 207 bytes in one response (BlueZ
  asks for 517), the read at offset 0 consumes the answer. On a smaller MTU the Read Blob requests
  of that same long read get the rest: each must start at least one full response (the MTU less
  one byte) after the previous one, and the response that carries the last bytes consumes the
  answer. Any other request (offset 1, the same offset again, an earlier one, one past the end), a
  link that goes down or comes up, and the challenge's expiry consume it too. A consumed answer
  reads empty at every offset: the empty value at offset 0 and `GATT_INVALID_OFFSET` at any later
  one, exactly like a characteristic that never held an answer. Only a copy that a read has taken
  is consumed by a link change: an answer nobody has read yet stays for its central until the
  challenge expires, so the PC can reconnect and read it. The app learns the MTU of each link
  from `onMtuChanged` (kept for at most four centrals, forgotten when the link changes) and
  assumes the ATT default of 23 until then. The assumed MTU is never above the real one, so a
  correct long read is never refused.
- **Limit of "one read".** The app assumes 23 for a link whose MTU it does not know. That
  happens when the MTU was exchanged before the app opened its GATT server (for example the
  owner turned the proximity token off and on while the PC stayed connected), and when four other
  centrals, bonded or not, have reported an MTU since (only the four latest reports are kept). On
  such a link a read that in fact carried the whole answer does not look finished. Until the
  challenge expires (at most 5 s) the same central can then send at most nine more requests, at
  offsets that each lie at least 22 bytes after the previous one (22, 44, up to 198), and each
  returns the rest of the answer from its offset; a request at any other offset ends it. Only
  the bonded central that wrote the challenge can do this, and the PC refuses such a second copy
  as `duplicate`.
- **Nothing logged**: no logging call, no address, no key, nonce or signature in the app.
- **Tests.** `ProximityTapTest` (JVM) pins the parser, the encoder, the DER conversion, the
  lifetime and one-read machine and a shared vector, which the daemon test
  `proximity_tap_phone_vector_tests` decodes as a `TapResponse` and verifies with the PC's
  `P256Verifier`; `soos-invariants::android_tap_unlock_contract` pins the rest statically,
  including the name of every JVM test of `ProximityTapTest` and `ProximityTest`
  (matrix PTA1–PTA13).

## 4. Relay residual (stated plainly)

Bluetooth Low Energy has no secure distance bounding. Someone next to the locked PC with a radio
relay, and an accomplice next to the owner, can forward the PC's challenge to the owner's phone
and the answer back. If the owner then taps "Unlock" on a prompt they did not expect, the PC
unlocks while the owner is far away. The explicit tap stops a silent relay; it does not stop an
owner who taps by habit. The 5 s lifetime, the `Near` check (which a relay can also fake by
amplifying the signal) and the lockout limit the window, not the attack. Secure ranging
(Bluetooth 6.0 channel sounding) would close it and needs new hardware on both sides. The owner
accepted the relay residual for an opt-in feature (question 3 of #684, 2026-12-20): the feature
ships, stays **off by default** on the PC, and whoever turns it on accepts this residual. The app
keeps the prompt silent and asks for a biometric or the device credential on every tap, so an
unlock needs a deliberate action on the phone, not a reflex on a ringing notification.

## 5. What it never does

- It never unlocks `sudo`, `su`, polkit or a login: only the locked seat session.
- It never runs in lost mode or with a key mode that requires the security key.
- It never makes a call while the phone is away, uncertain or Bluetooth is off.
- It never runs at all with `tap_unlock = false`.

## 6. Not built yet

- **Hardware validation** still open after the first real-hardware run of 2026-12-23 (section
  7): Android 12, 13 and 14 (the app is built and tested in CI, #735 shell); the StrongBox and
  the TEE key paths (which one the test phone used was not recorded); the path of the
  activity notice from a real tap to a second device (section 2; tested with doubles only); the
  shared limit on real hardware; walking away (`near` to `away`, the walk-away lock) and
  `unpair` on real hardware.
- **Wear OS** (owner question 2 of #684): not built.

## 7. Delivered since the first slice

- **A rate limit shared with the remote unlock** (open point (11)(e) of the ADR): built by
  walkthrough 471 (section 2, "Rate limit"; ADR item (16); matrix PTS1–PTS12).
- **First real-hardware run** (2026-12-23, GitHub #913): PC on NixOS (kernel 6.18, BlueZ 5.86,
  Intel adapter, `tap_unlock = true`), phone OnePlus Open on Android API 37. Pairing with the
  six-digit comparison, the key read and the calibration worked (second attempt); after the
  daemon restart the phone went `uncertain` then `near`; with the PC locked the "Unlock <PC>?"
  notification appeared and a tap and a fingerprint unlocked the session, with no network
  involved (matrix PTH1–PTH4). Its PC findings are fixed by walkthrough 476: the classes of a
  failed bond with a `[HINT]` line (`Docs/PROXIMITY_PAIRING.md`), no false "not recognized"
  warning for `tap_unlock` and `tap_unlock_user` (section 1), and `proximity status` without
  root says "unknown (permission denied; run as root)" instead of `INVALID` (matrix
  THF1–THF4; ADR item (17)).
