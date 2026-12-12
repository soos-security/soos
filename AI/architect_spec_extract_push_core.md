# Architect Spec — Extraction of `soos-push-core` From `soos-remote` (GitHub #671)

Status: implemented on `chore/split-remote-push` (ADR 2026-12-12 "Extraction of `soos-push-core` From `soos-remote`",
walkthrough 395). Parent spec: `AI/architect_spec_split_remote_daemon.md` (rules of section 5 apply unchanged).

## 1. Problem

After PR 9 `crates/remote/src` holds 21,604 lines, above the 20,000-line threshold of `AGENTS.md` "Crate
Granularity". The parent spec kept `push.rs` (2,711 lines) and `offline.rs` (1,113) in the companion for risk R-A
(module cycles through `server::UnixClock` and the `pub(crate)` state-file primitives). PR 8 and PR 9 removed both
links: the alias and the primitives live in `soos-companion-state`, the attempt enums in `soos-password-alerts`.

## 2. Cut

The new business crate `crates/push-core` (`soos-push-core`) takes every item of `push.rs` that names no tokio item,
no companion module and no audit event:

| Group | Items | Reads |
|---|---|---|
| Store | `PushStore`, `PushStoreFile`, `PushSubscription`, `PushStoreError`, `UpsertResult`, `RenewResult`, `SecretText`, JSON shapes, `parse_store`, `serialize_store`, `subscription_line` | `soos-companion-state`, `soos-web-crypto`, `soos-push-protocol` |
| Route bodies | `SubscribeBody`, `SubscribeKeys`, `UnsubscribeBody` | `SecretText` |
| Scheduler | `PushSummary`, `PushScheduler`, `DueMessage` | `soos-password-alerts` enums, `OfflineNotice` |
| Payloads | `PushPreviews` (from `config.rs`), `alert_payload`, `test_payload`, `back_online_payload`, `activity_payload`, `activity_payload_with`, `utc_minute_label`, `ActivityNotice`, `AlarmNotice` | `WebPushError`, `MAX_PUSH_PLAINTEXT_BYTES` |
| Transport seam | `TransportError`, `PushTransport`, `PushSocketCandidate`, `push_socket_candidates` | `BoxFuture`, `soos-push-protocol` |
| View | `PushState`, `PushUnavailableReason`, `LastDelivery`, `SenderState`, `PushService`, `PushDeviceView`, `PushView`, `PushSettings` | — |
| Notice vocabulary (module `offline`) | `OfflineReason`, `OfflineInterval`, `OfflineNotice`, `duration_label` | — |
| Constants (crate root) | `MAX_PUSH_SUBSCRIPTIONS`, `MAX_PUSH_STORE_BYTES`, `PUSH_COALESCE_MS`, `PUSH_MIN_INTERVAL_MS`, `PUSH_MAX_PER_HOUR` | — |

Stays in `soos-remote`: `UnixPushTransport` (tokio `net`), `with_store_lock` (`spawn_blocking`), `PushRuntime`, the
dispatcher and its retry and carry state, the route handlers, the audit events; in `offline.rs` the tracker, the
NetworkManager poller (`zbus`), the network store and the runtime.

## 3. Invariants touched

- Business crate: `#![forbid(unsafe_code)]`, listed in `test_business_crates_forbid_unsafe_code`.
- No tokio, `tracing`, spawn, socket, bus or clock read in the crate (SPL20).
- Privacy O-2 and RMC-S37: the payloads still read enums and counts only; `PushSubscription`, `PushStoreFile` and
  `SecretText` still have no `Debug`.
- Bounds, messages, file and wire formats unchanged; re-exports keep every former public path (spec rule 2).

## 4. Contract (tests first)

- SPL1–SPL4, SPL7: the new crate joins `EXTRACTED`, `REMOTE_SOOS_DEPS`, the family scan and `PUSH_CORE_CONSTANTS`.
- SPL20 (new): closed API, re-exports, single definitions, forbidden constructs, exact dependencies, single dependent.
- Planned Contract Migrations (same property, new owner): RBS-S6, SPL13, SPL14 dependents, RMC-S36, RMC-S37, ROA-S3,
  PFR5, RAN-S8, LPR5, M14, the RAC fixture tests.

## 5. Acceptance

`cargo test -p soos-remote --all-features` keeps its test count; `cargo test -p soos-invariants` and
`-p soos-test-fixtures` are green; `crates/remote/src` is below 20,000 lines.
