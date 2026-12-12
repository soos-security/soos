//! CTAPHID message framing (CTAP 2.1 §11.2.4): a message is one initialization packet
//! (channel id, command with bit 7 set, 16-bit length, 57 data bytes) followed by at most 128
//! continuation packets (channel id, sequence 0..=127, 59 data bytes), each a 64-byte HID
//! report. Pure and bounded: no I/O here; the hidraw transport writes the reports with a
//! leading report id `0x00`.

/// Bytes of one HID report.
pub const REPORT_LEN: usize = 64;
/// Data bytes of an initialization packet.
pub const INIT_DATA_LEN: usize = REPORT_LEN - 7;
/// Data bytes of a continuation packet.
pub const CONT_DATA_LEN: usize = REPORT_LEN - 5;
/// Highest continuation sequence number.
pub const MAX_SEQUENCE: u8 = 0x7f;
/// Largest message: 57 + 128 × 59 bytes.
pub const MAX_MESSAGE_LEN: usize = INIT_DATA_LEN + (MAX_SEQUENCE as usize + 1) * CONT_DATA_LEN;
/// The broadcast channel of `CTAPHID_INIT`.
pub const BROADCAST_CID: u32 = 0xffff_ffff;

/// `CTAPHID_PING`.
pub const CMD_PING: u8 = 0x01;
/// `CTAPHID_MSG` (U2F).
pub const CMD_MSG: u8 = 0x03;
/// `CTAPHID_INIT`.
pub const CMD_INIT: u8 = 0x06;
/// `CTAPHID_CBOR` (CTAP2).
pub const CMD_CBOR: u8 = 0x10;
/// `CTAPHID_CANCEL`.
pub const CMD_CANCEL: u8 = 0x11;
/// `CTAPHID_KEEPALIVE`.
pub const CMD_KEEPALIVE: u8 = 0x3b;
/// `CTAPHID_ERROR`.
pub const CMD_ERROR: u8 = 0x3f;
/// Keepalive status: the key waits for a touch.
pub const KEEPALIVE_UP_NEEDED: u8 = 2;

/// A framing failure; fixed reason classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FrameError {
    /// More than [`MAX_MESSAGE_LEN`] bytes.
    #[error("CTAPHID message too large")]
    TooLarge,
    /// A command byte without bit 7 or above `0x7f` after masking.
    #[error("invalid CTAPHID command")]
    InvalidCommand,
    /// A continuation packet without a message in progress, or out of sequence.
    #[error("CTAPHID packet out of sequence")]
    Sequence,
    /// A new initialization packet interrupted a message.
    #[error("CTAPHID message interrupted")]
    Interrupted,
    /// The device answered `CTAPHID_ERROR` with this code.
    #[error("CTAPHID device error")]
    Device(u8),
}

/// Splits a message into HID reports.
///
/// # Errors
/// [`FrameError::TooLarge`] or [`FrameError::InvalidCommand`].
pub fn encode_message(
    cid: u32,
    cmd: u8,
    payload: &[u8],
) -> Result<Vec<[u8; REPORT_LEN]>, FrameError> {
    if cmd & 0x80 != 0 {
        return Err(FrameError::InvalidCommand);
    }
    if payload.len() > MAX_MESSAGE_LEN {
        return Err(FrameError::TooLarge);
    }
    let len = u16::try_from(payload.len()).map_err(|_| FrameError::TooLarge)?;
    let (first, rest) = payload.split_at(payload.len().min(INIT_DATA_LEN));
    let mut init = [0u8; REPORT_LEN];
    let (header, data) = init.split_at_mut(7);
    header.copy_from_slice(&packet_header(cid, cmd | 0x80, len));
    if let Some(slot) = data.get_mut(..first.len()) {
        slot.copy_from_slice(first);
    }
    let mut reports = vec![init];
    for (seq, chunk) in (0..=MAX_SEQUENCE).zip(rest.chunks(CONT_DATA_LEN)) {
        let mut cont = [0u8; REPORT_LEN];
        let (header, data) = cont.split_at_mut(5);
        let [a, b, c, d] = cid.to_be_bytes();
        header.copy_from_slice(&[a, b, c, d, seq]);
        if let Some(slot) = data.get_mut(..chunk.len()) {
            slot.copy_from_slice(chunk);
        }
        reports.push(cont);
    }
    Ok(reports)
}

