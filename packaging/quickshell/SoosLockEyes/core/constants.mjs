// Constants of the lock-screen eyes core (GitHub #840, spec AI/architect_spec_lock_eyes.md
// sections 4.3, 5.1 and 5.10). TDD red phase: placeholder values; the developer sets the
// spec values. DENSITIES and MAX_FEED_LINE are pinned to soos-lock-eyes and soos-lockstatus.

export const DENSITIES = Object.freeze([]);
export const DEFAULT_DENSITY = 0;
export const MAX_FEED_LINE = 0;

// Dot classes of the rasteriser (names fixed by the spec; values are internal).
export const CLASS = Object.freeze({ OFF: 0, ON: 1, HEART: 2, EYE_DARK: 3, HALO_DIM: 4 });
