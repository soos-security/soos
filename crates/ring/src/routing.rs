//! Output selection (spec section 3.7). Red stub: always the default sink.

use crate::sink::{RingOutput, SinkInfo};

#[must_use]
pub fn choose_sink(default: &SinkInfo, _all: &[SinkInfo]) -> (SinkInfo, RingOutput) {
    (default.clone(), RingOutput::DefaultOutput)
}
