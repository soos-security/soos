// PR B1a of the lock-screen mascot (GitHub #840, spec AI/architect_spec_lock_eyes_mascot.md
// revision 4, section 9.5; auditor constraints 23 and 27-31, gate G1): LEY58 T-PLAN-STAGE, the
// paint discipline of the stage painter, learnt from PR A's failed E-LEY3 (+30 to +78 % of a core
// for full software repaints).
//
// - R1: an unchanged stage frame plans null (no paint, no requestPaint).
// - R2: otherwise at most 8 pixel-aligned, non-overlapping boxes; a full paint only on a
//   geometry switch, after invalidateStagePaint (QML repaintAll) or on a look change (alarm);
//   keep-out rectangles touched by a box are cleared last.
// - R3: calm states (stand, sit, look) paint at least 100 ms apart and never leave the canvas
//   stale for more than 500 ms.
// - R4: rigid content is a cached sprite blitted with drawImage (only in the partial path; the
//   full paintStage never uses the sprite methods).
// - R5/R6: per-mode arc-dot rates within the section 9.4 budgets (resting <= 400/s, active and
//   airborne <= 1300/s, one arc-dot = a dot with its halo = 2 arcs); dotted non-rigid content
//   repainted at most 15 times a second while walking (the B1b limb cap applies here already).
// - R7: the canvas built from the plans equals a full paintStage of the same frame: exactly
//   outside the walker's box, and within 2/255 for at least 98 % of the pixels inside it (blits
//   under rotation resample the edges).
//
// Scripts run on a 640 x 360 surface (band 281.6 x 37.1 px) at one device pixel per px.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { Core, makeWorld, stepWorld, run, fallTaps, fallen, EPOCH, codeOnly, intersects } from "./mascot_helpers.mjs";
import { CTX_METHODS, CTX_PROPS } from "./helpers.mjs";
import { rgbaRaster, compareRasters, SPRITE_METHODS } from "./mascot_paint_helpers.mjs";

const PW = 640;
const PH = 360;
const STEP = 33;
const CALM = new Set(["stand", "sit", "look"]);
const AIRBORNE = new Set(["wobble", "fall", "fly"]);
const DRAWS = new Set(["fill", "fillRect", "stroke", "drawImage"]);
const CORE = new URL("../../packaging/quickshell/SoosLockEyes/core/", import.meta.url);

/// A context that records every call into `sink` and forwards it to `raster`; throws outside the
/// stage painter subset (PR A's whitelist plus the sprite methods).
function tee(raster, sink) {
  const allowed = CTX_METHODS.concat(SPRITE_METHODS);
  return new Proxy(
    {},
    {
      get(_, key) {
        if (typeof key === "symbol") return undefined;
        if (allowed.includes(key)) {
          return (...args) => {
            sink.push([key, args]);
            return raster[key](...args);
          };
        }
        if (CTX_PROPS.includes(key)) return raster[key];
        throw new Error(`the stage painter used Context2D.${String(key)} (not whitelisted)`);
      },
      set(_, key, value) {
        if (typeof key === "string" && CTX_PROPS.includes(key)) {
          raster[key] = value;
          sink.push(["set:" + key, value]);
          return true;
        }
        throw new Error(`the stage painter set Context2D.${String(key)} (not whitelisted)`);
      },
    },
  );
}

function aligned(v, pixel) {
  const q = v / pixel;
  return Math.abs(q - Math.round(q)) < 1e-6;
}

function boxOf(b) {
  return { x: b.x0, y: b.y0, w: b.x1 - b.x0, h: b.y1 - b.y0 };
}

