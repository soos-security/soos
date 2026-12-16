// PR B1a of the lock-screen mascot (GitHub #840, spec AI/architect_spec_lock_eyes_mascot.md
// revision 3): LEY29 T-GESTURE, the pointer-event queue and the gesture core.
//
// - Section 3.3a and plan-evaluator finding N4: a bounded, ordered queue; consecutive moves
//   coalesce; only press, release and cancel ask for an immediate step, so a 1000 Hz mouse
//   cannot force a step per event; overflow drops moves first and never a lone press/release.
// - Section 3.3: every gesture is decided in the core on release (no click handler), so a tap
//   on the notch is one poke in its release step (the v26 poke-swallow bug class, owner ruling
//   M9, LEY29 for B1); two taps in one step are two pokes; cancel drops a pending tap; a press
//   during an active gesture cancels it first; times come from the events' `t`.
// - Sections 3.2 and 3.3: presses outside every hit region are rejected (they reach the
//   locker); a tap on the walker pokes it; a drag holds it, a shake makes it dizzy, a release
//   throws it within the clamps, a cancel drops it where it is.

import { test } from "node:test";
import assert from "node:assert/strict";
import {
  Core,
  SW,
  SH,
  EPOCH,
  makeWorld,
  stepWorld,
  run,
  fallen,
  notchPoint,
  tapEvents,
  press,
  moveTo,
  releaseAt,
  cancelAt,
} from "./mascot_helpers.mjs";

const ev = (type, x, y, t) => ({ type, x, y, t: EPOCH + t });

// ---------------------------------------------------------------------------------------------
// Constants (section 3.3, one source in core/constants.mjs).
// ---------------------------------------------------------------------------------------------

test("LEY29 T-GESTURE: gesture constants of section 3.3", () => {
  assert.equal(Core.PULL_TAP_PX, 6);
  assert.equal(Core.PULL_GO, 0.35);
  assert.equal(Core.PULL_FLICK, 2.2);
  assert.equal(Core.PULL_RUBBER, 0.9);
  assert.equal(Core.PULL_FLICK_MIN, 0.05);
  assert.equal(Core.DOUBLE_TAP_MS, 400);
  assert.equal(Core.DOUBLE_TAP_PX, 12);
  assert.equal(Core.HOLD_TAP_MS, 220);
  assert.equal(Core.POINTER_QUEUE_CAP, 32);
  assert.equal(Core.MAX_KEEP_OUT, 4);
});

// ---------------------------------------------------------------------------------------------
// The queue (section 3.3a, finding N4).
// ---------------------------------------------------------------------------------------------

test("LEY29 T-GESTURE queue: press, release and cancel ask for an immediate step, a move never", () => {
  const q = Core.createPointerQueue();
  assert.deepEqual(q.events, []);
  assert.equal(q.dropped, 0);
  assert.equal(Core.pushPointerEvent(q, ev("press", 10, 10, 0)), true);
  assert.equal(Core.pushPointerEvent(q, ev("move", 12, 10, 5)), false);
  assert.equal(Core.pushPointerEvent(q, ev("release", 12, 10, 9)), true);
  assert.equal(Core.pushPointerEvent(q, ev("cancel", 12, 10, 11)), true);
  assert.deepEqual(Core.takePointerEvents(q).map((e) => e.type), ["press", "move", "release", "cancel"]);
  assert.deepEqual(Core.takePointerEvents(q), [], "taking empties the queue");
});

test("LEY29 T-GESTURE queue: consecutive moves coalesce into the newest one", () => {
  const q = Core.createPointerQueue();
  Core.pushPointerEvent(q, ev("press", 0, 0, 0));
  for (let i = 1; i <= 50; i++) Core.pushPointerEvent(q, ev("move", i, 2 * i, i));
  assert.equal(q.events.length, 2);
  const m = q.events[1];
  assert.equal(m.type, "move");
  assert.equal(m.x, 50);
  assert.equal(m.y, 100);
  assert.equal(m.t, EPOCH + 50, "the coalesced move keeps the newest time");
  Core.pushPointerEvent(q, ev("release", 50, 100, 51));
  Core.pushPointerEvent(q, ev("move", 60, 100, 52));
  Core.pushPointerEvent(q, ev("move", 70, 100, 53));
  assert.deepEqual(q.events.map((e) => e.type), ["press", "move", "release", "move"], "a move never replaces a press or release");
  assert.equal(q.events[3].x, 70);
});

