//! Scene usability for the presence "absence seen" arm (security review 2026-11-10, DPRS-02 /
//! GitHub #516).
//!
//! A capture in which the detector found no face proves that nobody is in front of the camera
//! only when the sensor could have seen a face at all. A covered lens, dusk, a blown-out or
//! flat frame all produce "zero faces" too, and treating them as absence would let an attacker
//! arm the absence signal by covering the lens or by waiting for the room to go dark. This
//! module therefore classifies a frame as *usable* only when it is neither too dark, nor too
//! bright, nor structureless:
//!
//! - the mean BT.601 luma lies within `[MIN_SCENE_MEAN_LUMA, MAX_SCENE_MEAN_LUMA]`;
//! - the spread (90th minus 10th percentile) of the per-block mean luma over an 8 x 8 grid is
//!   at least `MIN_SCENE_BLOCK_SPREAD`. Averaging inside a block removes sensor noise, so the
//!   amplified noise of a covered lens at high gain does not look like scene structure.
//!
//! Pure and allocation-bounded (fixed 64-cell arrays); no pixel is logged or retained.

use soos_frame::Frame;

use crate::color::convert_to_rgb_cow;

/// Cells per side of the block grid.
pub const SCENE_GRID: usize = 8;
/// Lowest mean luma (0..=255) of a frame that can prove an empty scene.
pub const MIN_SCENE_MEAN_LUMA: f32 = 40.0;
/// Highest mean luma (0..=255) of a frame that can prove an empty scene.
pub const MAX_SCENE_MEAN_LUMA: f32 = 230.0;
/// Lowest spread (p90 - p10 of the block means, luma levels) of a frame with real structure.
pub const MIN_SCENE_BLOCK_SPREAD: f32 = 12.0;

const CELLS: usize = SCENE_GRID * SCENE_GRID;

/// Luma statistics of a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneStats {
    /// Mean luma over the whole frame (0..=255).
    pub mean_luma: f32,
    /// 90th minus 10th percentile of the block mean luma.
    pub block_spread: f32,
}

impl SceneStats {
    /// Whether the frame could have shown a face had one been present.
    #[must_use]
    pub fn is_usable(&self) -> bool {
        self.mean_luma >= MIN_SCENE_MEAN_LUMA
            && self.mean_luma <= MAX_SCENE_MEAN_LUMA
            && self.block_spread >= MIN_SCENE_BLOCK_SPREAD
    }
}

/// Luma statistics of an RGB24 image; `None` when the buffer does not match the dimensions or
/// the image is smaller than the grid.
#[must_use]
pub fn scene_stats(rgb: &[u8], width: u32, height: u32) -> Option<SceneStats> {
    let w = usize::try_from(width).ok()?;
    let h = usize::try_from(height).ok()?;
    if w < SCENE_GRID || h < SCENE_GRID || rgb.len() != w.checked_mul(h)?.checked_mul(3)? {
        return None;
    }
    let mut sums = [0u64; CELLS];
    let mut counts = [0u64; CELLS];
    for (y, row) in rgb.chunks_exact(w.checked_mul(3)?).enumerate() {
        let cell_y = y.saturating_mul(SCENE_GRID).checked_div(h)?;
        for (x, px) in row.as_chunks::<3>().0.iter().enumerate() {
            let cell = cell_y
                .saturating_mul(SCENE_GRID)
                .saturating_add(x.saturating_mul(SCENE_GRID).checked_div(w)?);
            let r = u64::from(*px.first()?);
            let g = u64::from(*px.get(1)?);
            let b = u64::from(*px.get(2)?);
            let luma = r
                .saturating_mul(299)
                .saturating_add(g.saturating_mul(587))
                .saturating_add(b.saturating_mul(114))
                / 1000;
            let sum = sums.get_mut(cell)?;
            *sum = sum.saturating_add(luma);
            let count = counts.get_mut(cell)?;
            *count = count.saturating_add(1);
        }
    }
    let mut means = [0f32; CELLS];
    let mut total = 0f32;
    for (index, mean) in means.iter_mut().enumerate() {
        let count = (*counts.get(index)?).max(1);
        let sum = *sums.get(index)?;
        // A cell mean is within 0..=255 and its operands are far below 2^24: the conversions
        // are exact enough for a threshold test.
        let cell_mean = f64_to_f32(u64_to_f64(sum) / u64_to_f64(count));
        total += cell_mean;
        *mean = cell_mean;
    }
    means.sort_by(f32::total_cmp);
    let low = *means.get(CELLS / 10)?;
    let high = *means.get(CELLS * 9 / 10)?;
    Some(SceneStats {
        mean_luma: total / f32::from(u8::try_from(CELLS).ok()?),
        block_spread: high - low,
    })
}

#[allow(
    clippy::cast_precision_loss,
    reason = "bounded luma sums are exact in f64"
)]
const fn u64_to_f64(value: u64) -> f64 {
    value as f64
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "a luma mean is within 0..=255"
)]
const fn f64_to_f32(value: f64) -> f32 {
    value as f32
}

/// Whether `frame` could have shown a face had one been present (fail safe: a frame that
/// cannot be converted or measured is *not* usable).
#[must_use]
pub fn frame_scene_usable(frame: &Frame) -> bool {
    let Ok(rgb) = convert_to_rgb_cow(&frame.data, frame.width, frame.height, frame.format) else {
        return false;
    };
    scene_stats(&rgb, frame.width, frame.height).is_some_and(|stats| stats.is_usable())
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    reason = "Unit tests build synthetic frames with direct arithmetic"
)]
mod tests {
    use super::*;

    const W: u32 = 64;
    const H: u32 = 48;

    fn image(f: impl Fn(u32, u32) -> u8) -> Vec<u8> {
        let mut out = Vec::new();
        for y in 0..H {
            for x in 0..W {
                let v = f(x, y);
                out.extend_from_slice(&[v, v, v]);
            }
        }
        out
    }

    fn usable(rgb: &[u8]) -> bool {
        scene_stats(rgb, W, H).unwrap().is_usable()
    }

    #[test]
    fn a_dark_frame_is_not_usable() {
        assert!(!usable(&image(|_, _| 8)));
    }

    #[test]
    fn a_dark_noisy_frame_is_not_usable() {
        // Amplified sensor noise of a covered lens: bright-looking pixels, dark on average.
        assert!(!usable(&image(|x, y| if (x + y) % 2 == 0 {
            70
        } else {
            0
        })));
    }

    #[test]
    fn a_blown_out_frame_is_not_usable() {
        assert!(!usable(&image(|_, _| 250)));
    }

    #[test]
    fn a_flat_mid_grey_frame_is_not_usable() {
        assert!(!usable(&image(|_, _| 128)));
    }

    #[test]
    fn a_lit_structured_frame_is_usable() {
        assert!(usable(&image(|x, _| (60 + x * 2) as u8)));
    }

    #[test]
    fn a_wrong_buffer_length_is_refused() {
        assert!(scene_stats(&[0u8; 10], W, H).is_none());
    }

    #[test]
    fn a_tiny_image_is_refused() {
        assert!(scene_stats(&[0u8; 12], 2, 2).is_none());
    }
}
