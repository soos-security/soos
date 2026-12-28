// Clicks on the bar (GitHub #1045): a press on the module outline that is released without
// moving more than TAP_PX is one poke. Nothing else of the pointer does anything: the bar cannot
// be dragged, pulled or knocked off. The QML hands over positions in bar coordinates.

import { TAP_PX } from "./constants.mjs";
import { insideModule, moduleShape } from "./geometry.mjs";

export function createTap() {
  return { down: false, x0: 0, y0: 0, travel: 0 };
}

/// Whether a press at (x, y) of a W x H bar is the bar's; every other press is the locker's.
export function tapAccepts(x, y, W, H) {
  if (!(W > 0) || !(H > 0)) return false;
  return insideModule(x, y, moduleShape(W, H));
}

export function tapPress(tap, x, y) {
  tap.down = Number.isFinite(x) && Number.isFinite(y);
  tap.x0 = x;
  tap.y0 = y;
  tap.travel = 0;
}

/// A position that is not finite ends the press without a poke.
export function tapMove(tap, x, y) {
  if (!tap.down) return;
  const d = Math.hypot(x - tap.x0, y - tap.y0);
  if (Number.isFinite(d)) tap.travel = Math.max(tap.travel, d);
  else tap.down = false;
}

/// The release at (x, y): true when it ends a click.
export function tapRelease(tap, x, y) {
  tapMove(tap, x, y);
  const poked = tap.down && tap.travel <= TAP_PX;
  tap.down = false;
  return poked;
}

export function tapCancel(tap) {
  tap.down = false;
}
