// Frame pacing and the watchdog (spec sections 3.5, 5.10, C3): 33 ms during reactions, scan,
// intent, alarm, pokes and pointer follow; 50 ms awake idle; 100 ms asleep; no frame timer and no
// wall-clock timer in deep sleep (300 s without input or feed change), while the eyes are off or
// after a fault. Five consecutive frames over 50 ms drop to 10 fps; five more fault the eyes for
// the rest of the lock.

import {
  FRAME_DEGRADED,
  FRAME_FAST,
  FRAME_IDLE,
  FRAME_SLEEP,
  SLOW_FRAME_MS,
  SLOW_FRAMES,
  T,
} from "./constants.mjs";
import { fastExpr } from "./moods.mjs";

const FAST_MOODS = ["scan", "intent", "alarm", "miss", "bad", "ok"];

export function deepSleep(sim) {
  return sim.simT - sim.lastInteract >= T.deepSleep;
}

export function running(sim) {
  return !sim.faulted && sim.feed.eyes > 0 && !deepSleep(sim);
}

export function frameIntervalMs(sim) {
  if (!running(sim)) return 0;
  let interval = FRAME_IDLE;
  if (sim.mood === "sleep") interval = FRAME_SLEEP;
  else if (
    FAST_MOODS.indexOf(sim.mood) >= 0 ||
    fastExpr(sim) ||
    (sim.pointer !== null && sim.simT < sim.followUntil)
  ) {
    interval = FRAME_FAST;
  }
  return sim.degraded ? Math.max(interval, FRAME_DEGRADED) : interval;
}

export function clockActive(sim) {
  return running(sim);
}

/// Feeds the watchdog with the step + paint time of one frame (ms); non-finite counts as slow.
export function reportCost(sim, costMs) {
  if (sim.faulted) return;
  const slow = typeof costMs !== "number" || !Number.isFinite(costMs) || costMs > SLOW_FRAME_MS;
  if (!slow) {
    sim.slowCount = 0;
    return;
  }
  sim.slowCount += 1;
  if (sim.slowCount < SLOW_FRAMES) return;
  sim.slowCount = 0;
  if (sim.degraded) sim.faulted = true;
  else sim.degraded = true;
}
