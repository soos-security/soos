//! Owner credentials of the soos remote companion (GitHub #671, the next cut of the split of the
//! companion; spec `AI/architect_spec_split_remote_daemon.md` sections 4 and 5; ADR 2026-12-17
//! "Extraction of `soos-companion-credentials` From `soos-remote`"): the passkey credential store
//! file and its in-memory cache (`credentials`), the passkey-set baseline watch
//! (`passkey_watch`), the one-time enrolment code and its code file (`enroll`) and the Funnel
//! web sessions (`websession`).
//!
//! Every item lived in `soos-remote` (the four modules of the same names and the crate
//! constants) before the move and is re-exported there at its former path. The companion keeps
//! the passkey ceremonies and the authorization core (`auth`, `challenge`), the server, the
//! store-lock wait on the blocking pool and the audit events. Nothing here logs, spawns a task or
//! a process, or opens a socket; tokio is used for its monotonic `Instant` only.
//!
//! This file is the single source of the moved constants (spec rule 3).

#![forbid(unsafe_code)]

pub mod credentials;
pub mod enroll;
pub mod passkey_watch;
pub mod websession;

// ---------------------------------------------------------------------------------------
// Passkey store, web-session and enrolment-code bounds (architect spec
// `AI/architect_spec_remote_passkey_funnel.md` §3).
// ---------------------------------------------------------------------------------------

/// Stored passkeys.
pub const MAX_PASSKEYS: usize = 4;
/// Credential store file bound.
pub const MAX_CREDENTIAL_STORE_BYTES: usize = 16_384;
/// Live web sessions.
pub const MAX_WEB_SESSIONS: usize = 4;
/// Web session idle lifetime.
pub const WEB_SESSION_IDLE_MS: u64 = 900_000;
/// Idle time after which a login with the same passkey may take over a session on a full
/// table (least recently used first; review XDOS-02).
pub const WEB_SESSION_EVICT_IDLE_MS: u64 = 60_000;
/// Web session absolute lifetime (also the cookie `Max-Age`).
pub const WEB_SESSION_ABSOLUTE_MS: u64 = 28_800_000;
/// Session token length.
pub const SESSION_TOKEN_BYTES: usize = 32;
/// Session cookie name.
pub const SESSION_COOKIE_NAME: &str = "__Host-soos_session";
/// Session cookie attributes (never a `Domain`).
pub const SESSION_COOKIE_ATTRIBUTES: &str = "Path=/; Secure; HttpOnly; SameSite=Strict";
/// Enrollment code symbols.
pub const ENROLL_CODE_LEN: usize = 10;
/// Enrollment code alphabet (Crockford base32).
pub const ENROLL_CODE_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// Enrollment code lifetime (s).
pub const ENROLL_CODE_TTL_S: u64 = 300;
/// Enrollment code file name (socket directory).
pub const ENROLL_CODE_FILE_NAME: &str = "enroll-code";
/// Enrollment code file bound.
pub const MAX_ENROLL_CODE_FILE_BYTES: usize = 256;
/// Bounded store lock acquisition.
pub const STORE_LOCK_TIMEOUT_MS: u64 = 500;

const _: () = assert!(WEB_SESSION_EVICT_IDLE_MS < WEB_SESSION_IDLE_MS);

// ---------------------------------------------------------------------------------------
// Passkey visibility (security review 2026-11-10 batch 1, GitHub #478; ADR 2026-11-20
// "Passkey-Set Notices, Funnel Unlock Notices and Attributed Audit Lines in `soos-remote`")
// ---------------------------------------------------------------------------------------

/// Largest passkey baseline file.
pub const MAX_PASSKEY_BASELINE_BYTES: usize = 1024;

// One digest line of 64 hex digits plus quotes and a comma per passkey, plus the frame.
const _: () = assert!(MAX_PASSKEYS * 67 + 64 <= MAX_PASSKEY_BASELINE_BYTES);
