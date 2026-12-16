// PR C of the lock-screen mascot (GitHub #840, spec AI/architect_spec_lock_eyes_mascot.md
// sections 3.5, 3.6, 7.4, 11.2 and 11.3): static checks of LEY32 and LEY55 on the QML, the
// core, the probe, the uninstaller and Docs section 14. (The spec places them in a new Rust
// module; they are Node tests here so tests/invariants/src/lib.rs stays untouched.)

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync, existsSync } from "node:fs";
import { codeOnly } from "./mascot_helpers.mjs";

const ROOT = new URL("../../", import.meta.url);
const read = (p) => readFileSync(new URL(p, ROOT), "utf8");
const QML = "packaging/quickshell/SoosLockEyes/LockEyesEyes.qml";
const CORE = "packaging/quickshell/SoosLockEyes/core/";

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
const fn = (code, name) => blockAfter(code, code.indexOf(`function ${name}(`));

test("LEY32 T-STATIC (C): the giant, wall and paw modules exist and the uninstaller lists them", () => {
  for (const n of ["giant.mjs", "wall.mjs", "swipe.mjs"]) assert.ok(existsSync(new URL(CORE + n, ROOT)), n);
  const line = read("scripts/uninstall.sh").split("\n").find((l) => l.startsWith("LOCK_EYES_CORE_FILES=("));
  const listed = line.slice("LOCK_EYES_CORE_FILES=(".length, -1).split(/\s+/).sort();
  const present = readdirSync(new URL(CORE, ROOT)).filter((n) => n.endsWith(".mjs")).sort();
  assert.deepEqual(listed, present);
});

test("LEY55 T-STATIC: no key path into giant mode; the module reads no key", () => {
  const code = codeOnly(read(QML));
  for (const bad of ["Keys.", "Qt.Key_", "Shortcut", "forceActiveFocus", "focus: true"]) assert.ok(!code.includes(bad), bad);
  for (const n of readdirSync(new URL(CORE, ROOT)).filter((x) => x.endsWith(".mjs"))) {
    const text = read(CORE + n);
    assert.ok(!/\bkeydown\b|\bkeyCode\b|\bevent\.key\b|"g"\s*\)/.test(text), `${n} reads no key`);
  }
});

test("LEY55 T-STATIC: the hooks take no argument, return nothing, are one try block; keystroke steps at once", () => {
  const code = codeOnly(read(QML));
  for (const h of ["passwordRejected", "unlocking", "keystroke"]) {
    assert.ok(code.includes(`function ${h}() {`), `${h}() has no argument`);
    const body = fn(code, h).trim();
    assert.ok(body.startsWith("try {") && /\}\s*catch\s*\(e\)\s*\{\s*\}$/.test(body), `${h} is one try block`);
    assert.ok(!/\breturn\b/.test(body), `${h} returns nothing`);
  }
  assert.ok(fn(code, "keystroke").includes("root.step(0)"));
});

test("LEY55 T-STATIC: debugGiant is probe-gated and only enqueues synthesized pointer events", () => {
  const code = codeOnly(read(QML));
  const body = fn(code, "debugGiant").trim();
  assert.ok(body.startsWith("if (root.probe !== true)"), body.slice(0, 40));
  assert.ok(body.includes("Core.pushPointerEvent("));
  for (const bad of ["enterGiant", "startGiant", "Core.stageTick(", "lockerHooks ="]) assert.ok(!body.includes(bad), bad);
});

test("LEY55 T-STATIC: the wall hides the band, keeps the pointer area enabled, and faults remove it", () => {
  const code = codeOnly(read(QML));
  const canvas = blockAfter(code, code.search(/\bCanvas\s*\{/));
  assert.match(canvas, /visible:[^\n]*!root\.wallOn/);
  const area = blockAfter(code, code.search(/\bMouseArea\s*\{/));
  assert.match(area, /enabled:[^\n]*root\.wallOn/);
  const f = fn(code, "fault");
  assert.ok(f.includes("root.wallOn = false"), "fault() hides the wall");
  const step = fn(code, "step");
  const at = step.indexOf("Core.stageFaulted(");
  assert.ok(at > step.indexOf("Core.stageTick(") && at < step.indexOf("Core.tick("), "a giant exception faults right after the stage step");
  const wallScene = blockAfter(code, code.indexOf("id: wallScene") - 40);
  assert.match(wallScene, /visible:[^\n]*!root\.faulted/);
});

test("LEY55 T-STATIC: Docs section 14 declares the hooks binding and keystroke() on every key, Escape included", () => {
  const doc = read("Docs/LOCKSCREEN_WIDGET.md");
  const at = doc.indexOf("## 14");
  assert.ok(at >= 0);
  const s14 = doc.slice(at);
  assert.ok(s14.includes('property: "lockerHooks"'), "the lockerHooks Binding");
  assert.ok(/keystroke\(\)[^.]*every key[^.]*Escape/i.test(s14), "keystroke() on every key press, Escape included");
  assert.ok(/giant/i.test(s14) && /double/i.test(s14) && /push/i.test(s14), "the giant exits are documented");
});
