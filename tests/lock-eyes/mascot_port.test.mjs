// The padlock companion ported from the reference mockup and its GPU dot renderer (GitHub #840,
// Docs/LOCKSCREEN_WIDGET.md section 14.7, walkthrough 425):
//
// - the recording canvas turns the mockup's calls into dot records (transform, alpha, colour);
// - the faster rasterisers draw the same dots as the mockup's own, frame after frame;
// - the library: the brain reaches the mockup's behaviours, props and soos reactions;
// - determinism with a seed, no throw and no fault under fuzzed steps and inputs;
// - bounds and keep-out: no dot on a keep-out rectangle, the plate cut around it, the floor
//   left within 3 s; the pools stay under their caps;
// - the owner's rulings on sampled frames: the arm rule (hands outside the body in everyday
//   poses) and at most two limbs on the floor.

import { test } from "node:test";
import assert from "node:assert/strict";
import * as Core from "../../packaging/quickshell/SoosLockEyes/core/index.mjs";
import { createRecorder, newPath } from "../../packaging/quickshell/SoosLockEyes/core/mascot_canvas.mjs";
import { planFrame, createPlanState, POOLS, REC, M_HIDE, cutPlate } from "../../packaging/quickshell/SoosLockEyes/core/mascot_plan.mjs";
import { discPng } from "../../packaging/quickshell/SoosLockEyes/core/mascot_texture.mjs";

const SW = 1600;
const SH = 1000;
const BAND_W = Math.max(280, Math.min(960, SW * 0.44));
const BAND_H = BAND_W / 7.6;
const FIELD = { x: 600, y: 780, w: 400, h: 44, kind: "field" };
const CLOCK = { x: 560, y: 300, w: 480, h: 130, kind: "clock" };

function make(seed, extra) {
  const m = Core.createMascot(Object.assign({ seed, density: 124, bandW: BAND_W, bandH: BAND_H, surfaceW: SW, surfaceH: SH }, extra || {}));
  assert.equal(Core.mascotStart(m, null, 0), true);
  return m;
}

/// Runs `m` from `t0` to `t1` by `step` ms; `input(t)` gives each step's input; `each(t)` sees
/// every step. Returns the last time.
function run(m, t0, t1, step, input, each) {
  let t = t0;
  for (; t <= t1; t += step) {
    Core.mascotTick(m, t, input ? input(t) : { keepOut: [FIELD, CLOCK] });
    if (each) each(t);
    if (!Core.mascotActive(m)) break;
  }
  return t;
}

/// Screen-space dot sets of a recorded frame, by kind: lit (opaque white or red), glow
/// (translucent white glows over lit dots), dim (the body's 0.09 dots) and others.
function screenSets(fr) {
  const out = { lit: new Set(), dim: new Set(), glow: new Set(), pink: new Set(), other: new Set() };
  for (const g of fr.groups) {
    const m = g.m;
    for (let i = 0; i < g.n; i++) {
      const lx = g.xy[i * 3];
      const ly = g.xy[i * 3 + 1];
      const x = m[0] * lx + m[2] * ly + m[4];
      const y = m[1] * lx + m[3] * ly + m[5];
      const key = Math.round(x * 50) + "," + Math.round(y * 50) + "," + Math.round(g.xy[i * 3 + 2] * 50);
      const [r, gg, b] = g.rgb;
      let set = out.other;
      if (g.alpha >= 0.999 && r === 255 && gg === 255 && b === 255) set = out.lit;
      else if (g.alpha >= 0.999 && r === 255 && gg === 92) set = out.lit;
      else if (g.alpha >= 0.999 && gg === 91) set = out.pink;
      else if (Math.abs(g.alpha - 0.09) < 1e-9) set = out.dim;
      else if (g.alpha < 0.999) set = out.glow;
      set.add(key + "|" + g.alpha.toFixed(3));
    }
  }
  return out;
}

