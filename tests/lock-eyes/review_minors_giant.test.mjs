// Candid review of the giant LED wall (c9a0f01e), two MINOR items:
// (1) the giant's scan reaction window is the band's scan look (T.scanLook), not its own 4 s;
// (2) the giant watchdog calls of step() run inside its try (a throw faults the module instead
//     of leaving `stepping` stuck), and unlocking() steps at once like keystroke() so the wall
//     goes in the same step.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as Core from "../../packaging/quickshell/SoosLockEyes/core/index.mjs";
import { GIANT_SCAN_REACT_MS } from "../../packaging/quickshell/SoosLockEyes/core/stage.mjs";

const read = () =>
  readFileSync(new URL("../../packaging/quickshell/SoosLockEyes/LockEyesEyes.qml", import.meta.url), "utf8");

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

test("minor 1: the giant's scan reaction lasts exactly the band's scan look", () => {
  assert.equal(GIANT_SCAN_REACT_MS, Core.T.scanLook);
});

test("minor 2: the giant watchdog of step() runs inside the step's try", () => {
  const step = functionBody(read(), "step");
  const tryAt = step.indexOf("try {");
  const catchAt = step.indexOf("} catch (e) {", tryAt);
  assert.ok(tryAt >= 0 && catchAt > tryAt, "step() has its try");
  for (const call of ["Core.reportStageCost(", "Core.reportMascotCost(", "root.stepCost = "]) {
    const at = step.indexOf(call);
    assert.ok(at > tryAt && at < catchAt, `${call} is inside the try`);
  }
  const applies = [...step.matchAll(/root\.applyWall\(/g)].map((m) => m.index);
  assert.equal(applies.length, 2, "two applyWall calls in step()");
  for (const at of applies) assert.ok(at > tryAt && at < catchAt, "every applyWall is inside the try");
  const after = step.slice(step.indexOf("}", catchAt + "} catch (e) {".length));
  assert.ok(!/Core\.\w+\(/.test(after.slice(0, after.indexOf("root.stepping = false"))),
    "no core call after the try can leave `stepping` stuck");
});

test("minor 2: unlocking() steps at once outside the notch, like keystroke()", () => {
  const qml = read();
  const unlocking = functionBody(qml, "unlocking");
  assert.match(unlocking, /root\.pendingUnlock = true/);
  assert.match(unlocking, /Core\.stageMode\(root\.stage\) !== "notch"\)\s*root\.step\(0\)/);
  assert.match(unlocking, /else\s*root\.nudge\(\)/);
});
