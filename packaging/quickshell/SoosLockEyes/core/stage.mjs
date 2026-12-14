// Stage controller of the lock-screen mascot (GitHub #840, spec
// AI/architect_spec_lock_eyes_mascot.md section 2.2): owns the mode (notch, companion, giant),
// the single Canvas geometry, the pointer gestures, the keep-out rectangles and the stage
// watchdog. Phase 2 stub (TDD red): signatures only, wrong values on purpose; the developer
// agent implements PR B1a.

export function createStage(opts) {
  void opts;
  return { mode: "notch" };
}

export function stageTick(stage, band, nowMs, input) {
  void stage;
  void band;
  void nowMs;
  return input !== null && typeof input === "object" ? input : {};
}

export function stageFrame(stage, nowMs) {
  void stage;
  void nowMs;
  return {};
}

export function stageMode(stage) {
  void stage;
  return "notch";
}

export function stageCanvasRect(stage) {
  void stage;
  return { x: 0, y: 0, w: 0, h: 0 };
}

export function stageHitRect(stage) {
  void stage;
  return { x: 0, y: 0, w: 0, h: 0 };
}

export function stageAccepts(stage, x, y) {
  void stage;
  void x;
  void y;
  return false;
}

export function stageInterval(stage, nowMs) {
  void stage;
  void nowMs;
  return 0;
}

export function reportStageCost(stage, costMs) {
  void stage;
  void costMs;
}

export function bandVisible(stage) {
  void stage;
  return true;
}

export function inspectStage(stage) {
  void stage;
  return {
    mode: "notch",
    bandVisible: true,
    walker: null,
    shape: null,
    shackle: null,
    brain: null,
    homeWeight: 0,
    floorMs: 0,
    keepOut: [],
    pitch: 0,
  };
}