/// Drives a world through `script(w, t, s)` (returns extra input) and paints the way the QML
/// does: planStage each step, paintStage on a full plan, paintStagePartial on boxes, stageDone
/// after. `opts.check(record)` runs after each non-null plan; every `opts.compareEvery` paints
/// the canvas is compared with a fresh full paint of the same frame.
function paintRun(w, from, to, script, opts = {}) {
  const pixel = opts.pixel === undefined ? 1 : opts.pixel;
  const canvas = rgbaRaster(w.surfaceW, w.surfaceH);
  const records = [];
  let mode = Core.stageMode(w.stage);
  let lastPaint = -Infinity;
  let lastStale = -Infinity;
  let paints = 0;
  for (let t = from; t < to; t += STEP) {
    const extra = script(w, t, Core.inspectStage(w.stage)) || {};
    stepWorld(w, t, extra);
    const now = Core.stageMode(w.stage);
    const switched = now !== mode;
    mode = now;
    if (switched) canvas.reset();
    if (extra.invalidate === true) {
      Core.invalidateStagePaint(w.stage);
      canvas.reset();
    }
    if (now !== "companion") continue;
    const s = Core.inspectStage(w.stage);
    const fr = Core.stageFrame(w.stage, t);
    const plan = Core.planStage(w.stage, fr, t, pixel);
    const rec = { t, plan, state: s.walker.state, behaviour: s.walker.behaviour, switched, invalidated: extra.invalidate === true, alarm: extra.alarmChanged === true, sink: [], s };
    if (plan === null) {
      records.push(rec);
      // R3: nothing stays stale for more than 500 ms (checked at most every 2 s).
      if (opts.compareEvery && t - lastPaint >= 600 && t - lastStale >= 2000) {
        lastStale = t;
        compareWithFull(canvas, fr, s, `stale canvas at ${t} ms (${s.walker.state}/${s.walker.behaviour})`);
      }
      continue;
    }
    if (plan.full) Core.paintStage(tee(canvas, rec.sink), fr);
    else Core.paintStagePartial(tee(canvas, rec.sink), fr, plan);
    Core.stageDone(w.stage, fr, t);
    lastPaint = t;
    paints++;
    records.push(rec);
    if (opts.check) opts.check(rec);
    if (opts.compareEvery && paints % opts.compareEvery === 0) compareWithFull(canvas, fr, s, `after the paint at ${t} ms (${s.walker.state})`);
  }
  return records;
}

function compareWithFull(canvas, fr, s, where) {
  const ref = rgbaRaster(canvas.W, canvas.H);
  Core.paintStage(ref, fr);
  const b = s.walker.bbox;
  const region = { x0: Math.floor(b.x) - 3, y0: Math.floor(b.y) - 3, x1: Math.ceil(b.x + b.w) + 3, y1: Math.ceil(b.y + b.h) + 3 };
  const d = compareRasters(canvas, ref, region);
  assert.equal(d.outside, 0, `R7 ${where}: ${d.outside} wrong pixels outside the walker`);
  assert.ok(d.inside <= 0.02 * Math.max(1, d.area), `R7 ${where}: ${d.inside} of ${d.area} walker pixels differ`);
}

/// The scripted companion run: fall, free brain, a throw, an alarm, a lost canvas, home.
function standardScript(keepOut) {
  let phase = 0;
  let mark = 0;
  let alarm = false;
  return (w, t, s) => {
    const out = { keepOut };
    const ev = (type, x, y, dt) => ({ type, x, y, t: EPOCH + t + dt });
    const onGround = s.walker && s.walker.state === "ground";
    if (phase === 0 && onGround) {
      phase = 1;
      mark = t;
    } else if (phase === 1 && onGround && t - mark >= 25_000) {
      out.events = [ev("press", s.walker.x, s.walker.y, 0), ev("move", s.walker.x + 40, s.walker.y - 60, 15), ev("move", s.walker.x + 90, s.walker.y - 120, 30)];
      phase = 2;
    } else if (phase === 2) {
      out.events = [ev("release", s.walker.x, s.walker.y, 0)];
      phase = 3;
      mark = t;
    } else if (phase === 3 && t - mark >= 6000 && onGround) {
      alarm = true;
      out.alarmChanged = true;
      phase = 4;
      mark = t;
    } else if (phase === 4 && t - mark >= 3000) {
      alarm = false;
      out.alarmChanged = true;
      phase = 5;
      mark = t;
    } else if (phase === 5 && t - mark >= 2000) {
      out.invalidate = true;
      phase = 6;
      mark = t;
    } else if (phase === 6 && t - mark >= 3000 && onGround) {
      out.events = [ev("press", s.walker.x, s.walker.y, 0), ev("move", w.surfaceW / 2, w.surfaceH * 0.1, 20)];
      phase = 7;
      mark = t;
    } else if (phase === 7 && t - mark >= 400) {
      out.events = [ev("release", w.surfaceW / 2, w.surfaceH * 0.1, 0)];
      phase = 8;
    }
    out.feed = { state: "idle", remoteView: false, alarm, eyes: 124 };
    return out;
  };
}

