//! Key input of the interactive wizard, independent of crossterm's event reader.
//!
//! crossterm 0.29's Unix event source loops on `read` without leaving when the terminal returns
//! end of file or an error other than "would block": after a hang-up (the terminal window closed,
//! an SSH session lost) its `poll` never returns and the process spins at full CPU. The wizard
//! therefore reads its own input: [`KeyReader`] reads raw bytes on a helper thread, **one read per
//! request**, so no read is ever pending while the setup script owns the terminal, and reports a
//! closed input (end of file, an error, or too many interrupted reads in a row) exactly once as
//! [`Poll::Closed`]; the thread then ends. [`parse_keys`] turns the bytes of a raw-mode terminal
//! into [`Key`]s.

use std::io::{self, Read};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use crate::wizard::Key;

/// Bytes read at most per request.
pub const READ_CHUNK: usize = 256;
/// Interrupted reads in a row after which the input counts as closed (never a busy loop).
pub const MAX_INTERRUPTED_READS: u32 = 64;
/// Exit code of the wizard when its terminal went away (hang-up), as `scripts/setup.sh` on HUP.
pub const EXIT_HANGUP: u8 = 129;

/// The result of one wait for input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Poll {
    /// Keys read (possibly none: bytes that are not keys).
    Keys(Vec<Key>),
    /// Nothing arrived within the timeout.
    Idle,
    /// The input is closed: end of file, a read error or the reader is gone. Final.
    Closed,
}

enum Chunk {
    Bytes(Vec<u8>),
    Closed,
}

/// Reads one chunk: `Closed` on end of file, on an error, or after
/// [`MAX_INTERRUPTED_READS`] interrupted reads in a row.
fn read_chunk<R: Read>(reader: &mut R) -> Chunk {
    let mut buf = [0u8; READ_CHUNK];
    let mut interrupted = 0u32;
    loop {
        match reader.read(&mut buf) {
            Ok(0) => return Chunk::Closed,
            Ok(n) => return Chunk::Bytes(buf.get(..n).unwrap_or(&[]).to_vec()),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                interrupted = interrupted.saturating_add(1);
                if interrupted >= MAX_INTERRUPTED_READS {
                    return Chunk::Closed;
                }
            }
            Err(_) => return Chunk::Closed,
        }
    }
}

/// Reads the input on a helper thread, one read per request.
pub struct KeyReader {
    requests: Sender<()>,
    chunks: Receiver<Chunk>,
    pending: bool,
    closed: bool,
}

impl KeyReader {
    /// Starts the helper thread over `reader` (the wizard passes standard input).
    pub fn spawn<R: Read + Send + 'static>(mut reader: R) -> io::Result<Self> {
        let (requests, request_rx) = mpsc::channel::<()>();
        let (chunk_tx, chunks) = mpsc::channel::<Chunk>();
        thread::Builder::new()
            .name("soos-setup-input".to_string())
            .spawn(move || {
                for () in request_rx {
                    let chunk = read_chunk(&mut reader);
                    let closed = matches!(chunk, Chunk::Closed);
                    if chunk_tx.send(chunk).is_err() || closed {
                        return;
                    }
                }
            })?;
        Ok(Self {
            requests,
            chunks,
            pending: false,
            closed: false,
        })
    }

    /// True while a read is requested and not answered yet (the helper may be blocked in it).
    pub fn pending(&self) -> bool {
        self.pending
    }

    /// Waits at most `timeout` for input. A read is requested only when none is pending, so
    /// the helper never reads ahead: after keys are returned, nothing reads the terminal until
    /// the next call (the setup script can own the terminal meanwhile).
    pub fn next(&mut self, timeout: Duration) -> Poll {
        if self.closed {
            return Poll::Closed;
        }
        if !self.pending {
            if self.requests.send(()).is_err() {
                self.closed = true;
                return Poll::Closed;
            }
            self.pending = true;
        }
        match self.chunks.recv_timeout(timeout) {
            Ok(Chunk::Bytes(bytes)) => {
                self.pending = false;
                Poll::Keys(parse_keys(&bytes))
            }
            Ok(Chunk::Closed) | Err(RecvTimeoutError::Disconnected) => {
                self.pending = false;
                self.closed = true;
                Poll::Closed
            }
            Err(RecvTimeoutError::Timeout) => Poll::Idle,
        }
    }
}

/// Keys of the bytes of a raw-mode terminal: arrows (`ESC [ A`/`B`, `ESC O A`/`B`), Shift-Tab
/// (`ESC [ Z`, up), Tab (down), Enter (`\r`, `\n`, `\r\n` once), a lone Esc (back), Backspace
/// (`0x7f`, `0x08`), Ctrl-C and Ctrl-D (quit) and printable ASCII. Other control bytes, other
/// escape sequences and non-ASCII bytes are ignored.
pub fn parse_keys(bytes: &[u8]) -> Vec<Key> {
    let mut keys = Vec::new();
    let mut i = 0usize;
    while let Some(&b) = bytes.get(i) {
        i = i.saturating_add(1);
        match b {
            0x1b => match bytes.get(i) {
                Some(b'[') | Some(b'O') => {
                    i = i.saturating_add(1);
                    // Parameters, then one final byte in 0x40..=0x7e.
                    let mut last = None;
                    while let Some(&c) = bytes.get(i) {
                        i = i.saturating_add(1);
                        if (0x40..=0x7e).contains(&c) {
                            last = Some(c);
                            break;
                        }
                    }
                    match last {
                        Some(b'A') | Some(b'Z') => keys.push(Key::Up),
                        Some(b'B') => keys.push(Key::Down),
                        _ => {}
                    }
                }
                _ => keys.push(Key::Back),
            },
            b'\r' => {
                if bytes.get(i) == Some(&b'\n') {
                    i = i.saturating_add(1);
                }
                keys.push(Key::Enter);
            }
            b'\n' => keys.push(Key::Enter),
            b'\t' => keys.push(Key::Down),
            0x7f | 0x08 => keys.push(Key::Backspace),
            0x03 | 0x04 => keys.push(Key::Quit),
            0x20..=0x7e => keys.push(Key::Char(char::from(b))),
            _ => {}
        }
    }
    keys
}
