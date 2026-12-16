// Owner report of 2026-12-16: the locker's dot field that follows the pointer (its Face
// MouseArea, hoverEnabled) got no hover while the eyes module was loaded above it. Qt Quick
// delivers hover along one parent chain only, so the module's HoverHandler, declared on the
// module's root item, hid every hover from the locker items under it, blocking or not
// (reproduced offscreen by scripts/lock_eyes_hover_check.sh). These static checks pin the
// non-blocking configuration of LockEyesEyes.qml (Docs/LOCKSCREEN_WIDGET.md section 14.10).

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, existsSync, statSync } from "node:fs";

const ROOT = new URL("../../", import.meta.url);
const read = (path) => readFileSync(new URL(path, ROOT), "utf8");
const EYES = "packaging/quickshell/SoosLockEyes/LockEyesEyes.qml";

/// Lines without `//` comments, so commented-out code never satisfies a check.
const codeOnly = (qml) => qml.split("\n").map((l) => l.replace(/^\s*\/\/.*$/, "")).join("\n");

/// The bodies of every `Name { ... }` block (brace matched).
function blocks(qml, name) {
  const out = [];
  const re = new RegExp(`(^|[^A-Za-z0-9_.])${name}\\s*\\{`, "g");
  let m;
  while ((m = re.exec(qml)) !== null) {
    const open = qml.indexOf("{", m.index + m[1].length);
    let depth = 0;
    for (let i = open; i < qml.length; i++) {
      if (qml[i] === "{") depth++;
      else if (qml[i] === "}" && --depth === 0) {
        out.push(qml.slice(open + 1, i));
        break;
      }
    }
  }
  return out;
}

/// The direct property lines of a block body (depth 0 only).
function topLevel(body) {
  let depth = 0;
  const lines = [];
  let line = "";
  for (const c of body) {
    if (c === "{") depth++;
    if (depth === 0) line += c;
    if (c === "}") depth--;
    if (c === "\n") {
      lines.push(line.trim());
      line = "";
    }
  }
  lines.push(line.trim());
  return lines.filter((l) => l.length > 0);
}

const prop = (body, name) => {
  const line = topLevel(body).find((l) => l.startsWith(`${name}:`));
  return line === undefined ? undefined : line.slice(name.length + 1).trim();
};

test("hover: the one HoverHandler is passive, non-blocking and on the window's content item", () => {
  const code = codeOnly(read(EYES));
  const hovers = blocks(code, "HoverHandler");
  assert.equal(hovers.length, 1, "exactly one HoverHandler");
  const h = hovers[0];
  assert.equal(prop(h, "acceptedButtons"), "Qt.NoButton", "it takes no button");
  assert.equal(prop(h, "blocking"), "false", "it never blocks hover behind it");
  const parent = prop(h, "parent");
  assert.ok(parent !== undefined && parent.includes("root.Window.contentItem"),
    "it sits on the window's content item, the common ancestor of the module and the locker");
  assert.ok(!/\bgrab|cursorShape|margin/.test(h), "it grabs nothing and changes no cursor");
});

test("hover: the handler goes back under the module when the module is destroyed", () => {
  const code = codeOnly(read(EYES));
  assert.match(code, /Component\.onDestruction:\s*hover\.parent\s*=\s*root/,
    "no handler outlives the module on the locker's content item");
});

test("hover: positions are mapped from the handler's parent to the module", () => {
  const code = codeOnly(read(EYES));
  const h = blocks(code, "HoverHandler")[0];
  assert.match(h, /root\.mapFromItem\(hover\.parent/, "the pointer is mapped into the module");
  assert.match(h, /root\.pointerInside/, "it senses only points inside the module");
  assert.match(code, /pointerInside:\s*root\.pointerInside/, "the stage sees pointerInside of the module");
  assert.ok(!/pointerInside:\s*hover\.hovered/.test(code), "hovered alone is the whole window now");
});

test("hover: no item of the module accepts hover", () => {
  const code = codeOnly(read(EYES));
  const areas = blocks(code, "MouseArea");
  assert.equal(areas.length, 1, "one MouseArea");
  assert.equal(prop(areas[0], "hoverEnabled"), "false", "the MouseArea takes no hover");
  assert.equal(prop(areas[0], "preventStealing"), "false");
  assert.ok(!/acceptHoverEvents|hoverEnabled:\s*true/.test(code), "nothing else accepts hover");
});

test("hover: the offscreen reproduction ships with the module", () => {
  const script = "scripts/lock_eyes_hover_check.sh";
  const qml = "tests/lock-eyes/qml/tst_lock_eyes_hover.qml";
  for (const p of [script, qml]) assert.ok(existsSync(new URL(p, ROOT)), `${p} exists`);
  assert.ok((statSync(new URL(script, ROOT)).mode & 0o111) !== 0, "the script is executable");
  const s = read(script);
  assert.match(s, /QT_QPA_PLATFORM=offscreen/, "offscreen only");
  assert.match(s, /-u WAYLAND_DISPLAY/, "never reaches the session");
  const t = read(qml);
  for (const mode of ["debugGiant", "debugFall", "under.containsMouse", "mousePress"])
    assert.ok(t.includes(mode), `the QML test covers ${mode}`);
});
