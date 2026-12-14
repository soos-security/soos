// LEY13 T-PACE (spec sections 3.5, 5.10, C3): 33 ms during reactions, scan, alarm, pokes and
// pointer follow; 50 ms awake idle; 100 ms asleep; no frame timer and no 1 s clock timer in
// deep sleep (300 s without input or feed change; clock eggs never wake it) or while the eyes
// are off; the watchdog drops to 10 fps after 5 consecutive frames over 50 ms and faults after
// 5 more, for the rest of the lock.

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, DAY, feed, makeCtrl, drive } from "./helpers.mjs";

function at(ctrl, t) {
  return Core.frameInterval(ctrl, t);
}

test("LEY13 T-PACE: 50 ms awake idle, 33 ms for scan, alarm and reactions, 100 ms asleep", () => {
  let ctrl = makeCtrl();
  drive(ctrl, 0, 5000, 16);
  assert.equal(at(ctrl, 5000), 50, "awake idle");
  assert.ok(Core.clockTimerActive(ctrl, 5000));
  for (const [name, input] of [
    ["scan", { feed: feed("scanning") }],
    ["alarm", { feed: feed("idle", { alarm: true }) }],
  ]) {
    ctrl = makeCtrl();
    drive(ctrl, 0, 3000, 16, () => input);
    assert.equal(at(ctrl, 3000), 33, name);
  }
  for (const [name, input] of [
    ["bad", { passwordRejected: 1 }],
    ["ok", { unlocking: true }],
    ["miss", { feed: feed("not_recognized") }],
    ["poke", { pokes: 1 }],
    ["pointer follow", { pointer: { x: 700, y: 300 } }],
  ]) {
    ctrl = makeCtrl();
    drive(ctrl, 0, 2512, 16, (t) => (t === 2000 || (name === "miss" && t >= 2000) ? input : {}));
    assert.equal(at(ctrl, 2512), 33, `${name} reaction`);
  }
  // Pointer follow lasts 2.5 s, then idle pacing again.
  ctrl = makeCtrl();
  drive(ctrl, 0, 6000, 16, (t) => (t === 2000 ? { pointer: { x: 700, y: 300 } } : {}));
  assert.equal(at(ctrl, 6000), 50, "after the follow");
  ctrl = makeCtrl();
  drive(ctrl, 0, 25_000, 16);
  assert.equal(Core.inspect(ctrl).mood, "sleep");
  assert.equal(at(ctrl, 25_000), 100, "asleep");
  assert.ok(Core.clockTimerActive(ctrl, 25_000), "the clock timer runs while only asleep");
});

test("LEY13 T-PACE: deep sleep after 300 s stops both timers; clock eggs never wake it; input does", () => {
  const ctrl = makeCtrl();
  // Minute ticks of the wall clock (and 03:14) are not inputs.
  const wallAt = (t) => ({ ...DAY, hour: 3, minute: 10 + Math.floor(t / 60_000) });
  drive(ctrl, 0, 299_000, 32, (t) => ({ wall: wallAt(t) }));
  assert.equal(at(ctrl, 299_000), 100, "asleep, not yet deep");
  assert.ok(Core.clockTimerActive(ctrl, 299_000));
  drive(ctrl, 299_008, 301_000, 16, (t) => ({ wall: wallAt(t) }));
  assert.equal(Core.inspect(ctrl).deepSleep, true);
  assert.equal(at(ctrl, 301_000), 0, "no frame timer in deep sleep");
  assert.equal(Core.clockTimerActive(ctrl, 301_000), false, "no clock timer in deep sleep");
  Core.tick(ctrl, 400_000, { feed: feed(), wall: { ...DAY, hour: 3, minute: 14 } });
  assert.equal(at(ctrl, 400_000), 0, "a clock egg never wakes deep sleep");
  Core.tick(ctrl, 401_000, { feed: feed(), wall: DAY, pointer: { x: 500, y: 200 } });
  assert.ok(at(ctrl, 401_000) > 0, "a pointer wakes");
  assert.ok(Core.clockTimerActive(ctrl, 401_000));
  assert.equal(Core.inspect(ctrl).deepSleep, false);

  const fed = makeCtrl();
  drive(fed, 0, 302_000, 32);
  assert.equal(at(fed, 302_000), 0);
  Core.tick(fed, 302_016, { feed: feed("scanning"), wall: DAY });
  assert.equal(at(fed, 302_016), 33, "a feed change wakes into the scan");
  const typed = makeCtrl();
  drive(typed, 0, 302_000, 32);
  Core.tick(typed, 302_016, { feed: feed(), wall: DAY, keystrokes: 1 });
  assert.ok(at(typed, 302_016) > 0, "a keystroke wakes");
});

test("LEY13 T-PACE: no timer while the eyes are off", () => {
  const ctrl = makeCtrl();
  drive(ctrl, 0, 2000, 16, () => ({ feed: feed("scanning", { eyes: 0 }) }));
  assert.equal(at(ctrl, 2000), 0);
  assert.equal(Core.clockTimerActive(ctrl, 2000), false);
  drive(ctrl, 2000, 3000, 16, () => ({ feed: feed("scanning") }));
  assert.equal(at(ctrl, 3000), 33, "back on");
});

test("LEY13 T-PACE: the watchdog drops to 10 fps after 5 slow frames and faults after 5 more", () => {
  const ctrl = makeCtrl();
  drive(ctrl, 0, 2000, 16, () => ({ feed: feed("scanning") }));
  for (let i = 0; i < 4; i++) Core.reportFrameCost(ctrl, 51);
  Core.reportFrameCost(ctrl, 10);
  assert.equal(Core.inspect(ctrl).degraded, false, "4 slow frames then a fast one");
  assert.equal(at(ctrl, 2000), 33);
  for (let i = 0; i < 5; i++) Core.reportFrameCost(ctrl, 51);
  assert.equal(Core.inspect(ctrl).degraded, true);
  assert.equal(at(ctrl, 2000), 100, "10 fps");
  assert.equal(Core.inspect(ctrl).faulted, false);
  for (let i = 0; i < 4; i++) Core.reportFrameCost(ctrl, 80);
  assert.equal(Core.inspect(ctrl).faulted, false);
  Core.reportFrameCost(ctrl, 80);
  assert.equal(Core.inspect(ctrl).faulted, true, "5 more slow frames fault");
  assert.equal(at(ctrl, 2000), 0);
  assert.equal(Core.clockTimerActive(ctrl, 2000), false);
  drive(ctrl, 2000, 4000, 16, () => ({ feed: feed("scanning"), pointer: { x: 500, y: 100 } }));
  assert.equal(Core.inspect(ctrl).faulted, true, "faulted for the rest of this lock");
  assert.equal(at(ctrl, 4000), 0);
  // 50 ms exactly is not slow; non-finite costs count as slow.
  const edge = makeCtrl();
  drive(edge, 0, 500, 16);
  for (let i = 0; i < 10; i++) Core.reportFrameCost(edge, 50);
  assert.equal(Core.inspect(edge).degraded, false, "50 ms is the bound, not over it");
  for (let i = 0; i < 5; i++) Core.reportFrameCost(edge, NaN);
  assert.equal(Core.inspect(edge).degraded, true, "a non-finite cost counts as slow");
});

test("LEY13 T-PACE: reduced motion keeps the same intervals", () => {
  const ctrl = makeCtrl({ reduced: true });
  drive(ctrl, 0, 5000, 16);
  assert.equal(at(ctrl, 5000), 50);
  drive(ctrl, 5000, 7000, 16, () => ({ feed: feed("scanning") }));
  assert.equal(at(ctrl, 7000), 33);
});
