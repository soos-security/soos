// Face-in-view signal of the lock-screen eyes (GitHub #840, owner decisions of 2026-12-20, spec
// AI/architect_spec_lock_eyes_face_signal.md section 4; matrix LEF7-LEF9). soos-daemon reports
// whether the face detector saw a face during the current scan; the eyes show the scan look
// only then, for T.scanLook or while the face stays (at most T.faceLookMax), and the #850
// cooldown still caps the looks. Without the signal (an older daemon) nothing changes.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { Core, DAY, feed } from "./helpers.mjs";
import { makeGiantWorld, gstep, grun, enterLive } from "./giant_helpers.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const MODULE = join(here, "../../packaging/quickshell/SoosLockEyes");

const BASE = '{"state":"scanning","available":true,"sequence":3,"remote_view":false,"alarm":false';

function band(seed = 1) {
  return Core.createController({ seed, density: 124, W: 760, H: 100, surfaceW: 1727, surfaceH: 972 });
}

// Runs `ms` of a feed, returns the number of scan looks started and the time spent in "scan".
function runner(c) {
  let t = 0;
  let prev = "idle";
  return {
    now: () => t,
    run(state, face, ms) {
      let looks = 0;
      let scanMs = 0;
      const end = t + ms;
      for (; t < end; t += 50) {
        const f = face === undefined ? feed(state) : feed(state, { face });
        Core.tick(c, t, { feed: f, wall: DAY });
        const m = Core.inspect(c).mood;
        if (m === "scan" && prev !== "scan") looks += 1;
        if (m === "scan") scanMs += 50;
        prev = m;
      }
      return { looks, scanMs };
    },
  };
}

// ----------------------------------------------------------------------------------------------
// LEF7: the parser
// ----------------------------------------------------------------------------------------------

test("LEF7: parseFeedFace reads the face key of a valid line", () => {
  assert.equal(typeof Core.parseFeedFace, "function");
  assert.equal(Core.parseFeedFace(BASE + ',"face":true,"eyes":124}'), true);
  assert.equal(Core.parseFeedFace(BASE + ',"face":false,"eyes":124}'), false);
});

test("LEF7: no key, a non-boolean value or an invalid line is no signal (null)", () => {
  assert.equal(Core.parseFeedFace(BASE + ',"eyes":124}'), null);
  for (const v of ['"true"', "1", "0", "null", "[]", "{}"]) {
    assert.equal(Core.parseFeedFace(BASE + ',"face":' + v + ',"eyes":124}'), null, v);
  }
  assert.equal(Core.parseFeedFace(BASE + ',"face":true,"eyes":7}'), null, "an invalid line");
  assert.equal(Core.parseFeedFace("{"), null);
  assert.equal(Core.parseFeedFace(42), null);
  assert.equal(Core.parseFeedFace('{"__proto__":{"face":true},"state":"idle"}'), null);
});

test("LEF7: parseFeedLine keeps its four fields whatever the face key", () => {
  const parsed = Core.parseFeedLine(BASE + ',"face":true,"eyes":124}');
  assert.deepEqual(parsed, { state: "scanning", remoteView: false, alarm: false, eyes: 124 });
});

test("LEF7: constants of the face look are bounded", () => {
  const T = Core.T;
  assert.ok(T.faceLookMax >= T.scanLook && T.faceLookMax <= T.scanCooldown + 5000, `faceLookMax ${T.faceLookMax}`);
  assert.ok(T.faceGap > 0 && T.faceGap <= 2000, `faceGap ${T.faceGap}`);
});

// ----------------------------------------------------------------------------------------------
// LEF8: the band
// ----------------------------------------------------------------------------------------------

test("LEF8: without the signal a scan behaves exactly as before (#850)", () => {
  const a = runner(band(2));
  const b = runner(band(2));
  a.run("idle", null, 1000);
  b.run("idle", undefined, 1000);
  for (let k = 0; k < 20; k += 1) {
    const x = a.run("scanning", null, 5000);
    const y = b.run("scanning", undefined, 5000);
    assert.deepEqual(x, y, `cycle ${k}`);
    assert.deepEqual(a.run("idle", null, 1000), b.run("idle", undefined, 1000));
  }
});

test("LEF8: scanning without a face shows no scan look", () => {
  const r = runner(band(3));
  r.run("idle", false, 1000);
  const { looks, scanMs } = r.run("scanning", false, 60_000);
  assert.equal(looks, 0);
  assert.equal(scanMs, 0);
});

test("LEF8: a face appearing while scanning starts the look at once", () => {
  const r = runner(band(4));
  r.run("idle", false, 1000);
  r.run("scanning", false, 3000);
  const { looks, scanMs } = r.run("scanning", true, 2000);
  assert.equal(looks, 1);
  assert.ok(scanMs >= 1900, `${scanMs} ms of scan look`);
});

