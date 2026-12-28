// Moods: the inputs of a tick, the priority alarm > scan = intent > bad > miss > ok > sleep >
// idle, the reactions of spec section 4.3, the poke escalation (section 5.6: 1-2 jelly, 3 dizzy,
// 4 squeeze, 5 squeeze again with `fallRequested`), cross-eyed typing and the clock eggs (night
// owl, pi orbit, valentine). Port of the reference `EyeSim.update` without DOM or wall clock.
// Every loop here is bounded by a constant cap (pokes 5, keys 7, rejections 3, z 6).

import {
  T,
  MAX_BAD_STREAK,
  MAX_KEYS,
  MAX_POKES,
  MAX_RIPPLES,
  MAX_Z,
} from "./constants.mjs";
import { feedState, validEyes } from "./feed.mjs";
import { clamp, ease } from "./math.mjs";
import { kick } from "./eyes.mjs";

const FAST_EXPR = ["jelly", "dizzy", "squeeze", "cross"];

/// A count input (pokes, keystrokes, rejections): a finite number > 0, floored, capped.
function count(value, cap) {
  if (typeof value !== "number" || !Number.isFinite(value) || value < 1) return 0;
  return Math.min(cap, Math.floor(value));
}

/// Marks an input: the eyes wake (with a blink when they slept).
function wake(sim) {
  sim.lastInteract = sim.simT;
  if (sim.mood === "sleep") {
    sim.blinkStart = sim.simT;
    sim.queuedBlink = sim.simT + (sim.reduced ? T.blinkReduced + 100 : 300);
    kick(sim, 0, -0.06);
  }
}

function startExpr(sim, name, dur) {
  sim.expr = name;
  sim.exprStart = sim.simT;
  sim.exprUntil = sim.simT + dur;
}

function poke(sim) {
  const now = sim.simT;
  wake(sim);
  const kept = [];
  for (let i = 0; i < sim.pokes.length && i < MAX_POKES; i++) {
    if (now - sim.pokes[i] < T.pokeWindow) kept.push(sim.pokes[i]);
  }
  kept.push(now);
  sim.pokes = kept.length > MAX_POKES ? kept.slice(kept.length - MAX_POKES) : kept;
  const n = sim.pokes.length;
  if (n >= MAX_POKES) {
    // The fifth poke squeezes again. `fallRequested` is only a mark of it: nothing reads it since
    // the bar is fixed (GitHub #1045).
    sim.pokes = [];
    startExpr(sim, "squeeze", 1700);
    if (!sim.reduced) sim.fallRequested = true;
  } else if (n === 4) {
    startExpr(sim, "squeeze", 1500);
    kick(sim, 0, 0.05);
  } else if (n === 3) {
    startExpr(sim, "dizzy", 2300);
  } else {
    sim.blinkStart = now;
    if (sim.reduced) {
      if (sim.expr === "jelly") sim.expr = null;
    } else {
      startExpr(sim, "jelly", 1000);
    }
    if (sim.pointer !== null && sim.mood === "idle") {
      sim.tgx = sim.pointerGx;
      sim.tgy = sim.pointerGy;
    }
    kick(sim, 0, 0.08);
  }
}

/// The face-in-view bit of a feed object (GitHub #840): true, false, or null without a signal.
function feedFace(f) {
  return f !== null && typeof f === "object" && typeof f.face === "boolean" ? f.face : null;
}

/// Whether the current scan look is alive at `now`: T.scanLook from its start, or held by a face
/// (sim.scanHold, GitHub #840). Never outside scanning.
function scanLookAlive(sim, now) {
  if (sim.feed.state !== "scanning") return false;
  return now - sim.scanStart < T.scanLook || now < sim.scanHold;
}