fn packet_header(cid: u32, cmd: u8, len: u16) -> [u8; 7] {
    let [a, b, c, d] = cid.to_be_bytes();
    let [h, l] = len.to_be_bytes();
    [a, b, c, d, cmd, h, l]
}

/// One reassembly step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    /// More packets are needed.
    Incomplete,
    /// A packet of another channel (ignored).
    OtherChannel,
    /// `CTAPHID_KEEPALIVE` with its status (for example [`KEEPALIVE_UP_NEEDED`]).
    Keepalive(u8),
    /// A complete message.
    Complete {
        /// The command (bit 7 cleared).
        cmd: u8,
        /// The payload.
        payload: Vec<u8>,
    },
}

/// Reassembles the reports of one channel.
#[derive(Debug, Clone)]
pub struct Reassembler {
    cid: u32,
    cmd: u8,
    expected: usize,
    next_seq: u8,
    buffer: Vec<u8>,
    in_progress: bool,
}

impl Reassembler {
    /// A reassembler for channel `cid`.
    #[must_use]
    pub fn new(cid: u32) -> Self {
        Self {
            cid,
            cmd: 0,
            expected: 0,
            next_seq: 0,
            buffer: Vec::new(),
            in_progress: false,
        }
    }

    fn reset(&mut self) {
        self.in_progress = false;
        self.buffer.clear();
        self.next_seq = 0;
    }

    /// Feeds one report.
    ///
    /// # Errors
    /// Every [`FrameError`] but [`FrameError::InvalidCommand`]; the reassembler is reset.
    pub fn push(&mut self, report: &[u8; REPORT_LEN]) -> Result<Frame, FrameError> {
        let (cid_bytes, rest) = report.split_at(4);
        let cid = u32::from_be_bytes(cid_bytes.try_into().map_err(|_| FrameError::Sequence)?);
        if cid != self.cid {
            return Ok(Frame::OtherChannel);
        }
        let (&kind, body) = rest.split_first().ok_or(FrameError::Sequence)?;
        if kind & 0x80 != 0 {
            let cmd = kind & 0x7f;
            let (len_bytes, data) = body.split_at(2);
            let len = usize::from(u16::from_be_bytes(
                len_bytes.try_into().map_err(|_| FrameError::Sequence)?,
            ));
            if cmd == CMD_KEEPALIVE {
                return Ok(Frame::Keepalive(data.first().copied().unwrap_or(0)));
            }
            let interrupted = self.in_progress;
            self.reset();
            if interrupted {
                return Err(FrameError::Interrupted);
            }
            if cmd == CMD_ERROR {
                return Err(FrameError::Device(data.first().copied().unwrap_or(0)));
            }
            if len > MAX_MESSAGE_LEN {
                return Err(FrameError::TooLarge);
            }
            self.cmd = cmd;
            self.expected = len;
            self.buffer.reserve(len);
            self.buffer
                .extend_from_slice(data.get(..len.min(INIT_DATA_LEN)).unwrap_or_default());
            self.in_progress = true;
        } else {
            if !self.in_progress || kind != self.next_seq {
                self.reset();
                return Err(FrameError::Sequence);
            }
            let missing = self.expected.saturating_sub(self.buffer.len());
            self.buffer
                .extend_from_slice(body.get(..missing.min(CONT_DATA_LEN)).unwrap_or_default());
            self.next_seq = self.next_seq.saturating_add(1);
        }
        if self.buffer.len() >= self.expected {
            let payload = std::mem::take(&mut self.buffer);
            let cmd = self.cmd;
            self.reset();
            return Ok(Frame::Complete { cmd, payload });
        }
        if self.next_seq > MAX_SEQUENCE {
            self.reset();
            return Err(FrameError::TooLarge);
        }
        Ok(Frame::Incomplete)
    }
}
