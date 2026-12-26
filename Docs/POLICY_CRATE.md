# Policy Crate Specification (`soos-policy`)

## 1. Overview & Architecture

The `soos-policy` crate provides pure authorization logic and per-UID rate limiting for the `soos` biometric PAM ecosystem.
It strictly operates as a **Zero I/O** component:
- Zero filesystem access
- Zero network sockets
- Zero asynchronous runtimes
- Zero clock syscalls (accepts monotonic timestamps as arguments)

```
                       ┌──────────────────────────────┐
                       │         soos-daemon          │
                       └──────────────┬───────────────┘
                                      │ In-Memory Call
                                      ▼
                       ┌──────────────────────────────┐
                       │         soos-policy          │
                       │                              │
                       │  ┌────────────────────────┐  │
                       │  │   RateLimiter (Sliding)│  │
                       │  └───────────┬────────────┘  │
                       │              ▼               │
                       │  ┌────────────────────────┐  │
                       │  │   AuthorizationEngine  │  │
                       │  │   - ThresholdConfig    │  │
                       │  │   - AuthContext        │  │
                       │  └───────────┬────────────┘  │
                       └──────────────┼───────────────┘
                                      ▼
                      (Verdict, ReasonClass)
```

---

## 2. Request State Matrix Alignment

Adheres strictly to `AI/ARCHITECTURE.md` §3 Request State Matrix:

| Condition | `Verdict` | `ReasonClass` | System Effect |
|---|---|---|---|
| `score >= threshold && pad_passed && face_count == 1 && session_valid` | `Verdict::Allow` | `ReasonClass::FaceMatch` | `PAM_SUCCESS` |
| `face_count == 0` | `Verdict::Deny` | `ReasonClass::NoFace` | `PAM_IGNORE` |
| `face_count > 1` | `Verdict::Deny` | `ReasonClass::MultipleFaces` | `PAM_IGNORE` |
| `!pad_passed` | `Verdict::Deny` | `ReasonClass::PadFailed` | `PAM_IGNORE` |
| `score < threshold \|\| !score.is_finite()` | `Verdict::Deny` | `ReasonClass::ScoreBelowThreshold` | `PAM_IGNORE` |
| `!session_valid` | `Verdict::ProtocolError` | `ReasonClass::UidMismatch` | `PAM_IGNORE` |
| Rate limit reached | `Verdict::ProtocolError` | `ReasonClass::RateLimited` | `PAM_IGNORE` |

Non-finite floating-point scores (`f32::INFINITY`, `f32::NEG_INFINITY`, `f32::NAN`) are strictly classified as non-authorizing denials.

The per-capture `Allow` row above is a necessary, not sufficient, condition: the daemon only
authorizes once the multi-frame consensus of section 5 is reached.

---

## 3. Threshold Configuration (`ThresholdConfig`)

Biometric and Presentation Attack Detection (PAD) thresholds are configured via `ThresholdConfigBuilder`:

```rust
use soos_policy::ThresholdConfig;

let config = ThresholdConfig::builder()
    .match_threshold(0.50) // SFace on LFW: FAR 3.9e-6, TAR 0.957 (target FAR <= 0.1%, GitHub #278)
    .pad_threshold(0.85)   // Sourced from NIST SP 800-63B guidelines
    .build()?;
```

### Invariant Checks
- Range: `[0.0, 1.0]`
- Rejects `NaN` and `Infinite` values with `PolicyError::InvalidThreshold`

### Security Floor for Operator Configuration (GitHub #170, PAD-04)
`build()` only checks the mathematical domain, so `pad_threshold = 0.0` is in range yet accepts
every frame as live. Operator-supplied thresholds (`[pipeline.thresholds]` in
`/etc/soos/daemon.toml`) are therefore built with `ThresholdConfigBuilder::build_with_security_floor()`,
which additionally refuses:

| Setting | Floor constant | Value | Rationale |
|---|---|---|---|
| `match_threshold` | `ThresholdConfig::MIN_MATCH_THRESHOLD` | `0.40` | Lower cosine thresholds accept unrelated faces |
| `pad_threshold` | `ThresholdConfig::MIN_PAD_THRESHOLD` | `0.50` | `0.0` / negative values disable anti-spoofing |

