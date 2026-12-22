# `soos-push-core` Crate — Tokio-Free Web Push Domain of the Remote Companion

## 1. Purpose

`soos-push-core` (`crates/push-core`) holds the Tokio-free part of the Web Push notifications of the remote companion
`soos-remote` (`Docs/REMOTE_COMPANION.md` sections 2d and 2j): the `0600` subscription store, the pure coalescing
scheduler, the Declarative Web Push payloads with their fixed vocabulary, the activity, alarm and back-online notices,
the transport seam and the `GET /api/push` view types; and, since ADR 2026-12-12 "Offline History and Lock-Screen Resolution Join the Tokio-Free Crates", the
Tokio-free part of the offline history behind the back-online notice (section 2j): the NetworkManager reading
classifier, the run marker, the pure tracker, the `remote-network.json` store and the `GET /api/offline` view types. It
is the push extraction of the split of `soos-remote`
(GitHub #671, spec `AI/architect_spec_split_remote_daemon.md` sections 4 to 6 and `AI/architect_spec_extract_push_core.md`,
ADR 2026-12-10 "Split of `soos-remote` Into Domain Crates", ADR 2026-12-12 "Extraction of `soos-push-core` From
`soos-remote`", matrix SPL1–SPL4, SPL7 and SPL20). It brought `crates/remote/src` from 21,604 to 19,982 lines, below
the 20,000-line threshold of `AGENTS.md`; after two merged features had brought it back to 20,095, the offline move took
it to 19,498 (walkthrough 400).

It is a leaf business crate: `#![forbid(unsafe_code)]`, no tokio, no logging, no task or process spawn, no socket, no
`zbus` and no clock read. Only `soos-remote` depends on it (SPL2, SPL20).

## 2. Modules and public API (closed top-level allow-list, SPL20)

| Module | Items | Moved from |
|---|---|---|
| `push` | the store `PushStore`, `PushStoreFile`, `PushSubscription`, `PushStoreError`, `UpsertResult`, `RenewResult`, `SecretText`, `subscription_line`; the route bodies `SubscribeBody`, `SubscribeKeys`, `UnsubscribeBody`; the scheduler `PushSummary`, `PushScheduler`, `DueMessage`; the payloads `PushPreviews`, `alert_payload`, `test_payload`, `back_online_payload`, `activity_payload`, `activity_payload_with`, `utc_minute_label`, `ActivityNotice`, `AlarmNotice`; the transport seam `TransportError`, `PushTransport`, `PushSocketCandidate`, `push_socket_candidates`; the view `PushState`, `PushUnavailableReason`, `LastDelivery`, `SenderState`, `PushService`, `PushDeviceView`, `PushView`, `PushSettings` | `crates/remote/src/push.rs` (`PushPreviews` from `crates/remote/src/config.rs`) |
| `offline` | the notice vocabulary `OfflineReason`, `OfflineInterval`, `OfflineNotice`, `duration_label`; the reading classifier `ClockSample`, `NmReading`, `NetworkObservation`, `classify`, `nm_reads_allowed`; the run marker `RunMarker`, `previous_run_interval`; the tracker `TickOutcome`, `OfflineTracker`; the store `NetworkStoreFile`, `NetworkStoreError`, `NetworkStore`; the view `OfflineState`, `OfflineUnavailableReason`, `NetworkMonitor`, `OfflineView` | `crates/remote/src/offline.rs` |
| crate root | the nine bounds the moved code reads: `MAX_PUSH_SUBSCRIPTIONS`, `MAX_PUSH_STORE_BYTES`, `PUSH_COALESCE_MS`, `PUSH_MIN_INTERVAL_MS`, `PUSH_MAX_PER_HOUR`, `MAX_NETWORK_STORE_BYTES`, `MAX_OFFLINE_INTERVALS`, `OFFLINE_MIN_INTERVAL_MS`, `OFFLINE_UNMONITORED_RELEASE_TICKS`, with their three compile-time relations | `crates/remote/src/lib.rs` |

| crate root, from the private module `tap_notice` (new with GitHub #684, not moved) | the activity notice of a proximity tap unlock: `TapUnlockNotice`, the watch `TapNoticeWatch` with `TapNoticeReading`, `TapNoticePoll` and `TapNoticeStep`, the payloads `tap_activity_payload` and `tap_activity_payload_stamped`, and the cadence `TAP_NOTICE_POLL_INTERVAL_MS`, `TAP_NOTICE_IDLE_POLL_INTERVAL_MS`, `TAP_NOTICE_FAST_RETRIES` | — |

The code is the moved code (spec rule 1); only `use` paths, module doc comments, a few visibilities and the store-error
mapping changed (section 3). The `tap_notice` row is the exception: it is new code. SPL20 closes the top-level items of
`push.rs` and the public modules of the crate, so the tap unlock notice lives in a private module and is re-exported
from the crate root; `push.rs` gained only the crate-private hook `render_activity` / `ActivityTapPart` and three
optional fields of the activity payload, absent unless a tap unlock is reported
(`Docs/PROXIMITY_TAP_UNLOCK.md` section 2, matrix PTN8, PTN9 and PTN13).

## 3. Changes made by the move

- **What stays in `soos-remote`.** In `crates/remote/src/push.rs`: the Unix-socket client of `soos-push-sender`
  (`UnixPushTransport`), the push runtime shared with the server and its route handlers, the dispatcher task with its
  retry and carry state, and the store-lock retry loop (`with_store_lock`, on the blocking pool), which emit the
  fixed-text audit events of `audit.rs`. In `crates/remote/src/offline.rs`: the bus seam `NetworkSource` and its zbus
  client (the NetworkManager and logind reads, ROA-S2), the clock seam and its kernel clocks, `OfflineSettings` and the
  runtime with its audit events.
- **Visibility.** `SecretText` (and its field), `PushView::unavailable`, `PushStore::upsert_ref`,
  `OfflineInterval::new`, `OfflineView::store_failed` and the fields of the route-body schemas were private to the companion; they are `pub`,
  bounded by the SPL20 allow-list.
- **Store-error mapping.** The push store, and since walkthrough 400 the network store, map the `StateFileError` of `soos-companion-state` directly
  (`Insecure`/`TooLarge` to `Refused`, `Io` to `Io`) instead of going through the companion's credential-store error;
  the outcome of every state-file failure is unchanged.
- **Constants.** Each moved bound is defined once in `crates/push-core/src/lib.rs`; `soos-remote` re-exports it.
  `MAX_PUSH_SUBSCRIPTIONS <= MAX_PASSKEYS` and the relations of `OFFLINE_TICK_MS` stay in `crates/remote/src/lib.rs`.

## 4. Compatibility with `soos-remote`

`soos-remote` keeps every former public path through re-exports (spec rule 2): `soos_remote::push::*`,
`soos_remote::offline::*` and `soos_remote::config::PushPreviews` re-export each moved item, and the crate root
re-exports the nine bounds. Wire formats, file formats, configuration keys and logs are unchanged.

## 5. Tests

No test moved: the push and offline suites (`push_tests`, `push_padding_tests`, `activity_push_tests`,
`intruder_push_tests`, `offline_tests` and the server suites) drive the runtime or the server harness, or share
`tests/common/push.rs` with them, so they stay in `crates/remote/tests/it/` unchanged, with the same test count (spec
rule 4). The crate's own contract is SPL20.

```sh
cargo test --locked -p soos-remote --all-features --test it push
cargo test --locked -p soos-remote --all-features --test it offline
cargo test --locked -p soos-invariants --all-features crate_split
cargo test --locked -p soos-invariants --all-features remote_push
```

## 6. Dependencies

`base64ct`, `serde`, `serde_json`, `thiserror` and `zeroize` from `[workspace.dependencies]`; `soos-companion-state`
(the owner-checked atomic store file, its lock and `BoxFuture`), `soos-password-alerts` (the attempt, source and
account enums of the alert summary), `soos-push-protocol` (the validated endpoint, the delivery request and reply,
the system socket path) and `soos-web-crypto` (the VAPID and subscription keys, the CSPRNG seam of the atomic write and
`MAX_PUSH_PLAINTEXT_BYTES`). `soos-password-alerts` brings tokio in transitively; this crate names no tokio item. No
feature, no dev-dependency.
