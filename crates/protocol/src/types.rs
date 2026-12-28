//! IPC Protocol v1 Types for communication between the PAM module and the soos daemon.
//!
//! All types are strictly bounded in size and validated upon construction.
//! The `request_id` is a 256-bit (32-byte) cryptographic random identifier
//! that binds a request to its response and prevents logical replay attacks.

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Protocol Constants
// ---------------------------------------------------------------------------

/// Current wire protocol version.
pub const CURRENT_VERSION: u8 = 1;

/// Maximum serialized message size in bytes for standard PAM auth/status payloads.
/// Any message exceeding this size is rejected BEFORE deserialization.
pub const MAX_MESSAGE_SIZE: usize = 4096;

/// Maximum serialized message size for video preview frames (2 MiB).
pub const MAX_PREVIEW_MESSAGE_SIZE: usize = 2 * 1024 * 1024;

/// Preview wire format code of [`PreviewResponse::format`]: packed RGB, 3 bytes per pixel
/// (ADR 2026-09-29, 2026-10-07).
pub const PREVIEW_FORMAT_RGB24: u8 = 0;

/// Preview wire format code: 8-bit luma, 1 byte per pixel.
pub const PREVIEW_FORMAT_GREY: u8 = 1;

/// Preview wire format code: packed `Y0 U Y1 V`, 2 bytes per pixel.
pub const PREVIEW_FORMAT_YUYV: u8 = 2;

/// Preview wire format code: NV12 (never decoded by `soos-remote`).
pub const PREVIEW_FORMAT_NV12: u8 = 3;

/// Preview wire format code: MJPEG (never decoded by `soos-remote`).
pub const PREVIEW_FORMAT_MJPEG: u8 = 4;

/// Explicit empty preview (no frame ready, or not convertible).
pub const PREVIEW_FORMAT_EMPTY: u8 = 255;

/// Length of the `request_id` in bytes (256 bits).
pub const REQUEST_ID_LEN: usize = 32;

/// Maximum allowable length of a PAM service name in bytes.
pub const MAX_SERVICE_LEN: usize = 64;

// ---------------------------------------------------------------------------
// Request Types
// ---------------------------------------------------------------------------

/// Unique identifier for an authentication request.
/// Generated via `getrandom`, never reused, and bound to the response.
pub type RequestId = [u8; REQUEST_ID_LEN];

