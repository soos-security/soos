//! Sonar verdict report of the experimental ultrasonic presence sensing (GitHub #819 PR 3, ADR
//! 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing", amendment "PR 3").
//!
//! The user-level helper `soos-sonar-helper` sends one [`SonarReport`] per frame on the daemon
//! socket, one-way (the daemon never answers). It carries a verdict class and a sequence
//! number, nothing else: no sample, level, score, device, time or UID. The daemon takes the UID
//! from `SO_PEERCRED` only.
//!
//! # Frame
//!
//! ```text
//! u32 BE length (= 9) | magic 0x53 | version 1 | verdict | cause | seq (u32 LE) | tag 0xA4
//! ```
//!
//! The 8-byte body is the encoding of PR 2 (`soos_sonar_helper::message::SonarReport`), decoded
//! strictly: exact length, header and codes; a cause only on `Unknown`, never on a definite
//! verdict. Like the PIN relay messages of [`crate::key_relay`], the report is not a
//! [`crate::message::ClientMessage`]: [`crate::message::decode_client_message`] refuses its tag
//! (`UnknownTag(0xA4)`), and the daemon decodes a payload ending with
//! [`MESSAGE_TAG_SONAR_REPORT`] with [`decode_sonar_report`] only.

use crate::message::{MessageError, MESSAGE_TAG_MIN};

/// Trailer byte of a tagged frame carrying a [`SonarReport`].
pub const MESSAGE_TAG_SONAR_REPORT: u8 = 0xA4;
/// Encoded length of a [`SonarReport`] body.
pub const SONAR_REPORT_LEN: usize = 8;
/// First byte of a report body (`'S'`).
pub const SONAR_REPORT_MAGIC: u8 = 0x53;
/// Report body version.
pub const SONAR_REPORT_VERSION: u8 = 1;
/// Length of a whole frame: the 4-byte prefix, the body and the tag.
pub const SONAR_REPORT_FRAME_LEN: usize = 4 + SONAR_REPORT_LEN + 1;

/// Why a report says `Unknown` (wire codes 1 to 8 of the PR 2 encoding).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SonarUnknownCause {
    /// Not enough consecutive frames yet (1).
    Settling,
    /// A frame had the wrong length (2).
    WrongLength,
    /// A frame had a non-finite sample (3).
    NonFinite,
    /// A frame clipped (4).
    Clipped,
    /// A frame was digital silence (5).
    Silent,
    /// The direct path moved: output muted, volume or device changed (6).
    OutputChanged,
    /// The default output or input is not the built-in speaker and microphone (7).
    RouteNotInternal,
    /// The audio tools or server failed (8).
    AudioUnavailable,
}

/// The verdict class of a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SonarVerdict {
    /// Something holds still in front of the screen (1).
    Present,
    /// The room matches the empty-room baseline (2).
    Absent,
    /// A moving echo gets closer (3).
    Approaching,
    /// A moving echo gets further away (4).
    Leaving,
    /// No reliable answer (5, with a cause).
    Unknown(SonarUnknownCause),
}

impl SonarVerdict {
    /// Stable log spelling of the class (the cause is not logged by the daemon).
    #[must_use]
    pub const fn class(self) -> &'static str {
        match self {
            Self::Present => "present",
            Self::Absent => "absent",
            Self::Approaching => "approaching",
            Self::Leaving => "leaving",
            Self::Unknown(_) => "unknown",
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
                    SonarUnknownCause::Settling => 1,
                    SonarUnknownCause::WrongLength => 2,
                    SonarUnknownCause::NonFinite => 3,
                    SonarUnknownCause::Clipped => 4,
                    SonarUnknownCause::Silent => 5,
                    SonarUnknownCause::OutputChanged => 6,
                    SonarUnknownCause::RouteNotInternal => 7,
                    SonarUnknownCause::AudioUnavailable => 8,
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
            (5, 1) => Some(Self::Unknown(SonarUnknownCause::Settling)),
            (5, 2) => Some(Self::Unknown(SonarUnknownCause::WrongLength)),
            (5, 3) => Some(Self::Unknown(SonarUnknownCause::NonFinite)),
            (5, 4) => Some(Self::Unknown(SonarUnknownCause::Clipped)),
            (5, 5) => Some(Self::Unknown(SonarUnknownCause::Silent)),
            (5, 6) => Some(Self::Unknown(SonarUnknownCause::OutputChanged)),
            (5, 7) => Some(Self::Unknown(SonarUnknownCause::RouteNotInternal)),
            (5, 8) => Some(Self::Unknown(SonarUnknownCause::AudioUnavailable)),
            _ => None,
        }
    }
}

