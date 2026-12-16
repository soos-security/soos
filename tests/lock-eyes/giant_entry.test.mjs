// PR C of the lock-screen mascot (GitHub #840, spec AI/architect_spec_lock_eyes_mascot.md
// sections 3.3, 7.1 and 11.1): T-GIANT-ENTRY (LEY46) and T-PULL-POKE (LEY47).
//
// Giant mode is entered only by pulling the notch down like a blind: past 35 % of the screen
// height or on a flick (with at least 5 % of travel), else it springs back. Every gate of
// section 7.1 refuses it, it never starts by itself (24 simulated hours of every other input),
// never from the companion, and the pull never swallows a poke (the v26 regression).

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { Core, DAY, feed, makeGiantWorld, gstep, grun, ev, notchPoint, pull, trng } from "./giant_helpers.mjs";
import { VALENTINE } from "./helpers.mjs";

const CORE = new URL("../../packaging/quickshell/SoosLockEyes/core/", import.meta.url);

test("LEY46 T-GIANT-ENTRY: a pull past 35 % of the height enters giant mode", () => {
  const w = makeGiantWorld();
  grun(w, 500);
  assert.equal(pull(w, w.surfaceH * 0.45, 600), "giant");
  const g = Core.inspectGiant(w.stage);
  assert.equal(g.phase, "in");
  assert.ok(g.wallOn, "the wall shows in the release step");
  assert.equal(g.entries, 1);
  grun(w, w.t + 3000);
  assert.equal(Core.inspectGiant(w.stage).phase, "live");
});

test("LEY46 T-GIANT-ENTRY: a short slow pull springs back (750 ms) and never enters", () => {
  const w = makeGiantWorld();
  grun(w, 500);
  assert.equal(pull(w, w.surfaceH * 0.2, 900), "notch");
  const g = Core.inspectGiant(w.stage);
  assert.ok(g.springing, "it springs back");
  assert.ok(g.wallOn, "the pull view shows while it springs back");
  grun(w, w.t + 800);
  const h = Core.inspectGiant(w.stage);
  assert.ok(!h.springing && !h.wallOn, "back in the notch after 750 ms");
  assert.equal(h.entries, 0);
  assert.equal(w.pokes, 0, "a pull is no poke");
});

test("LEY46 T-GIANT-ENTRY: a flick (fast, with at least 5 % of travel) enters; an 8 px jitter never does", () => {
  const w = makeGiantWorld();
  grun(w, 500);
  // 25 % of the height (under the 35 % threshold) in 60 ms: about 4 heights per second.
  const q = notchPoint(w);
  const d = w.surfaceH * 0.25;
  gstep(w, 533, { events: [ev("press", q.x, q.y, 520), ev("move", q.x, q.y + d * 0.4, 550)] });
  gstep(w, 566, { events: [ev("release", q.x, q.y + d, 580)] });
  assert.equal(Core.stageMode(w.stage), "giant");
  // The same travel, slowly: it springs back.
  const s = makeGiantWorld();
  grun(s, 500);
  assert.equal(pull(s, s.surfaceH * 0.25, 900), "notch");
  const j = makeGiantWorld();
  grun(j, 500);
  const p = notchPoint(j);
  gstep(j, 533, { events: [ev("press", p.x, p.y, 520), ev("move", p.x, p.y + 8, 522), ev("release", p.x, p.y + 8, 523)] });
  assert.equal(Core.stageMode(j.stage), "notch", "8 px in 3 ms is below the flick's minimum travel");
  assert.equal(Core.inspectGiant(j.stage).entries, 0);
});