/// Keeps a live scan look alive while the face stays (at most T.faceLookMax from its start).
function holdScanLook(sim) {
  const now = sim.simT;
  if (sim.face === true && sim.feed.state === "scanning") sim.faceSeenAt = now;
  // GitHub #1049: the bit stays true until its scan ends, in both states of a running scan, so its
  // last value before the end is the one of that scan.
  const running = sim.feed.state === "scanning" || sim.feed.state === "awaiting_intent";
  sim.faceInScan = running && sim.face === true;
  if (sim.face !== true || !scanLookAlive(sim, now)) return;
  sim.scanHold = Math.max(sim.scanHold, Math.min(now + T.faceGap, sim.scanStart + T.faceLookMax));
}

function applyFeed(sim, f) {
  if (f === null || typeof f !== "object") return;
  const next = {
    state: feedState(f.state),
    remoteView: f.remoteView === true,
    alarm: f.alarm === true,
    eyes: validEyes(f.eyes) ? f.eyes : 0,
  };
  const face = feedFace(f);
  const cur = sim.feed;
  const prevFace = sim.face;
  sim.face = face;
  // GitHub #840: with the signal, a face appearing while the state stays scanning starts a look
  // (through the #850 cooldown) unless one is alive.
  const faceEdge = face === true && prevFace !== true && next.state === "scanning" && cur.state === "scanning";
  if (
    next.state === cur.state &&
    next.remoteView === cur.remoteView &&
    next.alarm === cur.alarm &&
    next.eyes === cur.eyes
  ) {
    if (faceEdge && !scanLookAlive(sim, sim.simT)) {
      startScan(sim);
      wake(sim);
    }
    return;
  }
  if (next.state !== cur.state) {
    if (next.state === "not_recognized") {
      // The host says so for every scan without an unlock, an empty chair or a camera that is off
      // included: with the signal, only a face that was seen has been refused (GitHub #1049).
      if (face === null || face === true || sim.faceInScan) {
        sim.missStart = sim.simT;
        sim.missUntil = sim.simT + T.miss;
      }
    }
    if (next.state === "awaiting_intent") sim.intentStart = sim.simT;
    // Without the signal (face null) every transition into scanning asks for a look (#850);
    // with it, only a transition with a face in view does.
    if (next.state === "scanning") {
      if (face === null || face === true) startScan(sim);
      else if (!(sim.simT < sim.scanHold)) {
        // A scan without a face in view: no look (a look a face still holds across back-to-back
        // scans, within T.faceGap, goes on).
        sim.scanStart = -Infinity;
        sim.scanHold = -Infinity;
      }
    } else if (cur.state === "scanning") sim.scanLeft = sim.simT;
  } else if (faceEdge && !scanLookAlive(sim, sim.simT)) {
    startScan(sim);
  }
  if (next.remoteView && !cur.remoteView) sim.nextGlance = sim.simT + sim.rng.range(4000, 8000);
  sim.feed = next;
  wake(sim);
}

function applyWall(sim, w) {
  if (w === null || typeof w !== "object") return;
  const ok = (v, lo, hi) => typeof v === "number" && Number.isInteger(v) && v >= lo && v <= hi;
  if (!ok(w.month, 1, 12) || !ok(w.day, 1, 31) || !ok(w.hour, 0, 23) || !ok(w.minute, 0, 59)) return;
  sim.night = w.hour < 5;
  sim.pi = w.hour === 3 && w.minute === 14;
  sim.valentine = w.month === 2 && w.day === 14;
}

function applyPointer(sim, p) {
  if (p === null || typeof p !== "object") return;
  if (typeof p.x !== "number" || typeof p.y !== "number" || !Number.isFinite(p.x) || !Number.isFinite(p.y)) return;
  const x = clamp(p.x, 0, sim.surfaceW);
  const y = clamp(p.y, 0, sim.surfaceH);
  if (sim.pointer !== null && sim.pointer.x === x && sim.pointer.y === y) return;
  sim.pointer = { x, y };
  sim.pointerGx = clamp((x - sim.surfaceW / 2) / (sim.surfaceW * 0.3), -1, 1);
  sim.pointerGy = clamp((y - sim.H / 2) / (sim.surfaceH * 0.5), -1, 1);
  sim.followUntil = sim.simT + T.follow;
  wake(sim);
}