/// Request kind sent by PAM or diagnostic tools to the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum RequestKind {
    /// Facial authentication verification request.
    Auth = 0,
    /// Non-biometric status diagnostic query.
    Status = 1,
    /// Live video camera preview frame request for GUI diagnostics.
    PreviewFrame = 2,
    /// Read-only lock-screen scan state of `uid_hint` (GitHub #380, ADR 2026-10-13
    /// "Read-Only Lock-Screen State Channel"); answered with a [`LockStateResponse`].
    LockState = 3,
    /// Arm lost mode: the daemon stops answering face `Auth` and presence stops unlocking
    /// until an administrator clears the latch (security review 2026-11-10, PPHY-02 /
    /// GitHub #570). `uid_hint` carries the declared UID the caller arms it for; the
    /// daemon only accepts it from root or from a peer declaring its own UID. A daemon
    /// older than this change rejects it as a malformed request (fail closed).
    LostMode = 4,
    /// May the companion (`soos-remote`) unlock the session of `uid_hint` remotely (GitHub
    /// #817, owner decision of 2026-12-19)? Read-only: the daemon answers from `[hwkey] mode`,
    /// `Allow`/`PolicyRefused` when the mode permits it and `Deny`/`PolicyRefused` when the
    /// mode requires the security key. Same `SO_PEERCRED` rule as `Auth`. A daemon older than
    /// this change rejects it as a malformed request, which the companion treats as a refusal
    /// (fail closed). Since GitHub #684 (owner decision of 2026-12-23), with
    /// `[proximity] tap_unlock` on, a permit is also recorded as an unlock attempt and the
    /// answers of [`RequestKind::RemoteUnlockGate`] (`Deny`/`RateLimited`,
    /// `Unavailable`/`RateLimited`) may come back; off, it is read-only as above.
    RemoteUnlockPermit = 5,
    /// [`RequestKind::LockState`] with the face-in-view bit of the opt-in lock-screen eyes
    /// (GitHub #840, owner decisions of 2026-12-20): served by the same read path, readers and
    /// quota, answered with a [`LockStateFaceResponse`]. A daemon older than this change fails
    /// to decode it and closes the connection; the bridge then asks with `LockState` (no
    /// signal).
    LockStateFace = 6,
    /// The newest accepted proximity tap unlocks of `uid_hint` (GitHub #684, ADR 2026-12-19
    /// "Proximity Tap Unlock: Signed Challenge From the Paired Phone" item (15)): `soos-remote`
    /// polls it to send the activity notice. Read-only, same `SO_PEERCRED` rule as `Auth`,
    /// answered with a [`TapUnlockNoticeResponse`], or with a refusal [`Response`] (`Deny` /
    /// `PolicyRefused`) when `[proximity] tap_unlock` is off. A daemon older than this change
    /// fails to decode it and closes the connection; the companion then asks less often.
    TapUnlockNotice = 7,
    /// [`RequestKind::RemoteUnlockPermit`] with the rate limit shared by the proximity tap
    /// unlock and the remote unlock (GitHub #684, owner decision of 2026-12-23, option A; ADR
    /// 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired Phone" item (16)):
    /// `soos-remote` asks with it right before `UnlockSession`. Same `SO_PEERCRED` rule as
    /// `Auth`; answered with a [`Response`]: `Allow`/`PolicyRefused` (permitted, and recorded as
    /// an unlock attempt of `uid_hint`), `Deny`/`PolicyRefused` (the security key mode requires
    /// the key), `Deny`/`RateLimited` (an unlock attempt of `uid_hint` on either path less than
    /// 2 s ago) or `Unavailable`/`RateLimited` (the tap path of `uid_hint` is locked out). With
    /// `[proximity] tap_unlock` off it answers exactly like `RemoteUnlockPermit`. A daemon older
    /// than this change fails to decode it and closes the connection; the companion then asks
    /// with `RemoteUnlockPermit`.
    RemoteUnlockGate = 8,
    /// Should the lock screen of `uid_hint` show the lost-mode sign (GitHub #908, owner decision
    /// 4 of 2026-12-23: discreet by default)? Read-only, same `SO_PEERCRED` rule as `Auth`,
    /// answered with a [`LostModeSignResponse`]: `show` is true only while the lost-mode latch
    /// is armed **and** the administrator turned the sign on (`[lost_mode] lock_screen_sign`),
    /// and the owner-defined contact line is sent only then. A daemon older than this change
    /// fails to decode it and closes the connection: the lock screen shows nothing.
    LostModeSign = 9,
    /// How did soos last open the session of `uid_hint` (GitHub #921, ADR 2026-12-26 "Last Way of
    /// Opening, Kept in the Memory of the Daemon")? Read-only, same `SO_PEERCRED` rule as `Auth`,
    /// answered with a [`LastUnlockResponse`]. The answer is information for the owner's phone,
    /// never an authorization. A daemon older than this change fails to decode it and closes the
    /// connection: the method stays unknown.
    LastUnlock = 10,
}

/// Telemetry event notified by the PAM module to the daemon (best-effort).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum EventKind {
    /// Password authentication attempt failed.
    /// Potentially triggers anti-intrusion evidence capture (opt-in).
    PasswordFailed = 0,
    /// A non-face credential was accepted for `uid` (sent by the PAM module's `pam_sm_setcred`
    /// when the same PAM transaction asked soos for `uid` and got no `Allow`, GitHub #925, #926).
    ///
    /// Resets the escalating face back-off of `uid` (GitHub #507, owner ruling of
    /// 2026-12-03). The daemon honours it **only from a root peer** (`SO_PEERCRED` UID 0): a
    /// reset any peer can send is forgeable (caveat `G202-01`). A daemon older than this
    /// change fails to decode it and drops the connection, which only keeps face refused
    /// (fail closed).
    PasswordSucceeded = 1,
}

/// Authentication request payload sent by the PAM module.
///
/// `uid_hint` names the user whose face is verified. For an unprivileged peer the daemon
/// requires `SO_PEERCRED` UID == `uid_hint`; for a root peer (`su`, `sudo`, polkit helper,
/// display manager) it is the authoritative target UID, bounded only by the local session
/// binding. A PAM client must therefore send the UID of `PAM_USER` and never a stand-in
/// such as the caller's real UID (GitHub #300).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    /// Protocol version.
    pub version: u8,
    /// Request operation type.
    pub kind: RequestKind,
    /// Unique 256-bit cryptographic nonce (`getrandom`).
    pub request_id: RequestId,
    /// Target UID: must equal the `SO_PEERCRED` UID of an unprivileged peer; the
    /// authoritative target UID of a root peer (see the type documentation).
    pub uid_hint: u32,
    /// PAM service name (e.g. "gdm", "sudo", "login"). Bounded to 64 bytes.
    pub service: String,
    /// Absolute monotonic deadline in nanoseconds. Exceeding this deadline
    /// forces the daemon to return `Unavailable` immediately.
    pub deadline_monotonic_ns: u64,
}

