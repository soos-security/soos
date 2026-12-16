// The eye model of the padlock companion (GitHub #840): the part of the reference mockup's
// `EyeSim` (AI/reference/lock_eyes_mascot_v27.html) that the companion's eyes need while it is
// out of the notch: the mood reactions, the gaze, blinks and lids, the eye springs, the shape of
// each eye (`eyes`) and the per-dot classifier the padlock body maps onto (`classifyMapped`,
// `classifyEye`). Ported line by line with the mockup's constants and timings, the giant's
// lines of `update` and `eyes` included (the giant wall itself is core/giant.mjs, a subclass).
// Left out: the band's own drawing, its scan effects, the notch paw swipe (core/swipe.mjs), the
// pokes (the band of PR A handles them) and the DOM.
//
// Edits against the mockup: `Math.random()` is `RND()` (a seeded stream set per step with
// `setRandom`), `performance.now()` is the injected `now`, the mockup's global `G` (reduced
// motion, the pretend time, the wrong-password streak) is `this.G`, filled by mascot.mjs from
// the lock screen's state, and the companion never runs with reduced motion (the band never
// falls off then, Docs/LOCKSCREEN_WIDGET.md section 14.4).

export const LIT = "#ffffff";
export const RED = "#ff5c5c";
export const PINK = "#ff5b88";
export const DIM = "rgba(255,255,255,0.09)";
export const PILL = "#111113";
// Dot classes (mockup values).
export const OFF = 0;
export const ON = 1;
export const HEART = 2;
export const EYE_DARK = 5;
export const HALO_DIM = 6;

// The seeded stream behind every random draw of the companion (mascot.mjs sets it before each
// step; a fixed fallback keeps a direct call deterministic).
let random = null;
let fallbackState = 0x2545f491;
function fallback() {
  fallbackState = (fallbackState + 0x6d2b79f5) >>> 0;
  let t = Math.imul(fallbackState ^ (fallbackState >>> 15), 1 | fallbackState);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}
export function setRandom(fn) {
  random = typeof fn === "function" ? fn : null;
}
export function RND() {
  const v = random !== null ? random() : fallback();
  return v >= 0 && v < 1 ? v : 0;
}

export const clamp = (v, a, b) => Math.max(a, Math.min(b, v));
export const ease = (t) => { t = clamp(t, 0, 1); return t * t * (3 - 2 * t); };
export const lerp = (a, b, t) => a + (b - a) * t;
export const rand = (a, b) => a + RND() * (b - a);
export const approach = (cur, target, k, dt) => cur + (target - cur) * (1 - Math.exp(-k * dt));
export const segDist = (px, py, ax, ay, bx, by) => {
  const vx = bx - ax, vy = by - ay, t = clamp(((px - ax) * vx + (py - ay) * vy) / (vx * vx + vy * vy || 1), 0, 1);
  return Math.hypot(px - ax - vx * t, py - ay - vy * t);
};

export function inHeart(dx, dy, s) {
  const u = dx / (s * 1.05), v = -dy / (s * 1.05) + 0.15;
  const a = u * u + v * v - 1;
  return a * a * a - u * u * v * v * v <= 0;
}

// A fixed screen rectangle standing in for a DOM element (the clock, the password field, the
// screen) so the mockup's `uiRect` runs unchanged.
export function rectElement(r) {
  const box = { left: r.x, top: r.y, width: r.w, height: r.h };
  return { getBoundingClientRect: () => box };
}

