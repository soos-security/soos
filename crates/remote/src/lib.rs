//! soos remote companion (`soos-remote`, GitHub #339).
//!
//! A user-level service that serves the owner's phone a real-time lock status page, a remote
//! lock action and, when `allow_unlock = true`, a remote unlock action (ADR 2026-10-06) over a
//! `0600` Unix socket proxied by `tailscale serve` (tailnet) and, when `allow_funnel = true`,
//! by `tailscale funnel` (public HTTPS). Every unlock needs a fresh passkey assertion with user
//! verification; Funnel callers need a passkey login first (ADR 2026-10-06 "Tailscale Funnel
//! Access and In-House Passkey Authentication for `soos-remote`"). It never runs as root,
//! never opens a network socket, and treats every logind failure as `unavailable`.
//!
//! When `password_alerts = true` it also follows the system journal (a `journalctl` child
//! process) and shows the owner failed-password attempts made on the PC: time, source class,
//! account class, kind and count only, never the typed text (ADR 2026-10-06 "Failed-Password
//! Alerts in `soos-remote` From the System Journal").
//!
//! When `push_notifications = true` it also sends each new failed-password summary to the
//! owner's home-screen web app as a standard, end-to-end encrypted Web Push notification
//! (VAPID, RFC 8291). All keys and all cryptography stay here; the outbound HTTPS request is
//! made by the separate sandboxed `soos-push-sender` unit reached over a `0600` Unix socket,
//! so this service itself still opens no network socket (ADR 2026-10-06 "Web Push
//! Notifications for Failed-Password Alerts Through a Separate Sender Unit").
//!
//! When `camera_view = true` it also offers a live camera view: after a fresh passkey
//! assertion with user verification it streams JPEG frames converted from the daemon's
//! preview channel (`RequestKind::PreviewFrame`), never opening a video device and never
//! recording (ADR 2026-10-07 "Live Camera View in `soos-remote` Through the Daemon Preview
//! Channel").
//!
//! It also shows the PC's battery level on the same page: level, charge state and mains
//! presence only, read from the kernel power-supply class directory with bounded, read-only
//! accesses, sent as `event: battery` on the status stream and as `GET /api/battery`, with
//! the visibility of `/api/status` (ADR 2026-10-07 "Live Battery Level in `soos-remote`").
//!
//! When `offline_alerts = true` (with `push_notifications = true`) it also records the intervals
//! during which the PC was offline (network lost, Wi-Fi turned off, sleep, shutdown or crash),
//! from read-only NetworkManager and logind property reads and the boot/monotonic clock gap,
//! and sends one fixed-vocabulary back-online Web Push after an outage (ADR 2026-10-13
//! "Offline History and Back-Online Push Notifications in `soos-remote`").
//!
//! This file is the single source of the crate constants (architect spec §3).

#![forbid(unsafe_code)]

pub mod alerts;
pub mod assets;
pub mod audit;
pub mod auth;
pub mod battery;
pub mod camera;
pub mod camera_ipc;
pub mod camera_jpeg;
pub mod camera_slot;
pub mod challenge;
pub mod config;
pub mod credentials;
pub mod enroll;
pub mod http;
pub mod identity;
pub(crate) mod intruder;
pub mod journal;
pub mod logging;
pub mod logind;
pub mod lost_mode;
pub mod offline;
pub mod passkey_watch;
pub mod phone;
pub mod process_guard;
pub mod push;
pub mod ring;
pub mod routes;
pub mod self_origin;
pub mod server;
pub mod session;
pub mod socket;
pub mod status;
pub mod webauthn;
pub mod webpush;
pub mod websession;

/// Oldest Tailscale release whose header handling was verified (it deletes client copies of
/// `Tailscale-User-Login` and `Tailscale-Funnel-Request` before setting them): the owner host
/// check and the source review of 2026-10-06. Documentation and installer text only.
pub const TAILSCALE_MIN_VERIFIED_VERSION: &str = "1.102.4";
/// Largest configuration file accepted (bytes); larger → `ConfigError::TooLarge`.
pub const MAX_CONFIG_BYTES: usize = 16_384;
/// Largest `allowed_logins` list; more → `ConfigError::TooManyLogins`.
pub const MAX_ALLOWED_LOGINS: usize = 8;
/// Longest Tailscale login accepted (bytes).
pub const MAX_LOGIN_LEN: usize = 254;
/// Default logind polling interval while a stream is open (ms).
pub const DEFAULT_POLL_INTERVAL_MS: u64 = 1000;
/// Smallest `poll_interval_ms` accepted.
pub const MIN_POLL_INTERVAL_MS: u64 = 250;
/// Largest `poll_interval_ms` accepted.
pub const MAX_POLL_INTERVAL_MS: u64 = 10_000;
/// Longest socket path (bytes): `sun_path` holds 108 bytes including the NUL.
pub const MAX_SOCKET_PATH_LEN: usize = 107;
/// Directory under `$XDG_RUNTIME_DIR` that holds the socket.
pub const SOCKET_DIR_NAME: &str = "soos-remote";
/// Socket file name.
pub const SOCKET_FILE_NAME: &str = "remote.sock";
/// Concurrent connections; further accepted streams are dropped at once.
pub const MAX_CONNECTIONS: usize = 16;
/// Concurrent tailnet `/api/events` streams; further ones get `503`. Funnel streams have
/// their own cap, `MAX_FUNNEL_SSE_STREAMS`, and never take one of these (review RWEB-01).
pub const MAX_SSE_STREAMS: usize = 4;
/// Largest request head (bytes); larger → `431`.
pub const MAX_REQUEST_HEAD_BYTES: usize = 8192;
/// Most request headers; more → `431`.
pub const MAX_HEADERS: usize = 32;
/// Longest request path without query (bytes); longer → `414`.
pub const MAX_PATH_LEN: usize = 256;
/// Deadline for a complete request head; exceeded → connection closed without response.
pub const REQUEST_HEAD_TIMEOUT_MS: u64 = 5000;
/// Deadline for writing a response or an SSE event; exceeded → connection dropped.
pub const RESPONSE_WRITE_TIMEOUT_MS: u64 = 2000;
/// Interval at which an open stream re-sends the newest reading.
pub const SSE_KEEPALIVE_MS: u64 = 15_000;
/// Longest stream lifetime (30 min); the browser reconnects.
pub const MAX_SSE_STREAM_MS: u64 = 1_800_000;
/// Minimum interval between two accepted lock requests of one caller (the tailnet, or one
/// Funnel web session); sooner → `429` (security review 2026-11-10, GitHub #607).
pub const MIN_LOCK_INTERVAL_MS: u64 = 2000;
/// The global soos kill switch, the same flag as `pam_soos.so` and `soos-daemon`: while any
/// entry exists here, remote unlock and the remote camera view are refused (GitHub #637).
pub const KILL_SWITCH_PATH: &str = "/etc/soos/disabled";
/// Bound of every logind method call.
pub const DBUS_CALL_TIMEOUT_MS: u64 = 500;
/// Bound of the system bus connection.
pub const DBUS_CONNECT_TIMEOUT_MS: u64 = 1000;
/// Most sessions `ListSessions` may return: logind's default `SessionsMax`, so another local
/// account cannot exceed it on a default system (GitHub #609; was 256).
pub const MAX_LISTED_SESSIONS: usize = 8192;
/// Most sessions of the own uid.
pub const MAX_OWN_SESSIONS: usize = 16;
/// Longest logind session id accepted.
pub const MAX_SESSION_ID_LEN: usize = 64;
/// Longest logind error name kept for logging (truncated on a char boundary).
pub const MAX_LOGIND_ERROR_LEN: usize = 256;
/// Pinned system bus address (never derived from the environment).
pub const SYSTEM_BUS_ADDRESS: &str = "unix:path=/run/dbus/system_bus_socket";
/// Bound of one whole snapshot (connect, list, every `GetAll`).
pub const SNAPSHOT_DEADLINE_MS: u64 = 1500;
/// Bound of one whole lock flow (snapshot plus `LockSession`).
pub const LOCK_FLOW_DEADLINE_MS: u64 = 2000;
/// Largest `allowed_hosts` list.
pub const MAX_ALLOWED_HOSTS: usize = 4;
/// Longest host name accepted (bytes).
pub const MAX_HOST_LEN: usize = 253;
/// Suffix every implicit allowed host must carry.
pub const TS_NET_SUFFIX: &str = ".ts.net";
/// Exit status for configuration and root-refusal errors (`EX_CONFIG`, not restarted).
pub const EXIT_CONFIG: u8 = 78;
/// Exit status for runtime failures (restarted by systemd).
pub const EXIT_RUNTIME: u8 = 1;
/// Identity header set by Tailscale Serve (lowercased name).
pub const IDENTITY_HEADER: &str = "tailscale-user-login";
/// CSRF action header required by `POST /api/lock` (lowercased name).
pub const ACTION_HEADER: &str = "x-soos-action";
/// Required value of [`ACTION_HEADER`] on `POST /api/lock`.
pub const ACTION_LOCK: &str = "lock";
/// Required value of [`ACTION_HEADER`] on `POST /api/unlock` (ADR 2026-10-06).
pub const ACTION_UNLOCK: &str = "unlock";
/// Minimum interval between two accepted unlock requests; sooner → `429`. Independent of
/// [`MIN_LOCK_INTERVAL_MS`].
pub const MIN_UNLOCK_INTERVAL_MS: u64 = 2000;
/// Bound of one whole unlock flow (snapshot plus `UnlockSession`).
pub const UNLOCK_FLOW_DEADLINE_MS: u64 = 2000;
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
// Tailscale Funnel access and in-house passkey authentication (ADR 2026-10-06 "Tailscale
// Funnel Access and In-House Passkey Authentication for `soos-remote`", architect spec
// `AI/architect_spec_remote_passkey_funnel.md` §3.1).
// ---------------------------------------------------------------------------------------

