# Walkthrough 288 — Carried Alert Summaries Are Re-Sent on a Timer

- **Date**: 2026-12-03
- **Issue**: GitHub #603 `RPSH-02` (security review 2026-11-10, tracking issue #477) — no
  backlog id (GitHub-only review finding) — **Branch**: `fix/push-carry-flush`

## 1. Context & Objectives

A failed-password summary that could not be delivered (sender down, DNS or network failure,
push service 5xx) was retried after 5 s and 30 s, then folded into a per-endpoint carry. The
carry was only sent with the next new summary, so an attacker who cut the network during a
burst and waited about 40 s kept the owner from ever hearing about it unless another failed
attempt followed.

## 2. Changes (`crates/remote`)

- `lib.rs`: `PUSH_CARRY_FLUSH_MS` (15 min). Like the retries, these re-sends are outside the
  scheduler's `PUSH_MAX_PER_HOUR` budget: at most four extra deliveries per hour and endpoint,
  only while a summary is undelivered.
- `push.rs`: the dispatcher arms `carry_flush_ms` while a carry exists and wakes for it;
  `send_carry` re-sends each carried summary once (endpoints with a pending retry are left to
  that retry). A failure folds the summary straight back into the carry (no 5 s / 30 s
  retries), so the next flush tries again 15 minutes later. A due summary is handled first and still
  merges the carry, so the two never go out as separate notifications.
- `Docs/REMOTE_COMPANION.md`: the counts are re-sent on their own every 15 minutes.

The interval is longer than every window the existing push contracts observe after a failed
delivery (at most 600 s), so their exact call counts are unchanged.

## 3. Tests

`crates/remote/tests/push_server_tests.rs`, new test
`test_rpsh02_carried_summary_is_resent_without_a_new_attempt`: three failed deliveries, then
the network is back and no new attempt happens; the fourth delivery comes at the flush
interval, is delivered, and nothing is re-sent afterwards. It failed before the change.
