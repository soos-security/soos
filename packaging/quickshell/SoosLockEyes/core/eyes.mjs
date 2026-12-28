// The eyes: simulation state, per-frame shapes and dot classification (spec section 5.4, port
// of the reference `EyeSim` constructor, `eyes` and `classifyEye`, without DOM). Upright
// symmetrical capsules that move as a whole (spring shift and bounce, stretch, squash on blink,
// tilt), kept clear of the module edges.

import { CLASS, T } from "./constants.mjs";
import { approach, clamp, segDist, inHeart, springStep } from "./math.mjs";

/// A fresh simulation state. `opts`: { W, H, surfaceW, surfaceH, reduced, density, grid, rng }.
export function createEyes(opts) {
  const rng = opts.rng;
  return {
    W: opts.W,
    H: opts.H,
    surfaceW: opts.surfaceW,
    surfaceH: opts.surfaceH,
    reduced: opts.reduced === true,
    density: opts.density,
    grid: opts.grid,
    rng,
    simT: 0,
    lastNow: null,
    dt: 0,
    feed: { state: "idle", remoteView: false, alarm: false, eyes: opts.density },
    intentStart: 0,
    scanStart: 0,
    scanQuietUntil: -Infinity,
    scanCooldown: 0,
    scanLeft: -Infinity,
    // GitHub #840: the face-in-view bit of the feed (null: no signal) and the instant until which
    // a face keeps the current scan look alive.
    face: null,
    scanHold: -Infinity,
    faceSeenAt: -Infinity,
    // GitHub #1049: a face was in view during the scan whose end is awaited.
    faceInScan: false,
    wall: null,
    night: false,
    pi: false,
    valentine: false,
    mood: "idle",
    moodStart: 0,
    badStart: 0,
    badUntil: -1,
    badRoll: false,
    missStart: 0,
    missUntil: -1,
    okStart: 0,
    okUntil: -1,
    badStreak: 0,
    lastRejectAt: -1e12,
    lastInteract: 0,
    expr: null,
    exprStart: 0,
    exprUntil: 0,
    gx: 0,
    gy: 0,
    tgx: 0,
    tgy: 0,
    pgx: 0,
    pgy: 0,
    s: { lid: 0, slant: 0, happy: 0, pupil: 1, cross: 0, derp: 0, widen: 1, sink: 0 },
    body: [
      { x: 0, y: 0, vx: 0, vy: 0 },
      { x: 0, y: 0, vx: 0, vy: 0 },
    ],
    stretch: 0,
    shake: 0,
    hop: 0,
    jitX: 0,
    jitY: 0,
    nextSaccade: 0,
    nextBlink: rng.range(800, 2500),
    blinkStart: -1e9,
    queuedBlink: 0,
    blink: 0,
    winkR: 0,
    uL: 0,
    uR: 0,
    nextYawn: 0,
    nextOrbit: 0,
    nextZ: 0,
    zz: [],
    pointer: null,
    pointerGx: 0,
    pointerGy: 0,
    followUntil: -1,
    pokes: [],
    fallRequested: false,
    keyTimes: [],
    glanceUntil: -1,
    nextGlance: 0,
    remoteGlance: false,
    fx: { glow: new Float32Array(opts.grid.count), ripples: [], nextRipple: 0, sparks: 0 },
    slowCount: 0,
    degraded: false,
    faulted: false,
  };
}