export class MascotSim {
  // opts: W, H (the band), sW, sH (the surface), cols (dot density), now, G ({ reduced, time,
  // badStreak }).
  constructor(opts) {
    const now = opts.now;
    this.G = { reduced: false, time: "now", badStreak: 0 };
    this.now = now;
    this.W = opts.W; this.H = opts.H; this.step = 1; this.dotR = 1;
    this.sW = opts.sW; this.sH = opts.sH; this.bandTop = 0;
    this.screen = rectElement({ x: 0, y: 0, w: this.sW, h: this.sH });
    this.clockEl = null; this.fieldEl = null; this.wctx = null;
    this.gx = 0; this.gy = 0; this.tgx = 0; this.tgy = 0; this.pgx = 0; this.pgy = 0;
    this.s = { lid: 0, slant: 0, happy: 0, pupil: 1, cross: 0, derp: 0, widen: 1, sink: 0 };
    this.body = [{ x: 0, y: 0, vx: 0, vy: 0 }, { x: 0, y: 0, vx: 0, vy: 0 }];
    this.stretch = 0; this.shake = 0; this.jit = { x: 0, y: 0 };
    this.mood = "idle"; this.moodStart = 0;
    this.expr = null; this.exprStart = 0; this.exprUntil = 0;
    this.nextSaccade = 0; this.nextBlink = now + rand(800, 2500); this.blinkStart = -1e9; this.queuedBlink = 0;
    this.nextYawn = 0; this.nextOrbit = 0; this.nextZ = 0; this.zz = []; this.blink = 0;
    this.walker = null; this.walkEye = null; this.walkEyeMode = null; this.walkEyeStart = 0; this.walkNow = null;
    this.pointer = null; this.followUntil = 0; this.lastInteract = now; this.pokes = [];
    this.pointerScreen = null; this.pointerOut = null; this.pointerBack = 0; this.ptrHist = []; this.minuteTick = 0;
    this.uL = 0; this.uR = 0;
    this.giant = null; this.gNow = null;
    this.resize(opts.cols);
  }
  // The mockup's resize(), without the band's dot list: the pitch, the dot radius and the scale
  // unit of the companion.
  resize(cols) {
    const step = this.W / cols, rows = Math.max(3, Math.round(this.H / step)), dy = this.H / rows;
    this.step = step; this.dotR = Math.min(step, dy) * 0.4;
    this.U = this.W * 0.3;
  }
  wake(now) {
    this.lastInteract = now;
    if (this.mood === "sleep") {
      this.setMood("idle", now);
      this.blinkStart = now; this.queuedBlink = now + 300;
      this.kick(0, -0.06);
    }
  }
  kick(fx, fy) {
    if (this.G.reduced) return;
    for (const b of this.body) { b.vx += fx * this.W * 6; b.vy += fy * this.H * 6; }
  }
  setMood(m, now) {
    this.mood = m; this.moodStart = now;
    if (m !== "idle") this.expr = null;
    if (m === "alarm") this.nextSaccade = now;
    if (m === "ok") this.kick(0, -0.12);
    if (m === "sleep") this.zz = [];
  }
  startExpr(name, now, dur) {
    if (this.mood === "sleep") this.setMood("idle", now);
    this.expr = name; this.exprStart = now; this.exprUntil = now + dur;
  }
  endWalk() {
    if (!this.walker) return;
    this.walker = null; this.walkEye = null; this.walkEyeMode = null; this.walkNow = null;
    this.kick(0, -0.1);
  }

