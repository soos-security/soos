// LEY6 T-FEED (spec sections 3.5, 4.1, 4.2): one `soos-lockstatus --watch --remote-view
// --alarm --eyes` line is parsed fail-off: a line over 160 bytes, invalid JSON, a wrong type or
// an `eyes` value outside {0, 124, 160, 200} gives `eyes: 0`; an unknown state is idle.

import { test } from "node:test";
import assert from "node:assert/strict";
import { Core } from "./helpers.mjs";

const line = (fields) => JSON.stringify(fields);
const base = {
  state: "scanning",
  available: true,
  sequence: 7,
  remote_view: true,
  alarm: false,
  eyes: 160,
};

test("LEY6 T-FEED: valid lines", () => {
  assert.deepEqual(Core.parseFeedLine(line(base)), {
    state: "scanning",
    remoteView: true,
    alarm: false,
    eyes: 160,
  });
  for (const state of ["idle", "scanning", "not_recognized", "awaiting_intent"]) {
    for (const eyes of [0, 124, 160, 200]) {
      for (const alarm of [false, true]) {
        const parsed = Core.parseFeedLine(line({ ...base, state, eyes, alarm, remote_view: false }));
        assert.deepEqual(parsed, { state, remoteView: false, alarm, eyes }, `${state} ${eyes} ${alarm}`);
      }
    }
  }
  // The exact bytes soos-lockstatus writes, worst case (122 bytes without the newline).
  const worst =
    '{"state":"awaiting_intent","available":false,"sequence":18446744073709551615,"remote_view":false,"alarm":false,"eyes":200}';
  assert.equal(worst.length, 122);
  assert.deepEqual(Core.parseFeedLine(worst), {
    state: "awaiting_intent",
    remoteView: false,
    alarm: false,
    eyes: 200,
  });
  assert.deepEqual(
    Core.parseFeedLine('{"state":"idle","available":false,"sequence":0,"remote_view":false,"alarm":true,"eyes":0}'),
    { state: "idle", remoteView: false, alarm: true, eyes: 0 },
  );
});

test("LEY6 T-FEED: an unknown state is idle", () => {
  for (const state of ["recognized", "unlocked", "", "SCANNING", "scanning "]) {
    const parsed = Core.parseFeedLine(line({ ...base, state }));
    assert.equal(parsed.state, "idle", JSON.stringify(state));
    assert.equal(parsed.eyes, 160, "the rest of the line is kept");
  }
});

test("LEY6 T-FEED: over 160 bytes is off", () => {
  const padded = (n) => {
    const s = line({ ...base, state: "idle" });
    const pad = " ".repeat(n - s.length);
    return s.slice(0, -1) + pad + "}";
  };
  assert.equal(padded(161).length, 161);
  assert.equal(Core.parseFeedLine(padded(161)).eyes, 0);
  assert.equal(Core.parseFeedLine(padded(4096)).eyes, 0);
  assert.equal(Core.parseFeedLine(padded(150)).eyes, 160, "a padded short line is valid");
  // The bound counts UTF-8 bytes, not UTF-16 units.
  const multi = line({ ...base, state: "é".repeat(60) });
  assert.ok(multi.length <= 160 && Buffer.byteLength(multi) > 160);
  assert.equal(Core.parseFeedLine(multi).eyes, 0);
});

test("LEY6 T-FEED: invalid JSON, wrong types and bad eyes values are off", () => {
  const off = [
    "",
    "{",
    "not json",
    "null",
    "[]",
    "124",
    '"eyes"',
    "{}",
    line({ ...base, eyes: undefined }),
    line({ ...base, eyes: "124" }),
    line({ ...base, eyes: 124.5 }),
    line({ ...base, eyes: 123 }),
    line({ ...base, eyes: -124 }),
    line({ ...base, eyes: 1e3 }),
    line({ ...base, eyes: true }),
    line({ ...base, eyes: null }),
    line({ ...base, alarm: "true" }),
    line({ ...base, alarm: 1 }),
    line({ ...base, remote_view: "yes" }),
    line({ ...base, state: 5 }),
    line({ ...base, state: null }),
    line({ ...base, available: "true" }),
    line({ ...base, sequence: "7" }),
  ];
  for (const text of off) {
    assert.equal(Core.parseFeedLine(text).eyes, 0, JSON.stringify(text));
  }
  for (const value of [undefined, null, 42, {}, ["x"]]) {
    assert.equal(Core.parseFeedLine(value).eyes, 0, String(value));
  }
  // Prototype keys never leak through.
  assert.equal(Core.parseFeedLine('{"__proto__":{"eyes":124},"state":"idle"}').eyes, 0);
});

test("LEY6 T-FEED: every result has exactly the four typed fields", () => {
  for (const text of [line(base), "garbage", line({ ...base, state: "x" })]) {
    const r = Core.parseFeedLine(text);
    assert.deepEqual(Object.keys(r).sort(), ["alarm", "eyes", "remoteView", "state"]);
    assert.equal(typeof r.state, "string");
    assert.equal(typeof r.remoteView, "boolean");
    assert.equal(typeof r.alarm, "boolean");
    assert.ok([0, 124, 160, 200].includes(r.eyes));
    assert.ok(["idle", "scanning", "not_recognized", "awaiting_intent"].includes(r.state));
  }
  // An off line is the idle, quiet result.
  assert.deepEqual(Core.parseFeedLine("garbage"), {
    state: "idle",
    remoteView: false,
    alarm: false,
    eyes: 0,
  });
});
