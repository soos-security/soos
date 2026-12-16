// The padlock companion's body, PR B1a (GitHub #840, spec AI/architect_spec_lock_eyes_mascot.md
// sections 4.1-4.3, 4.6, 4.7 and 9.5; mockup v27 `Walker`): the physical states (wobble, fall,
// impact, stunned, ground, held, fly), drag, shake, throw and the flight home, the parametric
// outline, the limbless dot body with its eyes and shackle, and the visual frame the stage
// painter draws. B1b adds the limbs and the landing reactions.
//
// Paint discipline (section 9.5): the drawn pose is pinned to whole surface pixels and to
// quarter turns, so a cached sprite blitted at another pose equals a full arc repaint (R7); the
// dim dots are drawn only for a settled form (notch or padlock); while the outline morphs the
// body is a plain silhouette with its lit eyes, repainted at most 15 times a second (R6).

import { CLASS, COLOURS } from "./constants.mjs";
import { clamp, ease, lerp, wrapAngle } from "./math.mjs";
import { classifyDot } from "./eyes.mjs";
import { clampShape, insideShape } from "./shape.mjs";
import { PAD, PAD_W, COMPANION_SCALE } from "./padlock.mjs";
import { clearHistory, pushSample, velocity } from "./pointer.mjs";
import { begin, brainStep, freeSpans, spanOf, homeWeight, CALM } from "./brain.mjs";

const QUARTER = Math.PI / 2;
const MAX_DOTS = 8192;
const MAX_SHACKLE_DOTS = 2048;
const AIRBORNE_MS = 6000;
const LOW_HOME = 0.34;
const GRAB_STATES = ["ground", "landFeet", "landSit", "crash", "held"];

// ---------------------------------------------------------------------------------------------
// Geometry.
// ---------------------------------------------------------------------------------------------

/// The outline parameters (px) for notch (pk 0) to padlock (pk 1) at `scale` (mockup bodyDims).
export function bodyDims(stage, pk, scale, out) {
  const o = out;
  const k = clamp(pk, -0.25, 1);
  const PW = stage.U * scale * PAD_W;
  const PH = PW * PAD.ratio;
  const W = stage.bandW * scale;
  const H = stage.bandH * scale;
  const raw = o.raw;
  raw.cx = 0;
  raw.wt = lerp(W, PW, k);
  raw.wb = lerp(W * 0.67, PW, k);
  raw.h = lerp(H, PH, k);
  raw.rt = Math.max(0, lerp(0, PW * PAD.rad, k));
  raw.rb = Math.max(0, lerp(H * 0.42, PW * PAD.rad, k));
  raw.y0 = -raw.h / 2;
  clampShape(raw, o.shape);
  o.PW = PW;
  return o;
}

function newDims() {
  return { raw: {}, shape: {}, PW: 1 };
}

/// The shackle tube of a body (local px, y down, origin at the body centre).
function shackleGeom(stage, shape, PW, sp, shk, out) {
  const th = Math.max(sp * 1.5, PW * PAD.th);
  const Rr = Math.max(sp, (PW * PAD.sw) / 2 - th / 2);
  const legL = PW * PAD.leg;
  const top = shape.y0;
  const baseY = top + sp * 0.5 + (1 - clamp(shk, 0, 1)) * (legL + 2 * Rr + th);
  out.th = th;
  out.Rr = Rr;
  out.baseY = baseY;
  out.archY = baseY - legL;
  out.top = out.archY - Rr - th / 2;
  return out;
}

/// The local box (unrotated, origin at the body centre) of everything drawn: body, shackle and
/// a margin `m`.
function localBox(shape, sh, shk, m, out) {
  const hw = Math.max(shape.wt, shape.wb) / 2;
  out.x0 = -hw - m;
  out.x1 = hw + m;
  out.y0 = (shk > 0 ? Math.min(shape.y0, sh.top) : shape.y0) - m;
  out.y1 = shape.y0 + shape.h + m;
  return out;
}

/// `L` turned by `rq` quarter turns (the painter's setTransform(c, s, -s, c, ox, oy)).
export function turnBox(L, rq, out) {
  if (rq === 1) {
    out.x0 = -L.y1;
    out.x1 = -L.y0;
    out.y0 = L.x0;
    out.y1 = L.x1;
  } else if (rq === 2) {
    out.x0 = -L.x1;
    out.x1 = -L.x0;
    out.y0 = -L.y1;
    out.y1 = -L.y0;
  } else if (rq === 3) {
    out.x0 = L.y0;
    out.x1 = L.y1;
    out.y0 = -L.x1;
    out.y1 = -L.x0;
  } else {
    out.x0 = L.x0;
    out.x1 = L.x1;
    out.y0 = L.y0;
    out.y1 = L.y1;
  }
  return out;
}

