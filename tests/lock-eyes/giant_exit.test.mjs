// PR C of the lock-screen mascot (GitHub #840, spec AI/architect_spec_lock_eyes_mascot.md
// sections 0.2, 7.4 and 11.1): T-GIANT-EXIT (LEY48).
//
// Owner ruling M10 and its safeguards: pushing the wall up or a double tap shrinks it; the
// first key (any key) starts a 400 ms shrink in the same step; a wrong password, a new feed
// state other than idle and the remote view shrink it the same way; unlocking removes it in the
// same step; a locker that stops declaring its hooks shrinks it; the intruder alarm does not
// (red eyes, it stays until a key).

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, feed, makeGiantWorld, gstep, grun, ev, enterLive, pull, trng } from "./giant_helpers.mjs";

function live() {
  const w = makeGiantWorld();
  grun(w, 400);
  assert.equal(enterLive(w).phase, "live");
  return w;
}

const phase = (w) => Core.inspectGiant(w.stage).phase;
const mode = (w) => Core.stageMode(w.stage);

test("LEY48 T-GIANT-EXIT: the first keystroke starts a 400 ms shrink in that very step", () => {
  const w = live();
  gstep(w, w.t + 33, { keystrokes: 1 });
  const g = Core.inspectGiant(w.stage);
  assert.equal(g.phase, "out");
  assert.equal(g.outMs, 400);
  grun(w, w.t + 433);
  assert.equal(mode(w), "notch", "gone within 400 ms (plus one step)");
  assert.equal(Core.wallShown(w.stage), false);
});

test("LEY48 T-GIANT-EXIT: 30 random keystroke bursts each shrink the wall", () => {
  const rnd = trng(48);
  const w = makeGiantWorld();
  grun(w, 300);
  for (let i = 0; i < 30; i++) {
    grun(w, w.t + 1100);
    assert.equal(pull(w, w.surfaceH * (0.4 + 0.3 * rnd()), 200 + rnd() * 400), "giant", `burst ${i}: entered`);
    grun(w, w.t + 400 + rnd() * 4000);
    const n = 1 + Math.floor(rnd() * 7);
    for (let k = 0; k < n; k++) {
      gstep(w, w.t + 33, { keystrokes: 1 + Math.floor(rnd() * 3) });
      if (k === 0) assert.equal(phase(w), "out", `burst ${i}: the first key shrinks`);
    }
    grun(w, w.t + 500);
    assert.equal(mode(w), "notch", `burst ${i}: gone`);
  }
});

test("LEY48 T-GIANT-EXIT: a key during the grow shrinks from the outline it has, in 400 ms", () => {
  const w = makeGiantWorld();
  grun(w, 400);
  pull(w, w.surfaceH * 0.45, 300);
  grun(w, w.t + 300);
  const before = Core.stageWall(w.stage).shownDots;
  gstep(w, w.t + 33, { keystrokes: 1 });
  assert.equal(phase(w), "out");
  const after = Core.stageWall(w.stage).shownDots;
  assert.ok(Math.abs(after - before) < before * 0.35, `no jump to the full wall (${before} -> ${after})`);
  grun(w, w.t + 450);
  assert.equal(mode(w), "notch");
});

test("LEY48 T-GIANT-EXIT: a key during a pull springs it back and its release is refused", () => {
  const w = makeGiantWorld();
  grun(w, 400);
  const x = w.surfaceW / 2;
  const y = w.bandH * 0.35;
  gstep(w, 433, { events: [ev("press", x, y, 420), ev("move", x, y + 300, 430)] });
  assert.ok(Core.inspectGiant(w.stage).pulling);
  gstep(w, 466, { keystrokes: 1, events: [ev("move", x, y + 600, 460)] });
  assert.ok(!Core.inspectGiant(w.stage).pulling, "the key ended the pull");
  assert.ok(Core.inspectGiant(w.stage).springing, "it springs back");
  gstep(w, 499, { events: [ev("release", x, y + 600, 490)] });
  assert.equal(mode(w), "notch", "the release is refused");
  assert.equal(w.pokes, 0);
});

test("LEY48 T-GIANT-EXIT: push the wall up past 35 % shrinks it (2 s); short of it, it falls back", () => {
  const w = live();
  const x = 600;
  const y = 900;
  gstep(w, w.t + 33, { events: [ev("press", x, y, w.t + 10)] });
  for (let k = 1; k <= 6; k++) gstep(w, w.t + 33, { events: [ev("move", x, y - k * 30, w.t + 10)] });
  assert.ok(Core.inspectGiant(w.stage).pulling, "pushing");
  gstep(w, w.t + 300, { events: [ev("release", x, y - 180, w.t + 290)] });
  assert.equal(phase(w), "live", "180 px slowly is short: it falls back");
  assert.ok(Core.inspectGiant(w.stage).springing);
  grun(w, w.t + 400);
  assert.ok(!Core.inspectGiant(w.stage).springing, "fallen back within 320 ms");
  gstep(w, w.t + 33, { events: [ev("press", x, y, w.t + 10)] });
  for (let k = 1; k <= 10; k++) gstep(w, w.t + 33, { events: [ev("move", x, y - k * 60, w.t + 10)] });
  gstep(w, w.t + 33, { events: [ev("release", x, y - 600, w.t + 20)] });
  const g = Core.inspectGiant(w.stage);
  assert.equal(g.phase, "out");
  assert.equal(g.outMs, 2000);
  grun(w, w.t + 2100);
  assert.equal(mode(w), "notch");
});