/// Funnel marker header set by `tailscaled` (lowercased name).
pub const FUNNEL_HEADER: &str = "tailscale-funnel-request";
/// The only accepted Funnel marker value.
pub const FUNNEL_HEADER_VALUE: &str = "?1";
/// `X-Forwarded-For` (lowercased name); read only by `identity::client_hint` (Funnel rate
/// buckets) and `self_origin::forwarded_source` (tailnet self-origin refusal, GitHub #601).
pub const FORWARDED_FOR_HEADER: &str = "x-forwarded-for";
/// Lifetime of the cached list of the host's own addresses (GitHub #601, review caveat
/// G201-01): an address added to an interface is refused at most this long after it appears.
pub const SELF_ADDRESS_CACHE_MS: u64 = 1000;
/// Most interface addresses accepted from one enumeration; more fails closed (GitHub #601).
pub const MAX_SELF_ADDRESSES: usize = 1024;
/// Largest request body on a body route.
pub const MAX_AUTH_BODY_BYTES: usize = 8192;
/// Most entries accepted in the registration `transports` field (WebAuthn defines six).
pub const MAX_TRANSPORT_FIELD_ENTRIES: usize = 8;
/// Longest accepted entry of the registration `transports` field, in bytes.
pub const MAX_TRANSPORT_NAME_BYTES: usize = 16;
/// Deadline for reading a body, from head completion.
pub const BODY_READ_TIMEOUT_MS: u64 = 5000;
/// Data chunks of a chunked body.
pub const MAX_BODY_CHUNKS: usize = 64;
/// Hex digits of one chunk-size line.
pub const MAX_CHUNK_SIZE_DIGITS: usize = 8;
/// Classified Funnel requests in flight.
pub const MAX_FUNNEL_CONNECTIONS: usize = 8;
/// Funnel requests in flight without a valid web session.
pub const MAX_ANONYMOUS_FUNNEL_CONNECTIONS: usize = 4;
/// Funnel requests in flight without a valid web session from one client hint, so that one
/// address never holds every anonymous slot (review RHTTP-01).
pub const MAX_ANONYMOUS_FUNNEL_CONNECTIONS_PER_HINT: usize = 2;
/// Concurrent anonymous body reads.
pub const MAX_ANONYMOUS_BODY_READS: usize = 2;
/// Concurrent anonymous body reads per client hint.
pub const MAX_ANONYMOUS_BODY_READS_PER_HINT: usize = 1;
/// Open SSE streams of Funnel session holders (a cap of their own, outside
/// `MAX_SSE_STREAMS`).
pub const MAX_FUNNEL_SSE_STREAMS: usize = 2;
/// Anonymous limiter buckets kept in memory.
pub const MAX_CLIENT_HINTS: usize = 64;
/// Pending anonymous Funnel login challenges.
pub const MAX_PENDING_ANONYMOUS_LOGIN_CHALLENGES: usize = 16;
/// Pending login challenges per client hint.
pub const MAX_LOGIN_CHALLENGES_PER_HINT: usize = 2;
/// Decoded `clientDataJSON` bound.
pub const MAX_CLIENT_DATA_JSON_BYTES: usize = 1024;
/// Decoded `attestationObject` bound.
pub const MAX_ATTESTATION_OBJECT_BYTES: usize = 2048;
/// Exact assertion `authenticatorData` length.
pub const ASSERTION_AUTH_DATA_LEN: usize = 37;
/// DER ECDSA signature bound.
pub const MAX_SIGNATURE_BYTES: usize = 72;
/// Credential id bound (WebAuthn L3 §6.5.1).
pub const MAX_CREDENTIAL_ID_BYTES: usize = 1023;
/// Exact user handle length.
pub const USER_HANDLE_BYTES: usize = 16;
/// Challenge length.
pub const CHALLENGE_BYTES: usize = 32;
/// Challenge lifetime.
pub const CHALLENGE_TTL_MS: u64 = 120_000;
/// `timeout` sent to the client.
pub const WEBAUTHN_TIMEOUT_MS: u64 = 120_000;
/// Pending challenges per authenticated pool (the Funnel unlock pool: per web session).
pub const MAX_PENDING_CHALLENGES: usize = 4;
/// Pending challenges of one tailnet unlock or camera-view pool, all callers together: each
/// allowed login holds at most `MAX_PENDING_CHALLENGES` of them (review PTSN-03, GitHub #584).
pub const MAX_PENDING_TAILNET_CHALLENGES: usize = MAX_PENDING_CHALLENGES * MAX_ALLOWED_LOGINS;
/// Stored passkeys.
pub const MAX_PASSKEYS: usize = 4;
/// Credential store file bound.
pub const MAX_CREDENTIAL_STORE_BYTES: usize = 16_384;
/// Default credential store file name (sibling of `remote.toml`).
pub const CREDENTIALS_FILE_NAME: &str = "remote-passkeys.json";
/// Explicit `credentials_path` bound.
pub const MAX_CREDENTIALS_PATH_LEN: usize = 4096;
/// Live web sessions.
pub const MAX_WEB_SESSIONS: usize = 4;
/// Web session idle lifetime.
pub const WEB_SESSION_IDLE_MS: u64 = 900_000;
/// Idle time after which a login with the same passkey may take over a session on a full
/// table (least recently used first; review XDOS-02).
pub const WEB_SESSION_EVICT_IDLE_MS: u64 = 60_000;
/// Pending Funnel unlock challenges in total (each web session holds at most
/// `MAX_PENDING_CHALLENGES` of them; review RWAN-01).
pub const MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES: usize = MAX_PENDING_CHALLENGES * MAX_WEB_SESSIONS;
/// Pending Funnel camera-view challenges in total (each web session holds at most
/// `MAX_PENDING_CHALLENGES` of them; review RWAN-01, GitHub #614).
pub const MAX_PENDING_FUNNEL_CAMERA_CHALLENGES: usize = MAX_PENDING_CHALLENGES * MAX_WEB_SESSIONS;
/// Web session absolute lifetime (also the cookie `Max-Age`).
pub const WEB_SESSION_ABSOLUTE_MS: u64 = 28_800_000;
/// Session token length.
pub const SESSION_TOKEN_BYTES: usize = 32;
/// Session cookie name.
pub const SESSION_COOKIE_NAME: &str = "__Host-soos_session";
/// Session cookie attributes (never a `Domain`).
pub const SESSION_COOKIE_ATTRIBUTES: &str = "Path=/; Secure; HttpOnly; SameSite=Strict";
/// Failed verifications per limiter key per window.
pub const MAX_AUTH_FAILURES: u32 = 5;
/// Failure window.
pub const AUTH_FAILURE_WINDOW_MS: u64 = 300_000;
/// Challenge issuances per limiter key per window.
pub const MAX_OPTIONS_PER_WINDOW: u32 = 10;
/// Options window.
pub const OPTIONS_WINDOW_MS: u64 = 60_000;
/// Enrollment code symbols.
pub const ENROLL_CODE_LEN: usize = 10;
/// Enrollment code alphabet (Crockford base32).
pub const ENROLL_CODE_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// Enrollment code lifetime (s).
pub const ENROLL_CODE_TTL_S: u64 = 300;
/// Wrong codes against one code file.
pub const MAX_ENROLL_CODE_ATTEMPTS: u32 = 3;
/// Enrollment code file name (socket directory).
pub const ENROLL_CODE_FILE_NAME: &str = "enroll-code";
/// Enrollment code file bound.
pub const MAX_ENROLL_CODE_FILE_BYTES: usize = 256;
/// Bounded store lock acquisition.
pub const STORE_LOCK_TIMEOUT_MS: u64 = 500;
/// The only accepted COSE algorithm (ES256).
pub const COSE_ALG_ES256: i64 = -7;
/// `rp.name`, `user.name` and `user.displayName`.
pub const RP_NAME: &str = "soos";
/// `X-Soos-Action` of `POST /api/auth/unlock/options`.
pub const ACTION_UNLOCK_OPTIONS: &str = "unlock-options";
/// `X-Soos-Action` of `POST /api/auth/login/options`.
pub const ACTION_LOGIN_OPTIONS: &str = "login-options";
/// `X-Soos-Action` of `POST /api/auth/login/verify`.
pub const ACTION_LOGIN: &str = "login";
/// `X-Soos-Action` of `POST /api/auth/logout`.
pub const ACTION_LOGOUT: &str = "logout";
/// `X-Soos-Action` of `POST /api/auth/register/options`.
pub const ACTION_REGISTER_OPTIONS: &str = "register-options";
/// `X-Soos-Action` of `POST /api/auth/register/verify`.
pub const ACTION_REGISTER: &str = "register";
// ---------------------------------------------------------------------------------------
// Android app binding (ADR 2026-12-11 "Android App as a Trusted Web Activity Shell With a
// One-QR Install", GitHub #735)
// ---------------------------------------------------------------------------------------