/// The drawn quarter turn (0-3) of a rotation.
export function quarterOf(rot) {
  const q = Math.round(wrapAngle(Number.isFinite(rot) ? rot : 0) / QUARTER);
  return ((q % 4) + 4) % 4;
}

function margin(sp) {
  return 1.9 * 0.4 * sp + 1.5;
}

/// Refreshes the walker's geometry caches (dims, shackle, boxes) from its state.
function refreshGeom(stage, w) {
  bodyDims(stage, w.pk, w.scale, w.dims);
  const sp = stage.bandStep * w.scale;
  shackleGeom(stage, w.dims.shape, w.dims.PW, sp, w.shk, w.sh);
  w.rq = quarterOf(w.rot);
  localBox(w.dims.shape, w.sh, w.shk, 0, w.bodyBox);
  localBox(w.dims.shape, w.sh, w.shk, margin(sp), w.drawBox);
  turnBox(w.bodyBox, w.rq, w.bodyTurned);
  turnBox(w.drawBox, w.rq, w.drawTurned);
  stage.pitch = sp;
}

/// The body centre y that rests the turned body on the floor.
function restY(stage, w) {
  return stage.floor - w.bodyTurned.y1;
}

/// Keeps everything drawn inside the surface; returns which walls were met.
function clampInside(stage, w) {
  const B = w.drawTurned;
  let hit = 0;
  const xMin = 1 - B.x0;
  const xMax = stage.surfaceW - 1 - B.x1;
  if (w.x < xMin) {
    w.x = xMin;
    hit |= 1;
  } else if (w.x > xMax) {
    w.x = Math.max(xMin, xMax);
    hit |= 2;
  }
  const yMin = 1 - B.y0;
  const yMax = stage.surfaceH - 1 - B.y1;
  if (w.y < yMin) {
    w.y = yMin;
    hit |= 4;
  } else if (w.y > yMax) {
    w.y = Math.max(yMin, yMax);
    hit |= 8;
  }
  return hit;
}

// ---------------------------------------------------------------------------------------------
// The walker.
// ---------------------------------------------------------------------------------------------

export function createWalker(stage, now) {
  const w = {
    state: "wobble",
    t0: now,
    x: stage.surfaceW / 2,
    y: stage.bandH / 2,
    vx: 0,
    vy: 0,
    rot: 0,
    vrot: 0,
    rotAtLand: 0,
    scale: 1,
    pk: 0,
    pkT: 0,
    shk: 0,
    shkT: 0,
    airMs: 0,
    floorAt: -1,
    floorMs: 0,
    landings: 0,
    beh: null,
    history: [],
    facing: 1,
    walkPhase: 0,
    hopH: stage.U * COMPANION_SCALE * 0.12,
    hop: 0,
    goHome: false,
    from: null,
    grabX: 0,
    grabY: 0,
    grabRot: 0,
    offX: 0,
    offY: 0,
    px: 0,
    py: 0,
    lastDragX: NaN,
    lastDragT: NaN,
    shakeSign: 0,
    nextBlink: now + stage.rng.range(3000, 7000),
    blinkUntil: -1,
    eyeMode: "squeeze",
    gx: 0,
    gy: 0,
    rq: 0,
    dims: newDims(),
    sh: {},
    bodyBox: {},
    drawBox: {},
    bodyTurned: {},
    drawTurned: {},
    vel: { vx: 0, vy: 0 },
  };
  refreshGeom(stage, w);
  return w;
}

export function walkerFloorMs(stage, w) {
  if (w.floorAt < 0) return 0;
  return Math.max(0, stage.simT - w.floorAt);
}

function to(w, state, now) {
  w.state = state;
  w.t0 = now;
}

/// Whether a press at (x, y) belongs to the walker (mockup Walker.hit, limbless).
export function walkerHit(stage, w, x, y) {
  if (w === null || GRAB_STATES.indexOf(w.state) < 0) return false;
  if (!Number.isFinite(x) || !Number.isFinite(y)) return false;
  const s = w.dims.shape;
  const bw = Math.max(s.wt, s.wb);
  return Math.abs(x - w.x) < bw * 0.7 && y > w.y - s.h * 0.5 - bw * 0.75 && y < w.y + s.h * 0.5 + bw * 0.5;
}

