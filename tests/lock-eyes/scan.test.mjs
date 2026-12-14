// LEY9 T-SCAN (spec sections 5.5, D6): the scan effects (sweep with afterglow, sonar ripples,
// sparkles, the burst ring on ok) are background only. The same simulation frame classified
// with the effect layer on and off has the identical eye-class dots, and no eye-class dot
// carries glow; reduced motion has no glow at all.

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core, feed, makeCtrl, drive, isEyeClass } from "./helpers.mjs";

const SCAN_FROM = 1008;
const SCAN_TO = 6000;

function scanRun(opts, onSample) {
  const ctrl = makeCtrl(opts);
  drive(
    ctrl,
    0,
    SCAN_TO + 3000,
    16,
    (t) => ({ feed: feed(t >= SCAN_FROM && t < SCAN_TO ? "scanning" : "idle") }),
    (t) => {
      if (t % 96 === 0) onSample(t, ctrl);
    },
  );
  return ctrl;
}

for (const density of [124, 200]) {
  test(`LEY9 T-SCAN: effects never touch an eye dot (fx on vs off, density ${density})`, () => {
    let sampled = 0;
    let glowing = 0;
    let rippled = 0;
    let sparked = 0;
    scanRun({ density }, (t, ctrl) => {
      const on = Core.frame(ctrl, t);
      const again = Core.frame(ctrl, t);
      const off = Core.frame(ctrl, t, { fx: false });
      assert.equal(on.count, off.count);
      assert.ok(on.count > 0);
      assert.deepEqual(again.cls, on.cls, "frame() is pure");
      assert.deepEqual(again.glow, on.glow, "frame() is pure");
      assert.ok(off.glow.every((g) => g === 0), "fx off has no glow");
      let offGlow = 0;
      for (let i = 0; i < on.count; i++) {
        const a = on.cls[i];
        const b = off.cls[i];
        assert.equal(isEyeClass(a), isEyeClass(b), `dot ${i} eye membership at ${t}`);
        if (isEyeClass(a)) {
          assert.equal(a, b, `dot ${i} eye class at ${t}`);
          assert.equal(on.glow[i], 0, `eye dot ${i} glows at ${t}`);
        }
        assert.ok(on.glow[i] >= 0 && on.glow[i] <= 1, `glow ${on.glow[i]}`);
        if (on.cls[i] === Core.CLASS.OFF && on.glow[i] > 0.05) offGlow++;
      }
      const info = Core.inspect(ctrl);
      if (t >= SCAN_FROM + 200 && t < SCAN_TO) {
        sampled++;
        if (offGlow > 0) glowing++;
        if (info.ripples > 0) rippled++;
        if (info.sparks > 0) sparked++;
      }
      assert.ok(info.ripples <= 8, `ripples ${info.ripples}`);
      assert.ok(info.sparks <= 39, `sparks ${info.sparks}`);
    });
    assert.ok(sampled > 40);
    assert.ok(glowing > sampled * 0.8, `the background glows during the scan (${glowing}/${sampled})`);
    assert.ok(rippled > sampled * 0.5, `ripples during the scan (${rippled}/${sampled})`);
    assert.ok(sparked > sampled * 0.5, `sparks during the scan (${sparked}/${sampled})`);
  });
}

test("LEY9 T-SCAN: the sweep crosses the module and the afterglow fades after the scan", () => {
  const peaks = [];
  const ctrl = scanRun({}, (t, c) => {
    if (t < SCAN_FROM + 100 || t >= SCAN_TO) return;
    const fr = Core.frame(c, t);
    let best = -1;
    let bestX = 0;
    for (let i = 0; i < fr.count; i++) {
      if (fr.glow[i] > best) {
        best = fr.glow[i];
        bestX = fr.xs[i];
      }
    }
    peaks.push(bestX);
  });
  const min = Math.min(...peaks);
  const max = Math.max(...peaks);
  assert.ok(min < 0.25 * 760 && max > 0.75 * 760, `the sweep spans ${min}..${max}`);
  const fr = Core.frame(ctrl, SCAN_TO + 3000);
  assert.ok(Math.max(...fr.glow) < 0.01, "the afterglow fades (exp(-4.2 t)) once the scan ends");
});

test("LEY9 T-SCAN: an unlock shows the burst ring (background only)", () => {
  const ctrl = makeCtrl();
  let glow = 0;
  drive(
    ctrl,
    0,
    3000,
    16,
    (t) => ({ unlocking: t === 1008 }),
    (t) => {
      if (t < 1008 || t > 2000) return;
      const fr = Core.frame(ctrl, t);
      for (let i = 0; i < fr.count; i++) {
        if (isEyeClass(fr.cls[i])) assert.equal(fr.glow[i], 0);
        else glow = Math.max(glow, fr.glow[i]);
      }
    },
  );
  assert.ok(glow > 0.3, `burst ring glow ${glow}`);
});

test("LEY11 T-SCAN: reduced motion has no sweep, ripple, spark or burst", () => {
  scanRun({ reduced: true }, (t, ctrl) => {
    const fr = Core.frame(ctrl, t);
    assert.ok(fr.glow.every((g) => g === 0), `glow at ${t}`);
    const info = Core.inspect(ctrl);
    assert.equal(info.ripples, 0);
    assert.equal(info.sparks, 0);
  });
  const ctrl = makeCtrl({ reduced: true });
  drive(
    ctrl,
    0,
    3000,
    16,
    (t) => ({ unlocking: t === 1008 }),
    (t) => assert.ok(Core.frame(ctrl, t).glow.every((g) => g === 0), `burst at ${t}`),
  );
  // Reduced motion keeps the scan look: wide pupils.
  const scan = makeCtrl({ reduced: true });
  drive(scan, 0, 3000, 16, () => ({ feed: feed("scanning") }));
  const pupil = Core.inspect(scan).pupil;
  assert.ok(pupil > 1.15 && pupil < 1.45, `reduced scan pupil ${pupil}`);
});