test("LEY29 T-GESTURE queue: a 1000 Hz drag for 1 s asks for at most a handful of immediate steps", () => {
  const q = Core.createPointerQueue();
  let immediate = 0;
  let longest = 0;
  if (Core.pushPointerEvent(q, ev("press", 100, 100, 0))) {
    immediate++;
    Core.takePointerEvents(q);
  }
  for (let t = 1; t <= 1000; t++) {
    if (Core.pushPointerEvent(q, ev("move", 100 + t, 100, t))) immediate++;
    longest = Math.max(longest, q.events.length);
    // The 30 fps frame timer takes the queue every 33 ms.
    if (t % 33 === 0) Core.takePointerEvents(q);
  }
  if (Core.pushPointerEvent(q, ev("release", 1100, 100, 1001))) immediate++;
  assert.ok(immediate <= 3, `${immediate} immediate steps (press and release only)`);
  assert.ok(longest <= 2, `the queue held ${longest} events between frames`);
});

test("LEY29 T-GESTURE queue: bounded at 32, moves dropped first, never a lone press or release", () => {
  const q = Core.createPointerQueue();
  for (let i = 0; i < 12; i++) {
    Core.pushPointerEvent(q, ev("press", i, 0, i * 3));
    Core.pushPointerEvent(q, ev("move", i, 5, i * 3 + 1));
    Core.pushPointerEvent(q, ev("release", i, 5, i * 3 + 2));
  }
  assert.ok(q.events.length <= 32, `${q.events.length} events`);
  const types = q.events.map((e) => e.type);
  assert.equal(types.filter((x) => x === "press").length, 12, "every press kept while moves remain");
  assert.equal(types.filter((x) => x === "release").length, 12, "every release kept while moves remain");
  assert.equal(q.events[q.events.length - 1].x, 11, "the newest event is kept");

  const p = Core.createPointerQueue();
  for (let i = 0; i < 20; i++) {
    Core.pushPointerEvent(p, ev("press", i, 0, i * 2));
    Core.pushPointerEvent(p, ev("release", i, 0, i * 2 + 1));
  }
  assert.ok(p.events.length <= 32, `${p.events.length} events`);
  const pt = p.events.map((e) => e.type);
  assert.equal(pt[0], "press", "no lone release at the head");
  const presses = pt.filter((x) => x === "press").length;
  const releases = pt.filter((x) => x === "release").length;
  assert.ok(presses - releases === 0 || presses - releases === 1, `${presses} presses, ${releases} releases`);
  for (let i = 1; i < pt.length; i++) assert.notEqual(pt[i], pt[i - 1], "presses and releases still alternate");
  assert.ok(p.dropped >= 1 && Number.isFinite(p.dropped), `dropped ${p.dropped}`);
  for (let i = 0; i < 100_000; i++) Core.pushPointerEvent(p, ev(i % 2 ? "release" : "press", 0, 0, 100 + i));
  assert.ok(p.events.length <= 32);
  assert.ok(Number.isFinite(p.dropped) && p.dropped <= Number.MAX_SAFE_INTEGER, "saturating counter");
});

// ---------------------------------------------------------------------------------------------
// Taps on the notch (section 3.3).
// ---------------------------------------------------------------------------------------------

test("LEY29 T-GESTURE: a tap on the notch is one poke in its release step (0, 3 and 6 px of travel)", () => {
  for (const dx of [0, 3, 6]) {
    const w = makeWorld();
    const p = notchPoint(w);
    const perStep = new Map();
    // Press at 1000 ms, release at 1100 ms (two steps later at 33 ms steps).
    run(w, 0, 1500, 33, tapEvents(p.x, p.y, 1000, 100, dx, 0), () => ({}), (t, pokes) => perStep.set(t, pokes));
    const steps = [...perStep.entries()].filter(([, n]) => n > 0);
    assert.equal(steps.length, 1, `travel ${dx}: one poking step`);
    assert.equal(steps[0][1], 1, `travel ${dx}: one poke`);
    assert.ok(steps[0][0] >= 1100 && steps[0][0] < 1133, `travel ${dx}: delivered in the release step (${steps[0][0]})`);
    assert.equal(w.lastBandInput !== null, true);
  }
});

