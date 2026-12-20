# Walkthrough 463 — Face-in-view signal for the lock-screen eyes

- **Date**: 2026-12-20
- **Issue**: GitHub #840 (Linear SOOS-63) — **Branch**: `feat/lock-eyes-face-signal`
- **Spec**: `AI/architect_spec_lock_eyes_face_signal.md`; ADR 2026-12-20 "Face-in-View Signal for the Lock-Screen Eyes"
- **Matrix criteria**: LEF1–LEF10 (new)

## 1. Context & Objectives

The host reports `scanning` for as long as the camera looks, often the whole lock: the presence
worker scans again and again, whether anyone is in front of the camera or not. The eyes' scan look
therefore looped; #850 capped it with a cooldown (12 s doubling to 5 min). The owner wants the look
only when a face is actually in view, for a few seconds. That needs a "face in view" signal from
`soos-daemon` through `soos-lockstatus` to the Quickshell module, without ever exposing a frame, an
embedding, a score, an identity or whether the face matched, and without becoming an oracle for
tuning a presentation attack.

Data path found in Phase 1: daemon `LockStateBoard` (written by the PAM `Auth` path and the presence
worker) → `RequestKind::LockState` read path → `soos-lockstatus` (`client.rs`, per-user `flock` and
cache in `shared.rs`, `--watch --eyes` in `poll.rs`) → `LockEyesFeed.qml` (`Core.parseFeedLine`) →
`LockEyesEyes.qml` → `core/moods.mjs` (scan look and #850 cooldown) and `core/stage.mjs` (giant).
Per capture the daemon's consensus knows no face, several faces, a quality-gate rejection, a face
too far, a presentation-attack refusal, or a face with its similarity; none of it left the
consensus loop, and no existing coarse state follows face presence.

Owner decisions of 2026-12-20: Option B′ (a new request kind instead of a fifth field on
`LockStateResponse`, which would have required editing existing tests), the signal definition, the
readers, the fallback, and the #352 Q2 amendment for this eyes-only bit. No existing test or pin is
edited.

## 2. Architect Design

- Protocol: `RequestKind::LockStateFace` = 6 (declared last), `LockStateFaceResponse` (the four
  `LockStateResponse` fields + `face_in_view`), `LOCK_STATE_FACE_RESPONSE_MAX_PAYLOAD` = 14.
- Daemon board (`lock_state.rs`): per-scan `face_at_ns`, `ScanGuard::face_marker()`,
  `FaceMarker::mark(inference_start_ns, known_ns)` (first hit only, visible at
  `max(start + FACE_IN_VIEW_REVEAL_DELAY_MS, known)`, 400 ms), `face_in_view(uid, now)` true only
  during the running phase of the reveal rule.
- Consensus (`consensus.rs`): `observe_faces(marker, run)` sets a Tokio task-local around the
  unchanged `run_face_consensus*` calls; `detector_hit` classifies each capture result.
- Dispatcher: step 6d serves both kinds; `handle_lock_state_request(.., with_face)` reads the bit
  only for a local seat session; `encode_lock_state_face`.
- Bridge: `client::query_lock_state_face`, `face` module (`FaceView`, `FaceSupport`,
  `shared_fetch_face`, sibling cache `soos-lockstatus.face`), `poll::FacePoller`,
  `watch_with_eyes_face`; `--watch --eyes` uses them.
- Module: `Core.parseFeedFace`, `LockEyesFeed.face`, `T.faceLookMax` 15 s, `T.faceGap` 1.5 s,
  `scanLookAlive`/`holdScanLook` in `moods.mjs`, the giant's face edge in `stage.mjs`.

## 3. Plan Evaluation

`AI/plan_evaluator_report.md`: **APPROVED**, no CRITICAL or MAJOR, 10 MINOR findings, all folded in
(spec §7): failure records of plain clients hold face clients off, two face clients coalesce, an
unreadable inference start never reveals the bit, `parseFeedFace` exported, signal detection by
`typeof f.face === "boolean"`, the fuzz target decodes the face answer, the residual timing and
the infrared caveat recorded in the ADR, the sibling file reuses `shared.rs`'s safe open and
bounded read.

## 4. Tester Contract

New files only (plus one `mod` line each in `crates/daemon/tests/it/main.rs` and
`tests/invariants/src/lib.rs`):

| File | Rows |
|---|---|
| `crates/protocol/tests/lock_state_face_tests.rs` | LEF1 |
| `crates/daemon/tests/it/lock_state_face_board_tests.rs` | LEF2 |
| `crates/daemon/tests/it/lock_state_face_dispatcher_tests.rs` | LEF3, LEF4 |
| `crates/lockstatus/tests/lockstatus_face_tests.rs` | LEF5, LEF6 |
| `tests/lock-eyes/face_signal.test.mjs` | LEF7–LEF9 |
| `tests/invariants/src/lock_eyes_face_contract.rs` | LEF10 |

Red evidence: the Rust suites did not compile against `origin/main` (the specified API did not
exist); the Node suite failed on `Core.parseFeedFace` and the face moods. No existing test was
modified; the #850 suites (`scan_window`, `scan_cooldown`, `scan_cooldown_giant`), T-MOODS, T-SCAN,
LEY15 and every `lock_state_*` Rust suite pass unchanged.

## 5. Auditor Constraints

1. No `unwrap`/`expect`/panic path in the new production code; saturating arithmetic on every stamp
   (`u64::MAX` start: never visible).
2. `lock_state.rs` stays free of logging and of the words banned by LKS; the read path never logs the
   bit (LEF10) and refuses only with `RateLimited`.
3. The bit is read only after the local seat session check; the neutral answer carries `false`.
4. Bounded I/O: 14-byte payload bound; sibling record read at most 65 bytes; the sibling file is
   opened `O_NOFOLLOW`, created 0600, checked owner, one link, no group or other bit on the
   descriptor; the per-user lock still serializes every exchange.
5. No new socket, no new quota, no new daemon connection beyond the old-daemon fallback (one plain
   exchange in the same poll, then 30 s without the face request).
6. QML/JS: no new input, no sound, no network, no object spread or class field in the core; the
   feed argv unchanged (LEY15).

## 6. Implementation

`crates/protocol/src/{types.rs,lib.rs}`, `crates/protocol/fuzz/fuzz_targets/decode_lock_state.rs`,
`crates/daemon/src/{lock_state.rs,consensus.rs,dispatcher.rs,presence/worker.rs}`,
`crates/lockstatus/src/{client.rs,face.rs (new),shared.rs,poll.rs,lib.rs,main.rs}`,
`packaging/quickshell/SoosLockEyes/{LockEyesFeed.qml,LockEyesEyes.qml}`,
`packaging/quickshell/SoosLockEyes/core/{constants.mjs,eyes.mjs,feed.mjs,index.mjs,moods.mjs,stage.mjs}`,
docs (`Docs/IPC_PROTOCOL.md` §14.1, `Docs/DAEMON.md` §3 and §7, `Docs/LOCKSCREEN_WIDGET.md` §14.2
and §14.4), ADR, matrix.

Notable decisions: a Tokio task-local carries the marker so `ConsensusContext` (built literally by
five existing test files) is unchanged and the `run_face_consensus(` call sites pinned by IWP11 and
the presence-unlock contract stay; the face key is opt-in through `--eyes` rather than a new
`--face` flag because the feed argv is pinned; with the signal, the #850 cooldown's 60 s reset
counts from the last face seen while scanning (the state may stay `scanning` for the whole lock).

## 7. Candid Review

See `AI/candid_review_report.md` (fingerprint-bound).

## 8. Verification Results

See the pull request body for the exact gate output.

## 9. Known Limitations / Follow-ups

- When one inference takes longer than 400 ms, the reveal follows the result time (accepted).
- A transient connection failure starts the 30 s hold-off: the eyes fall back to #850 for at most
  30 s.
- Host check on the owner's machine: the look with a face in front of the camera and none
  without (rebuild, then restart `mono-lock`; the daemon restarts with the system switch).
