# Architect Spec — Web Push Freshness and Event Time (GitHub #568, PPHN-03)

Security review 2026-11-10 finding PPHN-03 (INFO), tracking issue #477. Branch
`fix/push-freshness`. ADR 2026-12-12 "Web Push Freshness: Event Time in the Visible Text and a
Worker Check for Late Notifications". Matrix PFR1–PFR6. Walkthrough 393.

## 1. Problem

RFC 8291 encrypts every push to the subscription but has no replay protection: the push service
operator can store a ciphertext and deliver it again later. `sw.js` shows any payload it can
decrypt, and its visible text carries no time, so a replayed "3 wrong passwords" alert or a
replayed "Your PC is back online" notice looks new. On Safari the payload is Declarative Web Push
(`"web_push": 8030`): Safari shows `notification.title` / `body` itself and never runs the
worker unless the message is marked `mutable`, so a worker-only check does not cover the
iPhone. In the other direction the PC's `last_delivery: "delivered"` means only that the push
service accepted the message; the phone never confirms it.

## 2. Payload (server-rendered, `crates/remote/src/push.rs`)

Every payload kind (alert summary, back-online notice, activity notice, test notification):

- top-level `"mutable": true` (W3C Push API, declarative push message): a browser that
  implements Declarative Web Push dispatches a `push` event to the registered worker with
  `event.notification` (the proposed notification) and null `event.data`; the declarative
  notification stays the fallback if the worker does not show one.
- `notification.tag`: the worker's tag of the kind (`soos-alerts`, `soos-online`,
  `soos-activity`, `soos-test`), so the declarative path groups like the worker and the worker
  knows the kind from `event.notification` alone.

Timed kinds (alert summary: `last_unix_ms`; back-online notice: `last_end_unix_ms`):

- `notification.timestamp`: the event time in Unix milliseconds (a standard declarative and
  `NotificationOptions` member), for display only.
- `notification.data`: `{"t": <the same ms>}`, the only time the worker checks. WebKit's
  declarative parser keeps only `dir`, `lang`, `body`, `tag`, `icon`, the data JSON and
  `silent`, so on Safari `event.notification.timestamp` is the creation time (revision after
  the candid review).
- `notification.body`: the existing text followed by ` · YYYY-MM-DD HH:MM UTC` of the event
  time, in both preview modes. `push::utc_minute_label(ms)` renders it (proleptic Gregorian,
  UTC, total for every `u64`, no dependency). UTC because the companion has no time-zone
  database; the label is for recognising a replay, not for reading the local hour.

Activity notices and the test notification have no event time in their input and are
unchanged apart from `mutable` and `tag` (follow-up in the ADR). The `soos` object and its
`v` (1) are unchanged. The plaintext stays below `MAX_PUSH_PLAINTEXT_BYTES` (1024) for
`u32::MAX` counts and `u64::MAX` times, and `webpush::encrypt` still pads every body to
`PUSH_ENCRYPTED_BODY_BYTES` (1127): the #602 fixed length is untouched.

## 3. Worker (`crates/remote/assets/sw.js`)

- Reads the notification from `event.data.json().notification` (browsers that deliver the raw
  payload) or from `event.notification` (mutable declarative path); the kind from
  `data.soos.kind`, else from the notification's tag.
- New constants mirrored from Rust: `PUSH_TTL_S = 43200` and
  `PUSH_FRESHNESS_SLACK_MS = 3600000` (`soos_remote::PUSH_FRESHNESS_SLACK_MS`).
- For a timed kind, the payload is late when its `notification.data.t` is missing, not a finite number,
  or older than `PUSH_TTL_S * 1000 + PUSH_FRESHNESS_SLACK_MS` relative to the phone clock. A
  late payload still shows one notification (Safari revokes the permission otherwise), with the
  title `soos`, the fixed body `Late or repeated notification — open soos for current alerts`
  and its own tag `soos-late`, so it never replaces a current alert in the tray.
- Fresh payloads are shown as before, with `data.t` passed to `showNotification` as `timestamp`.
- PFR4 fails instead of skipping when `node` is missing and `CI` is set.
- The worker still makes no request on `push` and stores nothing.

## 4. Page (`crates/remote/assets/app.js`)

When `last_delivery` is `delivered`, the push card adds: `The push service accepted the last
notification; the phone does not confirm receipt`. The alerts and offline history of the page
stay the source of truth.

## 5. Not in this slice (ADR follow-ups)

- A per-message sequence number remembered by the worker (needs IndexedDB, forbidden in
  `sw.js` by RMC-S38/RAN-S1) or a phone acknowledgement (the worker makes no request on
  `push`; an acknowledgement route would need its own authentication over Funnel).
- A sent time for activity notices and the test notification.

## 6. Invariants and tests

- PFR1 `push_tests`: exact stamped alert payloads (body suffix, `timestamp`, `tag`, `mutable`),
  `utc_minute_label` known answers and totality.
- PFR2 `offline_tests`: exact stamped back-online payloads.
- PFR3 `push_padding_tests`: every stamped payload still encrypts to 1127 bytes and stays
  below 1024 plaintext bytes at the extremes.
- PFR4 `soos-invariants` `remote_push_freshness_contract`: `sw.js` behaviour under Node `vm`
  (fresh, late, missing time, mutable path, test and activity kinds, no request), skipped
  when `node` is absent.
- PFR5 `soos-invariants`: static contract — constants mirrored, `mutable` in every payload
  struct, `soos-late` tag, no fetch / storage in the push path, page wording.
- PFR6 `push_server_tests` / `offline_server_tests`: delivered payloads carry the stamp.
