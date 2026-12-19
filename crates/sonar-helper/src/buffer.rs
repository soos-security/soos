//! Bounded audio buffers that wipe themselves (ADR 2026-12-19 "Experimental Ultrasonic Sonar
//! Presence Sensing", item (5)): captured samples live only here, are overwritten with zeros
//! after every frame and when the buffer is dropped, and are never written to disk or logged.

use zeroize::{Zeroize, Zeroizing};

use crate::error::AudioError;

/// Largest buffer the helper ever allocates for captured samples (the sync window: two
/// periods of the longest frame).
pub const MAX_BUFFER_SAMPLES: usize = 2 * soos_sonar::MAX_FRAME_SAMPLES;

/// A fixed-length sample buffer, wiped on [`SampleBuf::wipe`] and on drop. `Debug` shows the
/// length only.
pub struct SampleBuf {
    samples: Zeroizing<Vec<f32>>,
}

impl std::fmt::Debug for SampleBuf {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SampleBuf")
            .field("len", &self.samples.len())
            .finish()
    }
}

impl SampleBuf {
    /// A zeroed buffer of `len` samples.
    ///
    /// # Errors
    ///
    /// [`AudioError::BadEmission`] above [`MAX_BUFFER_SAMPLES`] or for zero.
    pub fn new(len: usize) -> Result<Self, AudioError> {
        if len == 0 || len > MAX_BUFFER_SAMPLES {
            return Err(AudioError::BadEmission);
        }
        Ok(Self {
            samples: Zeroizing::new(vec![0.0; len]),
        })
    }

    /// The samples.
    #[must_use]
    pub fn as_slice(&self) -> &[f32] {
        &self.samples
    }

    /// The samples, writable.
    pub fn as_mut_slice(&mut self) -> &mut [f32] {
        &mut self.samples
    }

    /// Number of samples.
    #[must_use]
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    /// Always false: a buffer has at least one sample.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// Overwrites every sample with zero, keeping the length.
    pub fn wipe(&mut self) {
        self.samples.iter_mut().for_each(Zeroize::zeroize);
    }
}
