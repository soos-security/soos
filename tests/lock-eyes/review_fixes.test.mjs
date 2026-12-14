// Candid review of PR A (c6ea62cf, CHANGES_REQUESTED), items 1, 2 and 5:
// (1) the watchdog fault of the core reaches the QML (Core.faulted read after tick and after
//     reportFrameCost), so the band is removed and nothing repaints afterwards;
// (2) the per-frame typed arrays are reused per controller (auditor constraint 28);
// (5) the feed back-off resets on any valid line, eyes 0 included (auditor constraint 24).

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { Core, makeCtrl, drive, recordingContext } from "./helpers.mjs";

const MODULE = new URL("../../packaging/quickshell/SoosLockEyes/", import.meta.url);
const read = (name) => readFileSync(new URL(name, MODULE), "utf8");

/// The body of `function name(...) { ... }` in a QML text (brace matched).
function functionBody(qml, name) {
  const at = qml.indexOf(`function ${name}(`);
  assert.ok(at >= 0, `function ${name} exists`);
  const open = qml.indexOf("{", at);
  let depth = 0;
  for (let i = open; i < qml.length; i++) {
    if (qml[i] === "{") depth++;
    else if (qml[i] === "}" && --depth === 0) return qml.slice(open + 1, i);
  }
  return "";
}

test("review 1: Core.faulted reports the watchdog fault", () => {
  const ctrl = makeCtrl();
  drive(ctrl, 0, 1000, 16);
  assert.equal(typeof Core.faulted, "function");
  assert.equal(Core.faulted(ctrl), false);
  for (let i = 0; i < 10; i++) Core.reportFrameCost(ctrl, 80);
  assert.equal(Core.faulted(ctrl), true, "10 slow frames fault the controller");
});

test("review 1: LockEyesEyes.qml reads Core.faulted after tick and after reportFrameCost", () => {
  const qml = read("LockEyesEyes.qml");
  const step = functionBody(qml, "step");
  const tickAt = step.indexOf("Core.tick(");
  const checkAt = step.indexOf("Core.faulted(", tickAt);
  assert.ok(tickAt >= 0 && checkAt > tickAt, "step() checks Core.faulted after Core.tick");
  assert.ok(
    step.indexOf("Core.frame(") > checkAt,
    "no Core.frame of a faulted controller in step()",
  );
  const paintAt = qml.indexOf("onPaint:");
  const paint = qml.slice(paintAt, qml.indexOf("MouseArea", paintAt));
  const costAt = paint.indexOf("Core.reportFrameCost(");
  assert.ok(costAt >= 0 && paint.indexOf("Core.faulted(", costAt) > costAt,
    "onPaint checks Core.faulted after reportFrameCost");
  const calls = qml.match(/if \(Core\.faulted\(root\.ctrl\)\)\s*\{?\s*root\.fault\(\)/g) || [];
  assert.ok(calls.length >= 2, "both checks call root.fault()");
});

test("review 2: frame() reuses its typed arrays per controller", () => {
  const a = makeCtrl();
  const b = makeCtrl();
  drive(a, 0, 1000, 16);
  drive(b, 0, 1000, 16);
  const f1 = Core.frame(a, 1000);
  const f2 = Core.frame(a, 1000);
  assert.equal(f1.cls, f2.cls, "the class array is reused");
  assert.equal(f1.glow, f2.glow, "the glow array is reused");
  assert.equal(f1.bucket, f2.bucket, "the painter's bucket array is reused");
  assert.ok(f1.bucket instanceof Uint8Array && f1.bucket.length >= f1.count);
  const g = Core.frame(b, 1000);
  assert.notEqual(g.cls, f1.cls, "per controller");
  assert.notEqual(g.bucket, f1.bucket, "per controller");
  // The painter fills the frame's bucket array instead of allocating one.
  const before = f1.bucket;
  Core.paintBand(recordingContext([]), f1);
  assert.equal(f1.bucket, before);
});

test("review 5: a valid feed line is told apart from an invalid one", () => {
  assert.equal(typeof Core.validFeedLine, "function");
  const off = '{"state":"idle","available":false,"sequence":0,"remote_view":false,"alarm":false,"eyes":0}';
  assert.equal(Core.validFeedLine(off), true, "a valid line with eyes 0 is valid");
  assert.equal(Core.validFeedLine("{"), false);
  assert.equal(Core.validFeedLine(off.replace('"eyes":0', '"eyes":7')), false);
});

test("review 5: LockEyesFeed.qml resets the back-off on any valid line", () => {
  const accept = functionBody(read("LockEyesFeed.qml"), "accept");
  assert.ok(accept.includes("Core.validFeedLine("), "accept() asks whether the line is valid");
  assert.ok(!/eyes\s*>\s*0[^;]*\)\s*\n?\s*root\.backoffMs/.test(accept),
    "the reset is not limited to eyes > 0");
  assert.ok(accept.includes("root.backoffMs = 1000"));
});