  update(now, dt) {
    const G = this.G, rm = G.reduced, night = G.time === "night", H = this.H;
    let lidBase = night ? 0.38 : 0, slant = 0, happy = 0, pupil = 1, cross = 0, derp = 0, widen = 1, winkR = 0, sink = 0;
    let shake = 0, hop = 0;
    const t = now - this.moodStart;
    if (this.walker) this.lastInteract = now;

    if (this.mood === "idle" && now - this.lastInteract > (night ? 8000 : 20000)) this.setMood("sleep", now);
    if (G.time === "pi" && this.mood === "idle" && now >= this.nextOrbit) {
      this.startExpr("orbit", now, 1700); this.nextOrbit = now + 15000;
    }

    switch (this.mood) {
      case "idle":
        if (now >= this.nextSaccade && !this.expr && !this.walker) {
          const r = RND();
          if (r < 0.14) { this.tgx = 0; this.tgy = 0.65; }
          else if (r < 0.17) this.startExpr("derp", now, 1300);
          else { this.tgx = rand(-1, 1); this.tgy = rand(-0.6, 0.6); }
          this.nextSaccade = now + (night ? 2600 : 900) + RND() * (night ? 4000 : 2800);
        }
        if (night && now >= this.nextYawn && !this.expr && !this.walker) {
          if (this.nextYawn) this.startExpr("yawn", now, 1400);
          this.nextYawn = now + rand(6000, 10000);
        }
        break;
      case "scan":
        this.tgx = rm ? 0 : Math.sin(now / 700) * 0.1; this.tgy = 0;
        pupil = rm ? 1.3 : 1.3 + 0.1 * Math.sin(now / 240);
        break;
      case "ok":
        happy = ease(t / 260);
        hop = rm ? 0 : Math.sin(Math.PI * clamp(t / 420, 0, 1));
        if (t > 900 && t < 1400) winkR = Math.sin(((t - 900) / 500) * Math.PI);
        this.tgx = 0; this.tgy = -0.1;
        if (t > 2600) this.setMood("idle", now);
        break;
      case "bad":
        if (G.badStreak >= 3) {
          const p = ease((t - 150) / 1300), a = Math.PI * (1 - p);
          this.tgx = Math.cos(a) * 0.95; this.tgy = -Math.sin(a) * 0.95; lidBase = Math.max(lidBase, 0.34);
          if (t > 2200) this.setMood("idle", now);
        } else {
          slant = 1;
          if (t < 380) { this.tgx = 0; this.tgy = 0.75; }
          else if (t < 1300) {
            this.tgy = 0.35;
            const w = Math.sin(((t - 380) / 920) * Math.PI * 6) * (1 - (t - 380) / 1100);
            this.tgx = rm ? 0 : w * 0.8; shake = rm ? 0 : w;
          } else { this.tgx = 0; this.tgy = 0.2; }
          if (t > 1900) this.setMood("idle", now);
        }
        break;
      case "alarm":
        pupil = 0.6; widen = 1.12;
        if (now >= this.nextSaccade) {
          this.tgx = rm ? 0 : rand(-1, 1); this.tgy = rm ? 0 : rand(-0.7, 0.7);
          this.jit = rm ? { x: 0, y: 0 } : { x: rand(-1, 1), y: rand(-1, 1) };
          this.nextSaccade = now + rand(220, 600);
        }
        break;
      case "sleep":
        lidBase = 1; sink = 1; this.tgy = 0.3; this.tgx *= 0.98;
        if (now >= this.nextZ) { this.zz.push({ born: now }); this.nextZ = now + 1000; }
        break;
    }

    if (this.expr && now > this.exprUntil) this.expr = null;
    if (this.expr) {
      const et = now - this.exprStart, d = this.exprUntil - this.exprStart;
      switch (this.expr) {
        case "cross": cross = 1; lidBase = Math.max(lidBase, 0.15); break;
        case "derp": derp = Math.min(ease(et / 200), ease((d - et) / 200)); break;
        case "yawn": lidBase = Math.max(lidBase, 0.88 * Math.sin(Math.PI * clamp(et / d, 0, 1))); break;
        case "orbit": { const a = (et / d) * Math.PI * 2 - Math.PI / 2; this.tgx = Math.cos(a) * 0.95; this.tgy = Math.sin(a) * 0.9; break; }
        case "squeeze": shake = rm ? 0 : Math.sin(et / 28) * 0.12; break;
      }
    }

    const gd = this.giant ? this.giantState(now) : null;
    if (gd) this.lastInteract = now;
    const w = this.walker && !gd ? this.walker.update(now, dt) : null;
    if (this.walker && this.walker.done) this.endWalk();
    if (w && this.walker) {
      this.tgx = w.gx; this.tgy = w.gy; happy = Math.max(happy, w.happy); slant = Math.max(slant, w.slant);
      if (w.widen > 1) { widen = w.widen; pupil = 0.72; }
      if (w.lid) lidBase = Math.max(lidBase, w.lid);
      if (w.mode !== this.walkEyeMode) { this.walkEyeMode = w.mode; this.walkEyeStart = now; }
      this.walkEye = w.mode; this.walkNow = w;
    } else { this.walkNow = null; this.walkEye = null; }

    if (gd) {
      if (gd.gx !== null) this.tgx = gd.gx;
      if (gd.gy !== null) this.tgy = gd.gy;
      slant = Math.max(slant, gd.slant); happy = Math.max(happy, gd.happy); cross = Math.max(cross, gd.cross || 0);
      if (gd.widen > 1) { widen = gd.widen; pupil = 0.82; }
      lidBase = Math.max(lidBase, gd.lid); winkR = Math.max(winkR, gd.wink);
    }
    if (!w && !gd && this.pointer && now < this.followUntil && (this.mood === "idle" || this.mood === "scan") && (!this.expr || this.expr === "cross")) {
      this.tgx = this.pointer.gx; this.tgy = this.pointer.gy;
    }

    this.pgx = this.gx; this.pgy = this.gy;
    const kg = rm ? 5 : (this.mood === "alarm" ? 26 : 18);
    this.gx = approach(this.gx, this.tgx, kg, dt);
    this.gy = approach(this.gy, this.tgy, kg, dt);
    const s = this.s, k = rm ? 5 : 12;
    s.lid = approach(s.lid, lidBase, this.mood === "sleep" ? 1.2 : (rm ? 4 : 10), dt);
    s.slant = approach(s.slant, slant, k, dt);
    s.happy = approach(s.happy, happy, k * 1.5, dt);
    s.pupil = approach(s.pupil, pupil, k * 0.6, dt);
    s.cross = approach(s.cross, cross, k, dt);
    s.derp = approach(s.derp, derp, k, dt);
    s.widen = approach(s.widen, widen, k * 0.6, dt);
    s.sink = approach(s.sink, sink, this.mood === "sleep" ? 1.5 : 6, dt);
    this.shake = shake;

    if (this.mood !== "sleep" && this.mood !== "ok" && now >= this.nextBlink) {
      this.blinkStart = now; this.nextBlink = now + rand(1800, 6000);
      if (RND() < 0.15) this.queuedBlink = now + 280;
    }
    if (this.queuedBlink && now >= this.queuedBlink) { this.blinkStart = now; this.queuedBlink = 0; }
    const p = (now - this.blinkStart) / (rm ? 420 : 190);
    this.blink = p >= 0 && p < 1 ? Math.sin(p * Math.PI) : 0;
    this.uL = Math.max(s.lid, this.blink);
    this.uR = Math.max(s.lid, this.blink, winkR);

    const speed = Math.hypot(this.gx - this.pgx, this.gy - this.pgy) / Math.max(dt, 1e-3);
    this.stretch = approach(this.stretch, rm || this.giant ? 0 : clamp(speed * 0.045, 0, 0.28), 14, dt);
    const breathe = rm ? 0 : Math.sin(now / 1100) * H * 0.018;
    const jitter = this.mood === "alarm" && !rm ? 1 : 0;
    this.body.forEach((b, i) => {
      const side = i === 0 ? -1 : 1;
      const tx = this.gx * H * 0.22 + this.shake * H * 0.3 - side * s.cross * H * 0.16 + side * s.derp * H * 0.12 + jitter * this.jit.x * H * 0.05;
      const ty = this.gy * H * 0.08 + breathe + s.sink * H * 0.07 - hop * H * 0.1 + jitter * this.jit.y * H * 0.02;
      // Giant: critically damped, so the eyes glide to a stop without any rebound.
      const K = rm ? 40 : this.giant ? 70 : (i === 0 ? 150 : 120), C = rm ? 26 : this.giant ? 2 * Math.sqrt(70) : 12, h = Math.min(dt, 0.04);
      b.vx += (K * (tx - b.x) - C * b.vx) * h;
      b.vy += (K * (ty - b.y) - C * b.vy) * h;
      b.x += b.vx * h; b.y += b.vy * h;
    });
    this.zz = this.zz.filter((z) => now - z.born < 2400);
  }

