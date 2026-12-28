// GitHub #1045 (matrix LEB1 to LEB4): the eyes are a fixed bar. A click pokes them, a drag does
// nothing, nothing in the module can move the bar, and its colours are the soos design or the
// desktop's, always readable.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { Core, W, H, DAY, feed, makeCtrl, recordingContext } from "./helpers.mjs";
import { rasterContext, createFlashMeter } from "./flash_metric.mjs";

const MODULE = new URL("../../packaging/quickshell/SoosLockEyes/", import.meta.url);
const QML = readFileSync(new URL("LockEyesEyes.qml", MODULE), "utf8")
  .split("\n")
  .map((l) => l.replace(/^\s*\/\/.*$/, ""))
  .join("\n");

const DESKTOPS = {
  mono: { surface: "#000000", text: "#ffffff", accent: "#ffffff" },
  breeze: { surface: "#202326", text: "#fcfcfc", accent: "#3daee9" },
  light: { surface: "#eff0f1", text: "#232629", accent: "#3daee9" },
  grey: { surface: "#777777", text: "#777777", accent: "#787878" },
};
const palettes = () => [
  ["brand", Core.BRAND],
  ...Object.entries(DESKTOPS).map(([name, c]) => [name, Core.systemPalette(c)]),
];
const LOOKS = ["calm", "scan", "miss", "ok", "alarm"];

/// Every fill and stroke colour of a whole paint.
function styles(ctrl) {
  const calls = [];
  Core.paintBand(recordingContext(calls), Core.frame(ctrl, 0));
  return new Set(calls.filter(([k]) => k === "set:fillStyle" || k === "set:strokeStyle").map(([, v]) => v));
}

test("LEB1: a click inside the outline is one poke, a drag or a cancel is none", () => {
  const tap = Core.createTap();
  Core.tapPress(tap, 300, 40);
  Core.tapMove(tap, 303, 42);
  assert.equal(Core.tapRelease(tap, 302, 41), true);
  assert.equal(Core.tapRelease(tap, 302, 41), false, "a release without a press");
  Core.tapPress(tap, 300, 40);
  Core.tapMove(tap, 300, 40 + Core.TAP_PX + 1);
  assert.equal(Core.tapRelease(tap, 300, 40), false, "back at the start after a drag");
  Core.tapPress(tap, 300, 40);
  Core.tapCancel(tap);
  assert.equal(Core.tapRelease(tap, 300, 40), false);
  for (const bad of [NaN, Infinity, undefined]) {
    Core.tapPress(tap, 300, 40);
    Core.tapMove(tap, bad, 40);
    assert.equal(Core.tapRelease(tap, 300, 40), false, `a ${bad} position`);
    assert.equal(Core.tapAccepts(bad, 40, W, H), false);
  }
});

test("LEB1: presses outside the slanted outline are refused", () => {
  assert.equal(Core.tapAccepts(W / 2, H / 2, W, H), true);
  for (const [x, y] of [[1, H - 1], [W - 1, H - 1], [W / 2, -1], [W / 2, H + 1], [-1, 1], [W + 1, 1]])
    assert.equal(Core.tapAccepts(x, y, W, H), false, `(${x}, ${y})`);
  assert.equal(Core.tapAccepts(0, 0, 0, 0), false);
});

test("LEB2: the module holds nothing that moves the bar", () => {
  const core = readdirSync(new URL("core/", MODULE));
  for (const gone of ["stage", "walker", "giant", "wall", "mascot", "padlock", "gesture", "swipe", "brain"])
    assert.ok(!core.some((n) => n.startsWith(gone)), `core/${gone}* is gone`);
  for (const gone of ["createStage", "createMascot", "takeFallRequest", "stageWall"])
    assert.equal(Core[gone], undefined, `Core.${gone} is gone`);
  assert.ok(!/fallRequested/.test(QML), "nobody reads the fifth poke's mark");
  assert.ok(!/Animation|Behavior on|Transition|drag\s*\.|transform:|rotation|scale:/.test(QML), "nothing is animated or dragged");
  assert.match(QML, /x: root\.bandX\s+y: 0\s/, "the canvas has one place, at the top edge");
});

