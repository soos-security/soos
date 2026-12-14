// LEY9 T-MOODS and T-CLOCK (spec sections 4.2, 4.3, 5.6): the mood priority alarm > scan =
// intent > bad > miss > ok > sleep > idle, the reaction durations, the eye roll on the third
// wrong password and its resets, sleep after 20 s (8 s at night) and the wake rules, the intent
// double blink every 2.5 s, the alarm and scan looks, the remote-view glance, cross-eyed
// typing, the rare derp, and the clock eggs (night owl, pi orbit at 03:14 only, valentine
// hearts on 14 February only).

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, DAY, NIGHT, PI_TIME, VALENTINE, feed, makeCtrl, drive } from "./helpers.mjs";

const STEP = 16;

/// Ticks from `from` to `to`, returns [t, inspect] samples.
function track(ctrl, from, to, inputAt = () => ({}), step = STEP) {
  const out = [];
  drive(ctrl, from, to, step, inputAt, (t) => out.push([t, Core.inspect(ctrl)]));
  return out;
}

function moodAt(samples, t) {
  let best = null;
  for (const [ts, info] of samples) if (ts <= t) best = info;
  return best?.mood;
}

test("LEY9 T-MOODS: the feed states map to moods", () => {
  for (const [state, mood] of [
    ["idle", "idle"],
    ["scanning", "scan"],
    ["awaiting_intent", "intent"],
  ]) {
    const ctrl = makeCtrl();
    const s = track(ctrl, 0, 1000, () => ({ feed: feed(state) }));
    assert.equal(moodAt(s, 900), mood, state);
  }
  const ctrl = makeCtrl();
  const s = track(ctrl, 0, 1000, () => ({ feed: feed("idle", { alarm: true }) }));
  assert.equal(moodAt(s, 900), "alarm");
  const unknown = makeCtrl();
  const u = track(unknown, 0, 1000, () => ({ feed: feed("bogus") }));
  assert.equal(moodAt(u, 900), "idle", "an unknown state is idle");
});

test("LEY9 T-MOODS: alarm outranks every other input", () => {
  const ctrl = makeCtrl();
  const s = track(ctrl, 0, 4000, (t) => ({
    feed: feed(t < 1000 ? "idle" : "scanning", { alarm: true }),
    passwordRejected: t === 1200 ? 1 : 0,
    unlocking: t === 1600,
    pokes: t === 2000 ? 1 : 0,
    keystrokes: t === 2400 ? 9 : 0,
  }));
  for (const [t, info] of s) if (t >= 100) assert.equal(info.mood, "alarm", `at ${t}`);
  assert.ok(Core.frame(ctrl, 4000).alarm, "the lit colour is the alarm red");
});

test("LEY9 T-MOODS: scan and intent outrank bad, miss and ok", () => {
  for (const [state, mood] of [
    ["scanning", "scan"],
    ["awaiting_intent", "intent"],
  ]) {
    const ctrl = makeCtrl();
    const s = track(ctrl, 0, 4000, (t) => ({
      feed: feed(state),
      passwordRejected: t === 1008 ? 1 : 0,
      unlocking: t === 2000,
    }));
    for (const [t, info] of s) if (t >= 500) assert.equal(info.mood, mood, `${state} at ${t}`);
  }
});