/// Telemetry event notification following standard authentication failure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// Protocol version.
    pub version: u8,
    /// Event notification kind.
    pub kind: EventKind,
    /// Associated facial authentication request ID, if applicable.
    pub request_id: Option<RequestId>,
    /// Target POSIX user ID whose authentication failed, if known.
    pub uid: Option<u32>,
    /// PAM service name.
    pub service: String,
    /// Monotonic timestamp in nanoseconds.
    pub timestamp_monotonic_ns: u64,
}

impl zeroize::Zeroize for Request {
    fn zeroize(&mut self) {
        self.version.zeroize();
        self.kind = RequestKind::Auth;
        self.request_id.zeroize();
        self.uid_hint.zeroize();
        self.service.zeroize();
        self.deadline_monotonic_ns.zeroize();
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.zeroize();
    }
}

impl zeroize::Zeroize for Event {
    fn zeroize(&mut self) {
        self.version.zeroize();
        self.kind = EventKind::PasswordFailed;
        if let Some(ref mut rid) = self.request_id {
            rid.zeroize();
        }
        if let Some(ref mut uid) = self.uid {
            uid.zeroize();
        }
        self.service.zeroize();
        self.timestamp_monotonic_ns.zeroize();
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.zeroize();
    }
}

// ---------------------------------------------------------------------------
// Response Types
// ---------------------------------------------------------------------------

/// Verdict returned by the daemon following facial analysis.
///
/// `Deny` and `Unavailable` are intentionally indistinguishable to the PAM module
/// (both lead to `PAM_IGNORE`). The daemon separates them for internal observability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum Verdict {
    /// Single face matched, PAD validated, score >= threshold, valid context.
    Allow = 0,
    /// No face, multiple faces, low similarity score, or failed PAD anti-spoof.
    Deny = 1,
    /// Camera/model/socket offline, timeout expired, or internal error.
    Unavailable = 2,
    /// Malformed request, mismatched UID, or rate-limit reached.
    ProtocolError = 3,
}

/// Detailed classification category for internal daemon observability.
/// Must NEVER be exposed to unprivileged users or leaked into user logs: the daemon sends
/// the PAD-versus-match distinction (`PadFailed`) to root peers only and every other peer
/// receives it as `ScoreBelowThreshold` (GitHub #573, `ReasonDisclosure`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum ReasonClass {
    /// Facial authentication succeeded.
    FaceMatch = 0,
    /// No face detected in frame.
    NoFace = 1,
    /// Multiple faces detected in frame.
    MultipleFaces = 2,
    /// Similarity score below acceptance threshold.
    ScoreBelowThreshold = 3,
    /// Presentation Attack Detection (PAD) rejected spoof attempt.
    PadFailed = 4,
    /// Camera hardware unavailable or uninitialized.
    CameraUnavailable = 5,
    /// ONNX model session not loaded or corrupted.
    ModelUnavailable = 6,
    /// Frame exceeds freshness budget (> 150ms).
    StaleFrame = 7,
    /// Execution deadline exceeded.
    Timeout = 8,
    /// Rate limit reached for requested UID.
    RateLimited = 9,
    /// Declared UID does not match kernel `SO_PEERCRED`.
    UidMismatch = 10,
    /// Malformed payload or unsupported protocol version.
    MalformedRequest = 11,
    /// Unclassified internal server error.
    InternalError = 12,
    /// Refused by an administrative policy, not by the biometric pipeline: lost mode is
    /// armed, the account's password is locked, or face is not permitted for a
    /// privilege-granting service (security review 2026-11-10, GitHub #512/#570/#579).
    PolicyRefused = 13,
}

/// Daemon response sent to the PAM module.
///
/// Single-use: bound to the fresh 256-bit `request_id` of one connection, which the PAM
/// module checks bit-for-bit; that binding (plus the client deadline) is the replay
/// protection (GitHub #219). Since GitHub #287 the PAM module also rejects a response
/// whose `CLOCK_MONOTONIC` stamps are unset, inconsistent, future-dated or expired
/// ([`Response::check_freshness`]); that is a staleness guard, not the replay defence.
/// Never cached by the PAM module.
///
/// Manually implements `Zeroize` because enums `Verdict` and `ReasonClass`
/// do not support automatic derive. On drop, sensitive fields are zeroed out
/// and enums are reset to safe non-authorizing values (`Deny` / `InternalError`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Response {
    /// Protocol version.
    pub version: u8,
    /// Identifier matching the original authentication request.
    pub request_id: RequestId,
    /// Authentication verdict rendered by daemon.
    pub verdict: Verdict,
    /// Internal reason classification for daemon observability.
    pub reason_class: ReasonClass,
    /// Monotonic issuance timestamp (nanoseconds).
    pub issued_monotonic_ns: u64,
    /// Monotonic expiry (nanoseconds, 2 s after issuance); enforced by the PAM client.
    pub expires_monotonic_ns: u64,
}

