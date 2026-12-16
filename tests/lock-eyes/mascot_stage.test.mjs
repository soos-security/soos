// PR B1a of the lock-screen mascot (GitHub #840, spec AI/architect_spec_lock_eyes_mascot.md
// revision 3): the stage controller.
//
// - LEY20 T-FALL (section 4.3): the 5th poke on the notch makes the stage take the band's fall
//   request in the next step; the notch peels off (wobble), falls as it turns into the padlock
//   and lands; the band is hidden while fallen; 4 pokes never; reduced motion never.
// - LEY26 T-HOME (section 4.7): a drop above 34 % of the height flies home and spreads into the
//   notch; `home` weighs 0 before 40 s on the floor; the stage watchdog sends it home at once.
// - LEY30 T-STAGE (sections 2.3, 9.1-9.3): the single Canvas switches geometry only on a mode
//   change; bounds under 10-minute storms with non-finite events; pacing; the stage watchdog
//   (15 fps cap, then home) on its own cost channel, never PR A's band watchdog.
// - LEY31 T-RM-STAGE (sections 4.7, 8, owner ruling O1): in reduced motion the stage is never
//   entered.

import { test } from "node:test";
import assert from "node:assert/strict";
import {
  Core,
  SW,
  SH,
  makeWorld,
  stepWorld,
  run,
  fallTaps,
  fallen,
  notchPoint,
  tapEvents,
  press,
  moveTo,
  releaseAt,
  testRng,
  allFinite,
  EPOCH,
} from "./mascot_helpers.mjs";

const sameRect = (a, b, tol = 1) =>
  Math.abs(a.x - b.x) <= tol && Math.abs(a.y - b.y) <= tol && Math.abs(a.w - b.w) <= tol && Math.abs(a.h - b.h) <= tol;

/// The companion Canvas (owner ruling of 2026-12-15 on Q6): inside the surface, around the
/// walker's drawn box, and smaller than the surface.
function boundsCompanion(r, bbox) {
  return (
    r.x >= 0 && r.y >= 0 && r.x + r.w <= SW && r.y + r.h <= SH &&
    r.x <= bbox.x && r.y <= bbox.y && r.x + r.w >= bbox.x + bbox.w && r.y + r.h >= bbox.y + bbox.h &&
    r.w * r.h < SW * SH
  );
}

function bandRect(w) {
  return { x: w.bandX, y: 0, w: w.bandW, h: w.bandH };
}

/// Drags the walker from its body centre to (x, y) over `ms`, holds `hold` ms, releases.
function dragWalker(w, from, x, y, ms = 300, hold = 400, stepMs = 33) {
  const s = Core.inspectStage(w.stage);
  const wx = s.walker.x;
  const wy = s.walker.y;
  assert.equal(Core.stageAccepts(w.stage, wx, wy), true, "a press on the walker is accepted");
  const evs = [press(wx, wy, from)];
  const n = 10;
  for (let i = 1; i <= n; i++) evs.push(moveTo(wx + ((x - wx) * i) / n, wy + ((y - wy) * i) / n, from + (ms * i) / n));
  evs.push(moveTo(x, y, from + ms + hold / 2));
  evs.push(releaseAt(x, y, from + ms + hold));
  return { evs, end: from + ms + hold };
}

// ---------------------------------------------------------------------------------------------
// LEY20 T-FALL
// ---------------------------------------------------------------------------------------------

test("LEY20 T-FALL: a new stage starts in notch mode over the band", () => {
  const w = makeWorld();
  assert.equal(Core.stageMode(w.stage), "notch");
  assert.equal(Core.bandVisible(w.stage), true);
  assert.ok(sameRect(Core.stageCanvasRect(w.stage), bandRect(w)), "the Canvas is exactly the band rectangle");
  assert.ok(sameRect(Core.stageHitRect(w.stage), bandRect(w)), "the MouseArea is the band's bounding box");
  const s = Core.inspectStage(w.stage);
  assert.equal(s.mode, "notch");
  assert.equal(s.walker, null);
});