/// Applies the inputs of one tick (spec section 4.2); malformed values are ignored.
export function applyInputs(sim, input) {
  const now = sim.simT;
  applyFeed(sim, input.feed);
  holdScanLook(sim);
  applyWall(sim, input.wall);
  applyPointer(sim, input.pointer);
  const pokes = count(input.pokes, MAX_POKES);
  for (let i = 0; i < pokes; i++) poke(sim);
  const keys = count(input.keystrokes, MAX_KEYS);
  if (keys > 0) {
    wake(sim);
    const kept = [];
    for (let i = 0; i < sim.keyTimes.length && i < MAX_KEYS; i++) {
      if (now - sim.keyTimes[i] < T.crossWindow) kept.push(sim.keyTimes[i]);
    }
    for (let i = 0; i < keys; i++) kept.push(now);
    sim.keyTimes = kept.length > MAX_KEYS ? kept.slice(kept.length - MAX_KEYS) : kept;
    if (sim.keyTimes.length >= MAX_KEYS) {
      sim.keyTimes = [];
      if (sim.expr !== "cross") startExpr(sim, "cross", T.cross);
    }
  }
  const rejected = count(input.passwordRejected, MAX_BAD_STREAK);
  for (let i = 0; i < rejected; i++) {
    if (now - sim.lastRejectAt > T.badStreakReset) sim.badStreak = 0;
    sim.badStreak = Math.min(MAX_BAD_STREAK, sim.badStreak + 1);
    sim.lastRejectAt = now;
    sim.badRoll = sim.badStreak >= MAX_BAD_STREAK;
    sim.badStart = now;
    sim.badUntil = now + (sim.badRoll ? T.roll : T.bad);
    wake(sim);
  }
  if (input.unlocking === true) {
    sim.badStreak = 0;
    sim.badRoll = false;
    sim.okStart = now;
    sim.okUntil = now + T.ok;
    if (!sim.reduced) pushRipple(sim, { born: now, dur: T.burst, burst: true });
    wake(sim);
  }
}

export function pushRipple(sim, ripple) {
  const list = sim.fx.ripples;
  list.push(ripple);
  if (list.length > MAX_RIPPLES) sim.fx.ripples = list.slice(list.length - MAX_RIPPLES);
}

/// A transition into scanning: a scan look only once its cooldown is over (T.scanCooldown,
/// doubling while the host keeps cycling, reset after T.scanCooldownReset out of scanning).
/// Whether a transition into scanning at band time `now` gets a scan look.
function scanLookDue(sim, now) {
  if (now - quietSince(sim) >= T.scanCooldownReset) return true;
  return !(now < sim.scanQuietUntil);
}

/// The instant the quiet period of the cooldown runs from: the last exit from scanning without
/// the face-in-view signal (#850), the last face seen while scanning with it (GitHub #840: the
/// host may report scanning for the whole lock, so only a minute without a face starts over).
function quietSince(sim) {
  return sim.face === null ? sim.scanLeft : sim.faceSeenAt;
}

function startScan(sim) {
  const now = sim.simT;
  if (now - quietSince(sim) >= T.scanCooldownReset) {
    sim.scanCooldown = T.scanCooldown;
    sim.scanQuietUntil = -Infinity;
  }
  if (!(sim.scanCooldown > 0)) sim.scanCooldown = T.scanCooldown;
  sim.scanHold = -Infinity;
  if (!scanLookDue(sim, now)) {
    sim.scanStart = -Infinity;
    return;
  }
  sim.scanStart = now;
  sim.scanQuietUntil = now + sim.scanCooldown;
  sim.scanCooldown = Math.min(sim.scanCooldown * 2, T.scanCooldownMax);
}