/// Why bytes are not a report body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SonarReportError {
    /// Not exactly [`SONAR_REPORT_LEN`] bytes.
    Length,
    /// Wrong magic or version.
    Header,
    /// Unknown verdict or cause code, or a cause on a definite verdict.
    Verdict,
}

/// One verdict of the helper with its sequence number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SonarReport {
    /// Increments with every report the helper sends; the daemon requires it to grow strictly
    /// on one connection.
    pub seq: u32,
    /// The verdict class.
    pub verdict: SonarVerdict,
}

impl SonarReport {
    /// The 8-byte body: `[magic, version, verdict, cause, seq (u32 little endian)]`.
    #[must_use]
    pub const fn encode_body(&self) -> [u8; SONAR_REPORT_LEN] {
        let (verdict, cause) = self.verdict.codes();
        let seq = self.seq.to_le_bytes();
        [
            SONAR_REPORT_MAGIC,
            SONAR_REPORT_VERSION,
            verdict,
            cause,
            seq[0],
            seq[1],
            seq[2],
            seq[3],
        ]
    }

    /// The whole tagged, length-prefixed frame.
    #[must_use]
    pub fn encode_frame(&self) -> [u8; SONAR_REPORT_FRAME_LEN] {
        let mut frame = [0_u8; SONAR_REPORT_FRAME_LEN];
        let (prefix, rest) = frame.split_at_mut(4);
        // The payload length (body + tag) always fits in a u32.
        prefix.copy_from_slice(&9_u32.to_be_bytes());
        let (body, tag) = rest.split_at_mut(SONAR_REPORT_LEN);
        body.copy_from_slice(&self.encode_body());
        if let Some(last) = tag.first_mut() {
            *last = MESSAGE_TAG_SONAR_REPORT;
        }
        frame
    }

    /// Strict decoding of a body (the payload without its tag).
    ///
    /// # Errors
    ///
    /// A [`SonarReportError`].
    pub fn decode_body(bytes: &[u8]) -> Result<Self, SonarReportError> {
        let Ok(&[magic, version, verdict, cause, s0, s1, s2, s3]) =
            <&[u8; SONAR_REPORT_LEN]>::try_from(bytes)
        else {
            return Err(SonarReportError::Length);
        };
        if magic != SONAR_REPORT_MAGIC || version != SONAR_REPORT_VERSION {
            return Err(SonarReportError::Header);
        }
        let verdict = SonarVerdict::from_codes(verdict, cause).ok_or(SonarReportError::Verdict)?;
        Ok(Self {
            seq: u32::from_le_bytes([s0, s1, s2, s3]),
            verdict,
        })
    }
}

/// Decodes one client payload (the bytes after the 4-byte length prefix) that must end with
/// [`MESSAGE_TAG_SONAR_REPORT`]. Strict: the body is exactly [`SONAR_REPORT_LEN`] valid bytes.
///
/// # Errors
///
/// [`MessageError::Empty`], [`MessageError::UnknownTag`] for another reserved tag byte, or
/// [`MessageError::Malformed`] (an untagged payload, or a body that is not a report).
pub fn decode_sonar_report(payload: &[u8]) -> Result<SonarReport, MessageError> {
    let (&last, body) = payload.split_last().ok_or(MessageError::Empty)?;
    if last != MESSAGE_TAG_SONAR_REPORT {
        return Err(if last >= MESSAGE_TAG_MIN {
            MessageError::UnknownTag(last)
        } else {
            MessageError::Malformed
        });
    }
    SonarReport::decode_body(body).map_err(|_| MessageError::Malformed)
}
