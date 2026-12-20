// Constants of the lock-screen eyes core (GitHub #840, spec AI/architect_spec_lock_eyes.md
// sections 3.1, 4.3, 5.3, 5.5, 5.10). DENSITIES and MAX_FEED_LINE are pinned to soos-lock-eyes
// and soos-lockstatus by the invariant test_ley16_densities_pinned.

export const DENSITIES = Object.freeze([124, 160, 200]);
export const DEFAULT_DENSITY = 124;
export const MAX_FEED_LINE = 160;

// Dot classes of the rasteriser (names fixed by the spec; values are internal).
export const CLASS = Object.freeze({ OFF: 0, ON: 1, HEART: 2, EYE_DARK: 3, HALO_DIM: 4 });

// Colours of the reference render (spec section 5.3).
export const COLOURS = Object.freeze({
  module: "#111113",
  outline: "rgba(255,255,255,0.08)",
  dim: "rgba(255,255,255,0.09)",
  lit: "#ffffff",
  alarm: "#ff5c5c",
  heart: "#ff5b88",
  halo: "rgba(255,255,255,0.16)",
  haloScan: "rgba(255,255,255,0.22)",
  haloAlarm: "rgba(255,80,80,0.2)",
});

// Feed states of soos-lockstatus (Docs/LOCKSCREEN_WIDGET.md section 2).
export const FEED_STATES = Object.freeze(["idle", "scanning", "not_recognized", "awaiting_intent"]);

// Timings (ms) of section 4.3.
export const T = Object.freeze({
  sleepDay: 20000,
  sleepNight: 8000,
  deepSleep: 300000,
  miss: 1600,
  bad: 1900,
  roll: 2200,
  ok: 2600,
  badStreakReset: 60000,
  blink: 190,
  blinkReduced: 420,
  doubleBlink: 280,
  intentPeriod: 2500,
  intentFirst: 300,
  intentSecond: 860,
  intentBlink: 420,
  follow: 2500,
  pokeWindow: 4000,
  crossWindow: 1200,
  cross: 1500,
  glance: 600,
  orbitEvery: 15000,
  orbit: 1700,
  zEvery: 1000,
  zLife: 2400,
  ripple: 1200,
  rippleEvery: 800,
  burst: 900,
  // The scan look lasts this long after each transition into `scanning` (owner ruling of
  // 2026-12-16: the host reports `scanning` for the whole lock; afterwards the mood is computed
  // as if idle until the state leaves scanning and enters it again).
  scanLook: 5500,
  // Cooldown between two scan looks (owner ruling of 2026-12-17: the host restarts its scan in
  // cycles, so each restart is a new transition). The first cooldown runs from the start of a
  // look; each look granted while cycling doubles it up to scanCooldownMax; a feed that stays out
  // of scanning for scanCooldownReset starts over.
  scanCooldown: 12000,
  scanCooldownMax: 300000,
  scanCooldownReset: 60000,
  // With the face-in-view signal of soos-daemon (GitHub #840, owner decisions of 2026-12-20) a
  // look starts only when a face is in view, lasts scanLook or as long as the face stays, at most
  // faceLookMax from its start; a face missing for less than faceGap (between two back-to-back
  // host scans) keeps it.
  faceLookMax: 15000,
  faceGap: 1500,
});

// Bounds of section 5.10.
export const MAX_RIPPLES = 8;
export const MAX_Z = 6;
export const MAX_POKES = 5;
export const MAX_BAD_STREAK = 3;
export const MAX_KEYS = 7;
export const MAX_DT = 0.05;
export const MAX_STEP_MS = 50;
export const SLOW_FRAME_MS = 50;
export const SLOW_FRAMES = 5;

// Frame intervals (ms) of section 5.10.
export const FRAME_FAST = 33;
export const FRAME_IDLE = 50;
export const FRAME_SLEEP = 100;
export const FRAME_DEGRADED = 100;

// Gestures and stage bounds of the lock-screen mascot (spec
// AI/architect_spec_lock_eyes_mascot.md sections 3.3, 3.3a and 3.4; values of mockup v27).
export const PULL_TAP_PX = 6;
export const PULL_GO = 0.35;
export const PULL_FLICK = 2.2;
export const PULL_RUBBER = 0.9;
export const PULL_FLICK_MIN = 0.05;
export const DOUBLE_TAP_MS = 400;
export const DOUBLE_TAP_PX = 12;
export const HOLD_TAP_MS = 220;
export const POINTER_QUEUE_CAP = 32;
export const MAX_KEEP_OUT = 4;
