// PR B1a of the lock-screen mascot (GitHub #840, spec AI/architect_spec_lock_eyes_mascot.md
// revision 3): static checks of LockEyesEyes.qml that need the QML text (the Rust module
// tests/invariants/src/lock_eyes_mascot_contract.rs holds the rest).
//
// - LEY30 (section 2.3, plan-evaluator finding 7): cost routing. In the stage modes `onPaint`
//   calls Core.paintStage, reports the band's own cost to Core.reportFrameCost, reads
//   Core.faulted (the order review_fixes pins), then reports the stage cost to
//   Core.reportStageCost; the Canvas geometry comes from Core.stageCanvasRect and the frame
//   timer from the stage interval as well.
// - LEY29 (sections 3.2, 3.3a, finding N4): the MouseArea handlers enqueue through
//   Core.pushPointerEvent with a Date.now() time stamp and step at once when it asks for it.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { codeOnly } from "./mascot_helpers.mjs";

const MODULE = new URL("../../packaging/quickshell/SoosLockEyes/", import.meta.url);
const qml = () => codeOnly(readFileSync(new URL("LockEyesEyes.qml", MODULE), "utf8"));
const raw = () => readFileSync(new URL("LockEyesEyes.qml", MODULE), "utf8");

/// The text of the brace block that follows `from` (brace matched); "" when none.
function blockAfter(text, from) {
  const open = text.indexOf("{", from);
  if (from < 0 || open < 0) return "";
  let depth = 0;
  for (let i = open; i < text.length; i++) {
    if (text[i] === "{") depth++;
    else if (text[i] === "}" && --depth === 0) return text.slice(open + 1, i);
  }
  return "";
}

function block(text, name) {
  const re = new RegExp(`(^|[^\\w.])${name}\\s*\\{`, "m");
  const m = re.exec(text);
  return m ? blockAfter(text, m.index + m[0].length - 1) : "";
}

function handler(area, name) {
  const at = area.indexOf(`${name}:`);
  return at < 0 ? "" : blockAfter(area, at);
}

test("LEY30 T-STAGE static: onPaint routes the band cost, then faulted, then the stage cost", () => {
  const text = raw();
  const paintAt = text.indexOf("onPaint:");
  assert.ok(paintAt >= 0);
  const paint = blockAfter(text, paintAt);
  assert.ok(paint.includes("Core.paintBand("), "notch mode still paints the band (PR A)");
  const stageAt = paint.indexOf("Core.paintStage(");
  assert.ok(stageAt >= 0, "the stage modes call Core.paintStage");
  const costs = [...paint.matchAll(/Core\.reportFrameCost\(/g)].map((m) => m.index);
  assert.ok(costs.length >= 1);
  const stageCost = paint.indexOf("Core.reportStageCost(");
  assert.ok(stageCost >= 0, "the stage cost goes to Core.reportStageCost");
  const lastBand = costs.filter((i) => i < stageCost).pop();
  assert.ok(lastBand !== undefined, "the band cost is reported before the stage cost");
  const faulted = paint.indexOf("Core.faulted(", lastBand);
  assert.ok(faulted > lastBand && faulted < stageCost, "Core.faulted is read between the two reports");
  assert.ok(paint.includes("catch"), "onPaint keeps its try/catch");
  assert.ok(/stagePaints\s*=/.test(paint), "the stage paints are counted for the offscreen probe");
});

test("LEY30 T-STAGE static: the Canvas geometry and the timer follow the stage", () => {
  const code = qml();
  assert.ok(code.includes("Core.stageCanvasRect("), "the Canvas rectangle comes from the stage");
  assert.ok(code.includes("Core.stageInterval("), "the frame timer uses the stage interval");
  assert.ok(code.includes("Core.stageTick("), "the step runs the stage");
  assert.ok(code.includes("Core.createStage("), "rebuild() creates the stage");
  const step = blockAfter(code, code.indexOf("function step("));
  const tickAt = step.indexOf("Core.stageTick(");
  const bandTick = step.indexOf("Core.tick(");
  assert.ok(tickAt >= 0 && bandTick > tickAt, "the stage step returns the band's input, then the band ticks");
});

test("LEY29 T-GESTURE static: the MouseArea enqueues stamped events and steps on press, release and cancel", () => {
  const code = qml();
  const area = block(code, "MouseArea");
  assert.ok(area.length > 0, "a MouseArea");
  for (const h of ["onPressed", "onPositionChanged", "onReleased", "onCanceled"]) {
    const body = handler(area, h);
    assert.ok(body.length > 0, `${h} exists`);
    assert.ok(body.includes("Core.pushPointerEvent("), `${h} enqueues through Core.pushPointerEvent`);
    assert.ok(body.includes("Date.now()"), `${h} stamps the event with Date.now()`);
    assert.ok(/\btry\b/.test(body) && /\bcatch\b/.test(body), `${h} is guarded`);
  }
  for (const h of ["onReleased", "onCanceled"]) assert.ok(handler(area, h).includes("step(0)"), `${h} steps at once`);
  assert.ok(!/pending\w*\.length\s*>=?\s*8/.test(code), "no step on 8 pending events (finding N4: moves coalesce)");
});
