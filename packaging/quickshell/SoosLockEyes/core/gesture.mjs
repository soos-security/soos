// Pointer-event queue and gesture state machine of the lock-screen mascot (GitHub #840, spec
// AI/architect_spec_lock_eyes_mascot.md sections 3.3 and 3.3a, plan-evaluator finding N4).
//
// The QML appends {type, x, y, t} events (t = Date.now() at arrival, read in QML) to a bounded,
// ordered queue; consecutive moves coalesce, so only press, release and cancel ask for an
// immediate step. The stage consumes the whole queue in arrival order in one step. Every
// gesture is decided here, on release (no click handler in the QML): a tap on the notch is one
// poke in its release step, a tap on the walker pokes it, a drag holds it, a release throws it
// or flies it home, a cancel drops what is pending. PR C: a press on the notch dragged down
// past PULL_TAP_PX pulls it like a blind (release: giant mode past 35 % of the screen or on a
// flick, else it springs back); on the live giant wall a tap sends a ripple (two quick taps
// shrink it) and a drag up pushes it back; a key during a pull refuses its release.

import { HOLD_TAP_MS, POINTER_QUEUE_CAP, PULL_TAP_PX } from "./constants.mjs";

const TYPES = ["press", "move", "release", "cancel"];
// At most this many events of one step are consumed (the queue holds 32; tests may hand more).
const MAX_EVENTS_PER_STEP = 64;

export function createPointerQueue() {
  return { events: [], dropped: 0 };
}

function validEvent(ev) {
  return (
    ev !== null &&
    typeof ev === "object" &&
    TYPES.indexOf(ev.type) >= 0 &&
    typeof ev.x === "number" &&
    Number.isFinite(ev.x) &&
    typeof ev.y === "number" &&
    Number.isFinite(ev.y)
  );
}

function countDropped(queue, n) {
  const d = typeof queue.dropped === "number" && Number.isFinite(queue.dropped) ? queue.dropped : 0;
  queue.dropped = Math.min(Number.MAX_SAFE_INTEGER, d + n);
}

/// Drops one move or one complete press-release pair (oldest first); a lone press or release
/// is never dropped. Returns false when nothing could be dropped.
function dropOne(queue) {
  const ev = queue.events;
  for (let i = 0; i < ev.length; i++) {
    // bound: the queue holds at most POINTER_QUEUE_CAP + 1 events
    if (ev[i].type === "move") {
      ev.splice(i, 1);
      countDropped(queue, 1);
      return true;
    }
  }
  for (let i = 0; i + 1 < ev.length; i++) {
    // bound: as above
    if (ev[i].type === "press" && ev[i + 1].type === "release") {
      ev.splice(i, 2);
      countDropped(queue, 2);
      return true;
    }
  }
  for (let i = 0; i < ev.length; i++) {
    // bound: as above
    if (ev[i].type === "cancel") {
      ev.splice(i, 1);
      countDropped(queue, 1);
      return true;
    }
  }
  return false;
}

/// Appends `ev` to `queue`. Returns true when the QML must step at once (press, release,
/// cancel), never for a move: a move replaces a move that is last in the queue. Overflow drops
/// the oldest move first, then the oldest complete press-release pair; invalid events are
/// refused.
export function pushPointerEvent(queue, ev) {
  if (queue === null || typeof queue !== "object" || !Array.isArray(queue.events)) return false;
  if (!validEvent(ev)) return false;
  const item = { type: ev.type, x: ev.x, y: ev.y, t: ev.t };
  const events = queue.events;
  const last = events.length > 0 ? events[events.length - 1] : null;
  if (item.type === "move" && last !== null && last.type === "move") {
    events[events.length - 1] = item;
    return false;
  }
  events.push(item);
  for (let k = 0; k < 4 && events.length > POINTER_QUEUE_CAP; k++) {
    // bound: one push adds one event; 4 attempts
    if (!dropOne(queue)) break;
  }
  if (events.length > POINTER_QUEUE_CAP) {
    // Only presses or only releases left (a broken stream): keep the newest ones.
    countDropped(queue, events.length - POINTER_QUEUE_CAP);
    events.splice(0, events.length - POINTER_QUEUE_CAP);
  }
  return item.type !== "move";
}

/// The queued events in arrival order; the queue is emptied.
export function takePointerEvents(queue) {
  if (queue === null || typeof queue !== "object" || !Array.isArray(queue.events)) return [];
  const out = queue.events;
  queue.events = [];
  return out;
}