`soos-daemon` maps the error to `DaemonError::Config` and refuses to start (fail closed; there is
no override flag). `ThresholdConfig::new_raw` performs no validation and is never used outside
`soos-policy` (invariant `pad_contract::test_thresholds_never_built_unvalidated_outside_policy`).

---

### Shared `[pipeline.thresholds]` Parser (GitHub #525, ENRL-02)

`threshold_file.rs` holds the one parser of the operator section `[pipeline.thresholds]` of `daemon.toml`, used by `soos-daemon` and `soos-enroll`:

- `ThresholdConfigFile` (serde, optional `match_threshold` / `pad_threshold`) and `ThresholdConfigFile::apply_with_security_floor(base)`: the present keys are merged over `base` and validated with `build_with_security_floor`. `soos-daemon` deserializes it inside its own configuration structs.
- `pipeline_thresholds_from_toml(text)`: parses a string, performs no I/O. `Ok(None)` when the section is absent (the defaults apply), `Ok(Some(config))` when it is present, and a `ThresholdFileError` (`Malformed`, `PipelineNotATable`, `ThresholdsMistyped`, `Invalid(PolicyError)`) otherwise; callers fail closed. Error texts name the section and the key, never a line of the file. Other keys of the file are not looked at, and unknown keys of the section are ignored as the daemon has always ignored them.

The crate depends on `serde` and `toml` for this parser; both are portable, so the crate stays in the macOS portable set.

## 4. Deterministic Per-UID Rate Limiting (`RateLimiter`)

Implements a sliding-window rate limiter tracking requests per target UID.
Memory growth is strictly bounded to prevent Denial of Service (DoS) through spoofed UIDs:
- **Configurable Capacity**: `RateLimitConfig::max_tracked_uids` (default: 1,024 UIDs).
- **Dual Eviction Strategy**:
  1. On capacity saturation, expired entries across all UIDs are pruned first (`prune_stale`).
  2. If capacity remains saturated, the least recently used (LRU) UID—determined by oldest active attempt timestamp—is evicted.
