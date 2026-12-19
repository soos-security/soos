//! The verdict message of the helper (ADR 2026-12-19 "Experimental Ultrasonic Sonar Presence
//! Sensing", item (4)): the only thing that will cross to the daemon in PR 3. It carries the
//! verdict class and a sequence number, nothing else: no sample, level, score, device or time.
//! In PR 2 it is only printed; its fixed 8-byte encoding is what PR 3 sends over the daemon's
//! socket.

use soos_sonar::{hint_for, SonarHint, UnknownCause, Verdict};

/// Encoded length of a [`SonarReport`].
pub const REPORT_LEN: usize = 8;
/// First byte of an encoded report (`'S'`).
pub const REPORT_MAGIC: u8 = 0x53;
/// Encoding version.
pub const REPORT_VERSION: u8 = 1;

/// Why a report says `Unknown`: the causes of the DSP and those of the helper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportUnknown {
    /// Not enough consecutive frames yet.
    Settling,
    /// A frame had the wrong length.
    WrongLength,
    /// A frame had a non-finite sample.
    NonFinite,
    /// A frame clipped.
    Clipped,
    /// A frame was digital silence.
    Silent,
    /// The direct path moved: output muted, volume or device changed.
    OutputChanged,
    /// The default output or input is not the built-in speaker and microphone: nothing plays.
    RouteNotInternal,
    /// The audio tools or server failed.
    AudioUnavailable,
}

/// The verdict of a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportVerdict {
    /// Something holds still in front of the screen.
    Present,
    /// The room matches the empty-room baseline.
    Absent,
    /// A moving echo gets closer.
    Approaching,
    /// A moving echo gets further away.
    Leaving,
    /// No reliable answer: camera-only behaviour.
    Unknown(ReportUnknown),
}

impl From<Verdict> for ReportVerdict {
    fn from(verdict: Verdict) -> Self {
        match verdict {
            Verdict::Present => Self::Present,
            Verdict::Absent => Self::Absent,
            Verdict::Approaching => Self::Approaching,
            Verdict::Leaving => Self::Leaving,
            Verdict::Unknown(cause) => Self::Unknown(match cause {
                UnknownCause::Settling => ReportUnknown::Settling,
                UnknownCause::WrongLength => ReportUnknown::WrongLength,
                UnknownCause::NonFinite => ReportUnknown::NonFinite,
                UnknownCause::Clipped => ReportUnknown::Clipped,
                UnknownCause::Silent => ReportUnknown::Silent,
                UnknownCause::OutputChanged => ReportUnknown::OutputChanged,
            }),
        }
    }
}

impl ReportVerdict {
    /// The only action the verdict may ask for (`soos_sonar::hint_for`); every `Unknown`, the
    /// helper's included, is camera-only.
    #[must_use]
    pub const fn hint(self) -> SonarHint {
        match self {
            Self::Present => hint_for(Verdict::Present),
            Self::Absent => hint_for(Verdict::Absent),
            Self::Approaching => hint_for(Verdict::Approaching),
            Self::Leaving => hint_for(Verdict::Leaving),
            Self::Unknown(_) => SonarHint::CameraOnly,
        }
    }

