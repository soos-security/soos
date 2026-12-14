// LEY13 T-BOUNDS (spec sections 5.10, 3.5): every cap holds under 10 simulated minutes of
// random input storms, including NaN, Infinity and negative time steps and pointers; dt is
// clamped to [0, 0.05] s and a non-finite time changes nothing; pointers are clamped to the
// surface. The storm steps the simulation and rasterises one frame per simulated second.

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, DAY, NIGHT, PI_TIME, SURFACE_W, SURFACE_H, feed, makeCtrl, testRng, hashFrame } from "./helpers.mjs";

const STATES = ["idle", "scanning", "not_recognized", "awaiting_intent", "bogus", 7, null];
const WEIRD = [NaN, Infinity, -Infinity, -1e9, 1e12, -0, 0.5];

function finite(info, t) {
  for (const k of ["stretch", "shake", "hop", "blink", "lid", "pupil", "gx", "gy", "tgx", "tgy", "dt"]) {
    assert.ok(Number.isFinite(info[k]), `${k} = ${info[k]} at ${t}`);
  }
  for (const b of info.body) assert.ok(Number.isFinite(b.x) && Number.isFinite(b.y), `body at ${t}`);
}

function caps(info, t) {
  assert.ok(info.ripples >= 0 && info.ripples <= 8, `ripples ${info.ripples} at ${t}`);
  assert.ok(info.sparks >= 0 && info.sparks <= 39, `sparks ${info.sparks} at ${t}`);
  assert.ok(info.z >= 0 && info.z <= 6, `z ${info.z} at ${t}`);
  assert.ok(info.pokes >= 0 && info.pokes <= 5, `pokes ${info.pokes} at ${t}`);
  assert.ok(info.badStreak >= 0 && info.badStreak <= 3, `badStreak ${info.badStreak} at ${t}`);
  assert.ok(info.dt >= 0 && info.dt <= 0.05, `dt ${info.dt} at ${t}`);
  assert.ok(Math.abs(info.gx) <= 1.5 && Math.abs(info.gy) <= 1.5, `gaze ${info.gx},${info.gy} at ${t}`);
  assert.ok(info.stretch <= 0.28 + 1e-9, `stretch ${info.stretch}`);
  if (info.pointer !== null) {
    assert.ok(info.pointer.x >= 0 && info.pointer.x <= SURFACE_W, `pointer x ${info.pointer.x}`);
    assert.ok(info.pointer.y >= 0 && info.pointer.y <= SURFACE_H, `pointer y ${info.pointer.y}`);
  }
}

function frameOk(fr, t) {
  assert.ok(fr.count > 0, `dots at ${t}`);
  assert.equal(fr.cls.length, fr.count);
  assert.equal(fr.glow.length, fr.count);
  for (let i = 0; i < fr.count; i++) {
    const g = fr.glow[i];
    assert.ok(g >= 0 && g <= 1, `glow ${g} at ${t}`);
  }
  for (const e of fr.eyes) {
    for (const k of ["cx", "cy", "rx", "ry", "pr"]) assert.ok(Number.isFinite(e[k]), `eye ${k} at ${t}`);
    assert.ok(e.cx > 0 && e.cx < fr.W && e.cy > 0 && e.cy < fr.H, `eye inside the band at ${t}`);
  }
}

function storm(density, minutes, seed) {
  const ctrl = makeCtrl({ density, seed });
  const r = testRng(seed);
  let t = 0;
  let state = "idle";
  let alarm = false;
  const walls = [DAY, NIGHT, PI_TIME];
  let wall = DAY;
  let ticks = 0;
  for (let real = 0; real < minutes * 60_000; real += 16) {
    t = real;
    let now = t;
    const x = r();
    if (x < 0.002) now = WEIRD[Math.floor(r() * WEIRD.length)];
    else if (x < 0.004) now = t - 1000;
    else if (x < 0.005) now = t + 1e9;
    if (r() < 0.003) state = STATES[Math.floor(r() * STATES.length)];
    if (r() < 0.001) alarm = !alarm;
    if (r() < 0.0005) wall = walls[Math.floor(r() * walls.length)];
    const weird = () => WEIRD[Math.floor(r() * WEIRD.length)];
    const input = {
      feed: r() < 0.001 ? null : feed(state, { alarm, remoteView: r() < 0.3, eyes: r() < 0.001 ? 0 : 124 }),
      wall,
      pointer:
        r() < 0.2
          ? r() < 0.1
            ? { x: weird(), y: weird() }
            : { x: (r() - 0.25) * SURFACE_W * 2, y: (r() - 0.25) * SURFACE_H * 2 }
          : undefined,
      pokes: r() < 0.02 ? (r() < 0.1 ? 1e9 : 1) : r() < 0.001 ? NaN : 0,
      keystrokes: r() < 0.05 ? Math.floor(r() * 20) : r() < 0.001 ? -5 : 0,
      passwordRejected: r() < 0.003 ? (r() < 0.2 ? 1e6 : 1) : 0,
      unlocking: r() < 0.002,
    };
    Core.tick(ctrl, now, input);
    ticks++;
    const info = Core.inspect(ctrl);
    finite(info, t);
    caps(info, t);
    if (real % 1008 === 0) frameOk(Core.frame(ctrl, t), t);
  }
  return ticks;
}