impl zeroize::Zeroize for Response {
    fn zeroize(&mut self) {
        self.version.zeroize();
        self.request_id.zeroize();
        // Zero-field enums cannot be binary zeroized; reset to safe fallback defaults
        // ensuring an erased response can never be misconstrued as authorized.
        self.verdict = Verdict::Deny;
        self.reason_class = ReasonClass::InternalError;
        self.issued_monotonic_ns.zeroize();
        self.expires_monotonic_ns.zeroize();
    }
}

impl Drop for Response {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.zeroize();
    }
}

/// Non-biometric health and readiness status response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Component readiness booleans are atomic snapshot flags representing daemon state"
)]
pub struct StatusResponse {
    /// Protocol version.
    pub version: u8,
    /// Whether the Unix domain socket is bound and accepting connections.
    pub socket_ready: bool,
    /// Whether the camera device is initialized and capturing frames.
    pub camera_ready: bool,
    /// Whether all local ONNX models have been verified against manifest checksums.
    pub models_verified: bool,
    /// Aggregated overall health (all components must be ready).
    pub is_healthy: bool,
    /// Daemon process ID.
    pub pid: u32,
    /// Daemon uptime in seconds.
    pub uptime_secs: u64,
    /// Whether `mlockall` pinned the daemon address space into RAM (swap protection,
    /// GitHub #201). `false` means biometric material may be paged out to swap.
    pub memory_locked: bool,
}

/// Video preview frame response returned by the daemon proxy to GUI or diagnostic clients.
///
/// `Debug` is hand-written and never prints the pixel bytes, only their length (GitHub #645).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewResponse {
    /// Protocol version.
    pub version: u8,
    /// Monotonic frame sequence number.
    pub sequence: u64,
    /// Frame width in pixels.
    pub width: u32,
    /// Frame height in pixels.
    pub height: u32,
    /// Pixel format identifier (0 = RGB24, 1 = Grey, 2 = YUYV, 3 = NV12, 4 = MJPEG).
    pub format: u8,
    /// Monotonic capture timestamp in nanoseconds.
    pub timestamp_monotonic_ns: u64,
    /// Raw frame pixel data. Bounded to [`MAX_PREVIEW_MESSAGE_SIZE`].
    pub data: Vec<u8>,
}

impl std::fmt::Debug for PreviewResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewResponse")
            .field("version", &self.version)
            .field("sequence", &self.sequence)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("format", &self.format)
            .field("timestamp_monotonic_ns", &self.timestamp_monotonic_ns)
            .field(
                "data",
                &format_args!("[REDACTED; {} bytes]", self.data.len()),
            )
            .finish()
    }
}

impl zeroize::Zeroize for PreviewResponse {
    fn zeroize(&mut self) {
        self.version.zeroize();
        self.sequence.zeroize();
        self.width.zeroize();
        self.height.zeroize();
        self.format.zeroize();
        self.timestamp_monotonic_ns.zeroize();
        self.data.zeroize();
    }
}

impl Drop for PreviewResponse {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.zeroize();
    }
}

/// Largest encoded [`LockStateResponse`] payload: `version` (1) + `state` (1) + `sequence`
/// (`u64` varint, at most 10) + `remote_view` (1, GitHub #763).
pub const LOCK_STATE_RESPONSE_MAX_PAYLOAD: usize = 13;

/// Collapsed scan state shown at a locked screen (ADR 2026-10-13 "Read-Only Lock-Screen State
/// Channel", owner decision of 2026-10-13 on #352).
///
/// Every failure reason collapses into `NotRecognized` and there is no success value (the
/// session unlocking is the success signal). `AwaitingIntent` (GitHub #680) replaces `Scanning`
/// for the whole running phase of a presence scan that waits for the double-blink intent
/// gesture, from its start, so it never reveals whether the face matched. Travels as one raw
/// byte; any other byte value is a decode error (a reader older than `AwaitingIntent` decodes
/// byte 3 as an error and renders "unavailable", drawn like `Idle`, never as a success).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
#[repr(u8)]
pub enum LockWidgetState {
    /// No scan in progress and nothing to report.
    Idle = 0,
    /// A face scan (PAM request or presence scan) is in progress.
    Scanning = 1,
    /// The last scan ended without verifying the face, whatever the reason.
    NotRecognized = 2,
    /// A presence scan waiting for the double-blink intent gesture is in progress (GitHub #680):
    /// "Blink twice to unlock". Shown from the scan start, whatever the face check decides.
    AwaitingIntent = 3,
}