/// Longest accepted `[android] package` (bytes).
pub const MAX_ANDROID_PACKAGE_LEN: usize = 128;
/// `[android] sha256_cert_fingerprints` entries (current key and one rotation key).
pub const MAX_ANDROID_CERT_FINGERPRINTS: usize = 2;
/// Length of one `AA:BB:..` SHA-256 certificate digest (32 pairs, 31 colons).
pub const ANDROID_CERT_FINGERPRINT_LEN: usize = 95;
/// The only relation of the Digital Asset Links statement: the site vouches for the app, so
/// Chrome opens it as a full-screen Trusted Web Activity (no other delegation).
pub const ASSET_LINKS_RELATION: &str = "delegate_permission/common.handle_all_urls";
/// Upper bound of the generated `assetlinks.json` body.
pub const MAX_ASSET_LINKS_BYTES: usize = 1024;
/// Application id of the soos Android app (the built-in `[android] package`; ADR 2026-12-11
/// "Android App as a Trusted Web Activity Shell With a One-QR Install", GitHub #735).
pub const ANDROID_APP_PACKAGE: &str = "org.soos.remote";
/// SHA-256 of the owner's release signing certificate, the built-in
/// `[android] sha256_cert_fingerprints` entry (ADR 2026-12-11). Placeholder until PR 4 of
/// GitHub #735 sets the dedicated release key.
pub const BUILT_IN_ANDROID_CERT_FINGERPRINT: [u8; 32] = [0; 32];

/// Longest lingering close (ms) of a refused Funnel request or of a refusal before the
/// request is classified (head errors, `421`, classification `403`): class permits are
/// released before it, so a client keeping a refused socket open holds no slot for longer.
pub const FUNNEL_REFUSAL_LINGER_MS: u64 = 100;

// Compile-time relations of spec §3.1.
const _: () = assert!(WEBAUTHN_TIMEOUT_MS == CHALLENGE_TTL_MS);
const _: () = assert!(
    MAX_AUTH_BODY_BYTES
        >= 4 * MAX_ATTESTATION_OBJECT_BYTES / 3
            + 4 * MAX_CREDENTIAL_ID_BYTES / 3
            + 4 * MAX_CLIENT_DATA_JSON_BYTES / 3
            + 256
);
const _: () = assert!(
    MAX_AUTH_BODY_BYTES
        >= 4 * MAX_ATTESTATION_OBJECT_BYTES / 3
            + 4 * MAX_CREDENTIAL_ID_BYTES / 3
            + 4 * MAX_CLIENT_DATA_JSON_BYTES / 3
            + MAX_TRANSPORT_FIELD_ENTRIES * (MAX_TRANSPORT_NAME_BYTES + 3)
            + 256
);
const _: () = assert!(MAX_SSE_STREAMS < MAX_CONNECTIONS);
const _: () = assert!(MAX_ANONYMOUS_FUNNEL_CONNECTIONS < MAX_FUNNEL_CONNECTIONS);
const _: () = assert!(MAX_FUNNEL_CONNECTIONS < MAX_CONNECTIONS);
const _: () = assert!(MAX_CONNECTIONS - MAX_FUNNEL_CONNECTIONS >= 8);
const _: () = assert!(MAX_ANONYMOUS_BODY_READS < MAX_ANONYMOUS_FUNNEL_CONNECTIONS);
const _: () = assert!(MAX_ANONYMOUS_BODY_READS_PER_HINT <= MAX_ANONYMOUS_BODY_READS);
const _: () = assert!(MAX_ANONYMOUS_FUNNEL_CONNECTIONS_PER_HINT < MAX_ANONYMOUS_FUNNEL_CONNECTIONS);
const _: () =
    assert!(MAX_ANONYMOUS_BODY_READS_PER_HINT <= MAX_ANONYMOUS_FUNNEL_CONNECTIONS_PER_HINT);