function eqSet(a, b, what) {
  const missing = [...a].filter((k) => !b.has(k));
  const extra = [...b].filter((k) => !a.has(k));
  assert.ok(missing.length === 0 && extra.length === 0, `${what}: ${missing.length} missing (${missing.slice(0, 3)}), ${extra.length} extra (${extra.slice(0, 3)})`);
}

// ---------------------------------------------------------------------------------------------
// The recording canvas.
// ---------------------------------------------------------------------------------------------

test("T-PORT-SHIM: arcs become dot records with the transform, the fill colour and both alphas", () => {
  const rec = createRecorder();
  const ctx = rec.ctx;
  ctx.clearRect(0, 0, SW, SH);
  ctx.save();
  ctx.translate(10, 20);
  ctx.rotate(Math.PI / 2);
  ctx.globalAlpha = 0.5;
  ctx.fillStyle = "rgba(255,255,255,0.5)";
  ctx.beginPath();
  ctx.moveTo(5, 0);
  ctx.arc(3, 0, 2, 0, Math.PI * 2);
  ctx.fill();
  ctx.restore();
  const p = newPath();
  p.moveTo(1, 1);
  p.arc(1, 1, 0.5, 0, Math.PI * 2);
  p.arc(4, 1, 0.5, 0, Math.PI * 2);
  ctx.fillStyle = "#ff5c5c";
  ctx.fill(p);
  ctx.glyph("z", 7, 9);
  const fr = rec.frame;
  assert.equal(fr.groups.length, 2);
  const g = fr.groups[0];
  assert.equal(g.n, 1);
  assert.deepEqual([...g.xy], [3, 0, 2]);
  assert.ok(Math.abs(g.alpha - 0.25) < 1e-12, "fill alpha x globalAlpha");
  const x = g.m[0] * 3 + g.m[2] * 0 + g.m[4];
  const y = g.m[1] * 3 + g.m[3] * 0 + g.m[5];
  assert.ok(Math.abs(x - 10) < 1e-9 && Math.abs(y - 23) < 1e-9, `rotated then translated: ${x}, ${y}`);
  assert.deepEqual(fr.groups[1].rgb, [255, 92, 92]);
  assert.equal(fr.groups[1].alpha, 1, "restore() brought globalAlpha back");
  assert.equal(fr.groups[1].n, 2);
  assert.equal(fr.texts.length, 1);
  assert.deepEqual([fr.texts[0].x, fr.texts[0].y], [7, 9]);
  // A polygon fill and stroke become polygon records.
  ctx.beginPath();
  ctx.moveTo(0, 0);
  ctx.lineTo(10, 0);
  ctx.lineTo(10, 10);
  ctx.closePath();
  ctx.fillStyle = "#111113";
  ctx.fill();
  ctx.strokeStyle = "rgba(255,255,255,0.1)";
  ctx.stroke();
  assert.equal(fr.polys.length, 2);
  assert.deepEqual(fr.polys[0].pts, [0, 0, 10, 0, 10, 10]);
  assert.equal(fr.polys[1].stroke, true);
  assert.ok(Math.abs(fr.polys[1].alpha - 0.1) < 1e-12);
  // clearRect starts a new frame.
  ctx.clearRect(0, 0, SW, SH);
  assert.equal(rec.frame.groups.length, 0);
});