test("LEF8: a scan that begins with a face looks at once", () => {
  const r = runner(band(5));
  r.run("idle", false, 1000);
  assert.equal(r.run("scanning", true, 1000).looks, 1);
});

test("LEF8: a brief face lasts T.scanLook, then rests", () => {
  const r = runner(band(6));
  r.run("idle", false, 1000);
  r.run("scanning", true, 500);
  const rest = r.run("scanning", false, 20_000);
  const total = 500 + rest.scanMs;
  assert.ok(total >= Core.T.scanLook - 100 && total <= Core.T.scanLook + 100, `${total} ms`);
});

test("LEF8: a face that stays keeps the look up to T.faceLookMax", () => {
  const r = runner(band(7));
  r.run("idle", false, 1000);
  const { looks, scanMs } = r.run("scanning", true, Core.T.faceLookMax + 10_000);
  assert.equal(looks, 1);
  assert.ok(
    scanMs >= Core.T.faceLookMax - 100 && scanMs <= Core.T.faceLookMax + 100,
    `${scanMs} ms of scan look`,
  );
});

test("LEF8: a short gap between two scans with a face keeps one look", () => {
  const r = runner(band(8));
  r.run("idle", false, 1000);
  // The gap falls after T.scanLook, so only the face keeps the look alive across it.
  const parts = [
    r.run("scanning", true, Core.T.scanLook + 500),
    r.run("scanning", false, Core.T.faceGap - 500),
    r.run("scanning", true, 3000),
  ];
  const looks = parts.reduce((n, p) => n + p.looks, 0);
  const scanMs = parts.reduce((n, p) => n + p.scanMs, 0);
  assert.equal(looks, 1);
  assert.equal(scanMs, Core.T.scanLook + 500 + Core.T.faceGap - 500 + 3000, "one unbroken look");
});

test("LEF8: a look that ended is not revived by a face within T.faceLookMax", () => {
  const r = runner(band(11));
  r.run("idle", false, 1000);
  r.run("scanning", true, 500);
  r.run("scanning", false, Core.T.scanLook + 1000);
  // Back inside T.faceLookMax of the first look but inside its cooldown: no look.
  const { looks, scanMs } = r.run("scanning", true, 2000);
  assert.equal(looks, 0);
  assert.equal(scanMs, 0);
});

test("LEF8: the #850 cooldown still caps faces that come and go", () => {
  const r = runner(band(9));
  r.run("idle", false, 1000);
  let looks = 0;
  for (let k = 0; k < 100; k += 1) {
    looks += r.run("scanning", true, 1000).looks;
    looks += r.run("scanning", false, 5000).looks;
  }
  // 600 s of a face every 6 s: the cooldown doubles from 12 s up to 5 minutes.
  assert.ok(looks >= 2 && looks <= 9, `${looks} looks in 10 minutes`);
});

test("LEF8: a face outside scanning starts nothing", () => {
  const r = runner(band(10));
  r.run("idle", true, 30_000);
  const { looks } = r.run("not_recognized", true, 3000);
  assert.equal(looks, 0);
});

// ----------------------------------------------------------------------------------------------
// LEF9: the giant
// ----------------------------------------------------------------------------------------------

function live() {
  const w = makeGiantWorld();
  grun(w, 400);
  assert.equal(enterLive(w).phase, "live");
  return w;
}

test("LEF9: a scan without a face does not shrink the giant", () => {
  const w = live();
  w.feed = feed("scanning", { face: false });
  gstep(w, w.t + 33);
  grun(w, w.t + 2000);
  assert.equal(Core.inspectGiant(w.stage).phase, "live");
  assert.notEqual(Core.inspect(w.band).mood, "scan");
});

test("LEF9: a face that starts a look shrinks the giant", () => {
  const w = live();
  w.feed = feed("scanning", { face: false });
  gstep(w, w.t + 33);
  grun(w, w.t + 1000);
  assert.equal(Core.inspectGiant(w.stage).phase, "live");
  w.feed = feed("scanning", { face: true });
  gstep(w, w.t + 33);
  assert.equal(Core.inspectGiant(w.stage).phase, "out");
});

// ----------------------------------------------------------------------------------------------
// LEF9: the QML wiring
// ----------------------------------------------------------------------------------------------

test("LEF9: the feed parses the face key and the eyes pass it on", () => {
  const feedQml = readFileSync(join(MODULE, "LockEyesFeed.qml"), "utf8");
  assert.match(feedQml, /property var face: null/);
  assert.match(feedQml, /Core\.parseFeedFace\(/);
  assert.match(feedQml, /root\.face = null/);
  const eyesQml = readFileSync(join(MODULE, "LockEyesEyes.qml"), "utf8");
  assert.match(eyesQml, /face: f\.face/);
  assert.match(eyesQml, /root\.feed\.face/);
});