  eyes(now) {
    const G = this.G, W = this.W, H = this.H, s = this.s;
    const dirX = this.gx - this.pgx, dirY = this.gy - this.pgy;
    const horiz = Math.abs(dirX) >= Math.abs(dirY);
    const ex0 = this.walkEye || this.expr, et = now - (this.walkEye ? this.walkEyeStart : this.exprStart);
    return [-1, 1].map((side, i) => {
      const b = this.body[i];
      // Perspective only enlarges the near eye a little; the far eye never shrinks.
      const par = G.reduced || this.giant ? 1 : 1 + 0.06 * Math.max(0, this.gx * side);
      let sx = s.widen * par, sy = s.widen * par;
      if (horiz) { sx *= 1 + this.stretch; sy *= 1 - this.stretch * 0.5; }
      else { sy *= 1 + this.stretch * 0.7; sx *= 1 - this.stretch * 0.15; }
      sy *= 1 - 0.14 * this.blink; sx *= 1 + 0.06 * this.blink;
      sy *= 1 - 0.18 * s.sink;
      let rot = -side * 0.16 * s.slant + side * 0.22 * s.derp + side * 0.08 * s.happy;
      if (ex0 === "jelly" && !G.reduced) {
        const amp = Math.exp(-et / 260), wob = Math.cos(et / 38 + (i ? 0.6 : 0));
        sy *= 1 - 0.5 * amp * wob; sx *= 1 + 0.32 * amp * wob;
      }
      let ex = clamp(this.gx - side * s.cross * 0.85 + side * s.derp * 0.9, -1, 1), ey = clamp(this.gy, -1, 1);
      if (ex0 === "dizzy") {
        const a = (et / 260) * (i ? -1 : 1) * (G.reduced ? 0.3 : 1);
        const r = 0.85 * Math.min(1, et / 300);
        ex = Math.cos(a) * r; ey = Math.sin(a) * r;
        if (!G.reduced) rot += side * 0.14 * Math.sin(et / 110);
      }
      const rx = Math.min(H * 0.17 * Math.max(sx, 0.95), H * 0.2), ry = Math.min(H * 0.27 * sy, H * 0.31);
      // The pupil never grows past ~60 % of the eye's width, so a lit rim always frames it.
      const pr = Math.min(H * 0.17 * 0.44 * s.pupil * par, rx * 0.55);
      return {
        side, cx: W / 2 + side * H * 0.62 + clamp(b.x, -H * 0.35, H * 0.35), cy: H * 0.46 + clamp(b.y, -H * 0.05, H * 0.05),
        rx, ry, rot, cos: Math.cos(-rot), sin: Math.sin(-rot), pr,
        ppx: ex * Math.max(0, rx - pr - this.step * 1.1), ppy: ey * Math.max(0, ry - pr - this.step * 1.1),
        u: i === 0 ? this.uL : this.uR, slant: s.slant, happy: s.happy,
      };
    });
  }
  // Eye classification for a dot of another surface (the padlock body). M maps each eye on its own:
  // rest[i] is where eye i sits at rest on that surface, kx/ky its scale against the module, mx/my how far its gaze
  // drift moves it. With a uniform scale this is exactly the module's own classify().
  classifyMapped(x, y, eyes, M) {
    let near = false;
    for (let i = 0; i < eyes.length; i++) {
      const e = eyes[i], rx = this.W / 2 + e.side * this.H * 0.62, ry = this.H * 0.46;
      const ecx = M.rest[i][0] + (e.cx - rx) * M.mx, ecy = M.rest[i][1] + (e.cy - ry) * M.my;
      const r = this.classifyEye(e.cx + (x - ecx) / M.kx, e.cy + (y - ecy) / M.ky, e);
      if (r === HALO_DIM) near = true;
      else if (r !== OFF) return r;
    }
    return near ? HALO_DIM : OFF;
  }
  classifyEye(x, y, e) {
    const dx = x - e.cx, dy = y - e.cy;
    const lx = dx * e.cos - dy * e.sin, ly = dx * e.sin + dy * e.cos;
    const nx = lx / e.rx, ny = ly / e.ry;
    if ((this.walkEye || this.expr) === "squeeze") {
      const ax = e.side * 0.75 * e.rx, px = -e.side * 0.6 * e.rx, th = Math.max(this.dotR * 1.5, e.rx * 0.2);
      const d = Math.min(segDist(lx, ly, ax, -0.7 * e.ry, px, 0), segDist(lx, ly, px, 0, ax, 0.7 * e.ry));
      if (d < th) return ON;
      return nx * nx + ny * ny < 1.7 ? HALO_DIM : OFF;
    }
    const ax = Math.abs(lx), ay = Math.abs(ly), straight = Math.max(0, e.ry - e.rx);
    let inside;
    if (ay <= straight) inside = ax <= e.rx;
    else { const cy = ay - straight; inside = ax * ax + cy * cy <= e.rx * e.rx; }
    if (!inside) return nx * nx + ny * ny < 1.9 ? HALO_DIM : OFF;
    const tIn = (1 - e.side * nx) / 2;
    const lidNy = -1 + 2 * e.u + e.slant * (0.6 * tIn - 0.12) * 2;
    if (ny < lidNy) return EYE_DARK;
    if (e.happy > 0.01) {
      const c = 2.3 - 1.25 * e.happy, hx = nx / 1.35, hy = (ny - c) / 1.2;
      if (hx * hx + hy * hy <= 1) return EYE_DARK;
    }
    const pdx = lx - e.ppx, pdy = ly - e.ppy;
    if (this.G.time === "val") return inHeart(pdx, pdy, e.pr) ? HEART : ON;
    return pdx * pdx + pdy * pdy <= e.pr * e.pr ? EYE_DARK : ON;
  }
}