/// The hit box of walkerHit as a rectangle (surface px, not clamped).
export function walkerHitRect(w, out) {
  const s = w.dims.shape;
  const bw = Math.max(s.wt, s.wb);
  out.x = w.x - bw * 0.7;
  out.y = w.y - s.h * 0.5 - bw * 0.75;
  out.w = bw * 1.4;
  out.h = s.h + bw * 1.25;
  return out;
}

export function grab(stage, w, x, y, t, now) {
  if (!walkerHit(stage, w, x, y) || w.state === "held") return false;
  w.grabX = w.x;
  w.grabY = w.y;
  w.grabRot = w.rot;
  w.offX = w.x - x;
  w.offY = w.y - y;
  w.px = x;
  w.py = y;
  w.shakeSign = 0;
  w.lastDragX = x;
  w.lastDragT = t;
  clearHistory(stage.history);
  pushSample(stage.history, x, y, t);
  w.floorAt = -1;
  to(w, "held", now);
  return true;
}

export function drag(stage, w, x, y, t) {
  if (w.state !== "held") return;
  w.px = x;
  w.py = y;
  pushSample(stage.history, x, y, t);
  // The body follows the pointer by the events' own clock too, so a drag that arrives in one
  // late step still carries the body along (approach k 22).
  const de = clamp((t - w.lastDragT) / 1000, 0, 0.1);
  if (de > 0) {
    const k = 1 - Math.exp(-22 * de);
    w.x += (x + w.offX - w.x) * k;
    w.y += (y + w.offY - w.y) * k;
  }
  // Shake: sign changes of a horizontal pointer speed above 2.5 band widths per second.
  const dt = (t - w.lastDragT) / 1000;
  if (dt > 0 && Number.isFinite(w.lastDragX)) {
    const vx = (x - w.lastDragX) / dt;
    const sign = Math.abs(vx) > stage.bandW * 2.5 ? (vx > 0 ? 1 : -1) : 0;
    if (sign !== 0 && sign !== w.shakeSign) {
      if (w.shakeSign !== 0) {
        stage.mood.dizzy = Math.min(1, stage.mood.dizzy + 0.2);
        stage.mood.annoy = Math.min(1, stage.mood.annoy + 0.05);
      }
      w.shakeSign = sign;
    }
  }
  w.lastDragX = x;
  w.lastDragT = t;
}

/// Release of a drag: a tap pokes it where it was; above 34 % of the height it flies home;
/// else a throw with the pointer's speed over its last 100 ms (from the events' own times).
export function release(stage, w, x, y, t, tap, now) {
  if (w.state !== "held") return;
  pushSample(stage.history, x, y, t);
  if (tap) {
    w.x = w.grabX;
    w.y = w.grabY;
    w.rot = w.grabRot;
    stage.mood.annoy = Math.min(1, stage.mood.annoy + 0.22);
    to(w, "ground", now);
    w.floorAt = now;
    begin(stage, w, "poked", now);
    return;
  }
  if (w.y < stage.surfaceH * LOW_HOME) {
    startFly(w, now);
    return;
  }
  const v = velocity(stage.history, 100, w.vel);
  const W = stage.bandW;
  w.vx = clamp(v.vx * 0.7, -W * 4, W * 4);
  w.vy = clamp(v.vy * 0.7, -stage.U * 8, stage.U * 8);
  const speed = Math.hypot(w.vx, w.vy);
  const extra = speed > W * 2 ? stage.rng.range(-3, 3) : 0;
  w.vrot = clamp((w.vx / W) * 2.4 + extra, -14, 14);
  if (speed > W * 2) stage.mood.annoy = Math.min(1, stage.mood.annoy + 0.12);
  w.airMs = 0;
  to(w, "fall", now);
}

/// A cancelled drag drops the walker where it is, with zero velocity.
export function drop(w, now) {
  if (w.state !== "held") return;
  w.vx = 0;
  w.vy = 0;
  w.vrot = 0;
  w.airMs = 0;
  to(w, "fall", now);
}

function startFly(w, now) {
  w.from = { x: w.x, y: w.y, air: true, rot: w.rot, shk: w.shk, y1: NaN, x1: NaN };
  w.beh = null;
  w.floorAt = -1;
  to(w, "fly", now);
}