function freshFallen(seed = 31) {
  const w = makeWorld({ seed, surfaceW: PW, surfaceH: PH });
  const t = fallen(w, STEP);
  return { w, t };
}

// ---------------------------------------------------------------------------------------------
// R1 no-op
// ---------------------------------------------------------------------------------------------

test("LEY58 T-PLAN-STAGE R1: the first plan is full, an unchanged frame plans null, a lost canvas plans full", () => {
  const { w, t } = freshFallen();
  stepWorld(w, t);
  const fr = Core.stageFrame(w.stage, t);
  const first = Core.planStage(w.stage, fr, t, 1);
  assert.ok(first !== null && first.full === true, "a fresh canvas is painted whole");
  Core.paintStage(rgbaRaster(PW, PH), fr);
  Core.stageDone(w.stage, fr, t);
  assert.equal(Core.planStage(w.stage, Core.stageFrame(w.stage, t), t, 1), null, "nothing changed: no paint");
  assert.equal(Core.planStage(w.stage, Core.stageFrame(w.stage, t), t + 5, 1), null, "still nothing");
  Core.invalidateStagePaint(w.stage);
  const again = Core.planStage(w.stage, Core.stageFrame(w.stage, t), t, 1);
  assert.ok(again !== null && again.full === true, "repaintAll: the next plan is full");
  assert.equal(typeof Core.createStagePaintState, "function");
  const st = Core.createStagePaintState();
  assert.ok(st !== null && typeof st === "object");
});

test("LEY58 T-PLAN-STAGE R1/R5: a resting walker paints rarely; most steps plan nothing", () => {
  const { w, t } = freshFallen(32);
  let calmSteps = 0;
  let calmPaints = 0;
  const recs = paintRun(w, t, t + 30_000, () => ({}));
  for (const r of recs) {
    if (r.state !== "ground" || !CALM.has(r.behaviour)) continue;
    calmSteps++;
    if (r.plan !== null) calmPaints++;
  }
  assert.ok(calmSteps > 100, `${calmSteps} calm steps observed`);
  assert.ok(calmPaints <= calmSteps * 0.34, `${calmPaints} paints in ${calmSteps} calm steps (at most one every 100 ms)`);
});

// ---------------------------------------------------------------------------------------------
// R2 dirty boxes, keep-out clears, full-paint reasons; R3; R4; R6; R7
// ---------------------------------------------------------------------------------------------