const _: () = assert!(WEB_SESSION_EVICT_IDLE_MS < WEB_SESSION_IDLE_MS);
const _: () = assert!(MAX_FUNNEL_SSE_STREAMS < MAX_SSE_STREAMS);
const _: () = assert!(MAX_LOGIN_CHALLENGES_PER_HINT < MAX_PENDING_ANONYMOUS_LOGIN_CHALLENGES);
const _: () = assert!(FUNNEL_REFUSAL_LINGER_MS < RESPONSE_WRITE_TIMEOUT_MS);

// ---------------------------------------------------------------------------------------
// Failed-password alerts (ADR 2026-10-06 "Failed-Password Alerts in `soos-remote` From the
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
/// Bound of the journal access probe (ms); exceeded → `JournalError::ProbeTimeout`.
pub const JOURNAL_PROBE_TIMEOUT_MS: u64 = 2000;
/// First restart backoff of the journal follower (ms).
pub const JOURNAL_RESTART_MIN_MS: u64 = 1000;
/// Cap of the doubling restart backoff (ms).
pub const JOURNAL_RESTART_MAX_MS: u64 = 60_000;
/// A follower that ran at least this long resets the backoff to the minimum (ms).
pub const JOURNAL_STABLE_RUN_MS: u64 = 60_000;
/// Lines processed between two back-pressure pauses.
pub const JOURNAL_LINES_PER_BATCH: usize = 256;
/// Back-pressure pause after `JOURNAL_LINES_PER_BATCH` lines (ms).
pub const JOURNAL_BATCH_PAUSE_MS: u64 = 50;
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
/// At most one `alerts` SSE event per stream per this interval (ms).
pub const ALERT_EVENT_MIN_INTERVAL_MS: u64 = 1000;
/// Minimum interval between two acknowledgement requests that reach the rate gate (ms).
pub const MIN_ALERT_ACK_INTERVAL_MS: u64 = 1000;
/// Largest acknowledgement file accepted (bytes); larger → treated as invalid (marker 0).
pub const MAX_ALERTS_ACK_FILE_BYTES: usize = 256;
/// Acknowledgement file name (sibling of the credential store).
pub const ALERTS_ACK_FILE_NAME: &str = "remote-alerts.json";
/// Most `lock_screen_programs` entries.
pub const MAX_LOCK_SCREEN_PROGRAMS: usize = 4;
/// Interval between re-resolutions of `lock_screen_programs` inside a follower run (ms;
/// GitHub #743, spec `AI/architect_spec_intruder_alarm.md` §1a.3).
pub const LOCK_SCREEN_RERESOLVE_MS: u64 = 10_000;
/// Canonical targets remembered per configured lock-screen entry (the current one included).
pub const MAX_CANONICAL_HISTORY: usize = 3;
/// Upper bound of the trusted lock-screen list: raw entries plus their remembered targets.
pub const MAX_TRUSTED_LOCK_SCREEN_EXES: usize =
    MAX_LOCK_SCREEN_PROGRAMS * (1 + MAX_CANONICAL_HISTORY);
/// `X-Soos-Action` of `POST /api/alerts/ack`.
pub const ACTION_ALERTS_ACK: &str = "alerts-ack";
/// Header naming the per-start epoch of the acknowledged view (lowercased name).
pub const ALERTS_EPOCH_HEADER: &str = "x-soos-alerts-epoch";
/// Header naming the highest attempt seq of the acknowledged view (lowercased name).
pub const ALERTS_THROUGH_HEADER: &str = "x-soos-alerts-through";
/// Rendering of the epoch: exactly this many lowercase hex characters.
pub const ALERTS_EPOCH_HEX_LEN: usize = 16;
/// Most ASCII digits of the `through` header value.
pub const MAX_ALERTS_THROUGH_DIGITS: usize = 20;
/// Bytes of one read of the bounded journal line reader.
pub const JOURNAL_READ_CHUNK_BYTES: usize = 4096;
/// Idle tick of the follower: pending-check expiry with the wall clock and catch-up (ms).
pub const JOURNAL_IDLE_TICK_MS: u64 = 2000;
/// A follower whose newest read entry is more than this far behind the wall clock is
/// lagging: an `active` view returns to `starting` until a fresh entry at most half this old
/// is read, or an idle tick (ms; security review 2026-11-10 batch 13, GitHub #588).
pub const JOURNAL_LAG_MAX_MS: u64 = 60_000;
/// At most one acknowledgement-file write per this interval caused by a marker lowering
/// (ms); an acknowledgement writes at once.
pub const ALERTS_MARKER_FLUSH_MIN_INTERVAL_MS: u64 = 1000;

// Compile-time relations of the alerts spec §3.1.
const _: () = assert!(MAX_MESSAGE_BYTES * 4 <= MAX_JOURNAL_LINE_BYTES);
const _: () = assert!(JOURNAL_RESTART_MIN_MS < JOURNAL_RESTART_MAX_MS);
const _: () = assert!(PAIR_WINDOW_US < ALERT_COALESCE_WINDOW_US);
const _: () = assert!(ALERT_COALESCE_WINDOW_US < ANCHOR_WINDOW_US);
const _: () = assert!(MAX_CURSOR_LEN <= MAX_FIELD_BYTES);
const _: () = assert!(JOURNAL_IDLE_TICK_MS * 1000 == PAIR_WINDOW_US);
const _: () = assert!(JOURNAL_BATCH_PAUSE_MS < JOURNAL_IDLE_TICK_MS);
const _: () = assert!(JOURNAL_READ_CHUNK_BYTES <= MAX_JOURNAL_LINE_BYTES);
const _: () = assert!(ALERTS_EPOCH_HEX_LEN == 16);
const _: () = assert!(JOURNAL_LAG_MAX_MS > JOURNAL_IDLE_TICK_MS);
const _: () = assert!(JOURNAL_LAG_MAX_MS < PUSH_MAX_ATTEMPT_AGE_MS);

// ---------------------------------------------------------------------------------------
// Web Push (architect spec `AI/architect_spec_remote_web_push.md` §3.1).
// ---------------------------------------------------------------------------------------