/// The walker asks to go home (brain pick or watchdog-free path): a flight from where it is.
export function flyHome(w, now) {
  if (w.state === "fly") return;
  startFly(w, now);
  w.from.air = false;
}

function land(stage, w, now) {
  w.rotAtLand = wrapAngle(w.rot);
  w.vx = 0;
  w.vy = 0;
  w.vrot = 0;
  w.floorAt = now;
  w.landings += 1;
  to(w, "impact", now);
}

/// Advances the walker by `dt` seconds to stage time `now`. Returns "home" once it is back in
/// the notch, else null.
export function stepWalker(stage, w, now, dt) {
  const t = now - w.t0;
  const g = stage.surfaceH * 3.2;
  // Peeled off, it shrinks into the padlock, then grows its shackle (mockup Walker.update).
  if (w.state !== "wobble" && w.state !== "fly") {
    if (w.pkT < 1) {
      w.pkT = Math.min(1, w.pkT + dt / 0.5);
      w.pk = ease(w.pkT);
      w.scale = w.pkT >= 1 ? COMPANION_SCALE : 1 + (COMPANION_SCALE - 1) * w.pk;
    }
    if (w.pkT > 0.55 && w.shkT < 1) {
      w.shkT = Math.min(1, w.shkT + dt / 0.55);
      w.shk = ease(w.shkT);
    }
  }
  w.hop = 0;
  switch (w.state) {
    case "wobble": {
      const p = clamp(t / 620, 0, 1);
      w.rot = Math.sin(t / 34) * 0.16 * p;
      w.x = stage.surfaceW / 2 + Math.sin(t / 41) * stage.bandW * 0.014 * p;
      if (p >= 1) {
        w.vy = -stage.U * 2.6;
        w.vx = stage.rng.range(-1, 1) * stage.bandW * 0.5;
        w.vrot = (stage.rng.next() < 0.5 ? -1 : 1) * stage.rng.range(6, 9);
        w.rot = 0;
        w.airMs = 0;
        to(w, "fall", now);
      }
      break;
    }
    case "fall": {
      w.vy += g * dt;
      w.y += w.vy * dt;
      w.x += w.vx * dt;
      w.rot += w.vrot * dt;
      w.vrot *= Math.exp(-dt * 0.4);
      w.airMs += dt * 1000;
      refreshGeom(stage, w);
      const hit = clampInside(stage, w);
      if (hit & 3) {
        w.vx *= -0.45;
        w.vrot = -w.vrot * 0.6;
      }
      if (hit & 4 && w.vy < 0) w.vy = 0;
      if ((w.vy > 0 && w.y >= restY(stage, w)) || w.airMs > AIRBORNE_MS || hit & 8) land(stage, w, now);
      break;
    }
    case "impact": {
      const p = t / 650;
      w.rot = w.rotAtLand * Math.exp(-p * 5) * Math.cos(p * 11);
      if (p >= 1) {
        w.rot = 0;
        to(w, "stunned", now);
      }
      break;
    }
    case "stunned": {
      w.rot = 0;
      if (t > 1500) {
        to(w, "ground", now);
        if (w.landings === 1) begin(stage, w, "grumpy", now, { stomps: 3 });
        else begin(stage, w, "stand", now);
      }
      break;
    }
    case "held": {
      const k = 1 - Math.exp(-22 * dt);
      w.x += (w.px + w.offX - w.x) * k;
      w.y += (w.py + w.offY - w.y) * k;
      w.rot = 0;
      break;
    }
    case "fly":
      if (stepFly(stage, w, now, t)) return "home";
      break;
    default:
      break;
  }
  refreshGeom(stage, w);
  if (w.state === "impact" || w.state === "stunned" || w.state === "ground") {
    if (w.state === "ground") {
      const ext = w.drawTurned;
      const spans = freeSpans(stage, { x0: ext.x0, x1: ext.x1, y0: ext.y0 - w.hopH, y1: ext.y1 }, restY(stage, w), stage.spans);
      const free = spanOf(spans, w.x) >= 0;
      w.floorMs = walkerFloorMs(stage, w);
      stepMood(stage, w, dt);
      w.hop = brainStep(stage, w, now, dt, spans, free);
      if (w.goHome) {
        w.goHome = false;
        flyHome(w, now);
        return null;
      }
    }
    w.y = restY(stage, w) - w.hop;
  }
  if (w.state !== "fly") clampInside(stage, w);
  stepEyes(stage, w, now);
  return null;
}

