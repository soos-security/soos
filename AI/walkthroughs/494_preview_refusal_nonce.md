# Walkthrough 494 — A refused preview is never read as a frame

Branch `fix/preview-refusal-nonce`. Matrix RLC12, CHT5, PHS8. No ADR: the wire format and the
documented contract ("a refusal for another request is never a verdict") do not change.

## 1. Problem

`camera_ipc_tests::test_rlc_client_maps_daemon_replies` (`soos-remote`) failed once in CI, on a
documentation-only commit (`03e0d7c8`), with "expected a preview error, got a frame".

## 2. Root cause

A preview request is answered with a `PreviewResponse` or, on a refusal, a `Response`. Neither
carries a type tag. The client decoded the reply as a `Response` first, but used the result only
when the nonce matched; with a foreign nonce it went on and decoded the same bytes as a
`PreviewResponse`:

| `Response` | read as `PreviewResponse` |
|---|---|
| `version` | `version` |
| first bytes of the 32-byte nonce | `sequence`, `width`, `height`, `format`, `timestamp`, length of `data` |
| rest of the nonce, verdict, reason, stamps | `data` |

The strict codec accepts this when the length byte happens to equal the number of bytes left.
Measured with the real codec over 10 million random nonces: 1 in 287. The test sends one foreign
nonce per run, derived from the random nonce of the client, so about 1 run in 290 failed. The
other refusals of the test are bound to the request and never reached the second decode.

`soos-gui` (`crates/gui/src/ipc_camera.rs`) had the same code and the same defect.

## 3. Impact

Low: the daemon always echoes the nonce of a preview request, so a foreign nonce needs a faulty
daemon. The view of `soos-remote` and the polling worker of `soos-gui` also check the format and
geometry of the frame. `IpcCameraManager::probe_preview` does not: on such a reply the start-up
check of the GUI could answer "preview allowed". No unlock decision is involved. The other
clients (`pam_soos.so`, `soos-admin`, `soos-lockstatus`, the other `soos-remote` requests) do not
decode a foreign reply a second time as a preview.

## 4. Fix

In both clients, a reply that decodes as a `Response` is final: a foreign nonce or a stale stamp is
a protocol error, a bound fresh one is the refusal. Only a reply that is not a `Response` is
decoded as a frame.

No served preview is lost: the empty preview (at most 33 bytes) is shorter than any `Response`
(at least 37), and a frame of 64 bytes or more is longer than any `Response` the codec accepts (63
bytes). A frame of 1 to 63 bytes could collide; no camera has a picture that small.

## 5. Tests

- `test_rlc_client_never_reads_a_foreign_refusal_as_a_frame` (`soos-remote`) and
  `test_probe_preview_never_reads_a_foreign_refusal_as_a_frame` (`soos-gui`): a chosen nonce makes
  the refusal a well-formed one-row grey frame. Both failed on the old code at every run.
- `prop_served_preview_is_never_a_response` and `test_longest_response_payload_is_63_bytes`
  (`soos-protocol`): guard section 4.
- No existing test was edited.