test("T-PORT-SHIM: the planner places body dots in the body frame and keeps unchanged dots untouched", () => {
  const rec = createRecorder();
  const ctx = rec.ctx;
  const draw = (cx) => {
    ctx.clearRect(0, 0, SW, SH);
    ctx.anchor(cx - 50, 400);
    ctx.fillStyle = "#ffffff";
    ctx.beginPath();
    ctx.arc(cx - 40, 410, 1, 0, Math.PI * 2);
    ctx.fill();
    ctx.save();
    ctx.translate(cx, 500);
    ctx.rotate(0.3);
    ctx.beginPath();
    ctx.moveTo(-20, -20);
    ctx.lineTo(20, -20);
    ctx.lineTo(20, 20);
    ctx.lineTo(-20, 20);
    ctx.fillStyle = "#111113";
    ctx.fill();
    ctx.fillStyle = "rgba(255,255,255,0.09)";
    ctx.beginPath();
    for (let i = 0; i < 5; i++) ctx.arc(-10 + i * 5, 0, 1, 0, Math.PI * 2);
    ctx.fill();
    ctx.restore();
  };
  const st = createPlanState();
  draw(300);
  planFrame(st, rec.frame, []);
  assert.ok(Math.abs(st.body.x - 300) < 1e-9 && Math.abs(st.body.y - 500) < 1e-9);
  assert.ok(Math.abs(st.body.rot - (0.3 * 180) / Math.PI) < 1e-9);
  const body = st.pools.find((p) => p.def.name === "bodyWhite");
  assert.equal(body.count, 5);
  assert.ok(body.nChanges === 5, "first frame shows them");
  // The walker moves: the frames move, no dot changes.
  draw(340);
  planFrame(st, rec.frame, []);
  for (const P of st.pools) assert.equal(P.nChanges, 0, `${P.def.name} unchanged`);
  assert.ok(Math.abs(st.back.x - 290) < 1e-9);
  // A keep-out rectangle over the body hides its dots and cuts the plate.
  draw(340);
  planFrame(st, rec.frame, [{ x: 330, y: 480, w: 30, h: 40 }]);
  assert.ok(body.count < 5);
  assert.ok(st.plate.pieces.length > 1 || st.plate.pieces[0].length !== 8, "the plate is cut");
});

test("T-PORT-SHIM: the plate cut leaves no plate inside a rectangle", () => {
  const sq = [-20, -20, 20, -20, 20, 20, -20, 20];
  const quad = [0, -5, 30, -5, 30, 5, 0, 5];
  const pieces = cutPlate(sq, [quad]);
  assert.ok(pieces.length >= 2);
  const inside = (x, y, poly) => {
    let c = false;
    for (let i = 0, j = poly.length / 2 - 1; i < poly.length / 2; j = i++) {
      const xi = poly[i * 2], yi = poly[i * 2 + 1], xj = poly[j * 2], yj = poly[j * 2 + 1];
      if (yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) c = !c;
    }
    return c;
  };
  for (let x = -19.5; x < 20; x += 1) {
    for (let y = -19.5; y < 20; y += 1) {
      const inQuad = x > 0 && y > -5 && y < 5;
      const covered = pieces.some((p) => inside(x, y, p));
      assert.equal(covered, !inQuad, `(${x}, ${y})`);
    }
  }
});

test("T-PORT-TEXTURE: the dot texture is a valid PNG of an antialiased disc", () => {
  const png = discPng(255, 255, 255, 32);
  assert.deepEqual([...png.slice(0, 8)], [137, 80, 78, 71, 13, 10, 26, 10]);
  const url = Core.dotTextures().white;
  assert.ok(url.startsWith("data:image/png;base64,"));
  assert.ok(url.length < 8000, `small: ${url.length}`);
});

// ---------------------------------------------------------------------------------------------
// The faster rasterisers draw the mockup's dots.
// ---------------------------------------------------------------------------------------------

test("T-PORT-FAST: the faster rasterisers record the mockup's own dots, frame after frame", () => {
  for (const seed of [3, 11]) {
    const fast = make(seed);
    const slow = make(seed);
    slow.sim.slowDraw = true;
    let frames = 0;
    const input = (t) => ({ keepOut: [FIELD, CLOCK], band: { mood: t > 30000 && t < 34000 ? "ok" : t > 40000 && t < 44000 ? "alarm" : "idle", badStreak: 0 } });
    for (let t = 0; t <= 60000; t += 33) {
      Core.mascotTick(fast, t, input(t));
      Core.mascotTick(slow, t, input(t));
      if (!Core.mascotActive(fast)) break;
      assert.equal(Core.inspectMascot(fast).behaviour, Core.inspectMascot(slow).behaviour, `same brain at ${t}`);
      if (t % 330 !== 0) continue;
      const a = screenSets(slow.rec.frame);
      const b = screenSets(fast.rec.frame);
      eqSet(a.lit, b.lit, `seed ${seed} lit at ${t}`);
      eqSet(a.glow, b.glow, `seed ${seed} glows at ${t}`);
      eqSet(a.pink, b.pink, `seed ${seed} pink at ${t}`);
      eqSet(a.other, b.other, `seed ${seed} others at ${t}`);
      // The faster body draws every dim dot, lit cells included, under the opaque lit dot.
      const litXY = new Set([...a.lit, ...a.pink].map((k) => k.split(",").slice(0, 2).join(",")));
      for (const k of a.dim) assert.ok(b.dim.has(k), `seed ${seed} dim ${k} at ${t}`);
      for (const k of b.dim) if (!a.dim.has(k)) assert.ok(litXY.has(k.split(",").slice(0, 2).join(",")), `seed ${seed}: extra dim ${k} not under a lit dot at ${t}`);
      frames++;
    }
    assert.ok(frames > 80, `compared ${frames} frames`);
  }
});

