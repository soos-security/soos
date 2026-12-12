# Architect Spec — Presence Attention Gate (GitHub #686, level 1 "head")

## 1. Scope

Presence auto-unlock (GitHub #323) opens a locked session as soon as the owner's face passes
the multi-frame PAD consensus, even when the owner only walks past or looks at another screen.
This slice adds an opt-in **attention gate** to the presence path only: the owner's head must
face the screen, continuously, for a dwell time inside the same consensus run.

Delivered now (level 1, no new model):

- a pure, clockless `AttentionTracker` in `soos-policy` (zero I/O, no new dependency);
- `[presence] attention = "off" | "head"` plus bounded dwell and yaw/pitch window keys in
  `daemon.toml`;
- the shared consensus loop feeds the tracker with every evaluated capture of a presence run
  and allows only when the PAD consensus and the tracker agree on the same capture;
- the lock-screen reveal floor of a presence scan grows by the dwell, so a presentation-attack
  veto stays unobservable through the scan timing (GitHub #380).

Deferred (recorded in the ADR): level 2 "head_and_eyes" (iris model shared with #680), the
per-user calibration in enrollment or `soos-gui`, a default other than `off`, the PAM lock-screen
path, and the real-use measurement of false unlocks and added unlock time.

## 2. Types (`crates/policy/src/attention.rs`)

```rust
pub const MIN_ATTENTION_DWELL_MS: u64 = 300;
pub const MAX_ATTENTION_DWELL_MS: u64 = 3000;
pub const DEFAULT_ATTENTION_DWELL_MS: u64 = 1000;
pub const MIN_ATTENTION_YAW_DEG: u8 = 5;
pub const MAX_ATTENTION_YAW_DEG: u8 = 45;
pub const DEFAULT_ATTENTION_MAX_YAW_DEG: u8 = 20;
pub const ATTENTION_PITCH_LIMIT_DEG: i8 = 60;
pub const DEFAULT_ATTENTION_MIN_PITCH_DEG: i8 = -15;
pub const DEFAULT_ATTENTION_MAX_PITCH_DEG: i8 = 30;
pub const MAX_ATTENTION_SAMPLE_GAP_MS: u64 = 1000;

pub struct AttentionConfig { /* dwell_ms, max_abs_yaw_deg, min_pitch_deg, max_pitch_deg */ }
impl AttentionConfig { pub fn new(dwell_ms: u64, max_abs_yaw_deg: u8, min_pitch_deg: i8, max_pitch_deg: i8) -> Result<Self, PolicyError>; /* getters, Default */ }
pub struct AttentionPose { pub yaw_deg: f32, pub pitch_deg: f32 }
pub struct AttentionSample { pub timestamp_ns: u64, pub subject: Option<u32>, pub pose: Option<AttentionPose> }
pub enum AttentionRefusal { UnknownTimestamp, ClockRegression, SampleGap, NotMatched, IdentityChanged, NoPose, NonFinitePose, OutsideWindow }
pub enum AttentionState { Refused(AttentionRefusal), Dwelling, Attending }
pub struct AttentionTracker { /* config, dwell_start_ns, subject, last_ns, attending */ }
impl AttentionTracker { pub fn new(config) -> Self; pub fn observe(&mut self, sample) -> AttentionState; pub fn is_attending(&self) -> bool; pub fn config(&self) -> &AttentionConfig }
```

`PolicyError::InvalidAttention { name: &'static str, reason: &'static str }` (no value).

### Tracker rules (checked in this order for each sample)

1. `timestamp_ns == 0` → `Refused(UnknownTimestamp)`, reset.
2. `timestamp_ns <= last` → `Refused(ClockRegression)`, reset.
3. A dwell in progress and `timestamp_ns - last > MAX_ATTENTION_SAMPLE_GAP_MS` →
   `Refused(SampleGap)`, reset.
4. `subject == None` → `Refused(NotMatched)`, reset.
5. A dwell in progress for another subject → `Refused(IdentityChanged)`, reset.
6. `pose == None` → `Refused(NoPose)`; non-finite yaw or pitch → `Refused(NonFinitePose)`;
   `|yaw| > max_abs_yaw` or `pitch` outside `[min_pitch, max_pitch]` → `Refused(OutsideWindow)`;
   each resets.
7. Otherwise the sample is inside: the dwell starts at the first inside sample; the state is
   `Attending` once `timestamp_ns - dwell_start >= dwell_ms`, else `Dwelling`.

`last` is updated by every sample with a known timestamp. A reset clears the dwell start, the
subject and `attending`. Memory is constant; arithmetic is checked or saturating.

## 3. Daemon wiring

- `crates/daemon/src/presence/config.rs`: `AttentionMode { Off, Head }`,
  `PresenceAttentionConfig { mode, gate: AttentionConfig }` with `gate() -> Option<AttentionConfig>`
  (`None` for `Off`). `DaemonConfig::presence_attention` (default `Off`).
- `daemon.toml` `[presence]` keys: `attention` (`"off"` | `"head"`, ASCII case-insensitive;
  `"head_and_eyes"` refused as not supported yet; any other value refused, the message names
  the key, never the value), `attention_dwell_ms` (300..=3000), `attention_max_yaw_deg`
  (5..=45), `attention_min_pitch_deg` and `attention_max_pitch_deg` (-60..=60, min < max).
  The bounds apply whether the gate is on or off. The keys join `KNOWN_DAEMON_KEYS`.
- `consensus::run_face_consensus_gated(ctx, template, deadline, attention: Option<AttentionConfig>)
  -> GatedConsensusRun { run, attention_refusal }`; `run_face_consensus` is the gated call with
  `None` (PAM and every existing caller unchanged). With a gate: every evaluated capture is a
  sample (timestamp = capture stamp, subject = `Some(uid)` only for a `Passing` capture, pose =
  `soos_vision::estimate_head_pose` of the output landmarks); the loop breaks on `Allow` only when
  the tracker is `Attending` at that capture; an `Allow` not attended at the end of the run is
  returned as `Pending(Some(Passing))` (maps to `NoMatch`, lock screen `NotRecognized`).
- `PresenceWorker::with_attention(Option<AttentionConfig>)`: the consensus budget and the scan's
  reveal floor (`LockStateBoard::begin_scan_with_extra_floor`, `post_scan_hold`) grow by
  `dwell_ms`. A refusal is logged once per lock period and refusal kind, as the enum only.
- `main.rs`: `.with_attention(config.presence_attention.gate())`.

## 4. Invariants

- Off = unchanged behaviour (no tracker, same budget, same floor).
- Never an `Allow` without `Attending` on the same capture when the gate is on.
- No pose, gaze, score or frame is logged; only the refusal enum.
- Attention is an intent signal, not anti-spoofing: PAD stays mandatory and unchanged.
- Business crate `soos-policy` keeps `#![forbid(unsafe_code)]` and zero I/O.