test("LEY20 T-FALL: takeFallRequest returns the 5th poke's request once and clears it", () => {
  const band = Core.createController({ seed: 1, reduced: false, density: 124, W: 760, H: 100, surfaceW: SW, surfaceH: SH });
  for (let t = 0, k = 0; t < 3200; t += 16) {
    const poke = [1008, 1504, 2000, 2496, 2992].includes(t) ? 1 : 0;
    Core.tick(band, t, { pokes: poke });
    k += poke;
  }
  assert.equal(Core.inspect(band).fallRequested, true);
  assert.equal(Core.takeFallRequest(band), true);
  assert.equal(Core.takeFallRequest(band), false, "cleared");
  assert.equal(Core.inspect(band).fallRequested, false);
});

test("LEY20 T-FALL: the 5th poke shows squeeze + fallRequested, the next step is companion/wobble with the band hidden", () => {
  const w = makeWorld();
  const p = notchPoint(w);
  const taps = fallTaps(w);
  const lastRelease = taps[taps.length - 1].t;
  let releaseStep = -1;
  let after = null;
  let next = null;
  run(w, 0, 3400, 33, taps, () => ({}), (t) => {
    if (releaseStep < 0 && t >= lastRelease) {
      releaseStep = t;
      after = { band: Core.inspect(w.band), mode: Core.stageMode(w.stage) };
    } else if (releaseStep >= 0 && next === null) {
      next = Core.inspectStage(w.stage);
    }
  });
  assert.equal(w.pokes, 5, "five taps are five pokes");
  assert.equal(after.band.expr, "squeeze");
  assert.equal(after.band.fallRequested, true, "PR A T-POKE still reads the request after the 5th poke");
  assert.equal(after.mode, "notch", "the stage takes the request in the following step");
  assert.equal(next.mode, "companion");
  assert.equal(next.walker.state, "wobble");
  assert.equal(next.bandVisible, false, "the notch is the walker now");
  assert.equal(Core.bandVisible(w.stage), next.bandVisible);
  assert.ok(next.walker.y < w.bandH * 1.5, "it peels off where the notch is");
  assert.ok(Math.abs(next.walker.x - p.x) < w.bandW * 0.25);
  assert.equal(Core.inspect(w.band).fallRequested, false, "the request was consumed");
  // Owner ruling of 2026-12-15 (Q6): the companion Canvas covers the companion, not the surface.
  assert.ok(boundsCompanion(Core.stageCanvasRect(w.stage), next.walker.bbox), "the Canvas covers the companion only");
});

test("LEY20 T-FALL: wobble 620 ms, then a fall with an upward kick and a 6-9 rad/s spin, then the floor", () => {
  const w = makeWorld();
  const states = [];
  let wobbleAt = -1;
  let fallAt = -1;
  let firstFall = null;
  run(w, 0, 9000, 16, fallTaps(w), () => ({}), (t) => {
    const s = Core.inspectStage(w.stage);
    if (!s.walker) return;
    if (states[states.length - 1] !== s.walker.state) states.push(s.walker.state);
    if (s.walker.state === "wobble" && wobbleAt < 0) wobbleAt = t;
    if (s.walker.state === "fall" && fallAt < 0) {
      fallAt = t;
      firstFall = s.walker;
    }
  });
  assert.equal(states[0], "wobble");
  assert.equal(states[1], "fall");
  assert.ok(fallAt - wobbleAt >= 560 && fallAt - wobbleAt <= 700, `wobble lasted ${fallAt - wobbleAt} ms`);
  assert.ok(firstFall.vy < 0, "the fall starts with an upward kick (vy = -2.6 U)");
  assert.ok(Math.abs(firstFall.vrot) >= 5.5 && Math.abs(firstFall.vrot) <= 9.5, `spin ${firstFall.vrot}`);
  assert.ok(states.includes("impact") || states.includes("landFeet") || states.includes("landSit") || states.includes("crash"),
    `a landing state follows the fall: ${states.join(" > ")}`);
});