// ---------------------------------------------------------------------------------------------
// The library.
// ---------------------------------------------------------------------------------------------

test("T-PORT-LIBRARY: the brain plays the mockup's library, its props and its soos reactions", () => {
  const seen = new Set();
  const props = new Set();
  const states = new Set();
  for (const seed of [1, 2, 3, 4, 5, 6]) {
    const m = make(seed);
    run(m, 0, 240000, 33, () => ({ keepOut: [FIELD, CLOCK] }), () => {
      const w = Core.mascotWalker(m);
      if (w === null) return;
      states.add(w.state);
      if (w.state === "ground" && w.beh) {
        seen.add(w.beh.type + (w.beh.type === "walk" && w.beh.style ? ":" + w.beh.style : ""));
        if (w.beh.type === "prop") props.add(w.beh.prop);
      }
    });
  }
  for (const s of ["wobble", "fall", "impact", "stunned", "grow", "ground"]) assert.ok(states.has(s), `state ${s}`);
  for (const b of ["stand", "walk", "sit", "look", "scratch", "kick", "prop", "think", "music", "stretch", "clap", "cross"]) {
    assert.ok(seen.has(b), `behaviour ${b} played (seen: ${[...seen].sort().join(" ")})`);
  }
  assert.ok(seen.size >= 28, `at least 28 behaviours, got ${seen.size}: ${[...seen].sort().join(" ")}`);
  assert.ok(props.size >= 10, `at least 10 props, got ${[...props].sort().join(" ")}`);
  // The soos states reach it through the band's mood.
  const reacts = { scan: "lookUp", ok: "cheer", alarm: "panicStart" };
  for (const [mood, beh] of Object.entries(reacts)) {
    const m = make(9);
    let t = run(m, 0, 12000, 33);
    let got = null;
    run(m, t + 33, t + 1500, 33, () => ({ keepOut: [FIELD], band: { mood, badStreak: 0 } }), () => {
      const w = Core.mascotWalker(m);
      if (got === null && w && w.beh) got = w.beh.type;
      if (w && w.beh && w.beh.type === beh) got = beh;
      // The alarm's panic starts with a jolt, then runs around (the mockup's panicStart).
      if (w && w.beh && beh === "panicStart" && w.beh.type === "walk" && w.beh.style === "panic") got = beh;
    });
    assert.equal(got, beh, `${mood} -> ${beh}`);
  }
  const m = make(9);
  const t = run(m, 0, 12000, 33);
  let bad = null;
  run(m, t + 33, t + 600, 33, () => ({ keepOut: [FIELD], band: { mood: "bad", badStreak: 1 } }), () => {
    const w = Core.mascotWalker(m);
    if (w && w.beh && (w.beh.type === "facepalm" || w.beh.type === "grumpy")) bad = w.beh.type;
  });
  assert.ok(bad !== null, "a wrong password: facepalm or grumpy");
});

