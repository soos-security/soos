//! The `presence_intent` configuration value (GitHub #680).

use crate::IntentGesture;

/// Value of the `presence_intent` key: `"none"` (default, presence unchanged),
/// `"double_blink"` or `"long_close"`. Any other value is refused (cf. #522 `[DRUN-05]`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PresenceIntent {
    /// No intent gesture: presence unlock is unchanged.
    #[default]
    None,
    /// Wait for a double blink.
    DoubleBlink,
    /// Wait for a long closure.
    LongClose,
}

/// A `presence_intent` value that is not one of the three accepted strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnknownPresenceIntent;

impl std::fmt::Display for UnknownPresenceIntent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("presence_intent must be \"none\", \"double_blink\" or \"long_close\"")
    }
}

impl std::error::Error for UnknownPresenceIntent {}

impl PresenceIntent {
    /// Parses the exact configuration string (case-sensitive, no surrounding spaces).
    ///
    /// # Errors
    /// [`UnknownPresenceIntent`] for any other value.
    pub fn parse(value: &str) -> Result<Self, UnknownPresenceIntent> {
        match value {
            "none" => Ok(Self::None),
            "double_blink" => Ok(Self::DoubleBlink),
            "long_close" => Ok(Self::LongClose),
            _ => Err(UnknownPresenceIntent),
        }
    }

    /// The configuration string of this value.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::DoubleBlink => "double_blink",
            Self::LongClose => "long_close",
        }
    }

    /// The gesture to wait for, or `None` when presence needs no gesture.
    #[must_use]
    pub fn gesture(self) -> Option<IntentGesture> {
        match self {
            Self::None => None,
            Self::DoubleBlink => Some(IntentGesture::DoubleBlink),
            Self::LongClose => Some(IntentGesture::LongClose),
        }
    }
}
