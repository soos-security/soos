# Walkthrough 381 — Opaque per-install Web Push topics

- **Date**: 2026-12-12
- **Issue**: GitHub #602 "[RPSH-01] Push metadata discloses alert details and the PC identity to the push
  operator" (security review 2026-11-10, tracking #477), second slice — **Branch**: `fix/push-opaque-topics-slice`
- **Owner decisions**: no section for #602 in the decisions of 2026-12-10; decided under the owner's standing
  instruction (the fix the issue recommends, then the safest remaining option).
- **ADR**: 2026-12-12 "Opaque Per-Install Web Push Topics" (follow-up named by ADR 2026-12-12 "Fixed-Length Web
  Push Bodies", item 5, and walkthrough 377)
- **Matrix criteria**: POT1–POT4

## 1. Finding

After walkthrough 377 every notification body has the same length, but the clear-text `Topic` header still named
the message kind: `soosalerts` (failed-password alert), `soosonline` (back online), `soosactivity` (passkey change,
Funnel unlock, intruder alarm) and `soostest`. A push operator could build a per-PC history of alerts, offline
periods and tests from the header alone. Other fixed names would not help: the source is public.

## 2. Change

- `crates/web-crypto/src/lib.rs`: `PUSH_TOPIC_LEN = 24`, checked at compile time against
  `soos_push_protocol::MAX_TOPIC_LEN` (32, the RFC 8030 limit).
- `crates/web-crypto/src/webpush.rs`: `VapidKey::message_topic(label)` runs HKDF-SHA-256 with the salt
  `soos web push topic v1`, the 32-byte VAPID private scalar as input keying material and the kind label as info,
  and renders the first 12 bytes as 24 lowercase hex digits. Only the private scalar keys it, so the public key
  `k` the operator sees in every `Authorization` header does not reveal the mapping.
- `crates/remote/src/push.rs`: one line in `build_request`, `topic: Some(key.message_topic(topic)?)`. The four
  `PUSH_*_TOPIC` constants in `crates/remote/src/lib.rs` keep their names and values; their documentation now
  calls them kind labels (derivation inputs, never sent).
- `Docs/REMOTE_COMPANION.md`: section 2d describes the opaque topics, and a new paragraph next to
  `soos-remote push reset` explains what happens to pending messages after a key reset; sections 2d (activity
  notices), 2j and the residual list no longer say the topic names the kind. `Docs/WEB_CRYPTO_CRATE.md` lists the
  new constant and method.

## 3. Collapse semantics and key reset

The same key and label always give the same value, so an undelivered message is still replaced by a newer one of
the same kind (RFC 8030 section 5.4), also across service restarts, and the four kinds keep four values (a test or a
back-online notice never replaces an undelivered alert). `soos-remote push reset` draws a new key and removes every
subscription: the topics change with the key, and messages still pending for the removed devices are neither
replaced nor withdrawn; they are delivered to, or expire after the 12-hour TTL at, subscriptions the PC no longer
uses.

## 4. Tests

- `soos-web-crypto` `webpush_tests`: POT1 (known answer for the RFC 8291 Appendix A key, shape, stability across a
  key reload) and POT2 (four kinds, two keys, eight distinct values; no topic inside `k`).
- `soos-remote` `it::push_server_tests::test_pot3_wire_topics_are_opaque_per_install`: the alert summary and the
  test notification carry `message_topic` of the stored key, never a label, and the sender frame accepts them.
- `soos-invariants` `remote_push_contract::test_pot4_topics_are_opaque_and_documented`: `build_request` is the
  only production place that sets a topic and sends the derived value; the derivation keys HMAC with the private
  scalar under its own salt; the documentation names the opaque topics and the key-reset behaviour.
- Test harness (`crates/remote/tests/common/push.rs`): every harness binds its `FakeTransport` to the push store of
  the service it serves (setup only); `calls_with_topic(label)` selects the calls whose wire topic is the derived
  value of `label`, and `wire_topic(label)` returns that value. Nine assertions that compared a recorded wire
  topic with a label now compare it with `wire_topic(label)` (five in `push_server_tests`, four in
  `offline_server_tests`); the assertions that pin the label constants are unchanged.

## 5. Residual

The operator still sees that one PC (one VAPID key) uses up to four recurring opaque topics, with their timing and
frequency, plus the other delivery metadata of section 2d (fixed size, urgency, TTL, VAPID `sub` and `k`,
address). The VAPID `sub` default is unchanged (ADR "Fixed-Length Web Push Bodies", item 4).