- **Fail-Closed Guarantees**: A capacity of zero immediately rejects attempts with `PolicyError::RateLimitExceeded`.
- **Default Budget**: `RateLimitConfig::DEFAULT_MAX_ATTEMPTS` is 40 attempts per 60 s window (`DEFAULT_WINDOW_DURATION_NS`), shared by every face request (`sudo`, GDM, lock screens) and by the presence auto-unlock scans of the daemon (GitHub #323, owner decision 2026-10-02; it was 5 attempts before).
- **Reserve-Keeping Recording**: `RateLimiter::check_and_record_with_reserve(uid, now, reserve)` (and `AuthorizationEngine::record_attempt_with_reserve`) prunes expired attempts, then records one attempt only while more than `reserve` attempts remain in the window, evaluated and recorded inside one `&mut self` call. When `remaining <= reserve` it returns `RateLimitExceeded` without recording; `reserve = 0` behaves exactly like `check_and_record`, and `reserve >= max_attempts` always refuses. The daemon's presence worker calls it with `PRESENCE_RESERVED_ATTEMPTS` (5), so PAM always keeps at least 5 attempts of every window.

```rust
use soos_policy::{RateLimiter, RateLimitConfig};

let config = RateLimitConfig::new(5, 60_000_000_000) // 5 attempts per 60s
    .with_max_tracked_uids(1024);
let mut limiter = RateLimiter::new(config);

let now_monotonic_ns = 1_000_000_000;
limiter.check_and_record(1000, now_monotonic_ns)?;
```

### 4.1 Escalating Per-UID Presentation-Attack Back-off (`FaceBackoff`, review DDEC-01, GitHub #507)

`FaceBackoffConfig` / `FaceBackoff` / `BackoffDecision` (`crates/policy/src/face_backoff.rs`)
are a second, additive layer on top of `RateLimiter`, keyed on a dimension the sliding-window
budget above never sees: **presentation-attack vetoes only**, never a non-match, a no-face
capture or an empty-room presence scan (fix-design caveat `G202-01`). The numeric
`RateLimitConfig::DEFAULT_MAX_ATTEMPTS` budget documented in §4 is an owner decision
(`AI/DECISIONS.md` ADR 2026-10-02 item (8) / risk (b)) and is **not** changed by this
mechanism.

- `FaceBackoffConfig::DEFAULT_FREE_VETOES` (3) vetoes cost nothing; veto number
  `free_vetoes + 1 + k` costs `min(base_cooldown_ns * 2^k, max_cooldown_ns)` (checked
  multiplication: an extreme veto count clamps to the cap; the cool-down never decreases
  and never wraps back to zero, which a bare `base << k` did from veto 58 on), from
  `DEFAULT_BASE_COOLDOWN_NS` (30 s) up to `DEFAULT_MAX_COOLDOWN_NS` (15 min).
- `DEFAULT_DECAY_NS` (1 h) of quiet forgets a UID's veto counter.
- `DEFAULT_MAX_TRACKED_UIDS` (1024) bounds memory; the eviction candidate at capacity is the
  least recently vetoed UID that is **not** currently cooling down, so an attacker steering
  the attacker-controlled `uid_hint` against other UIDs cannot walk a real target's
  escalation out of the table.
- The crate stays clockless and zero-I/O (`check`/`record_veto`/`prune` take the caller's
  `now_unix_ns`, `CLOCK_REALTIME` because the state must survive a reboot, which
  `CLOCK_MONOTONIC` cannot express) and `encode_state`/`decode_state` are a pure line codec
  that never panics on arbitrary input; `soos-daemon`'s `FaceBackoffStore`
  (`crates/daemon/src/backoff_store.rs`) is the only place this state touches disk, under
  `/var/lib/soos/state/face-backoff.state` (mode `0600`), so this crate's zero-I/O contract
  (§1, the portable-macOS set) is unaffected.
- **Terminal "password required" state** (owner ruling of 2026-12-03, GitHub #507):
  `FaceBackoff::with_password_required_after(n)` (default
  `FaceBackoffConfig::DEFAULT_PASSWORD_REQUIRED_VETOES` = 7 charged vetoes, applied by the
  daemon; a builder, not a `FaceBackoffConfig` field, so the plain `FaceBackoff::new` keeps the
  bounded ladder) makes the `n`-th charged veto end the cool-down ladder: the entry's
  `cooldown_until_unix_ns` becomes `u64::MAX`, `check` keeps answering `CoolingDown`,
  `password_required(uid, now)` reports it, and the entry is exempt from decay, `prune`,
  load-time decay and capacity eviction. `reset_uid(uid) -> bool` is the only way out; this crate
  authorizes nothing, the daemon calls it only for a root peer's `PasswordSucceeded` event
  (`Docs/DAEMON.md` §1.4). `with_password_required_after(0)` disables the state and drops loaded
  terminal entries, so an operator is never held by a stale file.

```rust
use soos_policy::{FaceBackoff, FaceBackoffConfig, BackoffDecision};

let mut backoff = FaceBackoff::new(FaceBackoffConfig::default());
let now_unix_ns = 1_795_000_000_000_000_000;
match backoff.record_veto(1000, now_unix_ns) {
    BackoffDecision::Allowed => {}
    BackoffDecision::CoolingDown { retry_after_ns, vetoes } => { /* refuse, log vetoes */ }
}
```

### 4.2 Constant-Time Denial Floor (`verdict_release_ns`, review VPAD-01, GitHub #631)

`crates/policy/src/release_floor.rs` is a pure, `const`, allocation-free function:
`verdict_release_ns(verdict, decided_at_ns, floor_ns)` returns `decided_at_ns` for `Allow`
(a success has no reason to wait) and `max(decided_at_ns, floor_ns)` for every other
verdict, so a presentation-attack veto (which ends the daemon's consensus loop at the first
spoof-classified capture), a non-match, a stale capture and an internal abort are all
released no earlier than `floor_ns`, whatever instant they were actually decided at. There is
no arithmetic — the function only selects between its two inputs — so it cannot overflow and
`u64::MAX` is a legal `floor_ns`. `soos-daemon`'s `ConnectionDispatcher::hold_denial_until_floor`
is the only caller: the floor is the request deadline, so the hold can never push a response
past the client's own timeout.

The floor is only a lower bound, so the caller must also decide in time: the daemon's consensus loop
stops waiting for an inference in flight at the same deadline (`Docs/DAEMON.md` §4, item 4).

---

## 5. Multi-Frame PAD Consensus (`PadAggregator`)

The daemon evaluates several camera captures per authentication request. Authorizing on the first
capture that passed PAD and matching gave an attacker one independent liveness trial per capture
(GitHub #147 / review finding PAD-02). `pad_consensus.rs` replaces that rule with a zero-I/O,
clockless aggregator created once per request:

| Item | Location | Value |
|---|---|---|
| `DEFAULT_PAD_CONSENSUS_REQUIRED` (`k`) | `crates/policy/src/pad_consensus.rs` | 3 consecutive passing captures |
| `DEFAULT_PAD_CONSENSUS_WINDOW` (`n`) | `crates/policy/src/pad_consensus.rs` | 5 retained classifications |
| `MAX_PAD_CONSENSUS_WINDOW` | `crates/policy/src/pad_consensus.rs` | 32 (memory bound) |
| `FRAME_POLL_INTERVAL_MS` | `crates/daemon/src/pipeline.rs` | 10 ms between capture checks |

`PadConsensusConfig::new(window, required)` rejects `required == 0`, `required > window` and
`window > MAX_PAD_CONSENSUS_WINDOW` with `PolicyError::InvalidConsensus`.

### Frame classification (`FrameEvaluation` → `FrameClass`)

| Condition (evaluated in order) | `FrameClass` | Effect on the run |
|---|---|---|
| `face_count == 0` | `NoFace` | resets the consecutive run |
| `face_count > 1` | `MultipleFaces` | resets the consecutive run |
| `!pad_live \|\| !pad_score.is_finite() \|\| pad_score < pad_threshold` | `Spoof` | **sticky veto** for the request |
| `!match_score.is_finite() \|\| match_score < match_threshold` | `NoMatch` | resets the consecutive run |
| otherwise | `Passing` | extends the consecutive run |

### Aggregate decision (`ConsensusDecision::verdict()`)

| Condition | `Verdict` | `ReasonClass` |
|---|---|---|
| Any `Spoof` capture recorded in the request | `Deny` | `PadFailed` |
| Trailing run of `Passing` captures `>= k` (and no spoof) | `Allow` | `FaceMatch` |
| Last capture `NoFace` / `MultipleFaces` / `NoMatch` | `Deny` | `NoFace` / `MultipleFaces` / `ScoreBelowThreshold` |
| No capture recorded, or run shorter than `k` when the budget expires | `Unavailable` | `Timeout` |

There is deliberately no reset method: a spoof veto cannot be cleared within a request. The
aggregator only ever stores the last `n` classifications and saturating counters.

```rust
use soos_policy::{ConsensusDecision, FrameEvaluation, PadAggregator, ThresholdConfig};

let mut aggregator = PadAggregator::with_defaults(ThresholdConfig::default());
for _ in 0..3 {
    aggregator.record(&FrameEvaluation::live(0.97, 0.90));
}
assert_eq!(aggregator.decision(), ConsensusDecision::Allow);
aggregator.record(&FrameEvaluation::spoof(0.05));
assert_eq!(aggregator.decision(), ConsensusDecision::SpoofVetoed);
```

### Daemon integration

`crates/daemon/src/dispatcher.rs` (step 8e) records one `FrameEvaluation` per **distinct, fresh**
camera capture (new sequence number, age `<= MAX_FRAME_AGE_NS`), stops as soon as the decision is
`Allow` or `SpoofVetoed`, and otherwise polls every `FRAME_POLL_INTERVAL_MS` until the decision
budget expires (the poll never sleeps past the budget). The budget is a single
`soos_daemon::inference::RequestDeadline` computed once per request: the smaller of the client
deadline and the request start plus `connection_timeout`, each minus `RESPONSE_WRITE_MARGIN_MS`
(50 ms) reserved for writing the response and the PAM read; `DECISION_BUDGET_MS` applies only when
the client sends no deadline. Each capture is evaluated on the Tokio blocking pool behind the
`InferenceGate` semaphore (`MAX_CONCURRENT_INFERENCES` = 1); an inference starts only if the
measured latency estimate (bounded EMA, initially `DEFAULT_INFERENCE_ESTIMATE_MS` = 80 ms) fits the
remaining budget and the slot is obtained before the last feasible start. Otherwise the loop
finalizes with the current consensus (`Unavailable`/`Timeout` when no capture was evaluated); a
panicking inference job fails closed with `Unavailable`/`InternalError` (GitHub #158, #159).
Exactly one rate-limit attempt is recorded per request, atomically and before the loop
(`AuthorizationEngine::record_attempt` under the policy write lock, before the camera wake and any
vision work; GitHub #200 / DMN-10): a rejected reservation answers `ProtocolError`/`RateLimited`
at once, concurrent requests cannot overshoot `max_attempts`, and nothing is recorded after the
loop. Since GitHub #298 the enrolled template is read and bound to the loaded embedding model
(`classify_template`) just before that reservation: a `Foreign` template (other model id or
vector length) is answered `Unavailable`/`ModelUnavailable` without consuming an attempt and
without waking the camera, because it can never reach inference. A missing template or a store
error still consumes the attempt (answered after the reservation, before the camera wake).

At daemon start (before the socket is bound) `soos_daemon::pipeline::warmed_inference_gate`
runs every vision stage `WARMUP_PASSES` (2) times on blank synthetic inputs and seeds the
estimate with the last pass (`InferenceEstimator::seed`), so the first `Auth` request is
admitted against a measured latency instead of the 80 ms default (GitHub #276). The cold first
pass is discarded; a failed warm-up keeps the default and never blocks start-up.

Latency: with a 30 fps camera the third distinct capture is available about 67 ms after the first,
so consensus adds roughly two capture intervals plus two inference passes to the previous
single-capture latency, well within `DECISION_BUDGET_MS` (900 ms) and the 2500 ms GDM budget.

---

### 5.1 Presence Attention Tracker (`AttentionTracker`, GitHub #686)

`crates/policy/src/attention.rs`. A clockless, constant-memory dwell tracker fed one
`AttentionSample { timestamp_ns, subject, pose }` per evaluated capture of one presence scan.

- `AttentionConfig::new(dwell_ms, max_abs_yaw_deg, min_pitch_deg, max_pitch_deg)` validates
  `300..=3000` ms, `5..=45` degrees, pitch ends within `-60..=60` and `min < max`; an invalid
  value is `PolicyError::InvalidAttention { name, reason }` (no value). Default: 1000 ms, 20
  degrees, `-15..=30`.
- `observe` returns `Refused(AttentionRefusal)` and resets for an unknown timestamp, a timestamp
  not later than the previous one, a gap above `MAX_ATTENTION_SAMPLE_GAP_MS` (1000 ms) inside a
  dwell, no match, another identity than the dwell's, no pose, a non-finite pose, or a pose
  outside the window (bounds inclusive). Otherwise `Dwelling`, then `Attending` once the first
  inside sample is at least `dwell_ms` old.
- `AttentionPose`'s `Debug` prints no angle. Attention is an intent signal, not anti-spoofing.

### 5.2 Attention Window Calibration (`suggest_attention_window`, GitHub #686)

`crates/policy/src/attention_calibration.rs`. Turns head poses recorded while the owner looks at
the screen (`soos-enroll presence calibrate-attention`) into a suggested `AttentionConfig`.

- Input: `MIN_ATTENTION_CALIBRATION_SAMPLES..=MAX_ATTENTION_CALIBRATION_SAMPLES` (5..=120)
  `AttentionPose` samples; fewer is `TooFewSamples { samples }`, more is `TooManySamples`, a
  non-finite yaw or pitch is `NonFinitePose`.
- Centre: the lower median of each axis. Spread: the median absolute deviation (MAD) of each
  axis; above `MAX_ATTENTION_CALIBRATION_SPREAD_DEG` (8) is `TooMuchSpread` (never a looser
  window).
- Margin: `ATTENTION_CALIBRATION_BASE_MARGIN_DEG` (10) plus `ATTENTION_CALIBRATION_SPREAD_FACTOR`
  (2) times the MAD. Window: `max_abs_yaw_deg = ceil(|median yaw| + margin)`, pitch
  `floor(median - margin)..=ceil(median + margin)`, clamped to `5..=45` and `-60..=60` with
  integer steps (no float-to-integer cast), default dwell, built through `AttentionConfig::new`.
  A median outside the clamped window is `NotFacingTheScreen`.
- `AttentionCalibrationError` carries counts at most, never an angle; nothing panics, logs or
  stores a sample.

## 6. Security & Quality Invariants

- `#![forbid(unsafe_code)]` at crate root.
- Zero `unwrap()` or `expect()` in production pathways.
- Bounded memory allocations with strict LRU capacity limits and automatic eviction of expired attempts.
- Clockless determinism: zero syscalls or async runtimes in the policy layer.
- Multi-frame consensus: no single capture can authorize; any spoof capture vetoes the request.