test("LEY9 T-MOODS: bad outranks miss, miss outranks ok, bad outranks ok, ok outranks sleep", () => {
  // not_recognized at 1000 -> miss; a wrong password at 1200 -> bad.
  let ctrl = makeCtrl();
  let s = track(ctrl, 0, 2000, (t) => ({
    feed: feed(t < 1000 ? "idle" : "not_recognized"),
    passwordRejected: t === 1200 ? 1 : 0,
  }));
  assert.equal(moodAt(s, 1100), "miss");
  assert.equal(moodAt(s, 1300), "bad");
  // During miss, unlocking keeps miss.
  ctrl = makeCtrl();
  s = track(ctrl, 0, 2000, (t) => ({
    feed: feed(t < 1000 ? "idle" : "not_recognized"),
    unlocking: t === 1200,
  }));
  assert.equal(moodAt(s, 1400), "miss");
  // During bad, unlocking keeps bad.
  ctrl = makeCtrl();
  s = track(ctrl, 0, 2500, (t) => ({ passwordRejected: t === 496 ? 1 : 0, unlocking: t === 800 }));
  assert.equal(moodAt(s, 1000), "bad");
  // Asleep, unlocking is ok.
  ctrl = makeCtrl();
  s = track(ctrl, 0, 23000, (t) => ({ unlocking: t === 21008 }));
  assert.equal(moodAt(s, 20800), "sleep");
  assert.equal(moodAt(s, 21200), "ok");
});

test("LEY9 T-MOODS: reaction durations miss 1.6 s, bad 1.9 s, ok 2.6 s", () => {
  let ctrl = makeCtrl();
  let s = track(ctrl, 0, 4000, (t) => ({ feed: feed(t < 1008 ? "idle" : "not_recognized") }));
  assert.equal(moodAt(s, 1008 + 1500), "miss");
  assert.equal(moodAt(s, 1008 + 1750), "idle", "miss ends after 1.6 s while the state stays");
  ctrl = makeCtrl();
  s = track(ctrl, 0, 4000, (t) => ({ passwordRejected: t === 1008 ? 1 : 0 }));
  assert.equal(moodAt(s, 1008 + 1800), "bad");
  assert.equal(moodAt(s, 1008 + 2050), "idle");
  ctrl = makeCtrl();
  s = track(ctrl, 0, 5000, (t) => ({ unlocking: t === 1008 }));
  assert.equal(moodAt(s, 1008 + 2500), "ok");
  assert.equal(moodAt(s, 1008 + 2750), "idle");
});

test("LEY9 T-MOODS: the third wrong password in a row rolls the eyes for 2.2 s; the streak is capped at 3", () => {
  const ctrl = makeCtrl();
  const times = [1008, 4000, 7008, 10_000];
  const s = track(ctrl, 0, 13_000, (t) => ({ passwordRejected: times.includes(t) ? 1 : 0 }));
  const at = (t) => s.find(([ts]) => ts >= t)[1];
  assert.equal(at(1100).badStreak, 1);
  assert.equal(at(1100).roll, false);
  assert.equal(at(4100).badStreak, 2);
  assert.equal(at(4100).roll, false);
  assert.equal(at(7100).badStreak, 3);
  assert.equal(at(7100).roll, true, "the third one rolls the eyes");
  assert.equal(moodAt(s, 7008 + 2100), "bad");
  assert.equal(moodAt(s, 7008 + 2350), "idle", "the roll ends after 2.2 s");
  assert.equal(at(10_100).badStreak, 3, "capped at 3");
  assert.equal(at(10_100).roll, true);
  for (const [, info] of s) assert.ok(info.badStreak <= 3);
  // Many rejections in one tick stay capped.
  const burst = makeCtrl();
  const b = track(burst, 0, 1500, (t) => ({ passwordRejected: t === 496 ? 1e9 : 0 }));
  for (const [, info] of b) assert.ok(info.badStreak <= 3);
});

test("LEY9 T-MOODS: the streak resets on ok and after 60 s", () => {
  let ctrl = makeCtrl();
  let s = track(ctrl, 0, 12_000, (t) => ({
    passwordRejected: t === 1008 || t === 4000 || t === 10_000 ? 1 : 0,
    unlocking: t === 7008,
  }));
  let at = (t) => s.find(([ts]) => ts >= t)[1];
  assert.equal(at(4100).badStreak, 2);
  assert.equal(at(10_100).badStreak, 1, "reset by the unlock");
  assert.equal(at(10_100).roll, false);
  ctrl = makeCtrl();
  // Keep awake with a keystroke every 5 s (one keystroke is no cross-eye burst).
  s = track(ctrl, 0, 66_000, (t) => ({
    passwordRejected: t === 1008 || t === 4000 || t === 65_008 ? 1 : 0,
    keystrokes: t % 5008 === 0 ? 1 : 0,
  }));
  at = (t) => s.find(([ts]) => ts >= t)[1];
  assert.equal(at(4100).badStreak, 2);
  assert.equal(at(65_100).badStreak, 1, "reset 60 s after the last wrong password");
});

