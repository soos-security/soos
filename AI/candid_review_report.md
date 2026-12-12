# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `fix/push-opaque-topics`
- **Base (merge-base)**: `c22428e0` (re-review after the rebase onto #784 `soos-presence-core`; the
  record fixes of `3ff1bb78` and the stale-ADR removal of `120972d9` included)
- **Reviewed-Diff-Fingerprint**: `4a8d17132e88aa5dda47f954769b9e8a081b4970bce9462243d32d09739a77c2`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/381_push_opaque_topics.md`,
  `Docs/REMOTE_COMPANION.md`, `Docs/WEB_CRYPTO_CRATE.md`, `crates/remote/src/lib.rs`, `crates/remote/src/push.rs`,
  `crates/remote/tests/common/camera.rs`, `crates/remote/tests/common/intruder.rs`,
  `crates/remote/tests/common/push.rs`, `crates/remote/tests/common/ring.rs`,
  `crates/remote/tests/it/android_push_tests.rs`, `crates/remote/tests/it/offline_server_tests.rs`,
  `crates/remote/tests/it/passkey_visibility_server_tests.rs`, `crates/remote/tests/it/push_server_tests.rs`,
  `crates/web-crypto/src/lib.rs`, `crates/web-crypto/src/webpush.rs`, `crates/web-crypto/tests/webpush_tests.rs`,
  `tests/invariants/src/remote_push_contract.rs`

## 1. Executive Summary

GitHub #602 (RPSH-01), second slice. The Web Push `Topic` header no longer carries the public kind
label (`soosalerts`, `soosonline`, `soosactivity`, `soostest`); `build_request` now sends
`VapidKey::message_topic(label)`: HKDF-SHA-256 (salt `soos web push topic v1`, IKM = VAPID private
scalar, info = label), first 12 bytes as 24 lowercase hex. Production change is one line in
`push.rs` plus the derivation in `web-crypto`. The known answers were recomputed independently
(Python `hmac`/`hashlib`) and match all four values.

Rebase check (#784): every added and removed line of the frozen patch is byte-identical to the
previously approved patch (fingerprint `fb9c06bd…`); only the hunk context and the base moved. The
diffstat is unchanged (19 files, +392/-32). `AI/DECISIONS.md` holds exactly one "Opaque Per-Install
Web Push Topics" entry, which names the branch `fix/push-opaque-topics`. POT1–POT4 appear once in the matrix,
and walkthrough 381 follows #784's 380 without collision. #784 changed only
`DAEMON_FAMILY_SRC_DIRS` and added `presence_family_rust_files` in
`tests/invariants/src/remote_companion_contract.rs`; `remote_family_rust_files`, `production_part`
and `strip_comments`, which POT4 uses, are untouched, and no file of `crates/remote` or
`crates/web-crypto` changed on `origin/main` since the previous base. No rebase damage. The earlier
MINOR findings and the SUGGESTION remain resolved.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

Removed/changed assertions in the frozen patch (9, all of the form "sent topic == fixed label"):

| File | Test | Old | New |
|---|---|---|---|
| `offline_server_tests.rs` | ROA network outage | `== PUSH_OFFLINE_TOPIC` | `== wire_topic(PUSH_OFFLINE_TOPIC)` |
| `offline_server_tests.rs` | ROA unclean stop | `== PUSH_OFFLINE_TOPIC` | `== wire_topic(PUSH_OFFLINE_TOPIC)` |
| `offline_server_tests.rs` | shared budget | `calls[0] == PUSH_TOPIC` | `== wire_topic(PUSH_TOPIC)` |
| `offline_server_tests.rs` | shared budget | `calls[1] == PUSH_OFFLINE_TOPIC` | `== wire_topic(PUSH_OFFLINE_TOPIC)` |
| `push_server_tests.rs` | RWP live attempt | `== "soosalerts"` | `== wire_topic(PUSH_TOPIC)` |
| `push_server_tests.rs` | rate bounded | all `== PUSH_TOPIC` | all `== wire_topic(PUSH_TOPIC)` |
| `push_server_tests.rs` | test notification | `== "soostest"` | `== wire_topic(PUSH_TEST_TOPIC)` |
| `push_server_tests.rs` | test notification | `== PUSH_TEST_TOPIC` | `== wire_topic(PUSH_TEST_TOPIC)` |
| `push_server_tests.rs` | alert retry | `== PUSH_TOPIC` | `== wire_topic(PUSH_TOPIC)` |

Justification: the acceptance of #602 RPSH-01 is that the wire topic is no longer the label, so
every equality with the label must change. Each new assertion is still an exact equality against
the value of the same kind, derived from the key the service actually stored, so a wrong-kind
topic, a label leak, or a topic from another key all still fail. `wire_topic` `.expect`s a bound,
existing store, so a missing binding fails loudly. Not a weakening.

Harness changes (`common/push.rs`): `bind_store`, `wire_topic`, `calls_with_topic(label)`. With no
store, `calls_with_topic` asserts that no call at all was made (true by construction: no VAPID key,
no request), and every `with_push(` rig in `crates/remote/tests` calls `bind_store`. An
`is_empty()` check on `calls_with_topic(X)` would also pass if production still sent raw labels, but
POT3 and the nine positive equalities would then fail, so the regression stays covered.

New tests: POT1 (KAT, shape, stability on reload), POT2 (8 distinct topics over 4 kinds x 2 keys,
not a substring of the public key), POT3 (end-to-end alert vs test topics, alphanumeric,
<= `MAX_TOPIC_LEN`, accepted by `encode_request`), POT4 (static contract on `build_request`, the
single topic setter in the remote family, the derivation inputs, the docs). No `#[ignore]`,
tolerance or `should_panic` added.

## 3. Deep Reasoning Audit

### Logic & Architecture
- All four kinds go through `build_request` (`push.rs:2084`; callers at 2182, 2294, 2352, 2412);
  POT4 pins that no other remote-family source sets `topic: Some(`. PASS.
- Collapse semantics: deterministic per (key, label); four distinct topics per key (POT2), so a test
  or back-online notice never replaces an undelivered alert; stable across restarts (POT1). PASS.
- `push reset` draws a fresh `VapidKey`, so topics change, as the ADR and docs state. PASS.
- RFC 8030 / services: 24 chars of `[0-9a-f]`, inside the base64url alphabet, <= 32, alphanumeric only
  (Apple `BadWebPushTopic`); compile-time asserts bind `PUSH_TOPIC_LEN <= MAX_TOPIC_LEN`. PASS.

### PAM Concurrency & Deadlines
Not touched. PASS.

### Panic Safety & Fail-Closed
`message_topic` has no `unwrap`/indexing (`.get(...).ok_or(...)`); HMAC keying errors propagate as
`WebPushError`; the `?` in `build_request` reuses each caller's existing skip path. No new path to a
success. PASS.

### Test Integrity & Anti-Weakening
See section 2. KAT independently verified: `781130aa0053dd5387935aaa`, `c083f88e65e6029309b04430`,
`ae8033e55f7a9160ea85371a`, `5e3ac138207c3cdd9c1e615e` = HMAC(HMAC("soos web push topic v1",
scalar), label || 0x01)[..12] for the RFC 8291 Appendix A private key. PASS.

### Memory, Bounds & Secrets
The scalar, `prk` and `okm` are all `Zeroizing<[u8; 32]>`, and `hmac_sha256` wipes its digest. The
ECDSA scalar is used as HKDF IKM under a dedicated salt with the label as info; the PRF output reveals
nothing usable about the key, and the topic is not derived from the public `k`. The allocation is bounded and
nothing is logged. PASS.

### Supply Chain & Automation
No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change. PASS.

### English-Only Policy
All code, comments and docs are in English. PASS.

## 4. Detailed Findings & Action Items

None open.

## 5. Final Verdict

**VERDICT: APPROVED**
