// Minimal brain of the padlock companion, PR B1a (GitHub #840, spec
// AI/architect_spec_lock_eyes_mascot.md sections 3.4 and 4.8): mood (energy, annoyance,
// dizziness), a weighted pick with a history penalty, and the five behaviours of B1a (stand,
// hop-walk without legs, sit, look, home) plus the poke and landing reactions. Every ground
// target is chosen in a free floor span outside the keep-out rectangles (constraint 24); when
// none is left, or none is reached within 10 s, the walker goes home.

import { clamp } from "./math.mjs";

/// Behaviours whose body never moves (R5): their pixels change only with the eyes.
export const CALM = ["stand", "sit", "look"];
export const HISTORY_LEN = 4;
const ESCAPE_MS = 10000;
const HOME_AFTER_S = 40;

export function createMood() {
  return { energy: 0.8, annoy: 0.6, dizzy: 0 };
}

export function stepMood(m, dt, held, standing) {
  m.annoy = Math.max(0, m.annoy - dt * 0.025);
  m.dizzy = Math.max(0, m.dizzy - dt * (held ? 0.05 : 0.16));
  if (standing) m.energy = Math.min(1, m.energy + dt * 0.01);
}

/// The weight of `home` after `floorMs` on the floor: 0 before 40 s, then 0.07 + 0.004 x (s - 40).
export function homeWeight(floorMs) {
  const s = floorMs / 1000;
  if (!(s >= HOME_AFTER_S)) return 0;
  return 0.07 + 0.004 * (s - HOME_AFTER_S);
}

function remember(w, name) {
  w.history.unshift(name);
  if (w.history.length > HISTORY_LEN) w.history.length = HISTORY_LEN;
}

/// The free ranges of the walker's centre x on the floor: the surface minus every keep-out
/// rectangle grown by one dot pitch that the standing walker's box would meet. `ext`: the
/// walker's box relative to its centre ({x0, x1, y0, y1}, y relative to the floor rest).
export function freeSpans(stage, ext, restY, out) {
  const spans = out;
  spans.length = 0;
  const lo = 1 - ext.x0;
  const hi = stage.surfaceW - 1 - ext.x1;
  if (!(hi > lo)) return spans;
  spans.push(lo, hi);
  const pitch = stage.pitch;
  const top = restY + ext.y0;
  const bottom = restY + ext.y1;
  const ko = stage.keepOut;
  for (let k = 0; k < ko.length && k < 4; k++) {
    // bound: at most 4 rectangles
    const r = ko[k];
    if (r.y - pitch >= bottom + 1 || r.y + r.h + pitch <= top - 1) continue;
    const bx0 = r.x - pitch - ext.x1 - 1;
    const bx1 = r.x + r.w + pitch - ext.x0 + 1;
    for (let i = spans.length - 2; i >= 0; i -= 2) {
      // bound: at most 10 entries (5 spans)
      const a = spans[i];
      const b = spans[i + 1];
      if (bx1 <= a || bx0 >= b) continue;
      if (bx0 > a && bx1 < b) spans.splice(i, 2, a, bx0, bx1, b);
      else if (bx0 > a) spans.splice(i, 2, a, bx0);
      else if (bx1 < b) spans.splice(i, 2, bx1, b);
      else spans.splice(i, 2);
    }
  }
  return spans;
}

/// Index of the span holding x (pairs), or -1.
export function spanOf(spans, x) {
  for (let i = 0; i + 1 < spans.length; i += 2) if (x >= spans[i] && x <= spans[i + 1]) return i; // bound: 5 spans
  return -1;
}

/// The point of the nearest free span to x (an inset of 2 px inside it), or NaN.
export function nearestFree(spans, x) {
  let best = NaN;
  let bestD = Infinity;
  for (let i = 0; i + 1 < spans.length; i += 2) {
    // bound: 5 spans
    const a = spans[i];
    const b = spans[i + 1];
    if (b - a < 4) continue;
    const p = clamp(x, a + 2, b - 2);
    const d = Math.abs(p - x);
    if (d < bestD) {
      bestD = d;
      best = p;
    }
  }
  return best;
}