test("T-PORT-HOME: dropped near the top it flies home, and the band takes over", () => {
  const m = make(4);
  let t = run(m, 0, 14000, 33);
  const w = Core.mascotWalker(m);
  assert.ok(w !== null && w.state === "ground");
  const evs = [
    { type: "press", x: w.x, y: w.y, t },
    { type: "move", x: SW / 2, y: SH * 0.4, t: t + 100 },
  ];
  Core.mascotTick(m, t + 33, { events: evs.slice(0, 1) });
  Core.mascotTick(m, t + 66, { events: evs.slice(1) });
  for (let k = 0; k < 20; k++) Core.mascotTick(m, t + 99 + k * 33, { events: [{ type: "move", x: SW / 2, y: SH * 0.1, t }] });
  Core.mascotTick(m, t + 800, { events: [{ type: "release", x: SW / 2, y: SH * 0.1, t }] });
  assert.equal(Core.inspectMascot(m).state, "fly");
  let home = "";
  for (let k = 0; k < 200 && home !== "home"; k++) home = Core.mascotTick(m, t + 833 + k * 33, {});
  assert.equal(home, "home");
  assert.equal(Core.mascotActive(m), false);
  assert.equal(Core.mascotInterval(m), 0);
});

// ---------------------------------------------------------------------------------------------
// Determinism, robustness, bounds.
// ---------------------------------------------------------------------------------------------

function digest(m) {
  const P = Core.mascotFrame(m);
  if (P === null) return "none";
  let h = 0;
  for (const pool of P.pools) {
    for (let k = 0; k < pool.nChanges * REC; k++) h = (Math.imul(h, 31) + Math.round(pool.changes[k] * 1000)) | 0;
    h = (Math.imul(h, 31) + pool.count) | 0;
  }
  const i = Core.inspectMascot(m);
  return h + "|" + i.state + "|" + i.behaviour + "|" + i.x.toFixed(6) + "|" + i.y.toFixed(6);
}

test("T-PORT-DETERMINISM: the same seed and inputs give the same frames; another seed differs", () => {
  const a = make(21);
  const b = make(21);
  const c = make(22);
  const da = [];
  const db = [];
  const dc = [];
  const input = (t) => ({ keepOut: [FIELD], pointer: { x: 400 + (t % 900), y: 700 }, pointerInside: t % 7000 < 3000, wall: { month: 6, day: 3, hour: 14, minute: Math.floor(t / 60000) } });
  run(a, 0, 50000, 33, input, () => da.push(digest(a)));
  run(b, 0, 50000, 33, input, () => db.push(digest(b)));
  run(c, 0, 50000, 33, input, () => dc.push(digest(c)));
  assert.deepEqual(da, db);
  assert.notDeepEqual(da, dc);
});

test("T-PORT-FUZZ: fuzzed steps and inputs never throw, never fault, keep the walker on the surface", () => {
  let seed = 12345;
  const r = () => {
    seed = (Math.imul(seed, 1103515245) + 12345) >>> 0;
    return seed / 4294967296;
  };
  const odd = [NaN, Infinity, -Infinity, -50, 0, 1e9, undefined, null, "7"];
  for (let run_ = 0; run_ < 6; run_++) {
    const m = make(100 + run_);
    let t = 0;
    for (let k = 0; k < 2500; k++) {
      const pick = r();
      const step = pick < 0.03 ? odd[Math.floor(r() * odd.length)] : pick < 0.3 ? r() * 250 : 33;
      if (typeof step === "number" && Number.isFinite(step) && step > 0) t += step;
      const nowArg = typeof step === "number" && Number.isFinite(step) ? t : step;
      const w = Core.mascotWalker(m);
      const evs = [];
      if (w && r() < 0.05) {
        const types = ["press", "move", "release", "cancel"];
        for (let e = 0; e < 1 + Math.floor(r() * 4); e++) evs.push({ type: types[Math.floor(r() * 4)], x: r() < 0.5 ? w.x : r() * SW, y: r() < 0.5 ? w.y : r() * SH, t });
      }
      if (r() < 0.01) evs.push({ type: "press", x: NaN, y: 3 });
      const input = {
        events: evs,
        keepOut: r() < 0.05 ? [{ x: NaN }, null, { x: 1, y: 1, w: -3, h: 2 }] : [FIELD, CLOCK],
        pointer: r() < 0.3 ? { x: r() * SW, y: r() * SH } : null,
        pointerInside: r() < 0.5,
        band: r() < 0.02 ? { mood: ["scan", "ok", "bad", "alarm", "miss", "idle", "sleep", "intent"][Math.floor(r() * 8)], badStreak: Math.floor(r() * 4) } : null,
        wall: r() < 0.01 ? { month: 2, day: 14, hour: 3, minute: 14 } : { month: 6, day: 1, hour: 12, minute: 0 },
      };
      assert.doesNotThrow(() => Core.mascotTick(m, nowArg, input));
      assert.equal(Core.mascotFaulted(m), false, `run ${run_} step ${k}`);
      if (!Core.mascotActive(m)) break;
      const i = Core.inspectMascot(m);
      assert.ok(Number.isFinite(i.x) && Number.isFinite(i.y), `finite at step ${k}`);
      if (i.state === "ground") {
        assert.ok(i.x >= 0 && i.x <= SW && i.y >= 0 && i.y <= SH, `on the surface: ${i.x}, ${i.y} (${i.behaviour})`);
      }
    }
  }
});