// ---------------------------------------------------------------------------------------------
// Gesture state machine.
// ---------------------------------------------------------------------------------------------

export function createGestures() {
  return { active: null, prevRaw: null, clock: 0 };
}

/// The event clock (ms): only deltas between the events' own times count. A non-finite `t`
/// becomes previous + 1 ms; every delta is clamped to [1, 1000] ms, so a non-increasing `t`
/// also lands 1 ms after the previous event (and becomes the new reference).
function eventTime(g, t) {
  const ok = typeof t === "number" && Number.isFinite(t);
  if (g.prevRaw === null) {
    g.prevRaw = ok ? t : 0;
    return g.clock;
  }
  const raw = ok ? t : g.prevRaw + 1;
  g.clock += Math.min(1000, Math.max(1, raw - g.prevRaw));
  g.prevRaw = raw;
  return g.clock;
}

/// Ends the active gesture as a cancel: a pending tap is dropped, a held walker falls with zero
/// velocity.
export function cancelGesture(g, api) {
  const a = g.active;
  g.active = null;
  if (a !== null && a.kind === "walker") api.drop();
  if (a !== null && (a.kind === "pull" || a.kind === "push") && typeof api.pullCancel === "function") api.pullCancel();
}

/// Consumes `events` in arrival order. `api` gives the hit tests and the walker actions:
/// notchHit(x, y), walkerHit(x, y), grab(x, y, t), drag(x, y, t), release(x, y, t, tap),
/// drop(). Returns the number of taps on the notch completed in this step (the band's pokes).
export function consumeEvents(g, events, api) {
  let pokes = 0;
  if (!Array.isArray(events)) return 0;
  const n = Math.min(events.length, MAX_EVENTS_PER_STEP);
  for (let i = 0; i < n; i++) {
    // bound: MAX_EVENTS_PER_STEP
    const ev = events[i];
    if (!validEvent(ev)) continue;
    const t = eventTime(g, ev.t);
    const a = g.active;
    if (ev.type === "press") {
      if (a !== null) cancelGesture(g, api);
      if (api.notchHit(ev.x, ev.y)) g.active = { kind: "notch", x0: ev.x, y0: ev.y, t0: t, travel: 0 };
      else if (typeof api.wallHit === "function" && api.wallHit(ev.x, ev.y)) g.active = { kind: "wall", x0: ev.x, y0: ev.y, t0: t, travel: 0 };
      else if (api.walkerHit(ev.x, ev.y) && api.grab(ev.x, ev.y, t)) g.active = { kind: "walker", x0: ev.x, y0: ev.y, t0: t, travel: 0 };
      continue;
    }
    if (a === null) continue;
    a.travel = Math.max(a.travel, Math.hypot(ev.x - a.x0, ev.y - a.y0));
    if (ev.type === "move") {
      if (a.kind === "walker") api.drag(ev.x, ev.y, t);
      else if (a.kind === "notch" && ev.y - a.y0 > PULL_TAP_PX && typeof api.pullStart === "function" && api.pullStart(a.y0, a.t0, 1)) {
        a.kind = "pull";
        api.pullMove(ev.y, t);
      } else if (a.kind === "wall" && a.y0 - ev.y > PULL_TAP_PX && api.pullStart(a.y0, a.t0, -1)) {
        a.kind = "push";
        api.pullMove(ev.y, t);
      } else if (a.kind === "pull" || a.kind === "push") api.pullMove(ev.y, t);
      continue;
    }
    g.active = null;
    if (ev.type === "cancel") {
      if (a.kind === "walker") api.drop();
      else if (a.kind === "pull" || a.kind === "push") api.pullCancel();
      continue;
    }
    // Release: the decision is taken here, never by a click handler (M9).
    if (a.kind === "notch") {
      if (a.travel <= PULL_TAP_PX) pokes++;
    } else if (a.kind === "pull" || a.kind === "push") {
      const r = api.pullRelease(ev.y, t);
      // The only call site of giant mode's entry (spec section 7.1, safeguard (e)).
      if (r.go && r.dir > 0) api.enterGiant(r.k);
    } else if (a.kind === "wall") {
      if (a.travel <= PULL_TAP_PX) api.wallTap(ev.x, ev.y, t);
    } else if (a.kind === "refused") {
      // A key, a wrong password or the unlock ended this gesture: its release does nothing.
    } else {
      api.release(ev.x, ev.y, t, t - a.t0 < HOLD_TAP_MS && a.travel <= PULL_TAP_PX);
    }
  }
  return pokes;
}
