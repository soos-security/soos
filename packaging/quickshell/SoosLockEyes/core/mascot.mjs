// The padlock companion on the lock screen (GitHub #840, Docs/LOCKSCREEN_WIDGET.md section
// 14.7): runs the reference mockup's `Walker` (mascot_walker.mjs) and eye model
// (mascot_eyes.mjs) as they are, records each frame's drawing (mascot_canvas.mjs) and plans it
// for the GPU dot renderer (mascot_plan.mjs) that LockEyesEyes.qml applies to its item pools.
//
// What this file adds around the mockup is lock-screen plumbing and safety only:
//   - time is the injected step time (at most 100 ms per step, sub-stepped by 50 ms as the
//     mockup's frame loop clamps it), randomness the companion's own seeded stream;
//   - the soos states come from the band's controller (PR A): its mood (alarm, scan, wrong
//     password or missed face, unlock) and the wrong-password streak, the wall clock's minute
//     and the date eggs;
//   - the pointer: a press on the companion grabs it, a move drags it, a release throws or
//     drops it (the mockup's grab, pointer and release); the hover position feeds its curiosity
//     and the mockup's pointer games (catch with a dotted trophy, pet, tickle, flinch, inspect,
//     peekaboo, cuddle; PR B3), kept on the free floor they start from;
//   - keep-out (section 14.7): with `clipKeepOut` (the core default) the locker's rectangles
//     are never drawn over (mascot_plan.mjs); the lock screen turns it off (owner ruling of
//     2026-12-16: the companion is always drawn whole, over everything); on the floor the companion never picks a walk target across one, walks off one it stands
//     in, and goes home when no floor is free; the clock it climbs onto and the field it leans
//     on come from the rectangles of kind "clock" and "field", its feet staying above the clock;
//   - fail-safe: any exception faults the companion (the QML then removes the module for this
//     lock), every loop is bounded, and five slow frames cap it at 15 fps, five more send it home.

import { DEFAULT_DENSITY, DENSITIES, MAX_KEEP_OUT } from "./constants.mjs";
import { createRng } from "./rng.mjs";
import { MascotSim, setRandom, rectElement, clamp } from "./mascot_eyes.mjs";
import { Walker } from "./mascot_walker.mjs";
import { createRecorder } from "./mascot_canvas.mjs";
import { createPlanState, planFrame } from "./mascot_plan.mjs";
import { fastRaster, fastDrawBody } from "./mascot_fast.mjs";

const MAX_STEP_MS = 100;
const SUB_STEP_S = 0.05;
const FRAME_MS = 33;
// The resting behaviours step at 20 fps (a blink still takes four frames), as the band rests.
const CALM_MS = 50;
const CALM = ["stand", "sit", "look", "stare", "sigh", "meditate", "sleepLie", "lean"];
// Resting (standing, looking around, a dozing or sulking sit, asleep on its side, nothing
// flying): the simulation runs every step, but it is drawn on every step only while its eyes
// move (a glance, a blink, a lid, a mood or expression change, a new behaviour); its slow drifts
// (breathing, the limbs' settling springs, a fraction of a pixel a step) are drawn every
// REST_REFRESH_MS. The mockup's timings are unchanged: only drawing steps are skipped.
const REST = ["stand", "look", "sit", "sleepLie"];
const REST_UNIT = 0.01;
const REST_REFRESH_MS = 200;
const CAPPED_MS = 66;
const SLOW_MS = 50;
const SLOW_FRAMES = 5;
const MAX_EVENTS = 64;
// LOCK SCREEN: the mockup's look up at a scan ends only when the scan does; a host that reports
// `scanning` for minutes would pin it there. It ends after this long (the mockup's band scan
// lasts about as long) and the library resumes; only a new scan starts another.
export const LOOK_UP_MAX_MS = 2800;
// The mockup's pointer games (Walker.pointerPlay), kept on their floor span.
const GAMES = ["catch", "pet", "tickle", "flinch", "inspect", "search", "cuddle"];
const MAX_HISTORY = 64;