test("LEY9 T-MOODS: sleep after 20 s without input (8 s at night); pointer, keystroke and feed changes wake", () => {
  let ctrl = makeCtrl();
  let s = track(ctrl, 0, 21_000);
  assert.equal(moodAt(s, 19_500), "idle");
  assert.equal(moodAt(s, 20_500), "sleep");
  ctrl = makeCtrl();
  s = track(ctrl, 0, 9000, () => ({ wall: NIGHT }));
  assert.equal(moodAt(s, 7500), "idle");
  assert.equal(moodAt(s, 8500), "sleep");
  for (const [name, input] of [
    ["pointer", { pointer: { x: 800, y: 300 } }],
    ["keystroke", { keystrokes: 1 }],
    ["feed change", { feed: feed("idle", { remoteView: true }) }],
  ]) {
    ctrl = makeCtrl();
    s = track(ctrl, 0, 22_000, (t) => (t >= 21_008 ? input : {}));
    assert.equal(moodAt(s, 20_900), "sleep", name);
    assert.equal(moodAt(s, 21_100), "idle", `${name} wakes`);
  }
  // Asleep, the dotted z rises: at most 6 at once.
  ctrl = makeCtrl();
  s = track(ctrl, 0, 60_000);
  const zs = s.filter(([t]) => t > 21_000).map(([, info]) => info.z);
  assert.ok(Math.max(...zs) > 0, "z glyphs while asleep");
  assert.ok(Math.max(...zs) <= 6, `at most 6 z, saw ${Math.max(...zs)}`);
});

test("LEY9 T-MOODS: intent shows a slow double blink every 2.5 s, eyes forward, no fx", () => {
  const ctrl = makeCtrl();
  const start = 1000;
  const blink = new Map();
  const s = track(
    ctrl,
    0,
    start + 10_000,
    (t) => ({ feed: feed(t < start ? "idle" : "awaiting_intent") }),
    5,
  );
  for (const [t, info] of s) blink.set(t, info.blink);
  for (let t = start + 2500; t < start + 7500; t += 5) {
    const a = blink.get(t);
    const b = blink.get(t + 2500);
    assert.ok(Math.abs(a - b) < 0.05, `blink(${t}) = ${a} but blink(${t + 2500}) = ${b}: period 2.5 s`);
  }
  let peaks = 0;
  for (let t = start + 2500; t < start + 5000; t += 5) {
    const v = blink.get(t);
    if (v > 0.9 && v >= blink.get(t - 5) && v > blink.get(t + 5)) peaks++;
  }
  assert.equal(peaks, 2, "a double blink per period");
  for (const [t, info] of s) {
    if (t < start + 800) continue;
    assert.ok(Math.abs(info.tgx) < 0.15 && Math.abs(info.tgy) < 0.15, `eyes forward at ${t}`);
  }
  const fr = Core.frame(ctrl, start + 10_000);
  assert.ok(fr.glow.every((g) => g === 0), "no sweep, ripple or spark in intent");
});

