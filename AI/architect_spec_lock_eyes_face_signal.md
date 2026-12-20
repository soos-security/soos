## Architect Spec — Face-in-View Signal for the Lock-Screen Eyes (GitHub #840, Linear SOOS-63)

Branch `feat/lock-eyes-face-signal`. Phase 1 output for the plan-evaluator, tester, auditor and
developer agents. English only.

Owner decisions of 2026-12-20 (binding):

- **D1, transport: Option B′.** A new `RequestKind::LockStateFace = 6`, answered by a new
  `LockStateFaceResponse` (the four fields of `LockStateResponse` plus `face_in_view`). It is
  served by exactly the `LockState` read path (same readers, same quota, same neutral answer).
  `LockStateResponse`, `LockWidgetState` and every existing pin stay unchanged.
- **D2, signal definition.** Any detector hit during a scan (one face, several faces, a quality-gate
  rejection, a face too far, a presentation-attack failure, a pass) latches the flag for that scan.
  It is revealed at a fixed `FACE_IN_VIEW_REVEAL_DELAY_MS` = 400 ms after the start of the
  inference that saw it, or later when the result is known later. It is cleared when the scan's
  end is revealed (the existing reveal rule). At most one rising edge per scan. It never depends
  on the presentation-attack result, the match, a score or an identity.
- **D3, readers.** Same as `LockState`: an unprivileged peer only for its own UID (`SO_PEERCRED`),
  a local seat session of `uid_hint`, the `LOCK_STATE_MAX_REQUESTS_PER_SEC` quota shared with
  `LockState`. The neutral answer carries `face_in_view = false`.
- **D4, amendment of #352 Q2.** The closed set of lock-screen states (Idle, Scanning, Not
  recognized, intent prompt) is unchanged; the face flag is an extra bit read only by the opt-in
  eyes companion. It is never rendered as words by any adapter.
- **D5, fallback.** A daemon that does not know `LockStateFace` gives no signal; the eyes then
  behave exactly as with the #850 cooldown. No existing test or pin may be edited.

### 0. Facts from the code (2026-12-20, base `28014dbd`)

- `crates/daemon/src/lock_state.rs`: `LockStateBoard` (per UID: `scans`, `scan_id`, `started_ns`,
  `extra_floor_ns`, `running`, `end`), `ScanGuard` from `begin_scan*` and `begin_intent_scan`,
  the reveal rule `max(end, start + REVEAL_FLOOR_NS + extra)`, `MAX_SCANNING_MS` = 10 000.
- Producers: the PAM `Auth` path (`dispatcher.rs`, step 8d-0, `begin_scan`, then
  `run_face_consensus`) and the presence worker (`presence/worker.rs`, `begin_scan_with_extra_floor`
  or `begin_intent_scan`, then `scan()` → `run_face_consensus` or `run_face_consensus_gated`).
  The absence-lock probe (`presence/worker/absence_lock.rs`) runs a consensus without a scan.
- `consensus_loop` (`consensus.rs`) reads each fresh capture, takes `start_ns` from `ctx.clock`
  right before the blocking inference, and maps the `VisionError` of each capture.
- The read path: `handle_lock_state_request` (step 6d) after `SO_PEERCRED`; `encode_lock_state`.
- An old daemon fails to decode an unknown `RequestKind` and closes the connection without an
  answer (`Rejected client message; closing connection`).
- `soos-lockstatus --watch --eyes` (only used by `LockEyesFeed.qml`, whose argv
  `--watch --remote-view --alarm --eyes` is pinned by `lock_eyes_contract.rs` LEY15) polls through
  `Poller` → `shared_fetch` (per-user `flock` and cache record in `soos-lockstatus.lock`).
- `feed.mjs::parseFeedLine` returns exactly four fields (pinned by `feed.test.mjs`);
  `moods.mjs::applyFeed` / `startScan` / `moodOf` own the scan look and the #850 cooldown;
  `stage.mjs::giantInputs` decides the giant's feed edge with `scanLookDue`.

### 1. Protocol (`crates/protocol/src/types.rs`)

- `RequestKind::LockStateFace = 6`: same request fields as `LockState`.
- `pub const LOCK_STATE_FACE_RESPONSE_MAX_PAYLOAD: usize = 14;` (version 1 + state 1 + sequence
  varint ≤ 10 + `remote_view` 1 + `face_in_view` 1).
- `pub struct LockStateFaceResponse { version: u8, state: LockWidgetState, sequence: u64,
  remote_view: bool, face_in_view: bool }` with `is_current()`. `face_in_view` is one raw byte
  `0`/`1`; any other byte is a decode error (serde `bool`, strict codec). No field names forbidden
  data (`score`, `reason`, `frame`, `embedding`, `template`, `session`, `pixel`, `image`, …).
- Strict-codec facts the tests pin: a `LockStateFaceResponse` frame never decodes as a
  `LockStateResponse` or a `Response`, and a `LockStateResponse` frame never decodes as a
  `LockStateFaceResponse` (one byte shorter: truncated).

### 2. Daemon

