// LEY15 T-STATIC (spec sections 5.1, 8, 9.2): the shared core is dependency-free and written
// in the dialect quickshell's QV4 engine accepts (ES2016 plus the features verified on Qt
// 6.11.1). Every banned API and syntax is absent from every core/*.mjs, every import is a
// relative path inside core/, and owner ruling R3 holds (no sunglasses egg).

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync, existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const here = dirname(fileURLToPath(import.meta.url));
const CORE = join(here, "../../packaging/quickshell/SoosLockEyes/core");

/// The modules of spec section 5.1 (PR A).
const REQUIRED = [
  "constants.mjs",
  "rng.mjs",
  "math.mjs",
  "geometry.mjs",
  "eyes.mjs",
  "fx.mjs",
  "moods.mjs",
  "feed.mjs",
  "pacing.mjs",
  "painter.mjs",
  "index.mjs",
];

function coreFiles() {
  return readdirSync(CORE)
    .filter((n) => n.endsWith(".mjs"))
    .sort()
    .map((n) => ({ name: n, text: readFileSync(join(CORE, n), "utf8") }));
}

/// Source without comments; string and template literal contents are blanked (their quotes
/// kept), so identifiers in comments or strings never count. Regex literals are not expected
/// in the core; their text stays visible to the checks.
export function stripCommentsAndStrings(src) {
  let out = "";
  let i = 0;
  const n = src.length;
  while (i < n) {
    const c = src[i];
    const d = src[i + 1];
    if (c === "/" && d === "/") {
      while (i < n && src[i] !== "\n") i++;
      continue;
    }
    if (c === "/" && d === "*") {
      i += 2;
      while (i < n && !(src[i] === "*" && src[i + 1] === "/")) {
        if (src[i] === "\n") out += "\n";
        i++;
      }
      i += 2;
      continue;
    }
    if (c === '"' || c === "'" || c === "`") {
      out += c;
      i++;
      while (i < n && src[i] !== c) {
        if (src[i] === "\\") i++;
        else if (src[i] === "\n") out += "\n";
        i++;
      }
      out += c;
      i++;
      continue;
    }
    out += c;
    i++;
  }
  return out;
}

/// `...` whose innermost open bracket is `{` (object rest or spread).
export function objectSpreadAt(code) {
  const stack = [];
  const hits = [];
  for (let i = 0; i < code.length; i++) {
    const c = code[i];
    if (c === "{" || c === "[" || c === "(") stack.push(c);
    else if (c === "}" || c === "]" || c === ")") stack.pop();
    else if (c === "." && code.startsWith("...", i)) {
      if (stack[stack.length - 1] === "{") hits.push(i);
      i += 2;
    }
  }
  return hits;
}

