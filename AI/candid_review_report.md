# Candid Review Report

- **Date**: 2026-12-20
- **Target Branch**: `feat/lock-eyes-face-signal`
- **Base (merge-base)**: `28014dbd`
- **Reviewed-Diff-Fingerprint**: `aa65768806994e94ef307f323ce5bd6d71d0000fad2d5e6ddcfd1eed9712146d`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/architect_spec_lock_eyes_face_signal.md, AI/walkthroughs/463_lock_eyes_face_signal.md, Docs/DAEMON.md, Docs/IPC_PROTOCOL.md, Docs/LOCKSCREEN_WIDGET.md, crates/daemon/src/{consensus.rs,dispatcher.rs,lock_state.rs,presence/worker.rs}, crates/daemon/tests/it/{lock_state_face_board_tests.rs,lock_state_face_dispatcher_tests.rs,main.rs}, crates/lockstatus/src/{client.rs,face.rs,lib.rs,main.rs,poll.rs,shared.rs}, crates/lockstatus/tests/lockstatus_face_tests.rs, crates/protocol/fuzz/fuzz_targets/decode_lock_state.rs, crates/protocol/src/{lib.rs,types.rs}, crates/protocol/tests/lock_state_face_tests.rs, packaging/quickshell/SoosLockEyes/{LockEyesEyes.qml,LockEyesFeed.qml,core/constants.mjs,core/eyes.mjs,core/feed.mjs,core/index.mjs,core/moods.mjs,core/stage.mjs}, tests/invariants/src/{lib.rs,lock_eyes_face_contract.rs}, tests/lock-eyes/face_signal.test.mjs

## 1. Executive Summary

The diff adds `RequestKind::LockStateFace` (wire value 6) answered by a 14-byte `LockStateFaceResponse`
that carries one coarse face-in-view bit for the opt-in lock-screen eyes (GitHub #840). The daemon
latches the bit per scan through a task-local `FaceMarker` set only by `observe_faces` around the PAM
and presence scans, reveals it at `max(inference start + 400 ms, result time)` and clears it when the
scan's end is revealed; the read path serves it only to a UID with a local seat session. The bridge
adds a coordinated face client with a sibling cache file and an old-daemon fallback, and the QML/JS
module consumes the bit. Both MINOR findings of the previous review are resolved or documented. No
CRITICAL or MAJOR defect found.

## 2. Test Changes

Mechanical listing (step 3 of the skill): no removed or changed assertion (`^-` grep empty), no new
`#[ignore]`, `should_panic`, tolerance or epsilon, no inline `mod tests` change.
- New files: `crates/daemon/tests/it/lock_state_face_board_tests.rs`, `crates/daemon/tests/it/lock_state_face_dispatcher_tests.rs`, `crates/lockstatus/tests/lockstatus_face_tests.rs`, `crates/protocol/tests/lock_state_face_tests.rs`, `tests/invariants/src/lock_eyes_face_contract.rs`, `tests/lock-eyes/face_signal.test.mjs`.
- `crates/daemon/tests/it/main.rs`: two added `mod` lines only.
- `tests/invariants/src/lib.rs`: one added `#[cfg(test)] mod lock_eyes_face_contract;` with a doc comment only.
- Fuzz target `decode_lock_state.rs`: additive checks only (face answer never decodes as plain/refusal, bound, round-trip).
- `node --test tests/lock-eyes/face_signal.test.mjs`: 17/17 pass.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Old daemon on kind 6: `decode_client_message` fails, the connection is closed, the client gets
  `Io(UnexpectedEof)`, falls back to `LockState` in the same call within the remaining budget and
  holds the face request off for 30 s. A refusal (`Response`) is `Refused`, not taken for an old
  daemon. PASS.
- Previous MINOR (any `Io` error starts the hold-off): unchanged in code but now documented in
  `Docs/LOCKSCREEN_WIDGET.md` (a restarting daemon also triggers it; the eyes behave as without the
  signal for 30 s). The consequence is a bounded, fail-quiet degradation with no security impact. Accepted.
- Superseded scan, ended scan, second hit: `mark_face` rejects all three; `running_at` mirrors
  `project`'s reveal rule and `MAX_SCANNING_MS`. Unreadable clock at inference start
  (`u64::MAX`) saturates to never-visible. PASS.
- Cache: a reusable main record without a matching sibling (stamp + socket hash) forces a fresh
  exchange, so a plain client's record never yields a bit; failure records hold the face client off. PASS.
- JS band/giant: `face === null` keeps #850 behaviour; face edge only while scanning, capped by
  `T.faceLookMax` and the cooldown. PASS.

### PAM Concurrency & Deadlines
- `crates/pam` untouched. Bridge exchanges stay under one cumulative `Deadline`; fallback only runs
  with at least `MIN_EXCHANGE_BUDGET_MS` left; still one daemon connection at a time under the flock. PASS.

### Panic Safety & Fail-Closed
- No `unwrap/expect/panic!`/indexing added in production (`buf.get(..len)?`, slice patterns,
  `saturating_*`). The bit never feeds a decision; no path to `Allow`/`PAM_SUCCESS`. `task_local`
  `try_with` absent means no marking (absence-lock probe). PASS.

### Test Integrity & Anti-Weakening
- Only new test files and `mod` registrations. LEF4 tests distinguish hit/non-hit classes
  (spoof, several faces, quality gate vs no face, below confidence), so a wrong classifier fails. PASS.

### Memory, Bounds & Secrets
- Previous MINOR (`detector_hit` omitted post-detection errors): resolved; `MissingLandmarks`,
  `AlignmentFailed`, `InvalidPadEnsemble`, `DimensionMismatch`, `DegenerateEmbedding` are now hits,
  so the bit no longer depends on whether PAD passed for those stages. Remaining non-hits:
  `NoFaceDetected`, `FaceBelowConfidence`, pre-detection input errors and `Inference(_)` (stage
  unknown; documented in the `observe_faces` doc comment).
- Timing: visible instant is inference start + 400 ms; residual leak when one inference exceeds
  400 ms is recorded in spec §6 and the ADR. Default estimate is 80 ms. Accepted.
- Bit read only after the seat check, `false` in every neutral answer, not logged; response is
  bounded (14 bytes) and `Zeroizing`-wrapped. Sibling file: O_NOFOLLOW, 0600, fstat-checked,
  reads bounded to 65 bytes, strict decoder. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change. PASS.

### English-Only Policy
- All added code, comments, docs and tests are English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/daemon/src/consensus.rs:50` — `VisionError::Inference(_)` is a non-hit
  whatever its stage; a recognition-stage ORT error can only occur after PAD passed while a PAD
  refusal is a hit. Internal failures are not attacker-induced and the exclusion is documented;
  optionally tag the stage in a future change if `InferenceError` ever becomes externally triggerable.
- **[SUGGESTION]** `crates/lockstatus/src/face.rs:239` — the 30 s hold-off also starts on a
  transient `Io` error from a current daemon (documented in `Docs/LOCKSCREEN_WIDGET.md`); optionally
  restrict it to `UnexpectedEof` on the first read.

## 5. Final Verdict

**VERDICT: APPROVED**
