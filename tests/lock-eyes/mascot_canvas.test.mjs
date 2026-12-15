// PR B1a of the lock-screen mascot (GitHub #840, spec AI/architect_spec_lock_eyes_mascot.md
// revision 5, section 2.3; owner ruling of 2026-12-15 on Q6; candid review 797e27d6 item 4):
// the follow rule of the companion Canvas. Its side is on a 32 px step (unless clamped to the
// surface), it always holds the walker's drawn box, and it moves only when that box leaves the
// square (4 px inside) or the needed size changes.

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, SW, SH, makeWorld, stepWorld, fallTaps, EPOCH } from "./mascot_helpers.mjs";

const contains = (r, b, inset) =>
  b.x >= r.x + inset && b.y >= r.y + inset && b.x + b.w <= r.x + r.w - inset && b.y + b.h <= r.y + r.h - inset;

test("LEY30 T-CANVAS: the companion Canvas follows the walker by the section 2.3 rule", () => {
  const w = makeWorld({ seed: 12 });
  const taps = fallTaps(w);
  let prev = null;
  let moves = 0;
  let holds = 0;
  let phase = 0;
  for (let t = 0; t < 40_000; t += 33) {
    const events = taps.filter((e) => e.t > t - 33 && e.t <= t).map((e) => ({ type: e.type, x: e.x, y: e.y, t: EPOCH + e.t }));
    const s0 = Core.inspectStage(w.stage);
    if (s0.walker && s0.walker.state === "ground" && t % 5000 < 33) {
      events.push({ type: "press", x: s0.walker.x, y: s0.walker.y, t: EPOCH + t }, { type: "move", x: s0.walker.x + 80, y: s0.walker.y - 150, t: EPOCH + t + 20 });
      phase = 1;
    } else if (phase === 1 && s0.walker) {
      events.push({ type: "release", x: s0.walker.x + 100, y: s0.walker.y - 170, t: EPOCH + t });
      phase = 0;
    }
    stepWorld(w, t, { events });
    if (Core.stageMode(w.stage) !== "companion") {
      prev = null;
      continue;
    }
    const r = Core.stageCanvasRect(w.stage);
    const b = Core.inspectStage(w.stage).walker.bbox;
    assert.ok(r.x >= 0 && r.y >= 0 && r.x + r.w <= SW && r.y + r.h <= SH, "inside the surface");
    assert.ok(r.w === SW || r.w % 32 === 0, `width ${r.w} on the 32 px step`);
    assert.ok(r.h === SH || r.h % 32 === 0, `height ${r.h} on the 32 px step`);
    assert.ok(contains(r, b, 0), `the Canvas holds the walker at ${t} ms`);
    if (prev !== null) {
      const same = r.x === prev.x && r.y === prev.y && r.w === prev.w && r.h === prev.h;
      if (same) holds++;
      else {
        moves++;
        if (r.w === prev.w && r.h === prev.h) assert.ok(!contains(prev, b, 4), `moved at ${t} ms while the walker was still inside`);
      }
    }
    prev = r;
  }
  assert.ok(moves > 5, `the Canvas followed the walker (${moves} moves)`);
  assert.ok(holds > 3 * moves, `it stays put most of the time (${holds} steps held, ${moves} moves)`);
});
