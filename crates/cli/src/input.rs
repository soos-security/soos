//! Key input of the menu, on the design of the `soos-setup` wizard (`crates/setup-tui`
//! `input.rs`, GitHub #707): crossterm's event reader spins forever on a hung-up terminal, so
//! [`KeyReader`] reads raw bytes on a helper thread, **one read per request** (no read is
//! pending while a forwarded program owns the terminal), and reports a closed input (end of
//! file, an error, or too many interrupted reads in a row) as [`Poll::Closed`]. [`parse_keys`]
//! turns the bytes of a raw-mode terminal into [`Key`]s.

use std::io::{self, Read};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

/// Bytes read at most per request.
pub const READ_CHUNK: usize = 256;
/// Interrupted reads in a row after which the input counts as closed (never a busy loop).
pub const MAX_INTERRUPTED_READS: u32 = 64;
/// How long the rest of a key may take to come after its first byte, on a slow line.
const REST_OF_KEY: Duration = Duration::from_millis(50);

/// A key of the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Previous entry (Up, Shift-Tab).
    Up,
    /// Next entry (Down, Tab).
    Down,
    /// Run the entry.
    Enter,
    /// Leave (Esc, Ctrl-C, Ctrl-D).
    Quit,
    /// A typed printable ASCII character.
    Char(char),
}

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
    /// Starts the helper thread over `reader` (the menu passes standard input).
    pub fn spawn<R: Read + Send + 'static>(mut reader: R) -> io::Result<Self> {
        let (requests, request_rx) = mpsc::channel::<()>();
        let (chunk_tx, chunks) = mpsc::channel::<Chunk>();
        thread::Builder::new()
            .name("soos-cli-input".to_string())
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

    /// True while a read is requested and not answered yet.
    pub fn pending(&self) -> bool {
        self.pending
    }

    /// Waits at most `timeout` for input. A read is requested only when none is pending, so
    /// nothing reads the terminal between two calls, except after an Esc byte alone: the rest of an
    /// arrow key may follow it (F-062 of GitHub #965), so one more read is asked for and may stay
    /// [`KeyReader::pending`].
    pub fn next(&mut self, timeout: Duration) -> Poll {
        let mut bytes = match self.next_chunk(timeout) {
            Ok(bytes) => bytes,
            Err(poll) => return poll,
        };
        while unfinished(&bytes) && bytes.len() < READ_CHUNK {
            match self.next_chunk(REST_OF_KEY) {
                Ok(more) => bytes.extend(more),
                // A closed input is told by the next call.
                Err(_) => break,
            }
        }
        Poll::Keys(parse_keys(&bytes))
    }

    fn next_chunk(&mut self, timeout: Duration) -> Result<Vec<u8>, Poll> {
        if self.closed {
            return Err(Poll::Closed);
        }
        if !self.pending {
            if self.requests.send(()).is_err() {
                self.closed = true;
                return Err(Poll::Closed);
            }
            self.pending = true;
        }
        match self.chunks.recv_timeout(timeout) {
            Ok(Chunk::Bytes(bytes)) => {
                self.pending = false;
                Ok(bytes)
            }
            Ok(Chunk::Closed) | Err(RecvTimeoutError::Disconnected) => {
                self.pending = false;
                self.closed = true;
                Err(Poll::Closed)
            }
            Err(RecvTimeoutError::Timeout) => Err(Poll::Idle),
        }
    }
}

/// True when `bytes` end inside an escape sequence, or with an Esc that may start one.
fn unfinished(bytes: &[u8]) -> bool {
    let Some(at) = bytes.iter().rposition(|b| *b == 0x1b) else {
        return false;
    };
    match bytes.get(at.saturating_add(1)..) {
        Some([]) => true,
        Some([b'[' | b'O', rest @ ..]) => !rest.iter().any(|b| (0x40..=0x7e).contains(b)),
        _ => false,
    }
}

/// Keys of the bytes of a raw-mode terminal: arrows (`ESC [ A`/`B`, `ESC O A`/`B`), Shift-Tab
/// (`ESC [ Z`, up), Tab (down), Enter (`\r`, `\n`, `\r\n` once), a lone Esc, Ctrl-C and Ctrl-D
/// (quit) and printable ASCII. Other control bytes, other escape sequences and non-ASCII bytes
/// are ignored.
pub fn parse_keys(bytes: &[u8]) -> Vec<Key> {
    let mut keys = Vec::new();
    let mut i = 0usize;
    while let Some(&b) = bytes.get(i) {
        i = i.saturating_add(1);
        match b {
            0x1b => match bytes.get(i) {
                Some(b'[') | Some(b'O') => {
                    i = i.saturating_add(1);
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
                _ => keys.push(Key::Quit),
            },
            b'\r' => {
                if bytes.get(i) == Some(&b'\n') {
                    i = i.saturating_add(1);
                }
                keys.push(Key::Enter);
            }
            b'\n' => keys.push(Key::Enter),
            b'\t' => keys.push(Key::Down),
            0x03 | 0x04 => keys.push(Key::Quit),
            0x20..=0x7e => keys.push(Key::Char(char::from(b))),
            _ => {}
        }
    }
    keys
}
