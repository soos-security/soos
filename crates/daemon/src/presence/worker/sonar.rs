//! The experimental sonar of the absence watch (GitHub #819 PR 3, ADR 2026-12-19 "Experimental
//! Ultrasonic Sonar Presence Sensing", amendment "PR 3").
//!
//! Glue between the pure [`SonarScheduler`] of `soos-presence-core` and the [`SonarBoard`] the
//! dispatcher fills: on a due tick of the absence watch it answers whether the camera must
//! sample; after a camera sample it folds that sample in. It only ever removes a camera sample
//! from a tick; it produces no watch sample, takes no lock decision and is never consulted by
//! the scan path of locked sessions. Clock: `CLOCK_BOOTTIME`, so suspended time counts; a clock
//! failure means the camera samples.

use tracing::debug;

use crate::error::DaemonError;
use crate::sonar_report::SonarBoard;
use soos_presence_core::absence_lock::WatchSample;
use soos_presence_core::sonar::{CameraPlan, CameraReason, SonarScheduler};

/// The scheduler of the followed period and the shared board.
#[derive(Debug)]
pub(super) struct SonarLink {
    scheduler: SonarScheduler,
    board: SonarBoard,
    /// Last reason logged, to log on change only.
    last_reason: Option<CameraReason>,
}

impl SonarLink {
    pub(super) fn new(scheduler: SonarScheduler, board: SonarBoard) -> Self {
        Self {
            scheduler,
            board,
            last_reason: None,
        }
    }

    /// A new or forgotten period: the camera must match the owner again before it may stay off.
    pub(super) fn reset(&mut self) {
        self.scheduler.reset();
    }

    /// Whether the camera samples on this due tick for the owner `uid`.
    pub(super) fn camera_needed(
        &mut self,
        boot_clock: fn() -> Result<u64, DaemonError>,
        uid: u32,
    ) -> bool {
        let Ok(now_ns) = boot_clock() else {
            return true;
        };
        match self.scheduler.plan(now_ns, self.board.latest(uid)) {
            CameraPlan::StayOff => {
                self.last_reason = None;
                false
            }
            CameraPlan::Sample(reason) => {
                if self.last_reason != Some(reason) {
                    debug!(
                        uid,
                        reason = reason.as_str(),
                        "Absence lock: the camera samples (sonar)"
                    );
                    self.last_reason = Some(reason);
                }
                true
            }
        }
    }

    /// Folds in the camera sample just taken; a clock failure clears the confirmation.
    pub(super) fn record_camera(
        &mut self,
        boot_clock: fn() -> Result<u64, DaemonError>,
        sample: WatchSample,
    ) {
        match boot_clock() {
            Ok(now_ns) => self.scheduler.record_camera(now_ns, sample),
            Err(_) => self.scheduler.reset(),
        }
    }
}
