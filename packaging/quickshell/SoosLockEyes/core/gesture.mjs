// Pointer-event queue and gesture state machine of the lock-screen mascot (GitHub #840, spec
// AI/architect_spec_lock_eyes_mascot.md sections 3.3 and 3.3a, plan-evaluator finding N4).
// Phase 2 stub (TDD red): unbounded, no coalescing, never asks for an immediate step.

export function createPointerQueue() {
  return { events: [], dropped: 0 };
}

export function pushPointerEvent(queue, ev) {
  queue.events.push(ev);
  return false;
}

export function takePointerEvents(queue) {
  const out = queue.events;
  queue.events = [];
  return out;
}