test("LEB2: lockers written for the companion keep working", () => {
  for (const line of ["property var keepOut: []", "property bool lockerHooks: false"]) assert.ok(QML.includes(line), line);
  for (const hook of ["passwordRejected", "unlocking", "keystroke"]) assert.ok(QML.includes(`function ${hook}()`), hook);
});

test("LEB3: without a palette the colours are the reference ones; with one they are its own", () => {
  assert.ok(styles(makeCtrl()).has(Core.COLOURS.module));
  const ctrl = makeCtrl({ palette: Core.BRAND });
  let seen = styles(ctrl);
  assert.ok(seen.has("#0047BB") && seen.has("#EDF1FF"), [...seen].join(" "));
  assert.ok(![...seen].some((s) => s === "#ffffff" || s === "#111113" || s.startsWith("rgba(255,255,255")), [...seen].join(" "));
  Core.setPalette(ctrl, Core.systemPalette(DESKTOPS.breeze));
  seen = styles(ctrl);
  assert.ok(seen.has("#202326") && seen.has("#3daee9"), [...seen].join(" "));
  Core.setPalette(ctrl, "nonsense");
  assert.ok(styles(ctrl).has(Core.COLOURS.module));
});

test("LEB3: each mood is painted in its own look", () => {
  const p = Core.systemPalette(DESKTOPS.breeze);
  const looks = { idle: "calm", sleep: "calm", intent: "calm", scan: "scan", miss: "miss", bad: "miss", ok: "ok", alarm: "alarm" };
  for (const [mood, look] of Object.entries(looks)) {
    const calls = [];
    const fr = Object.assign(Core.frame(makeCtrl({ palette: p }), 0), { mood, alarm: mood === "alarm" });
    Core.paintBand(recordingContext(calls), fr);
    const seen = new Set(calls.filter(([k]) => k === "set:fillStyle").map(([, v]) => v));
    for (const key of ["module", "lit", "halo", "dim"]) assert.ok(seen.has(p[look][key]), `${mood}: ${key} of ${look}`);
  }
});

test("LEB3: other colours repaint the whole bar, the same ones repaint nothing", () => {
  const ctrl = makeCtrl({ palette: Core.BRAND });
  const plan = () => Core.planPaint(ctrl, Core.frame(ctrl, 0), 0, 1);
  Core.paintedFrame(ctrl, Core.frame(ctrl, 0), 0);
  assert.equal(plan(), null);
  Core.setPalette(ctrl, Core.systemPalette(DESKTOPS.light));
  assert.equal(plan().full, true);
});

test("LEB4: the eyes are readable in every look of every palette", () => {
  for (const [name, p] of palettes())
    for (const look of LOOKS) {
      const ink = p[look];
      assert.ok(Core.contrast(ink.lit, ink.module) >= Core.MIN_CONTRAST, `${name} ${look}: ${ink.lit} on ${ink.module}`);
      assert.ok(Core.contrast(ink.heart, ink.module) >= Core.MIN_CONTRAST, `${name} ${look} heart`);
    }
});

test("LEB4: a desktop colour that is not one gives the soos design; QML's alpha is dropped", () => {
  for (const c of [null, undefined, {}, { surface: "red" }, { surface: "#12" }, { surface: 3 }])
    assert.equal(Core.systemPalette(c), Core.BRAND);
  const p = Core.systemPalette({ surface: "#80202326", text: "x", accent: "nope" });
  assert.equal(p.calm.module, "#202326");
  assert.equal(p.calm.lit, "#ffffff");
});