test("LEY29 T-GESTURE: the band input passes PR A's fields through and carries the pokes", () => {
  const w = makeWorld();
  const p = notchPoint(w);
  const feedIn = { state: "scanning", remoteView: false, alarm: false, eyes: 124 };
  stepWorld(w, 0, {});
  const pokes = stepWorld(w, 33, {
    feed: feedIn,
    keystrokes: 2,
    passwordRejected: 1,
    pointer: { x: 5, y: 6 },
    events: tapEvents(p.x, p.y, EPOCH + 1, 40),
  });
  const bin = w.lastBandInput;
  assert.equal(pokes, 1);
  assert.deepEqual(bin.feed, feedIn);
  assert.equal(bin.keystrokes, 2);
  assert.equal(bin.passwordRejected, 1);
  assert.deepEqual(bin.pointer, { x: 5, y: 6 });
  assert.equal(Core.inspect(w.band).pokes, 1, "the band got the poke in the same step");
});

test("LEY29 T-GESTURE: 7 px of travel is no poke (B1a: a cancelled tap, no pull yet)", () => {
  for (const [dx, dy] of [[7, 0], [0, 7], [0, -7], [0, 60]]) {
    const w = makeWorld();
    const p = notchPoint(w);
    run(w, 0, 1500, 33, tapEvents(p.x, p.y, 1000, 100, dx, dy));
    assert.equal(w.pokes, 0, `travel (${dx}, ${dy})`);
    assert.equal(Core.stageMode(w.stage), "notch");
    // Control: the next tap within 6 px pokes.
    run(w, 1500, 2500, 33, tapEvents(p.x, p.y, 1800, 100, 6, 0));
    assert.equal(w.pokes, 1, "the following tap pokes");
  }
});

test("LEY29 T-GESTURE: two complete taps inside one step are two pokes", () => {
  const w = makeWorld();
  const p = notchPoint(w);
  stepWorld(w, 0);
  const pokes = stepWorld(w, 100, {
    events: [ev("press", p.x, p.y, 10), ev("release", p.x, p.y, 30), ev("press", p.x, p.y, 50), ev("release", p.x, p.y, 70)],
  });
  assert.equal(pokes, 2);
  assert.equal(Core.inspect(w.band).pokes, 2);
});

test("LEY29 T-GESTURE: 30 taps at 8 Hz with 100 ms steps are 30 pokes", () => {
  // Reduced motion so that the 5th poke does not start the fall (the taps stay on the notch).
  const w = makeWorld({ reduced: true });
  const p = notchPoint(w);
  const evs = [];
  for (let i = 0; i < 30; i++) evs.push(...tapEvents(p.x, p.y, 1000 + i * 125, 45));
  run(w, 0, 6000, 100, evs);
  assert.equal(w.pokes, 30);
});

test("LEY29 T-GESTURE: a tap held across steps pokes once, in the release step only", () => {
  const w = makeWorld();
  const p = notchPoint(w);
  const seen = [];
  run(w, 0, 2000, 33, tapEvents(p.x, p.y, 1000, 200), () => ({}), (t, n) => {
    if (n > 0) seen.push(t);
  });
  assert.equal(seen.length, 1);
  assert.ok(seen[0] >= 1200 && seen[0] < 1233);
});

test("LEY29 T-GESTURE: cancel drops a pending tap; a press during a gesture cancels it first", () => {
  const w = makeWorld();
  const p = notchPoint(w);
  run(w, 0, 2000, 33, [press(p.x, p.y, 1000), cancelAt(p.x, p.y, 1050)]);
  assert.equal(w.pokes, 0, "a cancelled tap is no poke");
  run(w, 2000, 4000, 33, [press(p.x, p.y, 2100), press(p.x, p.y, 2400), releaseAt(p.x, p.y, 2450)]);
  assert.equal(w.pokes, 1, "the lost release cancels the first press; the second tap pokes once");
});

test("LEY29 T-GESTURE: tap duration comes from the events' t, not from the step clock", () => {
  // Both taps arrive in one step; only the times inside the events differ.
  const short = makeWorld();
  const p = notchPoint(short);
  stepWorld(short, 0);
  stepWorld(short, 2000, { events: [ev("press", p.x, p.y, 100), ev("release", p.x, p.y, 101)] });
  assert.equal(short.pokes, 1);
  // A non-increasing t becomes previous + 1 ms: still a tap.
  const back = makeWorld();
  stepWorld(back, 0);
  stepWorld(back, 33, { events: [ev("press", p.x, p.y, 500), ev("release", p.x, p.y, 400)] });
  assert.equal(back.pokes, 1);
});