/// Starts behaviour `type` at `now` (stage ms) with the stage's rng.
export function begin(stage, w, type, now, opts) {
  const o = opts !== null && typeof opts === "object" ? opts : {};
  const rng = stage.rng;
  const b = { type, t0: now, dur: 0, target: NaN, fast: false, stomps: 0, doze: false, nextLook: now, gx: 0, gy: 0 };
  if (type !== "stand") remember(w, type);
  if (type === "stand") b.dur = rng.range(2500, 7000);
  else if (type === "sit") {
    b.dur = rng.range(6000, 14000);
    b.doze = stage.mood.energy < 0.4 || rng.next() < 0.25;
  } else if (type === "look") b.dur = rng.range(2500, 4500);
  else if (type === "walk") {
    b.target = typeof o.target === "number" ? o.target : NaN;
    b.fast = o.fast === true;
    b.dur = 15000;
  } else if (type === "poked") b.dur = 600;
  else if (type === "grumpy") {
    b.stomps = typeof o.stomps === "number" ? o.stomps : 3;
    b.dur = 450 * b.stomps;
  }
  w.beh = b;
}

/// A walk target in the walker's free span at least 12 % of the width away, or NaN.
function walkTarget(stage, w, spans) {
  const i = spanOf(spans, w.x);
  if (i < 0) return NaN;
  const a = spans[i] + 2;
  const b = spans[i + 1] - 2;
  const minD = stage.surfaceW * 0.12;
  for (let k = 0; k < 8; k++) {
    // bound: 8 tries
    const tx = stage.rng.range(a, b);
    if (Math.abs(tx - w.x) >= minD) return tx;
  }
  if (b - w.x >= minD) return b;
  if (w.x - a >= minD) return a;
  return NaN;
}

/// Picks the next behaviour (weighted, the last two penalised).
export function nextBehaviour(stage, w, now, spans) {
  const tx = walkTarget(stage, w, spans);
  const hw = homeWeight(w.floorMs);
  const options = [
    ["stand", 1.0],
    ["walk", Number.isFinite(tx) ? 0.9 * (0.6 + 0.4 * stage.mood.energy) : 0],
    ["sit", 0.6],
    ["look", 0.55],
    ["home", hw],
  ];
  const pick = stage.rng.pick(options, w.history.slice(0, 2));
  if (pick === "walk") begin(stage, w, "walk", now, { target: tx });
  else if (pick === "home") begin(stage, w, "home", now);
  else begin(stage, w, typeof pick === "string" ? pick : "stand", now);
}

/// One brain step on the floor. Returns the hop height (px) of the body this frame.
export function brainStep(stage, w, now, dt, spans, freeHere) {
  const b = w.beh;
  // Keep-out: a walker standing in a rectangle walks off it to the nearest free span, once a
  // poke or the landing grumble is over (well inside the 3 s grace).
  if (!freeHere && b.type !== "home" && b.type !== "poked" && b.type !== "grumpy" && !(b.type === "walk" && b.fast)) {
    const tx = nearestFree(spans, w.x);
    if (Number.isFinite(tx)) begin(stage, w, "walk", now, { target: tx, fast: true });
    else begin(stage, w, "home", now);
  }
  const c = w.beh;
  const t = now - c.t0;
  let hop = 0;
  if (c.type === "walk") {
    if (!Number.isFinite(c.target) || t > ESCAPE_MS) {
      if (c.fast) begin(stage, w, "home", now);
      else nextBehaviour(stage, w, now, spans);
      return 0;
    }
    const speed = stage.surfaceW * (c.fast ? 0.3 : 0.11);
    const d = c.target - w.x;
    w.facing = d >= 0 ? 1 : -1;
    const stepX = Math.min(Math.abs(d), speed * dt);
    w.x += w.facing * stepX;
    w.walkPhase += dt * (c.fast ? 9 : 6);
    if (w.walkPhase > 1000) w.walkPhase -= 1000;
    hop = Math.abs(Math.sin(w.walkPhase)) * w.hopH;
    if (Math.abs(c.target - w.x) < 0.5) {
      w.x = c.target;
      if (c.fast) begin(stage, w, "stand", now);
      else nextBehaviour(stage, w, now, spans);
      return 0;
    }
    return hop;
  }
  if (c.type === "grumpy") {
    const k = t / 450;
    if (k >= c.stomps) {
      begin(stage, w, "stand", now);
      return 0;
    }
    hop = Math.sin(Math.PI * (k - Math.floor(k))) * w.hopH * 0.8;
    return Math.max(0, hop);
  }
  if (c.type === "home") {
    w.goHome = true;
    return 0;
  }
  if (c.type === "look" && now >= c.nextLook) {
    c.gx = [-1, -0.5, 0.5, 1][Math.floor(stage.rng.next() * 4) % 4];
    c.gy = [-0.5, 0, 0.5][Math.floor(stage.rng.next() * 3) % 3];
    c.nextLook = now + stage.rng.range(1200, 2000);
  }
  if (t >= c.dur) nextBehaviour(stage, w, now, spans);
  return 0;
}