**2.1 Board (`lock_state.rs`).**
- `pub const FACE_IN_VIEW_REVEAL_DELAY_MS: u64 = 400;`
- `Entry` gains `face_at_ns: Option<u64>`, reset to `None` by every `begin`.
- `ScanGuard::face_marker(&self) -> FaceMarker` (`Clone`, holds the board, the UID and the
  scan id).
- `FaceMarker::mark(&self, inference_start_ns: u64, known_ns: Option<u64>)`: visible instant
  `max(inference_start_ns + DELAY, known_ns.unwrap_or(0))`; stored only when the entry still
  carries this scan id, has no end recorded, and has no stamp yet (first hit wins: one edge).
- `LockStateBoard::face_in_view(&self, uid, now_ns) -> bool`, pure: `true` only while the scan
  is in its running phase as projected by the reveal rule (no end revealed yet and not past
  `MAX_SCANNING_MS`) and `now_ns >= face_at_ns`. Unknown UID: `false`.
- No logging, no `unwrap`/`expect`, none of the words forbidden in `lock_state.rs` by LKS
  (`Frame`, `score`, `template`, `embedding`, `SessionId`, …).

**2.2 Consensus (`consensus.rs`).** New entry point, no change to `ConsensusContext`:
- `pub async fn observe_faces<F: Future>(marker: FaceMarker, run: F) -> F::Output` runs `run`
  with `marker` in a Tokio task-local; `consensus_loop` reads it once at its start
  (`try_with`). The existing `run_face_consensus*` calls stay textually in place (the
  `run_face_consensus(` text of the dispatcher is pinned by IWP11).
- After an inference returns and the suspend check passed, a capture whose result is a
  detector hit calls `marker.mark(start_ns, (ctx.clock)().ok())`. Detector hit = `Ok(_)`,
  `PadFailed`, `IrLivenessGateFailed`, `MultipleFacesDetected`, `FaceTooSmall`, `FaceBlurred`,
  `FaceTooClose`, `InconsistentFaceGeometry`, `FaceTooFar`. Not a hit: `NoFaceDetected`,
  `FaceBelowConfidence`, every other error.
- Callers: the dispatcher Auth path wraps its `run_face_consensus(` call with
  `observe_faces(scan.face_marker(), …)`; the presence worker passes the marker of `published`
  into `scan()` and wraps both consensus calls. The absence-lock probe is not wrapped.

**2.3 Read path (`dispatcher.rs`).** Step 6d accepts `LockState | LockStateFace`;
`handle_lock_state_request` gains `with_face: bool`; the face bit is read only inside the local
seat branch (`self.lock_state.face_in_view(uid_hint, now_ns)`), else `false`; a `LockStateFace`
request is always answered with `LockStateFaceResponse` (also the neutral answer and the clock
failure), a `LockState` request exactly as before (byte-identical). Same quota bucket. Nothing is
logged about the face bit.

### 3. Bridge (`crates/lockstatus`)

- `client::query_lock_state_face(socket, uid, budget) -> Result<FaceAnswer, LockStatusError>`:
  same exchange as `query_lock_state` with `RequestKind::LockStateFace`; decodes
  `LockStateFaceResponse` → `face: Some(bit)`, else a `LockStateResponse` (a legacy answer) →
  `face: None`, else a `Response` → `Refused`, else `Decode`. A non-current version → `Version`.
- New module `face`: `FaceView { view: LockView, face: Option<bool> }`, `FaceSupport` (probe
  state: after an `Io` failure of a face exchange, the face request is not sent for
  `FACE_REPROBE_MS` = 30 000 ms and the same call falls back to a plain `LockState` exchange
  when at least `MIN_EXCHANGE_BUDGET_MS` is left), and `shared_fetch_face(...)`: the same lock,
  cache and back-off rules as `shared_fetch`; the main record is written as `shared_fetch` writes
  it (other clients reuse it); a private sibling file `soos-lockstatus.face` (same safety rules
  as the lock file: private runtime dir, `O_NOFOLLOW`, 0600, owner and link count checked on the
  descriptor, bounded read) holds `f1 <t|f|-> <stamp_ms> <hash:016x>\n`; a cached main record is
  reused by a face client only when the sibling carries the same stamp and socket hash (written
  by the same face exchange), else the face client makes its own exchange under the lock.
- `poll::FacePoller` (like `Poller`), trait `FaceViewSource`, and
  `watch_with_eyes_face(...)`: the loop of `watch_with_eyes`; the line carries
  `"face":true|false` before `"eyes"` only when the daemon gave the signal; without it the line
  is byte-identical to `watch_with_eyes` (the face key is absent). A change of the face bit
  writes a line. `watch_with_eyes` keeps its signature and output.
- `main.rs`: `--watch --eyes` uses `FacePoller` + `watch_with_eyes_face`. `--eyes` is itself
  opt-in (only the eyes feed passes it), so no new flag is added: a `--face` flag would require
  changing the pinned feed argv (LEY15), which D5 forbids.
- `MAX_EYES_JSON_LINE_BYTES` (160) still bounds the longest line (123 + 13 = 136 bytes).