/// The two eye shapes of the current state (left, right): self-contained, everything
/// classifyDot needs. Pure.
export function eyeShapes(sim) {
  const H = sim.H;
  const W = sim.W;
  const s = sim.s;
  const rm = sim.reduced;
  const step = sim.grid.step;
  const dotR = sim.grid.dotR;
  const horiz = Math.abs(sim.gx - sim.pgx) >= Math.abs(sim.gy - sim.pgy);
  const expr = sim.expr;
  const et = sim.simT - sim.exprStart;
  const out = [];
  for (let i = 0; i < 2; i++) {
    const side = i === 0 ? -1 : 1;
    const b = sim.body[i];
    // Perspective only enlarges the near eye a little; the far eye never shrinks.
    const par = rm ? 1 : 1 + 0.06 * Math.max(0, sim.gx * side);
    let sx = s.widen * par;
    let sy = s.widen * par;
    if (horiz) {
      sx *= 1 + sim.stretch;
      sy *= 1 - sim.stretch * 0.5;
    } else {
      sy *= 1 + sim.stretch * 0.7;
      sx *= 1 - sim.stretch * 0.15;
    }
    sy *= 1 - 0.14 * sim.blink;
    sx *= 1 + 0.06 * sim.blink;
    sy *= 1 - 0.18 * s.sink;
    let rot = -side * 0.16 * s.slant + side * 0.22 * s.derp + side * 0.08 * s.happy;
    if (expr === "jelly" && !rm) {
      const amp = Math.exp(-et / 260);
      const wob = Math.cos(et / 38 + (i ? 0.6 : 0));
      sy *= 1 - 0.5 * amp * wob;
      sx *= 1 + 0.32 * amp * wob;
    }
    let ex = clamp(sim.gx - side * s.cross * 0.85 + side * s.derp * 0.9, -1, 1);
    let ey = clamp(sim.gy, -1, 1);
    if (expr === "dizzy") {
      const a = (et / 260) * (i ? -1 : 1) * (rm ? 0.3 : 1);
      const r = 0.85 * Math.min(1, et / 300);
      ex = Math.cos(a) * r;
      ey = Math.sin(a) * r;
      if (!rm) rot += side * 0.14 * Math.sin(et / 110);
    }
    const rx = Math.min(H * 0.17 * Math.max(sx, 0.95), H * 0.2);
    let ry = Math.min(H * 0.27 * sy, H * 0.31);
    // D4: upright capsules; only the jelly wobble and the squeeze may deform them.
    if (expr !== "jelly" && expr !== "squeeze") ry = Math.max(ry, rx * 1.02);
    // The pupil never grows past 55 % of the eye's half-width, so a lit rim always frames it.
    const pr = Math.min(H * 0.17 * 0.44 * s.pupil * par, rx * 0.55);
    out.push({
      side,
      cx: W / 2 + side * H * 0.62 + clamp(b.x, -H * 0.35, H * 0.35),
      cy: H * 0.46 + clamp(b.y, -H * 0.05, H * 0.05),
      rx,
      ry,
      rot,
      cos: Math.cos(-rot),
      sin: Math.sin(-rot),
      pr,
      ppx: ex * Math.max(0, rx - pr - step * 1.1),
      ppy: ey * Math.max(0, ry - pr - step * 1.1),
      u: i === 0 ? sim.uL : sim.uR,
      slant: s.slant,
      happy: s.happy,
      heart: sim.valentine,
      squeeze: expr === "squeeze",
      dotR,
    });
  }
  return out;
}

function classifyEye(x, y, e) {
  const dx = x - e.cx;
  const dy = y - e.cy;
  const lx = dx * e.cos - dy * e.sin;
  const ly = dx * e.sin + dy * e.cos;
  const nx = lx / e.rx;
  const ny = ly / e.ry;
  if (e.squeeze) {
    const ax = e.side * 0.75 * e.rx;
    const px = -e.side * 0.6 * e.rx;
    const th = Math.max(e.dotR * 1.5, e.rx * 0.2);
    const d = Math.min(segDist(lx, ly, ax, -0.7 * e.ry, px, 0), segDist(lx, ly, px, 0, ax, 0.7 * e.ry));
    if (d < th) return CLASS.ON;
    return nx * nx + ny * ny < 1.7 ? CLASS.HALO_DIM : CLASS.OFF;
  }
  const ax = Math.abs(lx);
  const ay = Math.abs(ly);
  const straight = Math.max(0, e.ry - e.rx);
  let inside;
  if (ay <= straight) inside = ax <= e.rx;
  else {
    const cy = ay - straight;
    inside = ax * ax + cy * cy <= e.rx * e.rx;
  }
  if (!inside) return nx * nx + ny * ny < 1.9 ? CLASS.HALO_DIM : CLASS.OFF;
  const tIn = (1 - e.side * nx) / 2;
  const lidNy = -1 + 2 * e.u + e.slant * (0.6 * tIn - 0.12) * 2;
  if (ny < lidNy) return CLASS.EYE_DARK;
  if (e.happy > 0.01) {
    const c = 2.3 - 1.25 * e.happy;
    const hx = nx / 1.35;
    const hy = (ny - c) / 1.2;
    if (hx * hx + hy * hy <= 1) return CLASS.EYE_DARK;
  }
  const pdx = lx - e.ppx;
  const pdy = ly - e.ppy;
  if (e.heart) return inHeart(pdx, pdy, e.pr) ? CLASS.HEART : CLASS.ON;
  return pdx * pdx + pdy * pdy <= e.pr * e.pr ? CLASS.EYE_DARK : CLASS.ON;
}

/// The class of the band point (x, y) for the eye shapes `eyes`. Every eye is tested for every
/// dot, so an eye that drifts past the middle is never cut in half.
export function classifyDot(x, y, eyes) {
  if (!Array.isArray(eyes)) return CLASS.OFF;
  let near = false;
  for (let i = 0; i < eyes.length && i < 2; i++) {
    const e = eyes[i];
    if (e === null || typeof e !== "object") continue;
    const r = classifyEye(x, y, e);
    if (r === CLASS.HALO_DIM) near = true;
    else if (r !== CLASS.OFF) return r;
  }
  return near ? CLASS.HALO_DIM : CLASS.OFF;
}

