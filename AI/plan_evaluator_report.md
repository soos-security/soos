# Plan Evaluation Report

- **Date**: 2026-12-20
- **Issue**: Face-in-view signal for the lock-screen eyes (GitHub #840, Linear SOOS-63; `AI/BACKLOG.md` section "Lock-Screen Eyes Companion (GitHub #840)", no sub-item yet)
- **Branch**: `feat/lock-eyes-face-signal`
- **Base commit**: `28014dbd` (= `main`)
- **Spec**: `AI/architect_spec_lock_eyes_face_signal.md` (untracked, Phase 1 output)
- **Scope**: design correctness, privacy and oracle analysis, compatibility, "no existing test or pin edited", test power. Owner decisions D1 to D5 are binding and were not re-debated.

Process note: when this evaluation ran, Phase 2 files already existed in the worktree
(`crates/protocol/tests/lock_state_face_tests.rs`, `crates/daemon/tests/it/lock_state_face_*_tests.rs`,
`crates/lockstatus/tests/lockstatus_face_tests.rs`, `tests/lock-eyes/face_signal.test.mjs`, and `mod` lines
in `crates/daemon/tests/it/main.rs` and `tests/invariants/src/lib.rs`). They were not reviewed here. The
tester must check them against the amendments in section 4.

## 1. Coverage Matrix

| Acceptance line / decision | Spec element | Status |
|---|---|---|
| D1: `RequestKind::LockStateFace = 6`, `LockStateFaceResponse`, served by the `LockState` read path, `LockStateResponse` unchanged | §1, §2.3; LEF1, LEF3 | Covered |
| D2: any detector hit latches; visible at `start + 400 ms` or later when known; cleared at the reveal; one edge per scan; independent of PAD, match, score, identity | §2.1 `FaceMarker::mark`, `face_in_view`; §2.2 hit table; LEF2, LEF4 | Covered (see F2, F7) |
| D3: same readers, `SO_PEERCRED`, local seat, shared quota, neutral `false` | §2.3; LEF3 | Covered |
| D4: closed state set unchanged, bit read only by the eyes, never rendered as words | §1 (no `LockWidgetState` change), §3 (key only with `--eyes`), §4; LEF10 | Covered (ADR wording: F8) |
| D5: an old daemon gives no signal, eyes behave as #850; no existing test or pin edited | §3 `FaceSupport` fallback, §4 "no signal" branch; LEF5, LEF8 | Covered (see F1, F3, F4) |
| Old bridge + new daemon | `LockState` path byte-identical (§2.3) | Covered |
| New bridge + old QML module | `parseFeedLine` ignores extra keys (`feed.mjs::parseChecked` checks only presence) | Covered, not stated in the spec |
| New QML module + old bridge | no `face` key → `parseFeedFace` → `null` → #850 path | Covered |
| Docs, ADR, backlog, matrix | LEF10 "docs, ADR" | Partial (F8) |

## 2. Facts Verified Against Code

| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| Board entry fields `scans, scan_id, started_ns, extra_floor_ns, running, end` | `crates/daemon/src/lock_state.rs:132-145` | same | Yes |
| Reveal rule `max(end, start + REVEAL_FLOOR_NS + extra)` | `lock_state.rs:151-160` (`Entry::project`) | same | Yes |
| `MAX_SCANNING_MS` | `lock_state.rs:69` | 10 000 | Yes |
| `NOT_RECOGNIZED_REVEAL_FLOOR_MS` covers the longest non-matching scan | `lock_state.rs:59-63` | wake + settle + decision budget + 50 + 90 = 3240 ms | Yes |
| `settle` ignores a superseded scan or a second end | `lock_state.rs:322-339` | `entry.scan_id != scan_id \|\| entry.end.is_some()` | Yes |
| Auth step 8d-0 `begin_scan`, then `run_face_consensus(` | `crates/daemon/src/dispatcher.rs:2252`, `:2310` | same | Yes |
| Presence `begin_scan_with_extra_floor` / `begin_intent_scan`, then `scan()` with both consensus calls | `crates/daemon/src/presence/worker.rs:1036-1046`, `:1263`, `:1267` | same | Yes |
| Absence probe runs a consensus without a scan | `presence/worker/absence_lock.rs:267`; ABL8 forbids `begin_scan`/`lock_state` there | same | Yes |
| `start_ns` read right before the blocking inference | `crates/daemon/src/consensus.rs:510` | `(ctx.clock)().unwrap_or(u64::MAX)`, after the permit, before `inference.run` | Yes (F6: `u64::MAX` case) |
| Suspend check after the inference, then the `VisionError` mapping | `consensus.rs:553-666` | same | Yes |
| Hit / non-hit table | `consensus.rs:582-666` | `Ok`, `PadFailed`, `IrLivenessGateFailed`, `MultipleFacesDetected`, quality gate (4), `FaceTooFar` are evaluations; `NoFaceDetected`, `FaceBelowConfidence` map to `no_face`; `Inference` and other errors abort | Yes |
| PAD runs before the embedding (a PAD failure is shorter) | `crates/vision/src/pipeline.rs:652-671` | PAD at step 4, embedding at step 6 | Yes |
| Typical inference duration vs 400 ms | `crates/daemon/src/inference.rs:36,40` | estimate 80 ms, clamp 1000 ms | Yes (400 ms covers the nominal case) |
| `ConsensusContext` literals in tests (reason for a task-local) | `crates/daemon/tests/it/{presence_consensus,presence_attention,consensus_face_too_close,presence_wake_settle_consensus,consensus_suspend_gap}_tests.rs` | struct literals | Yes, task-local justified |
| Step 6d, after `SO_PEERCRED` | `dispatcher.rs:1664-1702` | same | Yes |
| Old daemon closes without an answer on an unknown kind | `dispatcher.rs:1180-1202` | `decode_client_message` error, log text "Rejected client message; closing connection" (error string "Rejected client frame: …") | Wording only (F9) |
| `RequestKind` wire index = declaration order (postcard serde) | `crates/protocol/src/types.rs:57-82` | `#[derive(Serialize, Deserialize)]`, last variant 5 | Yes; 6 must be declared last |
| `LOCK_STATE_RESPONSE_MAX_PAYLOAD` | `types.rs:377` | 13, so 14 for the face response | Yes |
| Strict codec, no cross-decoding | `crates/protocol/src/codec.rs:277-288` | trailing bytes rejected; `Response` ≥ 21 bytes | Yes |
| Quota 8/s per peer UID, sliding window | `lock_state.rs:72`, `crates/policy/src/rate_limit.rs:115` | same | Yes |
| `Poller` → `shared_fetch`, flock + cache in `soos-lockstatus.lock` | `crates/lockstatus/src/poll.rs:76`, `shared.rs:89` | same | Yes |
| `MIN_EXCHANGE_BUDGET_MS`, `CACHE_FRESH_MS`, `EXCHANGE_BUDGET_MS` | `shared.rs:38,32`, `lib.rs:37` | 50, 250, 250 | Yes |
| `MAX_EYES_JSON_LINE_BYTES`, `MAX_FEED_LINE` | `crates/lockstatus/src/lib.rs:68`, `core/constants.mjs:7` | 160, 160; longest line 122 to 123 bytes, +13 = 136 | Yes |
| Feed argv pinned | `tests/invariants/src/lock_eyes_contract.rs:44` (LEY15) | `--watch --remote-view --alarm --eyes`, no `--interval`, so 500 ms polls | Yes |
| `parseFeedLine` four fields pinned | `tests/lock-eyes/feed.test.mjs:113` | same | Yes |
| `applyFeed` / `startScan` / `moodOf` / `scanLookDue` / `giantInputs` | `core/moods.mjs:79,184,189,206`, `core/stage.mjs:592-606` | same | Yes (F3) |
| The locker's `Binding` hands the `LockEyesFeed` item itself to `LockEyesEyes.feed` | `Docs/LOCKSCREEN_WIDGET.md:954-959` | `value: soosEyesFeedLoader.item` | Yes: a new `face` property reaches the eyes with no locker-config change |
| Mock daemon of the lockstatus suites answers `LockStateResponse` to any request | `crates/lockstatus/tests/common/mod.rs:208-262` | yes | Yes: LEY4 CLI lines stay byte-identical through the spec's "legacy answer → `face: None`" path |

## 3. Pillar Analysis

### Pillar 1 — Architecture & threat model
- Failure scenario: the face bit reveals the PAD outcome through its clearing time. A PAD veto at
  the first capture records its end about 80 ms after the inference starts; a non-match runs to the
  decision budget. If `face_in_view` were cleared at the recorded end, the veto would show. The spec
  clears it only at the reveal (`max(end, floor)`), which already hides the early end (VPAD-01). It
  holds because the floor covers the longest scan (verified: the last admitted inference starts no
  later than about `floor - 220 ms`, so a late first hit is invisible in both cases).
- Failure scenario: rise-time oracle. Visible instant = `max(inference start + 400, known)`. PAD-fail
  inferences skip alignment and embedding, so they finish earlier. Below 400 ms (nominal 80 ms) both
  rise together. Above it (CPU starvation, slow hosts; the estimate clamp is 1000 ms) the PAD-fail
  capture rises earlier, at 500 ms poll granularity. D2 accepts this residual explicitly, and §6
  states it. Recorded as F7 (document it, test it).
- Failure scenario: identity or match. Any detector hit latches the same bit, whatever the UID,
  match or attention gate does, and a `Recognized` end follows the same reveal. No leak.
- Failure scenario: superseding scans. `begin` resets `face_at_ns`, and a stale `FaceMarker` (the
  presence consensus finishing after a PAM preemption) is rejected by the scan-id check. The reset
  happens at begin whatever the previous scan did, as the sequence does. No leak.
- New information exposed: a same-UID process gets a "face in front of the camera during a scan"
  sensor. On an IR sensor, the bit also tells someone at the screen whether an artefact is detected
  *in that IR sensor* (before the IR gate and PAD). §6 says this is "computable offline with the
  public detector model", which is not true for the target's IR imaging. F8.
- Result: PASS, with MINOR findings F7 and F8.

### Pillar 2 — PAM deadline & concurrency
- `crates/pam` is untouched (`test_lks_pam_module_is_untouched` stays valid). The daemon read path
  is unchanged in cost: one extra pure board read inside the bounded local-seat branch. The bridge
  is user-level with a 250 ms cumulative budget, and the fallback exchange is only attempted with
  at least 50 ms left.
- Failure scenario: the task-local `observe_faces` leaks into an unrelated consensus. Only the Auth
  call and the two presence calls are wrapped; the absence probe runs from `absence_watch`, outside
  `scan()`. No spawned task crosses the scope (`consensus_loop` is awaited inline).
- Failure scenario: shared quota. Face clients cannot reuse records written by plain clients, so the
  per-user coalescing can split into two streams. Worst case: plain clients at 4 Hz plus the eyes at
  2 Hz (fixed argv, 500 ms default) = 6/s, below the 8/s quota. The crate doc ("never reach the
  daemon quota") still holds, but only with this margin. F5.
- Result: PASS, MINOR F5.

### Pillar 3 — Panic safety & fail-closed
- Failure scenario: a clock failure inside `consensus_loop` gives `start_ns = u64::MAX`. `mark` must
  use saturating arithmetic, or it overflows (a panic in debug, a wrap to an early instant in
  release). The spec does not say this. F6.
- An error never becomes a face: transport errors give `face: None`, the neutral answer `false`, and
  any invalid line `null`. Nothing on the authentication path changes, and no `PAM_SUCCESS` path is
  touched.
- Result: PASS, MINOR F6.

### Pillar 4 — Dependencies
- No new crate and no new dependency. `tokio::task_local!` is already available through the
  daemon's `tokio`. No OpenCV or nokhwa. `forbid(unsafe_code)` is unchanged.
- Result: PASS.

### Pillar 5 — Data confidentiality
- The face bit is one boolean. There is no score, count, timestamp or identity on the wire, in the
  cache sibling (`f1 <t|f|-> <stamp> <hash>`) or in logs. `lock_state.rs` still avoids every LKS
  word (`FaceMarker` contains no forbidden substring). The sibling file must follow the LKA12 rules
  (`O_NOFOLLOW`, 0600, `nlink`, owner) the same way `open_lock_file` does. F10 asks the developer
  to reuse that helper rather than copy it.
- Failure scenario: an extra encoder in the bridge leaks the face bit to non-eyes clients. The key
  is emitted only by `watch_with_eyes_face`, which only `--watch --eyes` reaches.
- Result: PASS.

### Pillar 6 — Test integrity
- Existing pins the plan must respect but does not name (F1):
  - RVI7 (`lock_state_contract.rs:376-378`): `handle_lock_state_request` must keep the literal
    texts `encode_lock_state(LockStateView::neutral(), false)`, `(LockStateView::neutral(), false)`
    and `self.lock_state.remote_view_active(now_ns)`.
  - LKS (`lock_state_contract.rs:272-315`): the read path must not contain `camera`, `pipeline`,
    `policy`, `evidence`, `begin_scan` or `warn!`, and no `debug!` may mention `state` or
    `sequence`.
  - IWP11 and the presence-unlock contract: the text `run_face_consensus(` must stay in the
    dispatcher and the worker.
  - `test_ipc_protocol_doc_wire_indices_match_code` fails until `Docs/IPC_PROTOCOL.md` gains
    `` | `RequestKind::LockStateFace` | 6 | ``.
  - Existing JS feed objects (`core/eyes.mjs:24` and every scan, cooldown and moods test) have no
    `face` key.
- Test power: see F2, F3 and F7. LEF2 and LEF3 have the right subjects. Some wrong implementations
  would still pass unless the cases are named.
- Result: PASS, with MINOR findings F1 to F4.

## 4. Findings

- **[MINOR] F1 — Existing pins not listed.** The spec says no test or pin is edited but does not name
  the textual pins the developer must respect. Required change: add to §2.3 and §5 the RVI7
  literals, the LKS read-path word ban, IWP11 / presence-unlock `run_face_consensus(`, the IPC doc
  wire-row test, and the LEY15 argv. State that the face path keeps
  `encode_lock_state(LockStateView::neutral(), false)` verbatim, for example with a separate
  `encode_lock_state_face` chosen by `with_face`. Also state that the only additive edits to
  existing test files are the `mod` registrations in `crates/daemon/tests/it/main.rs` and
  `tests/invariants/src/lib.rs`.
- **[MINOR] F2 — Test power, oracle cases.** Name these cases explicitly. (a) LEF2: a mark with
  `known_ns > start + 400` becomes visible at `known_ns`, and one with `known_ns < start + 400` at
  `start + 400`. This kills both `min` and "ignore known" implementations. (b) LEF3 at dispatcher
  level: a spoof-vetoed Auth scan and a full-length non-match give an identical `face_in_view`
  sequence when sampled at the same offsets, until the same reveal instant. This kills "clear at
  the recorded end". (c) LEF4: one row per `VisionError` variant the loop maps, `FaceBelowConfidence`
  included, plus "the absence probe never marks".
- **[MINOR] F3 — Undefined `face` in the JS core.** `applyFeed` must treat every non-boolean `f.face`
  (`undefined`, absent, a string) as `null`, by `typeof f.face === "boolean" ? f.face : null`, not
  `=== null`. Otherwise every existing feed object (no `face` key) enters "signal" mode and breaks
  T-SCAN, `scan_window` and the cooldown suites. `applyFeed`'s early-return equality must include
  the face. Required change: state both in §4, export `parseFeedFace` from `core/index.mjs`, and
  define the mode switch (signal ↔ null mid-scan: no look is started or cut by the switch itself).
  Avoid `?.` and `??`, which T-STATIC bans.
- **[MINOR] F4 — Shared back-off bypass.** "A cached main record is reused by a face client only when
  the sibling matches" also skips *failure* records written by plain clients, so a face client would
  contact a failing daemon during the shared error back-off. Required change: a face client honours
  any failure record (`failures > 0`, within `freshness_ms`) whatever the sibling says, and returns
  `face: None` for it. Add a LEF6 case.
- **[MINOR] F5 — Combined rate.** State the worst-case per-UID exchange rate (plain clients ≤ 4/s, plus
  the face stream ≤ 2/s at the fixed 500 ms interval, plus one fallback exchange per 30 s on an old
  daemon) against the 8/s quota. Add a LEF6 case: two face clients within `CACHE_FRESH_MS` make one
  exchange.
- **[MINOR] F6 — Saturating arithmetic in `mark`.** `start_ns` can be `u64::MAX`
  (`consensus.rs:510`). Require `saturating_add` for `start + DELAY` and `saturating_mul` for the ms
  to ns conversion, and add a LEF2 case where `mark(u64::MAX, None)` never becomes visible and
  never panics.
- **[MINOR] F7 — Residual timing oracle not pinned.** The D2 residual (an inference longer than
  400 ms exposes the shorter PAD-failure processing) is stated in §6 but not tested or recorded.
  Required change: the ADR records it with its condition (inference above 400 ms, estimate clamp
  1000 ms) and the 500 ms poll granularity. LEF2 or LEF4 pins that, below 400 ms, the visible
  instant is the same for `PadFailed` and `Ok`.
- **[MINOR] F8 — Threat note and documentation set.** In §6, replace "computable offline with the
  public detector model" with: the bit can show whether an artefact is detected in the target's
  sensor (IR included) before PAD, and a same-UID process gets a face-presence signal during scans.
  Both are accepted by D2 and D3. List the documents to change: `Docs/IPC_PROTOCOL.md` (wire row,
  `LOCK_STATE_FACE_RESPONSE_MAX_PAYLOAD`, the new response), `Docs/DAEMON.md` §3 (authorization row),
  `Docs/LOCKSCREEN_WIDGET.md` §14 (the `face` key and the eyes behaviour), and a new ADR in
  `AI/DECISIONS.md` that amends #352 Q2 (D4), item (3) of ADR 2026-12-14 "Opt-In Lock-Screen Eyes
  Companion" ("no new lock-screen state") and the eyes line format. Also list the `AI/BACKLOG.md`
  sub-item and the matrix rows LEF1 to LEF10, and add a `LockStateFaceResponse` decode to the fuzz
  harness (`decode_lock_state` or a new target in `.github/workflows/fuzz.yml`), following the LKS
  precedent.
- **[MINOR] F9 — Small corrections.** The log text of §0 is "Rejected client message; closing
  connection". State that `LockStateFace` must be the last-declared `RequestKind` variant, because
  postcard encodes the declaration index. State that an `Io` from the auth-reserved connection or a
  restarting daemon also triggers the 30 s face hold-off, which only degrades the eyes to #850 and is
  accepted. Note that an old daemon logs one throttled `warn!` per reprobe.
- **[MINOR] F10 — Reuse of the safe-open helper.** The sibling file `soos-lockstatus.face` should reuse
  `shared.rs`'s private-file open and bounded read (generalised over the file name) instead of a
  copy, so LKA12's checks keep covering one code path.

There are no CRITICAL or MAJOR findings. The core design is sound: the latch is cleared at the
reveal and not at the recorded end, scan-id gating, a task-local instead of a `ConsensusContext`
field, the strict-codec separation, and the legacy-answer fallback that keeps LEY4 byte-identical.

## 5. Verdict
VALIDATION_VERDICT: APPROVED

The MINOR findings F1 to F10 must be folded into the spec, or into the Phase 2 tests and the
auditor constraints, before the developer phase. F2, F3, F4 and F6 change test content, so the
tester must check the Phase 2 files already in the worktree against them.