/// Stored push subscriptions; a further distinct endpoint is refused, never evicted.
pub const MAX_PUSH_SUBSCRIPTIONS: usize = 4;
/// Largest push store file.
pub const MAX_PUSH_STORE_BYTES: usize = 16_384;
/// Push store file name (sibling of the credential store).
pub const PUSH_STORE_FILE_NAME: &str = "remote-push.json";
/// Largest subscribe or unsubscribe body.
pub const MAX_PUSH_SUBSCRIBE_BODY_BYTES: usize = 2048;
/// Largest notification payload (plaintext JSON).
pub const MAX_PUSH_PLAINTEXT_BYTES: usize = 1024;
/// RFC 8188 record size of the encrypted body.
pub const PUSH_RECORD_SIZE: u32 = 4096;
/// The first send after a quiet period waits this long.
pub const PUSH_COALESCE_MS: u64 = 3000;
/// Spacing between two alert notifications.
pub const PUSH_MIN_INTERVAL_MS: u64 = 30_000;
/// Alert notifications per rolling hour.
pub const PUSH_MAX_PER_HOUR: u32 = 20;
/// A live attempt older than this when recorded is not pushed.
pub const PUSH_MAX_ATTEMPT_AGE_MS: u64 = 300_000;
/// Delays of the retries of one subscription for one message.
pub const PUSH_RETRY_DELAYS_MS: [u64; 2] = [5_000, 30_000];
/// Interval at which a summary that exhausted its retries (the per-endpoint carry) is
/// re-sent without waiting for a new failed attempt (GitHub #603). Like the retries, these
/// re-sends are outside the scheduler's `PUSH_MAX_PER_HOUR` budget; they add at most four
/// deliveries per hour and endpoint, and only while a summary is undelivered.
pub const PUSH_CARRY_FLUSH_MS: u64 = 900_000;
/// `TTL` header of every notification.
pub const PUSH_TTL_S: u32 = 43_200;
/// `Topic` of alert summaries (an offline phone receives only the newest). ASCII letters and
/// digits only: `web.push.apple.com` answered `400 BadWebPushTopic` to a `-` (observed on the
/// owner's iPhone, 2026-10-06), although RFC 8030 allows the base64url alphabet.
pub const PUSH_TOPIC: &str = "soosalerts";
/// `Topic` of the test notification (never replaces an undelivered alert); same alphabet.
pub const PUSH_TEST_TOPIC: &str = "soostest";
/// `Urgency` of every notification.
pub const PUSH_URGENCY: soos_push_protocol::Urgency = soos_push_protocol::Urgency::High;
/// Gate of `POST /api/push/test`.
pub const PUSH_TEST_MIN_INTERVAL_MS: u64 = 10_000;
/// Shared gate of subscribe and unsubscribe.
pub const PUSH_ROUTE_MIN_INTERVAL_MS: u64 = 1000;
/// Bound of one whole exchange with the sender (connect, write, wait, read).
pub const PUSH_EXCHANGE_TIMEOUT_MS: u64 = 18_000;
/// Bound of the connection to the sender socket.
pub const PUSH_CONNECT_UNIX_TIMEOUT_MS: u64 = 1000;
/// VAPID JWT lifetime (`exp = now + 12 h`, below Apple's 24 h).
pub const VAPID_JWT_LIFETIME_S: u64 = 43_200;
/// A cached VAPID JWT is reused for at most this long.
pub const VAPID_JWT_REUSE_S: u64 = 3600;
/// Longest `vapid_subject`.
pub const MAX_VAPID_SUBJECT_LEN: usize = 256;
/// A Unix clock below this is implausible: no JWT, nothing sent.
pub const MIN_PLAUSIBLE_UNIX_S: u64 = 1_700_000_000;
/// `X-Soos-Action` of `POST /api/push/subscribe`.
pub const ACTION_PUSH_SUBSCRIBE: &str = "push-subscribe";
/// `X-Soos-Action` of `POST /api/push/unsubscribe`.
pub const ACTION_PUSH_UNSUBSCRIBE: &str = "push-unsubscribe";
/// `X-Soos-Action` of `POST /api/push/test`.
pub const ACTION_PUSH_TEST: &str = "push-test";

/// Byte equality usable in constant assertions.
const fn const_bytes_eq(a: &[u8], b: &[u8]) -> bool {
    match (a, b) {
        ([], []) => true,
        ([x, rest_a @ ..], [y, rest_b @ ..]) => *x == *y && const_bytes_eq(rest_a, rest_b),
        _ => false,
    }
}

const _: () = assert!(PUSH_COALESCE_MS < PUSH_MIN_INTERVAL_MS);
const _: () = assert!(PUSH_MAX_PER_HOUR as u64 * PUSH_MIN_INTERVAL_MS <= 3_600_000);
const _: () = assert!(MAX_PUSH_SUBSCRIBE_BODY_BYTES <= MAX_AUTH_BODY_BYTES);
const _: () =
    assert!(MAX_PUSH_PLAINTEXT_BYTES + 1 + 16 + 86 <= soos_push_protocol::MAX_PUSH_BODY_BYTES);
const _: () = assert!(PUSH_RECORD_SIZE as usize > MAX_PUSH_PLAINTEXT_BYTES + 17);
const _: () = assert!(
    PUSH_EXCHANGE_TIMEOUT_MS
        > PUSH_CONNECT_UNIX_TIMEOUT_MS
            + 3 * soos_push_protocol::PUSH_FRAME_IO_TIMEOUT_MS
            + soos_push_protocol::PUSH_SEND_TIMEOUT_MS
);
const _: () = assert!(!const_bytes_eq(
    PUSH_TOPIC.as_bytes(),
    PUSH_TEST_TOPIC.as_bytes()
));
const _: () = assert!(PUSH_TOPIC.len() <= soos_push_protocol::MAX_TOPIC_LEN);
const _: () = assert!(is_ascii_alphanumeric_topic(PUSH_TOPIC.as_bytes()));
const _: () = assert!(is_ascii_alphanumeric_topic(PUSH_TEST_TOPIC.as_bytes()));

/// Compile-time check that a `Topic` uses only ASCII letters and digits (Apple's push
/// service refused `-` with `400 BadWebPushTopic`; `_` is excluded as a precaution).
const fn is_ascii_alphanumeric_topic(bytes: &[u8]) -> bool {
    !bytes.is_empty() && all_ascii_alphanumeric(bytes)
}

/// Every byte is an ASCII letter or digit (an empty slice is `true`).
const fn all_ascii_alphanumeric(bytes: &[u8]) -> bool {
    match bytes {
        [] => true,
        [first, rest @ ..] => first.is_ascii_alphanumeric() && all_ascii_alphanumeric(rest),
    }
}

const _: () = assert!(PUSH_TEST_TOPIC.len() <= soos_push_protocol::MAX_TOPIC_LEN);
const _: () = assert!(VAPID_JWT_REUSE_S < VAPID_JWT_LIFETIME_S);
const _: () = assert!(PUSH_TTL_S <= soos_push_protocol::MAX_PUSH_TTL_S);
const _: () = assert!(MAX_PUSH_SUBSCRIPTIONS <= MAX_PASSKEYS);

// ---------------------------------------------------------------------------------------
// Live camera view (ADR 2026-10-07 "Live Camera View in `soos-remote` Through the Daemon
// Preview Channel", architect spec `AI/architect_spec_remote_live_camera.md` §3.2).
// ---------------------------------------------------------------------------------------

