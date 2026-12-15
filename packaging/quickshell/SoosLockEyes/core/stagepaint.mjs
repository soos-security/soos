// Painter of the stage modes of the lock-screen mascot (GitHub #840, spec
// AI/architect_spec_lock_eyes_mascot.md sections 2.3 and 3.4). Phase 2 stub (TDD red): draws
// nothing.

export function paintStage(ctx, fr) {
  void ctx;
  void fr;
}

// Paint discipline of the stage (spec section 9.5, R1-R7, LEY58). Phase 2 stubs (TDD red):
// every plan is a full paint, the partial path draws nothing.

export function createStagePaintState() {
  return {};
}

export function planStage(stage, fr, nowMs, pixel) {
  void stage;
  void fr;
  void nowMs;
  void pixel;
  return { full: true };
}

export function paintStagePartial(ctx, fr, plan) {
  void ctx;
  void fr;
  void plan;
}

export function stageDone(stage, fr, nowMs) {
  void stage;
  void fr;
  void nowMs;
}

export function invalidateStagePaint(stage) {
  void stage;
}
