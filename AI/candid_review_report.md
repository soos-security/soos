# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `fix/preview-refusal-nonce`
- **Base (merge-base)**: `aa86b661` (`main` merged in the branch by `c5096e43`; the earlier reviews were against `b9847b5e`)
- **Reviewed-Diff-Fingerprint**: `391a6c87571a9523012ae1b6f8f7ef8710d5497c8b33f96f21cf88a29d963250`
- **Audited Files**: `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_remote_live_camera.md`, `AI/walkthroughs/494_preview_refusal_nonce.md` (new), `Docs/IPC_PROTOCOL.md`, `crates/gui/src/ipc_camera.rs`, `crates/gui/tests/it/ipc_camera_failure_tests.rs`, `crates/protocol/tests/preview_property_tests.rs`, `crates/remote/src/camera_ipc.rs`, `crates/remote/tests/it/camera_ipc_tests.rs`

## 1. Executive Summary

**Third review (same day, after the merge `c5096e43` of `main`)**: the reviewed change is the approved one. The patch of commit `7fe4a2e9` against `b9847b5e`, rebuilt, has the approved
fingerprint `984b88c3...`; the new patch differs from it only in the blob hashes and three hunk line numbers of `AI/VERIFICATION_MATRIX.md`, where `main` added one row above. The merge dropped
and altered nothing from `main` outside this report. No finding is open.

**Second review (same day, whole patch read again)**: the four findings of the first review (fingerprint `63e4409a...`) are resolved, and the production logic is the one reviewed then. No finding
is open.

Both preview clients decoded a reply as a `Response`, and when its nonce was foreign decoded the same bytes again as a `PreviewResponse`, which sometimes succeeds. The change makes a decoded
`Response` final: foreign nonce or bad stamp is `Protocol`, a bound fresh one is the refusal. The fix is correct in both clients and fails closed.

The reviews were done by reading the code, the `postcard` 1.1.3 sources and a throwaway simulation. The reviewer ran no cargo build or test. Stated by the author for `c5096e43`, not verified
here: `soos-invariants` 1749 passed; `soos-remote`, `soos-gui` and `soos-protocol` with all features, no failure.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Test files touched: `crates/gui/tests/it/ipc_camera_failure_tests.rs`, `crates/protocol/tests/preview_property_tests.rs`, `crates/remote/tests/it/camera_ipc_tests.rs`.
- Removed or changed assertions, `#[test]`, `proptest!`: none. The only removed test lines are two `use` lines, each widened with `decode_preview`.
- New escape hatches (`#[ignore]`, `should_panic`, tolerances): none. Inline `mod tests` changes: none.
- Added: `test_rlc_client_never_reads_a_foreign_refusal_as_a_frame`, `test_probe_preview_never_reads_a_foreign_refusal_as_a_frame`, `prop_served_preview_is_never_a_response`,
  `test_longest_response_payload_is_63_bytes`.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **A served preview is now refused**: a `Response` payload is 1 + 32 + two enum varints + two `u64` varints. Canonical minimum 37 bytes. `postcard` accepts non-canonical varints, up to 5 bytes
  for a `u32` discriminant and 10 for a `u64`, so the maximum the decoder accepts is 33 + 5 + 5 + 10 + 10 = 63. An empty preview is at most 1 + 10 + 5 + 5 + 1 + 10 + 1 = 33 bytes, and a frame
  of 64 data bytes is at least 71. The two bounds stated in the documents are right → PASS.
- **The gap between the bounds (1 to 63 data bytes)**: a collision exists there. A 6x4 all-black grey frame with a 7-byte timestamp is exactly 37 bytes and decodes as a `Response`; it was a
  frame before and is `Protocol` now. No camera geometry is that small, and every fake server used by the two clients' tests sends an empty preview or at least 96 bytes, so nothing real is
  affected. The documents now state this gap → PASS.
- **A reply still misread**: a decoded `Response` can no longer reach `decode_preview` in either client, and those are the only two production callers of `decode_preview`. Replies above
  `MAX_MESSAGE_SIZE` cannot be a `Response`. `Allow` still maps to `Protocol` → PASS.
