// Giant mode of the lock-screen mascot (GitHub #840, spec AI/architect_spec_lock_eyes_mascot.md
// section 7, Docs/LOCKSCREEN_WIDGET.md section 14.11): the reference mockup's giant LED wall
// (AI/reference/lock_eyes_mascot_v27.html, `EyeSim`: `pullAmount`, `pullView`, `startGiant`,
// `exitGiant`, `endGiant`, `giantGeom`, `giantState`, `giantWave`, `giantBrain`,
// `giantOverlay` and the wall part of `renderGiant`), ported line by line with its constants,
// timings and weights, on the eye model of mascot_eyes.mjs (whose `update` and `eyes` keep the
// mockup's giant lines).
//
// Edits against the mockup, each marked LOCK SCREEN in the code:
//   - `Math.random()` is `RND()`, `performance.now()` the injected step time;
//   - no DOM, no canvas: `wallView` returns what `renderGiant` would draw (outline, lattice, the
//     class of a wall dot, ripples, the knocking fist) for the pinned wall renderer (wall.mjs);
//   - entry only by the pull from the notch (stage.mjs and gesture.mjs; the mockup's `G` key
//     and button are dropped), never automatic, never from the companion;
//   - exits of the lock screen (owner ruling M10): a key, a wrong password, a feed state other
//     than idle and the remote view shrink it in 400 ms (`exitGiant(now, k, 400)`), from the
//     outline it has at that moment; the intruder alarm does not exit it (red eyes, panic);
//     typing no longer makes it look at the field (typing shrinks it);
//   - the `clock` activity needs a clock rectangle (weight 0 without one);
//   - deep sleep: 300 s without input, the eyes close and the frame timer stops.

import { MascotSim, clamp, ease, lerp, rand, RND, inHeart, OFF, ON, HEART } from "./mascot_eyes.mjs";

export const GIANT_REENTRY_MS = 1000;
export const GIANT_FAST_MS = 400;
export const GIANT_DEEP_SLEEP_MS = 300000;
export const WALL_MAX_DOTS = 12000;

// Smooth pseudo-noise for organic micro-motion (mockup).
const noise = (t, s) => (Math.sin(t * 1.31 + s) + Math.sin(t * 2.17 + s * 1.7) * 0.5 + Math.sin(t * 3.73 + s * 2.3) * 0.25) / 1.75;
// The mockup's weighted pick with a history penalty.
function pick(options, history) {
  const ws = options.map(([name, w]) => [name, Math.max(0, w) * (history.includes(name) ? 0.08 : 1)]);
  const total = ws.reduce((a, [, w]) => a + w, 0);
  let r = RND() * total;
  for (const [name, w] of ws) { r -= w; if (r <= 0) return name; }
  return ws[ws.length - 1][0];
}

/// The inverse of `ease` on [0, 1] (bisection, 24 steps).
export function easeInverse(v) {
  const t = clamp(v, 0, 1);
  let lo = 0;
  let hi = 1;
  for (let k = 0; k < 24; k++) {
    const m = (lo + hi) / 2;
    if (ease(m) < t) lo = m;
    else hi = m;
  }
  return (lo + hi) / 2;
}

/// The wall pitch of the mockup (`max(6, sW / 112)`), raised so the wall has at most
/// WALL_MAX_DOTS dots (spec section 7.2).
export function wallPitch(sW, sH) {
  let p = Math.max(6, sW / 112);
  const n = (q) => Math.floor((sW - q / 2) / q + 1) * Math.floor((sH - q / 2) / q + 1);
  for (let k = 0; k < 64 && n(p) > WALL_MAX_DOTS; k++) p *= 1.02;
  return p;
}

/// How far a pull of `d` px reads on screen: the mockup's rubber band.
export function pullAmount(sH, d) {
  const R = sH * 0.9;
  return (d * R) / (d + R);
}

/// The mockup's `giantGeom` for a band of height H on a sW x sH surface.
export function giantGeomOf(sW, sH, H) {
  const Z = Math.min((sH * 0.46) / (H * 0.54), (sW * 0.5) / (H * 1.6));
  return { Z, eyeY: sH * 0.5 + (0.46 - 0.5) * H * Z, eyeX: (side) => sW / 2 + side * H * 0.62 * Z };
}

