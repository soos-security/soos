//! Generated alarm tone (spec section 3.6). Red stub: silence.

pub const TONE_SAMPLE_RATE_HZ: u32 = 48_000;
pub const TONE_CHANNELS: u16 = 1;
pub const TONE_CHUNK_MS: u32 = 100;
pub const TONE_FADE_IN_MS: u32 = 1_000;
pub const TONE_PEAK: f32 = 0.89;

#[derive(Debug, Clone, Default)]
pub struct Tone {
    _private: (),
}

impl Tone {
    #[must_use]
    pub fn new() -> Self {
        Self { _private: () }
    }

    /// Fills `out` with the next samples (Red stub: silence).
    pub fn next_chunk(&mut self, out: &mut [i16]) {
        out.fill(0);
    }
}