test("LEY20 T-FALL: on the floor it is the companion-scale padlock with its shackle", () => {
  const w = makeWorld();
  const t = fallen(w);
  const s = Core.inspectStage(w.stage);
  assert.ok(t < 30_000);
  assert.equal(s.mode, "companion");
  assert.equal(s.bandVisible, false);
  assert.ok(Math.abs(s.walker.scale - Core.COMPANION_SCALE) < 0.02, `scale ${s.walker.scale}`);
  assert.ok(Math.abs(s.walker.pk - 1) < 1e-3, "fully a padlock");
  assert.ok(Math.abs(s.walker.shk - 1) < 1e-3, "the shackle is grown");
  const bottom = s.walker.bbox.y + s.walker.bbox.h;
  assert.ok(bottom >= 0.95 * SH && bottom <= SH + 0.5, `on the floor (bbox bottom ${bottom}, floor ${0.975 * SH})`);
});

test("LEY20 T-FALL: four pokes never fall; pokes 4 s apart never fall", () => {
  const w = makeWorld();
  const p = notchPoint(w);
  const four = [];
  for (let i = 0; i < 4; i++) four.push(...tapEvents(p.x, p.y, 1000 + i * 500));
  const apart = [];
  for (let i = 0; i < 6; i++) apart.push(...tapEvents(p.x, p.y, 8000 + i * 4200));
  run(w, 0, 40_000, 33, four.concat(apart), () => ({}), () => {
    assert.equal(Core.stageMode(w.stage), "notch");
  });
  assert.equal(w.pokes, 10, "every tap was a poke");
});

test("LEY20 T-FALL: reduced motion never falls", () => {
  const w = makeWorld({ reduced: true });
  run(w, 0, 12_000, 33, fallTaps(w).concat(fallTaps(w, 6000)), () => ({}), () => {
    assert.equal(Core.stageMode(w.stage), "notch");
  });
  assert.equal(w.pokes, 10);
  assert.equal(Core.inspect(w.band).fallRequested, false);
});

// ---------------------------------------------------------------------------------------------
// LEY26 T-HOME
// ---------------------------------------------------------------------------------------------

test("LEY26 T-HOME: a drop above 34 % flies home and spreads into the notch", () => {
  const w = makeWorld();
  let t = fallen(w);
  const { evs, end } = dragWalker(w, t + 100, SW * 0.3, SH * 0.15);
  const seen = new Set();
  let notchAt = -1;
  run(w, t, end + 3000, 33, evs, () => ({}), (now) => {
    const s = Core.inspectStage(w.stage);
    if (s.walker) seen.add(s.walker.state);
    if (notchAt < 0 && s.mode === "notch") notchAt = now;
  });
  assert.ok(seen.has("held"), "the press grabbed it");
  assert.ok(seen.has("fly"), "released high, it flies home");
  assert.ok(notchAt > end && notchAt - end <= 2200, `home within 2.2 s of the release (${notchAt - end} ms)`);
  assert.equal(Core.stageMode(w.stage), "notch");
  assert.equal(Core.bandVisible(w.stage), true);
  assert.equal(Core.inspectStage(w.stage).walker, null);
  assert.ok(sameRect(Core.stageCanvasRect(w.stage), bandRect(w)), "the Canvas is the band again");
  assert.ok(sameRect(Core.stageHitRect(w.stage), bandRect(w)));
});

test("LEY26 T-HOME: a drop low on the screen is a throw, not home", () => {
  const w = makeWorld();
  const t = fallen(w);
  const { evs, end } = dragWalker(w, t + 100, SW * 0.4, SH * 0.6);
  run(w, t, end + 4000, 33, evs);
  assert.equal(Core.stageMode(w.stage), "companion");
});

