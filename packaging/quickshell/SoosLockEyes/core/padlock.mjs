// The "Classic" padlock form and its shackle springs (GitHub #840, spec
// AI/architect_spec_lock_eyes_mascot.md sections 4.1 and 4.2, owner rulings M2 and M3; mockup
// v27 `PAD`, `PAD_W` and `drawBody`).

/// Body ratio, shackle outer width, tube thickness, straight leg length and corner radius, in
/// units of the body width.
export const PAD = Object.freeze({ ratio: 1.0, sw: 0.66, th: 0.13, leg: 0.22, rad: 0.12 });
/// Body width in units of U = 0.3 x bandW at companion scale.
export const PAD_W = 1.1;
/// The walker's scale against the band.
export const COMPANION_SCALE = 0.58;

// Springs of the unlock gesture (stiffness, damping).
const LIFT_K = 190;
const LIFT_C = 14;
const ROT_K = 55;
const ROT_C = 15;
const RATTLE_K = 520;
const RATTLE_C = 10;

/// A closed shackle for a body `bodyW` px wide: `lift` (px), `rot` (radians around the left
/// leg), `liftMax` = 0.45 x leg + 0.12 x body width.
export function createShackle(opts) {
  const o = opts !== null && typeof opts === "object" ? opts : {};
  const w = typeof o.bodyW === "number" && Number.isFinite(o.bodyW) && o.bodyW > 0 ? o.bodyW : 1;
  const leg = PAD.leg * w;
  return { lift: 0, rot: 0, liftMax: 0.45 * leg + 0.12 * w, vl: 0, vr: 0, rat: 0, vrat: 0, reduced: o.reduced === true };
}

/// Advances the three springs by `dt` seconds (clamped to [0, 0.05], exactly 4 sub-steps):
/// `open` springs the shackle up, then turns it a half turn once lift > 0.85 liftMax; closing
/// turns it back first and keeps it up while rot > 0.12. Reduced motion: a steady pose.
export function stepShackle(sh, dt, open) {
  if (sh === null || typeof sh !== "object") return;
  const up = open === true;
  if (sh.reduced === true) {
    sh.rot = up ? Math.PI : 0;
    sh.lift = up ? sh.liftMax : 0;
    sh.vl = 0;
    sh.vr = 0;
    return;
  }
  if (typeof dt !== "number" || !Number.isFinite(dt) || dt <= 0) return;
  const h = Math.min(dt, 0.05) / 4;
  for (let k = 0; k < 4; k++) {
    // bound: exactly 4 sub-steps
    const liftT = up || sh.rot > 0.12 ? sh.liftMax : 0;
    const rotT = up && sh.lift > sh.liftMax * 0.85 ? Math.PI : 0;
    sh.vl += ((liftT - sh.lift) * LIFT_K - sh.vl * LIFT_C) * h;
    sh.lift += sh.vl * h;
    sh.vr += ((rotT - sh.rot) * ROT_K - sh.vr * ROT_C) * h;
    sh.rot += sh.vr * h;
    sh.vrat += (-sh.rat * RATTLE_K - sh.vrat * RATTLE_C) * h;
    sh.rat += sh.vrat * h;
  }
  if (!Number.isFinite(sh.lift + sh.rot + sh.rat + sh.vl + sh.vr + sh.vrat)) {
    sh.lift = 0;
    sh.rot = 0;
    sh.rat = 0;
    sh.vl = 0;
    sh.vr = 0;
    sh.vrat = 0;
  }
}