/// The mockup's `pullView` for a pull amount `s` (px; negative while it wobbles back): the notch
/// pulled down like a blind, its bottom edge following, the eyes growing with it.
export function pullViewOf(g, s) {
  const sW = g.sW, sH = g.sH, W = g.W, H = g.H, top = g.bandTop, k = clamp(s / sH, -0.2, 1), { Z } = giantGeomOf(sW, sH, H);
  const z = Math.max(0.85, 1 + (Z - 1) * k * 0.55), wt = W * (1 + k * 0.5), wb = W * 0.67 * (1 + k * 0.9), bot = top + Math.max(H * 0.75, H + s);
  return { z, cx: sW / 2, cy: (top + bot) / 2 + (0.5 - 0.46) * H * z, dim: 0.9 * Math.max(0, k) * 0.6, gx: 0, gy: 0, icon: 0, heart: 0, hand: null, morph: 0, pitch: g.step * z,
    q4: [[sW / 2 - wt / 2, top], [sW / 2 + wt / 2, top], [sW / 2 + wb / 2, bot], [sW / 2 - wb / 2, bot]], rad: H * 0.42 * Math.min(1.6, Math.max(0.6, z)), radT: 0 };
}

/// The largest lattice indices (columns, rows) any wall view can use on screen: the grow and the
/// shrink (their lattice origin far off screen while the outline is still small), the pull, the
/// knock's zoom and the gaze drift, sampled. The wall renderer sizes its per-dot tables with it.
export function latticeBounds(sW, sH, W, H, step, pitch) {
  const { Z } = giantGeomOf(sW, sH, H);
  let nc = 0;
  let nr = 0;
  const visit = (z, cx, cy, m, p, q4) => {
    const shx = cx - (W / 2) * z, shy = cy - (H / 2) * z;
    const gx0 = lerp(shx + p / 2, p / 2, m), gy0 = lerp(shy + p / 2, p / 2, m);
    let x1 = 0, y1 = 0;
    if (q4) for (const v of q4) { x1 = Math.max(x1, v[0]); y1 = Math.max(y1, v[1]); }
    else {
      const f = [[shx + W * z, shy], [shx + 0.835 * W * z, shy + H * z]];
      x1 = Math.max(lerp(f[0][0], sW, m), lerp(f[1][0], sW, m));
      y1 = lerp(f[1][1], sH, m);
    }
    x1 = Math.min(sW, x1); y1 = Math.min(sH, y1);
    nc = Math.max(nc, Math.floor((x1 - gx0) / p) + 1);
    nr = Math.max(nr, Math.floor((y1 - gy0) / p) + 1);
  };
  const from = { x: sW / 2, y: H / 2, z: 1 };
  for (let i = 0; i <= 240; i++) {
    const t = (i / 240) * 1500;
    const pz = ease(t / 1500);
    const m = ease(clamp((t / 1500 - 0.08) / 0.8, 0, 1));
    const pp = lerp(step, pitch, ease(clamp(t / 1500 / 0.7, 0, 1)));
    for (const dz of [1, 1.08]) visit(lerp(1, Z, pz) * dz, lerp(from.x, sW / 2, pz), lerp(from.y, sH * 0.5, pz), m, pp, null);
    const q = i / 240, p = ease(q);
    visit(lerp(Z, 1, p), lerp(sW / 2, from.x, p), lerp(sH * 0.5, from.y, p), 1 - ease(clamp(q / 0.85, 0, 1)), lerp(pitch, step, ease(clamp((q - 0.3) / 0.7, 0, 1))), null);
    const k = -0.2 + 1.2 * (i / 240);
    const v = pullViewOf({ sW, sH, W, H, bandTop: 0, step }, k * sH);
    visit(v.z, v.cx, v.cy, 0, v.pitch, v.q4);
  }
  // The gaze drift (6 % of the width, 4 % of the height) and the shake, at the finest pitch.
  return { nc: nc + Math.ceil((0.08 * sW) / step) + 2, nr: nr + Math.ceil((0.06 * sH) / step) + 2 };
}