test("LEY26 T-HOME: home weighs 0 before 40 s on the floor, then 0.07 + 0.004 x (s - 40)", () => {
  const w = makeWorld();
  let t = fallen(w);
  let checkedEarly = 0;
  let checkedLate = 0;
  for (; t < 160_000 && Core.stageMode(w.stage) === "companion"; t += 50) {
    stepWorld(w, t);
    const s = Core.inspectStage(w.stage);
    if (s.mode !== "companion" || !s.walker || s.walker.state !== "ground") continue;
    const sec = s.floorMs / 1000;
    if (sec < 40) {
      assert.equal(s.homeWeight, 0, `home weighs ${s.homeWeight} after ${sec} s`);
      checkedEarly++;
    } else if (sec > 41) {
      assert.ok(Math.abs(s.homeWeight - (0.07 + 0.004 * (sec - 40))) < 0.003, `home weight ${s.homeWeight} at ${sec} s`);
      checkedLate++;
    }
  }
  assert.ok(checkedEarly > 300, "the walker stood on the floor before 40 s");
  assert.ok(checkedLate > 0 || Core.stageMode(w.stage) === "notch", "it either went home or stayed with a positive weight");
});

test("LEY26 T-HOME: no home pick before 40 s on the floor without a pointer", () => {
  for (const seed of [1, 2, 3, 4]) {
    const w = makeWorld({ seed });
    let t = fallen(w);
    const landed = t;
    for (; t < landed + 39_000; t += 50) {
      stepWorld(w, t);
      assert.equal(Core.stageMode(w.stage), "companion", `seed ${seed}: home at ${(t - landed) / 1000} s`);
    }
  }
});

test("LEY26 T-HOME: stage watchdog - 5 slow frames cap at 15 fps, 5 more send it home at once", () => {
  const w = makeWorld();
  let t = fallen(w);
  stepWorld(w, t);
  for (let i = 0; i < 5; i++) Core.reportStageCost(w.stage, 60);
  t += 33;
  stepWorld(w, t);
  assert.equal(Core.stageMode(w.stage), "companion");
  assert.ok(Core.stageInterval(w.stage, t) >= 66, `capped at 15 fps (interval ${Core.stageInterval(w.stage, t)})`);
  for (let i = 0; i < 4; i++) Core.reportStageCost(w.stage, 60);
  assert.equal(Core.stageMode(w.stage), "companion");
  Core.reportStageCost(w.stage, 60);
  assert.equal(Core.stageMode(w.stage), "notch", "home at once, no animation");
  assert.equal(Core.bandVisible(w.stage), true);
  assert.equal(Core.inspectStage(w.stage).walker, null);
  assert.ok(sameRect(Core.stageCanvasRect(w.stage), bandRect(w)));
  assert.equal(Core.faulted(w.band), false, "the stage cost never feeds PR A's band watchdog");
});

test("LEY30 T-STAGE: only consecutive slow frames count for the stage watchdog", () => {
  const w = makeWorld();
  let t = fallen(w);
  for (let round = 0; round < 6; round++) {
    for (let i = 0; i < 4; i++) Core.reportStageCost(w.stage, 80);
    Core.reportStageCost(w.stage, 5);
    t += 33;
    stepWorld(w, t);
  }
  assert.equal(Core.stageMode(w.stage), "companion");
  assert.ok(Core.stageInterval(w.stage, t) <= 50, "not capped");
  for (const bad of [NaN, Infinity, -5, "60", null, undefined]) Core.reportStageCost(w.stage, bad);
  assert.equal(Core.stageMode(w.stage), "companion", "garbage costs are ignored");
});

// ---------------------------------------------------------------------------------------------
// LEY30 T-STAGE
// ---------------------------------------------------------------------------------------------

