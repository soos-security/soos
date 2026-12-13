//! The SASL `EXTERNAL` handshake (spec §5.2 "SASL"): one NUL byte, `AUTH EXTERNAL <hex of
//! the ASCII decimal uid>\r\n`, accept only `OK <32 hex>\r\n` (line at most
//! `MAX_SASL_LINE_BYTES`, read byte by byte under the deadline), then `BEGIN\r\n`. No
//! `NEGOTIATE_UNIX_FD`.
//!
//! TDD Red phase: not implemented yet.