test("LEY58 T-PLAN-STAGE R2-R7: a scripted companion run keeps every paint rule and equals the full painter", () => {
  const keepOut = [
    { x: 200, y: 150, w: 240, h: 40, kind: "field" },
    { x: 220, y: 320, w: 200, h: 40, kind: "" },
  ];
  const w = makeWorld({ seed: 33, surfaceW: PW, surfaceH: PH });
  const script = standardScript(keepOut);
  const t = run(w, 0, 3300, STEP, fallTaps(w), () => ({ keepOut }));
  let fullAllowed = true;
  let fulls = 0;
  let partials = 0;
  let spriteBlitsAirborne = 0;
  let prevCalm = -Infinity;
  const seen = new Set();
  const check = (r) => {
    seen.add(r.state);
    if (r.switched || r.invalidated || r.alarm) fullAllowed = true;
    if (r.plan.full) {
      assert.ok(fullAllowed, `R2: a full paint at ${r.t} ms without a geometry switch, a lost canvas or a look change`);
      fulls++;
      fullAllowed = false;
      return;
    }
    fullAllowed = false;
    partials++;
    const boxes = r.plan.boxes;
    assert.ok(Array.isArray(boxes) && boxes.length >= 1 && boxes.length <= 8, `R2: ${boxes && boxes.length} boxes`);
    for (const b of boxes) {
      for (const v of [b.x0, b.y0, b.x1, b.y1]) assert.ok(aligned(v, 1), `R2: box edge ${v} off the pixel grid`);
      assert.ok(b.x1 > b.x0 && b.y1 > b.y0, "R2: a non-empty box");
      assert.ok(b.x0 >= 0 && b.y0 >= 0 && b.x1 <= PW && b.y1 <= PH, `R2: box inside the surface ${JSON.stringify(b)}`);
    }
    for (let i = 0; i < boxes.length; i++) {
      for (let j = i + 1; j < boxes.length; j++) assert.ok(!intersects(boxOf(boxes[i]), boxOf(boxes[j])), "R2: overlapping boxes are merged");
    }
    // Keep-out: every rectangle a box touches is cleared after the last draw.
    let lastDraw = -1;
    for (let k = 0; k < r.sink.length; k++) if (DRAWS.has(r.sink[k][0])) lastDraw = k;
    const clears = r.sink.slice(lastDraw + 1).filter(([n]) => n === "clearRect").map(([, a]) => ({ x: a[0], y: a[1], w: a[2], h: a[3] }));
    for (const k of keepOut) {
      for (const b of boxes) {
        const bx = boxOf(b);
        if (!intersects(bx, k)) continue;
        const ix = { x0: Math.max(bx.x, k.x), y0: Math.max(bx.y, k.y), x1: Math.min(bx.x + bx.w, k.x + k.w), y1: Math.min(bx.y + bx.h, k.y + k.h) };
        assert.ok(
          clears.some((c) => c.x <= ix.x0 + 0.5 && c.y <= ix.y0 + 0.5 && c.x + c.w >= ix.x1 - 0.5 && c.y + c.h >= ix.y1 - 0.5),
          `keep-out ${JSON.stringify(k)} touched by ${JSON.stringify(b)} is not cleared last at ${r.t} ms`,
        );
      }
    }
    if (AIRBORNE.has(r.state) && r.sink.some(([n]) => n === "drawImage")) spriteBlitsAirborne++;
    // R3: calm paints at least 100 ms apart.
    const calm = r.state === "ground" && CALM.has(r.behaviour);
    if (calm) {
      assert.ok(r.t - prevCalm >= 99, `R3: calm paints ${prevCalm} and ${r.t} ms`);
      prevCalm = r.t;
    } else prevCalm = -Infinity;
  };
  const recs = paintRun(w, t, t + 75_000, script, { check, compareEvery: 9 });
  assert.ok(fulls >= 3, `full paints on entry, after the alarm and after the lost canvas (${fulls})`);
  assert.ok(partials > 50, `${partials} partial paints`);
  assert.ok(seen.has("fall") && seen.has("ground"), `states painted: ${[...seen].join(", ")}`);
  assert.ok(spriteBlitsAirborne > 0, "R4: an airborne body is a moving sprite blit");
  assert.equal(Core.stageMode(w.stage), "notch", "the script ends home");

  // R5/R6: per-mode arc-dot rates (partial paints; the full paints are the geometry switches).
  const rate = { calm: [0, 0], active: [0, 0], airborne: [0, 0] };
  const walkArcPaints = [];
  for (const r of recs) {
    const cls = AIRBORNE.has(r.state) ? "airborne" : r.state === "ground" && CALM.has(r.behaviour) ? "calm" : "active";
    rate[cls][1] += STEP;
    if (r.plan === null || r.plan.full) continue;
    const arcs = r.sink.filter(([n]) => n === "arc").length;
    rate[cls][0] += arcs / 2;
    if (r.state === "ground" && r.behaviour === "walk" && arcs > 0) walkArcPaints.push(r.t);
  }
  const perSecond = (k) => (rate[k][1] > 0 ? (rate[k][0] * 1000) / rate[k][1] : 0);
  assert.ok(perSecond("calm") <= 400, `resting: ${perSecond("calm")} arc-dots/s`);
  assert.ok(perSecond("active") <= 1300, `active: ${perSecond("active")} arc-dots/s`);
  assert.ok(perSecond("airborne") <= 1300, `airborne: ${perSecond("airborne")} arc-dots/s`);
  for (let i = 0; i < walkArcPaints.length; i++) {
    let n = 0;
    for (let j = i; j < walkArcPaints.length && walkArcPaints[j] - walkArcPaints[i] < 1000; j++) n++;
    assert.ok(n <= 15, `R6: ${n} dotted repaints within 1 s while walking from ${walkArcPaints[i]} ms`);
  }
});