### 4. Quickshell module (`packaging/quickshell/SoosLockEyes`)

- `feed.mjs`: new `parseFeedFace(text) -> true | false | null` (null: invalid line, absent key
  or non-boolean value). `parseFeedLine` unchanged.
- `LockEyesFeed.qml`: `property var face: null`, set in `accept()` from `Core.parseFeedFace`,
  `null` in `off()`. `LockEyesEyes.qml` passes `face` in the per-tick feed object and in
  `feedKey`.
- `constants.mjs` `T`: `faceLookMax: 15000` (longest scan look kept alive by a face) and
  `faceGap: 1500` (a face that drops for less, e.g. between two back-to-back scans, keeps the
  look).
- `moods.mjs`: `sim.face` (`null` = no signal). `applyFeed` reads `f.face` (boolean or null).
  - **No signal** (`face === null`): exactly today (`startScan` on every transition into
    `scanning`).
  - **Signal**: a transition into `scanning` starts a look only when the face is already true;
    a rising face edge while scanning starts a look (through `startScan`, so the #850 cooldown
    caps it) unless a look is already alive. A look stays alive while
    `now - scanStart < T.scanLook`, or while the feed is scanning, the face is true (or dropped
    less than `T.faceGap` ago) and `now - scanStart < T.faceLookMax`.
- `stage.mjs::giantInputs`: with a signal, a transition into `scanning` without a face is not a
  feed edge; a rising face edge that the band turns into a new look is one (same `scanLookDue`
  rule).

### 5. Acceptance and tests (all new files; matrix LEF1–LEF10)

| Row | Contract | Test file |
|---|---|---|
| LEF1 | wire value 6, layout, bound 14 tight, strict bool, no cross-decoding | `crates/protocol/tests/lock_state_face_tests.rs` |
| LEF2 | board: latch, reveal delay, first hit only, cleared at the reveal, same timeline for an early and a full-length end, superseded scan ignored, `MAX_SCANNING_MS`, unknown UID | `crates/daemon/tests/it/lock_state_face_board_tests.rs` |
| LEF3 | dispatcher: `LockStateFace` answers the face bit for a local seat session only, neutral `false`, shares the quota, `LockState` unchanged; an Auth scan with a face (live or spoof) raises it, without a face never | `crates/daemon/tests/it/lock_state_face_dispatcher_tests.rs` |
| LEF4 | consensus: detector-hit classification through `observe_faces`; no marker, no effect | same file as LEF3 |
| LEF5 | client: face answer, legacy answer → no signal, refusal, old daemon (close) → fallback and probe hold-off | `crates/lockstatus/tests/lockstatus_face_tests.rs` |
| LEF6 | sibling cache file rules and the eyes line with and without the key | same file as LEF5 |
| LEF7 | `parseFeedFace` | `tests/lock-eyes/face_signal.test.mjs` |
| LEF8 | moods: no signal = #850; signal: no look without a face, look on the edge, kept while the face stays, capped, cooldown still caps | same file |
| LEF9 | giant: scanning without a face is no edge; a granted face look is | same file |
| LEF10 | static: protocol, docs, ADR, feed wiring | `tests/invariants/src/lock_eyes_face_contract.rs` |

Existing suites that must stay green unchanged: `scan_window`, `scan_cooldown`,
`scan_cooldown_giant`, `moods` (T-MOODS), `scan` (T-SCAN), every `lock_state_*` Rust suite, LEY15.

### 6. Threat notes

- Timing: the visible instant is the inference start plus a constant, not the moment the result
  is known, so the shorter processing of a capture that fails presentation-attack detection
  (no embedding step) is hidden unless one inference runs longer than 400 ms.
- An early end (presentation-attack veto at the first capture) and a full-length non-match have
  the same face timeline: latched until the same reveal instant.
- What is learned: "the detector saw a face in this scan". On an infrared sensor this also says
  whether an artefact is detected as a face before presentation-attack detection (never whether
  it passes), and it gives same-user processes a coarse face-presence sensor. Accepted in the ADR.
- Residual timing: when one inference takes longer than the 400 ms delay, the reveal follows the
  result time and shows that inference's duration (accepted in the ADR).
- Rate: at most one rising edge per scan; scans start at least `NOT_RECOGNIZED_REVEAL_FLOOR_MS`
  apart after a scan that did not unlock; the read path keeps its 8 per second per-UID quota.

### 7. Plan evaluation (2026-12-20)

`AI/plan_evaluator_report.md`: APPROVED, 10 MINOR findings, folded in: the face client honours
failure records of plain clients (LEF6 test), two face clients coalesce (LEF6 test), an unreadable
inference start never reveals the bit (LEF2 test), `parseFeedFace` exported from `core/index.mjs`,
`typeof f.face === "boolean"` for the signal, the fuzz target `decode_lock_state` also decodes the
face answer, the residual timing and the infrared caveat recorded in the ADR, the sibling file
reuses the safe open and bounded read of `shared.rs`. The 60 s cooldown reset counts from the
last face seen while scanning when the signal is present (the state may stay `scanning`).
