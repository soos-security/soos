// The eyes simulation and dot classification. TDD red stubs.

import { CLASS } from "./constants.mjs";

export function createEyes(opts) { void opts; return {}; }
export function stepEyes(sim, input, nowMs, dt) { void sim; void input; void nowMs; void dt; }
export function eyeShapes(sim, nowMs) { void sim; void nowMs; return []; }
export function classifyDot(x, y, eyes) { void x; void y; void eyes; return CLASS.OFF; }