test("LEY29 T-GESTURE: presses outside every hit region are rejected (they reach the locker)", () => {
  const w = makeWorld();
  const p = notchPoint(w);
  assert.equal(Core.stageAccepts(w.stage, p.x, p.y), true, "the notch outline accepts");
  for (const [x, y] of [[10, SH / 2], [SW / 2, SH * 0.6], [SW - 1, SH - 1], [w.bandX - 5, 5], [NaN, 5], [5, Infinity]]) {
    assert.equal(Core.stageAccepts(w.stage, x, y), false, `(${x}, ${y})`);
  }
  // Inside the band's rectangle but outside the trapezoid (a bottom corner).
  const shape = Core.moduleShape(w.bandW, w.bandH);
  const cx = 2;
  const cy = w.bandH - 2;
  assert.equal(Core.insideModule(cx, cy, shape), false);
  assert.equal(Core.stageAccepts(w.stage, w.bandX + cx, cy), false, "the outline decides, not the rectangle");
  // A press outside never becomes a poke even if it were delivered.
  run(w, 0, 1000, 33, tapEvents(10, SH / 2, 200));
  assert.equal(w.pokes, 0);
});

// ---------------------------------------------------------------------------------------------
// The walker: tap, drag, shake, throw, cancel (sections 3.3 and 4.6, limbless in B1a).
// ---------------------------------------------------------------------------------------------

test("LEY29 T-GESTURE: companion mode accepts the walker's hit box and rejects the rest", () => {
  const w = makeWorld();
  fallen(w);
  const s = Core.inspectStage(w.stage);
  assert.equal(Core.stageAccepts(w.stage, s.walker.x, s.walker.y), true);
  const hit = Core.stageHitRect(w.stage);
  assert.ok(hit.x <= s.walker.x && s.walker.x <= hit.x + hit.w && hit.y <= s.walker.y && s.walker.y <= hit.y + hit.h,
    "the MouseArea covers the walker");
  assert.ok(hit.x >= 0 && hit.y >= 0 && hit.x + hit.w <= SW + 0.5 && hit.y + hit.h <= SH + 0.5, "clamped to the surface");
  const far = s.walker.x > SW / 2 ? 20 : SW - 20;
  assert.equal(Core.stageAccepts(w.stage, far, SH * 0.5), false);
  assert.equal(Core.stageAccepts(w.stage, SW / 2, SH * 0.5), false, "the field area reaches the locker");
});

test("LEY29 T-GESTURE: a quick tap on the walker pokes it, never throws it", () => {
  const w = makeWorld();
  const t = fallen(w);
  const s = Core.inspectStage(w.stage);
  run(w, t, t + 600, 16, tapEvents(s.walker.x, s.walker.y, t + 100, 120, 3, 0));
  const q = Core.inspectStage(w.stage);
  assert.equal(q.walker.state, "ground");
  assert.equal(q.walker.behaviour, "poked");
  assert.ok(Math.abs(q.walker.x - s.walker.x) < 2, "not moved");
});

test("LEY29 T-GESTURE: a press held 300 ms (by its t) on the walker is not a tap", () => {
  const w = makeWorld();
  const t = fallen(w);
  const s = Core.inspectStage(w.stage);
  stepWorld(w, t, { events: [ev("press", s.walker.x, s.walker.y, 0), ev("release", s.walker.x, s.walker.y, 300)] });
  const q = Core.inspectStage(w.stage);
  assert.notEqual(q.walker.behaviour, "poked");
});

test("LEY29 T-GESTURE: a drag holds the walker and the body follows the pointer", () => {
  const w = makeWorld();
  const t = fallen(w);
  const s = Core.inspectStage(w.stage);
  const evs = [press(s.walker.x, s.walker.y, t + 50)];
  for (let i = 1; i <= 20; i++) evs.push(moveTo(s.walker.x - i * 10, s.walker.y - i * 15, t + 50 + i * 20));
  run(w, t, t + 900, 16, evs);
  const q = Core.inspectStage(w.stage);
  assert.equal(q.walker.state, "held");
  assert.ok(Math.hypot(q.walker.x - (s.walker.x - 200), q.walker.y - (s.walker.y - 300)) < 60, "near the pointer");
});

test("LEY29 T-GESTURE: shaking the held walker makes it dizzy", () => {
  const w = makeWorld();
  const t = fallen(w);
  const s = Core.inspectStage(w.stage);
  const before = Core.inspectStage(w.stage).brain;
  const evs = [press(s.walker.x, s.walker.y, t + 50)];
  const y = SH * 0.6;
  // 2.5 W/s is 1900 px/s at W = 760: +-150 px every 40 ms is 3750 px/s, 10 reversals.
  for (let i = 1; i <= 12; i++) evs.push(moveTo(SW / 2 + (i % 2 ? 150 : -150), y, t + 50 + i * 40));
  run(w, t, t + 50 + 13 * 40, 10, evs);
  const q = Core.inspectStage(w.stage);
  assert.equal(q.walker.state, "held");
  assert.ok(q.brain.dizzy >= 0.4, `dizzy ${q.brain.dizzy}`);
  assert.ok(q.brain.annoy > before.annoy, "a shake annoys it");
  assert.ok(q.brain.dizzy <= 1);
});