/// Global view slots.
pub const MAX_CAMERA_VIEWS: usize = 1;
/// Default `camera_max_view_s`.
pub const DEFAULT_CAMERA_MAX_VIEW_S: u32 = 120;
/// Smallest `camera_max_view_s`.
pub const MIN_CAMERA_MAX_VIEW_S: u32 = 10;
/// Largest `camera_max_view_s`.
pub const MAX_CAMERA_MAX_VIEW_S: u32 = 300;
/// Default `camera_fps`.
pub const DEFAULT_CAMERA_FPS: u32 = 5;
/// Smallest `camera_fps`.
pub const MIN_CAMERA_FPS: u32 = 1;
/// Largest `camera_fps`.
pub const MAX_CAMERA_FPS: u32 = 10;
/// `camera_width` of the full source size.
pub const CAMERA_FULL_WIDTH: u32 = 640;
/// `camera_width` of the 2x downscale.
pub const CAMERA_HALF_WIDTH: u32 = 320;
/// Default `camera_quality`.
pub const DEFAULT_CAMERA_QUALITY: u8 = 70;
/// Smallest `camera_quality`.
pub const MIN_CAMERA_QUALITY: u8 = 50;
/// Largest `camera_quality`.
pub const MAX_CAMERA_QUALITY: u8 = 85;
/// Smallest accepted source width and height.
pub const CAMERA_MIN_SOURCE_DIM: u32 = 16;
/// Largest accepted source width.
pub const CAMERA_MAX_SOURCE_WIDTH: u32 = 640;
/// Largest accepted source height.
pub const CAMERA_MAX_SOURCE_HEIGHT: u32 = 480;
/// Largest converted pixel buffer (640 x 480 x 3).
pub const CAMERA_MAX_SCRATCH_BYTES: usize = 921_600;
/// JPEG sink capacity; the sink never grows.
pub const MAX_CAMERA_JPEG_BYTES: usize = 524_288;
/// Stream token length (CSPRNG bytes).
pub const CAMERA_VIEW_TOKEN_BYTES: usize = 32;
/// Unpadded base64url length of the stream token.
pub const CAMERA_VIEW_TOKEN_B64_LEN: usize = 43;
/// Lifetime of a stream token (start → stream request).
pub const CAMERA_VIEW_TOKEN_TTL_MS: u64 = 10_000;
/// Stream request → first JPEG; exceeded → JSON error, no head.
pub const CAMERA_FIRST_FRAME_TIMEOUT_MS: u64 = 5_000;
/// No new frame sent for this long → the view ends.
pub const CAMERA_STALL_TIMEOUT_MS: u64 = 5_000;
/// Funnel web-session re-validation period during a view.
pub const CAMERA_SESSION_CHECK_MS: u64 = 5_000;
/// Consecutive geometry or encode failures that end a view.
pub const CAMERA_MAX_BAD_FRAMES: u32 = 10;
/// At most one `camera view refused` audit line per this interval.
pub const CAMERA_REFUSED_AUDIT_MIN_INTERVAL_MS: u64 = 5_000;
/// The daemon socket (never configurable).
pub const CAMERA_DAEMON_SOCKET_PATH: &str = "/run/soos/daemon.sock";
/// `Request.service` of the preview requests.
pub const CAMERA_DAEMON_SERVICE: &str = "soos-remote";
/// Bound of the daemon connect plus the peer-credential check.
pub const CAMERA_DAEMON_CONNECT_TIMEOUT_MS: u64 = 500;
/// Bound of one daemon exchange (write plus read).
///
/// Worst case of one `next_frame` (plan O2): the immediate retry after an idle-closed reused
/// connection gets only the remaining budget of the original attempt, so one exchange is
/// bounded by close wait + connect + this timeout.
pub const CAMERA_DAEMON_IO_TIMEOUT_MS: u64 = 3_000;
/// Proactive reconnect age (below the daemon default lifetime of 30 s).
pub const CAMERA_DAEMON_RECONNECT_AFTER_MS: u64 = 25_000;
/// Proactive reconnect request count (below the daemon default cap of 1024).
pub const CAMERA_DAEMON_MAX_REQUESTS_PER_CONNECTION: u32 = 1_000;
/// First back-off after an `Io`, `Protocol` or `Unavailable` failure.
pub const CAMERA_DAEMON_BACKOFF_MIN_MS: u64 = 200;
/// Cap of the doubling back-off.
pub const CAMERA_DAEMON_BACKOFF_MAX_MS: u64 = 2_000;
/// Back-off after a `RateLimited` reply (preview quota shared with `soos-gui`).
pub const CAMERA_RATE_LIMITED_BACKOFF_MS: u64 = 250;
/// After `shutdown(Write)` of a connection being replaced, wait at most this long for the
/// daemon's EOF before connecting the next one.
pub const CAMERA_DAEMON_CLOSE_WAIT_MS: u64 = 200;
/// Immediate retries on a fresh connection after an I/O failure of a reused connection
/// before any reply byte.
pub const CAMERA_DAEMON_IDLE_RETRIES: u32 = 1;
/// Multipart boundary of the stream.
pub const CAMERA_STREAM_BOUNDARY: &str = "soosframe";
/// `Content-Type` of the stream head: an opaque byte stream that the page parses itself, so
/// no browser network stack applies its own `multipart/x-mixed-replace` handling.
pub const CAMERA_STREAM_CONTENT_TYPE: &str = "application/octet-stream";
/// Bound of the whole lost-mode arm flow (connect plus exchange with the daemon, plus margin).
pub const LOST_MODE_FLOW_DEADLINE_MS: u64 =
    CAMERA_DAEMON_CONNECT_TIMEOUT_MS + CAMERA_DAEMON_IO_TIMEOUT_MS + 500;
/// `X-Soos-Action` of `POST /api/auth/lost-mode/options` (security review 2026-11-10, PPHY-02 /
/// GitHub #570).
pub const ACTION_LOST_MODE_OPTIONS: &str = "lost-mode-options";
/// `X-Soos-Action` of `POST /api/lost-mode`.
pub const ACTION_LOST_MODE: &str = "lost-mode";
/// `X-Soos-Action` of `POST /api/auth/camera/options`.
pub const ACTION_CAMERA_OPTIONS: &str = "camera-options";
/// `X-Soos-Action` of `POST /api/camera/start`.
pub const ACTION_CAMERA_VIEW: &str = "camera-view";
/// `X-Soos-Action` of `GET /api/camera/stream/<token>`.
pub const ACTION_CAMERA_STREAM: &str = "camera-stream";
/// `X-Soos-Action` of `POST /api/camera/stop`.
pub const ACTION_CAMERA_STOP: &str = "camera-stop";

// Find-my-PC ring (GitHub #678; spec `AI/architect_spec_remote_ring.md` section 4).
/// `X-Soos-Action` of `POST /api/auth/ring/options`.
pub const ACTION_RING_OPTIONS: &str = "ring-options";
/// `X-Soos-Action` of `POST /api/ring/start`.
pub const ACTION_RING_START: &str = "ring-start";
/// `X-Soos-Action` of `POST /api/ring/stop`.
pub const ACTION_RING_STOP: &str = "ring-stop";
/// Unlock edge poll of the ring watcher.
pub const RING_SESSION_CHECK_MS: u64 = 1_000;
/// Deadline of the ring restore awaited inside `serve` on shutdown.
pub const RING_RESTORE_DEADLINE_MS: u64 = 4_000;
/// Minimum interval between two `ring refused` audit lines.
pub const RING_REFUSED_AUDIT_MIN_INTERVAL_MS: u64 = 5_000;
/// Pending Funnel ring challenges across all web sessions (own pool, same size as unlock).
pub const MAX_PENDING_FUNNEL_RING_CHALLENGES: usize = MAX_PENDING_CHALLENGES * MAX_WEB_SESSIONS;