test("LEY9 T-MOODS: scan widens the pupils to about 1.3; alarm shrinks them to 0.6 and darts every 220-600 ms", () => {
  let ctrl = makeCtrl();
  let s = track(ctrl, 0, 3000, () => ({ feed: feed("scanning") }));
  for (const [t, info] of s) if (t > 1500) assert.ok(info.pupil > 1.15 && info.pupil < 1.45, `scan pupil ${info.pupil}`);
  ctrl = makeCtrl();
  s = track(ctrl, 0, 8000, () => ({ feed: feed("idle", { alarm: true }) }));
  for (const [t, info] of s) if (t > 1500) assert.ok(info.pupil > 0.5 && info.pupil < 0.7, `alarm pupil ${info.pupil}`);
  const changes = [];
  let last = null;
  for (const [t, info] of s) {
    const key = `${info.tgx},${info.tgy}`;
    if (last !== null && key !== last) changes.push(t);
    last = key;
  }
  assert.ok(changes.length >= 12, `darting saccades: ${changes.length} in 8 s`);
  for (let i = 1; i < changes.length; i++) {
    const gap = changes[i] - changes[i - 1];
    assert.ok(gap >= 220 - STEP && gap <= 600 + STEP, `saccade gap ${gap} ms`);
  }
});

test("LEY9 T-MOODS: remote view adds a 600 ms upward glance every 4-8 s", () => {
  const glances = (remoteView) => {
    const ctrl = makeCtrl();
    const s = track(ctrl, 0, 40_000, (t) => ({
      feed: feed("idle", { remoteView }),
      keystrokes: t % 4992 === 0 ? 1 : 0,
    }));
    const runs = [];
    let since = null;
    for (const [t, info] of s) {
      if (info.remoteGlance && since === null) since = t;
      if (info.remoteGlance) assert.ok(info.tgy < -0.5, `the glance looks up (tgy ${info.tgy})`);
      if (!info.remoteGlance && since !== null) {
        runs.push([since, t - since]);
        since = null;
      }
    }
    return runs;
  };
  const on = glances(true);
  assert.ok(on.length >= 4 && on.length <= 10, `glances in 40 s: ${on.length}`);
  for (const [, d] of on) assert.ok(d >= 600 - 2 * STEP && d <= 600 + 2 * STEP, `glance of ${d} ms`);
  for (let i = 1; i < on.length; i++) {
    const gap = on[i][0] - on[i - 1][0];
    assert.ok(gap >= 4000 - 2 * STEP && gap <= 8000 + 600 + 2 * STEP, `gap ${gap} ms`);
  }
  assert.equal(glances(false).length, 0, "no glance without a remote view");
});

test("LEY9 T-MOODS: seven keystrokes within 1.2 s cross the eyes; slower typing never does", () => {
  const crossed = (count, spacing) => {
    const ctrl = makeCtrl();
    const keyTimes = Array.from({ length: count }, (_, i) => 1008 + i * spacing);
    const s = track(ctrl, 0, 1008 + count * spacing + 500, (t) => ({ keystrokes: keyTimes.includes(t) ? 1 : 0 }));
    return s.some(([, info]) => info.expr === "cross");
  };
  assert.ok(crossed(7, 144), "7 keystrokes in 0.9 s");
  assert.ok(crossed(12, 96), "12 fast keystrokes");
  assert.ok(!crossed(6, 144), "6 keystrokes are not enough");
  assert.ok(!crossed(10, 304), "at most 4 keystrokes in any 1.2 s");
  // Seven at once in one tick also count.
  const ctrl = makeCtrl();
  const s = track(ctrl, 0, 2000, (t) => ({ keystrokes: t === 1008 ? 7 : 0 }));
  assert.ok(s.some(([, info]) => info.expr === "cross"));
});

test("LEY9 T-MOODS: the derp is rare in awake idle", () => {
  const ctrl = makeCtrl({ seed: 11 });
  const s = track(ctrl, 0, 600_000, (t) => ({ keystrokes: t % 4992 === 0 ? 1 : 0 }), 32);
  const derp = s.filter(([, info]) => info.expr === "derp").length;
  assert.ok(derp > 0, "a derp happens in 10 minutes");
  assert.ok(derp / s.length < 0.1, `derp share ${derp / s.length}`);
  assert.ok(s.every(([, info]) => info.mood === "idle"), "kept awake");
});

