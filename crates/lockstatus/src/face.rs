//! Face-in-view signal of the opt-in lock-screen eyes (GitHub #840, owner decisions of
//! 2026-12-20, spec `AI/architect_spec_lock_eyes_face_signal.md` §3).
//!
//! `--watch --eyes` asks the daemon with `RequestKind::LockStateFace`, which answers the lock
//! state plus one coarse bit: the face detector saw a face during the current scan. Nothing else
//! is read: no score, no match, no identity, no image. The bit is only for the eyes; every other
//! output of this crate is unchanged.
//!
//! - **Old daemon**: a daemon that does not know the request kind closes the connection. The
//!   same call then asks with `LockState` (the scan state is never lost) and the face request is
//!   not sent again for [`FACE_REPROBE_MS`]; the view carries no signal (`face: None`), and the
//!   eyes behave as before the signal existed.
//! - **Coordination**: the same per-user lock, cache record and back-off as
//!   [`crate::shared::shared_fetch`], so the face client still holds at most one daemon
//!   connection of the user at a time. The bit is cached in the private sibling file
//!   [`FACE_FILE_NAME`], tied to the main record by its stamp and socket hash: a record written
//!   by a plain client (which has no bit) is not reused by a face client.

use std::fs::File;
use std::path::Path;
use std::time::Duration;

use crate::client::{fetch_view, query_lock_state_face, Deadline, LockStatusError};
use crate::shared::{
    is_reusable, lock_before_deadline, next_failures, open_lock_file, open_private_file,
    read_bounded, read_record, socket_hash, write_record, write_text, Record, Source,
    MIN_EXCHANGE_BUDGET_MS,
};
use crate::view::LockView;

/// Sibling cache file of the face bit inside `$XDG_RUNTIME_DIR`.
pub const FACE_FILE_NAME: &str = "soos-lockstatus.face";

/// How long the face request is not sent again after a daemon closed the connection on it.
pub const FACE_REPROBE_MS: u64 = 30_000;

/// Bytes read from the sibling file at most (the longest record is 43 bytes).
pub const MAX_FACE_RECORD_BYTES: usize = 64;

/// One view and the face-in-view bit, `None` when the daemon gave no signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FaceView {
    /// The lock view, exactly as a plain poll would give it.
    pub view: LockView,
    /// The face bit; `None` without a signal (an older daemon, any failure).
    pub face: Option<bool>,
}

impl FaceView {
    /// The view of every failed poll: unavailable, no signal.
    pub const UNAVAILABLE: Self = Self {
        view: LockView::UNAVAILABLE,
        face: None,
    };

    /// The bit as shown: never for an unavailable view.
    #[must_use]
    pub fn shown_face(&self) -> Option<bool> {
        if self.view.available() {
            self.face
        } else {
            None
        }
    }
}

/// Whether the face request is sent (it is not, for [`FACE_REPROBE_MS`], after a daemon closed
/// the connection on it).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FaceSupport {
    unsupported_since_ms: Option<u64>,
}

impl FaceSupport {
    /// Face requests enabled.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            unsupported_since_ms: None,
        }
    }

    /// Whether to send the face request at `now_ms` (`CLOCK_BOOTTIME` milliseconds). Without a
    /// clock reading the hold-off cannot be measured and the request is sent.
    #[must_use]
    pub fn face_enabled(&self, now_ms: Option<u64>) -> bool {
        match (self.unsupported_since_ms, now_ms) {
            (Some(since), Some(now)) => now < since || now.saturating_sub(since) >= FACE_REPROBE_MS,
            _ => true,
        }
    }

    /// The daemon closed the connection on a face request at `now_ms`.
    pub fn note_unsupported(&mut self, now_ms: Option<u64>) {
        self.unsupported_since_ms = now_ms;
    }

    /// The daemon answered a face request.
    pub fn note_supported(&mut self) {
        self.unsupported_since_ms = None;
    }
}

/// The result of one coordinated face fetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FaceOutcome {
    /// The view and bit to show.
    pub view: FaceView,
    /// Where it came from.
    pub source: Source,
}

/// One sibling record: the bit of the face exchange that wrote the main record of `stamp_ms`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FaceRecord {
    /// The bit, `None` without a signal.
    pub face: Option<bool>,
    /// The stamp of the main record written by the same exchange.
    pub stamp_ms: u64,
    /// The socket hash of the main record written by the same exchange.
    pub socket_hash: u64,
}

/// Encodes one sibling record: `f1 <t|f|-> <stamp_ms> <hash:016x>\n`.
#[must_use]
pub fn encode_face_record(record: &FaceRecord) -> String {
    let face = match record.face {
        Some(true) => "t",
        Some(false) => "f",
        None => "-",
    };
    format!(
        "f1 {face} {} {:016x}\n",
        record.stamp_ms, record.socket_hash
    )
}