/// One physical step of the eyes after the mood logic set the targets of this tick (`look`:
/// { lid, slant, happy, pupil, cross, derp, widen, sink, shake, hop, winkR }); `dt` in seconds.
export function stepEyes(sim, look, dt) {
  const rm = sim.reduced;
  const H = sim.H;
  const now = sim.simT;
  sim.pgx = sim.gx;
  sim.pgy = sim.gy;
  const kg = rm ? 5 : sim.mood === "alarm" ? 26 : 18;
  sim.gx = approach(sim.gx, sim.tgx, kg, dt);
  sim.gy = approach(sim.gy, sim.tgy, kg, dt);
  const s = sim.s;
  const k = rm ? 5 : 12;
  s.lid = approach(s.lid, look.lid, sim.mood === "sleep" ? 1.2 : rm ? 4 : 10, dt);
  s.slant = approach(s.slant, look.slant, k, dt);
  s.happy = approach(s.happy, look.happy, k * 1.5, dt);
  s.pupil = approach(s.pupil, look.pupil, k * 0.6, dt);
  s.cross = approach(s.cross, look.cross, k, dt);
  s.derp = approach(s.derp, look.derp, k, dt);
  s.widen = approach(s.widen, look.widen, k * 0.6, dt);
  s.sink = approach(s.sink, look.sink, sim.mood === "sleep" ? 1.5 : 6, dt);
  sim.shake = rm ? 0 : look.shake;
  sim.hop = rm ? 0 : look.hop;
  sim.winkR = look.winkR;

  // Blinks: the intent prompt demonstrates a slow double blink every 2.5 s; otherwise random
  // blinks every 1.8-6 s (15 % double), none while asleep or happy.
  if (sim.mood === "intent") {
    const ph = (((now - sim.intentStart) % T.intentPeriod) + T.intentPeriod) % T.intentPeriod;
    sim.blink = Math.max(window420(ph - T.intentFirst), window420(ph - T.intentSecond));
  } else {
    if (sim.mood !== "sleep" && sim.mood !== "ok" && now >= sim.nextBlink) {
      sim.blinkStart = now;
      sim.nextBlink = now + sim.rng.range(1800, 6000);
      if (sim.rng.next() < 0.15) sim.queuedBlink = now + (rm ? T.blinkReduced + 100 : T.doubleBlink);
    }
    if (sim.queuedBlink && now >= sim.queuedBlink) {
      sim.blinkStart = now;
      sim.queuedBlink = 0;
    }
    const p = (now - sim.blinkStart) / (rm ? T.blinkReduced : T.blink);
    sim.blink = p >= 0 && p < 1 ? Math.sin(p * Math.PI) : 0;
  }
  sim.uL = Math.max(s.lid, sim.blink);
  sim.uR = Math.max(s.lid, sim.blink, sim.winkR);

  const speed = Math.hypot(sim.gx - sim.pgx, sim.gy - sim.pgy) / Math.max(dt, 1e-3);
  sim.stretch = rm ? 0 : approach(sim.stretch, clamp(speed * 0.045, 0, 0.28), 14, dt);
  const breathe = rm ? 0 : Math.sin(now / 1100) * H * 0.018;
  const jitter = sim.mood === "alarm" && !rm ? 1 : 0;
  for (let i = 0; i < 2; i++) {
    const side = i === 0 ? -1 : 1;
    const b = sim.body[i];
    const tx =
      sim.gx * H * 0.22 +
      sim.shake * H * 0.3 -
      side * s.cross * H * 0.16 +
      side * s.derp * H * 0.12 +
      jitter * sim.jitX * H * 0.05;
    const ty = sim.gy * H * 0.08 + breathe + s.sink * H * 0.07 - sim.hop * H * 0.1 + jitter * sim.jitY * H * 0.02;
    springStep(b, tx, ty, rm ? 40 : i === 0 ? 150 : 120, rm ? 26 : 12, dt);
    // Keep the springs finite and near the module whatever the kicks.
    b.x = clamp(b.x, -H, H);
    b.y = clamp(b.y, -H, H);
    b.vx = clamp(b.vx, -50 * H, 50 * H);
    b.vy = clamp(b.vy, -50 * H, 50 * H);
  }
}

/// sin(PI p) of a 420 ms blink window at `ms` into it, else 0.
function window420(ms) {
  const p = ms / T.intentBlink;
  return p >= 0 && p < 1 ? Math.sin(p * Math.PI) : 0;
}

/// A velocity kick of both eye bodies (none with reduced motion).
export function kick(sim, fx, fy) {
  if (sim.reduced) return;
  for (let i = 0; i < 2; i++) {
    sim.body[i].vx += fx * sim.W * 6;
    sim.body[i].vy += fy * sim.H * 6;
  }
}
