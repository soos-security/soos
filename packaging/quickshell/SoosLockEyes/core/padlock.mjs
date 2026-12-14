// The "Classic" padlock form and its shackle springs (GitHub #840, spec
// AI/architect_spec_lock_eyes_mascot.md sections 4.1 and 4.2, owner rulings M2 and M3).
// Phase 2 stub (TDD red): wrong constants, no springs.

export const PAD = Object.freeze({});
export const PAD_W = 0;
export const COMPANION_SCALE = 0;

export function createShackle(opts) {
  void opts;
  return { lift: 0, rot: 0, liftMax: 0 };
}

export function stepShackle(sh, dt, open) {
  void sh;
  void dt;
  void open;
}