test("LEY29 T-GESTURE: a release throws within the clamps (vx <= 4 W/s, vy <= 8 U/s, spin <= 14 rad/s)", () => {
  const w = makeWorld();
  const t = fallen(w);
  const s = Core.inspectStage(w.stage);
  const evs = [press(s.walker.x, s.walker.y, t + 50)];
  // 600 px per 10 ms: far above every clamp.
  for (let i = 1; i <= 5; i++) evs.push(moveTo(s.walker.x - i * 30, s.walker.y - i * 60, t + 50 + i * 10));
  evs.push(releaseAt(s.walker.x - 150, s.walker.y - 300, t + 111));
  let thrown = null;
  run(w, t, t + 400, 16, evs, () => ({}), () => {
    const q = Core.inspectStage(w.stage);
    if (thrown === null && q.walker.state === "fall") thrown = q.walker;
  });
  assert.ok(thrown, "released low enough to be thrown, not flown home");
  const g = 3.2 * SH;
  assert.ok(Math.abs(thrown.vx) <= 4 * w.bandW + 1e-6, `vx ${thrown.vx}`);
  assert.ok(Math.abs(thrown.vy) <= 8 * w.U + g * 0.05 + 1e-6, `vy ${thrown.vy}`);
  assert.ok(Math.abs(thrown.vrot) <= 14 + 1e-9, `spin ${thrown.vrot}`);
  assert.ok(thrown.vx < 0 && thrown.vy < 0, "thrown the way it was flung");
});

test("LEY29 T-GESTURE: a throw speed comes from the events' t, a lagging step changes nothing", () => {
  const fling = (w, t0) => {
    const s = Core.inspectStage(w.stage);
    const evs = [press(s.walker.x, s.walker.y, t0)];
    // 20 px per 10 ms = 2000 px/s to the right (under the 4 W/s clamp after the 0.7 factor).
    for (let i = 1; i <= 8; i++) evs.push(moveTo(s.walker.x + i * 20, s.walker.y - 40, t0 + 200 + i * 10));
    evs.push(releaseAt(s.walker.x + 160, s.walker.y - 40, t0 + 281));
    return evs;
  };
  const a = makeWorld();
  let ta = fallen(a);
  let vxA = null;
  run(a, ta, ta + 700, 16, fling(a, ta + 50), () => ({}), () => {
    const q = Core.inspectStage(a.stage);
    if (vxA === null && q.walker.state === "fall") vxA = q.walker.vx;
  });
  const b = makeWorld();
  const tb = fallen(b);
  stepWorld(b, tb);
  // Every event of the drag arrives in one step after a 250 ms stall of the GUI thread.
  const all = fling(b, 0).map((e) => ({ type: e.type, x: e.x, y: e.y, t: EPOCH + e.t }));
  stepWorld(b, tb + 250, { events: all });
  const vxB = Core.inspectStage(b.stage).walker.vx;
  assert.ok(vxA !== null && vxA > 0, `fling A vx ${vxA}`);
  assert.ok(Math.abs(vxB - vxA) <= 0.1 * Math.abs(vxA), `same speed from t: ${vxA} vs ${vxB}`);
});

test("LEY29 T-GESTURE: cancel during a drag drops the walker where it is with zero velocity", () => {
  const w = makeWorld();
  const t = fallen(w);
  const s = Core.inspectStage(w.stage);
  const evs = [press(s.walker.x, s.walker.y, t + 50)];
  for (let i = 1; i <= 10; i++) evs.push(moveTo(s.walker.x + i * 20, s.walker.y - i * 30, t + 50 + i * 30));
  run(w, t, t + 700, 16, evs);
  const held = Core.inspectStage(w.stage).walker;
  assert.equal(held.state, "held");
  stepWorld(w, t + 716, { events: [ev("cancel", s.walker.x + 200, s.walker.y - 300, 5000)] });
  const q = Core.inspectStage(w.stage).walker;
  assert.equal(q.state, "fall");
  assert.ok(Math.abs(q.vx) < 1e-9, `vx ${q.vx}`);
  assert.ok(q.vy >= 0 && q.vy <= 3.2 * SH * 0.05 + 1e-6, `vy ${q.vy}`);
  assert.ok(Math.abs(q.x - held.x) < 5, "dropped where it is");
});
