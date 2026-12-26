//! Infrared lamp driven while the camera streams (GitHub #1002).
//!
//! [`light`] writes the configured control ([`crate::ir_emitter`]) just before a stream and its
//! guard writes the original value back after it. Windows Hello modules light one frame in two,
//! and an unlit frame that still shows a face fails the infrared gate and vetoes the whole
//! request, so [`UnlitFilter`] tells the capture loop which frames not to publish. A frame that is
//! not published cannot veto a request either; every check of `soos-vision` and `soos-daemon` on
//! the published frames is unchanged.

use crate::ir_emitter::{EmitterState, IrEmitter as _, IrEmitterError, UvcXuEmitter};
use crate::ir_emitter_config::{IrEmitterConfigError, UsbDeviceId, XuEmitterDescriptor};
use crate::uvc_xu::XuControl;

/// Levels of mean luma below a recent frame from which a frame is unlit. Provisional: the first
/// real module measured alternates 0 and 47 in the dark (GitHub #1002).
pub const UNLIT_LUMA_GAP: u8 = 3;
/// Earlier frames compared with the current one (up to two frames lost by the driver), and most
/// frames withheld in a row.
const RECENT_FRAMES: usize = 3;
/// One byte in this many is read. Coprime with the usual widths, so every column is visited.
const LUMA_STEP: usize = 61;

/// Why the lamp was not lit. Carries no control value.
#[derive(Debug, thiserror::Error)]
pub enum LampError {
    /// This is not the configured camera; nothing was sent to it.
    #[error(transparent)]
    Device(#[from] IrEmitterConfigError),
    /// The control failed.
    #[error(transparent)]
    Control(#[from] IrEmitterError),
    /// The control did not read back as lit.
    #[error("the control did not read back as lit")]
    NotApplied,
}

/// Lights the lamp of the camera `observed`. Dropping the returned guard, or any error after
/// the write, puts the original value back.
///
/// # Errors
///
/// [`LampError`]; no request is sent when `observed` is not the configured camera.
pub fn light<C: XuControl>(
    control: C,
    observed: Option<UsbDeviceId>,
    descriptor: &XuEmitterDescriptor,
) -> Result<UvcXuEmitter<C>, LampError> {
    descriptor.check_device(observed)?;
    let mut lamp = UvcXuEmitter::open(control, descriptor.clone())?;
    lamp.set(EmitterState::On)?;
    if lamp.get()? == Some(EmitterState::On) {
        Ok(lamp)
    } else {
        Err(LampError::NotApplied)
    }
}

/// Mean of an 8-bit greyscale buffer, read sparsely; 0 for an empty one.
#[must_use]
pub fn mean_luma(buf: &[u8]) -> u8 {
    let sampled = || buf.iter().step_by(LUMA_STEP);
    let sum: usize = sampled().copied().map(usize::from).sum();
    sum.checked_div(sampled().count())
        .and_then(|mean| u8::try_from(mean).ok())
        .unwrap_or(0)
}

/// Tells the unlit frames of a stream apart by comparing each frame with the ones before it.
#[derive(Debug, Default)]
pub struct UnlitFilter {
    recent: [Option<u8>; RECENT_FRAMES],
    withheld: usize,
}

impl UnlitFilter {
    /// Records the mean luma of the next frame of the stream, published or not. `true` when it is
    /// clearly darker than a recent one, and for the first frame, whose state is unknown.
    ///
    /// A frame clearly brighter than the one just before it is lit even while the scene darkens,
    /// and at most [`RECENT_FRAMES`] frames are withheld in a row, so a slow fade never starves
    /// the stream.
    pub fn is_unlit(&mut self, mean: u8) -> bool {
        let gap = |brighter: u8, darker: u8| brighter.saturating_sub(darker) >= UNLIT_LUMA_GAP;
        let previous = self.recent.last().copied().flatten();
        let brightest = self.recent.iter().flatten().max();
        let unlit = brightest.is_none_or(|max| gap(*max, mean))
            && !previous.is_some_and(|previous| gap(mean, previous))
            && self.withheld < RECENT_FRAMES;
        self.withheld = if unlit {
            self.withheld.saturating_add(1)
        } else {
            0
        };
        self.recent.rotate_left(1);
        if let Some(last) = self.recent.last_mut() {
            *last = Some(mean);
        }
        unlit
    }
}
