# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/push-sequence-receipt`
- **Base (merge-base)**: `6eadd038` (rebased onto #809; `git range-diff` shows all six branch commits patch-identical to the reviewed ones)
- **Reviewed-Diff-Fingerprint**: `34b958440738791fc535c00318ddef26701ffd7a9e53ec7507aac3d4846bce09`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_push_sequence_receipt.md`, `AI/walkthroughs/403_push_sequence_receipt.md`,
  `Cargo.lock`, `Docs/REMOTE_COMPANION.md`, `crates/push-core/Cargo.toml`,
  `crates/push-core/src/lib.rs`, `crates/push-core/src/push.rs`, `crates/remote/assets/app.js`,
  `crates/remote/assets/sw.js`, `crates/remote/src/lib.rs`, `crates/remote/src/push.rs`,
  `crates/remote/src/routes.rs`, `crates/remote/src/server.rs`, `crates/remote/tests/it/main.rs`,
  `crates/remote/tests/it/push_receipt_tests.rs`, `crates/remote/tests/it/push_server_tests.rs`,
  `tests/invariants/src/crate_split_contract.rs`, `tests/invariants/src/intruder_alarm_contract.rs`,
  `tests/invariants/src/remote_android_contract.rs`,
  `tests/invariants/src/remote_companion_contract.rs`,
  `tests/invariants/src/remote_push_contract.rs`,
  `tests/invariants/src/remote_push_freshness_contract.rs`,
  `tests/invariants/src/remote_security_hardening_contract.rs`,
  `tests/invariants/src/remote_tour_contract.rs`

## 1. Executive Summary

This is a re-review after the fixes for the previous CHANGES_REQUESTED report and a rebase onto
`origin/main` `e1e28447`.

- **Rebase.** `git range-diff` shows the four original commits unchanged (`=`).
- **New commits.**
  - "test(remote): exempt the sw.js delivery block from two bans only"
  - "fix(remote): per-device receipt budget and track eviction of removed devices"
- **Findings.** Every earlier finding (M1, m1, m2, m3 and the suggestion) is resolved. No new
  finding of MAJOR or higher.

What I verified in the earlier review still holds:

- The receipt route only marks one message delivered.
- The receipt tag is an HMAC, compared in constant time.
- A tag is accepted only for a sequence the store issued.
- The route is never Funnel-public.
- The receipt handler does not log.
- `next_stamp` runs in one locked atomic write and fails closed.
- The worst stamped payload is 964 bytes, with a 253-byte `rp_id`, within 1024 bytes. Every body
  still encrypts to the single fixed length.

## 2. Test Changes

Mechanical listing of the frozen patch against `origin/main`.

**Unchanged from the previous review, and justified:**

- The three `push_server_tests` payload equalities now go through `unstamped_payload_of`.
  - The helper adds assertions on `s` and `r`.
  - The expected JSON is unchanged.
- IA1c: ten → eleven body routes.
- SPL20: the closed lists are extended with the new items only.
- RSH-S8c and RAN-S2: the `fetch(` counts are taken outside the block, which keeps exactly one
  `fetch(`. PSQ8 pins exactly one `fetch(RECEIPT_PATH` inside the block.

**Narrowed since the last review (M1):**

- RAN-S1, RAN-S2, RMC-S38, PTR-S4 and PFR5 now check each ban through
  `sw_checked_for(sw, forbidden)`.
- `sw_checked_for` removes the delivery block only when the ban token is in
  `SW_DELIVERY_EXEMPT = ["indexedDB", "fetch("]`. For every other ban it returns the whole worker.
- `sw_without_delivery_block` has no other use in a ban list. A grep finds it only in the two
  `fetch(` counts.
- PSQ8 asserts the exempt list exactly.
- The exemption now matches the owner decision: one IndexedDB integer and one receipt request.
  **Justified and minimal.**

**Rewritten new test:**

- `test_psq6_receipt_route_is_rate_limited` was introduced by this branch and is not on `main`.
- Its rewrite follows the m3 design change: bad tags no longer spend a device's budget.
- It now asserts more:
  - a valid receipt passes after twelve bad tags;
  - each device has its own budget, separate from the other device;
  - the attempt bound of 120 holds;
  - the next window accepts again;
  - an oversize `Content-Length` gets `413` before the body is read.
- **Not a weakening.**

**Added test:** `test_psq6_tracks_of_removed_devices_give_way_first`, which covers m1.

**Escape hatches** (`#[ignore]`, `should_panic`, tolerance) and **inline test modules**: none.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **M1 — completeness of the narrowing.**
  - I checked every ban list that touches `sw.js`: RAN-S1, RAN-S2, RMC-S38, PTR-S4 and PFR5.
  - Each now evaluates every token except `indexedDB` against the whole worker, block included.
  - So `eval(`, `importScripts`, `Function(`, `innerHTML`, `globalThis`, `Reflect.`,
    `document.cookie`, `cookieStore`, `CacheStorage` and `navigator.storage` are all checked inside
    the block again.
  - **PASS.**
- **m1 — track eviction.** At the bound, `track(endpoint, stored)` removes the first track whose
  endpoint is not in `stored`, and the oldest track only if every track is stored.
  - In the receipt path, `stored` is the freshly loaded store.
  - In the delivery path, it is `state.known`, which `after_load` refreshes.
  - The new test shows the view keeps `current: false` for an unconfirmed device that is still
    stored.
  - **PASS.**
- **m2 — clock step.** The ADR and `Docs/REMOTE_COMPANION.md` now state the backward-clock
  limitation and its recovery: the PC clock catching up, or clearing the site data on the phone.
  It fails closed. **PASS.**
- **m3 — budgets and their order.**
  - The route checks, in order: CSRF → enabled → available → global attempt gate → declared
    length → bounded body read → 128-byte bound → parse → tag verification.
  - The global attempt gate allows 120 per minute, before any body is read.
  - The device's budget of 12 valid receipts per minute is charged only after verification, inside
    the status lock.
  - With a poisoned lock, the default answer is `503`, never a silent `200`.
  - Invalid bodies therefore cannot hide a device's genuine receipts.
  - Only the holder of a valid tag can spend a device's budget, and that tag can only mark that
    device's message delivered.
  - Work per minute is bounded: at most 120 HMAC passes over at most four subscriptions, plus 120
    store reads of at most `MAX_PUSH_STORE_BYTES`.
  - Const assertions: attempts ≥ budget × `MAX_PUSH_SUBSCRIPTIONS`, and budget ≥ 3.
  - **PASS.**
- **Suggestion — oversize `Content-Length`.** `BodyFraming::Length(n)` with `n > 128` gets `413`
  before the body is read. A chunked body still goes through the generic bounded read and then the
  128-byte check. **PASS.**

### PAM Concurrency & Deadlines

Not touched. **PASS.**

### Panic Safety & Fail-Closed

- The new code has no `unwrap`, `expect` or indexing.
- In the eviction, `position(..).unwrap_or(0)` is an `Option` default, not a panic, and the
  removal is guarded by `gone < len`.
- An error from `next_stamp` means nothing is sent.

**PASS.**

### Test Integrity & Anti-Weakening

See §2. No assertion that exists on `main` is weakened. The migrations are minimal. **PASS.**

### Memory, Bounds & Secrets

- `receipt_window` adds one field per track, and tracks are bounded at four.
- The key and the tags have no `Debug`.
- The receipt handler does not log (pinned by PSQ8).

**PASS.**

### Supply Chain & Automation

No new dependency since the last review. **PASS.**

### English-Only Policy

All added text is in English. **PASS.**

### Tests Run (through the build lock, shared target)

- `soos-invariants -- psq pfr ran_s rmc_s38 ptr_s4 rsh_s8c ia1c spl20`: 25 passed.
- `soos-remote --test it -- psq rwp_test_notification rwp_live_attempt pfr`: 17 passed.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/remote/src/push.rs` (`PushRuntime::receipt`): a device that is over its
  budget gets `429`. The service worker never retries, so a burst of more than 12 genuine messages
  within one minute leaves the newest unconfirmed until the next receipt. The scheduler's own
  intervals make this unreachable in practice. No action required.

## 5. Final Verdict

**VERDICT: APPROVED**