test("LEY30 T-STAGE: the Canvas geometry changes only with the mode", () => {
  const w = makeWorld();
  let prevRect = Core.stageCanvasRect(w.stage);
  let prevMode = Core.stageMode(w.stage);
  let switches = 0;
  const check = () => {
    const r = Core.stageCanvasRect(w.stage);
    const m = Core.stageMode(w.stage);
    // Owner ruling of 2026-12-15 (Q6): the companion Canvas follows the companion; only the mode
    // switches between the band and the companion are counted.
    if (!sameRect(r, prevRect, 0)) {
      assert.ok(m !== prevMode || m === "companion", "the Canvas rectangle changed without a mode change outside the companion");
      if (m !== prevMode) switches++;
    }
    if (m === "companion") assert.ok(boundsCompanion(r, Core.inspectStage(w.stage).walker.bbox), "companion: the Canvas bounds the companion");
    if (m === "notch") assert.ok(sameRect(r, bandRect(w)), "notch: the band");
    prevRect = r;
    prevMode = m;
  };
  let t = run(w, 0, 3300, 33, fallTaps(w), () => ({}), check);
  for (; t < 30_000; t += 33) {
    stepWorld(w, t);
    check();
    if (Core.inspectStage(w.stage).walker && Core.inspectStage(w.stage).walker.state === "ground") break;
  }
  const { evs, end } = dragWalker(w, t + 100, SW * 0.5, SH * 0.1);
  run(w, t + 33, end + 3000, 33, evs, () => ({}), check);
  assert.equal(Core.stageMode(w.stage), "notch");
  assert.equal(switches, 2, "one switch to the surface, one back to the band");
});

test("LEY30 T-STAGE: pacing - 33 ms while falling, held or flying, 50 ms while resting, never 0 in companion", () => {
  const w = makeWorld();
  const byState = new Map();
  const note = (t) => {
    const s = Core.inspectStage(w.stage);
    if (s.mode !== "companion") return;
    const iv = Core.stageInterval(w.stage, t);
    assert.ok([33, 50, 66, 100].includes(iv), `companion interval ${iv}`);
    const key = s.walker.state === "ground" ? `ground:${s.walker.behaviour}` : s.walker.state;
    if (!byState.has(key)) byState.set(key, new Set());
    byState.get(key).add(iv);
  };
  let t = run(w, 0, 3300, 33, fallTaps(w), () => ({}), note);
  for (; t < 70_000; t += 33) {
    stepWorld(w, t);
    note(t);
  }
  for (const st of ["wobble", "fall"]) assert.deepEqual([...(byState.get(st) || [])], [33], `${st}: 33 ms`);
  for (const b of ["stand", "sit"]) {
    const set = byState.get(`ground:${b}`);
    if (set) assert.deepEqual([...set], [50], `${b}: 50 ms`);
  }
  assert.ok(byState.has("ground:stand") || byState.has("ground:sit"), `a resting behaviour ran: ${[...byState.keys()].join(", ")}`);
  if (Core.stageMode(w.stage) === "companion" && Core.inspectStage(w.stage).walker.state === "ground") {
    const { evs, end } = dragWalker(w, t + 50, SW * 0.5, SH * 0.6, 300, 300);
    run(w, t, end, 33, evs, () => ({}), (now) => {
      const s = Core.inspectStage(w.stage);
      if (s.walker && s.walker.state === "held") assert.equal(Core.stageInterval(w.stage, now), 33, "held: 33 ms");
    });
  }
});

