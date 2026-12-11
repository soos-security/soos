# Walkthrough 346 — Acknowledged failed-password alerts stay listed for 24 hours

- **Date**: 2026-12-11
- **Issue**: GitHub #563 (review finding PINT-02, tracking #477) — **Branch**: `fix/alerts-ack-keep-history`
- **Owner decisions**: 2026-12-10, #563 Q1 a (an "Acknowledged" section in the web and Android app
  for 24 h) and Q2 a (the same rule for every acknowledgement)
- **Matrix criteria**: AKH1 to AKH8; ADR 2026-12-11 "Acknowledged Failed-Password Alerts Stay Listed
  for 24 Hours"

## 1. Context

`POST /api/alerts/ack` needs a web session and CSRF headers that any non-browser client sets. The
acknowledgement deleted the records, and after a restart the persisted marker discarded their replay.
Someone holding a stolen Funnel session cookie could therefore erase the alert view the owner reads
on the phone, without any passkey.

## 2. Change

- **`crates/remote/src/lib.rs`**: `MAX_ACKNOWLEDGED_ALERTS` (32) and
  `ACKNOWLEDGED_ALERTS_RETENTION_S` (= `HISTORY_REBUILD_WINDOW_S`, 24 h).
- **`crates/remote/src/alerts.rs`**:
  - `AlertBook` gains a bounded `acknowledged` list.
  - `acknowledge` moves the covered records there instead of dropping them. The high water and
    marker logic is unchanged, and the marker ignores the list.
  - A replay covered by the loaded marker (rule R) still returns `Recorded::Discarded`, but it is
    coalesced into the list.
  - `expire_acknowledged(now_us)` drops the records whose newest attempt is more than 24 h old. The
    runtime applies it on every view.
  - `AlertsView` gains `acknowledged` (newest first, same record fields).
  - Coalescing and record creation are factored into `coalesce_into` and `new_record`, which both
    lists share.
- **`crates/remote/assets/`**: `app.js` builds a "Acknowledged in the last 24 hours" title and an
  `alerts-acknowledged` list at run time, before the *Acknowledge* button, with no markup id (like
  the battery line and the offline card), both hidden while empty. `renderAlerts` clears each list
  and fills it through `appendAlertItems` (textContent only). `style.css` mutes the acknowledged
  rows with the `--text-muted` role token. `index.html` is unchanged, so the pinned id sets of
  RMC-S50 and RMO-S12 stay as they are. The Android app is a Trusted Web Activity of this page,
  so it shows the same section.
- **Docs**: `Docs/REMOTE_COMPANION.md` §2c (routes, the acknowledgement paragraph) and §8 (stolen
  Funnel session limits); ADR 2026-12-11; matrix AKH1 to AKH8.

## 3. Tests (written first)

- `alerts_tests.rs`:
  - `test_rmc_alerts_acknowledged_constants`
  - `test_rmc_alerts_book_acknowledge_keeps_records_as_acknowledged`
  - `test_rmc_alerts_book_acknowledged_retention_and_bound`
  - `test_rmc_alerts_book_covered_replay_is_listed_as_acknowledged`
- `alerts_server_tests.rs`: `test_rmc_alerts_ack_keeps_acknowledged_entries_visible`. A Funnel
  session acknowledges, the entries stay in `acknowledged`, and they are still there after a restart.
- **Contract extension**: the exact view key sets (`test_rmc_alerts_view_json_shape`, `VIEW_KEYS`,
  `disabled_view`) and the `AlertsView` literal of the shape test gain `acknowledged`. The owner's
  accepted decision Q1 a requires this new key. No assertion was removed or relaxed, and
  `assert_view_shape` now also checks the record keys of `acknowledged`.
- **Contract migration (RMC75)**: `remote_alerts_contract::test_rmc_s43_acknowledged_entries_are_not_kept`
  encoded the superseded "delete the entries" rule. It becomes
  `test_rmc_s43_acknowledged_records_are_moved_not_flagged`: `AlertRecord` still has no
  `acknowledged` field and no record flag exists (the "drop, never flag" intent stays), the
  identifier lives only in `alerts.rs`, the page renders `view.acknowledged` and styles its rows,
  and the §2c and ADR checks stay. The owner's decision explicitly requires this reversal.

## 4. Residuals

- A thief can still move entries out of the unacknowledged summary. The owner still sees them in the
  acknowledged list for 24 h.
- Entries older than 24 h, or beyond the 32 newest, leave the list.
- Push notifications and the journal are unaffected.
- AKH7 is the owner's hardware check.