/// The mood of the current state by priority.
export function moodOf(sim) {
  const now = sim.simT;
  if (sim.feed.alarm) return "alarm";
  // The scan look only for T.scanLook after the transition into scanning, or while a face holds
  // it (GitHub #840); then as if idle.
  if (scanLookAlive(sim, now)) return "scan";
  if (sim.feed.state === "awaiting_intent") return "intent";
  if (now < sim.badUntil) return "bad";
  if (now < sim.missUntil) return "miss";
  if (now < sim.okUntil) return "ok";
  if (now - sim.lastInteract > (sim.night ? T.sleepNight : T.sleepDay)) return "sleep";
  return "idle";
}

function enterMood(sim, m) {
  const now = sim.simT;
  sim.mood = m;
  sim.moodStart = now;
  if (m !== "idle") sim.expr = null;
  if (m === "alarm") sim.nextSaccade = now;
  if (m === "ok") kick(sim, 0, -0.12);
  if (m === "scan") sim.fx.nextRipple = now + 150;
  if (m === "sleep") {
    sim.zz = [];
    sim.nextZ = now;
  } else {
    sim.zz = [];
  }
}

/// Resolves the mood and sets the gaze targets and the look of this tick (returned).
export function updateMood(sim) {
  const now = sim.simT;
  const rm = sim.reduced;
  const rng = sim.rng;
  if (sim.badStreak > 0 && now - sim.lastRejectAt > T.badStreakReset) sim.badStreak = 0;
  const m = moodOf(sim);
  if (m !== sim.mood) enterMood(sim, m);
  const look = {
    lid: sim.night ? 0.38 : 0,
    slant: 0,
    happy: 0,
    pupil: 1,
    cross: 0,
    derp: 0,
    widen: 1,
    sink: 0,
    shake: 0,
    hop: 0,
    winkR: 0,
  };

  if (sim.pi && sim.mood === "idle" && now >= sim.nextOrbit) {
    startExpr(sim, "orbit", T.orbit);
    sim.nextOrbit = now + T.orbitEvery;
  }

  switch (sim.mood) {
    case "idle":
      if (now >= sim.nextSaccade && !sim.expr) {
        const r = rng.next();
        if (r < 0.14) {
          sim.tgx = 0;
          sim.tgy = 0.65;
        } else if (r < 0.17) {
          startExpr(sim, "derp", 1300);
        } else {
          sim.tgx = rng.range(-1, 1);
          sim.tgy = rng.range(-0.6, 0.6);
        }
        sim.nextSaccade = now + (sim.night ? 2600 : 900) + rng.next() * (sim.night ? 4000 : 2800);
      }
      if (sim.night && now >= sim.nextYawn && !sim.expr) {
        if (sim.nextYawn) startExpr(sim, "yawn", 1400);
        sim.nextYawn = now + rng.range(6000, 10000);
      }
      break;
    case "scan":
      sim.tgx = rm ? 0 : Math.sin(now / 700) * 0.1;
      sim.tgy = 0;
      look.pupil = rm ? 1.3 : 1.3 + 0.1 * Math.sin(now / 240);
      break;
    case "intent":
      sim.tgx = 0;
      sim.tgy = 0;
      break;
    case "ok": {
      const t = now - sim.okStart;
      look.happy = ease(t / 260);
      look.hop = rm ? 0 : Math.sin(Math.PI * clamp(t / 420, 0, 1));
      if (t > 900 && t < 1400) look.winkR = Math.sin(((t - 900) / 500) * Math.PI);
      sim.tgx = 0;
      sim.tgy = -0.1;
      break;
    }
    case "bad": {
      const t = now - sim.badStart;
      if (sim.badRoll) {
        const p = ease((t - 150) / 1300);
        const a = Math.PI * (1 - p);
        sim.tgx = Math.cos(a) * 0.95;
        sim.tgy = -Math.sin(a) * 0.95;
        look.lid = Math.max(look.lid, 0.34);
      } else {
        look.slant = 1;
        if (t < 380) {
          sim.tgx = 0;
          sim.tgy = 0.75;
        } else if (t < 1300) {
          sim.tgy = 0.35;
          const w = Math.sin(((t - 380) / 920) * Math.PI * 6) * (1 - (t - 380) / 1100);
          sim.tgx = rm ? 0 : w * 0.8;
          look.shake = rm ? 0 : w;
        } else {
          sim.tgx = 0;
          sim.tgy = 0.2;
        }
      }
      break;
    }
    case "miss": {
      const t = now - sim.missStart;
      look.slant = 0.6;
      sim.tgx = 0;
      sim.tgy = t < 1200 ? 0.7 : 0.2;
      break;
    }
    case "alarm":
      look.pupil = 0.6;
      look.widen = 1.12;
      if (now >= sim.nextSaccade) {
        sim.tgx = rm ? 0 : rng.range(-1, 1);
        sim.tgy = rm ? 0 : rng.range(-0.7, 0.7);
        sim.jitX = rm ? 0 : rng.range(-1, 1);
        sim.jitY = rm ? 0 : rng.range(-1, 1);
        sim.nextSaccade = now + rng.range(220, 600);
      }
      break;
    case "sleep":
      look.lid = 1;
      look.sink = 1;
      sim.tgy = 0.3;
      sim.tgx *= 0.98;
      if (now >= sim.nextZ) {
        sim.zz.push(now);
        if (sim.zz.length > MAX_Z) sim.zz = sim.zz.slice(sim.zz.length - MAX_Z);
        sim.nextZ = now + T.zEvery;
      }
      break;
    default:
      break;
  }

  if (sim.expr && now > sim.exprUntil) sim.expr = null;
  if (sim.expr) {
    const et = now - sim.exprStart;
    const d = sim.exprUntil - sim.exprStart;
    switch (sim.expr) {
      case "cross":
        look.cross = 1;
        look.lid = Math.max(look.lid, 0.15);
        break;
      case "derp":
        look.derp = Math.min(ease(et / 200), ease((d - et) / 200));
        break;
      case "yawn":
        look.lid = Math.max(look.lid, 0.88 * Math.sin(Math.PI * clamp(et / d, 0, 1)));
        break;
      case "orbit": {
        const a = (et / d) * Math.PI * 2 - Math.PI / 2;
        sim.tgx = Math.cos(a) * 0.95;
        sim.tgy = Math.sin(a) * 0.9;
        break;
      }
      case "squeeze":
        look.shake = rm ? 0 : Math.sin(et / 28) * 0.12;
        break;
      default:
        break;
    }
  }

  if (
    sim.pointer !== null &&
    now < sim.followUntil &&
    (sim.mood === "idle" || sim.mood === "scan") &&
    (!sim.expr || sim.expr === "cross")
  ) {
    sim.tgx = sim.pointerGx;
    sim.tgy = sim.pointerGy;
  }

  // Remote view: a 600 ms upward glance every 4-8 s towards the camera, over idle or sleep.
  sim.remoteGlance = false;
  if (sim.feed.remoteView && (sim.mood === "idle" || sim.mood === "sleep")) {
    if (now >= sim.glanceUntil && now >= sim.nextGlance) {
      sim.glanceUntil = now + T.glance;
      sim.nextGlance = sim.glanceUntil + rng.range(4000, 8000);
    }
    if (now < sim.glanceUntil) {
      sim.remoteGlance = true;
      sim.tgx = 0;
      sim.tgy = -0.8;
    }
  } else if (!sim.feed.remoteView) {
    sim.glanceUntil = -1;
  }

  // The dotted z of sleep rise and fade over 2.4 s.
  if (sim.zz.length > 0) {
    const kept = [];
    for (let i = 0; i < sim.zz.length && i < MAX_Z; i++) if (now - sim.zz[i] < T.zLife) kept.push(sim.zz[i]);
    sim.zz = kept;
  }
  return look;
}

/// Whether the current expression is a reaction paced at 30 fps.
export function fastExpr(sim) {
  return sim.expr !== null && FAST_EXPR.indexOf(sim.expr) >= 0;
}
