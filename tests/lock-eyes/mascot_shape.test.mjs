// PR B1a of the lock-screen mascot (GitHub #840, spec AI/architect_spec_lock_eyes_mascot.md
// revision 3): the padlock form, its parametric morphs and its shackle.
//
// - LEY21 T-SHAPE (section 4.1, owner ruling M5): every outline is one parameter set
//   { cx, y0, wt, wb, h, rt, rb } within its bounds; morphs interpolate the parameters (never
//   polygon points); notch -> padlock during the fall and padlock -> notch on the way home; the
//   Classic constants are exact.
// - LEY21 T-PAD (sections 4.1 and 4.2, owner ruling M2): no mouth and no keyhole; the shackle is
//   one plain white colour plus one halo; it grows during the fall only once pk > 0.55.
// - LEY22 T-SHACKLE (section 4.2, owner ruling M3): unlock = spring up, then a half turn around
//   the left leg once lift > 0.85 liftMax, settled flat (rot = pi, lift = liftMax) within 1.2 s;
//   relock turns back first and keeps the lift up while rot > 0.12; reduced: a steady pose.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { Core, SW, SH, makeWorld, run, fallTaps, fallen, press, moveTo, releaseAt, codeOnly } from "./mascot_helpers.mjs";
import { recordingContext } from "./helpers.mjs";

const CORE = new URL("../../packaging/quickshell/SoosLockEyes/core/", import.meta.url);
const PR_A = new Set(["constants.mjs", "rng.mjs", "math.mjs", "geometry.mjs", "eyes.mjs", "fx.mjs", "moods.mjs", "feed.mjs", "pacing.mjs", "painter.mjs", "index.mjs"]);

function checkShape(P, where) {
  for (const k of ["cx", "y0", "wt", "wb", "h", "rt", "rb"]) {
    assert.equal(typeof P[k], "number", `${where}: ${k}`);
    assert.ok(Number.isFinite(P[k]), `${where}: ${k} = ${P[k]}`);
  }
  assert.ok(P.wt >= 1 && P.wb >= 1 && P.h >= 1, `${where}: sizes ${P.wt} ${P.wb} ${P.h}`);
  const side = Math.hypot(P.h, (P.wb - P.wt) / 2);
  assert.ok(P.rt >= 0 && P.rt <= 0.48 * Math.min(P.wt, side) + 1e-9, `${where}: rt ${P.rt}`);
  assert.ok(P.rb >= 0 && P.rb <= 0.48 * Math.min(P.wb, side) + 1e-9, `${where}: rb ${P.rb}`);
}

// ---------------------------------------------------------------------------------------------
// LEY21 T-SHAPE
// ---------------------------------------------------------------------------------------------

test("LEY21 T-SHAPE: the Classic padlock constants are exact", () => {
  assert.deepEqual({ ...Core.PAD }, { ratio: 1.0, sw: 0.66, th: 0.13, leg: 0.22, rad: 0.12 });
  assert.ok(Object.isFrozen(Core.PAD));
  assert.equal(Core.PAD_W, 1.1);
  assert.equal(Core.COMPANION_SCALE, 0.58);
});

test("LEY21 T-SHAPE: lerpShape interpolates every parameter; insideShape is analytic", () => {
  const P = { cx: 100, y0: 10, wt: 200, wb: 120, h: 40, rt: 0, rb: 12 };
  const Q = { cx: 300, y0: 500, wt: 60, wb: 60, h: 60, rt: 7, rb: 7 };
  assert.deepEqual(Core.lerpShape(P, Q, 0), P);
  assert.deepEqual(Core.lerpShape(P, Q, 1), Q);
  const M = Core.lerpShape(P, Q, 0.5);
  for (const k of Object.keys(P)) assert.ok(Math.abs(M[k] - (P[k] + Q[k]) / 2) < 1e-9, k);
  assert.notEqual(M, P, "a new set, not a mutated input");
  assert.equal(P.cx, 100);
  // Inside: the centre of the top edge region and the middle; outside: beyond the slanted sides.
  assert.equal(Core.insideShape(100, 30, P), true);
  assert.equal(Core.insideShape(100, 11, P), true);
  assert.equal(Core.insideShape(100, 9, P), false, "above the top edge");
  assert.equal(Core.insideShape(100, 51, P), false, "below the bottom edge");
  assert.equal(Core.insideShape(5, 30, P), false, "outside the left edge");
  assert.equal(Core.insideShape(195, 48, P), false, "outside the narrower bottom");
  assert.equal(Core.insideShape(170, 48, P), false, "outside the bottom right rounded corner region");
  assert.equal(Core.insideShape(150, 48, P), true);
  assert.equal(Core.insideShape(NaN, 30, P), false);
  // A square with rounded corners: the corner itself is outside, the centre inside.
  assert.equal(Core.insideShape(300 - 29.5, 500.5, Q), false, "rounded top-left corner");
  assert.equal(Core.insideShape(300, 530, Q), true);
});

