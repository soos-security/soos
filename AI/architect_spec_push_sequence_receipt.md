# Architect Spec — Web Push Sequence Numbers and Delivery Receipts (GitHub #568 follow-ups)

Follow-ups (a) and (b) of item 7 of ADR 2026-12-12 "Web Push Freshness: Event Time in the
Visible Text and a Worker Check for Late Notifications" (PR #798). Owner decision of 2026-12-12
on GitHub #568: implement both, with a minimal bounded worker store (one integer per origin, no
message content). Branch `feat/push-sequence-receipt`. ADR 2026-12-12 "Web Push Sequence Numbers
and Authenticated Delivery Receipts". Matrix PSQ1–PSQ9. Walkthrough 403.

## 1. Problem

The event time bounds a replay to the 12-hour TTL plus one hour of slack. Inside that window the
push service operator can still deliver a stored message again, or reorder messages, and the
untimed kinds (activity, test) have no bound. On the PC, `last_delivery: "delivered"` means only
that the push service accepted a message; nothing says that the phone got it.

## 2. Types (`soos-push-core`)

- `lib.rs`: `MAX_PUSH_SEQUENCE = 2^53 − 1`, `PUSH_RECEIPT_TAG_BYTES = 16`,
  `PUSH_RECEIPT_TAG_CHARS = 22`, and a const assertion that four longest subscriptions with
  their numbers and both keys fit `MAX_PUSH_STORE_BYTES`.
- `push.rs`, a new receipt section (the crate keeps exactly its two modules, SPL20): `ReceiptKey` (32 bytes, `Zeroizing`, no `Debug`; `generate`, `parse`
  canonical base64url only, `encode`), `PushStamp { seq, receipt }` (no `Debug`),
  `receipt_tag(key, endpoint, seq)` = base64url(HMAC-SHA-256(key, "soos web push receipt v1" ‖ 0 ‖
  endpoint ‖ 0 ‖ seq_be)[..16]), `receipt_matches` (length and alphabet first, then
  `subtle::ConstantTimeEq`), `next_sequence(previous, now_ms)` = max(previous + 1, min(now_ms,
  MAX)), `None` beyond `MAX_PUSH_SEQUENCE`.
- `push.rs` store: optional `receipt_key` at the top level and optional `seq` per subscription
  (both omitted when absent or 0, so a store of an earlier version reads and writes unchanged).
  `PushStoreFile` gains private `receipt_key` and `sequences`; `sequence(endpoint)` and
  `verify_receipt(seq, tag) -> Option<PushEndpoint>` (`1 <= seq <= sequence`, every subscription
  checked). `PushStore::next_stamp(endpoint, now_ms, random) -> Result<Option<PushStamp>>`: one
  locked atomic update; draws the key on first use; `Ok(None)` for an endpoint no longer
  stored; `PushStoreError::Exhausted` (new) at the bound; `Random` when the key cannot be drawn.
  Store version stays 1; `load_or_create` and `reset` are unchanged (no key at creation).
- Payloads: `NotificationData { t, s, r }` (each `Option`, skipped when `None`) replaces
  `EventTime { t }`. New `alert_payload_stamped`, `back_online_payload_stamped`,
  `activity_payload_stamped`, `test_payload_stamped`; the unstamped builders keep their exact
  bytes.
- View: `PushView.receipt: Option<PushReceiptView { unix_ms, current }>`, skipped when `None`.

## 3. Companion (`soos-remote`)

- `lib.rs`: `ACTION_PUSH_RECEIPT = "push-receipt"`, `MAX_PUSH_RECEIPT_BODY_BYTES = 128`,
  `PUSH_RECEIPT_WINDOW_MS = 60_000`, `PUSH_MAX_RECEIPT_ATTEMPTS_PER_WINDOW = 120` (every request,
  before the body), `PUSH_MAX_RECEIPTS_PER_WINDOW = 12` (valid receipts per device; candid review
  m3).
- `routes.rs`: `Route::PushReceipt`, `PUSH_RECEIPT_PATH = "/api/push/receipt"`, a `POST` body
  route (`accepts_body`: eleven routes), `check_push_csrf` accepts `push-receipt`. Not in
  `is_funnel_public`, not in `requires_tailnet_session`.
- `server.rs`: `push_receipt`: CSRF → push enabled → available → receipt rate limit → bounded
  body → `PushRuntime::receipt`.
- `push.rs`: `build_request` stamps first (`next_stamp`, inline, retry loop only on `Locked`),
  a stamping failure is a build failure (alerts fold into the carry). The status keeps, per
  device (at most `MAX_PUSH_SUBSCRIPTIONS`), the newest accepted and receipted numbers and the
  receipt time. `receipt(body)`: 413 / 400 / 503 / 403 `forbidden` (no match) / 200
  `receipt_recorded`; never logs.

## 4. Worker (`sw.js`) and page (`app.js`)

- One delimited block (`// soos-delivery-block:begin` … `:end`) holds the IndexedDB sequence
  store (`soos-push` / `sequence` / `highest`, one `readwrite` transaction: read, compare,
  write) and `postReceipt` (one `fetch(RECEIPT_PATH)`, same origin, no-store, 10 s abort, body
  bounded by `RECEIPT_BODY_LIMIT`).
- `readNotification` reads `data.s` and `data.r`: both valid → sequenced; any present but invalid
  → late; both absent → time check only. The push listener: `checkSequence(read)` →
  `showNotification` → `sendReceipt(shown)` (only for a sequenced message shown as current;
  failures silent). Storage failure → the time check alone decides.
- The card: `pushReceiptText(view.receipt, count)`; the no-receipt text is unchanged.

## 5. Security invariants

- The tag is the only credential of the route and grants nothing else; it is checked in one
  place; no tag, body or payload is logged; no cookie is set.
- Bounded everything: body 128 bytes, 12 receipts per minute, ≤ 4 tracked devices, one stored
  integer on the phone, numbers ≤ 2^53 − 1, store ≤ 16 KiB.
- Fail closed: invalid stamps are late; an exhausted or unwritable counter sends nothing.
- #602: every stamped payload encrypts to 1127 bytes.

## 6. Tests (matrix)

- PSQ1 `push_receipt_tests`: `next_sequence`, tag binding and refusals, key parsing.
- PSQ2 stamped payload members and equality with the unstamped payload otherwise.
- PSQ3 fixed length, worst case included.
- PSQ4 counter and key persistence across a restart, bounds, `verify_receipt`.
- PSQ5 `push_server_tests`: delivered messages stamped, numbers increase across a restart.
- PSQ6 receipt route: authentication by tag, refusals, Funnel needs a session, view, rate limit.
- PSQ7 the tag grants nothing else.
- PSQ8 `soos-invariants`: static wiring of the block, the route and the docs.
- PSQ9 `soos-invariants`: `sw.js` scenarios under Node `vm` with a fake IndexedDB.