test("LEY48 T-GIANT-EXIT: a double tap (400 ms, 12 px) shrinks it, also across a step boundary; slow taps are two ripples", () => {
  for (const split of [false, true]) {
    const w = live();
    const t = w.t;
    if (split) {
      gstep(w, t + 33, { events: [ev("press", 500, 500, t + 5), ev("release", 500, 500, t + 30)] });
      gstep(w, t + 66, { events: [ev("press", 505, 504, t + 40), ev("release", 505, 504, t + 60)] });
    } else {
      gstep(w, t + 33, { events: [ev("press", 500, 500, t + 2), ev("release", 500, 500, t + 10), ev("press", 506, 498, t + 15), ev("release", 506, 498, t + 25)] });
    }
    assert.equal(phase(w), "out", split ? "split" : "one step");
    assert.equal(Core.inspectGiant(w.stage).outMs, 2000);
  }
  const s = live();
  gstep(s, s.t + 33, { events: [ev("press", 500, 500, s.t + 5), ev("release", 500, 500, s.t + 10)] });
  assert.equal(Core.inspectGiant(s.stage).waves, 1, "the first tap's ripple, at once");
  const t1 = s.t;
  grun(s, t1 + 600);
  gstep(s, s.t + 33, { events: [ev("press", 500, 500, t1 + 620), ev("release", 500, 500, t1 + 625)] });
  assert.equal(phase(s), "live", "600 ms apart: no exit");
  assert.equal(Core.inspectGiant(s.stage).waves, 2, "two ripples");
  const far = live();
  gstep(far, far.t + 33, { events: [ev("press", 500, 500, far.t + 2), ev("release", 500, 500, far.t + 10), ev("press", 540, 500, far.t + 15), ev("release", 540, 500, far.t + 25)] });
  assert.equal(phase(far), "live", "40 px apart: no exit");
});

test("LEY48 T-GIANT-EXIT: a wrong password, a new feed state and the remote view shrink it in the same step", () => {
  const cases = [
    ["passwordRejected", (w) => ({ passwordRejected: 1 })],
    ["scanning", (w) => { w.feed = feed("scanning"); return {}; }],
    ["not_recognized", (w) => { w.feed = feed("not_recognized"); return {}; }],
    ["awaiting_intent", (w) => { w.feed = feed("awaiting_intent"); return {}; }],
    ["remote_view", (w) => { w.feed = feed("idle", { remoteView: true }); return {}; }],
    ["lockerHooks false", (w) => { w.hooks = false; return {}; }],
  ];
  for (const [name, fn] of cases) {
    const w = live();
    gstep(w, w.t + 33, fn(w));
    const g = Core.inspectGiant(w.stage);
    assert.equal(g.phase, "out", name);
    assert.equal(g.outMs, 400, name);
    grun(w, w.t + 450);
    assert.equal(mode(w), "notch", name);
  }
});

test("LEY48 T-GIANT-EXIT: unlocking removes the wall in the same step, with no animation", () => {
  for (const when of ["in", "live", "out"]) {
    const w = makeGiantWorld();
    grun(w, 400);
    pull(w, w.surfaceH * 0.5, 300);
    if (when !== "in") grun(w, w.t + 3000);
    if (when === "out") gstep(w, w.t + 33, { keystrokes: 1 });
    gstep(w, w.t + 33, { unlocking: true });
    assert.equal(mode(w), "notch", when);
    assert.equal(Core.wallShown(w.stage), false, `${when}: no wall in that step`);
    assert.equal(Core.stageWall(w.stage).shownDots, 0);
  }
});

test("LEY48 T-GIANT-EXIT: the intruder alarm keeps the wall (red eyes) for 10 minutes; the first key shrinks it", () => {
  const w = live();
  w.feed = feed("idle", { alarm: true });
  const end = w.t + 600_000;
  for (let t = w.t + 33; t <= end; t += 100) {
    gstep(w, t);
    if (t % 30000 < 100) {
      assert.equal(mode(w), "giant", `still giant at ${t}`);
      assert.equal(Core.inspectGiant(w.stage).alarm, true);
    }
  }
  const W = Core.stageWall(w.stage);
  assert.equal(W.pools.find((p) => p.def.name === "lit").tint, "red", "the lit dots are red");
  assert.equal(W.pools.find((p) => p.def.name === "lit").opacity, 1, "steady, never flashing");
  gstep(w, w.t + 33, { keystrokes: 1 });
  assert.equal(phase(w), "out");
});

test("LEY48 T-GIANT-EXIT: a persistent scan neither shrinks the wall nor holds its scan look", () => {
  const w = makeGiantWorld();
  w.feed = feed("scanning");
  grun(w, 6000);
  pull(w, w.surfaceH * 0.5, 300);
  grun(w, w.t + 20000);
  assert.equal(phase(w), "live");
  assert.equal(Core.inspectGiant(w.stage).mood, "idle", "the scan reaction is over");
  w.feed = feed("not_recognized");
  gstep(w, w.t + 33);
  assert.equal(phase(w), "out", "a new state still shrinks it");
});
