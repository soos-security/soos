//! Owner-checked state files of the soos remote companion (GitHub #671, PR 8 of the split of
//! the companion; spec `AI/architect_spec_split_remote_daemon.md` sections 4 and 5; ADR
//! 2026-12-10 "Split of `soos-remote` Into Domain Crates", owner answer Q3).
//!
//! The domain of this crate is "files of the companion owned by the user, written atomically
//! under a lock": the bounded, owner- and mode-checked read ([`read_owned_file`],
//! [`read_owned_file_with_capacity`]), the parent directory check ([`check_parent_dir`]), the
//! atomic write ([`write_atomic`]) and the exclusive lock on `<path>.lock` ([`try_lock_file`],
//! [`StoreLock`]), with their error ([`StateFileError`]) and change stamp ([`FileStamp`]); plus
//! the two seam aliases the companion's stores and pollers share ([`UnixClock`],
//! [`BoxFuture`]).
//!
//! It is not a "util" crate: its public API is the closed allow-list pinned by SPL13
//! (`soos-invariants::crate_split_contract::test_spl13_companion_state_api_is_closed`), and
//! every item lived in `soos-remote` before the move. Nothing here logs, spawns, or creates a
//! directory.

#![forbid(unsafe_code)]

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

mod state_file;

pub use state_file::{
    check_parent_dir, read_owned_file, read_owned_file_with_capacity, try_lock_file, write_atomic,
    FileStamp, StateFileError, StoreLock,
};

/// Source of `checked_unix_ms` (Unix time in ms); production uses `SystemTime::now`.
pub type UnixClock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// A boxed, sendable future (object-safe source seam).
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