function stepMood(stage, w, dt) {
  const m = stage.mood;
  m.annoy = Math.max(0, m.annoy - dt * 0.025);
  m.dizzy = Math.max(0, m.dizzy - dt * (w.state === "held" ? 0.05 : 0.16));
  if (w.beh !== null && CALM.indexOf(w.beh.type) >= 0) m.energy = Math.min(1, m.energy + dt * 0.01);
}

/// Mood decay outside the floor states (held, airborne).
export function stepAirMood(stage, w, dt) {
  if (w.state === "ground") return;
  const m = stage.mood;
  m.annoy = Math.max(0, m.annoy - dt * 0.025);
  m.dizzy = Math.max(0, m.dizzy - dt * (w.state === "held" ? 0.05 : 0.16));
}

/// The flight home (mockup `fly`): pack the shackle, crouch, jump to the top centre, spread
/// into the notch. Returns true when it is the notch again.
function stepFly(stage, w, now, t) {
  const f = w.from;
  const T1 = 450;
  const T2 = f.air ? T1 : 650;
  const T3 = T2 + 520;
  const T4 = T3 + 560;
  bodyDims(stage, w.pk, w.scale, w.dims);
  const halfH = w.dims.shape.h / 2;
  if (t < T1) {
    const k = ease(t / T1);
    w.shk = f.shk * (1 - k);
    w.rot = lerp(f.rot, 0, k);
    if (!f.air) w.y = lerp(f.y, stage.floor - halfH, k);
  } else if (t < T2) {
    w.shk = 0;
    w.rot = 0;
    w.y = stage.floor - halfH;
  } else if (t < T3) {
    if (!Number.isFinite(f.y1)) {
      f.y1 = w.y;
      f.x1 = w.x;
    }
    const q = (t - T2) / (T3 - T2);
    const j = 1 - Math.pow(1 - q, 3);
    w.shk = 0;
    w.rot = 0;
    w.x = lerp(f.x1, stage.surfaceW / 2, ease(q));
    w.y = lerp(f.y1, halfH, j);
  } else {
    const q = clamp((t - T3) / (T4 - T3), 0, 1);
    // pk falls monotonically; the back-out overshoot (1.4) goes to the scale only.
    const c = 1.4;
    const u = q - 1;
    const sp2 = 1 + (c + 1) * u * u * u + c * u * u;
    w.pk = 1 - ease(q);
    w.scale = lerp(COMPANION_SCALE, 1, sp2);
    w.x = stage.surfaceW / 2;
    bodyDims(stage, w.pk, w.scale, w.dims);
    w.y = w.dims.shape.h / 2;
    if (q >= 1) return true;
  }
  w.shkT = w.shk;
  return false;
}

// ---------------------------------------------------------------------------------------------
// Eyes.
// ---------------------------------------------------------------------------------------------

function quant(v) {
  return Math.round(clamp(v, -1, 1) * 2) / 2;
}

function stepEyes(stage, w, now) {
  let mode = "open";
  let gx = 0;
  let gy = 0;
  const b = w.beh;
  if (w.state === "wobble") mode = "squeeze";
  else if (w.state === "fly") mode = "happy";
  else if (w.state === "ground" && b !== null) {
    if (b.type === "poked") mode = "squeeze";
    else if (b.type === "sit" && b.doze) mode = "closed";
    else if (b.type === "look") {
      gx = b.gx;
      gy = b.gy;
    } else if (b.type === "walk") gx = w.facing * 0.5;
    if (CALM.indexOf(b.type) >= 0 && mode === "open" && stage.pointer !== null && now - stage.pointerAt <= 1200) {
      gx = quant((stage.pointer.x - w.x) / (stage.surfaceW * 0.3));
      gy = quant((stage.pointer.y - w.y) / (stage.surfaceH * 0.3));
    }
  }
  if (w.state === "ground" || w.state === "held") {
    if (now >= w.nextBlink) {
      w.blinkUntil = now + 160;
      w.nextBlink = now + stage.rng.range(3000, 7000);
    }
    if (now < w.blinkUntil && mode === "open") mode = "closed";
  }
  w.eyeMode = mode;
  w.gx = gx;
  w.gy = gy;
}

