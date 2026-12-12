# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `fix/push-metadata-minimization`
- **Base (merge-base)**: `739ca4b5`
- **Reviewed-Diff-Fingerprint**: `435a3a9374b9d4bf892b2282a5dd1030e66fdff6df3b42f9700f1024dcf5a5fe`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/377_push_body_padding.md`, `Docs/REMOTE_COMPANION.md`, `Docs/WEB_CRYPTO_CRATE.md`, `crates/remote/src/lib.rs`, `crates/remote/tests/it/main.rs`, `crates/remote/tests/it/push_padding_tests.rs`, `crates/web-crypto/src/lib.rs`, `crates/web-crypto/src/webpush.rs`, `crates/web-crypto/tests/webpush_tests.rs`, `tests/invariants/src/remote_push_contract.rs`

## 1. Executive Summary

GitHub #602 (RPSH-01), first slice. `webpush::encrypt` now seals `plaintext ‖ 0x02 ‖ 0x00…` up to
`PADDED_RECORD_PLAINTEXT_BYTES` (1025), so every production body is `PUSH_ENCRYPTED_BODY_BYTES`
(1127) bytes. `encrypt_with` delegates to the same `seal` with `padded_len = 0`, which is
byte-for-byte the previous behaviour, so the RFC 8291 Appendix A known answer (RMC63) is untouched.
Documentation now lists the real delivery metadata. No CRITICAL or MAJOR finding.

## 2. Test Changes

- Test files touched: `crates/remote/tests/it/main.rs` (one `mod push_padding_tests;` line),
  `crates/remote/tests/it/push_padding_tests.rs` (new, PMP3), `crates/web-crypto/tests/webpush_tests.rs`
  (2 new tests PMP1/PMP2; the only removed lines are the `use` list re-wrapped to import
  `PUSH_ENCRYPTED_BODY_BYTES`), `tests/invariants/src/remote_push_contract.rs` (new PMP4 appended).
- Removed/changed assertions: none (`grep '^-[^-].*assert'` is empty). No `#[ignore]`,
  `should_panic`, tolerance or epsilon added. The known-answer test body is unchanged.
- The receiver `decrypt_aes128gcm` (`crates/web-crypto/src/soft_authenticator.rs:421`) is not in
  the diff; it already stripped trailing zeros before checking the `0x02` delimiter.

## 3. Deep Reasoning Audit

### Logic & Architecture
- RFC 8188 §2 form: payload, then delimiter `0x02` (last record), then `0x00` padding;
  `record.resize(record_len, 0)` after the push gives exactly that. Single record: padded
  plaintext 1025 + 16-byte tag = 1041 ≤ rs 4096, and RFC 8188 requires the final record to be
  shorter than rs (1041 < 4096): PASS. Header unchanged (`salt ‖ rs=4096 ‖ idlen=65 ‖ key`).
- Receivers: Chromium, Firefox and WebKit decrypt `aes128gcm` by stripping trailing zeros to the
  last-record delimiter; RFC 8291 §4 explicitly recommends padding. Body 1127 bytes is under the
  4096-byte limit of Apple, FCM and Mozilla autopush and under `MAX_PUSH_BODY_BYTES` (compile-time
  check in `crates/web-crypto/src/lib.rs:67`): PASS.
- `encrypt_with` equivalence: `padded_len = 0` gives `record_len = len + 1`, `resize` is a no-op,
  capacity identical: KAT output unchanged: PASS.
- Overflow of the bound: `seal` refuses `plaintext.len() > 1024` and any `padded_len > 1025`
  (`webpush.rs:288`); `render` (`crates/remote/src/push.rs:872`) refuses a > 1024 payload before
  encryption; the send path propagates the error with `?` (`push.rs:2112`). A payload over the
  bound is not sent at all (no shorter or longer body ever leaves): fails safe, no length leak,
  no panic. Since 1024 + 1 = 1025 is always ≥ `len + 1`, every accepted plaintext pads to the
  same length: PASS.
- Constant length across kinds: PMP3 enumerates alert (both preview modes × 4 sources × 3
  accounts × 2 kinds × 5 count shapes), back-online (4 reasons × 2), activity (3), test. These are
  every arm of the `Message` match feeding `encrypt` in `push.rs`. Counts are `u32`, so even
  `u32::MAX` adds at most a few digits, far below 1024; rp_id is constant per install.
- Topic values deferred to a follow-up: documented in the ADR and `Docs/REMOTE_COMPANION.md`.

### PAM Concurrency & Deadlines
- No change to `crates/pam` or any blocking path: N/A, PASS.

### Panic Safety & Fail-Closed
- No `unwrap`/`expect`/indexing added in production; `saturating_add` and `max` only. The two
  `const _: () = assert!` checks fail at compile time, never at run time: PASS.

### Test Integrity & Anti-Weakening
- PMP1 fails against the old unpadded `encrypt` (length varies); PMP2 fails if the padding is
  placed before the delimiter (prefix comparison) or not zero; PMP3 fails if any kind bypasses
  `encrypt`'s padding; PMP4 fails if `encrypt` stops naming `PADDED_RECORD_PLAINTEXT_BYTES`: PASS.

### Memory, Bounds & Secrets
- Record buffer is `Zeroizing`, capacity bounded by 1025 + 16; no logging added: PASS.

### Supply Chain & Automation
- No `Cargo.toml`, `Cargo.lock`, CI or script change; `soos-push-protocol` was already a
  dependency of `soos-web-crypto`: PASS.

### English-Only Policy
- All code, docs, records and commit messages in English: PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `tests/invariants/src/remote_push_contract.rs:925` — PMP4 is a textual
  `contains("encrypt_with(")` scan; a rename import (`use …::encrypt_with as e;`) or a function
  pointer (`let f = encrypt_with;`) would bypass it, and it only scans the companion family
  (today `soos-remote` is the only dependent of `soos-web-crypto`, so no current bypass exists).
  Consider also refusing the bare token `encrypt_with` outside `webpush.rs`, or gating
  `encrypt_with` behind the `soft-authenticator` test feature in a later slice.
- **[SUGGESTION]** `crates/web-crypto/src/webpush.rs:269` — `encrypt_with` stays `pub`; a
  `#[doc(hidden)]` or a doc line "test vector only" would further discourage new callers.
- **[SUGGESTION]** The plaintext bound depends on the rp_id length; a very long host name could
  push one kind (likely activity in detailed mode) over 1024 and make that kind silently undeliverable.
  Pre-existing behaviour, unchanged by this diff; worth a test with a 253-byte rp_id later.

Rebase check (onto `739ca4b5`, after #780 and #782): the added and removed lines are identical to the diff reviewed on base `b0f0e433`; one ADR entry, PMP1–PMP4 once, walkthrough 377 unique (378 is #782), `mod push_padding_tests;` still registered in `tests/it/main.rs`.

Records: three commits (fix, docs record, stale ADR copy removal), exactly one ADR entry added
("Fixed-Length Web Push Bodies"), walkthrough 377 sequential after 376, matrix PMP1–PMP4.

## 5. Final Verdict

**VERDICT: APPROVED**