/// Decodes one sibling record; anything malformed is `None` (a miss, never a decision).
#[must_use]
pub fn decode_face_record(bytes: &[u8]) -> Option<FaceRecord> {
    if bytes.len() > MAX_FACE_RECORD_BYTES {
        return None;
    }
    let line = std::str::from_utf8(bytes).ok()?.strip_suffix('\n')?;
    let fields: Vec<&str> = line.split(' ').collect();
    let [version, face, stamp, hash] = fields.as_slice() else {
        return None;
    };
    if *version != "f1" {
        return None;
    }
    let face = match *face {
        "t" => Some(true),
        "f" => Some(false),
        "-" => None,
        _ => return None,
    };
    if stamp.is_empty() || !stamp.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let stamp_ms: u64 = stamp.parse().ok()?;
    if hash.len() != 16 || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let socket_hash = u64::from_str_radix(hash, 16).ok()?;
    Some(FaceRecord {
        face,
        stamp_ms,
        socket_hash,
    })
}

fn read_face_record(file: &File) -> Option<FaceRecord> {
    let mut buf = [0u8; MAX_FACE_RECORD_BYTES + 1];
    let len = read_bounded(file, &mut buf)?;
    decode_face_record(buf.get(..len)?)
}

fn outcome(view: FaceView, source: Source) -> FaceOutcome {
    FaceOutcome { view, source }
}

/// [`crate::shared::shared_fetch`] with the face-in-view bit (see the module documentation):
/// same lock, cache record, back-off and budget rules; `support` carries the old-daemon hold-off
/// between calls.
#[must_use]
pub fn shared_fetch_face(
    runtime_dir: Option<&Path>,
    socket: &Path,
    uid: u32,
    budget: Duration,
    now_ms: &dyn Fn() -> Option<u64>,
    support: &mut FaceSupport,
) -> FaceOutcome {
    let deadline = Deadline::start(budget);
    let Some(file) = open_lock_file(runtime_dir, uid) else {
        return outcome(FaceView::UNAVAILABLE, Source::NoRuntimeDir);
    };
    let Some(locked) = lock_before_deadline(file, deadline) else {
        return outcome(FaceView::UNAVAILABLE, Source::LockBusy);
    };
    let file: &File = &locked;
    let hash = socket_hash(socket);
    let cache_enabled = now_ms();
    let previous = cache_enabled.and_then(|_| read_record(file));
    let sibling = open_private_file(runtime_dir, uid, FACE_FILE_NAME);
    if let (Some(now), Some(record)) = (cache_enabled, previous) {
        if is_reusable(&record, now, hash) {
            if !record.view.available() {
                // A failure in its back-off window: no signal, whoever wrote it.
                return outcome(FaceView::UNAVAILABLE, Source::Cache);
            }
            let cached = sibling
                .as_ref()
                .and_then(read_face_record)
                .filter(|face| face.stamp_ms == record.stamp_ms && face.socket_hash == hash);
            if let Some(face) = cached {
                return outcome(
                    FaceView {
                        view: record.view,
                        face: face.face,
                    },
                    Source::Cache,
                );
            }
        }
    }
    let min_budget = Duration::from_millis(MIN_EXCHANGE_BUDGET_MS);
    let Some(left) = deadline.remaining().filter(|left| *left >= min_budget) else {
        return outcome(FaceView::UNAVAILABLE, Source::LockBusy);
    };
    let probe_ms = now_ms();
    let fetched = if support.face_enabled(probe_ms) {
        match query_lock_state_face(socket, uid, left) {
            Ok(view) => {
                support.note_supported();
                view
            }
            Err(LockStatusError::Io(_)) => {
                // A daemon older than the request kind closes the connection: ask the plain
                // way in the same call, then hold the face request off.
                support.note_unsupported(probe_ms);
                deadline
                    .remaining()
                    .filter(|left| *left >= min_budget)
                    .map_or(FaceView::UNAVAILABLE, |left| FaceView {
                        view: fetch_view(socket, uid, left),
                        face: None,
                    })
            }
            Err(_) => FaceView::UNAVAILABLE,
        }
    } else {
        FaceView {
            view: fetch_view(socket, uid, left),
            face: None,
        }
    };
    let fetched = FaceView {
        view: fetched.view,
        face: fetched.shown_face(),
    };
    if cache_enabled.is_some() {
        if let Some(stamp_ms) = now_ms() {
            write_record(
                file,
                &Record {
                    view: fetched.view,
                    failures: next_failures(previous, hash, fetched.view.available()),
                    stamp_ms,
                    socket_hash: hash,
                },
            );
            if let Some(sibling) = sibling.as_ref() {
                write_text(
                    sibling,
                    &encode_face_record(&FaceRecord {
                        face: fetched.face,
                        stamp_ms,
                        socket_hash: hash,
                    }),
                );
            }
        }
    }
    outcome(fetched, Source::Daemon)
}