/// The two eyes of PR A's model mapped onto the body (local px; mockup eyeMap).
function eyeShapes(stage, w, shape, sp, out) {
  const pk = clamp(w.pk, 0, 1);
  const H = stage.bandH * w.scale;
  const ry1 = Math.max(shape.h * 0.31, sp * 9) / 2;
  const ry = lerp(H * 0.27, ry1, pk);
  const rx = lerp(H * 0.17, ry1 * 0.63, pk);
  const cy = shape.y0 + shape.h * 0.46;
  const mode = w.eyeMode;
  for (let i = 0; i < 2; i++) {
    // bound: two eyes
    const side = i === 0 ? -1 : 1;
    const e = out[i];
    const ery = ry;
    const pr = rx * 0.44;
    e.side = side;
    e.cx = side * lerp(H * 0.62, shape.wt * 0.2, pk);
    e.cy = cy;
    e.rx = rx;
    e.ry = ery;
    e.rot = 0;
    e.cos = 1;
    e.sin = 0;
    e.pr = pr;
    e.ppx = w.gx * Math.max(0, rx - pr - sp * 1.1);
    e.ppy = w.gy * Math.max(0, ery - pr - sp * 1.1);
    // A closed eye is a lid down to 85 % of its height (a lit crescent at the bottom).
    e.u = mode === "closed" ? 0.85 : 0;
    e.slant = 0;
    e.happy = mode === "happy" ? 1 : 0;
    e.heart = false;
    e.squeeze = mode === "squeeze";
    e.dotR = 0.4 * sp;
  }
  return out;
}

// ---------------------------------------------------------------------------------------------
// The visual frame of the walker (what the stage painter draws).
// ---------------------------------------------------------------------------------------------

export function createVisual() {
  return {
    formKey: "",
    eyeKey: "",
    gridKey: "",
    clsKey: "",
    spriteKey: "",
    dotted: false,
    ox: 0,
    oy: 0,
    rq: 0,
    shape: {},
    sp: 1,
    dr: 0.4,
    n: 0,
    xs: new Float32Array(MAX_DOTS),
    ys: new Float32Array(MAX_DOTS),
    cls: new Uint8Array(MAX_DOTS),
    sn: 0,
    sxs: new Float32Array(MAX_SHACKLE_DOTS),
    sys: new Float32Array(MAX_SHACKLE_DOTS),
    sh: { th: 0, Rr: 0, baseY: 0, archY: 0, top: 0, visible: false },
    local: {},
    turned: {},
    bbox: { x: 0, y: 0, w: 0, h: 0 },
    eyes: [{}, {}],
  };
}

function shackleDistance(sh, x, y) {
  if (y >= sh.archY) {
    const d = Math.min(Math.abs(x + sh.Rr), Math.abs(x - sh.Rr));
    return y > sh.baseY ? Math.max(d, y - sh.baseY) : d;
  }
  return Math.abs(Math.hypot(x, y - sh.archY) - sh.Rr);
}