function finite(v) {
  return typeof v === "number" && Number.isFinite(v);
}

function positive(v, fallback) {
  return finite(v) && v > 0 ? v : fallback;
}

/// The band's mood (PR A) as the mockup's mood.
export function mockupMood(m) {
  if (m === "alarm" || m === "scan" || m === "ok" || m === "bad") return m;
  if (m === "miss") return "bad";
  return "idle";
}

/// Free ranges [a0, b0, a1, b1, ...] of the walker's centre x on the floor, given its box
/// relative to its centre and the keep-out rectangles grown by one pitch.
export function freeSpans(surfaceW, keepOut, pitch, ext) {
  const spans = [];
  const lo = 1 - ext.x0;
  const hi = surfaceW - 1 - ext.x1;
  if (!(hi > lo)) return spans;
  spans.push(lo, hi);
  for (let k = 0; k < keepOut.length && k < MAX_KEEP_OUT; k++) {
    const r = keepOut[k];
    if (r.y - pitch >= ext.y1 + 1 || r.y + r.h + pitch <= ext.y0 - 1) continue;
    const bx0 = r.x - pitch - ext.x1 - 1;
    const bx1 = r.x + r.w + pitch - ext.x0 + 1;
    for (let i = spans.length - 2; i >= 0; i -= 2) {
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

function spanAt(spans, x) {
  for (let i = 0; i + 1 < spans.length; i += 2) if (x >= spans[i] && x <= spans[i + 1]) return i;
  return -1;
}

function nearestFree(spans, x) {
  let best = NaN;
  let bestD = Infinity;
  for (let i = 0; i + 1 < spans.length; i += 2) {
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

// The mockup's Walker with the lock screen's plumbing (see the header).
class LockWalker extends Walker {
  // LOCK SCREEN: the grid origin of the limbs, so the renderer keeps their dots in place.
  // The two rasterisers run as their faster twins (mascot_fast.mjs: the same dots).
  raster(ctx, L, ox, oy, sp, dr, ground, shadow) {
    if (typeof ctx.anchor === "function") ctx.anchor(ox, oy);
    if (this.s.slowDraw === true) return super.raster(ctx, L, ox, oy, sp, dr, ground, shadow);
    if (!this.rasterCache) this.rasterCache = new Map();
    return fastRaster(ctx, L, ox, oy, sp, dr, ground, shadow, () => super.raster(ctx, L, ox, oy, sp, dr, ground, shadow), this.rasterCache);
  }
  drawBody(ctx, now, o) {
    if (this.s.slowDraw === true) return super.drawBody(ctx, now, o);
    return fastDrawBody(this, ctx, now, o);
  }
  // LOCK SCREEN: a look up at a scan is bounded (LOOK_UP_MAX_MS); the mood stays "scan", so the
  // triggers start no other one until a new transition into it.
  brain(now, dt, g, eye) {
    const b = this.beh;
    if (b && b.type === "lookUp" && now - b.t0 >= LOOK_UP_MAX_MS) this.beh = null;
    return super.brain(now, dt, g, eye);
  }
  // The companion's floor box relative to its centre: its arms beside it, its shackle on top.
  floorBox() {
    const g = this.geo();
    const d = this.bodyDims();
    const half = d.w * 0.5 + g.upper * g.k * 0.9;
    return { x0: -half, x1: half, y0: g.standY - d.h * 0.5 - d.PW * 0.75, y1: g.ground + this.s.step * this.scale * 2 };
  }
  spans() {
    return freeSpans(this.s.sW, this.s.keepOut || [], this.s.step * this.scale, this.floorBox());
  }
  // LOCK SCREEN: a walk never crosses a keep-out rectangle; leaning on a field it cannot reach
  // becomes standing.
  begin(type, now, extra) {
    const ex = extra !== undefined && extra !== null ? extra : {};
    if (type === "lean" && this.s.fieldEl) {
      const r = this.uiRect(this.s.fieldEl);
      const spans = this.spans();
      const side = this.x < r.x + r.w / 2 ? 1 : -1;
      const tx = side > 0 ? r.x - this.bodyW() * 0.4 : r.x + r.w + this.bodyW() * 0.4;
      if (spanAt(spans, tx) < 0 || spanAt(spans, tx) !== spanAt(spans, this.x)) {
        super.begin("stand", now, {});
        return;
      }
    }
    super.begin(type, now, ex);
    const b = this.beh;
    if (type === "walk" && b && !b.home && !b.keepOut) {
      const spans = this.spans();
      const here = spanAt(spans, this.x);
      if (here >= 0) b.target = clamp(b.target, spans[here] + 2, spans[here + 1] - 2);
    }
  }
  update(now, dt) {
    // LOCK SCREEN: a pointer game (stalking, a leap, a step while petted, an inspection) never
    // takes it off the free floor it started from (keep-out).
    let span = null;
    if (this.state === "ground" && this.beh && GAMES.indexOf(this.beh.type) >= 0) {
      const spans = this.spans();
      const i = spanAt(spans, this.x);
      if (i >= 0) span = [spans[i] + 2, spans[i + 1] - 2];
    }
    const eye = super.update(now, dt);
    if (span !== null && this.state === "ground" && this.beh && GAMES.indexOf(this.beh.type) >= 0 && span[1] > span[0]) {
      this.x = clamp(this.x, span[0], span[1]);
      if (finite(this.beh.x1)) this.beh.x1 = clamp(this.beh.x1, span[0], span[1]);
      if (this.beh.spot && finite(this.beh.spot.x) && this.beh.type === "inspect") this.beh.spot = { x: clamp(this.beh.spot.x, span[0], span[1]), y: this.beh.spot.y };
    }
    // LOCK SCREEN: off a keep-out rectangle (running when it is far), home when no floor is
    // free; a walk home already on its way is left alone.
    if (this.state === "ground" && !this.platform && !(this.beh && (this.beh.keepOut || this.beh.home))) {
      const spans = this.spans();
      if (spanAt(spans, this.x) < 0) {
        const x = nearestFree(spans, this.x);
        const far = Math.abs(x - this.x) > this.geo().speed * 1.2;
        if (Number.isFinite(x)) this.begin("walk", now, far ? { target: x, keepOut: true, style: "run" } : { target: x, keepOut: true });
        else this.begin("walk", now, { target: this.s.sW / 2, home: true, keepOut: true });
      }
    }
    return eye;
  }
}

/// Validated keep-out rectangles (at most 4, the central 50 % x 50 % when none is valid), as
/// stage.mjs validates them.
export function validKeepOut(list, surfaceW, surfaceH) {
  const out = [];
  const src = Array.isArray(list) ? list : [];
  for (let i = 0; i < src.length && i < MAX_KEEP_OUT; i++) {
    try {
      const r = src[i];
      if (r === null || typeof r !== "object") continue;
      const x = r.x;
      const y = r.y;
      const w = r.w;
      const h = r.h;
      if (!finite(x) || !finite(y) || !finite(w) || !finite(h) || !(w > 0) || !(h > 0)) continue;
      const kind = r.kind === "field" || r.kind === "clock" ? r.kind : "";
      out.push({ x, y, w, h, kind });
    } catch (e) {
      // A throwing locker object drops that entry.
    }
  }
  if (out.length === 0) out.push({ x: 0.25 * surfaceW, y: 0.25 * surfaceH, w: 0.5 * surfaceW, h: 0.5 * surfaceH, kind: "" });
  return out;
}

function isMascot(m) {
  return m !== null && typeof m === "object" && m.isMascot === true;
}

export function createMascot(opts) {
  const o = opts !== null && typeof opts === "object" ? opts : {};
  const surfaceW = positive(o.surfaceW, 1280);
  const surfaceH = positive(o.surfaceH, 720);
  const bandW = positive(o.bandW, Math.max(280, Math.min(960, surfaceW * 0.44)));
  const bandH = positive(o.bandH, bandW / 7.6);
  const density = DENSITIES.indexOf(o.density) >= 0 ? o.density : DEFAULT_DENSITY;
  const seed = finite(o.seed) ? o.seed : 1;
  return {
    isMascot: true,
    reduced: o.reduced === true,
    // Whether the plan hides what meets a keep-out rectangle (true unless false is given).
    clipKeepOut: o.clipKeepOut !== false,
    density,
    bandW,
    bandH,
    surfaceW,
    surfaceH,
    rng: createRng((seed ^ 0x5bd1e995) >>> 0),
    sim: null,
    rec: createRecorder(),
    plan: createPlanState(),
    lastNow: null,
    simT: 0,
    keepOut: validKeepOut([], surfaceW, surfaceH),
    keepOutKey: "",
    held: false,
    bandMood: "idle",
    minute: null,
    pointerKey: "",
    inside: false,
    slowCount: 0,
    capped: false,
    faulted: false,
    frames: 0,
    fresh: false,
    restSig: null,
    restAt: -Infinity,
    skipped: 0,
  };
}

export function mascotActive(m) {
  return isMascot(m) && !m.faulted && m.sim !== null && m.sim.walker !== null;
}

export function mascotFaulted(m) {
  return isMascot(m) && m.faulted === true;
}

function fault(m) {
  m.faulted = true;
  m.sim = null;
  m.held = false;
}

function applyClockAndField(m, sim) {
  sim.keepOut = m.keepOut;
  sim.clockEl = null;
  sim.fieldEl = null;
  for (const r of m.keepOut) {
    // The clock: the platform the companion sits on is its top edge, its feet above it (the
    // mockup's climb stands at 12 % of the clock's height).
    if (r.kind === "clock" && sim.clockEl === null) sim.clockEl = rectElement({ x: r.x, y: r.y - 1 - 0.12 * r.h, w: r.w, h: r.h });
    if (r.kind === "field" && sim.fieldEl === null) sim.fieldEl = rectElement(r);
  }
}

export function wallTime(wall) {
  if (wall === null || typeof wall !== "object") return "now";
  if (wall.month === 2 && wall.day === 14) return "val";
  if (wall.hour === 3 && wall.minute === 14) return "pi";
  if (finite(wall.hour) && wall.hour < 5) return "night";
  return "now";
}

/// Peels the companion off the notch (the band's fifth poke). `ctrl` (PR A's controller, may
/// be null) hands over its gaze so the eyes continue where they were. False when it cannot.
export function mascotStart(m, ctrl, nowMs) {
  if (!isMascot(m) || m.faulted || m.reduced || mascotActive(m)) return false;
  try {
    if (finite(nowMs)) {
      if (m.lastNow === null) m.lastNow = nowMs;
    }
    const now = m.simT;
    setRandom(m.rng.next);
    const sim = new MascotSim({ W: m.bandW, H: m.bandH, sW: m.surfaceW, sH: m.surfaceH, cols: m.density, now });
    sim.bandTop = 0;
    const band = ctrl !== null && typeof ctrl === "object" && ctrl.sim !== null && typeof ctrl.sim === "object" ? ctrl.sim : null;
    if (band !== null) {
      for (const k of ["gx", "gy", "tgx", "tgy", "pgx", "pgy"]) if (finite(band[k])) sim[k] = band[k];
      if (band.s !== null && typeof band.s === "object") for (const k of Object.keys(sim.s)) if (finite(band.s[k])) sim.s[k] = band.s[k];
      if (Array.isArray(band.body)) {
        for (let i = 0; i < 2 && i < band.body.length; i++) {
          const b = band.body[i];
          if (b === null || typeof b !== "object") continue;
          for (const k of ["x", "y", "vx", "vy"]) if (finite(b[k])) sim.body[i][k] = b[k];
        }
      }
      sim.G.badStreak = finite(band.badStreak) ? band.badStreak : 0;
      m.bandMood = typeof band.mood === "string" ? band.mood : "idle";
    }
    sim.wctx = m.rec.ctx;
    applyClockAndField(m, sim);
    sim.now = now;
    sim.walker = new LockWalker(sim, now);
    sim.walker.lastMood = sim.mood;
    m.sim = sim;
    m.held = false;
    m.plan = createPlanState();
    m.slowCount = 0;
    m.capped = false;
    m.fresh = true;
    return true;
  } catch (e) {
    fault(m);
    return false;
  } finally {
    setRandom(null);
  }
}

function applyInput(m, sim, inp, now) {
  // Keep-out rectangles.
  const ko = validKeepOut(inp.keepOut, m.surfaceW, m.surfaceH);
  let key = "";
  for (const r of ko) key += r.x + "," + r.y + "," + r.w + "," + r.h + "," + r.kind + ";";
  if (key !== m.keepOutKey) {
    m.keepOut = ko;
    m.keepOutKey = key;
  }
  applyClockAndField(m, sim);
  // The soos state, from the band's controller.
  const band = inp.band;
  if (band !== null && typeof band === "object") {
    if (finite(band.badStreak)) sim.G.badStreak = band.badStreak;
    const mood = typeof band.mood === "string" ? band.mood : "idle";
    if (mood !== m.bandMood) {
      m.bandMood = mood;
      sim.lastInteract = now;
      sim.setMood(mockupMood(mood), now);
    }
  }
  // The clock: the date eggs and a minute tick (it points at the clock).
  const wall = inp.wall;
  sim.G.time = wallTime(wall);
  if (wall !== null && typeof wall === "object" && finite(wall.minute) && finite(wall.hour)) {
    const minute = wall.hour * 60 + wall.minute;
    if (m.minute !== null && minute !== m.minute) sim.minuteTick = now;
    m.minute = minute;
  }
  // The hover pointer.
  const p = inp.pointer;
  const inside = inp.pointerInside === true && p !== null && typeof p === "object" && finite(p.x) && finite(p.y);
  if (inside) {
    const pk = p.x + "," + p.y;
    if (pk !== m.pointerKey) {
      m.pointerKey = pk;
      sim.pointerScreen = { x: p.x, y: p.y, t: now };
      sim.ptrHist.push({ x: p.x, y: p.y, t: now });
      while (sim.ptrHist.length > MAX_HISTORY || (sim.ptrHist.length && now - sim.ptrHist[0].t > 1500)) sim.ptrHist.shift();
      if (sim.pointerOut) {
        sim.pointerOut = null;
        sim.pointerBack = now;
      }
    }
  } else if (m.inside && !sim.pointerOut) {
    sim.pointerOut = now;
  }
  m.inside = inside;
  // Presses, drags and releases on the companion, in arrival order.
  const evs = Array.isArray(inp.events) ? inp.events : [];
  const w = sim.walker;
  for (let i = 0; i < evs.length && i < MAX_EVENTS; i++) {
    const ev = evs[i];
    if (ev === null || typeof ev !== "object" || !finite(ev.x) || !finite(ev.y) || w === null) continue;
    if (ev.type === "press") {
      if (!m.held && w.grab(ev.x, ev.y, now)) m.held = true;
    } else if (ev.type === "move") {
      if (m.held && w.state === "held") w.pointer = { x: ev.x, y: ev.y };
    } else if (ev.type === "release" || ev.type === "cancel") {
      if (m.held) {
        if (w.state === "held") w.pointer = { x: ev.x, y: ev.y };
        w.release(now);
        m.held = false;
      }
    }
  }
}

/// One step to `nowMs`: the input of this step, the simulation (sub-stepped), then a recorded
/// and planned frame. Returns "home" when the companion is back in the notch, "frame" when a
/// new frame was planned, "" otherwise.
export function mascotTick(m, nowMs, input) {
  if (!mascotActive(m)) return "";
  const inp = input !== null && typeof input === "object" ? input : {};
  let adv = 0;
  if (finite(nowMs)) {
    if (m.lastNow !== null) {
      const d = nowMs - m.lastNow;
      adv = d > 0 ? Math.min(d, MAX_STEP_MS) : 0;
    }
    m.lastNow = nowMs;
  }
  const sim = m.sim;
  try {
    setRandom(m.rng.next);
    m.simT += adv;
    const now = m.simT;
    sim.now = now;
    applyInput(m, sim, inp, now);
    if (adv <= 0 && !m.fresh) return "";
    let left = adv / 1000;
    let t = now - adv;
    for (let k = 0; k < 3 && left > 1e-9; k++) {
      const dt = Math.min(left, SUB_STEP_S);
      left -= dt;
      t += dt * 1000;
      sim.now = t;
      sim.update(t, dt);
      if (sim.walker === null) break;
    }
    sim.now = now;
    if (sim.walker === null) {
      m.sim = null;
      m.held = false;
      return "home";
    }
    const w = sim.walker;
    if (!finite(w.x) || !finite(w.y) || !finite(w.rot)) throw new Error("walker state");
    const sig = restSignature(m, sim, w);
    if (sig !== null && sig === m.restSig && now - m.restAt < REST_REFRESH_MS) {
      m.skipped = Math.min(m.skipped + 1, 1000000000);
      return "";
    }
    m.restSig = sig;
    m.restAt = now;
    w.render(now);
    // The lock screen draws the companion whole, over everything (clipKeepOut false); the
    // behavioural keep-out above is unchanged.
    if (typeof inp.clipKeepOut === "boolean") m.clipKeepOut = inp.clipKeepOut;
    planFrame(m.plan, m.rec.frame, m.clipKeepOut ? m.keepOut : []);
    m.frames = Math.min(m.frames + 1, 1000000000);
    m.fresh = false;
    return "frame";
  } catch (e) {
    fault(m);
    return "";
  } finally {
    setRandom(null);
  }
}

/// The fast-changing part of what a resting companion shows (its eyes and its behaviour), rounded
/// to REST_UNIT; null when it is not resting (then every step is drawn).
export function restSignature(m, sim, w) {
  const b = w.beh;
  if (m.held || w.state !== "ground" || b === null || REST.indexOf(b.type) < 0) return null;
  if (b.type === "sit" && !(b.doze || b.sulk)) return null;
  if (b.type === "look") return null;
  if (w.particles.length > 0 || w.zz.length > 0 || w.decor.length > 0 || w.shakeAmt > 0 || w.dizzy > 0.35 || w.gait) return null;
  const u = (v) => Math.round(v / REST_UNIT);
  const S = sim.s;
  let k = b.type + "|" + b.t0 + "|" + w.facing + "|" + sim.mood + "|" + sim.walkEye + "|" + sim.expr + "|" + u(sim.tgx) + "|" + u(sim.tgy);
  k += "|" + u(sim.gx) + "|" + u(sim.gy) + "|" + u(sim.blink) + "|" + u(sim.uL) + "|" + u(sim.uR) + "|" + u(sim.stretch);
  k += "|" + u(S.lid) + "|" + u(S.slant) + "|" + u(S.happy) + "|" + u(S.pupil) + "|" + u(S.cross) + "|" + u(S.derp) + "|" + u(S.widen) + "|" + u(S.sink);
  return k;
}

/// The plan of the last frame (mascot_plan.mjs), or null.
export function mascotFrame(m) {
  return mascotActive(m) ? m.plan : null;
}

/// Whether a press at (x, y) grabs the companion (the mockup's hit test).
export function mascotAccepts(m, x, y) {
  if (!mascotActive(m) || !finite(x) || !finite(y)) return false;
  try {
    return m.sim.walker.hit(x, y) === true;
  } catch (e) {
    return false;
  }
}

/// The rectangle of the pointer area while the companion is out: its hit box (the mockup's,
/// grown by a few pixels), clamped to the surface; the whole surface while it is held.
export function mascotHitRect(m) {
  if (!mascotActive(m)) return { x: 0, y: 0, w: 0, h: 0 };
  const w = m.sim.walker;
  if (m.held) return { x: 0, y: 0, w: m.surfaceW, h: m.surfaceH };
  const bw = w.bodyW();
  const bR = w.bodyDims().h;
  const x0 = Math.max(0, w.x - bw * 0.7 - 4);
  const x1 = Math.min(m.surfaceW, w.x + bw * 0.7 + 4);
  const y0 = Math.max(0, w.y - bR * 0.5 - bw * 0.75 - 4);
  const y1 = Math.min(m.surfaceH, w.y + bR * 0.5 + w.geo().thigh * 2 + 4);
  return { x: x0, y: y0, w: Math.max(0, x1 - x0), h: Math.max(0, y1 - y0) };
}

/// Whether the companion moves enough to be stepped on every display frame (vsync, the QML's
/// FrameAnimation): out, not capped, not in a resting behaviour (mascotInterval is FRAME_MS).
export function mascotSmooth(m) {
  return mascotInterval(m) === FRAME_MS;
}

/// The step interval while the companion is out: 33 ms (30 fps), 50 ms in a resting behaviour
/// with nothing flying around, 66 ms once capped; 0 when in.
export function mascotInterval(m) {
  if (!mascotActive(m)) return 0;
  if (m.capped) return CAPPED_MS;
  const w = m.sim.walker;
  const calm = w.state === "ground" && w.beh !== null && CALM.indexOf(w.beh.type) >= 0 && w.particles.length === 0 && !m.held;
  return calm ? CALM_MS : FRAME_MS;
}

/// The companion's watchdog: 5 frames in a row over 50 ms cap it at 15 fps, 5 more send it
/// home at once.
export function reportMascotCost(m, costMs) {
  if (!mascotActive(m) || !finite(costMs) || costMs < 0) return;
  if (costMs <= SLOW_MS) {
    m.slowCount = 0;
    return;
  }
  m.slowCount = Math.min(m.slowCount + 1, 1000000);
  if (m.slowCount < SLOW_FRAMES) return;
  m.slowCount = 0;
  if (!m.capped) m.capped = true;
  else mascotHome(m);
}

/// Back into the notch at once (the watchdog, a reset).
export function mascotHome(m) {
  if (!isMascot(m)) return;
  m.sim = null;
  m.held = false;
}

/// A snapshot for tests and the bench (never used by the renderer).
export function inspectMascot(m) {
  if (!mascotActive(m)) return { active: false, faulted: isMascot(m) && m.faulted, state: null, behaviour: null };
  const w = m.sim.walker;
  return {
    active: true,
    faulted: false,
    state: w.state,
    behaviour: w.beh ? w.beh.type : null,
    x: w.x,
    y: w.y,
    rot: w.rot,
    scale: w.scale,
    pk: w.pk,
    shk: w.shk,
    grow: w.grow,
    armGrow: w.armGrow,
    held: m.held,
    mood: m.sim.mood,
    eyeMode: m.sim.walkEye,
    dots: m.plan.dots,
    dropped: m.plan.dropped + m.rec.dropped,
    frames: m.frames,
    skipped: m.skipped,
    simT: m.simT,
    keepOut: m.keepOut.map((r) => ({ x: r.x, y: r.y, w: r.w, h: r.h, kind: r.kind })),
  };
}

/// Test and bench seam: the live walker (never used by the renderer or the QML).
export function mascotWalker(m) {
  return mascotActive(m) ? m.sim.walker : null;
}
