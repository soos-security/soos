# Walkthrough 354 — Presence attention gate, level 1 (head pose)

- **Date**: 2026-12-12
- **Issue**: GitHub #686 — **Branch**: `feat/presence-gaze-gate`
- **Owner decisions**: none recorded for #686; decided under the standing instruction "safest
  option" (ADR 2026-12-12 "Presence Attention Gate, Level 1 (Head Pose)")
- **Spec**: `AI/architect_spec_presence_attention.md`
- **Matrix criteria**: PATN1–PATN11 (PATN11, the real-use measurement, is pending)

## 1. Context

Presence auto-unlock (GitHub #323) opened a locked session as soon as the owner's face passed
the multi-frame PAD consensus, even when the owner only walked past the desk or looked at a
phone or another screen. The vision pipeline already estimated a head pose from the five
detector keypoints, but only guided enrollment and the GUI used it.

## 2. Change

- `crates/policy/src/attention.rs` (new): `AttentionConfig` (validated dwell and yaw/pitch
  window), `AttentionSample`, `AttentionRefusal`, `AttentionState` and the clockless,
  constant-memory `AttentionTracker`. `AttentionPose` has a redacting `Debug`.
  `PolicyError::InvalidAttention { name, reason }` carries no value.
- `crates/daemon/src/presence/config.rs`: `AttentionMode { Off, Head }`,
  `PresenceAttentionConfig` and `parse_attention_mode`; `crates/daemon/src/config.rs` reads
  `[presence] attention`, `attention_dwell_ms`, `attention_max_yaw_deg`,
  `attention_min_pitch_deg` and `attention_max_pitch_deg` into
  `DaemonConfig::presence_attention` (off by default; `head_and_eyes` refused; bounds checked
  even when off; the keys are known keys).
- `crates/daemon/src/consensus.rs`: the loop moved into `consensus_loop`, which optionally feeds
  every recorded capture to the tracker; `run_face_consensus` is unchanged for PAM and the
  existing callers; `run_face_consensus_gated` breaks on `Allow` only when the tracker is
  `Attending` on the same capture and returns an unconfirmed `Allow` as
  `Pending(Some(Passing))` with the last refusal.
- `crates/daemon/src/lock_state.rs`: `LockStateBoard::begin_scan_with_extra_floor`;
  `begin_scan` is the same call with 0.
- `crates/daemon/src/presence/worker.rs`: `with_attention`; a gated scan's budget, reveal floor
  and post-scan hold grow by the dwell; a held-back scan logs the refusal enum once per lock
  period and refusal kind. `crates/daemon/src/main.rs` passes
  `config.presence_attention.gate()`.
- Docs: `Docs/DAEMON.md` §1.7 (keys) and §6.4 (behaviour, limits), `Docs/POLICY_CRATE.md` §5.1.

## 3. Tests

- `crates/policy/tests/attention_tests.rs`: bounds, dwell, window, identity, pose validity,
  clock and gap resets, and two properties (PATN1–PATN4).
- `crates/daemon/tests/presence_attention_tests.rs`: configuration (PATN5), gated consensus over
  the mock camera with a turned face built by shifting the nose keypoint (PATN6), the presence
  worker turned away, facing, and the ungated control (PATN7), the post-scan hold (PATN8), the
  board's extra floor (PATN9).
- `crates/daemon/tests/presence_logging_tests.rs`: one new test for the logging rule (PATN10),
  next to the other log-capturing tests (thread-local subscriber, `current_thread` runtime).

No existing test was modified; one test was added to an existing file.

## 4. Decisions taken

- Level 1 only (head pose, no new model); `head_and_eyes` is refused at load time.
- Off by default until a calibration exists and the real-use measurement (PATN11) is done.
- Dwell 1000 ms by default; window ±20 degrees of yaw, pitch `-15..=30` degrees.
- Presence only; the PAM path is unchanged.
- The scan's reveal floor grows by the dwell so a presentation-attack veto stays hidden.

## 5. Remaining

Eye gaze with the landmark model of #680, the frame burst shared with #685, a calibration step
in enrollment or `soos-gui`, the real-use measurement, and revisiting the default afterwards.