/// Fills `v` from the walker: pose (whole pixels, quarter turns), form, dots and eye classes.
/// Grid and classes are recomputed only when the form or the eyes change.
export function walkerVisual(stage, w, v) {
  const sp = stage.bandStep * w.scale;
  const settled = (w.pk === 0 || w.pk === 1) && (w.shk === 0 || w.shk === 1) && (w.scale === 1 || w.scale === COMPANION_SCALE);
  v.dotted = settled && w.state !== "fly";
  // The pose sits on the device-pixel grid (whole px at scale 1, 1/1.6 px at 1.6), so a blit
  // and the Canvas origin share one grid and no edge lands mid-pixel.
  const px = stage.paint !== null && typeof stage.paint === "object" && typeof stage.paint.px === "number" && stage.paint.px > 0 && stage.paint.px <= 1 ? stage.paint.px : 1;
  v.ox = Math.round(w.x / px) * px;
  v.oy = Math.round(w.y / px) * px;
  v.rq = w.rq;
  v.sp = sp;
  v.dr = 0.4 * sp;
  const shape = w.dims.shape;
  v.formKey = (v.dotted ? "d|" : "m|") + w.pk.toFixed(5) + "|" + w.shk.toFixed(5) + "|" + w.scale.toFixed(5);
  v.eyeKey = w.eyeMode + "|" + w.gx + "|" + w.gy;
  v.spriteKey = v.formKey + "#" + v.eyeKey + "#" + (stage.alarm ? "a" : "n");
  const gridKey = v.formKey;
  if (gridKey !== v.gridKey) {
    v.gridKey = gridKey;
    v.clsKey = "";
    v.shape.cx = 0;
    v.shape.y0 = shape.y0;
    v.shape.wt = shape.wt;
    v.shape.wb = shape.wb;
    v.shape.h = shape.h;
    v.shape.rt = shape.rt;
    v.shape.rb = shape.rb;
    const top = shape.y0;
    const hw = Math.max(shape.wt, shape.wb) / 2;
    const nx = Math.min(1000, Math.ceil(hw / sp) + 1);
    const rows = Math.min(1000, Math.ceil(shape.h / sp) + 1);
    const inset = 0.6 * v.dr;
    let n = 0;
    for (let j = 0; j < rows && n < MAX_DOTS; j++) {
      // bound: 1000 rows and MAX_DOTS dots
      const y = top + (j + 0.5) * sp;
      if (y > top + shape.h) break;
      for (let i = -nx; i < nx && n < MAX_DOTS; i++) {
        // bound: 2000 columns and MAX_DOTS dots
        const x = (i + 0.5) * sp;
        if (insideShape(x, y, v.shape) && insideShape(x - inset, y, v.shape) && insideShape(x + inset, y, v.shape)) {
          v.xs[n] = x;
          v.ys[n] = y;
          n++;
        }
      }
    }
    v.n = n;
    // The shackle: dots of the body grid within the tube, minus those the body hides.
    const sh = shackleGeom(stage, shape, w.dims.PW, sp, w.shk, v.sh);
    sh.visible = w.shk > 0 && sh.archY < top;
    let sn = 0;
    if (v.dotted && w.shk > 0) {
      const hh = sh.th / 2 - sp * 0.15;
      const i0 = Math.floor((-sh.Rr - sh.th) / sp) - 1;
      const i1 = Math.ceil((sh.Rr + sh.th) / sp) + 1;
      const j0 = Math.floor((sh.top - sp - top) / sp) - 1;
      const j1 = Math.ceil((sh.baseY + sp - top) / sp) + 1;
      for (let j = j0; j <= j1 && j - j0 < 1000 && sn < MAX_SHACKLE_DOTS; j++) {
        // bound: 1000 rows and MAX_SHACKLE_DOTS dots
        const y = top + (j + 0.5) * sp;
        for (let i = i0; i <= i1 && i - i0 < 1000 && sn < MAX_SHACKLE_DOTS; i++) {
          // bound: 1000 columns and MAX_SHACKLE_DOTS dots
          const x = (i + 0.5) * sp;
          if (shackleDistance(sh, x, y) > hh) continue;
          if (y > top + sp * 0.2 && insideShape(x, y, v.shape)) continue;
          v.sxs[sn] = x;
          v.sys[sn] = y;
          sn++;
        }
      }
    }
    v.sn = sn;
  }
  const clsKey = gridKey + "#" + v.eyeKey;
  if (clsKey !== v.clsKey) {
    v.clsKey = clsKey;
    const eyes = eyeShapes(stage, w, v.shape, sp, v.eyes);
    for (let i = 0; i < v.n; i++) {
      // bound: v.n <= MAX_DOTS
      const c = classifyDot(v.xs[i], v.ys[i], eyes);
      v.cls[i] = c === CLASS.ON || c === CLASS.HEART ? 1 : 0;
    }
  }
  localBox(v.shape, v.sh, w.shk, margin(sp), v.local);
  const T = turnBox(v.local, v.rq, v.turned);
  const x0 = Math.max(0, v.ox + T.x0);
  const y0 = Math.max(0, v.oy + T.y0);
  const x1 = Math.min(stage.surfaceW, v.ox + T.x1);
  const y1 = Math.min(stage.surfaceH, v.oy + T.y1);
  v.bbox.x = x0;
  v.bbox.y = y0;
  v.bbox.w = Math.max(0, x1 - x0);
  v.bbox.h = Math.max(0, y1 - y0);
  return v;
}

/// The colours of the walker for the current look.
export function walkerColours(alarm) {
  return {
    body: COLOURS.module,
    outline: COLOURS.outline,
    dim: COLOURS.dim,
    halo: alarm ? COLOURS.haloAlarm : COLOURS.halo,
    lit: alarm ? COLOURS.alarm : COLOURS.lit,
  };
}

export { homeWeight };