test("LEY58 T-PLAN-STAGE R2: boxes sit on the device pixel grid at scale 2 and 1.5", () => {
  for (const pixel of [0.5, 1 / 1.5]) {
    const { w, t } = freshFallen(34);
    let partials = 0;
    paintRun(w, t, t + 12_000, () => ({}), {
      pixel,
      check: (r) => {
        if (r.plan.full) return;
        partials++;
        assert.ok(r.plan.boxes.length <= 8);
        for (const b of r.plan.boxes) for (const v of [b.x0, b.y0, b.x1, b.y1]) assert.ok(aligned(v, pixel), `edge ${v} at pixel ${pixel}`);
      },
    });
    assert.ok(partials > 5, `pixel ${pixel}: ${partials} partial paints`);
  }
});

test("LEY58 T-PLAN-STAGE R7: random scripts - the partial and sprite paths equal the full painter", () => {
  for (const seed of [41, 42]) {
    const w = makeWorld({ seed, surfaceW: PW, surfaceH: PH });
    const r = (() => {
      let a = seed >>> 0;
      return () => {
        a = (a + 0x6d2b79f5) >>> 0;
        let x = Math.imul(a ^ (a >>> 15), 1 | a);
        x = (x + Math.imul(x ^ (x >>> 7), 61 | x)) ^ x;
        return ((x ^ (x >>> 14)) >>> 0) / 4294967296;
      };
    })();
    const t = fallen(w, STEP);
    let held = false;
    const script = (_, now, s) => {
      if (!s.walker) return {};
      const ev = (type, x, y) => ({ type, x, y, t: EPOCH + now });
      if (!held && s.walker.state === "ground" && r() < 0.01) {
        held = true;
        return { events: [ev("press", s.walker.x, s.walker.y)] };
      }
      if (held) {
        if (r() < 0.15) {
          held = false;
          return { events: [ev("release", s.walker.x + (r() - 0.5) * 80, s.walker.y - r() * 60)] };
        }
        return { events: [ev("move", Math.max(20, Math.min(PW - 20, s.walker.x + (r() - 0.5) * 60)), Math.max(150, s.walker.y + (r() - 0.6) * 40))] };
      }
      return r() < 0.02 ? { pointer: { x: r() * PW, y: r() * PH }, pointerInside: true } : {};
    };
    const recs = paintRun(w, t, t + 20_000, script, { compareEvery: 5 });
    assert.ok(recs.filter((x) => x.plan !== null && !x.plan.full).length > 20, `seed ${seed}: partial paints happened`);
  }
});

// ---------------------------------------------------------------------------------------------
// Static: the sprite methods only in the partial path; the QML wiring.
// ---------------------------------------------------------------------------------------------

