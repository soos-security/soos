# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `fix/push-freshness`
- **Base (merge-base)**: `b7a26f4e`
- **Reviewed-Diff-Fingerprint**: `d62c1a741d27b3ff0361438678604395376ace704368eb4e4ccae06340ea516b`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_push_freshness.md`, `AI/walkthroughs/393_push_freshness.md`,
  `Docs/REMOTE_COMPANION.md`, `crates/remote/assets/app.js`, `crates/remote/assets/sw.js`,
  `crates/remote/src/lib.rs`, `crates/remote/src/push.rs`,
  `crates/remote/tests/it/offline_server_tests.rs`, `crates/remote/tests/it/offline_tests.rs`,
  `crates/remote/tests/it/push_padding_tests.rs`, `crates/remote/tests/it/push_server_tests.rs`,
  `crates/remote/tests/it/push_tests.rs`, `tests/invariants/src/lib.rs`,
  `tests/invariants/src/remote_push_freshness_contract.rs`

## 1. Executive Summary

The branch has two commits:
- `8a633cfb` adds the event time and the freshness check.
- `104b4706` makes the worker read the time from `notification.data` because of Safari.

Both were rebased onto `origin/main` `b7a26f4e`, after #796 and #797 were merged.

The branch addresses PPHN-03 (GitHub #568):
- Alert summaries and back-online notices end their server-rendered body with the event time as
  a UTC minute.
- Every payload is `"mutable": true` and carries a per-kind `notification.tag`.
- Timed kinds carry the event time both as `notification.timestamp`, for display, and as
  `notification.data.t`, the only time the worker checks.
- `sw.js` shows a late, undated or invalid alert or back-online notice as a fixed "late or
  repeated" text under the `soos-late` tag.
- The push card states that "delivered" means only that the push service accepted the message.

**Rebase damage check (this pass):** none found. This pass checked the rebase only; the content
was reviewed in the previous pass.
- `git range-diff 4520ccc6..a930136a b7a26f4e..104b4706` reports both commits as identical
  patches (`=`).
- The diff still touches the same 16 files (+1003/-30) and removes no line from the shared files.
- `AI/DECISIONS.md` holds the ADR once, and the earlier ADRs are kept.
- `AI/VERIFICATION_MATRIX.md` has the six PFR rows.
- `tests/invariants/src/lib.rs` still appends the one module after `remote_serve_check_contract`.
- Walkthrough 393 follows 390 (#796) and 392 (#797), so there is no collision.
- Between the two bases, #796 and #797 change only the Android certificate placeholder comment
  in `crates/remote/src/lib.rs` and `setup_render_tests.rs`. Neither change touches the push
  code, the worker or the payload structs.

Per the coordinator's instruction, nothing was built in this pass, and the coordinator is running
the invariants. The test results in section 4 come from the identical patches on base `4520ccc6`.

## 2. Test Changes

Mechanical listing (`git diff origin/main...HEAD -- '*test*' tests/`):

| File | Change | Justification |
|---|---|---|
| `crates/remote/tests/it/push_tests.rs` | `alerts_json` gains `"mutable":true`, `"tag":"soos-alerts"`, `"timestamp"`, `"data":{"t":…}` and the body suffix ` · 2025-10-05 21:33 UTC`. The exact test-payload string gains `"mutable":true` and `"tag":"soos-test"`. New PFR1 tests. | Required: the payload shape and the visible text change by design (ADR item 8). Every pre-existing field is still asserted exactly. |
| `crates/remote/tests/it/push_server_tests.rs` | `detailed_json`, `test_json` and the generic alert payload gain the same fields. | Required. `base / 1000` converts microseconds to milliseconds. |
| `crates/remote/tests/it/offline_tests.rs` | Two exact back-online payloads gain `mutable`, `tag`, `timestamp`, `data.t` and the suffix. Two body strings gain the suffix. | Required. The expected label, 2025-10-09 09:05 UTC, was checked with `date -u`. |
| `crates/remote/tests/it/offline_server_tests.rs` | Three back-online bodies gain the suffix. New assertions on `timestamp`, `data.t`, `tag` and `mutable`. | Required and additive. |
| `crates/remote/tests/it/push_padding_tests.rs` | New PFR3 test. `clippy::panic` is allowed for its `panic!` arm. | Additive. |
| `tests/invariants/src/remote_push_freshness_contract.rs`, `lib.rs` | New PFR4 and PFR5 tests. | Additive. |

No assertion was removed or relaxed.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **UTC labelling**: every PFR1 known answer was checked independently. `date -u` was used for
  the ordinary dates. For `u64::MAX`, a Python re-implementation and a 400-year-cycle
  cross-check both give 584556019-04-03 14:25. → PASS.
- **Declarative Web Push**: `mutable` is top level, and `tag`, `timestamp` and `data` are inside
  `notification`. WebKit drops `timestamp` but keeps `data`. The worker reads freshness only from
  `notification.data.t`, and PFR5 forbids the token `notification.timestamp` in `sw.js`. PFR4
  models WebKit:
  - case 20: `timestamp` is now and `data.t` is 24 h old → late;
  - case 18: no `data` → late, so the check fails closed;
  - case 19: a raw payload with only a fresh `timestamp` → late.
  - → PASS.
- **Raw path**: the kind comes from `soos.kind`. The tag decides the kind only when there is no
  `soos` object, and the code comments this. A time ahead of the phone clock is accepted, for
  clock skew. → PASS.

### PAM Concurrency & Deadlines

Not touched. → PASS.

### Panic Safety & Fail-Closed

- `utc_minute_label` is total.
- In `sw.js`, an exception gives the generic fallback.
- A missing, non-number, non-finite or non-object time is late.
- → PASS.

### Test Integrity & Anti-Weakening

- Every changed assertion is required and minimal.
- PFR4 asserts when `node` is missing under `CI`, and it passed with `CI=1` in the previous pass,
  so it is not vacuous.
- → PASS.

### Memory, Bounds & Secrets

- **#602:** PFR3 covers the extremes, including `u64::MAX` in `timestamp` and `data.t`. Every
  payload is at or under 1024 bytes and encrypts to `PUSH_ENCRYPTED_BODY_BYTES`.
- The new fields are only inside the encrypted payload. The `Topic` header is still the opaque
  per-install value, and no other header changed.
- No secrets are added.
- → PASS.

### Supply Chain & Automation

No dependency, `Cargo.lock` or workflow change. → PASS.

### English-Only Policy

All code, docs and strings are in English. → PASS.

### sw.js Safety

The push path makes no request and uses no storage or timer. PFR4 counts zero fetches, and PFR5
forbids the storage APIs. → PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/remote/tests/it/push_padding_tests.rs:149`: one line of the PFR3 doc
  comment is over 100 columns. This is cosmetic.

All earlier findings are resolved: the MAJOR (Safari `timestamp`), the MINOR (silent PFR4 skip)
and the SUGGESTION (tag comment).

Test results from the previous pass, on identical patches:
- `-p soos-invariants pfr`: 2 passed.
- `-p soos-remote --test it push`: 83 passed.
- `-p soos-remote --test it offline`: 33 passed.

## 5. Final Verdict

**VERDICT: APPROVED**