/// A byte that names no [`LockWidgetState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownLockWidgetState(pub u8);

impl core::fmt::Display for UnknownLockWidgetState {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "unknown lock widget state: {}", self.0)
    }
}

impl std::error::Error for UnknownLockWidgetState {}

impl From<LockWidgetState> for u8 {
    fn from(state: LockWidgetState) -> Self {
        match state {
            LockWidgetState::Idle => 0,
            LockWidgetState::Scanning => 1,
            LockWidgetState::NotRecognized => 2,
            LockWidgetState::AwaitingIntent => 3,
        }
    }
}

impl TryFrom<u8> for LockWidgetState {
    type Error = UnknownLockWidgetState;

    fn try_from(byte: u8) -> Result<Self, Self::Error> {
        match byte {
            0 => Ok(Self::Idle),
            1 => Ok(Self::Scanning),
            2 => Ok(Self::NotRecognized),
            3 => Ok(Self::AwaitingIntent),
            other => Err(UnknownLockWidgetState(other)),
        }
    }
}

/// Answer to `RequestKind::LockState` (bounded by [`LOCK_STATE_RESPONSE_MAX_PAYLOAD`]).
///
/// Carries no biometric data, no reason, no timestamp and no identifier. A refusal is a
/// standard [`Response`] instead; the two never decode as each other (strict codec).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockStateResponse {
    /// Protocol version.
    pub version: u8,
    /// Collapsed scan state.
    pub state: LockWidgetState,
    /// Per-UID visible transition counter; `0` when nothing was ever published. It restarts
    /// when the daemon restarts or forgets the UID: a lower value starts a new epoch.
    pub sequence: u64,
    /// Whether a `soos-remote` live camera view is being served (GitHub #763, ADR 2026-12-12
    /// "On-Screen Remote View Indicator"): one raw byte, `0` or `1`, any other value is a
    /// decode error. Device-wide (not per UID); `false` in every neutral answer.
    pub remote_view: bool,
}

impl LockStateResponse {
    /// Whether the response carries [`CURRENT_VERSION`].
    #[must_use]
    pub fn is_current(&self) -> bool {
        self.version == CURRENT_VERSION
    }
}

/// Largest encoded [`LockStateFaceResponse`] payload: the [`LOCK_STATE_RESPONSE_MAX_PAYLOAD`]
/// fields plus `face_in_view` (1, GitHub #840).
pub const LOCK_STATE_FACE_RESPONSE_MAX_PAYLOAD: usize = 14;

/// Answer to `RequestKind::LockStateFace` (bounded by [`LOCK_STATE_FACE_RESPONSE_MAX_PAYLOAD`];
/// GitHub #840, owner decisions of 2026-12-20).
///
/// The fields of [`LockStateResponse`] followed by one coarse bit for the opt-in lock-screen
/// eyes. Never decodes as a [`LockStateResponse`] or a [`Response`] and the other way round
/// (strict codec), so a client tells the answer of an older daemon from this one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockStateFaceResponse {
    /// Protocol version.
    pub version: u8,
    /// Collapsed scan state (as in [`LockStateResponse`]).
    pub state: LockWidgetState,
    /// Per-UID visible transition counter (as in [`LockStateResponse`]).
    pub sequence: u64,
    /// Remote camera view flag (as in [`LockStateResponse`]).
    pub remote_view: bool,
    /// The face detector saw a face during the current scan of the UID: latched per scan,
    /// revealed a fixed delay after the inference that saw it and cleared when the scan's end
    /// is revealed. It never depends on the presentation-attack result, the match or an
    /// identity. One raw byte, `0` or `1`; any other value is a decode error. `false` in every
    /// neutral answer.
    pub face_in_view: bool,
}

impl LockStateFaceResponse {
    /// Whether the response carries [`CURRENT_VERSION`].
    #[must_use]
    pub fn is_current(&self) -> bool {
        self.version == CURRENT_VERSION
    }
}

/// Largest encoded [`TapUnlockNoticeResponse`] payload: `version` (1) + `request_id` (32) +
/// `sequence` and `last_unix_ms` (`u64` varints, at most 10 each) + `phone` (`u32` varint, at
/// most 5).
pub const TAP_UNLOCK_NOTICE_RESPONSE_MAX_PAYLOAD: usize = 58;

