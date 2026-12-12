# Walkthrough 403: Web Push Sequence Numbers and Delivery Receipts

GitHub #568, follow-ups (a) and (b) of item 7 of the freshness ADR (PR #798). Owner decision of
2026-12-12 on the issue: implement both. Branch `feat/push-sequence-receipt`. ADR 2026-12-12
"Web Push Sequence Numbers and Authenticated Delivery Receipts", which amends ADR 2026-12-12
"Web Push Freshness: Event Time in the Visible Text and a Worker Check for Late Notifications".
Spec `AI/architect_spec_push_sequence_receipt.md`. Matrix rows PSQ1–PSQ9.

## Context

PR #798 put the event time in every alert and back-online notice, and the worker shows a message
older than the 12-hour TTL plus one hour as "Late or repeated notification". Inside that window
the push service operator could still replay or reorder a message, and activity and test
notices had no bound. On the PC, "delivered" only meant "accepted by the push service". Both
follow-ups were deferred because the worker contract (RMC-S38, RAN-S1) forbade storage and
push-time requests. The owner allowed one integer per origin and asked for an authenticated
receipt.

## Change

- `crates/push-core`
  - In `push.rs` (the crate keeps its two modules, SPL20): `ReceiptKey`, `PushStamp`,
    `receipt_tag` (HMAC-SHA-256 over the endpoint and the number, 16 bytes, 22 base64url
    characters), `receipt_matches` (constant time) and `next_sequence` (max of previous + 1 and
    the send time, capped at 2^53 − 1).
  - The `0600` push store gains an optional `receipt_key` and a `seq` per subscription. Both are
    omitted when absent, so older stores read and write as before. `PushStore::next_stamp`
    draws the next number (and the key, the first time) in one locked atomic write.
    `PushStoreFile::verify_receipt` accepts a tag only for a number issued to that subscription.
  - `NotificationData { t, s, r }` replaces `EventTime { t }`. New `*_payload_stamped` builders;
    the unstamped builders keep their exact bytes.
  - `PushView.receipt` (`{unix_ms, current}`), present only after a receipt.
  - New dependencies of the crate: `hmac`, `sha2`, `subtle` (already in the workspace).
- `crates/remote`
  - `POST /api/push/receipt` (`Route::PushReceipt`, `X-Soos-Action: push-receipt`, body at most
    128 bytes, 12 receipts per minute). It is not public on the Funnel and needs no tailnet web
    session. A valid tag records the receipt time for that device, in memory. Nothing is logged.
  - The dispatcher stamps every message before building it. The store write runs inline, like
    the dispatcher's store read. Only a locked store falls back to the retry loop. A stamping
    failure is a build failure, so no message leaves unstamped or with a reused number.
  - `sw.js`: one delimited delivery block holds the IndexedDB sequence store (one database, one
    store, one key, the number only, read-compare-write in one transaction) and `postReceipt`.
    The push listener checks the number, shows the notification, then sends one receipt for a
    current sequenced message. A failure is silent. Invalid stamps are late. A message without a
    number, or a browser without usable IndexedDB, falls back to the time check.
  - `app.js`: the push card says "Delivered to the phone at …", "Every device confirmed the last
    notification, latest at …" or "not yet confirmed by the phone (last delivered to the phone
    at …)". Without a receipt it keeps the #798 text.
- `Docs/REMOTE_COMPANION.md`: section 2d and the route table.

## Design Choices

- **One number per origin on the phone, numbers per subscription on the PC.** The worker keeps one
  integer, so a new subscription must not restart at 1. The time floor makes every new, renewed
  or reset subscription start above anything the phone remembers.
- **IndexedDB, not the Cache API.** Only IndexedDB gives an atomic read-compare-write, so two
  pushes handled at once cannot both pass with the same number.
- **A per-message tag derived from a key, not a stored token.** The server must put the tag in
  every payload, so it cannot keep only a hash of a fixed token. A key from which each message's
  tag is derived stores no presented token and limits a leaked tag to one message.
- **Funnel.** The route is not added to the Funnel allow-list. A Funnel phone without a web
  session sends no receipt, and the card keeps the "does not confirm receipt" text.

## Contract Changes (old → new)

