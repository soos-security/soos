// LEY14 T-PAINT (spec sections 5.3, 5.10, 9.2): `paintBand` uses only the whitelisted
// Context2D subset (no Path2D, no fillText), at most 16 fill calls per frame (one path per
// class), one arc per drawn dot plus one per halo, with the spec colours: module #111113, lit
// #ffffff (alarm #ff5c5c), heart #ff5b88, dim rgba(255,255,255,0.09). The "z" of sleep is dot
// glyphs.

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, DAY, VALENTINE, feed, makeCtrl, drive, recordingContext } from "./helpers.mjs";

/// A frame of a controller driven for `ms` with `inputAt`.
function frameAfter(ms, inputAt = () => ({}), opts = {}) {
  const ctrl = makeCtrl(opts);
  drive(ctrl, 0, ms, 16, inputAt);
  return [Core.frame(ctrl, ms), Core.inspect(ctrl)];
}

function paint(fr) {
  const calls = [];
  const ctx = recordingContext(calls);
  Core.paintBand(ctx, fr);
  const fills = calls.filter(([n]) => n === "fill").length;
  const arcs = calls.filter(([n]) => n === "arc");
  const styles = calls.filter(([n]) => n === "set:fillStyle").map(([, v]) => String(v).replace(/\s+/g, "").toLowerCase());
  return { calls, fills, arcs, styles };
}

function litCount(fr) {
  let n = 0;
  for (let i = 0; i < fr.count; i++) if (fr.cls[i] === Core.CLASS.ON || fr.cls[i] === Core.CLASS.HEART) n++;
  return n;
}

const CASES = [
  ["idle", 3000, () => ({})],
  ["scan", 3000, () => ({ feed: feed("scanning") })],
  ["intent", 3000, () => ({ feed: feed("awaiting_intent") })],
  ["alarm", 3000, () => ({ feed: feed("idle", { alarm: true }) })],
  ["ok burst", 1500, (t) => ({ unlocking: t === 1008 })],
  ["sleep", 26_000, () => ({})],
  ["valentine", 3000, () => ({ wall: VALENTINE })],
  ["squeeze", 2700, (t) => ({ pokes: [1008, 1504, 2000, 2496].includes(t) ? 1 : 0 })],
];

for (const density of [124, 200]) {
  for (const [name, ms, inputAt] of CASES) {
    test(`LEY14 T-PAINT: ${name} at density ${density} uses the whitelist, at most 16 fills, one arc per dot and halo`, () => {
      const [fr, info] = frameAfter(ms, inputAt, { density });
      assert.ok(fr.count > 0, "a frame with dots");
      const { fills, arcs, styles } = paint(fr);
      assert.ok(fills >= 1 && fills <= 16, `${fills} fill calls`);
      const lit = litCount(fr);
      // Every dot is drawn once (as the reference render) and each lit dot has one halo; the
      // sleep z adds at most 6 glyphs of 3 x 5 dots.
      const slack = info.mood === "sleep" ? 6 * 15 : 0;
      assert.ok(arcs.length >= fr.count + lit, `${arcs.length} arcs for ${fr.count} dots and ${lit} halos`);
      assert.ok(arcs.length <= fr.count + lit + slack, `${arcs.length} arcs for ${fr.count} dots and ${lit} halos`);
      for (const [, [x, y, r, a0, a1]] of arcs) {
        assert.ok([x, y, r, a0, a1].every(Number.isFinite), "finite arc");
        assert.ok(r > 0 && r <= 2 * fr.dotR + 1e-9, `arc radius ${r} for dotR ${fr.dotR}`);
      }
      assert.ok(styles.includes("#111113"), `module fill in ${styles}`);
      assert.ok(styles.includes("rgba(255,255,255,0.09)"), `dim dots in ${styles}`);
      if (info.mood === "alarm") {
        assert.ok(styles.includes("#ff5c5c"), "alarm red");
        assert.ok(!styles.includes("#ffffff"), "no white lit dots in the alarm");
      } else if (lit > 0) {
        assert.ok(styles.includes("#ffffff"), `lit white in ${styles}`);
        assert.ok(!styles.includes("#ff5c5c"), "no alarm red outside the alarm");
      }
      if (name === "valentine") {
        assert.ok(lit > 0 && styles.includes("#ff5b88"), "heart pink");
      }
    });
  }
}

test("LEY14 T-PAINT: the painter needs no Path2D and no text", () => {
  const [fr] = frameAfter(26_000);
  assert.equal(typeof globalThis.Path2D, "undefined", "Node has no Path2D: a painter using it throws");
  assert.doesNotThrow(() => paint(fr));
  const { calls } = paint(fr);
  assert.ok(calls.length > 0, "the painter drew the sleeping frame");
  assert.ok(calls.every(([n]) => n !== "fillText" && n !== "strokeText"));
});

test("LEY14 T-PAINT: a member outside the whitelist throws in the recording context", () => {
  const ctx = recordingContext([]);
  assert.throws(() => ctx.fillText("z", 0, 0));
  assert.throws(() => ctx.drawImage({}, 0, 0));
  assert.throws(() => {
    ctx.font = "10px sans";
  });
  assert.doesNotThrow(() => {
    ctx.beginPath();
    ctx.arc(1, 1, 1, 0, Math.PI * 2);
    ctx.fillStyle = "#ffffff";
    ctx.fill();
  });
});

test("LEY14 T-PAINT: painting does not change the controller", () => {
  const ctrl = makeCtrl();
  drive(ctrl, 0, 3000, 16, () => ({ feed: feed("scanning"), wall: DAY }));
  const before = JSON.stringify(Core.inspect(ctrl));
  const fr = Core.frame(ctrl, 3000);
  assert.ok(fr.count > 0);
  assert.ok(paint(fr).fills > 0, "something was painted");
  assert.equal(JSON.stringify(Core.inspect(ctrl)), before);
});