test("T-PORT-KEEPOUT: no dot, glyph or plate is drawn on a keep-out rectangle, and the floor under one is left within 3 s", () => {
  // A low wide rectangle across the floor's left half and the field.
  const low = { x: 100, y: 880, w: 500, h: 60, kind: "" };
  const ko = [FIELD, CLOCK, low];
  for (const seed of [31, 32, 33]) {
    const m = make(seed);
    let blockedSince = null;
    let maxBlocked = 0;
    run(m, 0, 180000, 33, () => ({ keepOut: ko }), (t) => {
      const P = Core.mascotFrame(m);
      if (P === null) return;
      // Every shown dot, in screen coordinates.
      for (const pool of P.pools) {
        const shown = pool.shown;
        for (let s = 0; s < pool.high; s++) {
          if (shown[s] !== 1) continue;
          const size = pool.size[s];
          const ox = pool.ox + (pool.def.layer ? pool.rx : 0);
          const oy = pool.oy + (pool.def.layer ? pool.ry : 0);
          const lx = ox + pool.x[s] + size / 2;
          const ly = oy + pool.y[s] + size / 2;
          let x = lx + P.back.x;
          let y = ly + P.back.y;
          if (pool.def.frame === "body") {
            const a = (P.body.rot * Math.PI) / 180;
            x = P.body.x + Math.cos(a) * lx - Math.sin(a) * ly;
            y = P.body.y + Math.sin(a) * lx + Math.cos(a) * ly;
          }
          const r = (size / 2) * (15 / 16);
          for (const q of ko) {
            assert.ok(!(x + r > q.x + 1e-6 && x - r < q.x + q.w - 1e-6 && y + r > q.y + 1e-6 && y - r < q.y + q.h - 1e-6), `seed ${seed} ${pool.def.name} dot at ${x.toFixed(1)}, ${y.toFixed(1)} meets a keep-out rectangle at ${t}`);
          }
        }
      }
      for (const tx of P.texts) {
        const gx = tx.x + P.back.x;
        const gy = tx.y + P.back.y;
        for (const q of ko) assert.ok(!(gx + tx.size * 0.6 > q.x && gx < q.x + q.w && gy > q.y && gy - tx.size * 0.8 < q.y + q.h), `glyph on a rectangle at ${t}`);
      }
      // Plate pieces: their vertices never lie strictly inside a rectangle.
      if (P.plate.show) {
        const a = (P.body.rot * Math.PI) / 180;
        for (const piece of P.plate.pieces) {
          for (let i = 0; i < piece.length; i += 2) {
            const x = P.body.x + Math.cos(a) * piece[i] - Math.sin(a) * piece[i + 1];
            const y = P.body.y + Math.sin(a) * piece[i] + Math.cos(a) * piece[i + 1];
            for (const q of ko) assert.ok(!(x > q.x + 0.01 && x < q.x + q.w - 0.01 && y > q.y + 0.01 && y < q.y + q.h - 0.01), `plate vertex in a rectangle at ${t}`);
          }
        }
      }
      // Standing on the floor under the low rectangle.
      const w = Core.mascotWalker(m);
      const blocked = w !== null && w.state === "ground" && !w.platform && w.spans().every((v, i, sp) => i % 2 === 1 || !(w.x >= sp[i] && w.x <= sp[i + 1]));
      if (blocked) {
        if (blockedSince === null) blockedSince = t;
        maxBlocked = Math.max(maxBlocked, t - blockedSince);
      } else {
        blockedSince = null;
      }
    });
    assert.ok(maxBlocked <= 3000, `seed ${seed}: stood on blocked floor for ${maxBlocked} ms`);
  }
});