test("LEY21 T-SHAPE: no polygon resampling or point-array morph in the core", () => {
  for (const name of readdirSync(CORE).filter((n) => n.endsWith(".mjs"))) {
    const code = codeOnly(readFileSync(new URL(name, CORE), "utf8"));
    assert.ok(!/\bresample\w*\s*\(/i.test(code), `core/${name} resamples a polygon`);
    assert.ok(!/\blerpPoints\b|\blerpPoly\w*\b|\bmorphPoints\b/.test(code), `core/${name} lerps point arrays`);
  }
});

test("LEY21 T-SHAPE: every outline of a fall, a stay and a flight home is a valid parameter set", () => {
  const w = makeWorld();
  let t = run(w, 0, 3300, 16, fallTaps(w));
  const fallPk = [];
  const flyPk = [];
  let firstShape = null;
  const watch = () => {
    const s = Core.inspectStage(w.stage);
    if (s.mode !== "companion") return;
    checkShape(s.shape, `${s.walker.state} at ${t}`);
    if (firstShape === null) firstShape = s.shape;
    if (s.walker.state === "fall") fallPk.push(s.walker.pk);
    if (s.walker.state === "fly") flyPk.push(s.walker.pk);
  };
  for (; t < 40_000; t += 16) {
    run(w, t, t + 1, 16, [], () => ({}), watch);
    const s = Core.inspectStage(w.stage);
    if (s.walker && s.walker.state === "ground" && s.floorMs > 3000) break;
  }
  // At pk = 0 the outline is the notch (wide flat top, narrower bottom).
  assert.ok(Math.abs(firstShape.wt - w.bandW) < 0.05 * w.bandW, `peels off as the notch: wt ${firstShape.wt}`);
  assert.ok(Math.abs(firstShape.h - w.bandH) < 0.05 * w.bandH, `h ${firstShape.h}`);
  assert.ok(firstShape.wb < firstShape.wt);
  assert.ok(fallPk.length > 10);
  for (let i = 1; i < fallPk.length; i++) assert.ok(fallPk[i] >= fallPk[i - 1] - 1e-9, "notch -> padlock is monotonic in pk");
  assert.ok(fallPk.every((v) => v >= 0 && v <= 1));
  // On the floor: the Classic body at companion scale (width U x 0.58 x 1.1, square-ish).
  const g = Core.inspectStage(w.stage).shape;
  const bodyW = w.U * Core.COMPANION_SCALE * Core.PAD_W;
  assert.ok(Math.abs(g.wt - bodyW) < 0.05 * bodyW, `body width ${g.wt}, expected ${bodyW}`);
  assert.ok(Math.abs(g.wb - g.wt) < 0.02 * bodyW, "a rectangle, not a trapezoid");
  assert.ok(Math.abs(g.h / g.wt - Core.PAD.ratio) < 0.05, `ratio ${g.h / g.wt}`);
  assert.ok(Math.abs(g.rt - Core.PAD.rad * g.wt) < 0.02 * g.wt && Math.abs(g.rb - Core.PAD.rad * g.wt) < 0.02 * g.wt, "corner radius 0.12 W");
  // Home: padlock -> notch.
  const s = Core.inspectStage(w.stage);
  const evs = [press(s.walker.x, s.walker.y, t + 50), moveTo(SW / 2, SH * 0.2, t + 300), moveTo(SW / 2, SH * 0.1, t + 600), releaseAt(SW / 2, SH * 0.1, t + 700)];
  run(w, t, t + 4000, 16, evs, () => ({}), watch);
  assert.equal(Core.stageMode(w.stage), "notch");
  assert.ok(flyPk.length > 10, "it flew home");
  for (let i = 1; i < flyPk.length; i++) assert.ok(flyPk[i] <= flyPk[i - 1] + 1e-9, "padlock -> notch is monotonic in pk");
  assert.ok(flyPk.every((v) => v >= -0.25 && v <= 1), "pk stays in [-0.25, 1]");
});

// ---------------------------------------------------------------------------------------------
// LEY21 T-PAD
// ---------------------------------------------------------------------------------------------

test("LEY21 T-PAD: no mouth and no keyhole anywhere in the classifier or the new modules", () => {
  for (const k of Object.keys(Core.CLASS)) assert.ok(!/mouth|keyhole/i.test(k), `CLASS.${k}`);
  for (const [name, v] of Object.entries(Core)) {
    if (v !== null && typeof v === "object" && !Array.isArray(v)) {
      for (const k of Object.keys(v)) assert.ok(!/mouth|keyhole/i.test(k), `${name}.${k}`);
    }
  }
  for (const name of readdirSync(CORE).filter((n) => n.endsWith(".mjs") && !PR_A.has(n))) {
    const code = codeOnly(readFileSync(new URL(name, CORE), "utf8"));
    assert.ok(!/mouth|keyhole/i.test(code), `core/${name} draws a mouth or a keyhole`);
  }
});

test("LEY21 T-PAD: the shackle grows during the fall only after pk > 0.55, and is grown on landing", () => {
  const w = makeWorld();
  let t = run(w, 0, 3300, 16, fallTaps(w));
  let grewAt = null;
  let sawFall = false;
  for (; t < 30_000; t += 16) {
    run(w, t, t + 1, 16);
    const s = Core.inspectStage(w.stage);
    if (!s.walker) continue;
    if (s.walker.state === "wobble") assert.equal(s.walker.shk, 0, "no shackle on the notch");
    if (s.walker.state === "fall") {
      sawFall = true;
      if (s.walker.pk <= 0.55) assert.equal(s.walker.shk, 0, `shk ${s.walker.shk} at pk ${s.walker.pk}`);
      if (grewAt === null && s.walker.shk > 0) grewAt = s.walker.pk;
    }
    if (s.walker.state === "ground") break;
  }
  assert.ok(sawFall);
  assert.ok(grewAt !== null && grewAt > 0.55, `the shackle started at pk ${grewAt}`);
  assert.ok(Math.abs(Core.inspectStage(w.stage).walker.shk - 1) < 1e-3);
});

test("LEY21 T-PAD: a companion frame uses only the PR A palette plus one shackle halo", () => {
  const w = makeWorld();
  const t = fallen(w);
  const sink = [];
  Core.paintStage(recordingContext(sink), Core.stageFrame(w.stage, t));
  const fills = new Set(sink.filter(([k]) => k === "set:fillStyle").map(([, v]) => String(v).replace(/\s+/g, "").toLowerCase()));
  const allowed = new Set(
    Object.values(Core.COLOURS)
      .concat(["rgba(255,255,255,0.12)", "rgba(255,255,255,0.25)", "rgba(255,255,255,0.34)", "rgba(255,255,255,0.43)", "rgba(255,255,255,0.52)"])
      .map((c) => c.replace(/\s+/g, "").toLowerCase()),
  );
  assert.ok(fills.size > 0, "something was drawn");
  for (const f of fills) assert.ok(allowed.has(f), `fill style ${f} is not in the palette (no shading colours)`);
  assert.ok(fills.has("#ffffff"), "lit dots");
  assert.ok(fills.has("#111113"), "the body");
  assert.ok(sink.some(([k]) => k === "fill" || k === "fillRect"), "it filled");
});

// ---------------------------------------------------------------------------------------------
// LEY22 T-SHACKLE
// ---------------------------------------------------------------------------------------------

const BODY_W = 145;

test("LEY22 T-SHACKLE: liftMax = 0.45 x leg + 0.12 x body width; closed at rest", () => {
  const sh = Core.createShackle({ bodyW: BODY_W, reduced: false });
  const leg = 0.22 * BODY_W;
  assert.ok(Math.abs(sh.liftMax - (0.45 * leg + 0.12 * BODY_W)) < 1e-9, `liftMax ${sh.liftMax}`);
  assert.equal(sh.lift, 0);
  assert.equal(sh.rot, 0);
  for (let i = 0; i < 100; i++) Core.stepShackle(sh, 1 / 60, false);
  assert.ok(Math.abs(sh.lift) < 1e-6 && Math.abs(sh.rot) < 1e-6, "stays closed");
});

test("LEY22 T-SHACKLE: unlock springs up, turns pi around the left leg only past 0.85 liftMax, flat within 1.2 s", () => {
  const sh = Core.createShackle({ bodyW: BODY_W, reduced: false });
  let turned = false;
  let maxLift = 0;
  for (let i = 0; i < 72; i++) {
    Core.stepShackle(sh, 1 / 60, true);
    assert.ok(Number.isFinite(sh.lift) && Number.isFinite(sh.rot));
    maxLift = Math.max(maxLift, sh.lift);
    if (Math.abs(sh.rot) > 1e-6) turned = true;
    if (!turned) assert.ok(sh.lift >= 0, "lift only up");
    if (Math.abs(sh.rot) > 1e-6 && !(maxLift > 0.85 * sh.liftMax)) assert.fail(`rot ${sh.rot} before lift reached 0.85 liftMax (${maxLift})`);
  }
  assert.ok(turned, "it turned");
  assert.ok(Math.abs(sh.rot - Math.PI) <= 0.05, `settled at pi: rot ${sh.rot}`);
  assert.ok(Math.abs(sh.lift - sh.liftMax) <= 0.02 * sh.liftMax, `settled at liftMax: ${sh.lift} vs ${sh.liftMax}`);
});

test("LEY22 T-SHACKLE: relock turns back first; the lift stays up while rot > 0.12", () => {
  const sh = Core.createShackle({ bodyW: BODY_W, reduced: false });
  for (let i = 0; i < 120; i++) Core.stepShackle(sh, 1 / 60, true);
  let closedAt = -1;
  for (let i = 0; i < 240; i++) {
    Core.stepShackle(sh, 1 / 60, false);
    if (sh.rot > 0.12) assert.ok(sh.lift >= 0.95 * sh.liftMax, `lift ${sh.lift} dropped while rot ${sh.rot}`);
    if (closedAt < 0 && Math.abs(sh.lift) < 0.02 * sh.liftMax && Math.abs(sh.rot) < 0.02) closedAt = i;
  }
  assert.ok(closedAt > 0, "closed again within 4 s");
});

test("LEY22 T-SHACKLE: reduced motion shows a steady open pose, no springs", () => {
  const sh = Core.createShackle({ bodyW: BODY_W, reduced: true });
  Core.stepShackle(sh, 1 / 60, true);
  assert.equal(sh.rot, Math.PI);
  assert.equal(sh.lift, sh.liftMax);
  Core.stepShackle(sh, 1 / 60, true);
  assert.equal(sh.rot, Math.PI);
  Core.stepShackle(sh, 1 / 60, false);
  assert.equal(sh.rot, 0);
  assert.equal(sh.lift, 0);
});

test("LEY22 T-SHACKLE: hostile steps never produce NaN", () => {
  const sh = Core.createShackle({ bodyW: BODY_W, reduced: false });
  for (const dt of [NaN, Infinity, -1, 0, 1e9, 1 / 60]) {
    Core.stepShackle(sh, dt, true);
    assert.ok(Number.isFinite(sh.lift) && Number.isFinite(sh.rot), `dt ${dt}`);
  }
  assert.ok(sh.liftMax > 0, "a real shackle");
  assert.ok(Number.isFinite(Core.createShackle({ bodyW: NaN }).liftMax));
});