/// The body of `function name(` in a JS or QML text (brace matched).
function body(code, name) {
  const at = code.indexOf(`function ${name}(`);
  if (at < 0) return "";
  const open = code.indexOf("{", at);
  let depth = 0;
  for (let i = open; i < code.length; i++) {
    if (code[i] === "{") depth++;
    else if (code[i] === "}" && --depth === 0) return code.slice(open + 1, i);
  }
  return "";
}

test("LEY58 T-PLAN-STAGE static: drawImage, getImageData and createImageData appear only in the stage partial path", () => {
  const sprite = /\b(drawImage|getImageData|createImageData|putImageData)\b/;
  for (const name of readdirSync(CORE).filter((n) => n.endsWith(".mjs"))) {
    const code = codeOnly(readFileSync(new URL(name, CORE), "utf8"));
    if (name !== "stagepaint.mjs") assert.ok(!sprite.test(code), `core/${name} uses a sprite method`);
    assert.ok(!/\bputImageData\b/.test(code), `core/${name} uses putImageData (not whitelisted)`);
  }
  const sp = codeOnly(readFileSync(new URL("stagepaint.mjs", CORE), "utf8"));
  const full = body(sp, "paintStage");
  assert.ok(full.length > 0, "paintStage exists");
  assert.ok(!sprite.test(full), "the full paintStage never uses the sprite methods");
  assert.ok(/\bdrawImage\b/.test(body(sp, "paintStagePartial")) || /\bdrawImage\b/.test(sp.replace(full, "")), "the partial path blits sprites (R4)");
});

test("LEY58 T-PLAN-STAGE static: LockEyesEyes.qml plans, paints partially, records and routes the stage cost", () => {
  const qml = codeOnly(readFileSync(new URL("../../packaging/quickshell/SoosLockEyes/LockEyesEyes.qml", import.meta.url), "utf8"));
  assert.ok(body(qml, "step").includes("Core.planStage("), "step() plans the stage paint");
  assert.ok(body(qml, "repaintAll").includes("Core.invalidateStagePaint("), "repaintAll() invalidates the stage canvas state");
  const at = qml.indexOf("onPaint:");
  const open = qml.indexOf("{", at);
  let depth = 0;
  let end = open;
  for (let i = open; i < qml.length; i++) {
    if (qml[i] === "{") depth++;
    else if (qml[i] === "}" && --depth === 0) {
      end = i;
      break;
    }
  }
  const paint = qml.slice(open, end);
  const partial = paint.indexOf("Core.paintStagePartial(");
  const done = paint.indexOf("Core.stageDone(");
  const cost = paint.lastIndexOf("Core.reportStageCost(");
  assert.ok(partial >= 0, "onPaint uses Core.paintStagePartial");
  assert.ok(done > partial, "onPaint records the painted stage frame after painting");
  assert.ok(cost > partial, "the partial paint's cost goes to Core.reportStageCost");
});

test("LEY58 T-PLAN-STAGE oracle: the RGBA raster round-trips a sprite through getImageData and drawImage", () => {
  const a = rgbaRaster(64, 48);
  a.fillStyle = "#ffffff";
  a.beginPath();
  a.arc(20, 20, 6, 0, Math.PI * 2);
  a.fill();
  a.fillStyle = "rgba(255,255,255,0.09)";
  a.fillRect(30, 10, 8, 8);
  const ref = rgbaRaster(64, 48);
  ref.px.set(a.px);
  const sprite = a.getImageData(10, 8, 32, 24);
  a.clearRect(0, 0, 64, 48);
  a.drawImage(sprite, 10, 8);
  const d = compareRasters(a, ref, null);
  assert.equal(d.outside, 0, "an unrotated blit at a whole pixel equals the arcs");
  // Moved by (5, 3): the same pixels, shifted.
  const b = rgbaRaster(64, 48);
  b.drawImage(sprite, 15, 11);
  const k = ((20 + 3) * 64 + (20 + 5)) * 4;
  assert.ok(b.px[k + 3] > 0.99, "the disc centre moved with the blit");
  assert.throws(() => b.drawImage({ width: 2, height: 2 }, 0, 0), "drawImage needs image data");
});