test("LEY13 T-BOUNDS: 10 simulated minutes of input storms at density 124", () => {
  assert.equal(storm(124, 10, 21), 37_500);
});

test("LEY13 T-BOUNDS: 2 simulated minutes of input storms at density 200", () => {
  storm(200, 2, 22);
  const fr = Core.frame(makeCtrl({ density: 200 }), 0);
  assert.ok(fr.count <= 6400);
});

test("LEY13 T-BOUNDS: dt is clamped to [0, 0.05] s; a non-finite time changes nothing", () => {
  const ctrl = makeCtrl();
  for (let t = 0; t < 2000; t += 16) Core.tick(ctrl, t, { feed: feed("scanning"), wall: DAY });
  Core.tick(ctrl, 2000 + 1e9, { feed: feed("scanning"), wall: DAY });
  assert.equal(Core.inspect(ctrl).dt, 0.05, "a huge jump is one 50 ms step");
  Core.tick(ctrl, 1000, { feed: feed("scanning"), wall: DAY });
  assert.equal(Core.inspect(ctrl).dt, 0, "time going back is a zero step");
  const before = JSON.stringify(Core.inspect(ctrl));
  const frameBefore = hashFrame(Core.frame(ctrl, 3000));
  for (const bad of [NaN, Infinity, -Infinity, undefined, "12", null]) {
    Core.tick(ctrl, bad, { feed: feed("scanning"), wall: DAY });
    assert.equal(JSON.stringify(Core.inspect(ctrl)), before, `tick(${String(bad)}) changed the state`);
  }
  assert.equal(hashFrame(Core.frame(ctrl, 3000)), frameBefore);
});

test("LEY13 T-BOUNDS: non-finite pointers are ignored and others clamped to the surface", () => {
  const ctrl = makeCtrl();
  Core.tick(ctrl, 0, { feed: feed(), wall: DAY, pointer: { x: 100, y: 50 } });
  assert.deepEqual(Core.inspect(ctrl).pointer, { x: 100, y: 50 });
  Core.tick(ctrl, 16, { feed: feed(), wall: DAY, pointer: { x: NaN, y: 5 } });
  assert.deepEqual(Core.inspect(ctrl).pointer, { x: 100, y: 50 }, "NaN ignored");
  Core.tick(ctrl, 32, { feed: feed(), wall: DAY, pointer: { x: Infinity, y: 5 } });
  assert.deepEqual(Core.inspect(ctrl).pointer, { x: 100, y: 50 }, "Infinity ignored");
  Core.tick(ctrl, 48, { feed: feed(), wall: DAY, pointer: { x: 1e12, y: -1e12 } });
  assert.deepEqual(Core.inspect(ctrl).pointer, { x: SURFACE_W, y: 0 }, "clamped");
  Core.tick(ctrl, 64, { feed: feed(), wall: DAY, pointer: "x" });
  assert.deepEqual(Core.inspect(ctrl).pointer, { x: SURFACE_W, y: 0 }, "a non-object is ignored");
});

test("LEY13 T-BOUNDS: malformed inputs never throw", () => {
  const ctrl = makeCtrl();
  const inputs = [
    undefined,
    null,
    {},
    { feed: null },
    { feed: { state: 5, alarm: "yes", eyes: -1 } },
    { pokes: "many", keystrokes: {}, passwordRejected: [], unlocking: "yes" },
    { wall: { month: 13, day: 99, hour: -1, minute: NaN } },
    { wall: null },
  ];
  let t = 0;
  for (const input of inputs) {
    assert.doesNotThrow(() => Core.tick(ctrl, (t += 16), input));
    caps(Core.inspect(ctrl), t);
  }
  frameOk(Core.frame(ctrl, t), t);
});
