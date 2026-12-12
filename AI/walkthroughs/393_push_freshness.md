# Walkthrough 393: Web Push Freshness and Event Time

Security review 2026-11-10 finding PPHN-03 (INFO), GitHub #568, tracking issue #477. Branch
`fix/push-freshness`. ADR 2026-12-12 "Web Push Freshness: Event Time in the Visible Text and a
Worker Check for Late Notifications". Spec `AI/architect_spec_push_freshness.md`. Matrix rows
PFR1–PFR6.

## Context

RFC 8291 encryption stops the push service from reading or changing a notification. It does not
stop the operator from delivering a stored ciphertext again. The service worker showed any payload
it could decrypt, and the visible text had no time, so a replayed "3 wrong passwords" alert or
"Your PC is back online" notice looked new. The payload is Declarative Web Push: Safari shows its
title and body without running the worker unless the message is `mutable`, so a check in `sw.js`
alone would not cover the iPhone. On the PC, `delivered` meant only "accepted by the push
service".

## Change

- `crates/remote/src/push.rs`
  - New `utc_minute_label(unix_ms)`: `YYYY-MM-DD HH:MM UTC`. It handles every `u64` and needs no
    dependency.
  - Alert summaries and back-online notices end their body with ` · <UTC minute>` of the event
    (`last_unix_ms`, `last_end_unix_ms`), in both preview modes, and carry it as
    `notification.timestamp` (display) and `notification.data` `{"t": <ms>}` (checked).
    WebKit's declarative parser drops `timestamp`, so on Safari `event.notification.timestamp`
    is the creation time; only `data` survives (found by the candid review).
  - Every payload gets `"mutable": true` and `notification.tag` (`soos-alerts`, `soos-online`,
    `soos-activity`, `soos-test`). The `soos` object is unchanged.
- `crates/remote/src/lib.rs`: new `PUSH_FRESHNESS_SLACK_MS` (1 h).
- `crates/remote/assets/sw.js`
  - It reads the notification from `event.data` (raw payload) or `event.notification` (the
    mutable declarative path, where `event.data` is null).
  - The kind comes from `soos.kind`, else from the tag.
  - An alert or back-online notice is late when its `data.t` time is missing or invalid, or older than
    `PUSH_TTL_S` plus the slack; `notification.timestamp` is never trusted. A late one is shown as "soos — Late or repeated notification —
    open soos for current alerts" under the tag `soos-late`.
  - Fresh notifications are shown as before, now with their `timestamp`.
- `crates/remote/assets/app.js`: when the last delivery is `delivered`, the push card says that
  the push service accepted it and that the phone does not confirm receipt.
- `Docs/REMOTE_COMPANION.md` section 2d: new paragraph "Late and repeated notifications".

## Padding

The stamp stays inside the #602 fixed length. The worst-case plaintext is still below 1024 bytes,
and every body is still 1127 bytes (PFR3).

## Tests

- `push_tests`: label known answers (PFR1) and the alert stamp in both modes at the extremes.
- `push_padding_tests::test_pfr3_stamped_payloads_keep_one_body_length` (PFR3).
- `soos-invariants` `remote_push_freshness_contract`:
  - PFR4 loads `sw.js` in Node's `vm` module and dispatches 21 scripted pushes. The 24-hour-old
    alert is the issue's regression case, also in a WebKit model (`timestamp` = now, the old time
    only in `data`). The test is skipped when `node` is missing, except in CI (`CI` set), where it
    fails.
  - PFR5 checks the static wiring and traceability.
- Assertions changed because the issue requires a new visible text and payload shape (listed old →
  new in the ADR, item 8):
  - the exact payload helpers of `push_tests` and `push_server_tests`;
  - the back-online payload test of `offline_tests`;
  - three back-online bodies in `offline_server_tests`.

## Not done (ADR follow-ups)

- A sequence number in the worker: it would need IndexedDB, and the worker must store nothing.
- A receipt from the phone: the worker makes no request on push, and a receipt route would need
  its own authentication.
- A time for activity and test notices.

## Hardware check (owner)

Use an iPhone home-screen app on iOS 18.4 or later, and an Android Chrome device.

1. Send a test notification.
2. Type a wrong password at the lock screen. The notification body ends with the UTC time.
3. On Safari versions that implement `mutable`, the worker shows the alert. On versions that do
   not, Safari shows the declarative text, which carries the same time.
