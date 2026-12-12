//! Failed-password alerts of the soos remote companion: the system-journal parser and
//! classifier, the follower seam, the bounded line reader, the attempt correlator, the bounded
//! alert history and the acknowledgement marker file (GitHub #671, PR 9 of the split of the
//! companion; spec `AI/architect_spec_split_remote_daemon.md` sections 4 and 5; ADR 2026-12-12
//! "Extraction of `soos-password-alerts` From `soos-remote`").
//!
//! Every item lived in `soos-remote` (`journal.rs`, `alerts.rs` and the crate constants)
//! before the move and is re-exported there at its former path. The companion keeps the
//! effectful glue: the `journalctl` child adapter (the only use of tokio's `process` feature,
//! RMC-S27), the alerts runtime shared with the server, the follower task and the audit
//! events. The Web Push trigger rule and the lock-screen resolution joined later (ADR
//! 2026-12-12 "Offline History and Lock-Screen Resolution Join the Tokio-Free Crates"). Nothing here logs (RMC-S25), spawns a process or opens a
//! socket; tokio is used only for the `AsyncRead` of the bounded line reader.
//!
//! This file is the single source of the moved constants (spec rule 3).

#![forbid(unsafe_code)]

pub mod alerts;
pub mod journal;

// ---------------------------------------------------------------------------------------
// Journal parsing bounds (ADR 2026-10-06 "Failed-Password Alerts in `soos-remote` From the
// System Journal", architect spec `AI/architect_spec_remote_auth_alerts.md` §3.1).
// ---------------------------------------------------------------------------------------

/// Longest journal line read (bytes); longer → `LineRead::Overlong`, skipped unparsed.
pub const MAX_JOURNAL_LINE_BYTES: usize = 24_576;
/// Longest `MESSAGE` field accepted (bytes); longer → `EntryError::Shape`.
pub const MAX_MESSAGE_BYTES: usize = 4096;
/// Longest value of any other read journal field (bytes); longer → `EntryError::Shape`.
pub const MAX_FIELD_BYTES: usize = 4096;
/// Longest journal cursor kept (bytes); longer → not kept.
pub const MAX_CURSOR_LEN: usize = 256;
/// Bytes of one read of the bounded journal line reader.
pub const JOURNAL_READ_CHUNK_BYTES: usize = 4096;

// ---------------------------------------------------------------------------------------
// Correlation and alert history bounds (same ADR and spec §3.1; the push age bound of the
// Web Push spec `AI/architect_spec_remote_web_push.md` §3.1 sets the live floor of the book).
// ---------------------------------------------------------------------------------------

/// History rebuilt from the journal at every start (s before now).
pub const HISTORY_REBUILD_WINDOW_S: u64 = 86_400;
/// A password check and a `pam_unix` failure of the same side and account within this
/// window are one attempt (µs).
pub const PAIR_WINDOW_US: u64 = 2_000_000;
/// A helper-only check inherits the class of an anchor at most this old (µs).
pub const ANCHOR_WINDOW_US: u64 = 3_600_000_000;
/// Pending (unpaired) password checks kept; one more resolves the oldest at once.
pub const MAX_PENDING_CHECKS: usize = 16;
/// Recent `pam_unix` failures kept for pairing; the oldest is evicted.
pub const MAX_RECENT_FAILURES: usize = 16;
/// Alert records kept in memory; the oldest is evicted.
pub const MAX_ALERT_HISTORY: usize = 32;
/// Acknowledged alert records kept visible in the `acknowledged` list; the oldest is evicted
/// (GitHub #563, owner decision 2026-12-10).
pub const MAX_ACKNOWLEDGED_ALERTS: usize = 32;
/// An acknowledged record stays listed this long after its newest attempt (s); equal to
/// `HISTORY_REBUILD_WINDOW_S`, so a restart rebuilds the same window (GitHub #563).
pub const ACKNOWLEDGED_ALERTS_RETENTION_S: u64 = HISTORY_REBUILD_WINDOW_S;
/// Attempts of the same class, account, kind and acknowledgement state within this window
/// join one record (µs).
pub const ALERT_COALESCE_WINDOW_US: u64 = 60_000_000;
/// Largest acknowledgement file accepted (bytes); larger → treated as invalid (marker 0).
pub const MAX_ALERTS_ACK_FILE_BYTES: usize = 256;
/// Rendering of the epoch: exactly this many lowercase hex characters.
pub const ALERTS_EPOCH_HEX_LEN: usize = 16;
/// A live attempt older than this when recorded is not pushed.
pub const PUSH_MAX_ATTEMPT_AGE_MS: u64 = 300_000;

// ---------------------------------------------------------------------------------------
// Lock-screen resolution bounds (security review 2026-11-10 batch 13, GitHub #590; GitHub
// #743, spec `AI/architect_spec_intruder_alarm.md` §1a.3).
// ---------------------------------------------------------------------------------------

/// Most `lock_screen_programs` entries.
pub const MAX_LOCK_SCREEN_PROGRAMS: usize = 4;
/// Canonical targets remembered per configured lock-screen entry (the current one included).
pub const MAX_CANONICAL_HISTORY: usize = 3;
/// Upper bound of the trusted lock-screen list: raw entries plus their remembered targets.
pub const MAX_TRUSTED_LOCK_SCREEN_EXES: usize =
    MAX_LOCK_SCREEN_PROGRAMS * (1 + MAX_CANONICAL_HISTORY);