test("LEY30 T-STAGE: 10-minute storms of hostile events and inputs never throw and keep every bound", () => {
  const rnd = testRng(99);
  const types = ["press", "move", "release", "cancel", "zap", "", null, 7];
  const vals = [NaN, Infinity, -Infinity, -1e9, 1e9, 0, -0, 1e-300];
  const pick = (a) => a[Math.floor(rnd() * a.length)];
  for (const seed of [3, 4]) {
    const w = makeWorld({ seed });
    let t = fallen(w, 50);
    const end = t + 600_000;
    let tEv = 0;
    for (; t < end; t += 50) {
      const events = [];
      const n = Math.floor(rnd() * 6);
      for (let i = 0; i < n; i++) {
        tEv += rnd() < 0.1 ? -500 : rnd() * 40;
        const garbage = rnd() < 0.3;
        events.push({
          type: garbage ? pick(types) : pick(["press", "move", "move", "release", "cancel"]),
          x: garbage ? pick(vals) : rnd() * SW * 1.2 - SW * 0.1,
          y: garbage ? pick(vals) : rnd() * SH * 1.2 - SH * 0.1,
          t: rnd() < 0.05 ? pick(vals) : EPOCH + tEv,
        });
      }
      if (rnd() < 0.02) events.push(null, 5, "press", { type: "press" });
      const keepOut = rnd() < 0.1 ? [{ x: NaN, y: 0, w: 5, h: 5 }, null, { x: 0, y: 0, w: -1, h: 3 }] : [];
      const pointer = rnd() < 0.2 ? { x: pick(vals), y: rnd() * SH } : { x: rnd() * SW, y: rnd() * SH };
      stepWorld(w, rnd() < 0.01 ? NaN : t, { events, keepOut, pointer, pointerInside: rnd() < 0.8 });
      if (rnd() < 0.01) Core.reportStageCost(w.stage, 1);
      const s = Core.inspectStage(w.stage);
      allFinite(s, "inspectStage");
      if (s.walker) {
        const b = s.walker.bbox;
        assert.ok(b.x >= -1 && b.y >= -1 && b.x + b.w <= SW + 1 && b.y + b.h <= SH + 1, `walker inside the surface: ${JSON.stringify(b)}`);
      }
      const iv = Core.stageInterval(w.stage, t);
      assert.ok([0, 33, 50, 66, 100].includes(iv), `interval ${iv}`);
      if (Core.stageMode(w.stage) === "notch" && rnd() < 0.05) {
        run(w, t + 50, t + 3300, 50, fallTaps(w, t + 100));
        t += 3300;
      }
    }
    Core.stageFrame(w.stage, t);
  }
});

test("LEY30 T-STAGE: a thrown walker lands within 6 s and stays inside the surface", () => {
  const w = makeWorld();
  let t = fallen(w);
  const s = Core.inspectStage(w.stage);
  // A fast fling towards the right edge and up.
  const evs = [press(s.walker.x, s.walker.y, t + 50)];
  for (let i = 1; i <= 6; i++) evs.push(moveTo(s.walker.x + i * 60, s.walker.y - i * 25, t + 50 + i * 16));
  evs.push(releaseAt(s.walker.x + 360, s.walker.y - 150, t + 50 + 6 * 16 + 1));
  let airborne = 0;
  let longest = 0;
  run(w, t, t + 12_000, 16, evs, () => ({}), () => {
    const q = Core.inspectStage(w.stage);
    if (!q.walker) return;
    const b = q.walker.bbox;
    assert.ok(b.x >= -1 && b.x + b.w <= SW + 1 && b.y >= -1 && b.y + b.h <= SH + 1, "inside the surface");
    airborne = q.walker.state === "fall" ? airborne + 16 : 0;
    longest = Math.max(longest, airborne);
  });
  assert.ok(longest > 0, "it was thrown");
  assert.ok(longest <= 6000, `airborne ${longest} ms`);
});

// ---------------------------------------------------------------------------------------------
// LEY31 T-RM-STAGE
// ---------------------------------------------------------------------------------------------

test("LEY31 T-RM-STAGE: reduced motion never enters the stage over 30 simulated minutes", () => {
  const w = makeWorld({ reduced: true });
  const p = notchPoint(w);
  const rnd = testRng(5);
  for (let t = 0; t < 1_800_000; t += 100) {
    const events = [];
    const phase = t % 20_000;
    if (phase < 3000 && phase % 500 === 0) events.push(...tapEvents(p.x, p.y, EPOCH + t - 60, 40));
    if (phase === 10_000) {
      // A pull: press on the notch, 40 % down, release.
      events.push(press(p.x, p.y, EPOCH + t - 90), moveTo(p.x, p.y + SH * 0.4, EPOCH + t - 40), releaseAt(p.x, p.y + SH * 0.4, EPOCH + t - 1));
    }
    const pointer = phase > 12_000 ? { x: SW / 2, y: w.bandH * 1.5 } : { x: rnd() * SW, y: rnd() * SH };
    stepWorld(w, t, { events, pointer, pointerInside: true, lockerHooks: true });
    if (t % 1000 === 0) {
      assert.equal(Core.stageMode(w.stage), "notch", `entered at ${t} ms`);
      assert.equal(Core.inspectStage(w.stage).walker, null);
    }
  }
  assert.ok(w.pokes > 100, "the taps still poked the band");
});