/// Answer to `RequestKind::TapUnlockNotice` (bounded by
/// [`TAP_UNLOCK_NOTICE_RESPONSE_MAX_PAYLOAD`]; GitHub #684).
///
/// What the daemon tells `soos-remote` about the accepted proximity tap unlocks of the asking
/// UID: a count, the time of the newest one and a short fingerprint of the paired phone. It
/// carries no key, signature, nonce, address, signal strength or session id. Bound to the
/// request like a [`Response`]. After the version byte and the request id it holds exactly three
/// varints where a [`Response`] holds four, so the two never decode as each other (strict
/// codec); it is longer than every lock-state and status answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TapUnlockNoticeResponse {
    /// Protocol version.
    pub version: u8,
    /// Identifier of the request this answers.
    pub request_id: RequestId,
    /// Accepted tap unlocks of the UID since the daemon started; `0` when there was none. It
    /// restarts when the daemon restarts: a lower value starts a new epoch.
    pub sequence: u64,
    /// PC wall clock (Unix milliseconds) of the newest one; `0` when `sequence` is `0`.
    pub last_unix_ms: u64,
    /// First four bytes (big endian) of the paired phone's random device id, the eight hex
    /// digits the daemon logs for an accepted tap; `0` when `sequence` is `0`.
    pub phone: u32,
}

impl TapUnlockNoticeResponse {
    /// Whether the response carries [`CURRENT_VERSION`].
    #[must_use]
    pub fn is_current(&self) -> bool {
        self.version == CURRENT_VERSION
    }

    /// Whether the response answers the request `request_id`.
    #[must_use]
    pub fn matches_request(&self, request_id: &RequestId) -> bool {
        self.request_id == *request_id
    }
}

/// Fixed marker of a [`LastUnlockResponse`]: its varint encoding starts with a byte above `0x7F`,
/// where every [`Response`] carries its one-byte verdict, so neither ever decodes as the other
/// (strict codec). It differs from [`LOST_MODE_SIGN_MARKER`], which sits at the same place.
pub const LAST_UNLOCK_MARKER: u16 = 0x4C55;

/// Largest encoded [`LastUnlockResponse`] payload: `version` (1) + `request_id` (32) + `marker`
/// (3) + the presence of a grant (1) + its method (1) and time varint (10).
pub const LAST_UNLOCK_RESPONSE_MAX_PAYLOAD: usize = 1 + 32 + 3 + 1 + 1 + 10;

/// What made soos say yes. No value names a password: soos never knows one for certain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum UnlockMethod {
    /// The face, asked by the lock screen.
    Face = 0,
    /// The face of the person who came back, without a request.
    Arrival = 1,
    /// A tap of the paired phone.
    Tap = 2,
    /// A security key.
    SecurityKey = 3,
    /// A paired plain USB stick.
    UsbStick = 4,
}

/// One yes of soos. It proves that a check passed, not that the session opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnlockGrant {
    /// What said yes.
    pub method: UnlockMethod,
    /// `CLOCK_BOOTTIME` in milliseconds, read before the yes was given.
    pub boot_ms: u64,
}

/// Answer to [`RequestKind::LastUnlock`] (GitHub #921).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastUnlockResponse {
    /// Protocol version.
    pub version: u8,
    /// Echo of the `request_id` of the request.
    pub request_id: RequestId,
    /// [`LAST_UNLOCK_MARKER`].
    pub marker: u16,
    /// The last yes for the account, while it is recent; `None` otherwise.
    pub grant: Option<UnlockGrant>,
}

impl LastUnlockResponse {
    /// Whether the response carries [`CURRENT_VERSION`] and [`LAST_UNLOCK_MARKER`].
    #[must_use]
    pub fn is_current(&self) -> bool {
        self.version == CURRENT_VERSION && self.marker == LAST_UNLOCK_MARKER
    }

    /// Whether the response answers the request `request_id`.
    #[must_use]
    pub fn matches_request(&self, request_id: &RequestId) -> bool {
        self.request_id == *request_id
    }
}

/// Largest number of characters of the lost-mode contact line (GitHub #908).
pub const MAX_LOST_MODE_CONTACT_CHARS: usize = 64;

/// Largest number of UTF-8 bytes of the lost-mode contact line (GitHub #908).
pub const MAX_LOST_MODE_CONTACT_BYTES: usize = 256;

/// Fixed marker of a [`LostModeSignResponse`]: its varint encoding starts with a byte above
/// `0x7F`, where every [`Response`] carries its one-byte verdict, so neither ever decodes as the
/// other (strict codec).
pub const LOST_MODE_SIGN_MARKER: u16 = 0x4C4D;