test("LEY46 T-GIANT-ENTRY: every gate of section 7.1 refuses the pull (it springs back, nothing enters)", () => {
  const cases = [
    ["no lockerHooks", { hooks: false }, (w) => w],
    ["reduced motion", { reduced: true }, (w) => w],
    ["alarm", {}, (w) => { w.feed = feed("idle", { alarm: true }); return w; }],
    ["remote view", {}, (w) => { w.feed = feed("idle", { remoteView: true }); return w; }],
    ["not recognized", {}, (w) => { w.feed = feed("not_recognized"); return w; }],
    ["awaiting intent", {}, (w) => { w.feed = feed("awaiting_intent"); return w; }],
    ["fresh scan", {}, (w) => { w.feed = feed("scanning"); return w; }],
  ];
  for (const [name, opts, prep] of cases) {
    const w = prep(makeGiantWorld(opts));
    grun(w, 600);
    pull(w, w.surfaceH * 0.5, 600);
    assert.equal(Core.stageMode(w.stage), "notch", name);
    assert.equal(Core.inspectGiant(w.stage).entries, 0, name);
  }
  // A wrong password (band mood "bad") refuses it too.
  const w = makeGiantWorld();
  grun(w, 500);
  gstep(w, 533, { passwordRejected: 1 });
  pull(w, w.surfaceH * 0.5, 300);
  assert.equal(Core.stageMode(w.stage), "notch", "wrong password");
  // Within 1 s of the last exit (photosensitivity): refused; after it: allowed.
  const r = makeGiantWorld();
  grun(r, 300);
  pull(r, r.surfaceH * 0.5, 200);
  grun(r, r.t + 2600);
  gstep(r, r.t + 33, { keystrokes: 1 });
  grun(r, r.t + 500);
  assert.equal(Core.stageMode(r.stage), "notch");
  const exitAt = Core.inspectGiant(r.stage).lastExit;
  pull(r, r.surfaceH * 0.5, 100);
  assert.ok(r.t - exitAt < 1000);
  assert.equal(Core.stageMode(r.stage), "notch", "re-entry within 1 s is refused");
  grun(r, r.t + 1500);
  assert.equal(pull(r, r.surfaceH * 0.5, 200), "giant", "allowed again after 1 s");
});

test("LEY46 T-GIANT-ENTRY: a scan that persists (the host keeps reporting it) does not block the pull", () => {
  const w = makeGiantWorld();
  w.feed = feed("scanning");
  grun(w, 6000);
  assert.equal(pull(w, w.surfaceH * 0.5, 400), "giant", "a scan older than GIANT_SCAN_REACT_MS");
  grun(w, w.t + 3000);
  assert.equal(Core.inspectGiant(w.stage).phase, "live", "and the persistent scan does not shrink it");
});

test("LEY46 T-GIANT-ENTRY: never from the companion (the QML's companion flag, the stage's walker)", () => {
  const w = makeGiantWorld();
  grun(w, 500);
  pull(w, w.surfaceH * 0.5, 400, { companion: true });
  // The QML hands the companion its own events: the stage sees none while it is out. Even when
  // a pull reaches the stage with the companion flag set, the paw stays off and, here, the
  // notch is the only press target; the stage's own companion mode has no notch to press.
  const s = makeGiantWorld();
  for (let i = 0; i < 5; i++) {
    const p = notchPoint(s);
    gstep(s, 100 + i * 200, { events: [ev("press", p.x, p.y, 80 + i * 200), ev("release", p.x, p.y, 90 + i * 200)] });
  }
  grun(s, 2000);
  assert.equal(Core.stageMode(s.stage), "companion");
  pull(s, s.surfaceH * 0.5, 300);
  assert.notEqual(Core.stageMode(s.stage), "giant");
  assert.equal(Core.inspectGiant(s.stage).entries, 0);
});

test("LEY46 T-GIANT-ENTRY: 24 simulated hours of every other input never enter giant mode", () => {
  const w = makeGiantWorld();
  const rnd = trng(46);
  const states = ["idle", "scanning", "not_recognized", "awaiting_intent"];
  const DAYMS = 24 * 3600 * 1000;
  for (let t = 250; t <= DAYMS; t += 250) {
    const input = {};
    const r = rnd();
    if (r < 0.002) w.feed = feed(states[Math.floor(rnd() * 4)], { alarm: rnd() < 0.2, remoteView: rnd() < 0.1 });
    else if (r < 0.004) input.keystrokes = 1 + Math.floor(rnd() * 3);
    else if (r < 0.005) input.passwordRejected = 1;
    else if (r < 0.006) input.unlocking = true;
    if (rnd() < 0.003) {
      // A tap somewhere (the notch included): never a pull.
      const x = rnd() < 0.5 ? w.surfaceW / 2 : rnd() * w.surfaceW;
      const y = rnd() < 0.5 ? w.bandH * 0.3 : rnd() * w.surfaceH;
      input.events = [ev("press", x, y, t - 30), ev("release", x, y, t - 20)];
    }
    if (rnd() < 0.05) {
      input.pointer = { x: rnd() * w.surfaceW, y: rnd() * w.surfaceH };
      input.pointerInside = true;
    }
    input.wall = t % 3_600_000 < 60_000 ? VALENTINE : DAY;
    gstep(w, t, input);
    if (t % 60000 === 0) assert.notEqual(Core.stageMode(w.stage), "giant", `entered at ${t} ms`);
  }
  assert.equal(Core.inspectGiant(w.stage).entries, 0);
});