// Intruder alarm phone routes (GitHub #743; spec `AI/architect_spec_intruder_alarm.md` §1c.1).
/// `X-Soos-Action` of `POST /api/intruder-alarm/arm`.
pub const ACTION_INTRUDER_ARM: &str = "intruder-arm";
/// `X-Soos-Action` of `POST /api/auth/intruder-alarm/disarm/options`.
pub const ACTION_INTRUDER_DISARM_OPTIONS: &str = "intruder-disarm-options";
/// `X-Soos-Action` of `POST /api/intruder-alarm/disarm`.
pub const ACTION_INTRUDER_DISARM: &str = "intruder-disarm";
/// Pending Funnel intruder-disarm challenges across all web sessions (own pool).
pub const MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES: usize = MAX_PENDING_CHALLENGES * MAX_WEB_SESSIONS;

// Compile-time relations of the live camera spec §3.2.
const _: () = assert!(MAX_SSE_STREAMS + MAX_CAMERA_VIEWS < MAX_CONNECTIONS);
const _: () =
    assert!(MAX_SSE_STREAMS + MAX_FUNNEL_SSE_STREAMS + MAX_CAMERA_VIEWS < MAX_CONNECTIONS);
const _: () = assert!(MAX_FUNNEL_SSE_STREAMS + MAX_CAMERA_VIEWS < MAX_FUNNEL_CONNECTIONS);
const _: () = assert!(
    MIN_CAMERA_MAX_VIEW_S <= DEFAULT_CAMERA_MAX_VIEW_S
        && DEFAULT_CAMERA_MAX_VIEW_S <= MAX_CAMERA_MAX_VIEW_S
);
const _: () = assert!(MIN_CAMERA_FPS <= DEFAULT_CAMERA_FPS && DEFAULT_CAMERA_FPS <= MAX_CAMERA_FPS);
const _: () = assert!(
    MIN_CAMERA_QUALITY <= DEFAULT_CAMERA_QUALITY && DEFAULT_CAMERA_QUALITY <= MAX_CAMERA_QUALITY
);
const _: () = assert!(
    CAMERA_MAX_SCRATCH_BYTES == (CAMERA_MAX_SOURCE_WIDTH * CAMERA_MAX_SOURCE_HEIGHT * 3) as usize
);
const _: () =
    assert!(CAMERA_MAX_SCRATCH_BYTES + 1024 <= soos_protocol::types::MAX_PREVIEW_MESSAGE_SIZE);
const _: () = assert!(
    CAMERA_HALF_WIDTH * 2 == CAMERA_FULL_WIDTH && CAMERA_FULL_WIDTH == CAMERA_MAX_SOURCE_WIDTH
);
const _: () = assert!(CAMERA_VIEW_TOKEN_B64_LEN == (CAMERA_VIEW_TOKEN_BYTES * 4).div_ceil(3));
// Daemon defaults `max_connection_lifetime_ms` (30 000) and `max_requests_per_connection`
// (1024); soos-remote must not depend on soos-daemon.
const _: () = assert!(CAMERA_DAEMON_RECONNECT_AFTER_MS < 30_000);
const _: () = assert!(CAMERA_DAEMON_MAX_REQUESTS_PER_CONNECTION < 1024);
const _: () = assert!(CAMERA_DAEMON_BACKOFF_MIN_MS < CAMERA_DAEMON_BACKOFF_MAX_MS);
const _: () = assert!(CAMERA_DAEMON_BACKOFF_MAX_MS < CAMERA_STALL_TIMEOUT_MS);
// The first-frame phase is bounded as a whole by CAMERA_FIRST_FRAME_TIMEOUT_MS; one
// `next_frame` (close wait + connect + remaining IO budget, plan O2) fits inside it.
const _: () = assert!(CAMERA_DAEMON_IO_TIMEOUT_MS < CAMERA_FIRST_FRAME_TIMEOUT_MS);
const _: () = assert!(
    CAMERA_DAEMON_CLOSE_WAIT_MS + CAMERA_DAEMON_CONNECT_TIMEOUT_MS + CAMERA_DAEMON_IO_TIMEOUT_MS
        < CAMERA_FIRST_FRAME_TIMEOUT_MS
);
const _: () = assert!(CAMERA_DAEMON_SERVICE.len() <= soos_protocol::types::MAX_SERVICE_LEN);
const _: () = assert!(CAMERA_FULL_WIDTH as usize * 2 <= u16::MAX as usize);
const _: () = assert!(CAMERA_DAEMON_CLOSE_WAIT_MS < CAMERA_DAEMON_CONNECT_TIMEOUT_MS);
const _: () = assert!(CAMERA_DAEMON_IDLE_RETRIES == 1);

// ---------------------------------------------------------------------------------------
// Battery level (ADR 2026-10-07 "Live Battery Level in `soos-remote`", architect spec
// `AI/architect_spec_remote_battery.md` §3).
// ---------------------------------------------------------------------------------------

/// Production power-supply class directory (the only `/sys` literal of the crate).
pub const POWER_SUPPLY_ROOT: &str = "/sys/class/power_supply";
/// Most directory entries examined under the root; one more → `BatteryState::Unavailable`.
pub const MAX_POWER_SUPPLIES: usize = 64;
/// Most included system batteries; one more → `BatteryState::Unavailable`.
pub const MAX_BATTERIES: usize = 8;
/// Longest accepted entry name (bytes); longer → entry skipped.
pub const MAX_POWER_SUPPLY_NAME_LEN: usize = 64;
/// Largest attribute value read (bytes, trailing newline included); larger → malformed.
pub const MAX_SYSFS_VALUE_BYTES: usize = 32;
/// Most ASCII digits of an energy/charge value (µWh/µAh); more → malformed.
pub const MAX_SYSFS_MICRO_DIGITS: usize = 19;
/// Bound of one whole sysfs read on the blocking pool (ms); exceeded → `Unavailable`.
pub const BATTERY_READ_TIMEOUT_MS: u64 = 500;
/// Sampler period while at least one stream is open, and the cache lifetime (ms).
pub const BATTERY_SAMPLE_INTERVAL_MS: u64 = 5000;
/// Longest wait for blocking-pool tasks when the service runtime shuts down (ms); a read stuck
/// in a hung driver is abandoned after it (`main.rs::run_service`, B-13).
pub const RUNTIME_SHUTDOWN_TIMEOUT_MS: u64 = 1000;

const _: () = assert!(BATTERY_READ_TIMEOUT_MS < BATTERY_SAMPLE_INTERVAL_MS);
const _: () = assert!(BATTERY_SAMPLE_INTERVAL_MS < SSE_KEEPALIVE_MS);
const _: () = assert!(MAX_BATTERIES <= MAX_POWER_SUPPLIES);
// Any value of at most `MAX_SYSFS_MICRO_DIGITS` digits fits a `u64`.
const _: () = assert!(MAX_SYSFS_MICRO_DIGITS < 20);
const _: () = assert!(BATTERY_READ_TIMEOUT_MS < RUNTIME_SHUTDOWN_TIMEOUT_MS);

// ---------------------------------------------------------------------------------------
// Offline history and back-online push (ADR 2026-10-13 "Offline History and Back-Online Push
// Notifications in `soos-remote`", architect spec `AI/architect_spec_remote_offline_alerts.md`
// §3, §15, §16).
// ---------------------------------------------------------------------------------------