test("LEY9 T-CLOCK: night owl lids 0.38 and yawns between 00:00 and 05:00 only", () => {
  // The lid level (without blinks) over the third second: [min, max, night flag].
  const lids = (wall) => {
    const ctrl = makeCtrl();
    const s = track(ctrl, 0, 3000, () => ({ wall })).filter(([t]) => t >= 2000);
    const values = s.map(([, info]) => info.lid);
    return [Math.min(...values), Math.max(...values), s[s.length - 1][1].night];
  };
  for (const hour of [0, 2, 4]) {
    const [min, , night] = lids({ ...NIGHT, hour });
    assert.ok(night, `${hour}:30 is night`);
    assert.ok(min > 0.3 && min < 0.45, `night lid ${min} at ${hour}:30`);
  }
  for (const hour of [5, 14, 23]) {
    const [, max, night] = lids({ ...DAY, hour });
    assert.ok(!night, `${hour}:30 is day`);
    assert.ok(max < 0.05, `day lid ${max} at ${hour}:30`);
  }
  const ctrl = makeCtrl();
  const s = track(ctrl, 0, 30_000, (t) => ({ wall: NIGHT, keystrokes: t % 4000 === 0 ? 1 : 0 }));
  assert.ok(s.some(([, info]) => info.expr === "yawn"), "yawns at night");
  const day = makeCtrl();
  const d = track(day, 0, 30_000, (t) => ({ keystrokes: t % 4000 === 0 ? 1 : 0 }));
  assert.ok(!d.some(([, info]) => info.expr === "yawn"), "no yawn by day");
});

test("LEY9 T-CLOCK: the pi orbit runs at 03:14 only, at most once per 15 s", () => {
  const orbits = (wall) => {
    const ctrl = makeCtrl();
    const s = track(ctrl, 0, 31_000, (t) => ({ wall, keystrokes: t % 4000 === 0 ? 1 : 0 }));
    const starts = [];
    let prev = null;
    for (const [t, info] of s) {
      if (info.expr === "orbit" && prev !== "orbit") starts.push(t);
      prev = info.expr;
    }
    return starts;
  };
  const starts = orbits(PI_TIME);
  assert.ok(starts.length >= 2, `orbits at 03:14: ${starts}`);
  for (let i = 1; i < starts.length; i++) assert.ok(starts[i] - starts[i - 1] >= 15_000 - STEP, `gap ${starts[i] - starts[i - 1]}`);
  assert.deepEqual(orbits({ ...PI_TIME, minute: 15 }), [], "not at 03:15");
  assert.deepEqual(orbits({ ...PI_TIME, hour: 15 }), [], "not at 15:14");
  assert.deepEqual(orbits(DAY), []);
});

test("LEY9 T-CLOCK: valentine heart pupils on 14 February only", () => {
  const hearts = (wall) => {
    const ctrl = makeCtrl();
    let n = 0;
    drive(ctrl, 0, 5000, STEP, () => ({ wall }), (t) => {
      if (t % 160 !== 0) return;
      const fr = Core.frame(ctrl, t);
      for (let i = 0; i < fr.count; i++) if (fr.cls[i] === Core.CLASS.HEART) n++;
    });
    return n;
  };
  assert.ok(hearts(VALENTINE) > 0, "heart pupils on 14 February");
  assert.equal(hearts({ ...VALENTINE, day: 13 }), 0);
  assert.equal(hearts({ ...VALENTINE, month: 3 }), 0);
  assert.equal(hearts(DAY), 0);
});

test("LEY9 T-MOODS: wake after sleep blinks", () => {
  const ctrl = makeCtrl();
  const s = track(ctrl, 0, 22_000, (t) => (t >= 21_008 ? { pointer: { x: 900, y: 200 } } : {}));
  assert.equal(moodAt(s, 20_900), "sleep");
  const after = s.filter(([t]) => t >= 21_008 && t < 21_600).map(([, info]) => info.blink);
  assert.ok(Math.max(...after) > 0.5, "a blink on waking");
});
