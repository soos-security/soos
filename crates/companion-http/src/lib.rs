//! Bounded HTTP/1.1 framing of the soos remote companion (GitHub #671, PR 3 of the split of
//! the companion; spec `AI/architect_spec_split_remote_daemon.md` sections 4 and 5; ADR
//! 2026-12-10 "Split of `soos-remote` Into Domain Crates").
//!
//! - [`http`]: request-head parsing with `httparse`, the bounded body reader of the passkey
//!   body routes, and the response, SSE and camera-stream encoders that carry the mandatory
//!   headers of every response.
//!
//! No application state, no logging, no `zbus`; Tokio only for its I/O traits, the Unix stream
//! of the body reader and the write and read deadlines.
//!
//! This file is the single source of the constants of this module; the companion re-exports
//! them at its crate root.

#![forbid(unsafe_code)]

pub mod http;

// ---------------------------------------------------------------------------------------
// Request head (spec §2.5 of GitHub #339).
// ---------------------------------------------------------------------------------------

/// Largest request head (bytes); larger → `431`.
pub const MAX_REQUEST_HEAD_BYTES: usize = 8192;
/// Most request headers; more → `431`.
pub const MAX_HEADERS: usize = 32;
/// Longest request path without query (bytes); longer → `414`.
pub const MAX_PATH_LEN: usize = 256;
/// Deadline for writing a response or an SSE event; exceeded → connection dropped.
pub const RESPONSE_WRITE_TIMEOUT_MS: u64 = 2000;

// ---------------------------------------------------------------------------------------
// Request body of the passkey body routes (ADR 2026-10-06 "Tailscale Funnel Access and
// In-House Passkey Authentication for `soos-remote`", spec §4.8).
// ---------------------------------------------------------------------------------------

/// Largest request body on a body route.
pub const MAX_AUTH_BODY_BYTES: usize = 8192;
/// Deadline for reading a body, from head completion.
pub const BODY_READ_TIMEOUT_MS: u64 = 5000;
/// Data chunks of a chunked body.
pub const MAX_BODY_CHUNKS: usize = 64;
/// Hex digits of one chunk-size line.
pub const MAX_CHUNK_SIZE_DIGITS: usize = 8;

// ---------------------------------------------------------------------------------------
// Live camera stream (ADR 2026-10-07 "Live Camera View in `soos-remote` Through the Daemon
// Preview Channel").
// ---------------------------------------------------------------------------------------

/// Multipart boundary of the stream.
pub const CAMERA_STREAM_BOUNDARY: &str = "soosframe";
/// `Content-Type` of the stream head: an opaque byte stream that the page parses itself, so
/// no browser network stack applies its own `multipart/x-mixed-replace` handling.
pub const CAMERA_STREAM_CONTENT_TYPE: &str = "application/octet-stream";