The owner decision lets the worker store one integer and make one request on push. The
storage and request bans stay on every line of `sw.js`; the one delimited delivery block is
exempt from exactly two of them, `indexedDB` and `fetch(` (`SW_DELIVERY_EXEMPT`, applied by
`sw_checked_for`, pinned by PSQ8). Every other ban (`importScripts`, `eval(`, `Function(`,
`innerHTML`, `caches`, `localStorage`, `globalThis`, `Reflect.`, `document.cookie`, …) still
covers the whole worker, the block included. This narrowing follows the candid review (M1).

- RMC-S38 (`remote_push_contract`): `!sw.contains(forbidden)` →
  `!sw_checked_for(&sw, forbidden).contains(forbidden)` (only `indexedDB` is checked outside
  the block).
- RAN-S1 (`remote_android_contract`): `!code.contains(forbidden)` →
  `!checked_for(forbidden).contains(forbidden)` (the same rule, comments stripped). The doc line
  "issues no request and stores nothing" now applies outside the block.
- RAN-S2: `call_count(&code, "fetch") == 1` "exactly one fetch( in sw.js" →
  `call_count(&outside_delivery_block(), "fetch") == 1` "… outside the delivery block". Its
  final ban loop: `code` → `checked_for(forbidden)`.
- PTR-S4 (`remote_tour_contract`): for `sw.js`, the text checked → `sw_checked_for(&text,
  forbidden)` (only `indexedDB` outside the block).
- PFR5 (`remote_push_freshness_contract`): the four bans → `sw_checked_for` (only `indexedDB`
  outside the block). `data: Option<EventTime>` with `struct EventTime { t: u64 }` →
  `data: Option<NotificationData>` with `t: Option<u64>`.
- RSH-S8c (`remote_security_hardening_contract::test_rsh_s8c_worker_names_the_replaced_endpoint`):
  "still exactly one `fetch(`" in `sw.js` → exactly one outside the block.
- `intruder_alarm_contract::test_ia1c_accepts_body_lists_disarm_not_arm`: "ten body routes" →
  "eleven body routes".
- SPL20 (`crate_split_contract`): the closed API list of `soos-push-core`'s `push.rs` grows from
  35 to 45 names. The new names are `PushStamp`, `ReceiptKey`, `next_sequence`,
  `receipt_matches`, `receipt_tag`, `PushReceiptView` and the four `*_payload_stamped`
  builders. Each is re-exported at `soos_remote::push`. The crate keeps exactly its two
  modules. Its closed dependency list gains `hmac`, `sha2` and `subtle`, all already
  workspace dependencies.
- `push_server_tests` (`test_rwp_live_attempt_sends_one_coalesced_notification`, detailed and
  generic; `test_rwp_test_notification`): the exact delivered-payload expectations compare the
  payload after its stamp is checked (a positive `s`, a 22-character `r`) and removed.

No other assertion changed. PFR4 runs unchanged: its payloads carry no stamp.

## Candid Review Follow-Ups

- M1: the migrations above, narrowed to `indexedDB` and `fetch(`.
- m1: at the bound of tracked devices, a track of a device no longer stored gives way first
  (`test_psq6_tracks_of_removed_devices_give_way_first`).
- m2: the ADR and section 2d document that a backward PC clock step makes a renewed or reset
  subscription's messages show as late until the clock catches up. This fails closed.
- m3: invalid bodies spend only a pre-read bound of 120 requests a minute; each device has its
  own budget of 12 valid receipts. The PSQ6 rate test was rewritten for this (it was new on this
  branch): twelve wrong tags are now followed by a `200` instead of a `429`. A flood above 120
  a minute can still delay the display; the ADR accepts it.
- Suggestion: a declared `Content-Length` above 128 bytes is `413` before the body is read.

## Tests

- `soos-remote` `it::push_receipt_tests` (PSQ1–PSQ4) and `it::push_server_tests::test_psq5`–`7`.
- `soos-invariants` `remote_push_freshness_contract::test_psq8` (static wiring) and `test_psq9`.
  PSQ9 runs eight worker scenarios under Node `vm`, with a fake IndexedDB kept across the
  pushes of a scenario: current, repeated and older numbers, a rejected and a thrown receipt, a
  broken and an absent IndexedDB, invalid and missing stamps, a late stamped alert, and the
  declarative path.

## What Only a Real Phone Can Verify

- IndexedDB in each browser's service worker, Safari above all. There, a mutable declarative
  message runs the worker, and IndexedDB may be cleared under storage pressure. A cleared store
  only makes the next message current again.
- That the receipt `fetch` completes inside the push event's lifetime on iOS and Android.
- The Funnel case: a phone with an expired web session sends no receipt.
