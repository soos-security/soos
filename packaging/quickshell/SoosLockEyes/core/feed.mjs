// Parser of one `soos-lockstatus --watch --remote-view --alarm --eyes` line (spec sections 3.5,
// 4.1, 4.2). Fail-off: a line over MAX_FEED_LINE UTF-8 bytes, invalid JSON, a missing key, a
// wrong type or an `eyes` value outside {0, 124, 160, 200} gives `eyes: 0`; an unknown state is
// idle. The result has exactly four typed fields.

import { DENSITIES, FEED_STATES, MAX_FEED_LINE } from "./constants.mjs";

function off() {
  return { state: "idle", remoteView: false, alarm: false, eyes: 0 };
}

/// UTF-8 length of a string, counted by hand (no TextEncoder in QV4); stops past `limit`.
function utf8Length(text, limit) {
  let bytes = 0;
  for (let i = 0; i < text.length && bytes <= limit; i++) {
    const c = text.charCodeAt(i);
    if (c < 0x80) bytes += 1;
    else if (c < 0x800) bytes += 2;
    else if (c >= 0xd800 && c <= 0xdfff) bytes += 2; // half of a 4-byte pair
    else bytes += 3;
  }
  return bytes;
}

function own(obj, key) {
  return Object.prototype.hasOwnProperty.call(obj, key);
}

/// The feed state of a value: one of the four states, else idle.
export function feedState(value) {
  return typeof value === "string" && FEED_STATES.indexOf(value) >= 0 ? value : "idle";
}

/// Whether `value` is an accepted `eyes` value (0 or a density).
export function validEyes(value) {
  return value === 0 || (typeof value === "number" && DENSITIES.indexOf(value) >= 0);
}

/// Whether `text` is a valid feed line (whatever its `eyes` value): the feed resets its
/// restart back-off on any valid line.
export function validFeedLine(text) {
  return parseChecked(text) !== null;
}

export function parseFeedLine(text) {
  const parsed = parseChecked(text);
  return parsed === null ? off() : parsed;
}

/// The face-in-view bit of a valid line (GitHub #840): true or false when the line carries a
/// boolean `face` key, else null (no signal: an older soos-lockstatus or soos-daemon, a wrong
/// type or an invalid line). Kept apart from parseFeedLine, whose result stays four fields.
export function parseFeedFace(text) {
  if (parseChecked(text) === null) return null;
  let v;
  try {
    v = JSON.parse(text);
  } catch (e) {
    return null;
  }
  if (!own(v, "face") || typeof v.face !== "boolean") return null;
  return v.face;
}

/// The four typed fields of a valid line, else null.
function parseChecked(text) {
  if (typeof text !== "string") return null;
  if (utf8Length(text, MAX_FEED_LINE) > MAX_FEED_LINE) return null;
  let v;
  try {
    v = JSON.parse(text);
  } catch (e) {
    return null;
  }
  if (v === null || typeof v !== "object" || Array.isArray(v)) return null;
  for (const key of ["state", "available", "sequence", "remote_view", "alarm", "eyes"]) {
    if (!own(v, key)) return null;
  }
  if (typeof v.state !== "string") return null;
  if (typeof v.available !== "boolean") return null;
  if (typeof v.sequence !== "number" || !Number.isInteger(v.sequence) || v.sequence < 0) return null;
  if (typeof v.remote_view !== "boolean" || typeof v.alarm !== "boolean") return null;
  if (!validEyes(v.eyes)) return null;
  return { state: feedState(v.state), remoteView: v.remote_view, alarm: v.alarm, eyes: v.eyes };
}