test("LEB4: no palette makes a flash of a mood change", () => {
  const [bw, bh, fps, surfaceW, surfaceH] = [450, 59, 30, 1024, 576];
  const shape = Core.moduleShape(bw, bh);
  for (const [name, palette] of palettes()) {
    const ctrl = Core.createController({ seed: 4, density: 124, W: bw, H: bh, surfaceW, surfaceH, palette });
    const ctx = rasterContext(bw, bh, (x, y) => Core.insideModule(x, y, shape));
    const meter = createFlashMeter({ surfaceW, surfaceH, x0: 287, y0: 0, W: bw, H: bh, fps });
    for (let f = 0; f < fps * 12; f++) {
      const t = Math.round((f * 1000) / fps);
      const phase = Math.floor(t / 2000) % 4;
      const state = ["idle", "scanning", "not_recognized", "idle"][phase];
      Core.tick(ctrl, t, { feed: feed(state, { alarm: phase === 3 }), wall: DAY, pokes: f % 20 === 0 ? 1 : 0 });
      ctx.reset();
      Core.paintBand(ctx, Core.frame(ctrl, t));
      meter.push(ctx.rgb);
    }
    const r = meter.result();
    assert.ok(r.windowFlashes <= 3 && r.redFlashes === 0, `${name}: ${JSON.stringify(r)}`);
  }
});

test("LEB7: the feed gives the face after the state, but for the first line", () => {
  const accept = readFileSync(new URL("LockEyesFeed.qml", MODULE), "utf8").split("function accept(")[1];
  assert.match(accept, /if \(root\.face === null\)\s+root\.face = face;\s+root\.state = parsed\.state;[\s\S]+?root\.face = face;/);
});

// GitHub #1049: a refusal needs a face that was seen.
function moodsOf(steps) {
  const ctrl = makeCtrl();
  const seen = new Set();
  let t = 0;
  for (const [state, face, ms] of steps) {
    for (const end = t + ms; t < end; t += 50) {
      Core.tick(ctrl, t, { feed: feed(state, face === undefined ? {} : { face }), wall: DAY });
      seen.add(Core.inspect(ctrl).mood);
    }
  }
  return seen;
}

test("LEB7: scans without a face refuse nobody", () => {
  const cycle = [["scanning", false, 1200], ["not_recognized", false, 1500], ["idle", false, 1500]];
  assert.ok(!moodsOf(Array(20).fill(cycle).flat()).has("miss"));
});

test("LEB7: a face seen during the scan is refused", () => {
  // The daemon keeps the bit until the scan ends; the line of the end has none.
  assert.ok(moodsOf([["scanning", true, 800], ["not_recognized", false, 500]]).has("miss"));
  // With an intent gesture the whole scan waits for the gesture.
  assert.ok(moodsOf([["awaiting_intent", false, 400], ["awaiting_intent", true, 800], ["not_recognized", false, 500]]).has("miss"));
  assert.ok(!moodsOf([["awaiting_intent", false, 800], ["not_recognized", false, 500]]).has("miss"));
  // A scan too short to be seen: the last line carries the face.
  assert.ok(moodsOf([["idle", false, 400], ["not_recognized", true, 500]]).has("miss"));
  // A face of an earlier scan does not count.
  const before = [["scanning", true, 800], ["idle", false, 500], ["scanning", false, 800], ["not_recognized", false, 500]];
  assert.ok(!moodsOf(before).has("miss"));
  // The bit goes back to false while the state stays: another scan has begun.
  assert.ok(!moodsOf([["scanning", true, 800], ["scanning", false, 800], ["not_recognized", false, 500]]).has("miss"));
});

test("LEB7: without the signal the reason is unknown and the look shows", () => {
  assert.ok(moodsOf([["scanning", undefined, 800], ["not_recognized", undefined, 500]]).has("miss"));
});

test("LEB7: a refusal is red on every bar", () => {
  const bars = { soos: Core.BRAND, black: Core.systemPalette(DESKTOPS.mono), white: Core.systemPalette({ surface: "#ffffff", text: "#000000", accent: "#000000" }), light: Core.systemPalette(DESKTOPS.light) };
  for (const [name, p] of Object.entries(bars)) {
    const [r, g, b] = Core.parseHex(p.miss.lit);
    assert.ok(r > g + 90 && r > b + 90, `${name}: ${p.miss.lit}`);
    assert.ok(Core.contrast(p.miss.lit, p.miss.module) >= Core.MIN_CONTRAST, name);
  }
  assert.equal(Core.CLASSIC.miss, Core.CLASSIC.calm);
});