    /// Stable text for the command line and the journal.
    #[must_use]
    pub const fn class(self) -> &'static str {
        match self {
            Self::Present => "present",
            Self::Absent => "absent",
            Self::Approaching => "approaching",
            Self::Leaving => "leaving",
            Self::Unknown(ReportUnknown::Settling) => "unknown settling",
            Self::Unknown(ReportUnknown::WrongLength) => "unknown wrong-length",
            Self::Unknown(ReportUnknown::NonFinite) => "unknown non-finite",
            Self::Unknown(ReportUnknown::Clipped) => "unknown clipped",
            Self::Unknown(ReportUnknown::Silent) => "unknown silent",
            Self::Unknown(ReportUnknown::OutputChanged) => "unknown output-changed",
            Self::Unknown(ReportUnknown::RouteNotInternal) => "unknown route-not-internal",
            Self::Unknown(ReportUnknown::AudioUnavailable) => "unknown audio-unavailable",
        }
    }

    const fn codes(self) -> (u8, u8) {
        match self {
            Self::Present => (1, 0),
            Self::Absent => (2, 0),
            Self::Approaching => (3, 0),
            Self::Leaving => (4, 0),
            Self::Unknown(cause) => (
                5,
                match cause {
                    ReportUnknown::Settling => 1,
                    ReportUnknown::WrongLength => 2,
                    ReportUnknown::NonFinite => 3,
                    ReportUnknown::Clipped => 4,
                    ReportUnknown::Silent => 5,
                    ReportUnknown::OutputChanged => 6,
                    ReportUnknown::RouteNotInternal => 7,
                    ReportUnknown::AudioUnavailable => 8,
                },
            ),
        }
    }

    const fn from_codes(verdict: u8, cause: u8) -> Option<Self> {
        match (verdict, cause) {
            (1, 0) => Some(Self::Present),
            (2, 0) => Some(Self::Absent),
            (3, 0) => Some(Self::Approaching),
            (4, 0) => Some(Self::Leaving),
            (5, 1) => Some(Self::Unknown(ReportUnknown::Settling)),
            (5, 2) => Some(Self::Unknown(ReportUnknown::WrongLength)),
            (5, 3) => Some(Self::Unknown(ReportUnknown::NonFinite)),
            (5, 4) => Some(Self::Unknown(ReportUnknown::Clipped)),
            (5, 5) => Some(Self::Unknown(ReportUnknown::Silent)),
            (5, 6) => Some(Self::Unknown(ReportUnknown::OutputChanged)),
            (5, 7) => Some(Self::Unknown(ReportUnknown::RouteNotInternal)),
            (5, 8) => Some(Self::Unknown(ReportUnknown::AudioUnavailable)),
            _ => None,
        }
    }
}

/// Why bytes are not a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportDecodeError {
    /// Not exactly [`REPORT_LEN`] bytes.
    Length,
    /// Wrong magic or version.
    Header,
    /// Unknown verdict or cause code, or a cause on a definite verdict.
    Verdict,
}

/// One verdict of the helper with its sequence number (wraps at `u32::MAX`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SonarReport {
    /// Increments with every report of one helper process.
    pub seq: u32,
    /// The verdict.
    pub verdict: ReportVerdict,
}

impl SonarReport {
    /// `[magic, version, verdict, cause, seq (u32 little endian)]`.
    #[must_use]
    pub fn encode(&self) -> [u8; REPORT_LEN] {
        let (verdict, cause) = self.verdict.codes();
        let seq = self.seq.to_le_bytes();
        [
            REPORT_MAGIC,
            REPORT_VERSION,
            verdict,
            cause,
            seq[0],
            seq[1],
            seq[2],
            seq[3],
        ]
    }

    /// Strict decoding: exact length, header and codes.
    ///
    /// # Errors
    ///
    /// A [`ReportDecodeError`].
    pub fn decode(bytes: &[u8]) -> Result<Self, ReportDecodeError> {
        let Ok(&[magic, version, verdict, cause, s0, s1, s2, s3]) =
            <&[u8; REPORT_LEN]>::try_from(bytes)
        else {
            return Err(ReportDecodeError::Length);
        };
        if magic != REPORT_MAGIC || version != REPORT_VERSION {
            return Err(ReportDecodeError::Header);
        }
        let verdict =
            ReportVerdict::from_codes(verdict, cause).ok_or(ReportDecodeError::Verdict)?;
        Ok(Self {
            seq: u32::from_le_bytes([s0, s1, s2, s3]),
            verdict,
        })
    }

    /// The printed line: `verdict <class>`.
    #[must_use]
    pub fn line(&self) -> String {
        format!("verdict {}", self.verdict.class())
    }
}