- **A foreign refusal read as a verdict**: the nonce is tested before `map_refusal`, joined by `||` with the freshness check → PASS.
- **Connection reuse and back-off**: a foreign refusal that did not decode as a frame was already `Protocol` (connection dropped, 200..2000 ms back-off, GUI reconnect); that is unchanged. The
  roughly 1 in 290 that did decode kept the connection and either counted as a frame outcome or ended the view as unsupported; they now take the same `Protocol` path. Bound `Refused`,
  `RateLimited` and `Unavailable` replies keep the connection as before. `Retryable` is decided before decoding and is untouched → PASS.
- **Daemon side**: every preview refusal goes through `build_response` with `req.request_id`, so a conforming daemon never triggers the new path → PASS.
- **"1 in 287"**: an independent simulation of the decoder (3 million random nonces per stamp size, 45, 49 and 51 byte payloads) gives 1 in 289 to 1 in 292, consistent with the claim → PASS.
- **CI failure**: confirmed in the log of job 160692480355 (run 51973164315): `camera_ipc_tests::test_rlc_client_maps_daemon_replies` panicked at `camera_ipc_tests.rs:77` with "expected a
  preview error, got a frame" → PASS.
- **Reworded texts**: the `request_preview` doc comment matches the code (every decoded `Response` ends in `map_refusal` or `Protocol`). Walkthrough section 3 now names `probe_preview`, which did
  answer `Ok(())` on a misread reply, and its claim that the daemon echoes the nonce of preview requests holds for every preview refusal of the dispatcher → PASS.

- **The merge**: `git merge-tree` of the two parents gives the committed tree except for `AI/candid_review_report.md`, the one conflict, where the branch version was kept byte for byte (this
  review replaces it). Against `main`, the merge commit changes only the nine files of the patch and this report. The one other file both sides touched, `AI/VERIFICATION_MATRIX.md`, keeps
  `main`'s new row SIT6 and its amended install row → PASS.
- **Rules brought by `main`** (#1010): `Closes #N` only for a fully delivered issue, and the push and merge loop only for agents of a person with write access. The commits name no issue, so the
  first does not apply; the second concerns who runs the loop, not this diff. #1006 (install rollback) shares no code with the change → PASS.

### PAM Concurrency & Deadlines

`crates/pam` is not touched; its client checks the nonce and has no preview decoding → PASS.

### Panic Safety & Fail-Closed

No `unwrap`, indexing or arithmetic added in production code. A failed clock read gives 0, which `check_freshness` rejects → PASS.

### Test Integrity & Anti-Weakening

- The two client tests assert that the chosen bytes decode as a `PreviewResponse` before using them, so they cannot pass vacuously. Traced on the old code: `soos-remote` returns the frame
  (`expect_err` panics), `probe_preview` returns `Ok(())`. Both fail → PASS.
- Header arithmetic of the crafted nonce: 7 one-byte fields, payload 45, `pixels` = 38 (below 128, one varint byte); changing the nonce does not change the length → PASS.
- The property test is deterministic in outcome (both lengths are outside 37..=63), so it adds no flake → PASS.
- `test_longest_response_payload_is_63_bytes`, traced on the decoder: `[5, 5, 10, 10]` padded varints all end in a zero byte within the limit and give verdict 0 and reason 0, so the 63-byte
  payload is accepted; one more byte in any of the four leaves the continuation bit set on the last byte allowed, so each is refused. A field added to `Response` makes it fail, and so
  forces the 64-byte bound to be looked at again → PASS.
- `test_rlc_client_maps_daemon_replies` is unmodified and no longer depends on the random nonce → PASS.

### Memory, Bounds & Secrets

Length check before allocation, `Zeroizing` buffers and the absence of logging are unchanged → PASS.

### Supply Chain & Automation

No `Cargo.*`, workflow or script change in the patch; the script changes in the merge are those of `main` → not applicable.

### English-Only Policy

PASS.

## 4. Detailed Findings & Action Items

None open, and none new after the merge. Findings of the first review, all resolved in this diff:

- **[MINOR]** `crates/gui/src/ipc_camera.rs:252` — doc comment stated the old rule. Reworded.
- **[MINOR]** `AI/walkthroughs/494_preview_refusal_nonce.md` section 3 — `probe_preview` was not named as a user that checks nothing. Corrected.
- **[SUGGESTION]** `crates/protocol/tests/preview_property_tests.rs` — the 64-byte bound was hardly guarded. Fixed case added.
- **[SUGGESTION]** `Docs/IPC_PROTOCOL.md:185` and walkthrough section 4 — frames of 1 to 63 bytes were not mentioned. Added.

## 5. Final Verdict

**VERDICT: APPROVED**