test("T-PORT-POOLS: the pools stay under their caps at every density, and a cap only drops dots", () => {
  assert.ok(Core.POOL_TOTAL <= 24000, `bounded item count: ${Core.POOL_TOTAL}`);
  for (const density of [124, 160, 200]) {
    const m = make(41, { density });
    run(m, 0, 40000, 33, () => ({ keepOut: [FIELD] }), () => {
      const P = Core.mascotFrame(m);
      if (P === null) return;
      for (let p = 0; p < P.pools.length; p++) {
        const pool = P.pools[p];
        assert.ok(pool.high <= POOLS[p].cap, `${pool.def.name} ${pool.high} <= ${POOLS[p].cap}`);
        for (let k = 0; k < pool.nChanges; k++) {
          const s = pool.changes[k * REC];
          assert.ok(s >= 0 && s < POOLS[p].cap);
          if (pool.changes[k * REC + 5] & M_HIDE) continue;
          assert.ok(pool.changes[k * REC + 3] > 0, "a shown dot has a size");
        }
      }
    });
    if (density === 124) assert.equal(Core.inspectMascot(m).dropped, 0, "nothing dropped at the default density");
  }
});

// ---------------------------------------------------------------------------------------------
// The owner's rulings on sampled frames.
// ---------------------------------------------------------------------------------------------

// Behaviours whose gestures bring a hand over the body (the mockup's front gestures, plus the
// poses the arm rule leaves free: airborne, lying, seated, getting up).
const FRONT = new Set(["facepalm", "brush", "hiccup", "juggle", "boxing", "trip", "clap", "cross", "roll", "floss", "flinch", "tickle", "cuddle", "sneeze", "yawn", "lookHand", "backflip", "think", "prop", "sit", "getup", "playDead", "sleepLie", "meditate", "slide", "cartwheel", "lean", "climb", "music", "spin", "robot", "jacks", "skate", "highfive", "reach", "catch", "inspect", "search", "lookUp", "pointClock", "stagger"]);

