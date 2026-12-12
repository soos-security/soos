//! Moving median of RSSI samples over a bounded window. The buffer is a fixed array of
//! [`MAX_WINDOW`] entries: no allocation, no growth.

use std::fmt;

use crate::config::{ConfigError, MAX_WINDOW, RSSI_MAX_DBM, RSSI_MIN_DBM};

/// Ring buffer of the last `window` valid samples and their median. `Debug` shows no sample.
#[derive(Clone)]
pub struct RssiFilter {
    buf: [i16; MAX_WINDOW],
    window: usize,
    len: usize,
    next: usize,
}

impl RssiFilter {
    /// A filter over the last `window` samples, `1..=MAX_WINDOW`.
    pub fn new(window: usize) -> Result<Self, ConfigError> {
        if !(1..=MAX_WINDOW).contains(&window) {
            return Err(ConfigError::WindowOutOfRange);
        }
        Ok(Self {
            buf: [0; MAX_WINDOW],
            window,
            len: 0,
            next: 0,
        })
    }

    /// Adds a sample and returns the new median. A sample outside `RSSI_MIN_DBM..=RSSI_MAX_DBM`
    /// is refused (`None`) and changes nothing.
    pub fn push(&mut self, rssi_dbm: i16) -> Option<i16> {
        if !(RSSI_MIN_DBM..=RSSI_MAX_DBM).contains(&rssi_dbm) {
            return None;
        }
        let slot = self.buf.get_mut(self.next)?;
        *slot = rssi_dbm;
        self.next = self
            .next
            .saturating_add(1)
            .checked_rem(self.window)
            .unwrap_or(0);
        self.len = self.len.saturating_add(1).min(self.window);
        self.median()
    }

    /// Median of the buffered samples; with an even count, the lower middle (the weaker, more
    /// distant reading, the conservative side for `Near`). `None` when empty.
    #[must_use]
    pub fn median(&self) -> Option<i16> {
        let mut sorted = [0_i16; MAX_WINDOW];
        let samples = self.buf.get(..self.len)?;
        let dest = sorted.get_mut(..self.len)?;
        dest.copy_from_slice(samples);
        dest.sort_unstable();
        dest.get(self.len.checked_sub(1)? / 2).copied()
    }

    /// Number of buffered samples, at most [`Self::capacity`].
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// `true` when no sample is buffered.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Configured window.
    #[must_use]
    pub const fn capacity(&self) -> usize {
        self.window
    }

    /// Drops every sample.
    pub fn clear(&mut self) {
        self.buf = [0; MAX_WINDOW];
        self.len = 0;
        self.next = 0;
    }
}

impl fmt::Debug for RssiFilter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RssiFilter")
            .field("window", &self.window)
            .field("len", &self.len)
            .finish_non_exhaustive()
    }
}