/// Largest encoded [`LostModeSignResponse`] payload: `version` (1) + `request_id` (32) +
/// `marker` (3) + `show` (1) + the contact length varint (2) and bytes
/// ([`MAX_LOST_MODE_CONTACT_BYTES`]).
pub const LOST_MODE_SIGN_RESPONSE_MAX_PAYLOAD: usize =
    1 + 32 + 3 + 1 + 2 + MAX_LOST_MODE_CONTACT_BYTES;

/// Whether `text` may be the owner-defined contact line of the lost-mode sign (GitHub #908): at
/// most [`MAX_LOST_MODE_CONTACT_CHARS`] characters and [`MAX_LOST_MODE_CONTACT_BYTES`] bytes, and
/// every character in [`lost_mode_contact_char_is_allowed`], an allow-list: nothing invisible,
/// combining, bidirectional or control can reorder or hide what a finder reads, and no markup
/// character reaches a lock screen that renders markup. The empty text is valid (no contact line).
#[must_use]
pub fn lost_mode_contact_is_valid(text: &str) -> bool {
    text.len() <= MAX_LOST_MODE_CONTACT_BYTES
        && text.chars().count() <= MAX_LOST_MODE_CONTACT_CHARS
        && text.chars().all(lost_mode_contact_char_is_allowed)
}

/// The allow-list of the contact line: printable ASCII except `<`, `>` and `&` (markup of
/// hyprlock and other Pango labels); the Latin-1 letters and signs `U+00A1..=U+00FF` except the
/// soft hyphen; Latin Extended-A and -B; Greek and Cyrillic letters; a few typographic signs
/// (dashes, quotes, bullet, ellipsis) and the currency signs. No control, combining, format,
/// separator, private-use or variation-selector character is in it.
#[must_use]
pub fn lost_mode_contact_char_is_allowed(c: char) -> bool {
    matches!(c,
        ' '..='~'
        | '\u{00A1}'..='\u{00AC}'
        | '\u{00AE}'..='\u{00FF}'
        | '\u{0100}'..='\u{024F}'
        | '\u{0386}'
        | '\u{0388}'..='\u{03CE}'
        | '\u{0400}'..='\u{045F}'
        | '\u{2010}'..='\u{2014}'
        | '\u{2018}'..='\u{201E}'
        | '\u{2022}'
        | '\u{2026}'
        | '\u{20A0}'..='\u{20BF}'
    ) && !matches!(
        c,
        '<' | '>' | '&' | '\u{0378}'
            ..='\u{0385}' | '\u{0387}' | '\u{038B}' | '\u{038D}' | '\u{03A2}'
    )
}

/// Answer to `RequestKind::LostModeSign` (bounded by [`LOST_MODE_SIGN_RESPONSE_MAX_PAYLOAD`];
/// GitHub #908).
///
/// Whether the lock screen shows the steady lost-mode sign, and the contact line to show with
/// it. It carries no identity, no time of arming and nothing about face or presentation-attack
/// detection. `contact` is empty whenever `show` is false. Bound to the request like a
/// [`Response`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LostModeSignResponse {
    /// Protocol version.
    pub version: u8,
    /// Identifier of the request this answers.
    pub request_id: RequestId,
    /// Always [`LOST_MODE_SIGN_MARKER`].
    pub marker: u16,
    /// Show the sign: lost mode is armed and the sign is turned on.
    pub show: bool,
    /// The owner-defined contact line (valid per [`lost_mode_contact_is_valid`]); empty when
    /// `show` is false or no line is configured.
    pub contact: String,
}

impl LostModeSignResponse {
    /// Whether the response carries [`CURRENT_VERSION`], the marker, and a valid contact line
    /// that is empty unless `show`.
    #[must_use]
    pub fn is_current(&self) -> bool {
        self.version == CURRENT_VERSION
            && self.marker == LOST_MODE_SIGN_MARKER
            && lost_mode_contact_is_valid(&self.contact)
            && (self.show || self.contact.is_empty())
    }

    /// Whether the response answers the request `request_id`.
    #[must_use]
    pub fn matches_request(&self, request_id: &RequestId) -> bool {
        self.request_id == *request_id
    }
}

// ---------------------------------------------------------------------------
// Validation Logic
// ---------------------------------------------------------------------------

/// Validation errors encountered during message parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    /// Service name exceeds maximum permitted byte length.
    ServiceTooLong { len: usize, max: usize },
    /// Protocol version is not supported.
    UnsupportedVersion { version: u8 },
}

impl core::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::ServiceTooLong { len, max } => {
                write!(f, "service name too long: {len} bytes (max {max})")
            }
            Self::UnsupportedVersion { version } => {
                write!(f, "unsupported protocol version: {version}")
            }
        }
    }
}

impl std::error::Error for ValidationError {}