/// Offline history file name (sibling of the credential store).
pub const NETWORK_STORE_FILE_NAME: &str = "remote-network.json";
/// Largest offline history file; larger → `store_failed`.
pub const MAX_NETWORK_STORE_BYTES: usize = 8192;
/// Recorded intervals kept; the oldest is evicted.
pub const MAX_OFFLINE_INTERVALS: usize = 32;
/// Period of the offline watcher (clock samples and NetworkManager reads).
pub const OFFLINE_TICK_MS: u64 = 5000;
/// Shortest recorded interval, also the smallest suspend recorded as `sleep`.
pub const OFFLINE_MIN_INTERVAL_MS: u64 = 30_000;
/// At most one unchanged-history write (`last_alive_unix_ms`) per this interval.
pub const OFFLINE_HEARTBEAT_MS: u64 = 60_000;
/// Bound of one whole NetworkManager observation (connect included).
pub const NETWORK_READ_DEADLINE_MS: u64 = 3000;
/// Bound of the logind `PreparingForShutdown` read of the stop step (connect included).
pub const OFFLINE_SHUTDOWN_READ_MS: u64 = 1500;
/// Bound of the whole stop step (shutdown read plus the marker write).
pub const OFFLINE_STOP_DEADLINE_MS: u64 = 3000;
/// Consecutive `unknown` steps after which a held back-online notice is released (hosts
/// without a readable NetworkManager).
pub const OFFLINE_UNMONITORED_RELEASE_TICKS: u32 = 12;
/// Delays of the retries of one back-online notice for one subscription.
pub const OFFLINE_RETRY_DELAYS_MS: [u64; 4] = [5_000, 30_000, 120_000, 600_000];
/// `Topic` of a back-online notice (never replaces an undelivered alert); ASCII letters and
/// digits only.
pub const PUSH_OFFLINE_TOPIC: &str = "soosonline";

const _: () = assert!(NETWORK_READ_DEADLINE_MS < OFFLINE_TICK_MS);
const _: () = assert!(OFFLINE_TICK_MS < OFFLINE_MIN_INTERVAL_MS);
const _: () = assert!(OFFLINE_TICK_MS <= OFFLINE_HEARTBEAT_MS);
const _: () =
    assert!(DBUS_CONNECT_TIMEOUT_MS + 4 * DBUS_CALL_TIMEOUT_MS <= NETWORK_READ_DEADLINE_MS);
const _: () = assert!(DBUS_CONNECT_TIMEOUT_MS + DBUS_CALL_TIMEOUT_MS <= OFFLINE_SHUTDOWN_READ_MS);
const _: () = assert!(OFFLINE_SHUTDOWN_READ_MS + STORE_LOCK_TIMEOUT_MS < OFFLINE_STOP_DEADLINE_MS);
// 192 bytes bound one serialized interval with four 20-digit numbers.
const _: () = assert!(MAX_OFFLINE_INTERVALS * 192 + 256 <= MAX_NETWORK_STORE_BYTES);
const _: () = assert!(PUSH_OFFLINE_TOPIC.len() <= soos_push_protocol::MAX_TOPIC_LEN);
const _: () = assert!(is_ascii_alphanumeric_topic(PUSH_OFFLINE_TOPIC.as_bytes()));
const _: () = assert!(!const_bytes_eq(
    PUSH_OFFLINE_TOPIC.as_bytes(),
    PUSH_TOPIC.as_bytes()
));
const _: () = assert!(!const_bytes_eq(
    PUSH_OFFLINE_TOPIC.as_bytes(),
    PUSH_TEST_TOPIC.as_bytes()
));

// ---------------------------------------------------------------------------------------
// Passkey visibility (security review 2026-11-10 batch 1, GitHub #478; ADR 2026-11-20
// "Passkey-Set Notices, Funnel Unlock Notices and Attributed Audit Lines in `soos-remote`")
// ---------------------------------------------------------------------------------------

/// The fixed log filter directive of the service (never read from `RUST_LOG`).
pub const SERVICE_LOG_DIRECTIVE: &str = "info";
/// Baseline of the last passkey set seen by the service (sibling of the credential store).
pub const PASSKEY_BASELINE_FILE_NAME: &str = "remote-passkeys-seen.json";
/// Largest passkey baseline file.
pub const MAX_PASSKEY_BASELINE_BYTES: usize = 1024;
/// `Topic` of an activity notice (passkey set changed, Funnel unlock); ASCII letters only.
pub const PUSH_ACTIVITY_TOPIC: &str = "soosactivity";
/// Shortest spacing between two activity notices (notices noted in between are merged).
pub const ACTIVITY_PUSH_MIN_INTERVAL_MS: u64 = 60_000;
/// At most one `remote unlock refused` audit line per this interval.
pub const UNLOCK_REFUSED_AUDIT_MIN_INTERVAL_MS: u64 = 5_000;

// One digest line of 64 hex digits plus quotes and a comma per passkey, plus the frame.
const _: () = assert!(MAX_PASSKEYS * 67 + 64 <= MAX_PASSKEY_BASELINE_BYTES);
const _: () = assert!(PUSH_ACTIVITY_TOPIC.len() <= soos_push_protocol::MAX_TOPIC_LEN);
const _: () = assert!(is_ascii_alphanumeric_topic(PUSH_ACTIVITY_TOPIC.as_bytes()));
const _: () = assert!(!const_bytes_eq(
    PUSH_ACTIVITY_TOPIC.as_bytes(),
    PUSH_TOPIC.as_bytes()
));
const _: () = assert!(!const_bytes_eq(
    PUSH_ACTIVITY_TOPIC.as_bytes(),
    PUSH_TEST_TOPIC.as_bytes()
));
const _: () = assert!(!const_bytes_eq(
    PUSH_ACTIVITY_TOPIC.as_bytes(),
    PUSH_OFFLINE_TOPIC.as_bytes()
));

// Intruder alarm (GitHub #743; spec `AI/architect_spec_intruder_alarm.md` §1b.2).
/// Engine tick: also the state-file and logind poll.
pub const INTRUDER_TICK_MS: u64 = 1_000;
/// Minimum interval between two rate-gated intruder audit lines.
pub const INTRUDER_REFUSED_AUDIT_MIN_INTERVAL_MS: u64 = 5_000;
/// Bound of the lock-screen attempt channel of the engine.
pub const INTRUDER_ATTEMPT_CHANNEL: usize = 32;
/// Delay before the engine runs again after a panic.
pub const INTRUDER_ENGINE_RESTART_MS: u64 = 1_000;
/// Engine panics within [`ENGINE_PANIC_WINDOW_MS`] after which it is not restarted (R7).
pub const ENGINE_PANIC_LIMIT: usize = 5;
/// Window of [`ENGINE_PANIC_LIMIT`] (R7).
pub const ENGINE_PANIC_WINDOW_MS: u64 = 60_000;
/// `GET|HEAD` status route of the intruder alarm.
pub const INTRUDER_PATH: &str = "/api/intruder-alarm";
/// Wait of a phone route for the engine's transition lock (R4b-2): one logind read, one
/// `stop_and_wait` and one real ring start fit in it.
pub const INTRUDER_ROUTE_LOCK_WAIT_MS: u64 = 11_000;

const _: () = assert!(
    soos_intruder::ALARM_VOLUME_PERCENT >= soos_ring::MIN_VOLUME_PERCENT
        && soos_intruder::ALARM_VOLUME_PERCENT <= soos_ring::MAX_VOLUME_PERCENT
);
const _: () = assert!(
    soos_intruder::ALARM_DURATION_S >= soos_ring::MIN_DURATION_S
        && soos_intruder::ALARM_DURATION_S <= soos_ring::MAX_DURATION_S
);