test("T-PORT-RULES: hands stay outside the body in everyday poses; at most two limbs on the floor when it lies", () => {
  let checked = 0;
  let lying = 0;
  for (const seed of [51, 52, 53, 54, 55, 56]) {
    const m = make(seed);
    run(m, 0, 150000, 33, () => ({ keepOut: [FIELD, CLOCK] }), (t) => {
      const w = Core.mascotWalker(m);
      if (w === null || !w.hands) return;
      // Lying poses on cue (the mockup's own behaviours, as its brain and its crashes start them).
      if (w.state === "ground" && (t === 19998 || t === 59994)) w.begin(t === 19998 ? "playDead" : "sleepLie", m.simT, { dur: 6000 });
      if (t % 99 !== 0) return;
      const g = w.geo();
      const d = w.bodyDims();
      // Fallen flat, playing dead or asleep on its side: the low leg along the floor, the low
      // arm past its head, the others on top (owner ruling: no spider pose).
      const flat = w.state === "crash" || (w.state === "ground" && w.beh && (w.beh.type === "playDead" || (w.beh.type === "sleepLie" && (w.beh.k || 0) > 0.9)));
      if (flat && t - w.t0 > 600) {
        const LW = m.sim.W * w.scale * 0.007;
        const ends = [w.lastT[0], w.lastT[1], w.hands[0], w.hands[1]];
        const onFloor = ends.filter((e) => e && e[1] >= g.ground - LW * 3.5).length;
        assert.ok(onFloor <= 2, `seed ${seed} ${w.state}/${w.beh ? w.beh.type : "-"} at ${t}: ${onFloor} limbs on the floor`);
        lying++;
      }
      if (w.state !== "ground" || !w.beh || FRONT.has(w.beh.type) || w.dizzy > 0.35 || w.armSides) return;
      const rot = w.disp.rot;
      const c = Math.cos(rot);
      const s = Math.sin(rot);
      const cx = w.x;
      const cy = Math.min(w.disp.y, g.ground - (Math.abs(c) * d.h * 0.5 + Math.abs(s) * d.w * 0.5));
      // Everyday poses: each hand beside the body, its centre outside the side edge (the
      // mockup's rule: the body narrows by up to 18 % while it turns; a few pixels of sway).
      const hr = m.sim.W * w.scale * 0.007 * 3.6;
      for (let i = 0; i < 2; i++) {
        const side = i ? 1 : -1;
        const [hx, hy] = w.hands[i];
        const lx = (hx - cx) * c + (hy - cy) * s;
        const ly = -(hx - cx) * s + (hy - cy) * c;
        if (ly < -d.h * 0.5 - hr * 0.4 + 4 || ly > d.h * 0.5 + hr - 4) continue; // above or below the body
        assert.ok(side * lx >= d.w * 0.5 * 0.82 - 4, `seed ${seed} ${w.beh.type} at ${t}: hand ${i} over the body (${(side * lx).toFixed(1)} < ${(d.w * 0.5).toFixed(1)})`);
        checked++;
      }
    });
  }
  assert.ok(checked > 400, `checked ${checked} hands`);
  assert.ok(lying > 0, "saw it lying");
});

test("T-PORT-REST: at rest only visible changes are drawn (eyes every step, slow drifts every 200 ms)", () => {
  const m = make(5);
  let frames0 = 0;
  let skipped0 = 0;
  let blinkSteps = 0;
  let blinkDrawn = 0;
  let maxGap = 0;
  let lastDrawn = 0;
  for (let t = 0; t <= 40000; t += 50) {
    const before = Core.inspectMascot(m).frames;
    Core.mascotTick(m, t, { keepOut: [FIELD] });
    const w = Core.mascotWalker(m);
    if (["impact", "stunned", "grow"].includes(w.state)) {
      w.grow = 1;
      w.armGrow = 1;
      w.armSides = null;
      w.x = 300;
      w.y = w.geo().standY;
      w.rot = 0;
      w.to("ground", m.simT);
    }
    if (w.state === "ground" && (!w.beh || w.beh.type !== "stand")) w.begin("stand", m.simT, { dur: 1e12 });
    const i = Core.inspectMascot(m);
    if (t === 20000) {
      frames0 = i.frames;
      skipped0 = i.skipped;
      lastDrawn = t;
    }
    if (t <= 20000) continue;
    const drawn = i.frames > before;
    if (drawn) lastDrawn = t;
    maxGap = Math.max(maxGap, t - lastDrawn);
    if (m.sim.blink > 0) {
      blinkSteps++;
      if (drawn) blinkDrawn++;
    }
  }
  const i = Core.inspectMascot(m);
  const perS = (i.frames - frames0) / 20;
  assert.ok(i.skipped - skipped0 > 100, `steps skipped at rest: ${i.skipped - skipped0}`);
  assert.ok(perS >= 5 && perS <= 12, `drawn ${perS} times a second at rest`);
  assert.ok(maxGap <= 200, `a drift is drawn at least every 200 ms (gap ${maxGap})`);
  assert.ok(blinkSteps > 0 && blinkDrawn === blinkSteps, `every blink step drawn (${blinkDrawn}/${blinkSteps})`);
  assert.equal(Core.mascotInterval(m), 50, "the step rate (the mockup's timing) is unchanged");
});
