//! Request identity of the soos remote companion (GitHub #671, the next cut of the split of the
//! companion; spec `AI/architect_spec_split_remote_daemon.md` sections 4 and 5; ADR 2026-12-19
//! "Extraction of `soos-companion-identity` From `soos-remote`"): the pure host, identity and
//! Funnel classification checks of a request, its tailnet caller and Funnel client hint
//! (`identity`), the validated Tailscale login (`login`) and the bounded, single-use WebAuthn
//! challenge store whose entries are bound to that caller (`challenge`).
//!
//! Every item lived in `soos-remote` (the modules `identity` and `challenge`, `TailscaleLogin`
//! of `config` and the crate constants) before the move and is re-exported there at its former
//! path. The companion keeps the passkey ceremonies and the authorization core (`auth`),
//! `remote.toml` parsing, the server and the audit lines. Nothing here logs, spawns a task or a
//! process, opens a file or a socket; tokio is used for its monotonic `Instant` only.
//!
//! This file is the single source of the moved constants (spec rule 3).

#![forbid(unsafe_code)]

use soos_companion_credentials::MAX_WEB_SESSIONS;

pub mod challenge;
pub mod identity;
pub mod login;

// ---------------------------------------------------------------------------------------
// Host and identity header bounds (architect spec `AI/architect_spec_remote_companion.md` §3).
// ---------------------------------------------------------------------------------------

/// Largest `allowed_logins` list; more → `ConfigError::TooManyLogins`.
pub const MAX_ALLOWED_LOGINS: usize = 8;
/// Longest Tailscale login accepted (bytes).
pub const MAX_LOGIN_LEN: usize = 254;
/// Longest host name accepted (bytes).
pub const MAX_HOST_LEN: usize = 253;
/// Suffix every implicit allowed host must carry.
pub const TS_NET_SUFFIX: &str = ".ts.net";
/// Identity header set by Tailscale Serve (lowercased name).
pub const IDENTITY_HEADER: &str = "tailscale-user-login";
/// Header through which `tailscale serve` forwards the original `*.ts.net` name (D5a′,
/// spec §13.2; lowercased name). When present it alone decides the effective host.
pub const FORWARDED_HOST_HEADER: &str = "x-forwarded-host";
/// Header through which `tailscale serve` forwards the client-facing scheme (D5a′;
/// lowercased name). Mandatory with [`FORWARDED_HOST_HEADER`], optional otherwise; when
/// present it must occur once and equal [`FORWARDED_PROTO_HTTPS`].
pub const FORWARDED_PROTO_HEADER: &str = "x-forwarded-proto";
/// The only accepted [`FORWARDED_PROTO_HEADER`] value (compared ASCII-case-insensitively).
pub const FORWARDED_PROTO_HTTPS: &str = "https";

// ---------------------------------------------------------------------------------------
// Tailscale Funnel markers (ADR 2026-10-06 "Tailscale Funnel Access and In-House Passkey
// Authentication for `soos-remote`", architect spec `AI/architect_spec_remote_passkey_funnel.md`
// §3.1).
// ---------------------------------------------------------------------------------------

/// Funnel marker header set by `tailscaled` (lowercased name).
pub const FUNNEL_HEADER: &str = "tailscale-funnel-request";
/// The only accepted Funnel marker value.
pub const FUNNEL_HEADER_VALUE: &str = "?1";
/// `X-Forwarded-For` (lowercased name); read only by `identity::client_hint` (Funnel rate
/// buckets) and `self_origin::forwarded_source` of `soos-remote` (tailnet self-origin refusal,
/// GitHub #601).
pub const FORWARDED_FOR_HEADER: &str = "x-forwarded-for";

// ---------------------------------------------------------------------------------------
// Challenge store bounds (architect spec `AI/architect_spec_remote_passkey_funnel.md` §3.1 and
// §4.2).
// ---------------------------------------------------------------------------------------

/// Pending anonymous Funnel login challenges.
pub const MAX_PENDING_ANONYMOUS_LOGIN_CHALLENGES: usize = 16;
/// Pending login challenges per client hint.
pub const MAX_LOGIN_CHALLENGES_PER_HINT: usize = 2;
/// Challenge lifetime.
pub const CHALLENGE_TTL_MS: u64 = 120_000;
/// Pending challenges per authenticated pool (the Funnel unlock pool: per web session).
pub const MAX_PENDING_CHALLENGES: usize = 4;
/// Pending challenges of one tailnet unlock or camera-view pool, all callers together: each
/// allowed login holds at most `MAX_PENDING_CHALLENGES` of them (review PTSN-03, GitHub #584).
pub const MAX_PENDING_TAILNET_CHALLENGES: usize = MAX_PENDING_CHALLENGES * MAX_ALLOWED_LOGINS;
/// Pending Funnel unlock challenges in total (each web session holds at most
/// `MAX_PENDING_CHALLENGES` of them; review RWAN-01).
pub const MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES: usize = MAX_PENDING_CHALLENGES * MAX_WEB_SESSIONS;
/// Pending Funnel camera-view challenges in total (each web session holds at most
/// `MAX_PENDING_CHALLENGES` of them; review RWAN-01, GitHub #614).
pub const MAX_PENDING_FUNNEL_CAMERA_CHALLENGES: usize = MAX_PENDING_CHALLENGES * MAX_WEB_SESSIONS;
/// Pending Funnel ring challenges across all web sessions (own pool, same size as unlock).
pub const MAX_PENDING_FUNNEL_RING_CHALLENGES: usize = MAX_PENDING_CHALLENGES * MAX_WEB_SESSIONS;
/// Pending Funnel intruder-disarm challenges across all web sessions (own pool).
pub const MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES: usize = MAX_PENDING_CHALLENGES * MAX_WEB_SESSIONS;

const _: () = assert!(MAX_LOGIN_CHALLENGES_PER_HINT < MAX_PENDING_ANONYMOUS_LOGIN_CHALLENGES);
