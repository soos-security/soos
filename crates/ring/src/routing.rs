//! Output selection (spec section 3.7): pure, no I/O, fail-safe toward the default sink.

use crate::sink::{RingOutput, SinkClass, SinkInfo};

/// Chooses the sink the ring plays on.
///
/// A default that is not positively external (internal card, virtual or unknown sink) is used as
/// is. A positively external default (Bluetooth, USB, HDMI, DisplayPort, IEC958) is replaced by
/// the internal analog sink only when exactly one exists; zero or several fall back to the
/// default. The default sink itself is never modified.
#[must_use]
pub fn choose_sink(default: &SinkInfo, all: &[SinkInfo]) -> (SinkInfo, RingOutput) {
    if default.class != SinkClass::External {
        return (default.clone(), RingOutput::DefaultOutput);
    }
    let mut internal = all.iter().filter(|s| s.class == SinkClass::InternalAnalog);
    match (internal.next(), internal.next()) {
        (Some(only), None) => (only.clone(), RingOutput::InternalSpeaker),
        _ => (default.clone(), RingOutput::DefaultOutput),
    }
}