/// The screen box [x0, y0, x1, y1] that can hold a lit dot of eye `e` (band coordinates mapped
/// by `x = ox + Z * bx`, `y = oy + Z * by`): its capsule, or its squeeze strokes, rotated.
export function eyeBox(e, dotR, Z, ox, oy) {
  const th = Math.max(dotR * 1.5, e.rx * 0.2);
  const ax = e.rx + th;
  const ay = e.ry + th;
  const c = Math.abs(e.cos);
  const s = Math.abs(e.sin);
  const hx = c * ax + s * ay;
  const hy = s * ax + c * ay;
  return [ox + Z * (e.cx - hx), oy + Z * (e.cy - hy), ox + Z * (e.cx + hx), oy + Z * (e.cy + hy)];
}

// The giant: the mockup's EyeSim with its giant methods. The stage creates it on a completed
// pull and drops it when the wall is gone.
export class GiantSim extends MascotSim {
  constructor(opts) {
    super(opts);
    this.pull = null; this.pullBack = null;
    // LOCK SCREEN: set when the wall is gone (the stage then shows the notch again).
    this.ended = false;
  }
  pullAmount(d) { return pullAmount(this.sH, d); }
  startGiant(now, k = 0) {
    if (this.giant || this.walker) return; // giant mode is pulled out of the notch only
    const from = { x: this.sW / 2, y: this.bandTop + this.H / 2, z: 1 };
    // A pull hands over part way through the grow transition (k: how far it was pulled); reduced motion snaps.
    this.giant = { t0: now - (this.G.reduced ? 2400 : 1500 * clamp(k * 0.55, 0, 0.6)), from, phase: "in", ripples: [], waves: [], taps: 0, handSide: RND() < 0.5 ? -1 : 1, shake: 0, cd: {}, hist: [], act: null, lastAct: null, drowsy: 0, lastT: now,
      // LOCK SCREEN: the shrink's length, the last input (deep sleep) and when it fell asleep.
      outMs: 2000, lastInput: now, deep: false, deepAt: 0 };
    if (this.mood === "sleep") this.setMood("idle", now);
    this.expr = null;
    this.ended = false;
  }
  // LOCK SCREEN: `fastMs` (a key, an auth or feed event) shrinks it in that time, from the
  // outline it has now (during the grow too); a longer shrink already running is sped up.
  exitGiant(now, k = 0, fastMs = 0) {
    const Gs = this.giant;
    if (!Gs) return;
    if (Gs.phase === "out") {
      if (fastMs > 0 && Gs.outMs > fastMs) {
        const q = clamp((now - Gs.tOut) / Gs.outMs, 0, 1);
        Gs.outMs = fastMs; Gs.tOut = now - q * fastMs;
      }
      return;
    }
    if (this.G.reduced) { this.endGiant(); return; }
    const t = now - Gs.t0;
    Gs.outMs = fastMs > 0 ? fastMs : 2000;
    if (fastMs > 0 && t < 1500) {
      // From the current outline: the shrink starts where the grow is.
      Gs.phase = "out"; Gs.tOut = now - easeInverse(1 - ease(t / 1500)) * Gs.outMs;
    } else {
      Gs.phase = "out"; Gs.tOut = now - Gs.outMs * clamp(k * 0.5, 0, 0.5);
    }
    Gs.act = null; this.pullBack = null;
  }
  endGiant() {
    this.giant = null; this.gNow = null;
    this.ended = true;
  }
  giantGeom() {
    return giantGeomOf(this.sW, this.sH, this.H);
  }
  giantState(now) {
    const Gs = this.giant, t = now - Gs.t0, sW = this.sW, sH = this.sH;
    const { Z } = this.giantGeom(), from = Gs.from, PITCH = this.wallPitch, p0 = this.step * from.z;
    const o = { z: Z, cx: sW / 2, cy: sH * 0.5, dim: 0.9, gx: 0, gy: 0, slant: 0, happy: 0, widen: 1, lid: 0, wink: 0, cross: 0, breath: 0, icon: 0, heart: 0, hand: null, morph: 1, pitch: PITCH };
    Gs.shake = Math.max(0, Gs.shake - 0.06);
    Gs.dt = clamp((now - Gs.lastT) / 1000, 0, 0.05); Gs.lastT = now;
    if (Gs.phase === "out") {
      const q = (now - Gs.tOut) / Gs.outMs, p = ease(q);
      if (q >= 1) { this.endGiant(); return o; }
      o.z = lerp(Z, from.z, p); o.cx = lerp(sW / 2, from.x, p); o.cy = lerp(sH * 0.5, from.y, p); o.dim = 0.9 * (1 - p); o.happy = Gs.okAt ? 1 - p : 0;
      o.morph = 1 - ease(clamp(q / 0.85, 0, 1)); o.pitch = lerp(PITCH, p0, ease(clamp((q - 0.3) / 0.7, 0, 1))); o.gy = 0.1;
    } else if (t < 1500) {
      const p = ease(t / 1500);
      o.z = lerp(from.z, Z, p); o.cx = lerp(from.x, sW / 2, p); o.cy = lerp(from.y, sH * 0.5, p); o.dim = 0.9 * p;
      o.morph = ease(clamp((t / 1500 - 0.08) / 0.8, 0, 1)); o.pitch = lerp(p0, PITCH, ease(clamp(t / 1500 / 0.7, 0, 1)));
      o.gy = 0.4 * (1 - p); o.widen = 1 + 0.12 * p;
    } else if (t < 2400) { o.widen = 1.12; o.gy = 0.1; }
    else { Gs.phase = "live"; this.giantBrain(now, o, Z); }
    // The eyes drift with the smoothed gaze itself (no lean-and-return); the outline and the wall stay pinned.
    { const fade = ease(clamp((t - 1500) / 900, 0, 1)) * (Gs.phase === "out" ? 1 - ease(clamp((now - Gs.tOut) / 400, 0, 1)) : 1);
      o.cx += this.gx * sW * 0.06 * fade; o.cy += this.gy * sH * 0.04 * fade; }
    if (Gs.shake > 0 && !this.G.reduced) { o.cx += noise(now / 25, 3) * sW * 0.006 * Gs.shake; o.cy += noise(now / 31, 7) * sH * 0.006 * Gs.shake; }
    // Rolling the wall back up: its bottom edge follows the pointer and the eyes shrink with it; short of the
    // threshold it falls back down (no bounce).
    let roll = 0;
    if (this.pull && this.pull.dir < 0 && this.pull.moved && !this.G.reduced) roll = this.pullAmount(this.pull.d);
    else if (this.pullBack && this.pullBack.dir < 0) { const pt = now - this.pullBack.t0; roll = this.pullBack.s0 * (1 - ease(pt / 320)); if (pt > 320) this.pullBack = null; }
    if (roll > 0.5 && Gs.phase !== "out") {
      const kr = clamp(roll / sH, 0, 0.9), bot = sH - roll;
      o.q4 = [[0, 0], [sW, 0], [sW, bot], [0, bot]]; o.rad = sH * 0.2 * kr; o.radT = 0;
      o.z *= 1 - 0.45 * kr; o.cy -= roll * 0.5; o.dim *= 1 - 0.4 * kr;
    }
    Gs.ripples = Gs.ripples.filter((r) => now - r.born < 900);
    Gs.waves = Gs.waves.filter((wv) => now - wv.born < 1600);
    this.gNow = o;
    return o;
  }
  // A soft ring of brighter dots crossing the wall from (x, y). Dim dots only, never the whole wall, and at most one
  // new ring every 0.45 s, so no region brightens more than about twice a second. None with reduced motion.
  giantWave(x, y, now) {
    const Gs = this.giant;
    if (this.G.reduced || !Gs || now - (Gs.lastWave || -1e9) < 450) return;
    Gs.lastWave = now; Gs.waves.push({ x, y, born: now });
  }
  // LOCK SCREEN: a click on the live wall (the mockup's click handler): a ripple and a glance.
  giantClick(x, y, now) {
    const Gs = this.giant;
    if (!Gs || Gs.phase !== "live") return;
    this.giantWave(x, y, now); Gs.glance = { x, y, t: now }; Gs.drowsy = 0;
    if (Gs.act && Gs.act.name === "doze") Gs.wakeAt = now;
    Gs.act = null;
    Gs.lastInput = now;
  }
  elCentre(el) {
    if (!el || !el.getBoundingClientRect) return null;
    const r = el.getBoundingClientRect();
    return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
  }
  // The giant's brain: the pointer and the lock screen come first; otherwise it rests most of the time, and between rests
  // picks an activity by mood (drowsiness grows while nobody moves) with cooldowns and without repeating the last two.
  giantBrain(now, o, Z) {
    const Gs = this.giant, sW = this.sW, sH = this.sH, rm = this.G.reduced, p = this.pointerScreen, gg = this.giantGeom();
    const look = (x, y) => { o.gx = clamp((x - sW / 2) / (sW * 0.33), -1, 1); o.gy = clamp((y - sH / 2) / (sH * 0.38), -1, 1); };
    if (this.mood === "ok") { // recognised: happy ^ ^, then it shrinks back (unlocking ends the lock screen anyway)
      Gs.okAt = Gs.okAt || now; o.happy = 1; o.gy = -0.1; o.widen = 1.1;
      if (now - Gs.okAt > 1400) this.exitGiant(now);
      return;
    }
    if (this.mood !== "idle") { o.gx = null; o.gy = null; return; } // scanning, wrong password, alarm: the module's own reactions
    const live = p && !this.pointerOut && now - p.t < 4000;
    if (live && p.t > Gs.lastInput) Gs.lastInput = p.t;
    if (now - (Gs.wakeAt || -1e9) < 600) { o.widen = 1.25; Gs.drowsy = 0; }
    if (Gs.glance && now - Gs.glance.t < 900) { look(Gs.glance.x, Gs.glance.y); o.widen = Math.max(o.widen, 1.12); return; }
    // LOCK SCREEN: the mockup's "typing makes it look at the field" is gone: a key shrinks it.
    if (live) {
      if (Gs.act && Gs.act.name === "doze" && now - Gs.act.t0 > 2000) Gs.wakeAt = now;
      Gs.act = null; Gs.lastAct = "rest"; Gs.drowsy = 0; Gs.deep = false;
      const Hs = (this.ptrHist || []).filter((q) => now - q.t < 300);
      let speed = 0;
      if (Hs.length >= 2 && now - p.t < 160) { const a = Hs[0], z = Hs[Hs.length - 1]; speed = (Math.hypot(z.x - a.x, z.y - a.y) / Math.max(16, z.t - a.t)) * 1000; }
      const eyeR = this.H * 0.3 * Z, dE = Math.min(Math.hypot(p.x - gg.eyeX(-1), p.y - gg.eyeY), Math.hypot(p.x - gg.eyeX(1), p.y - gg.eyeY));
      const between = Math.abs(p.x - sW / 2) < this.H * 0.3 * Z && Math.abs(p.y - gg.eyeY) < this.H * 0.45 * Z;
      if (speed > sW * 2.2 && dE < eyeR * 2.4 && now > (Gs.cd.flinch || 0)) { Gs.flinchAt = now; Gs.cd.flinch = now + 5000; if (!rm) Gs.shake = 0.6; }
      else if (speed > sW * 1.4 && now > (Gs.cd.surprise || 0)) { Gs.surpriseAt = now; Gs.cd.surprise = now + 3000; }
      look(p.x, p.y);
      if (now - (Gs.flinchAt || -1e9) < 700) { o.lid = 0.92 * Math.sin(Math.PI * clamp((now - Gs.flinchAt) / 700, 0, 1)); o.slant = 0.3; } // too close: a flinch
      else if (now - (Gs.surpriseAt || -1e9) < 700) o.widen = 1.3; // fast: surprised
      else if (between && now - p.t > 350) { o.cross = 1; o.gx = 0; o.gy = 0.15; } // right between its eyes: cross-eyed
      else if (dE < eyeR * 1.7) { o.slant = 0.45; o.lid = 0.22; } // close: a squint
      else if (now - p.t > 220 && now - p.t < 700) o.widen = Math.max(o.widen, 1.12); // caught it in its gaze
      return;
    }
    // LOCK SCREEN: deep sleep, as the band: 300 s without input, the eyes close and stay closed.
    if (now - Gs.lastInput > GIANT_DEEP_SLEEP_MS) {
      if (!Gs.deep) { Gs.deep = true; Gs.deepAt = now; Gs.act = null; Gs.lastAct = "rest"; }
      o.lid = 0.97; o.gy = 0.3;
      return;
    }
    Gs.deep = false;
    Gs.drowsy = Math.min(1, Gs.drowsy + Gs.dt / 45);
    let A = Gs.act;
    if (!A || now > A.t0 + A.dur) {
      const lib = { search: [7000, 11000, 15000, 1.3], slowBlink: [2600, 2600, 8000, 0.9], doze: [16000, 24000, 30000, 0.2 + Gs.drowsy * 3],
        wink: [900, 900, 10000, 0.6], roll: [1800, 1800, 20000, 0.5], yawn: [2000, 2000, 25000, 0.15 + Gs.drowsy * 1.2],
        // LOCK SCREEN: a glance at the clock needs the locker's clock rectangle.
        clock: [2000, 2400, 15000, this.clockEl ? 0.5 : 0],
        knock: [1700, 1700, 40000, 0.35], icon: [2600, 2600, 60000, 0.15], heart: [2800, 2800, 40000, this.G.time === "val" ? 0.5 : 0] };
      let name = "rest";
      if (Gs.lastAct === "rest") name = pick(Object.entries(lib).map(([n, v]) => [n, now < (Gs.cd[n] || 0) ? 0 : v[3]]), Gs.hist.slice(0, 2));
      if (name !== "rest" && now < (Gs.cd[name] || 0)) name = "rest";
      // LOCK SCREEN: a zero weight (no clock rectangle, not 14 February) never plays.
      if (name !== "rest" && !(lib[name][3] > 0)) name = "rest";
      const v = lib[name] || [4000, 9000, 0];
      A = Gs.act = { name, t0: now, dur: rand(v[0], v[1]), taps: 0 };
      Gs.lastAct = name;
      if (name !== "rest") { Gs.cd[name] = now + v[2]; Gs.hist.unshift(name); Gs.hist.length = Math.min(Gs.hist.length, 3); }
      if (name === "search") { // the long search for you beyond the glass, fresh every time
        const seq = []; let tot = 0, lastX = 0;
        for (let guard = 0; tot < A.dur && guard < 64; guard++) { const edge = RND() < 0.7; let gx = edge ? (RND() < 0.5 ? -1 : 1) * rand(0.6, 1) : rand(-0.6, 0.6); if (Math.abs(gx - lastX) < 0.5) gx = -gx || rand(-1, 1);
          const quick = RND() < 0.18, d = quick ? rand(350, 550) : rand(800, 2200); seq.push({ gx, gy: rand(-1, 1), sq: RND() < 0.35 ? rand(0.2, 0.45) : 0, at: tot }); tot += d; lastX = gx; }
        A.seq = seq;
      }
    }
    const at = now - A.t0, q = clamp(at / A.dur, 0, 1), inOut = Math.min(ease(q / 0.15), 1 - ease((q - 0.85) / 0.15));
    switch (A.name) {
      case "rest": o.gx = noise(now / 2600, 1.3) * 0.45; o.gy = noise(now / 3300, 4.1) * 0.25; o.lid = Gs.drowsy * 0.3; break;
      case "search": { let cur = A.seq[0]; for (const lk of A.seq) if (lk.at <= at) cur = lk; o.gx = cur.gx; o.gy = cur.gy; o.slant = cur.sq; break; }
      case "slowBlink": o.lid = Math.max(0.95 * Math.sin(Math.PI * clamp(at / 900, 0, 1)), 0.95 * Math.sin(Math.PI * clamp((at - 1300) / 900, 0, 1))); o.gy = 0.1; break;
      case "doze": { const k = ease(at / 2500); o.lid = 0.97 * k; o.gy = 0.3 * k; o.breath = k * Math.sin(now / 1600); break; } // slow breathing in the dot brightness
      case "wink": o.wink = Math.sin(Math.PI * q); o.gx = 0.2; break;
      case "roll": { const a = Math.PI * (1 - ease(q)); o.gx = Math.cos(a) * 0.95; o.gy = -Math.sin(a) * 0.95; o.lid = 0.3; break; }
      case "yawn": o.lid = 0.88 * Math.sin(Math.PI * q); o.gy = -0.2; if (q > 0.4 && !A.waved) { A.waved = true; this.giantWave(sW / 2, gg.eyeY, now); } break;
      case "clock": { const c = this.elCentre(this.clockEl); if (c) look(c.x, c.y); break; }
      case "knock": { // a big dotted fist knocks on the glass three times
        o.z = Z * (1 + 0.08 * inOut); o.gx = Gs.handSide * 0.5; o.gy = 0.75; o.slant = 0.15;
        const rise = ease(at / 320) * (1 - ease((at - 1350) / 300)); let pulse = 0;
        [420, 760, 1100].forEach((tp, i) => { const d = at - tp; if (d > -110 && d < 110 && !rm) pulse = Math.max(pulse, Math.cos((d / 110) * (Math.PI / 2))); if (d >= 0 && A.taps === i) { A.taps++; if (!rm) { Gs.shake = 1; Gs.ripples.push({ born: now }); } } });
        o.hand = { x: sW * (0.5 + Gs.handSide * 0.2), y: lerp(sH * 1.25, sH * 0.8, rise), r: sH * 0.13 * (1 + 0.18 * pulse) };
        break;
      }
      case "icon": o.icon = inOut; o.gx = 0; o.gy = 0; break; // the eyes become two little padlocks for a moment
      case "heart": o.heart = inOut; o.gx = 0; o.gy = 0; break; // 14 February only
    }
  }
  // Overlays that replace the eyes for a moment, revealed with a top-down wipe (no flash): padlock icons or a heart.
  giantOverlay(X, Y, o, ec, u) {
    if (o.heart > 0.01) {
      const hx = (ec[0][0] + ec[1][0]) / 2, hy = ec[0][1], s = Math.abs(ec[1][0] - ec[0][0]) * 0.46;
      if (Math.abs(X - hx) < Math.max(s * 1.3, Math.abs(ec[1][0] - ec[0][0]) / 2 + u * 0.85) && Y > hy - s * 1.25 && Y < hy + s * 1.25) {
        if ((Y - (hy - s * 1.25)) / (s * 2.5) > o.heart) return null;
        return inHeart(X - hx, Y - hy, s) ? HEART : OFF;
      }
    }
    if (o.icon > 0.01) for (const [cx, cy] of ec) {
      const dx = X - cx, dy = Y - cy;
      if (Math.abs(dx) > u * 0.8 || Math.abs(dy) > u * 1.05) continue;
      if ((dy + u * 1.05) / (u * 2.1) > o.icon) return null;
      const body = Math.abs(dx) <= u * 0.62 && dy >= -u * 0.1 && dy <= u * 0.95;
      const hole = dx * dx + (dy - u * 0.35) ** 2 < (u * 0.15) ** 2 || (Math.abs(dx) < u * 0.06 && dy > u * 0.35 && dy < u * 0.66);
      const rr = Math.hypot(dx, dy + u * 0.38), shackle = (dy <= -u * 0.38 && rr <= u * 0.46 && rr >= u * 0.28) || (dy > -u * 0.38 && dy < -u * 0.1 && Math.abs(dx) >= u * 0.28 && Math.abs(dx) <= u * 0.46);
      return (body && !hole) || shackle ? ON : OFF;
    }
    return null;
  }
  // The overlays' screen boxes (where `giantOverlay` can return something), for the wall renderer.
  overlayBoxes(o, ec, u) {
    const out = [];
    if (o.heart > 0.01) {
      const hx = (ec[0][0] + ec[1][0]) / 2, hy = ec[0][1], s = Math.abs(ec[1][0] - ec[0][0]) * 0.46;
      const ax = Math.max(s * 1.3, Math.abs(ec[1][0] - ec[0][0]) / 2 + u * 0.85);
      out.push([hx - ax, hy - s * 1.25, hx + ax, hy + s * 1.25]);
    }
    if (o.icon > 0.01) for (const [cx, cy] of ec) out.push([cx - u * 0.8, cy - u * 1.05, cx + u * 0.8, cy + u * 1.05]);
    return out;
  }
  // What the mockup's `renderGiant` draws for the view `o` (the giant's own, or a pull view),
  // without drawing it: the dim, the outline, the lattice, the class of each wall dot (0 dim,
  // 1 lit, 2 pink, as its paths), where lit dots can be, the ripples and the knocking fist.
  wallView(now, view) {
    const o = view || this.gNow; if (!o) return null;
    const GG = this.giant || { from: { z: 1, pad: null }, waves: [], ripples: [], handSide: 1 };
    const Z = o.z, W = this.W, H = this.H, sW = this.sW, sH = this.sH;
    const shx = o.cx - (W / 2) * Z, shy = o.cy - (H / 2) * Z, m = o.morph;
    // The outline morphs from the module's trapezoid to the whole screen: corner positions and radii are interpolated,
    // never polygon points.
    const from4 = [[shx, shy], [shx + W * Z, shy], [shx + 0.835 * W * Z, shy + H * Z], [shx + 0.165 * W * Z, shy + H * Z]];
    const to4 = [[0, 0], [sW, 0], [sW, sH], [0, sH]];
    const q4 = o.q4 || from4.map((pt, i) => [lerp(pt[0], to4[i][0], m), lerp(pt[1], to4[i][1], m)]);
    const rad = o.q4 ? o.rad : Math.min(lerp(H * 0.42 * Z, 0, m), sH * 0.2), radT = o.q4 ? o.radT : Math.min(lerp(0, 0, m), sH * 0.2);
    // Eye placement: the module's own uniform scale.
    const M = { kx: Z, ky: Z, mx: Z, my: Z, rest: [-1, 1].map((sd) => [shx + (W / 2 + sd * H * 0.62) * Z, shy + H * 0.46 * Z]) };
    const eyes = this.eyes(now), pitch = o.pitch;
    const ec = [0, 1].map((i) => [M.rest[i][0] + (eyes[i].cx - (W / 2 + eyes[i].side * H * 0.62)) * M.mx, M.rest[i][1] + (eyes[i].cy - H * 0.46) * M.my]);
    const eu = H * 0.3 * M.ky, ov = o.icon > 0.01 || o.heart > 0.01;
    const classify = (X, Y) => {
      let c = this.classifyMapped(X, Y, eyes, M);
      if (ov) { const v = this.giantOverlay(X, Y, o, ec, eu); if (v !== null) c = v; }
      return c === ON ? 1 : c === HEART ? 2 : 0;
    };
    const boxes = [eyeBox(eyes[0], this.dotR, Z, shx, shy), eyeBox(eyes[1], this.dotR, Z, shx, shy)];
    if (ov) for (const b of this.overlayBoxes(o, ec, eu)) boxes.push(b);
    return {
      dim: o.dim, q4, rad, radT, pitch, r: pitch * 0.32,
      // The LED wall is pinned to the screen once the outline fills it: only the eyes move across it.
      // LOCK SCREEN: exactly pitch / 2 once the morph is done (no rounding drift of the lerp).
      gx0: m >= 1 ? pitch / 2 : lerp(shx + pitch / 2, pitch / 2, m), gy0: m >= 1 ? pitch / 2 : lerp(shy + pitch / 2, pitch / 2, m),
      classify, boxes, waves: GG.waves, waveR: Math.max(sW, sH) * 1.1, now,
      breath: o.breath || 0, alarm: this.mood === "alarm", hand: o.hand, ripples: GG.ripples || [], handSide: GG.handSide,
    };
  }
}