/// Class fields: an assignment or a bare `name;` at the top level of a class body.
export function classFieldsIn(code) {
  const hits = [];
  const re = /\bclass\s+[A-Za-z_$][\w$]*(?:\s+extends\s+[\w$.]+)?\s*\{/g;
  let m;
  while ((m = re.exec(code)) !== null) {
    let depth = 1;
    let i = m.index + m[0].length;
    let segment = "";
    while (i < code.length && depth > 0) {
      const c = code[i];
      if (c === "{") {
        depth++;
        if (depth === 2) segment += "{";
      } else if (c === "}") {
        depth--;
        if (depth === 1) segment += "}";
      } else if (depth === 1) {
        segment += c;
      }
      i++;
    }
    const field = /(?:^|[;}\n])\s*(?:static\s+)?[A-Za-z_$#][\w$]*\s*(?:=(?!=|>)|;)/g;
    let f;
    while ((f = field.exec(segment)) !== null) hits.push(f[0].trim());
  }
  return hits;
}

const BANNED = [
  [/\bMath\s*\.\s*random\b/, "Math.random"],
  [/\bDate\b/, "Date"],
  [/\bperformance\b/, "performance"],
  [/\bsetTimeout\b/, "setTimeout"],
  [/\bsetInterval\b/, "setInterval"],
  [/\brequestAnimationFrame\b/, "requestAnimationFrame"],
  [/\bPath2D\b/, "Path2D"],
  [/\bdocument\b/, "document"],
  [/\bwindow\b/, "window"],
  [/\bglobalThis\b/, "globalThis"],
  [/\bfetch\b/, "fetch"],
  [/\bXMLHttpRequest\b/, "XMLHttpRequest"],
  [/\bWebSocket\b/, "WebSocket"],
  [/\beval\b/, "eval"],
  [/\bFunction\s*\(/, "Function("],
  [/\bimport\s*\(/, "dynamic import("],
  [/\bimport\s*\.\s*meta\b/, "import.meta"],
  [/\bconsole\b/, "console"],
  [/\brequire\s*\(/, "require("],
  [/\bprocess\b/, "process"],
  [/\bAudio\b|\bAudioContext\b|\bspeechSynthesis\b/, "audio"],
  [/\bfillText\b|\bstrokeText\b/, "text drawing"],
  [/\basync\b/, "async"],
  [/\bawait\b/, "await"],
  [/\bfor\s+await\b/, "for await"],
  [/\?\.(?!\d)/, "optional chaining ?."],
  [/\?\?/, "nullish coalescing ??"],
  [/#[A-Za-z_$]/, "#private"],
  [/\bBigInt\b|\b\d[\d_]*n\b/, "BigInt"],
  [/\(\?<[=!]/, "regex lookbehind"],
  [/\(\?<[A-Za-z]/, "regex named group"],
];

test("LEY15 T-STATIC: every module of section 5.1 exists", () => {
  for (const name of REQUIRED) {
    assert.ok(existsSync(join(CORE, name)), `core/${name} exists`);
  }
});

test("LEY15 T-STATIC: no banned API or syntax in core/*.mjs", () => {
  const files = coreFiles();
  assert.ok(files.length >= REQUIRED.length);
  for (const { name, text } of files) {
    const code = stripCommentsAndStrings(text);
    for (const [re, what] of BANNED) {
      assert.ok(!re.test(code), `core/${name} uses ${what}`);
    }
    assert.deepEqual(objectSpreadAt(code), [], `core/${name} uses object rest/spread`);
    assert.deepEqual(classFieldsIn(code), [], `core/${name} declares class fields`);
  }
});

test("LEY15 T-STATIC: every import is a relative .mjs path inside core/", () => {
  const names = new Set(coreFiles().map((f) => f.name));
  for (const { name, text } of coreFiles()) {
    const code = stripCommentsAndStrings(text);
    const statements = code.match(/\bimport\b|\bexport\b[^;]*\bfrom\b/g) ?? [];
    const specifiers = [
      ...text.matchAll(/^\s*(?:import|export)\b[^;'"]*?\bfrom\s*(['"])([^'"]*)\1/gm),
      ...text.matchAll(/^\s*import\s*(['"])([^'"]*)\1/gm),
    ].map((m) => m[2]);
    const importCount = (code.match(/\bimport\b/g) ?? []).length;
    assert.ok(
      specifiers.length >= importCount,
      `core/${name}: every import has a static string specifier (${statements.length})`,
    );
    for (const spec of specifiers) {
      assert.match(spec, /^\.\/[a-z][a-z0-9_-]*\.mjs$/, `core/${name} imports ${spec}`);
      assert.ok(names.has(spec.slice(2)), `core/${name} imports a missing ${spec}`);
    }
  }
});

test("LEY15 T-STATIC: owner ruling R3, no sunglasses egg anywhere in the module", () => {
  const dir = join(here, "../../packaging/quickshell/SoosLockEyes");
  const texts = coreFiles().map((f) => [`core/${f.name}`, f.text]);
  for (const n of ["LockEyesEyes.qml", "LockEyesFeed.qml"]) {
    if (existsSync(join(dir, n))) texts.push([n, readFileSync(join(dir, n), "utf8")]);
  }
  for (const [name, text] of texts) {
    assert.ok(!/shades|sunglass|konami|\bGLINT\b|\bLENS\b/i.test(text), `${name} mentions the dropped egg`);
  }
});

test("LEY15 T-STATIC: the checkers themselves catch what they must", () => {
  const strip = stripCommentsAndStrings;
  assert.ok(!/\bMath\.random\b/.test(strip("// Math.random\nconst a = 'Math.random';")));
  assert.ok(/\bMath\.random\b/.test(strip("const a = Math.random();")));
  assert.equal(objectSpreadAt(strip("const a = { ...b };")).length, 1);
  assert.equal(objectSpreadAt(strip("const { a, ...r } = o;")).length, 1);
  assert.equal(objectSpreadAt(strip("const a = [...b]; f(...c); function g(...d) {}")).length, 0);
  assert.equal(objectSpreadAt(strip("if (x) { f(...c); }")).length, 0);
  assert.equal(classFieldsIn(strip("class A { x = 1; m() { this.y = 2; } }")).length, 1);
  assert.equal(classFieldsIn(strip("class A { static n = 1; }")).length, 1);
  assert.equal(classFieldsIn(strip("class A { constructor() { this.x = 1; } get y() { return 1; } }")).length, 0);
  const banned = (src) => BANNED.some(([re]) => re.test(strip(src)));
  assert.ok(banned("async function f() {}"));
  assert.ok(banned("const v = a?.b;"));
  assert.ok(banned("const v = a ?? b;"));
  assert.ok(!banned("const v = a ? .5 : b;"));
  assert.ok(banned("const v = 10n;"));
  assert.ok(!banned("const v = 10; const n = 2;"));
});