test("LEY46 T-GIANT-ENTRY static: the only call of enterGiant is the gesture core's", () => {
  const strip = (s) => s.replace(/\/\/.*$/gm, "").replace(/\/\*[\s\S]*?\*\//g, "");
  for (const name of readdirSync(CORE).filter((n) => n.endsWith(".mjs"))) {
    const code = strip(readFileSync(new URL(name, CORE), "utf8"));
    const calls = [...code.matchAll(/enterGiant\s*\(/g)].length;
    if (name === "gesture.mjs") assert.equal(calls, 1, "one call site in gesture.mjs");
    else if (name === "stage.mjs") {
      assert.equal(calls, 2, "stage.mjs defines enterGiant and hands it to the gesture core only");
      assert.match(code, /function enterGiant\s*\(/);
      assert.match(code, /enterGiant: \(k\) => enterGiant\(/);
    } else assert.equal(calls, 0, `${name} never calls enterGiant`);
  }
  const startCalls = (n) => [...strip(readFileSync(new URL(n, CORE), "utf8")).matchAll(/\.startGiant\s*\(/g)].length;
  assert.equal(startCalls("stage.mjs"), 1, "startGiant runs only inside enterGiant");
  for (const n of readdirSync(CORE).filter((x) => x.endsWith(".mjs") && x !== "stage.mjs")) assert.equal(startCalls(n), 0, n);
});

// ---------------------------------------------------------------------------------------------
// LEY47 T-PULL-POKE: the pull never swallows a poke (mockup v26 regression).
// ---------------------------------------------------------------------------------------------

test("LEY47 T-PULL-POKE: with the pull enabled, a tap on the notch pokes in its release step", () => {
  for (const d of [0, 3, 6]) {
    const w = makeGiantWorld();
    grun(w, 500);
    const p = notchPoint(w);
    gstep(w, 533, { events: [ev("press", p.x, p.y, 520)] });
    assert.equal(w.pokes, 0);
    const bin = gstep(w, 566, { events: [ev("release", p.x, p.y + d, 560)] });
    assert.equal(bin.pokes, 1, `${d} px: the poke is in the release step`);
    assert.equal(Core.stageMode(w.stage), "notch");
  }
});

test("LEY47 T-PULL-POKE: five taps within 4 s still make the band fall; two taps in one step are two pokes", () => {
  const w = makeGiantWorld();
  grun(w, 500);
  const p = notchPoint(w);
  const bin = gstep(w, 533, { events: [ev("press", p.x, p.y, 501), ev("release", p.x, p.y, 505), ev("press", p.x, p.y, 510), ev("release", p.x, p.y, 515)] });
  assert.equal(bin.pokes, 2);
  for (let i = 0; i < 3; i++) gstep(w, 800 + i * 300, { events: [ev("press", p.x, p.y, 780 + i * 300), ev("release", p.x, p.y, 790 + i * 300)] });
  assert.equal(w.pokes, 5);
  assert.equal(Core.inspect(w.band).expr, "squeeze");
  assert.equal(Core.takeFallRequest(w.band), true, "the fifth poke asks for the fall");
});

test("LEY47 T-PULL-POKE: 7 px down then a short release is no poke and springs back", () => {
  const w = makeGiantWorld();
  grun(w, 500);
  const p = notchPoint(w);
  gstep(w, 533, { events: [ev("press", p.x, p.y, 520), ev("move", p.x, p.y + 7, 525)] });
  assert.ok(Core.inspectGiant(w.stage).pulling, "7 px down is a pull");
  gstep(w, 566, { events: [ev("release", p.x, p.y + 7, 900)] });
  assert.equal(w.pokes, 0);
  assert.ok(Core.inspectGiant(w.stage).springing);
  assert.equal(Core.stageMode(w.stage), "notch");
});

test("LEY47 T-PULL-POKE: presses outside the notch (and the wall when it is not live) reach the locker", () => {
  const w = makeGiantWorld();
  grun(w, 500);
  assert.equal(Core.stageAccepts(w.stage, 100, 500), false, "the field area");
  assert.equal(Core.stageAccepts(w.stage, w.surfaceW / 2, w.bandH * 0.4), true, "the notch");
  pull(w, w.surfaceH * 0.5, 300);
  assert.equal(Core.inspectGiant(w.stage).phase, "in");
  assert.equal(Core.stageAccepts(w.stage, 100, 500), false, "the growing wall takes no press");
  grun(w, w.t + 3000);
  assert.equal(Core.stageAccepts(w.stage, 100, 500), true, "the live wall takes presses");
  gstep(w, w.t + 33, { keystrokes: 1 });
  assert.equal(Core.stageAccepts(w.stage, 100, 500), false, "the shrinking wall lets them pass");
  grun(w, w.t + 500);
  assert.equal(Core.stageAccepts(w.stage, 100, 500), false, "back in the notch");
});