impl Request {
    /// Validates the request against wire protocol constraints.
    ///
    /// # Errors
    ///
    /// Returns `ValidationError` if:
    /// - The service name exceeds [`MAX_SERVICE_LEN`] bytes
    /// - The protocol version differs from [`CURRENT_VERSION`]
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.version != CURRENT_VERSION {
            return Err(ValidationError::UnsupportedVersion {
                version: self.version,
            });
        }
        if self.service.len() > MAX_SERVICE_LEN {
            return Err(ValidationError::ServiceTooLong {
                len: self.service.len(),
                max: MAX_SERVICE_LEN,
            });
        }
        Ok(())
    }
}

impl Response {
    /// Evaluates whether this response grants authentication authorization.
    ///
    /// Only an `Allow` verdict matching [`CURRENT_VERSION`] is valid authorization.
    #[must_use]
    pub fn is_allow(&self) -> bool {
        self.version == CURRENT_VERSION && self.verdict == Verdict::Allow
    }

    /// Checks if the response corresponds to the specified request identifier.
    #[must_use]
    pub fn matches_request(&self, request_id: &RequestId) -> bool {
        self.request_id == *request_id
    }
}

/// Largest amount (nanoseconds, 10 ms) by which `Response::issued_monotonic_ns` may lead the
/// client's `CLOCK_MONOTONIC` reading taken after the response arrived (GitHub #287).
///
/// `soos-daemon` and its clients read the same system-wide `CLOCK_MONOTONIC`, so a legitimate
/// response is never dated in the future; the bound only absorbs clock read granularity.
/// Used by `pam_soos.so` and `soos-admin test-pam` with [`Response::check_freshness`].
pub const MAX_RESPONSE_FUTURE_SKEW_NS: u64 = 10_000_000;

/// Why a `Response`'s `CLOCK_MONOTONIC` stamps are not acceptable (GitHub #287).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseFreshnessError {
    /// The client clock could not be read (it reported `0`).
    ClockUnavailable,
    /// `issued_monotonic_ns` or `expires_monotonic_ns` is `0` (unset).
    Unstamped,
    /// `expires_monotonic_ns < issued_monotonic_ns`.
    Inverted,
    /// `issued_monotonic_ns` is later than the client clock plus the skew bound.
    FutureDated,
    /// The client clock reached `expires_monotonic_ns`.
    Expired,
}

impl core::fmt::Display for ResponseFreshnessError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        // Value-free on purpose: the stamps are never rendered into PAM or daemon logs.
        f.write_str(match self {
            Self::ClockUnavailable => "client monotonic clock unavailable",
            Self::Unstamped => "response timestamps are unset",
            Self::Inverted => "response expires before it was issued",
            Self::FutureDated => "response issued in the future beyond the skew bound",
            Self::Expired => "response expired",
        })
    }
}

impl std::error::Error for ResponseFreshnessError {}

impl Response {
    /// Checks the daemon's `CLOCK_MONOTONIC` stamps against the client clock (GitHub #287).
    ///
    /// `now_monotonic_ns` must be read from `CLOCK_MONOTONIC`, the clock `soos-daemon`
    /// stamps with (`0` means the read failed). The response is fresh only when both
    /// stamps are set, `issued <= expires`, `issued <= now + max_future_skew_ns` and
    /// `now < expires`. The crate stays clockless: the caller supplies `now`.
    ///
    /// # Errors
    ///
    /// Returns the first violated rule, in the order of [`ResponseFreshnessError`].
    pub fn check_freshness(
        &self,
        now_monotonic_ns: u64,
        max_future_skew_ns: u64,
    ) -> Result<(), ResponseFreshnessError> {
        let issued = self.issued_monotonic_ns;
        let expires = self.expires_monotonic_ns;
        if now_monotonic_ns == 0 {
            return Err(ResponseFreshnessError::ClockUnavailable);
        }
        if issued == 0 || expires == 0 {
            return Err(ResponseFreshnessError::Unstamped);
        }
        if expires < issued {
            return Err(ResponseFreshnessError::Inverted);
        }
        if issued > now_monotonic_ns.saturating_add(max_future_skew_ns) {
            return Err(ResponseFreshnessError::FutureDated);
        }
        if now_monotonic_ns >= expires {
            return Err(ResponseFreshnessError::Expired);
        }
        Ok(())
    }
}

impl Verdict {
    /// Returns `true` if the verdict must result in `PAM_IGNORE`.
    ///
    /// All verdicts other than `Allow` fall back to `PAM_IGNORE`.
    #[must_use]
    pub fn should_ignore(self) -> bool {
        self != Self::Allow
    }
}
