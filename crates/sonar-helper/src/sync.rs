//! Frame alignment of a ping run. Playback and capture are separate processes, so the delay
//! between a ping leaving and its direct path reaching the capture is unknown but constant while
//! both streams run on the same clock. The helper finds it once per run: it scans one ping
//! period of capture with the analyser of `soos-sonar` (strongest direct path in windows that
//! overlap by half a search range), then cuts every later period so that the direct path sits
//! [`DIRECT_LEAD_LAGS`] samples into the analysed frame. A later drift of less than the direct
//! search range is absorbed by the analyser; a larger one moves the direct level, the estimator
//! answers `Unknown(OutputChanged)` and the run is restarted and realigned.

use soos_sonar::{EchoAnalyzer, FrameFault, DIRECT_SEARCH_LAGS};

use crate::audio::Capture;
use crate::buffer::SampleBuf;
use crate::error::{HelperError, SyncError};

/// Where the direct path lands in an analysed frame, in samples from its start.
pub const DIRECT_LEAD_LAGS: usize = 128;
/// Step between two scanned windows (half the direct search range, so every position of the
/// period falls in the first half of some window).
pub const SCAN_STEP: usize = DIRECT_SEARCH_LAGS / 2;

/// Samples read to align a run: one period plus one frame.
#[must_use]
pub fn sync_len(period: usize, frame_len: usize) -> usize {
    period.saturating_add(frame_len)
}

/// Finds the offset, within one period, of the strongest direct path of `buf` (which holds
/// [`sync_len`] samples). Reads `buf` only.
///
/// # Errors
///
/// A [`SyncError`] when no window could be analysed (silence, clipping, non-finite samples).
pub fn find_direct_offset(
    analyzer: &EchoAnalyzer,
    buf: &[f32],
    period: usize,
) -> Result<usize, SyncError> {
    let frame_len = analyzer.frame_len();
    if period == 0 || frame_len == 0 || buf.len() < sync_len(period, frame_len) {
        return Err(SyncError::BadFrame);
    }
    let mut best: Option<(f32, usize)> = None;
    let mut fault: Option<FrameFault> = None;
    let mut start = 0_usize;
    while start < period {
        let Some(window) = buf.get(start..start.saturating_add(frame_len)) else {
            break;
        };
        match analyzer.analyze(window) {
            Ok(profile) => {
                let magnitude = profile.direct_magnitude();
                let position = start.saturating_add(profile.direct_lag());
                if best.is_none_or(|(m, _)| magnitude > m) {
                    best = Some((magnitude, position));
                }
            }
            Err(FrameFault::Clipped) => return Err(SyncError::Clipped),
            Err(other) => fault = Some(other),
        }
        start = start.saturating_add(SCAN_STEP);
    }
    match (best, fault) {
        (Some((_, position)), _) => position.checked_rem(period).ok_or(SyncError::BadFrame),
        (None, Some(FrameFault::Silent)) => Err(SyncError::MicrophoneSilent),
        (None, _) => Err(SyncError::BadFrame),
    }
}

/// Cuts aligned frames out of a running ping capture.
#[derive(Debug)]
pub struct FrameCutter {
    period: SampleBuf,
    frame_len: usize,
    skip: usize,
}

impl FrameCutter {
    /// Reads [`sync_len`] samples from `capture`, finds the direct path and prepares the cut.
    /// The sync buffer is wiped before returning.
    ///
    /// # Errors
    ///
    /// The capture's [`crate::error::AudioError`] or a [`SyncError`].
    pub fn align(
        capture: &mut dyn Capture,
        analyzer: &EchoAnalyzer,
        period: usize,
    ) -> Result<Self, HelperError> {
        let frame_len = analyzer.frame_len();
        if frame_len > period {
            return Err(HelperError::Sync(SyncError::BadFrame));
        }
        let consumed = sync_len(period, frame_len);
        let mut sync = SampleBuf::new(consumed)?;
        capture.read(sync.as_mut_slice())?;
        let offset = find_direct_offset(analyzer, sync.as_slice(), period);
        sync.wipe();
        let offset = offset?;
        // Frame start within a period, so that the direct path is DIRECT_LEAD_LAGS in.
        let bad = HelperError::Sync(SyncError::BadFrame);
        let lead = DIRECT_LEAD_LAGS.checked_rem(period).ok_or(bad)?;
        let start = offset
            .saturating_add(period)
            .saturating_sub(lead)
            .checked_rem(period)
            .ok_or(bad)?;
        // First frame start at or after what the sync consumed.
        let rem = consumed.checked_rem(period).ok_or(bad)?;
        let skip = if start >= rem {
            start.saturating_sub(rem)
        } else {
            start.saturating_add(period).saturating_sub(rem)
        };
        Ok(Self {
            period: SampleBuf::new(period)?,
            frame_len,
            skip,
        })
    }

    /// Reads the next period and returns its aligned frame (the first `frame_len` samples). The
    /// previous period is wiped first.
    ///
    /// # Errors
    ///
    /// The capture's [`crate::error::AudioError`].
    pub fn next_frame(&mut self, capture: &mut dyn Capture) -> Result<&[f32], HelperError> {
        self.period.wipe();
        if self.skip > 0 {
            let skip = self.skip;
            self.skip = 0;
            let mut discard = SampleBuf::new(skip)?;
            capture.read(discard.as_mut_slice())?;
        }
        capture.read(self.period.as_mut_slice())?;
        self.period
            .as_slice()
            .get(..self.frame_len)
            .ok_or(HelperError::Sync(SyncError::BadFrame))
    }

    /// Wipes the last period.
    pub fn wipe(&mut self) {
        self.period.wipe();
    }

    /// Samples one frame costs the run (one period).
    #[must_use]
    pub fn period_len(&self) -> usize {
        self.period.len()
    }
}
