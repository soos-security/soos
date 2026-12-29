//! Connection dispatcher with bounded concurrency and request routing.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::time::timeout;
use tracing::{debug, info, warn};
use zeroize::Zeroizing;

use crate::account_binding::{
    check_password_lock, check_template_account, system_account_name, system_password_lock,
    AccountNameFn, PasswordLockFn,
};
use crate::backoff_store::FaceBackoffStore;
use crate::camera_trust::CameraTrust;
use crate::config::{AuthConfig, DispatcherConfig, ElevationPolicy};
use crate::consensus::{
    observe_faces, run_face_consensus, wake_camera, ConsensusContext, ConsensusRun,
    DEFAULT_CAMERA_WAKE_WAIT_MS, MAX_CAMERA_WAKE_WAIT_MS,
};
use crate::dead_man::DeadManRule;
use crate::error::DaemonError;
use crate::event_gate::{
    EventDrop, EventGate, EVENT_SEAT_CHECK_TIMEOUT_MS, EVIDENCE_HEADROOM_DIVISOR,
};
use crate::health::HealthState;
use crate::hwkey_unlock::{face_outcome, KeyRelayStart, KeyUnlock, RelayAborted};
use crate::inference::{InferenceGate, InferencePriority, RequestDeadline};
use crate::limits::{
    first_request_timeout, AdmissionClass, ConnectionRejection, PeerAccount, PeerConnectionLimiter,
    PeerLimitsConfig, AUTH_RESERVE_FIRST_REQUEST_TIMEOUT_MS,
};
use crate::lock_state::{
    LockStateBoard, LockStateView, ScanEnd, ScanGuard, LOCK_STATE_MAX_REQUESTS_PER_SEC,
    LOCK_STATE_MAX_TRACKED_UIDS, LOCK_STATE_RATE_WINDOW_NS, LOCK_STATE_SESSION_CHECK_TIMEOUT_MS,
};
use crate::log_throttle::{LogPermit, LogThrottle};
use crate::logging::short_request_id;
use crate::lost_mode::{LostMode, LostModeArm, LostModeSign};
use crate::peer_origin::{classify_root_peer_origin, PeerUidSource, ProcPeerUidSource};
use crate::peercred::{get_peer_credentials, verify_peer_credentials, PeerCredentials};
use crate::pipeline::{
    classify_template, current_boot_nanos, current_monotonic_nanos, current_unix_nanos,
    PipelineComponents, TemplateModelBinding,
};
use crate::presence::account::PasswordLock;
use crate::preview::{
    authorize_preview, preview_image_for_frame, remote_preview_image_for_frame, PreviewConfig,
    PREVIEW_FORMAT_EMPTY,
};
use crate::preview_peer::{classify_preview_peer_cgroup, PreviewPeerError, PreviewPeerOrigin};
use crate::proximity::{ProximityGate, TapNoticeBoard, TapNoticeDesk, UnlockArbiterBoard};
use crate::session::SessionValidator;
use crate::session_policy::{
    classify_peer_placement, LocalSessionPolicy, LogindSource, PeerPlacement, SystemLogind,
    DEFAULT_PROC_ROOT,
};
use crate::shutdown::BlockingTasks;
use crate::sonar_report::{
    advance_sequence, keep_verdict, SonarBoard, SonarIntake, SonarRefusal,
    SONAR_SESSION_CHECK_TIMEOUT_MS,
};
use crate::subordinate_ids::{
    SubordinateIdRanges, SubordinateIdSource, DEFAULT_SUBUID_PATH, SUBUID_EXAMINE_TIMEOUT_MS,
    SUBUID_RECHECK_INTERVAL_MS,
};
use crate::unlock_grants::UnlockGrants;
use soos_camera_v4l::{Frame, PixelFormat};
use soos_evidence_store::{
    CapHeadroom, EvidenceFrame, EvidencePixelFormat, EvidenceStore, FrameMetadata,
};
use soos_hwkey::{FaceOutcome, KeyMode};
use soos_policy::{
    verdict_waits_for_floor, BackoffDecision, ConsensusDecision, FaceBackoffConfig, FrameClass,
    RateLimitConfig, RateLimiter,
};
use soos_protocol::codec::{encode, encode_preview, CodecError};
use soos_protocol::message::{decode_client_message, ClientMessage, FrameFormat};
use soos_protocol::sonar::{decode_sonar_report, SonarReport, MESSAGE_TAG_SONAR_REPORT};
use soos_protocol::types::{
    Event, EventKind, LastUnlockResponse, LockStateFaceResponse, LockStateResponse,
    LostModeSignResponse, PreviewResponse, ReasonClass, Request, RequestId, RequestKind, Response,
    StatusResponse, TapUnlockNoticeResponse, UnlockMethod, Verdict, CURRENT_VERSION,
    LAST_UNLOCK_MARKER, LOST_MODE_SIGN_MARKER, MAX_MESSAGE_SIZE,
};
use soos_proximity::{GateDecision, GatePath, RemoteGate};

/// Validity window of a rendered `Response`: `expires = issued + RESPONSE_VALIDITY_NS`
/// (GitHub #258). The PAM client rejects a response whose window is unset, inverted or
/// closed when it reads it (ADR 2026-10-01 "PAM Client Enforces Response Expiry").
pub const RESPONSE_VALIDITY_NS: u64 = 2_000_000_000;

/// Builds the `Response` for `verdict` from one monotonic clock reading (GitHub #258).
///
/// A working clock (`Ok(now)` with `now > 0`) gives `issued_monotonic_ns = now` and
/// `expires_monotonic_ns = now + RESPONSE_VALIDITY_NS` (saturating). When the clock fails
/// or reads zero, the response carries `issued == expires == 0`, i.e. already expired, and
/// an `Allow` verdict is downgraded to `Unavailable` / `InternalError`: an authorization
/// is never rendered without a clock (fail-closed). Other verdicts are kept unchanged.
/// This is the only stamping path of `ConnectionDispatcher::build_response` (GitHub #287).
#[must_use]
pub fn stamp_response(
    request_id: RequestId,
    verdict: Verdict,
    reason_class: ReasonClass,
    clock_reading: Result<u64, DaemonError>,
) -> Response {
    let (verdict, reason_class, issued_monotonic_ns, expires_monotonic_ns) = match clock_reading {
        Ok(now_ns) if now_ns > 0 => (
            verdict,
            reason_class,
            now_ns,
            now_ns.saturating_add(RESPONSE_VALIDITY_NS),
        ),
        Ok(_) | Err(_) => {
            if verdict == Verdict::Allow {
                warn!(
                    "Monotonic clock unavailable while rendering an Allow verdict; \
                     downgrading to Unavailable (fail-closed)"
                );
                (Verdict::Unavailable, ReasonClass::InternalError, 0, 0)
            } else {
                (verdict, reason_class, 0, 0)
            }
        }
    };
    Response {
        version: CURRENT_VERSION,
        request_id,
        verdict,
        reason_class,
        issued_monotonic_ns,
        expires_monotonic_ns,
    }
}

/// Prefix of the evidence reason recorded for a `PasswordFailed` event snapshot; the full
/// reason is `PasswordFailed:<service>` (GitHub #529,
/// [`crate::event_gate::password_failed_evidence_reason`]).
pub const PASSWORD_FAILED_EVIDENCE_REASON: &str = crate::event_gate::PASSWORD_FAILED_REASON_PREFIX;

/// Evidence reason recorded for the capture that vetoed a request as a presentation
/// attack (GitHub #261 / PAD-14).
pub const PAD_FAILED_EVIDENCE_REASON: &str = "PadFailed";

/// Internal representation of processed connection output before socket transmission.
#[derive(Debug)]
struct ProcessedOutput {
    /// Serialized wire response (including 4-byte BE length prefix), if a response is expected.
    /// Wrapped in `Zeroizing` because preview responses carry camera pixel data.
    encoded_response: Option<Zeroizing<Vec<u8>>>,
    /// Deferred error to return after response transmission (e.g. wire validation error).
    completion_error: Option<DaemonError>,
    /// Close the connection after this output (an `Auth` request is one-shot, GitHub #157).
    one_shot: bool,
    /// The security key relay to run instead of sending `encoded_response` (GitHub #817,
    /// `[hwkey] mode` not `off`); always `None` when the mode is `off`.
    key_relay: Option<KeyRelayStart>,
    /// The deferred face success of `key_and_face` (see [`ResponseOutput`]).
    face_success: Option<ScanGuard>,
    /// The account whose session an `Allow` opens (GitHub #921): an `Auth` request of a service
    /// that is not `sudo` or the like.
    session_uid: Option<u32>,
}

/// Per-connection state of the request loop.
#[derive(Debug, Default)]
struct ConnectionState {
    /// The preview peer classification of the connection.
    preview: PreviewPeerState,
    /// The sequence number of the last admitted sonar report (GitHub #819 PR 3).
    sonar_seq: Option<u32>,
}

/// Per-connection preview state (GitHub #345): the peer origin, classified once on the first
/// `PreviewFrame` of the connection, and whether the first remote frame was announced.
#[derive(Debug, Default)]
struct PreviewPeerState {
    origin: Option<PreviewPeerOrigin>,
    /// The peer's placement (session scope, user manager or other), read with the origin
    /// from the same cgroup content (ADR 2026-10-12, S-5).
    placement: Option<PeerPlacement>,
    first_frame_announced: bool,
}

/// Which peers receive the detailed [`ReasonClass`] of a verdict (GitHub #573, review
/// finding PROT-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReasonDisclosure {
    /// Root peers receive the detailed reason. Every other peer receives a PAD rejection
    /// (`PadFailed`) as a non-match (`ScoreBelowThreshold`), so a process of the user cannot
    /// tell "the presentation-attack detector rejected the artifact" from "the face did not
    /// match". The production default.
    #[default]
    RootOnly,
    /// Every peer receives the detailed reason. For tests that verify the PAD gate through
    /// the wire only.
    AllPeers,
}

/// The reason a peer with `peer_uid` receives under `disclosure` (GitHub #573).
#[must_use]
pub fn disclosed_reason(
    disclosure: ReasonDisclosure,
    peer_uid: u32,
    reason: ReasonClass,
) -> ReasonClass {
    match (disclosure, reason) {
        (ReasonDisclosure::RootOnly, ReasonClass::PadFailed) if peer_uid != 0 => {
            ReasonClass::ScoreBelowThreshold
        }
        _ => reason,
    }
}

/// Default source of `/proc/<pid>/cgroup` for preview peer classification: procfs at
/// [`DEFAULT_PROC_ROOT`], independent of `enforce_active_session` (fail closed when the
/// file is absent, unreadable or oversized).
fn default_preview_peer_source(config: &DispatcherConfig) -> Arc<dyn LogindSource> {
    Arc::new(SystemLogind::with_paths(
        config.logind_sessions_dir.clone(),
        PathBuf::from(DEFAULT_PROC_ROOT),
    ))
}

/// Internal representation of a request response before transmission.
#[derive(Debug)]
struct ResponseOutput {
    encoded_response: Zeroizing<Vec<u8>>,
    completion_error: Option<DaemonError>,
    /// `key_and_face` only (review MINOR-4 of #817 PR 3): the lock-screen scan of a matched
    /// face, settled with the dead-man success record only once the key decided.
    face_success: Option<ScanGuard>,
}

/// Maps the camera pixel format to the self-describing evidence format (GitHub #181),
/// so an intrusion snapshot records how its payload bytes must be decoded.
fn evidence_pixel_format(format: PixelFormat) -> EvidencePixelFormat {
    match format {
        PixelFormat::Yuyv => EvidencePixelFormat::Yuyv,
        PixelFormat::Rgb24 => EvidencePixelFormat::Rgb24,
        PixelFormat::Grey => EvidencePixelFormat::Gray8,
        PixelFormat::Mjpeg => EvidencePixelFormat::Mjpeg,
        PixelFormat::Nv12 => EvidencePixelFormat::Nv12,
    }
}

/// Seals one camera capture into the evidence store under `reason` (GitHub #181, #261).
///
/// The caller checks the opt-in `evidence.enabled` gate; the store itself enforces it again
/// together with `daily_cap_per_uid`, the global daily cap (less `headroom`, GitHub #514,
/// #529), AES-256-GCM encryption and the retention rotation. Failures are logged without any
/// pixel data and never propagate.
fn store_evidence_capture(
    store: &EvidenceStore,
    uid: u32,
    reason: &str,
    frame: &Frame,
    headroom: CapHeadroom,
) {
    // GitHub #181: persist the frame with its dimensions and pixel format so the evidence
    // can be decoded later.
    let evidence = EvidenceFrame {
        metadata: FrameMetadata {
            width: frame.width,
            height: frame.height,
            pixel_format: evidence_pixel_format(frame.format),
            captured_at_mono_ns: frame.timestamp_mono_ns,
            sequence: frame.sequence,
        },
        data: &frame.data,
    };
    match store.store_frame_snapshot_with_headroom(uid, reason, &evidence, headroom, None, None) {
        Ok(snap_res) => {
            info!(
                uid = uid,
                reason = reason,
                "Intrusion evidence snapshot stored"
            );
            let _ = store.rotate_retention(&snap_res.date);
        }
        Err(err) => {
            warn!(
                uid = uid,
                reason = reason,
                error = %err,
                "Failed to store intrusion evidence snapshot"
            );
            // GitHub #528: a refused write (cap reached, disk full) still expires old evidence.
            crate::pipeline::enforce_evidence_retention(store);
        }
    }
}

/// Connection dispatcher managing concurrent incoming client requests.
pub struct ConnectionDispatcher {
    config: DispatcherConfig,
    health: Arc<HealthState>,
    pipeline: Option<PipelineComponents>,
    connection_limiter: PeerConnectionLimiter,
    start_time: Instant,
    session_validator: SessionValidator,
    session_policy: LocalSessionPolicy,
    clock_fn: fn() -> Result<u64, DaemonError>,
    /// `CLOCK_BOOTTIME` clock read with `clock_fn` by the face consensus to detect a system
    /// suspend during the run (GitHub #532); a test hook may inject another.
    boot_clock_fn: fn() -> Result<u64, DaemonError>,
    preview: PreviewConfig,
    preview_limiter: tokio::sync::Mutex<RateLimiter>,
    /// Source of the peer cgroup for preview peer classification (GitHub #345).
    preview_peer_source: Arc<dyn LogindSource>,
    /// Source of `/proc/<pid>/status` used to resolve the real UID of a root peer
    /// (GitHub #558). Default: [`ProcPeerUidSource::default`].
    peer_uid_source: Arc<dyn PeerUidSource>,
    /// Which peers receive the detailed [`ReasonClass`] (GitHub #573).
    reason_disclosure: ReasonDisclosure,
    inference: InferenceGate,
    peer_limits: PeerLimitsConfig,
    /// `PasswordFailed` admission: remote services, trust rule, per-account and per-service
    /// quotas, seat check (GitHub #511, #514, #529).
    event_gate: tokio::sync::Mutex<EventGate>,
    /// Subordinate UID ranges: every UID inside one is one shared account (GitHub #514).
    subordinate_ids: Arc<SubordinateIdSource>,
    /// Bound on client-attributable connection rejection lines (GitHub #521).
    rejection_log: LogThrottle,
    expected_embedding_model: Option<String>,
    /// Tracked spoof and `PasswordFailed` evidence writes, drained at shutdown (GitHub #287,
    /// #310).
    evidence_writes: BlockingTasks,
    /// Lock-screen state snapshot published by `Auth` scans and read by `LockState`
    /// (GitHub #380); shared with the presence worker by `soos-daemon`.
    lock_state: LockStateBoard,
    /// Face authentication suspended after a camera change at runtime (GitHub #491); shared
    /// with the presence worker and the re-arm monitor by `soos-daemon`.
    camera_trust: Arc<CameraTrust>,
    /// Per-peer-UID `LockState` quota, separate from every other limiter (GitHub #380).
    lock_state_limiter: tokio::sync::Mutex<RateLimiter>,
    /// Sonar report intake (GitHub #819 PR 3, `[presence] sonar_enabled`): `None` (the default)
    /// refuses every sonar report.
    sonar: Option<SonarIntake>,
    /// Tap unlock notice desk (GitHub #684, `[proximity] tap_unlock`): `None` (the default)
    /// answers `RequestKind::TapUnlockNotice` with one fixed refusal and reads no state.
    tap_notice: Option<TapNoticeDesk>,
    /// Rate limit shared by the tap unlock and the remote unlock (GitHub #684, owner decision of
    /// 2026-12-23, `[proximity] tap_unlock`): `None` (the default) answers
    /// `RequestKind::RemoteUnlockGate` exactly like `RemoteUnlockPermit`.
    unlock_arbiter: Option<UnlockArbiterBoard>,
    /// Account database used to check the account recorded in a template (GitHub #499).
    account_name_fn: AccountNameFn,
    /// `CLOCK_REALTIME` clock of the escalating face back-off (GitHub #507); production
    /// reads `CLOCK_REALTIME`, a test hook may inject another.
    unix_clock_fn: fn() -> Result<u64, DaemonError>,
    /// Escalating per-UID presentation-attack back-off, shared with the presence worker
    /// (GitHub #507, #515).
    face_backoff: Arc<FaceBackoffStore>,
    /// Shadow password-lock classifier (security review 2026-11-10, PSTKB-01 / GitHub #579).
    password_lock_fn: PasswordLockFn,
    /// Lost-mode latch (security review 2026-11-10, PPHY-02 / GitHub #570). `None` disables
    /// the clause entirely, which is what every pre-existing test harness wants.
    lost_mode: Option<LostMode>,
    /// The lock-screen sign of lost mode (GitHub #908; off by default).
    lost_mode_sign: LostModeSign,
    /// The last yes for each account (GitHub #921), information only.
    unlock_grants: UnlockGrants,
    /// Proximity gate (GitHub #683, `[proximity] gate`): `None` (the default) never gates.
    proximity: Option<ProximityGate>,
    /// Opt-in dead-man rule of lost mode (PPHY-02 / GitHub #570, batch 9 / #486). `None`
    /// (the default and `[lost_mode] auto_arm_after_hours = 0`) disables it.
    dead_man: Option<Arc<DeadManRule>>,
    /// Face policy for privilege-granting PAM services (DIPC-04 / GitHub #512).
    auth: AuthConfig,
    /// Security key unlock (GitHub #817, `[hwkey] mode`): `None` (the default and `mode =
    /// off`) leaves every `Auth` answer byte-identical.
    hwkey_unlock: Option<Arc<KeyUnlock>>,
    /// `[hwkey] mode` (GitHub #817): answers `RequestKind::RemoteUnlockPermit` through
    /// `KeyMode::allows_remote_unlock`. `off` by default; set by [`Self::with_key_mode`] and by
    /// [`Self::with_hwkey_unlock`].
    key_mode: KeyMode,
}

/// The default escalating face back-off store: zero-configuration, never touches disk
/// (GitHub #507). `main.rs` overrides it with a real, persisted store over
/// `crate::backoff_store::DEFAULT_STATE_DIR` through [`ConnectionDispatcher::with_face_backoff_store`]
/// (`crate::pipeline::build_face_backoff_store`); constructing a dispatcher without that
/// call (every test that does not need the back-off) never validates a directory or logs
/// about it.
fn default_face_backoff_store() -> Arc<FaceBackoffStore> {
    Arc::new(FaceBackoffStore::new_in_memory(FaceBackoffConfig::default()))
}

/// The `LockState` quota (`LOCK_STATE_MAX_REQUESTS_PER_SEC` per second per peer UID).
fn lock_state_limiter() -> tokio::sync::Mutex<RateLimiter> {
    tokio::sync::Mutex::new(RateLimiter::new(RateLimitConfig::new_with_capacity(
        LOCK_STATE_MAX_REQUESTS_PER_SEC,
        LOCK_STATE_RATE_WINDOW_NS,
        LOCK_STATE_MAX_TRACKED_UIDS,
    )))
}

impl ConnectionDispatcher {
    /// Creates a new connection dispatcher wrapping configuration and health state.
    pub fn new(config: DispatcherConfig, health: Arc<HealthState>) -> Self {
        let peer_limits = PeerLimitsConfig::default();
        let connection_limiter =
            PeerConnectionLimiter::new(config.max_concurrent_connections, &peer_limits);
        let event_gate = tokio::sync::Mutex::new(EventGate::new(&peer_limits));
        let session_validator = if config.enforce_active_session {
            SessionValidator::with_sessions_dir(config.logind_sessions_dir.clone())
        } else {
            SessionValidator::disabled()
        };
        let session_policy = LocalSessionPolicy::from_validator(&session_validator);
        let preview = PreviewConfig::default();
        let preview_limiter =
            tokio::sync::Mutex::new(RateLimiter::new(preview.rate_limit_config()));
        let preview_peer_source = default_preview_peer_source(&config);
        Self {
            config,
            health,
            pipeline: None,
            connection_limiter,
            start_time: Instant::now(),
            session_validator,
            session_policy,
            clock_fn: current_monotonic_nanos,
            boot_clock_fn: current_boot_nanos,
            preview,
            preview_limiter,
            preview_peer_source,
            peer_uid_source: Arc::new(ProcPeerUidSource::default()),
            reason_disclosure: ReasonDisclosure::RootOnly,
            inference: InferenceGate::default(),
            peer_limits,
            event_gate,
            subordinate_ids: Arc::new(SubordinateIdSource::new(PathBuf::from(DEFAULT_SUBUID_PATH))),
            rejection_log: LogThrottle::default(),
            expected_embedding_model: None,
            evidence_writes: BlockingTasks::new(),
            lock_state: LockStateBoard::new(),
            camera_trust: Arc::new(CameraTrust::new()),
            lock_state_limiter: lock_state_limiter(),
            sonar: None,
            tap_notice: None,
            unlock_arbiter: None,
            account_name_fn: system_account_name,
            unix_clock_fn: current_unix_nanos,
            face_backoff: default_face_backoff_store(),
            password_lock_fn: system_password_lock,
            lost_mode: None,
            lost_mode_sign: LostModeSign::default(),
            unlock_grants: UnlockGrants::default(),
            proximity: None,
            dead_man: None,
            auth: AuthConfig::default(),
            hwkey_unlock: None,
            key_mode: KeyMode::Off,
        }
    }

    /// Creates a new connection dispatcher with an active pipeline.
    pub fn with_pipeline(
        config: DispatcherConfig,
        health: Arc<HealthState>,
        pipeline: PipelineComponents,
    ) -> Self {
        let peer_limits = PeerLimitsConfig::default();
        let connection_limiter =
            PeerConnectionLimiter::new(config.max_concurrent_connections, &peer_limits);
        let event_gate = tokio::sync::Mutex::new(EventGate::new(&peer_limits));
        let session_validator = if config.enforce_active_session {
            SessionValidator::with_sessions_dir(config.logind_sessions_dir.clone())
        } else {
            SessionValidator::disabled()
        };
        let session_policy = LocalSessionPolicy::from_validator(&session_validator);
        let preview = PreviewConfig::default();
        let preview_limiter =
            tokio::sync::Mutex::new(RateLimiter::new(preview.rate_limit_config()));
        let preview_peer_source = default_preview_peer_source(&config);
        Self {
            config,
            health,
            pipeline: Some(pipeline),
            connection_limiter,
            start_time: Instant::now(),
            session_validator,
            session_policy,
            clock_fn: current_monotonic_nanos,
            boot_clock_fn: current_boot_nanos,
            preview,
            preview_limiter,
            preview_peer_source,
            peer_uid_source: Arc::new(ProcPeerUidSource::default()),
            reason_disclosure: ReasonDisclosure::RootOnly,
            inference: InferenceGate::default(),
            peer_limits,
            event_gate,
            subordinate_ids: Arc::new(SubordinateIdSource::new(PathBuf::from(DEFAULT_SUBUID_PATH))),
            rejection_log: LogThrottle::default(),
            expected_embedding_model: None,
            evidence_writes: BlockingTasks::new(),
            lock_state: LockStateBoard::new(),
            camera_trust: Arc::new(CameraTrust::new()),
            lock_state_limiter: lock_state_limiter(),
            sonar: None,
            tap_notice: None,
            unlock_arbiter: None,
            account_name_fn: system_account_name,
            unix_clock_fn: current_unix_nanos,
            face_backoff: default_face_backoff_store(),
            password_lock_fn: system_password_lock,
            lost_mode: None,
            lost_mode_sign: LostModeSign::default(),
            unlock_grants: UnlockGrants::default(),
            proximity: None,
            dead_man: None,
            auth: AuthConfig::default(),
            hwkey_unlock: None,
            key_mode: KeyMode::Off,
        }
    }

    /// Binds enrolled templates to the loaded embedding model (GitHub #182 / STO-09).
    ///
    /// When set, an `Auth` request whose enrolled template records a different
    /// `model_id` is answered `Unavailable` / `ModelUnavailable` without being matched,
    /// so PAM falls back to the next module. `soos-daemon` always sets it to
    /// [`crate::pipeline::EMBEDDING_MODEL_ID`]; mock harnesses may leave it unset.
    #[must_use]
    pub fn with_expected_embedding_model(mut self, model_id: impl Into<String>) -> Self {
        self.expected_embedding_model = Some(model_id.into());
        self
    }

    /// Replaces the account database used to check the account recorded in a template
    /// (GitHub #499). `soos-daemon` keeps the default, the system database
    /// ([`system_account_name`]); tests inject a fixed one.
    #[must_use]
    pub fn with_account_name_fn(mut self, lookup: AccountNameFn) -> Self {
        self.account_name_fn = lookup;
        self
    }

    /// Replaces the shadow password-lock classifier (security review 2026-11-10, PSTKB-01 /
    /// GitHub #579). `soos-daemon` keeps the default, [`system_password_lock`]; tests inject
    /// a fixed one.
    #[must_use]
    pub fn with_password_lock_fn(mut self, classify: PasswordLockFn) -> Self {
        self.password_lock_fn = classify;
        self
    }

    /// Wires the lock-screen sign of lost mode (GitHub #908; off by default: every
    /// `LostModeSign` answer then shows nothing).
    #[must_use]
    pub fn with_lost_mode_sign(mut self, sign: LostModeSign) -> Self {
        self.lost_mode_sign = sign;
        self
    }

    /// Shares the table of the last yes for each account (GitHub #921) with the presence worker
    /// and the tap driver.
    #[must_use]
    pub fn with_unlock_grants(mut self, grants: UnlockGrants) -> Self {
        self.unlock_grants = grants;
        self
    }

    /// Wires the lost-mode latch (security review 2026-11-10, PPHY-02 / GitHub #570): when
    /// set, every `Auth` and every `LostMode` request is served through it. Unset (the
    /// default built by [`ConnectionDispatcher::new`] and
    /// [`ConnectionDispatcher::with_pipeline`]), a `LostMode` request is answered
    /// `Unavailable`/`InternalError` and `Auth` never consults it.
    #[must_use]
    pub fn with_lost_mode(mut self, lost_mode: LostMode) -> Self {
        self.lost_mode = Some(lost_mode);
        self
    }

    /// Wires the proximity gate (GitHub #683, ADR 2026-12-12 "Proximity Gate and Walk-Away
    /// Lock"): every face `Auth` (elevation services included) asks it at step 6e'', after the
    /// lost-mode latch and before the deadline check, the reservation and any camera wake; a
    /// refusal answers `Unavailable`/`PolicyRefused` (the PAM module's `PAM_IGNORE` fallback).
    #[must_use]
    pub fn with_proximity_gate(mut self, gate: ProximityGate) -> Self {
        self.proximity = Some(gate);
        self
    }

    /// Wires the opt-in dead-man rule (PPHY-02 / GitHub #570, batch 9 / #486): every `Auth`
    /// first evaluates it (an expired window arms its latch and refuses, step 6e), a face
    /// `Allow` and a root peer's `PasswordSucceeded` for an enrolled face restart its countdown.
    /// Share the rule with the presence worker so both paths count the same successes.
    #[must_use]
    pub fn with_dead_man_rule(mut self, dead_man: Arc<DeadManRule>) -> Self {
        self.dead_man = Some(dead_man);
        self
    }

    /// Replaces the `[auth]` face policy (DIPC-04 / GitHub #512). `soos-daemon` wires
    /// `config.auth`; tests default to [`AuthConfig::default`] (`Deny`, the shipped default).
    #[must_use]
    pub fn with_auth_config(mut self, auth: AuthConfig) -> Self {
        self.auth = auth;
        self
    }

    /// Enables the security key unlock (GitHub #817, `[hwkey] mode` not `off`); a policy
    /// whose mode is `off` leaves the dispatcher unchanged.
    #[must_use]
    pub fn with_hwkey_unlock(mut self, unlock: Arc<KeyUnlock>) -> Self {
        self.key_mode = unlock.mode();
        self.hwkey_unlock = (unlock.mode() != KeyMode::Off).then_some(unlock);
        self
    }

    /// Sets `[hwkey] mode` for the companion's remote unlock permit (GitHub #817, owner
    /// decision of 2026-12-19). `soos-daemon` wires it for every mode, before and independently
    /// of [`Self::with_hwkey_unlock`], so a key unlock that could not be built still refuses
    /// the remote unlock in a mode that requires the key.
    #[must_use]
    pub fn with_key_mode(mut self, mode: KeyMode) -> Self {
        self.key_mode = mode;
        self
    }

    /// Returns the embedding model identifier enrolled templates must carry, if bound.
    #[must_use]
    pub fn expected_embedding_model(&self) -> Option<&str> {
        self.expected_embedding_model.as_deref()
    }

    /// Returns the tracked spoof and `PasswordFailed` evidence writes (GitHub #310);
    /// `soos-daemon` drains them at shutdown
    /// within what is left of the connection drain budget (GitHub #287).
    #[must_use]
    pub const fn evidence_writes(&self) -> &BlockingTasks {
        &self.evidence_writes
    }

    /// Publishes into (and answers `LockState` from) `board` instead of a private board, so
    /// that the presence worker and the dispatcher share one snapshot (GitHub #380).
    #[must_use]
    pub fn with_lock_state_board(mut self, board: LockStateBoard) -> Self {
        self.lock_state = board;
        self
    }

    /// Shares `trust` (face authentication suspended after a camera change, GitHub #491) with
    /// the presence worker and the re-arm monitor. Without it the dispatcher keeps a private
    /// trust (suspended on a camera change until restart).
    #[must_use]
    pub fn with_camera_trust(mut self, trust: Arc<CameraTrust>) -> Self {
        self.camera_trust = trust;
        self
    }

    /// Admits sonar verdict reports into `board`, shared with the presence worker (GitHub #819
    /// PR 3). Without it every sonar report is refused and its connection dropped.
    #[must_use]
    pub fn with_sonar_board(mut self, board: SonarBoard) -> Self {
        self.sonar = Some(SonarIntake::new(board));
        self
    }

    /// Answers `RequestKind::TapUnlockNotice` from `board`, the record the tap driver writes
    /// after an accepted tap unlock (GitHub #684, the activity notice of `soos-remote`). Without
    /// it (tap unlock off, the default) the kind is answered with one fixed refusal.
    #[must_use]
    pub fn with_tap_notice_board(mut self, board: TapNoticeBoard) -> Self {
        self.tap_notice = Some(TapNoticeDesk::new(board));
        self
    }

    /// Answers `RequestKind::RemoteUnlockGate` from `board`, the rate limit the tap driver shares
    /// with the remote unlock (GitHub #684, owner decision of 2026-12-23). Without it (tap unlock
    /// off, the default) the kind is answered exactly like `RemoteUnlockPermit`.
    #[must_use]
    pub fn with_unlock_arbiter(mut self, board: UnlockArbiterBoard) -> Self {
        self.unlock_arbiter = Some(board);
        self
    }

    /// Returns the lock-state board (GitHub #380).
    #[must_use]
    pub const fn lock_state_board(&self) -> &LockStateBoard {
        &self.lock_state
    }

    /// Overrides the monotonic clock function (used for simulation and test harnesses).
    #[must_use]
    pub fn with_clock_fn(mut self, clock_fn: fn() -> Result<u64, DaemonError>) -> Self {
        self.clock_fn = clock_fn;
        self
    }

    /// Overrides the `CLOCK_BOOTTIME` clock of the face consensus suspend guard (GitHub #532;
    /// test hook, production reads `CLOCK_BOOTTIME`).
    #[must_use]
    pub fn with_boot_clock_fn(mut self, boot_clock_fn: fn() -> Result<u64, DaemonError>) -> Self {
        self.boot_clock_fn = boot_clock_fn;
        self
    }

    /// Overrides the `CLOCK_REALTIME` clock of the escalating face back-off (GitHub #507),
    /// which drives the back-off clock domain deterministically for tests.
    #[must_use]
    pub fn with_unix_clock_fn(mut self, unix_clock_fn: fn() -> Result<u64, DaemonError>) -> Self {
        self.unix_clock_fn = unix_clock_fn;
        self
    }

    /// Shares `store` (the escalating presentation-attack back-off, GitHub #507, #515) with
    /// the presence worker. Without it the dispatcher keeps its own, independent store over
    /// `crate::backoff_store::DEFAULT_STATE_DIR`.
    #[must_use]
    pub fn with_face_backoff_store(mut self, store: Arc<FaceBackoffStore>) -> Self {
        self.face_backoff = store;
        self
    }

    /// Overrides the session validator (used for custom or mock session directories).
    #[must_use]
    pub fn with_session_validator(mut self, validator: SessionValidator) -> Self {
        self.session_policy = LocalSessionPolicy::from_validator(&validator);
        self.session_validator = validator;
        self
    }

    /// Overrides the local-session policy applied to `Auth` requests (GitHub #160).
    #[must_use]
    pub fn with_session_policy(mut self, policy: LocalSessionPolicy) -> Self {
        self.session_policy = policy;
        self
    }

    /// Configures the `[preview]` authorization policy (GitHub #143).
    ///
    /// Without this call the dispatcher keeps [`PreviewConfig::default`], which serves
    /// preview frames to a root peer only (fail-closed).
    #[must_use]
    pub fn with_preview_config(mut self, preview: PreviewConfig) -> Self {
        self.preview_limiter =
            tokio::sync::Mutex::new(RateLimiter::new(preview.rate_limit_config()));
        self.preview = preview;
        self
    }

    /// Test hook: overrides the source of `/proc/<pid>/cgroup` used to classify preview peers
    /// (GitHub #345). The default is `SystemLogind::with_paths(config.logind_sessions_dir,
    /// DEFAULT_PROC_ROOT)`, independent of `enforce_active_session`.
    #[must_use]
    pub fn with_preview_peer_source(mut self, source: Arc<dyn LogindSource>) -> Self {
        self.preview_peer_source = source;
        self
    }

    /// Test hook: which peers receive the detailed [`ReasonClass`] (GitHub #573). The
    /// default, and the only value the daemon binary uses, is [`ReasonDisclosure::RootOnly`];
    /// no configuration key selects another one.
    #[must_use]
    pub fn with_reason_disclosure(mut self, disclosure: ReasonDisclosure) -> Self {
        self.reason_disclosure = disclosure;
        self
    }

    /// Test hook: overrides the source of `/proc/<pid>/status` used to classify root peers
    /// (GitHub #558). The default is [`ProcPeerUidSource::default`].
    #[must_use]
    pub fn with_peer_uid_source(mut self, source: Arc<dyn PeerUidSource>) -> Self {
        self.peer_uid_source = source;
        self
    }

    /// Overrides the vision inference gate (slot count and initial latency estimate).
    ///
    /// Without this call the dispatcher uses [`InferenceGate::default`]
    /// (`MAX_CONCURRENT_INFERENCES` slots, `DEFAULT_INFERENCE_ESTIMATE_MS` estimate).
    #[must_use]
    pub fn with_inference_gate(mut self, gate: InferenceGate) -> Self {
        self.inference = gate;
        self
    }

    /// Returns the vision inference gate (GitHub #158).
    #[must_use]
    pub const fn inference_gate(&self) -> &InferenceGate {
        &self.inference
    }

    /// Configures the per-peer connection and event limits (`[peer_limits]`, GitHub #157).
    ///
    /// Without this call the dispatcher keeps [`PeerLimitsConfig::default`].
    #[must_use]
    pub fn with_peer_limits(mut self, limits: PeerLimitsConfig) -> Self {
        self.connection_limiter =
            PeerConnectionLimiter::new(self.config.max_concurrent_connections, &limits);
        self.event_gate = tokio::sync::Mutex::new(EventGate::new(&limits));
        self.peer_limits = limits;
        self
    }

    /// Overrides the subordinate UID source (default: [`DEFAULT_SUBUID_PATH`], GitHub #514).
    #[must_use]
    pub fn with_subordinate_id_source(mut self, source: SubordinateIdSource) -> Self {
        self.subordinate_ids = Arc::new(source);
        self
    }

    /// Overrides the connection-rejection log throttle (default: [`LogThrottle::default`],
    /// GitHub #521).
    #[must_use]
    pub fn with_rejection_log_throttle(mut self, throttle: LogThrottle) -> Self {
        self.rejection_log = throttle;
        self
    }

    /// Runs `emit` with the number of lines suppressed since the last emitted one, unless the
    /// rejection log budget of the current window is spent (GitHub #521).
    fn log_rejection(&self, emit: impl FnOnce(u64)) {
        if let LogPermit::Emit { suppressed } = self.rejection_log.permit() {
            emit(suppressed);
        }
    }

    /// Current subordinate UID ranges (GitHub #514) without file I/O on a Tokio worker: the
    /// published ranges while younger than [`SUBUID_RECHECK_INTERVAL_MS`], otherwise one
    /// bounded examination on the blocking pool. A failed or late examination keeps the last
    /// published ranges, the source's own "keep the last good set" rule.
    async fn subordinate_ranges(&self) -> Arc<SubordinateIdRanges> {
        let max_age = Duration::from_millis(SUBUID_RECHECK_INTERVAL_MS);
        if let Some(ranges) = self.subordinate_ids.cached_if_fresh(max_age) {
            return ranges;
        }
        let source = Arc::clone(&self.subordinate_ids);
        match timeout(
            Duration::from_millis(SUBUID_EXAMINE_TIMEOUT_MS),
            tokio::task::spawn_blocking(move || source.current()),
        )
        .await
        {
            Ok(Ok(ranges)) => ranges,
            Ok(Err(_)) | Err(_) => self.subordinate_ids.cached(),
        }
    }

    /// Serves one accepted connection and logs a failed handler through the rejection log
    /// throttle (the accept loop's entry point, GitHub #521).
    pub async fn serve_connection(&self, stream: UnixStream) {
        if let Err(err) = self.handle_connection(stream).await {
            self.log_rejection(|suppressed| {
                warn!(
                    error = %err,
                    suppressed,
                    "Connection handler finished with error"
                );
            });
        }
    }

    /// Returns the active per-peer limits.
    #[must_use]
    pub const fn peer_limits(&self) -> &PeerLimitsConfig {
        &self.peer_limits
    }

    /// Returns the active preview authorization policy.
    #[must_use]
    pub const fn preview_config(&self) -> &PreviewConfig {
        &self.preview
    }

    fn now_nanos(&self) -> Result<u64, DaemonError> {
        (self.clock_fn)()
    }

    /// `CLOCK_REALTIME` reading for the escalating face back-off (GitHub #507).
    fn unix_now_nanos(&self) -> Result<u64, DaemonError> {
        (self.unix_clock_fn)()
    }

    /// Holds a non-`Allow` verdict until the request floor so that response latency carries
    /// no information about what was presented to the camera (review VPAD-01, GitHub #631).
    ///
    /// The floor is the request deadline: `deadline.remaining` is the smaller of the client
    /// bound and the outer `connection_timeout` bound, so the hold can never push the
    /// response past either. `now` is a fresh [`Self::now_nanos`] falling back to
    /// `fallback_ns` (the step-7 reading) when the clock read fails. `Allow` is never held.
    async fn hold_denial_until_floor(
        &self,
        verdict: Verdict,
        deadline: RequestDeadline,
        fallback_ns: u64,
    ) {
        if !verdict_waits_for_floor(verdict) {
            return;
        }
        let now_ns = self.now_nanos().unwrap_or(fallback_ns);
        let remaining = deadline.remaining(now_ns);
        if !remaining.is_zero() {
            tokio::time::sleep(remaining).await;
        }
    }

    /// Records one presentation-attack veto against the escalating face back-off
    /// (GitHub #507), on the blocking pool (the set already used for evidence writes).
    ///
    /// `gate_unix_ns` is the `CLOCK_REALTIME` instant read by this request's back-off gate
    /// (step 8c-1). The veto is stamped with a fresh read when it succeeds (never earlier
    /// than the gate's), and with the gate's instant when it fails: a failed read never
    /// stamps the veto at `0`, where it would decay at once and lose the escalation.
    fn record_spoof_veto(&self, uid: u32, gate_unix_ns: u64) {
        let store = Arc::clone(&self.face_backoff);
        let unix_now_ns = self
            .unix_now_nanos()
            .map_or(gate_unix_ns, |now| now.max(gate_unix_ns));
        self.evidence_writes.spawn_blocking(move || {
            store.record_veto(uid, unix_now_ns);
        });
    }

    /// Returns the number of currently available concurrency permits (root view: permits
    /// reserved for root peers included).
    pub fn available_permits(&self) -> usize {
        self.connection_limiter.available()
    }

    /// Processes an incoming Unix domain stream through authentication,
    /// bounded reading, peer verification, and response generation.
    ///
    /// Admission is keyed on the kernel `SO_PEERCRED` UID (GitHub #157): a refused peer's
    /// stream is closed immediately, without reading or answering anything. An admitted
    /// connection serves at most `max_requests_per_connection` requests, is not read again
    /// once `max_connection_lifetime` has elapsed, and is closed right after an `Auth`
    /// response (one-shot).
    pub async fn handle_connection(&self, mut stream: UnixStream) -> Result<(), DaemonError> {
        let peer = match get_peer_credentials(&stream) {
            Ok(peer) => peer,
            Err(err) => {
                warn!(error = %err, "SO_PEERCRED lookup failed; closing connection");
                return Err(err);
            }
        };
        // GitHub #514: every UID inside a subordinate range is one shared account.
        let ranges = self.subordinate_ranges().await;
        let account = PeerAccount::classify(peer.uid, ranges.as_ref());
        // ADR 2026-10-12 (S-3): a UID at its regular cap may still open one auth-reserved
        // connection, usable only by one `Auth` request (preview clients never starve the
        // user-level lock screen).
        // GitHub #514: all subordinate UIDs share one bucket of one regular permit and never
        // get the reserve; for root and a regular account the UID entry points count the
        // peer exactly as `PeerAccount::of_uid` (equal to `account` outside the subordinate
        // case).
        let admitted = if account == PeerAccount::Subordinate {
            self.connection_limiter.try_acquire_account(account)
        } else if peer.uid == 0 {
            // GitHub #558: a setuid-root PAM host (sudo, su -, polkit-agent-helper-1) is an
            // euid-0 peer whatever account launched it; resolve its real UID to bound it
            // against its invoking account instead of the uncapped root path.
            let (origin, reason) =
                classify_root_peer_origin(peer.uid, peer.pid, self.peer_uid_source.as_ref());
            if let Some(reason) = reason {
                debug!(
                    peer_uid = peer.uid,
                    peer_pid = peer.pid,
                    reason = %reason,
                    "Root peer origin unresolved; admitting as a genuine root peer"
                );
            }
            self.connection_limiter.try_acquire_root(origin)
        } else {
            match self.connection_limiter.try_acquire(peer.uid) {
                Err(ConnectionRejection::PerUidCap) => self
                    .connection_limiter
                    .try_acquire_auth_reserve(peer.uid)
                    .map_err(|_| ConnectionRejection::PerUidCap),
                other => other,
            }
        };
        let permit = match admitted {
            Ok(permit) => permit,
            Err(rejection) => {
                self.log_rejection(|suppressed| {
                    warn!(
                        peer_uid = peer.uid,
                        reason = %rejection,
                        suppressed,
                        "Connection limit reached; closing connection"
                    );
                });
                return Err(DaemonError::ConcurrencyLimitReached);
            }
        };
        let admission = permit.class();
        if admission == AdmissionClass::AuthReserve {
            debug!(
                peer_uid = peer.uid,
                "Connection admitted on the auth-reserved permit"
            );
        }

        let opened_at = Instant::now();
        let mut requests_processed: usize = 0;
        let mut conn_state = ConnectionState::default();
        loop {
            if requests_processed >= self.peer_limits.max_requests_per_connection {
                self.log_rejection(|suppressed| {
                    info!(
                        peer_uid = peer.uid,
                        requests = requests_processed,
                        suppressed,
                        "Per-connection request cap reached; closing connection"
                    );
                });
                break;
            }
            if opened_at.elapsed() >= self.peer_limits.max_connection_lifetime {
                self.log_rejection(|suppressed| {
                    info!(
                        peer_uid = peer.uid,
                        requests = requests_processed,
                        suppressed,
                        "Connection lifetime cap reached; closing connection"
                    );
                });
                break;
            }

            // Phase 1: Request Reading & Processing Phase.
            // Bounded by connection_timeout. Strictly performs socket reading and pipeline computation,
            // producing a fully encoded in-memory response buffer (Option<Vec<u8>>).
            // Zero response bytes are written during this phase, guaranteeing that async cancellation
            // upon timeout will never leave partial response bytes on the wire.
            // GitHub #558: root peers and the auth reserve must deliver their first frame
            // quickly; later requests of a persistent connection keep `connection_timeout`.
            let first_frame_timeout = if requests_processed == 0 {
                first_request_timeout(peer.uid, admission)
            } else {
                None
            };
            let res = timeout(
                self.config.connection_timeout,
                self.read_and_process(
                    &mut stream,
                    peer,
                    account,
                    admission,
                    first_frame_timeout,
                    &mut conn_state,
                ),
            )
            .await;

            let output = match res {
                Ok(Ok(output)) => {
                    requests_processed = requests_processed.saturating_add(1);
                    output
                }
                Ok(Err(DaemonError::Io(e))) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    // Client disconnected cleanly.
                    break;
                }
                Ok(Err(e)) => {
                    return Err(e);
                }
                Err(_) => {
                    if requests_processed == 0 {
                        self.log_rejection(|suppressed| {
                            warn!(peer_uid = peer.uid, suppressed, "Connection timed out");
                        });
                        return Err(DaemonError::Timeout);
                    } else {
                        // After servicing requests, client went idle past timeout; disconnect gracefully.
                        debug!("Persistent connection timed out while idle");
                        break;
                    }
                }
            };

            // Phase 1b (GitHub #817, `[hwkey] mode` only): the PIN blind relay and the key
            // assertion, after the gates and the face path, each step under its own bound
            // (the PIN entry under `KEY_PIN_ENTRY_TIMEOUT_MS`, every other step under
            // `connection_timeout`). The final verdict is written in Phase 2; a failed
            // connection ends without an answer (`PAM_IGNORE` in the PAM module).
            let mut output = output;
            let face_success = output.face_success.take();
            // The factor behind an `Allow` (GitHub #921): the relay names its own.
            let mut opened_by = output.key_relay.is_none().then_some(UnlockMethod::Face);
            if let (Some(start), Some(unlock)) =
                (output.key_relay.take(), self.hwkey_unlock.as_ref())
            {
                match unlock
                    .run(
                        &mut stream,
                        start,
                        self.account_name_fn,
                        self.config.connection_timeout,
                        &mut opened_by,
                    )
                    .await
                {
                    Ok((verdict, reason)) => {
                        // A key `Allow` is a successful owner authentication: it restarts the
                        // dead-man countdown, and only now does a deferred face scan of
                        // `key_and_face` read as recognized (review MINOR-4).
                        let end = if verdict == Verdict::Allow {
                            if let Some(ref rule) = self.dead_man {
                                rule.record_success();
                            }
                            ScanEnd::Recognized
                        } else {
                            ScanEnd::NotRecognized
                        };
                        if let Some(scan) = face_success {
                            scan.finish(end, self.now_nanos().ok());
                        }
                        output.encoded_response = Some(self.build_response(
                            peer.uid,
                            start.request_id,
                            verdict,
                            reason,
                        )?);
                    }
                    Err(RelayAborted) => break,
                }
            }

            // Phase 2: Response Transmission Phase.
            // Runs outside the request processing timeout. Writes the pre-encoded response frame
            // atomically using a dedicated write timeout to prevent slow client stalls.
            if let Some(ref encoded_resp) = output.encoded_response {
                // GitHub #921: noted after the answer, so that it can never delay one, with a
                // time read before it. A failed write or clock notes nothing.
                let yes = match (output.session_uid, opened_by) {
                    (Some(uid), Some(method))
                        if face_outcome(encoded_resp) == Some(FaceOutcome::Matched) =>
                    {
                        (self.boot_clock_fn)().ok().map(|at| (uid, method, at))
                    }
                    _ => None,
                };
                self.write_response(&mut stream, encoded_resp).await?;
                if let Some((uid, method, boot_ns)) = yes {
                    self.unlock_grants.record(uid, method, boot_ns);
                }
            }

            if let Some(err) = output.completion_error {
                return Err(err);
            }

            if output.one_shot || admission == AdmissionClass::AuthReserve {
                debug!("Auth request served; closing one-shot connection");
                break;
            }
        }

        drop(permit);
        Ok(())
    }

    async fn read_and_process(
        &self,
        stream: &mut UnixStream,
        peer: PeerCredentials,
        account: PeerAccount,
        admission: AdmissionClass,
        first_frame_timeout: Option<Duration>,
        conn_state: &mut ConnectionState,
    ) -> Result<ProcessedOutput, DaemonError> {
        let ConnectionState {
            preview: preview_state,
            sonar_seq,
        } = conn_state;
        // Start of the outer `connection_timeout` window for this request: every later budget
        // (camera wake, consensus loop, inference admission) is measured from here (#159).
        let request_started = Instant::now();

        // Step 1: Peer credentials were extracted once via SO_PEERCRED at admission.

        // Steps 2-3: bounded frame read. The first frame of a root peer or of an auth-reserved
        // connection must be complete within `first_request_timeout` (nested inside the outer
        // `connection_timeout`; ADR 2026-10-12 S-3, GitHub #558).
        let body_buffer = if let Some(window) = first_frame_timeout {
            // The auth-reserved connection keeps its named window (ADR 2026-10-12 S-3); it
            // equals `first_request_timeout(_, AuthReserve)`.
            let read = if admission == AdmissionClass::AuthReserve {
                timeout(
                    Duration::from_millis(AUTH_RESERVE_FIRST_REQUEST_TIMEOUT_MS),
                    read_client_frame(stream),
                )
                .await
            } else {
                timeout(window, read_client_frame(stream)).await
            };
            match read {
                Ok(read) => read?,
                Err(_) => {
                    self.log_rejection(|suppressed| {
                        warn!(
                            peer_uid = peer.uid,
                            suppressed,
                            "Connection sent no complete first request in time; closing connection"
                        );
                    });
                    return Err(DaemonError::Timeout);
                }
            }
        } else {
            read_client_frame(stream).await?
        };

        // Step 3b (GitHub #819 PR 3): a sonar report is not a client message
        // (`decode_client_message` refuses its tag); it is decoded and admitted on its own path,
        // never on the auth-reserved connection, and is never answered.
        if body_buffer.last() == Some(&MESSAGE_TAG_SONAR_REPORT) {
            let decoded = decode_sonar_report(&body_buffer);
            drop(body_buffer);
            let report = match decoded {
                Ok(report) if admission != AdmissionClass::AuthReserve => report,
                Ok(_) => {
                    return Err(DaemonError::Protocol(
                        "Only Auth is admitted on the auth-reserved connection".into(),
                    ))
                }
                Err(err) => {
                    self.log_rejection(|suppressed| {
                        warn!(
                            peer_uid = peer.uid,
                            error = %err,
                            suppressed,
                            "Rejected sonar report; closing connection"
                        );
                    });
                    return Err(DaemonError::Protocol(format!(
                        "Rejected sonar report: {err}"
                    )));
                }
            };
            self.handle_sonar_report(peer.uid, account, report, sonar_seq)
                .await?;
            return Ok(ProcessedOutput {
                encoded_response: None,
                completion_error: None,
                one_shot: false,
                key_relay: None,
                face_success: None,
                session_uid: None,
            });
        }

        // Step 4: Classify the frame by protocol rule (GitHub #204 / DMN-15): the message tag
        // trailer selects the type; a legacy untagged frame is accepted only when it decodes
        // exactly as one type. A frame decoding as both is rejected, never guessed.
        let classified = decode_client_message(&body_buffer);
        drop(body_buffer);
        let message = match classified {
            Ok((message, format)) => {
                if format == FrameFormat::Legacy {
                    debug!("Accepted legacy untagged client message");
                }
                message
            }
            Err(err) => {
                self.log_rejection(|suppressed| {
                    warn!(
                        peer_uid = peer.uid,
                        error = %err,
                        suppressed,
                        "Rejected client message; closing connection"
                    );
                });
                return Err(DaemonError::Protocol(format!(
                    "Rejected client frame: {err}"
                )));
            }
        };

        // An auth-reserved connection serves exactly one `Auth` request: anything else is
        // refused before any processing, without an answer (ADR 2026-10-12 S-3).
        if admission == AdmissionClass::AuthReserve
            && !matches!(&message, ClientMessage::Request(req) if req.kind == RequestKind::Auth)
        {
            self.log_rejection(|suppressed| {
                warn!(
                    peer_uid = peer.uid,
                    suppressed,
                    "Non-Auth message on the auth-reserved connection; closing connection"
                );
            });
            return Err(DaemonError::Protocol(
                "Only Auth is admitted on the auth-reserved connection".into(),
            ));
        }

        match message {
            ClientMessage::Request(req) => {
                let one_shot = req.kind == RequestKind::Auth;
                let auth = one_shot.then_some((req.request_id, req.uid_hint));
                let session_uid = (one_shot
                    && !soos_protocol::service::is_elevation_service(&req.service))
                .then_some(req.uid_hint);
                let mut res = self
                    .handle_request(peer.uid, peer.pid, req, request_started, preview_state)
                    .await?;
                let face_success = res.face_success.take();
                // GitHub #817: with a key mode, the answer of the face path (or of the gates
                // alone in `key_only`) decides whether the key relay runs.
                let key_relay = match (auth, self.hwkey_unlock.as_ref()) {
                    (Some((request_id, uid)), Some(unlock)) if res.completion_error.is_none() => {
                        let face = if res.encoded_response.is_empty() {
                            None
                        } else {
                            face_outcome(&res.encoded_response)
                        };
                        let skipped = res.encoded_response.is_empty();
                        match unlock.wants_key(face) {
                            Some(face) if skipped == unlock.skips_face() => Some(KeyRelayStart {
                                request_id,
                                uid,
                                face,
                            }),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                let encoded_response = if key_relay.is_some() || res.encoded_response.is_empty() {
                    None
                } else {
                    Some(res.encoded_response)
                };
                Ok(ProcessedOutput {
                    encoded_response,
                    completion_error: res.completion_error,
                    one_shot,
                    // A deferred face success without a relay is dropped (abandoned, reads
                    // `Idle`); it only exists in `key_and_face`, where a matched face always
                    // goes on to the key.
                    face_success: key_relay.is_some().then_some(face_success).flatten(),
                    key_relay,
                    session_uid,
                })
            }
            ClientMessage::Event(event) => {
                self.handle_event(account, peer.uid, event).await?;
                Ok(ProcessedOutput {
                    encoded_response: None,
                    completion_error: None,
                    one_shot: false,
                    key_relay: None,
                    face_success: None,
                    session_uid: None,
                })
            }
        }
    }

    /// Admits one sonar verdict report (GitHub #819 PR 3, `crate::sonar_report`): the sonar is
    /// on, the peer is an unprivileged, non-subordinate UID, the clocks read, the per-UID quota
    /// holds, the peer UID owns a local seat session, and the sequence grows on this connection.
    /// The verdict is then kept under the peer's `SO_PEERCRED` UID with its `CLOCK_BOOTTIME`
    /// receive time. Every refusal drops the connection without an answer; nothing else
    /// happens (no attempt, no camera, no session call).
    async fn handle_sonar_report(
        &self,
        peer_uid: u32,
        account: PeerAccount,
        report: SonarReport,
        last_seq: &mut Option<u32>,
    ) -> Result<(), DaemonError> {
        let refusal = self
            .admit_sonar_report(peer_uid, account, &report, last_seq)
            .await;
        if let Err(refusal) = refusal {
            // A report while the sonar is off, or from root or a subordinate account, is a
            // probe or a misconfiguration worth seeing: warning (throttled, no report content).
            let visible = matches!(
                refusal,
                SonarRefusal::Disabled | SonarRefusal::PeerNotAllowed
            );
            self.log_rejection(|suppressed| {
                if visible {
                    warn!(
                        peer_uid,
                        reason = refusal.as_str(),
                        suppressed,
                        "Sonar report refused; closing connection"
                    );
                } else {
                    debug!(
                        peer_uid,
                        reason = refusal.as_str(),
                        suppressed,
                        "Sonar report refused; closing connection"
                    );
                }
            });
            return Err(DaemonError::Protocol(format!(
                "Sonar report refused: {}",
                refusal.as_str()
            )));
        }
        Ok(())
    }

    async fn admit_sonar_report(
        &self,
        peer_uid: u32,
        account: PeerAccount,
        report: &SonarReport,
        last_seq: &mut Option<u32>,
    ) -> Result<(), SonarRefusal> {
        let Some(intake) = self.sonar.as_ref() else {
            return Err(SonarRefusal::Disabled);
        };
        if peer_uid == 0 || account == PeerAccount::Subordinate {
            return Err(SonarRefusal::PeerNotAllowed);
        }
        let now_ns = self.now_nanos().map_err(|_| SonarRefusal::Clock)?;
        let boot_ns = (self.boot_clock_fn)().map_err(|_| SonarRefusal::Clock)?;
        if !intake.within_quota(peer_uid, now_ns).await {
            return Err(SonarRefusal::RateLimited);
        }
        let validator = self.session_validator.clone();
        let local_seat = tokio::time::timeout(
            Duration::from_millis(SONAR_SESSION_CHECK_TIMEOUT_MS),
            tokio::task::spawn_blocking(move || validator.has_local_seat_session(peer_uid)),
        )
        .await;
        if !matches!(local_seat, Ok(Ok(true))) {
            return Err(SonarRefusal::NoLocalSession);
        }
        if !advance_sequence(last_seq, report) {
            return Err(SonarRefusal::Sequence);
        }
        intake
            .board()
            .record(peer_uid, keep_verdict(report.verdict), boot_ns);
        debug!(
            peer_uid,
            verdict = report.verdict.class(),
            "Sonar report admitted"
        );
        Ok(())
    }

    /// Applies a `PasswordSucceeded` event: forgets the escalating face back-off of the
    /// event's target UID, terminal "password required" state included (GitHub #507, owner
    /// ruling of 2026-12-03). Returns whether an entry was reset.
    ///
    /// Accepted **only from a root peer** (`peer_uid == 0`, the kernel `SO_PEERCRED` UID) and
    /// only for the UID the event names: a reset any peer can send is forgeable (caveat
    /// `G202-01`), and an unprivileged peer is exactly the attacker the escalation exists to
    /// stop. The event carries no credential: a PAM module reports that a non-face
    /// credential was accepted, never the credential.
    pub async fn apply_password_succeeded(&self, peer_uid: u32, event: &Event) -> bool {
        if event.kind != EventKind::PasswordSucceeded {
            return false;
        }
        if peer_uid != 0 {
            debug!(
                peer_uid,
                "Ignoring a back-off reset report from an unprivileged peer"
            );
            return false;
        }
        let Some(target_uid) = event.uid else {
            debug!("Ignoring a back-off reset report without a target UID");
            return false;
        };
        // A non-face credential accepted by a root PAM peer is a successful owner
        // authentication: it restarts the dead-man countdown (GitHub #570, batch 9 / #486), for
        // an account with an enrolled face only (GitHub #925): the countdown is device-wide. A
        // failed lookup restarts nothing (fail closed).
        if let (Some(rule), Some(pipe)) = (&self.dead_man, &self.pipeline) {
            if matches!(pipe.biometric_store.exists(target_uid), Ok(true)) {
                rule.record_success();
            }
        }
        let store = Arc::clone(&self.face_backoff);
        // The encoded state does not depend on the clock; a failed read must not block a
        // reset (it only relaxes a refusal the owner earned back with a password).
        let now_unix_ns = self.unix_now_nanos().unwrap_or(0);
        let reset = tokio::task::spawn_blocking(move || store.reset(target_uid, now_unix_ns)).await;
        if matches!(reset, Ok(true)) {
            info!(
                target_uid,
                "Face back-off reset after a password success from a root peer"
            );
            true
        } else {
            false
        }
    }

    async fn handle_event(
        &self,
        account: PeerAccount,
        peer_uid: u32,
        event: Event,
    ) -> Result<(), DaemonError> {
        if event.version != CURRENT_VERSION {
            self.log_rejection(|suppressed| {
                warn!(
                    peer_uid,
                    version = event.version,
                    suppressed,
                    "Unsupported event version"
                );
            });
            return Err(DaemonError::Protocol("Unsupported event version".into()));
        }
        if event.kind == EventKind::PasswordSucceeded {
            self.apply_password_succeeded(peer_uid, &event).await;
            return Ok(());
        }
        if event.kind != EventKind::PasswordFailed {
            return Ok(());
        }

        // GitHub #529: with evidence enabled, the camera is checked before any quota is
        // consumed, so events sent while no capture exists cannot use up the quota that a
        // later failure (camera warm) needs. `latest_frame` only clones an `Arc`.
        let evidence_pipe = self
            .pipeline
            .as_ref()
            .filter(|pipe| pipe.evidence_store.config().enabled);
        let frame = match evidence_pipe {
            Some(pipe) => match pipe.camera.latest_frame() {
                Some(frame) => Some(frame),
                None => {
                    self.log_rejection(|suppressed| {
                        warn!(
                            peer_uid,
                            suppressed, "No camera capture available for evidence snapshot"
                        );
                    });
                    return Ok(());
                }
            },
            None => None,
        };

        let now_ns = match self.now_nanos() {
            Ok(ns) => ns,
            Err(err) => {
                warn!(error = %err, "Monotonic clock unavailable; dropping event");
                return Ok(());
            }
        };
        // Trust model (ADR 2026-09-30, refined by ADR 2026-11-20): remote-login services never
        // capture; an unprivileged peer reports only for itself and only from a local seat
        // session; quotas are per account, and per PAM service and target UID for root peers.
        // The gate decides under its mutex without I/O: the seat predicate only records which
        // UID must own a local seat session (asked after the quota, as before). The logind
        // directory scan then runs on the blocking pool after the mutex is released (candid
        // review of 2026-12-02); a failed or late scan means no seat session (fail closed).
        let mut seat_check: Option<u32> = None;
        let mut admitted =
            self.event_gate
                .lock()
                .await
                .admit(account, peer_uid, &event, now_ns, |uid| {
                    seat_check = Some(uid);
                    true
                });
        if let (Ok(_), Some(uid)) = (&admitted, seat_check) {
            let validator = self.session_validator.clone();
            let seat = timeout(
                Duration::from_millis(EVENT_SEAT_CHECK_TIMEOUT_MS),
                tokio::task::spawn_blocking(move || validator.has_local_seat_session(uid)),
            )
            .await;
            if !matches!(seat, Ok(Ok(true))) {
                admitted = Err(EventDrop::NoLocalSeatSession);
            }
        }
        let capture = match admitted {
            Ok(capture) => capture,
            Err(reason) => {
                if reason == EventDrop::RemoteService {
                    debug!(
                        peer_uid,
                        "Event from a remote-login service; no evidence capture"
                    );
                } else {
                    self.log_rejection(|suppressed| {
                        warn!(
                            peer_uid,
                            claimed_uid = ?event.uid,
                            reason = reason.as_str(),
                            suppressed,
                            "Dropping auth failure event"
                        );
                    });
                }
                return Ok(());
            }
        };
        info!(
            peer_uid = peer_uid,
            target_uid = capture.target_uid,
            "Processing telemetry auth failure event"
        );
        if let (Some(pipe), Some(frame)) = (evidence_pipe, frame) {
            // GitHub #310: encryption, fsync and the retention `flock` are blocking; run them
            // on the blocking pool, tracked in the same set as the spoof evidence writes so
            // that shutdown drains them, and never on a Tokio worker. GitHub #514/#529: these
            // captures leave the last slots of both daily caps to the reasons the daemon
            // observed itself.
            let store = Arc::clone(&pipe.evidence_store);
            let headroom = CapHeadroom::fraction(
                store.config().daily_cap_per_uid,
                store.daily_cap_total(),
                EVIDENCE_HEADROOM_DIVISOR,
            );
            let target_uid = capture.target_uid;
            let reason = capture.reason;
            self.evidence_writes.spawn_blocking(move || {
                store_evidence_capture(&store, target_uid, &reason, &frame, headroom);
            });
        }

        Ok(())
    }

    /// The gates of the security key path (GitHub #817 PR 3, review MAJOR-1), run in step 7a
    /// for every key mode before the key can be reached: the shadow password lock (the 8b'''
    /// rule: `Undeterminable` never refuses), one attempt reserved in the per-UID limit (8c),
    /// and the presentation-attack back-off (8c-1, which ends in "password required"). A
    /// refusal is the answer of the face path's own gate. Without a pipeline nothing is
    /// authorized (the face path's fail-closed rule).
    async fn key_path_gates(
        &self,
        req: &Request,
        now_ns: u64,
    ) -> Result<(), (Verdict, ReasonClass)> {
        let Some(ref pipe) = self.pipeline else {
            return Err((Verdict::Unavailable, ReasonClass::InternalError));
        };
        let recorded_account = match pipe.biometric_store.get(req.uid_hint) {
            Ok(Some(template)) => template.account.clone(),
            _ => None,
        };
        let password_lock = check_password_lock(
            recorded_account.as_deref(),
            req.uid_hint,
            self.account_name_fn,
            self.password_lock_fn,
        )
        .await;
        if password_lock == PasswordLock::Locked {
            self.log_rejection(|suppressed| {
                warn!(
                    uid = req.uid_hint,
                    suppressed, "Target account's password is locked; refusing the security key"
                );
            });
            return Err((Verdict::Unavailable, ReasonClass::PolicyRefused));
        }
        {
            let mut engine = pipe.policy.write().await;
            if let Err(err) = engine.record_attempt(req.uid_hint, now_ns) {
                self.log_rejection(|suppressed| {
                    warn!(
                        uid = req.uid_hint,
                        error = %err,
                        suppressed,
                        "UID has exceeded rate limit quota; refusing the security key"
                    );
                });
                return Err((Verdict::ProtocolError, ReasonClass::RateLimited));
            }
        }
        let Ok(unix_now_ns) = self.unix_now_nanos() else {
            return Err((Verdict::Unavailable, ReasonClass::InternalError));
        };
        if let BackoffDecision::CoolingDown { .. } =
            self.face_backoff.check(req.uid_hint, unix_now_ns)
        {
            self.log_rejection(|suppressed| {
                warn!(
                    uid = req.uid_hint,
                    suppressed, "Presentation-attack back-off active; refusing the security key"
                );
            });
            return Err((Verdict::ProtocolError, ReasonClass::RateLimited));
        }
        Ok(())
    }

    async fn handle_request(
        &self,
        peer_uid: u32,
        peer_pid: Option<i32>,
        req: Request,
        request_started: Instant,
        preview_state: &mut PreviewPeerState,
    ) -> Result<ResponseOutput, DaemonError> {
        // Step 5a: Wire protocol validation (version and bounded fields)
        if let Err(val_err) = req.validate() {
            self.log_rejection(|suppressed| {
                warn!(
                    peer_uid,
                    error = %val_err,
                    suppressed,
                    "Request wire validation failed; rejecting with ProtocolError"
                );
            });
            let encoded = self.build_response(
                peer_uid,
                req.request_id,
                Verdict::ProtocolError,
                ReasonClass::MalformedRequest,
            )?;
            return Ok(ResponseOutput {
                encoded_response: encoded,
                completion_error: Some(DaemonError::Validation(val_err)),
                face_success: None,
            });
        }

        // Step 5b: Diagnostic status query (non-biometric)
        if req.kind == RequestKind::Status {
            let status = self.health.snapshot();
            let status_resp = StatusResponse {
                version: CURRENT_VERSION,
                socket_ready: status.socket_ready,
                camera_ready: status.camera_ready,
                models_verified: status.models_verified,
                is_healthy: status.is_healthy,
                pid: std::process::id(),
                uptime_secs: self.start_time.elapsed().as_secs(),
                memory_locked: self.health.memory_locked(),
            };
            let encoded = Zeroizing::new(encode(&status_resp)?);
            debug!("Generated diagnostic status response");
            return Ok(ResponseOutput {
                encoded_response: encoded,
                completion_error: None,
                face_success: None,
            });
        }

        // Step 6: Verify peer credentials against request
        let peer_cred = nix::unistd::Uid::from_raw(peer_uid);
        let cred_struct = crate::peercred::PeerCredentials {
            uid: peer_cred.as_raw(),
            gid: 0,
            pid: peer_pid,
        };
        if let Err(err) = verify_peer_credentials(&cred_struct, req.uid_hint) {
            let (verdict, reason_class) = match err {
                DaemonError::UidMismatch {
                    peer_uid,
                    requested_uid,
                } => {
                    self.log_rejection(|suppressed| {
                        warn!(
                            peer_uid = peer_uid,
                            target_uid = requested_uid,
                            suppressed,
                            "Peer UID mismatch detected; rejecting"
                        );
                    });
                    (Verdict::ProtocolError, ReasonClass::UidMismatch)
                }
                _ => (Verdict::ProtocolError, ReasonClass::MalformedRequest),
            };
            let encoded = self.build_response(peer_uid, req.request_id, verdict, reason_class)?;
            return Ok(ResponseOutput {
                encoded_response: encoded,
                completion_error: None,
                face_success: None,
            });
        }

        // Step 6d: Read-only lock-screen state (GitHub #380): answered from the snapshot,
        // after wire validation and the SO_PEERCRED check, before any pipeline step.
        // `LockStateFace` (GitHub #840) is the same read path with the face-in-view bit.
        if matches!(
            req.kind,
            RequestKind::LockState | RequestKind::LockStateFace
        ) {
            let with_face = req.kind == RequestKind::LockStateFace;
            return self
                .handle_lock_state_request(peer_uid, req.uid_hint, req.request_id, with_face)
                .await;
        }

        // Step 6d0: The lost-mode sign of the lock screen (GitHub #908): read-only, after wire
        // validation and the SO_PEERCRED check, under the lock-screen quota.
        if req.kind == RequestKind::LostModeSign {
            return self.handle_lost_mode_sign(peer_uid, req.request_id).await;
        }

        // Step 6d0b: The last yes for the account (GitHub #921): read-only, same place and quota.
        if req.kind == RequestKind::LastUnlock {
            return self
                .handle_last_unlock(peer_uid, req.uid_hint, req.request_id)
                .await;
        }

        // Step 6d': Lost mode (security review 2026-11-10, PPHY-02 / GitHub #570): arms the
        // latch for `req.uid_hint`, after wire validation and the SO_PEERCRED check, before
        // any pipeline step. Deliberately not gated by the local-session policy below: the
        // owner must be able to arm it from a session they no longer physically hold (see
        // `crate::lost_mode` and §6 of `AI/architect_spec_face_service_scope.md`).
        if req.kind == RequestKind::LostMode {
            return self.handle_lost_mode_request(peer_uid, req.uid_hint, req.request_id);
        }

        // Step 6d'': Remote unlock permit (GitHub #817, owner decision of 2026-12-19): the
        // companion asks right before `UnlockSession`; answered from `[hwkey] mode` alone, after
        // wire validation and the SO_PEERCRED check, before any pipeline step.
        if req.kind == RequestKind::RemoteUnlockPermit {
            return self.handle_remote_unlock_permit(peer_uid, req.uid_hint, req.request_id);
        }

        // Step 6d''-bis: Remote unlock gate (GitHub #684, owner decision of 2026-12-23): the
        // permit above plus the rate limit shared with the tap unlock; answered after wire
        // validation and the SO_PEERCRED check, before any pipeline step.
        if req.kind == RequestKind::RemoteUnlockGate {
            return self.handle_remote_unlock_gate(peer_uid, req.uid_hint, req.request_id);
        }

        // Step 6d''': Tap unlock notice (GitHub #684): the companion polls the record of the
        // accepted tap unlocks of `req.uid_hint` to send the activity notice; answered after
        // wire validation and the SO_PEERCRED check, before any pipeline step. Read-only.
        if req.kind == RequestKind::TapUnlockNotice {
            return self
                .handle_tap_unlock_notice(peer_uid, req.uid_hint, req.request_id)
                .await;
        }

        // Step 6b: Local-session policy (GitHub #160): a root peer must be tied to its own
        // active, local, seat-attached session of the target UID; fails closed.
        let session_check = if req.kind == RequestKind::Auth {
            self.session_policy
                .authorize_auth(&cred_struct, req.uid_hint)
        } else {
            Ok(())
        };
        if let Err(denial) = session_check {
            self.log_rejection(|suppressed| {
                warn!(
                    peer_uid = peer_uid,
                    target_uid = req.uid_hint,
                    reason = denial.as_str(),
                    suppressed,
                    "Local-session policy refused auth request; password fallback"
                );
            });
            let encoded = self.build_response(
                peer_uid,
                req.request_id,
                Verdict::ProtocolError,
                ReasonClass::UidMismatch,
            )?;
            return Ok(ResponseOutput {
                encoded_response: encoded,
                completion_error: None,
                face_success: None,
            });
        }

        // Step 6c: Camera preview stream (GitHub #143): served only after kernel peer
        // verification, explicit authorization, session validation and rate limiting.
        if req.kind == RequestKind::PreviewFrame {
            return self
                .handle_preview_request(peer_uid, peer_pid, &req, preview_state)
                .await;
        }

        // Step 6e: Lost mode (security review 2026-11-10, PPHY-02 / GitHub #570): an armed
        // latch stops every `Auth` before the deadline check, the rate-limit reservation and
        // any camera wake. Only `Auth` reaches this point (every other kind has already
        // returned above).
        if req.kind == RequestKind::Auth {
            // The opt-in dead-man rule is evaluated first: an expired window arms the latch
            // now, so this very request is refused (GitHub #570, batch 9 / #486).
            let dead_man_engaged = self.dead_man.as_ref().is_some_and(|rule| rule.enforce());
            let latch_engaged = self.lost_mode.as_ref().is_some_and(LostMode::is_engaged);
            if dead_man_engaged || latch_engaged {
                self.log_rejection(|suppressed| {
                    warn!(
                        uid = req.uid_hint,
                        suppressed,
                        "Lost mode is armed; refusing face authentication (password fallback)"
                    );
                });
                let encoded = self.build_response(
                    peer_uid,
                    req.request_id,
                    Verdict::Unavailable,
                    ReasonClass::PolicyRefused,
                )?;
                return Ok(ResponseOutput {
                    encoded_response: encoded,
                    completion_error: None,
                    face_success: None,
                });
            }
        }

        // Step 6e'': Proximity gate (GitHub #683): the owner's paired phone must be near for a
        // face `Auth` of any service, `sudo`, `su` and polkit included (owner decision of
        // 2026-12-12; it only restricts). Bluetooth off or broken ignores the gate (the runner
        // logs that once). A refusal costs no attempt, no camera wake and no capture, and its
        // wire answer is the generic policy refusal: nothing tells the lock screen why.
        if req.kind == RequestKind::Auth {
            if let Some(GateDecision::Refuse(reason)) = self
                .proximity
                .as_ref()
                .map(|gate| gate.check(GatePath::Face))
            {
                self.log_rejection(|suppressed| {
                    warn!(
                        uid = req.uid_hint,
                        reason = reason.as_str(),
                        suppressed,
                        "Proximity gate: the paired phone is not near; refusing face \
                         authentication (password fallback)"
                    );
                });
                let encoded = self.build_response(
                    peer_uid,
                    req.request_id,
                    Verdict::Unavailable,
                    ReasonClass::PolicyRefused,
                )?;
                return Ok(ResponseOutput {
                    encoded_response: encoded,
                    completion_error: None,
                    face_success: None,
                });
            }
        }

        // Step 6f: Elevation policy (security review 2026-11-10, DIPC-04 / GitHub #512). With
        // the shipped default (`[auth] elevation = "deny"`, owner ruling, `AI/DECISIONS.md`
        // ADR 2026-12-03) every face `Auth` whose service is not a known login or lock screen
        // (allow list, GitHub #927) is refused before any pipeline step: the daemon is the
        // trust boundary, a caller that sets `service` itself gains nothing. Only an owner who
        // wrote `elevation = "allow"` lets the others reach the match. The name in the log is
        // the peer's, hence `?`, which escapes it. This check is additive-only: it can never
        // grant what the local-session and SO_PEERCRED checks above did not already allow
        // (see §7 of `AI/architect_spec_face_service_scope.md`).
        if req.kind == RequestKind::Auth
            && self.auth.elevation == ElevationPolicy::Deny
            && !self.auth.accepts_face(&req.service)
        {
            self.log_rejection(|suppressed| {
                warn!(
                    uid = req.uid_hint,
                    service = ?req.service,
                    suppressed,
                    "[auth] elevation = deny refuses face authentication for a service that is \
                     not a known login or lock screen; password fallback (daemon.toml: add a \
                     lock screen to [auth] extra_face_services, or set [auth] elevation = \
                     \"allow\" for every service, sudo included)"
                );
            });
            let encoded = self.build_response(
                peer_uid,
                req.request_id,
                Verdict::Unavailable,
                ReasonClass::PolicyRefused,
            )?;
            return Ok(ResponseOutput {
                encoded_response: encoded,
                completion_error: None,
                face_success: None,
            });
        }

        // Step 7: Monotonic deadline propagation check
        let now_ns = match self.now_nanos() {
            Ok(ns) => ns,
            Err(err) => {
                warn!(
                    error = %err,
                    "Failed to query monotonic clock; returning Unavailable"
                );
                let encoded = self.build_response(
                    peer_uid,
                    req.request_id,
                    Verdict::Unavailable,
                    ReasonClass::InternalError,
                )?;
                return Ok(ResponseOutput {
                    encoded_response: encoded,
                    completion_error: Some(err),
                    face_success: None,
                });
            }
        };

        if req.deadline_monotonic_ns > 0 && now_ns >= req.deadline_monotonic_ns {
            self.log_rejection(|suppressed| {
                warn!(
                    now_ns = now_ns,
                    deadline = req.deadline_monotonic_ns,
                    suppressed,
                    "Request exceeded monotonic deadline before processing"
                );
            });
            let encoded = self.build_response(
                peer_uid,
                req.request_id,
                Verdict::Unavailable,
                ReasonClass::Timeout,
            )?;
            return Ok(ResponseOutput {
                encoded_response: encoded,
                completion_error: None,
                face_success: None,
            });
        }

        // Step 7a (GitHub #817, review MAJOR-1 of PR 3): with a key mode, the gates of the key
        // path run here, before any mode can leave for the key (7b for `key_only`, a camera
        // refusal of 8b'' for `fallback`): the shadow password lock (8b''', PSTKB-01 / #579),
        // the per-UID attempt reservation (8c, then skipped below: one attempt per request)
        // and the presentation-attack back-off (8c-1). Every earlier gate (5a to 7) already
        // ran. `off` never gets here, so its answers are unchanged.
        let mut attempt_reserved = false;
        if req.kind == RequestKind::Auth && self.hwkey_unlock.is_some() {
            match self.key_path_gates(&req, now_ns).await {
                Ok(()) => attempt_reserved = true,
                Err((verdict, reason)) => {
                    let encoded = self.build_response(peer_uid, req.request_id, verdict, reason)?;
                    return Ok(ResponseOutput {
                        encoded_response: encoded,
                        completion_error: None,
                        face_success: None,
                    });
                }
            }
        }

        // Step 7b (GitHub #817, `[hwkey] mode = key_only`): every gate passed; the face is
        // not used and the key decides alone. The empty answer tells `read_and_process` to run
        // the key relay; it is never written.
        if req.kind == RequestKind::Auth
            && self
                .hwkey_unlock
                .as_ref()
                .is_some_and(|unlock| unlock.skips_face())
        {
            return Ok(ResponseOutput {
                encoded_response: Zeroizing::new(Vec::new()),
                completion_error: None,
                face_success: None,
            });
        }

        // Step 8: Full pipeline processing
        if let Some(ref pipe) = self.pipeline {
            // PAM priority over the presence scanner (GitHub #323): this request is
            // registered as interactive demand until it returns (every return path).
            let _interactive = self.inference.register_interactive();

            // Single request deadline (GitHub #159), computed once and threaded through the
            // camera wake wait and the consensus loop: min(client deadline, request start +
            // connection_timeout), each minus the response write margin.
            let deadline = RequestDeadline::compute(
                now_ns,
                req.deadline_monotonic_ns,
                request_started,
                self.config.connection_timeout,
            );

            // 8a: Fetch the enrolled template once, BEFORE the attempt reservation and the
            // camera wake (GitHub #298). The lookup result is kept as-is and answered below,
            // after the reservation, so a missing template or a store error keeps counting
            // as an attempt exactly as before (GitHub #200 / DMN-10).
            let template_lookup = pipe.biometric_store.get(req.uid_hint);

            // 8b: Refuse a template enrolled with another embedding model or of another
            // vector length (GitHub #182, #278) before the reservation, the camera wake and
            // any capture (GitHub #298). Such a template can never authenticate (no
            // inference runs), so it consumes no attempt and never turns the camera on.
            if let (Some(expected), Ok(Some(enrolled_template))) =
                (self.expected_embedding_model.as_deref(), &template_lookup)
            {
                let binding = classify_template(
                    expected,
                    pipe.vision.embedding_dimension(),
                    &enrolled_template.model_id,
                    enrolled_template.embedding.len(),
                );
                if binding == TemplateModelBinding::Foreign {
                    self.log_rejection(|suppressed| {
                        warn!(
                            uid = req.uid_hint,
                            template_model = ?enrolled_template.model_id,
                            template_dimension = enrolled_template.embedding.len(),
                            loaded_model = %expected,
                            suppressed,
                            "Enrolled template was recorded with a different embedding model; \
                             re-enrollment required, returning Unavailable"
                        );
                    });
                    let encoded = self.build_response(
                        peer_uid,
                        req.request_id,
                        Verdict::Unavailable,
                        ReasonClass::ModelUnavailable,
                    )?;
                    return Ok(ResponseOutput {
                        encoded_response: encoded,
                        completion_error: None,
                        face_success: None,
                    });
                }
            }

            // 8b': Refuse a template whose recorded account no longer owns the UID (GitHub
            // #499, BSTO-01: account deleted, UID reused by another account), before the
            // reservation, the camera wake and any capture. Such a template never
            // authenticates anyone; a template without an account name (written before the
            // binding) keeps its behaviour and triggers no lookup.
            if let Ok(Some(enrolled_template)) = &template_lookup {
                let binding = check_template_account(
                    enrolled_template.account.as_deref(),
                    req.uid_hint,
                    self.account_name_fn,
                )
                .await;
                if !binding.is_usable() {
                    self.log_rejection(|suppressed| {
                        warn!(
                            uid = req.uid_hint,
                            binding = ?binding,
                            suppressed,
                            "Enrolled template belongs to an account that no longer owns this \
                             UID; re-enrollment required, returning Unavailable"
                        );
                    });
                    let encoded = self.build_response(
                        peer_uid,
                        req.request_id,
                        Verdict::Unavailable,
                        ReasonClass::InternalError,
                    )?;
                    return Ok(ResponseOutput {
                        encoded_response: encoded,
                        completion_error: None,
                        face_success: None,
                    });
                }
            }

            // 8b'': Face authentication suspended after a camera change at runtime (GitHub
            // #491): refused before the reservation, the camera wake and any capture, until
            // this account's next unlock or login without the face. The counter read here is
            // compared again after the consensus.
            let camera_epoch = pipe.camera.identity_changes();
            if self.camera_trust.sync(camera_epoch) {
                crate::camera_trust::warn_suspended();
            }
            if !self.camera_trust.face_allowed(req.uid_hint, camera_epoch) {
                self.log_rejection(|suppressed| {
                    warn!(
                        uid = req.uid_hint,
                        suppressed,
                        "Face authentication is suspended after a camera change until this \
                         account's next password unlock or login; returning Unavailable"
                    );
                });
                let encoded = self.build_response(
                    peer_uid,
                    req.request_id,
                    Verdict::Unavailable,
                    ReasonClass::CameraUnavailable,
                )?;
                return Ok(ResponseOutput {
                    encoded_response: encoded,
                    completion_error: None,
                    face_success: None,
                });
            }

            // 8b''': Refuse a target account whose shadow password is locked (`passwd -l`,
            // `usermod -L`; security review 2026-11-10, PSTKB-01 / GitHub #579), before the
            // reservation, the camera wake and any capture. `Undeterminable` (no shadow line,
            // a malformed entry, a lookup timeout) never refuses: the `Auth` path must keep
            // working for NSS-only and `systemd-homed` accounts, which have no `/etc/shadow`
            // line at all (see `AI/architect_spec_face_service_scope.md` §4).
            let recorded_account = match &template_lookup {
                Ok(Some(enrolled_template)) => enrolled_template.account.as_deref(),
                _ => None,
            };
            let password_lock = check_password_lock(
                recorded_account,
                req.uid_hint,
                self.account_name_fn,
                self.password_lock_fn,
            )
            .await;
            if password_lock == PasswordLock::Locked {
                self.log_rejection(|suppressed| {
                    warn!(
                        uid = req.uid_hint,
                        suppressed,
                        "Target account's password is locked; refusing face authentication \
                         (password fallback already refuses this account)"
                    );
                });
                let encoded = self.build_response(
                    peer_uid,
                    req.request_id,
                    Verdict::Unavailable,
                    ReasonClass::PolicyRefused,
                )?;
                return Ok(ResponseOutput {
                    encoded_response: encoded,
                    completion_error: None,
                    face_success: None,
                });
            }

            // 8c: Atomic attempt reservation (GitHub #200 / DMN-10). The per-UID limit is
            // checked AND recorded under one write-lock acquisition, before any camera or
            // vision work: concurrent requests cannot all pass the same remaining attempt,
            // and a request that ends early (not enrolled, store error, camera down,
            // cancelled) still counts. Only a foreign template (8b) or a template of another
            // account (8b') is answered before it.
            // A rejected reservation fails fast without waking the camera. With a key mode the
            // attempt was already reserved in 7a.
            if !attempt_reserved {
                let mut engine = pipe.policy.write().await;
                if let Err(err) = engine.record_attempt(req.uid_hint, now_ns) {
                    self.log_rejection(|suppressed| {
                        warn!(
                            uid = req.uid_hint,
                            error = %err,
                            suppressed,
                            "UID has exceeded rate limit quota; rejecting request immediately"
                        );
                    });
                    let encoded = self.build_response(
                        peer_uid,
                        req.request_id,
                        Verdict::ProtocolError,
                        ReasonClass::RateLimited,
                    )?;
                    return Ok(ResponseOutput {
                        encoded_response: encoded,
                        completion_error: None,
                        face_success: None,
                    });
                }
            }

            // 8c-1: Escalating presentation-attack back-off (GitHub #507). Checked after the
            // attempt reservation (a probe during a cool-down still costs an attempt of the
            // shared window) and before the camera wake, so a cool-down never turns the
            // camera on. Not held (`hold_denial_until_floor`): it does not depend on what was
            // presented to the camera, no scan has started yet, and holding it would let a
            // refused peer pin a connection slot for a full deadline each time. An unreadable
            // `CLOCK_REALTIME` fails closed (`Unavailable`/`InternalError`, so `PAM_IGNORE`):
            // read as `0`, every recorded cool-down would look long expired.
            let unix_now_ns = match self.unix_now_nanos() {
                Ok(ns) => ns,
                Err(err) => {
                    self.log_rejection(|suppressed| {
                        warn!(
                            error = %err,
                            suppressed,
                            "Failed to read CLOCK_REALTIME for the face back-off; returning Unavailable"
                        );
                    });
                    let encoded = self.build_response(
                        peer_uid,
                        req.request_id,
                        Verdict::Unavailable,
                        ReasonClass::InternalError,
                    )?;
                    return Ok(ResponseOutput {
                        encoded_response: encoded,
                        completion_error: None,
                        face_success: None,
                    });
                }
            };
            if let BackoffDecision::CoolingDown {
                retry_after_ns,
                vetoes,
            } = self.face_backoff.check(req.uid_hint, unix_now_ns)
            {
                let password_required = self
                    .face_backoff
                    .password_required(req.uid_hint, unix_now_ns);
                self.log_rejection(|suppressed| {
                    warn!(
                        uid = req.uid_hint,
                        vetoes,
                        retry_after_ns,
                        password_required,
                        suppressed,
                        "Face authentication is refused after presentation-attack vetoes"
                    );
                });
                let encoded = self.build_response(
                    peer_uid,
                    req.request_id,
                    Verdict::ProtocolError,
                    ReasonClass::RateLimited,
                )?;
                return Ok(ResponseOutput {
                    encoded_response: encoded,
                    completion_error: None,
                    face_success: None,
                });
            }

            // 8d: Answer a missing template or a store error (attempt already recorded),
            // still before the camera wake.
            let enrolled_template = match template_lookup {
                Ok(Some(tmpl)) => tmpl,
                Ok(None) => {
                    // GitHub #521: every subordinate UID has its own attempt quota, so this
                    // line is bounded by the rejection throttle, not by the quota.
                    self.log_rejection(|suppressed| {
                        info!(
                            uid = req.uid_hint,
                            suppressed, "Target UID is not enrolled; returning Unavailable"
                        );
                    });
                    let encoded = self.build_response(
                        peer_uid,
                        req.request_id,
                        Verdict::Unavailable,
                        ReasonClass::InternalError,
                    )?;
                    return Ok(ResponseOutput {
                        encoded_response: encoded,
                        completion_error: None,
                        face_success: None,
                    });
                }
                Err(err) => {
                    self.log_rejection(|suppressed| {
                        warn!(
                            error = %err,
                            uid = req.uid_hint,
                            suppressed,
                            "Biometric store error retrieving template"
                        );
                    });
                    let encoded = self.build_response(
                        peer_uid,
                        req.request_id,
                        Verdict::Unavailable,
                        ReasonClass::InternalError,
                    )?;
                    return Ok(ResponseOutput {
                        encoded_response: encoded,
                        completion_error: None,
                        face_success: None,
                    });
                }
            };

            // 8d-0: Publish `Scanning` for the lock-screen state (GitHub #380). Every verdict
            // rendered from here on settles it; an early `?` return drops it (abandoned).
            let scan = self.lock_state.begin_scan(req.uid_hint, now_ns);

            // 8d-1: Notify activity to wake camera from auto-standby (current template only)
            pipe.camera.notify_activity();

            // 8d-2: If camera is resuming from auto-standby, wait up to 1000-1200ms for it to become ready
            let max_wake = if req.deadline_monotonic_ns > 0
                && req.deadline_monotonic_ns < u64::MAX
                && req.deadline_monotonic_ns > now_ns
            {
                let remaining =
                    Duration::from_nanos(req.deadline_monotonic_ns.saturating_sub(now_ns));
                remaining.min(Duration::from_millis(MAX_CAMERA_WAKE_WAIT_MS))
            } else {
                Duration::from_millis(DEFAULT_CAMERA_WAKE_WAIT_MS)
            };
            let max_wake = max_wake
                .min(
                    self.config
                        .connection_timeout
                        .saturating_sub(Duration::from_millis(100)),
                )
                .min(deadline.remaining(now_ns));

            if !wake_camera(&pipe.camera, max_wake).await {
                warn!("Camera is not ready; rejecting auth request");
                scan.finish(ScanEnd::NotRecognized, self.now_nanos().ok());
                self.hold_denial_until_floor(Verdict::Unavailable, deadline, now_ns)
                    .await;
                let encoded = self.build_response(
                    peer_uid,
                    req.request_id,
                    Verdict::Unavailable,
                    ReasonClass::CameraUnavailable,
                )?;
                return Ok(ResponseOutput {
                    encoded_response: encoded,
                    completion_error: None,
                    face_success: None,
                });
            }

            // 8e: Multi-frame PAD consensus loop (GitHub #147 / PAD-02), shared with the
            // presence auto-unlock scanner (GitHub #323, `consensus::run_face_consensus`).
            // Allow requires k consecutive passing captures (live at or above the PAD
            // threshold and matching at or above the cosine threshold) inside a bounded
            // window; any spoof-classified capture vetoes the whole request (fail closed).
            let consensus_ctx = ConsensusContext {
                camera: &pipe.camera,
                vision: &pipe.vision,
                inference: &self.inference,
                thresholds: *pipe.policy.read().await.thresholds(),
                clock: self.clock_fn,
                boot_clock: self.boot_clock_fn,
                priority: InferencePriority::Interactive,
                uid: req.uid_hint,
                min_face_ratio: soos_vision::MIN_FACE_RATIO_OFF,
            };
            // GitHub #840: the captures of this scan stamp its face-in-view bit.
            let run = observe_faces(
                scan.face_marker(),
                run_face_consensus(
                    &consensus_ctx,
                    enrolled_template.embedding.as_slice(),
                    deadline,
                ),
            )
            .await;

            drop(enrolled_template);

            let (
                decision,
                frames_evaluated,
                consecutive_passing,
                last_capture_stale,
                spoof_capture,
                inference_abandoned,
            ) = match run {
                ConsensusRun::Decided {
                    decision,
                    frames_evaluated,
                    consecutive_passing,
                    last_capture_stale,
                    spoof_capture,
                    inference_abandoned,
                    ..
                } => (
                    decision,
                    frames_evaluated,
                    consecutive_passing,
                    last_capture_stale,
                    spoof_capture,
                    inference_abandoned,
                ),
                ConsensusRun::Aborted {
                    verdict,
                    reason,
                    completion_error,
                } => {
                    // Outcome line of a reserved attempt (GitHub #521): bounded by the
                    // per-UID attempt quota of an enrolled account, never throttled.
                    info!(
                        uid = req.uid_hint,
                        verdict = ?verdict,
                        reason = ?reason,
                        "Face verification aborted before a decision"
                    );
                    scan.finish(ScanEnd::NotRecognized, self.now_nanos().ok());
                    self.hold_denial_until_floor(verdict, deadline, now_ns)
                        .await;
                    let encoded = self.build_response(peer_uid, req.request_id, verdict, reason)?;
                    return Ok(ResponseOutput {
                        encoded_response: encoded,
                        completion_error,
                        face_success: None,
                    });
                }
                ConsensusRun::Preempted => {
                    // An interactive run is never preempted; fail closed regardless.
                    warn!("Interactive consensus reported preemption; failing closed");
                    scan.finish(ScanEnd::NotRecognized, self.now_nanos().ok());
                    self.hold_denial_until_floor(Verdict::Unavailable, deadline, now_ns)
                        .await;
                    let encoded = self.build_response(
                        peer_uid,
                        req.request_id,
                        Verdict::Unavailable,
                        ReasonClass::InternalError,
                    )?;
                    return Ok(ResponseOutput {
                        encoded_response: encoded,
                        completion_error: None,
                        face_success: None,
                    });
                }
            };

            // 8f: Render the aggregate verdict. The attempt was already recorded by the
            // reservation in 8c (exactly one per request), so nothing is recorded here.
            let camera_changed = pipe.camera.identity_changes() != camera_epoch;
            let (final_verdict, final_reason) = match decision {
                // A camera change during the consensus (GitHub #491): the captures may come
                // from another device; never authorize.
                ConsensusDecision::Allow if camera_changed => {
                    warn!(
                        uid = req.uid_hint,
                        "The camera changed during face verification; refusing authentication"
                    );
                    (Verdict::Unavailable, ReasonClass::CameraUnavailable)
                }
                ConsensusDecision::Allow => {
                    info!(
                        uid = req.uid_hint,
                        captures_evaluated = frames_evaluated,
                        consecutive_live = consecutive_passing,
                        "Face verification consensus reached; authorizing authentication"
                    );
                    decision.verdict()
                }
                // VPAD-01 (#631): only a capture that passed PAD is slowed by the embedding, so
                // an inference cut off by the deadline must answer like a spoof veto, whatever
                // the captures before it showed.
                ConsensusDecision::Pending(_) if inference_abandoned => {
                    (Verdict::Deny, ReasonClass::ScoreBelowThreshold)
                }
                ConsensusDecision::Pending(_) if last_capture_stale => {
                    (Verdict::Unavailable, ReasonClass::StaleFrame)
                }
                // VPADB-01 (#634): an unfinished consensus whose last capture passed PAD
                // *and* matched must not be distinguishable from a non-match. `Unavailable`
                // stays for the cases that do not depend on what was presented: no capture
                // evaluated, a stale capture, an abort.
                ConsensusDecision::Pending(Some(FrameClass::Passing)) => {
                    (Verdict::Deny, ReasonClass::ScoreBelowThreshold)
                }
                ConsensusDecision::SpoofVetoed | ConsensusDecision::Pending(_) => {
                    decision.verdict()
                }
            };
            // Outcome line of a reserved attempt that reached no consensus (GitHub #521: the
            // per-response line is `debug` now). The spoof veto has its own line in the
            // consensus loop. Bounded by the attempt quota, never throttled.
            if matches!(decision, ConsensusDecision::Pending(_)) {
                info!(
                    uid = req.uid_hint,
                    captures_evaluated = frames_evaluated,
                    verdict = ?final_verdict,
                    reason = ?final_reason,
                    "Face verification reached no consensus; refusing authentication"
                );
            }

            // 8f-1: Settle the lock-screen state: only `Allow` is `Recognized` (read as
            // `Idle`); every other verdict collapses into `NotRecognized` (GitHub #380).
            // In `key_and_face` a matched face is not a success yet: the scan and the dead-man
            // record wait for the key (Phase 1b of `handle_connection`, review MINOR-4).
            let key_decides = final_verdict == Verdict::Allow
                && self
                    .hwkey_unlock
                    .as_ref()
                    .is_some_and(|unlock| unlock.mode() == KeyMode::KeyAndFace);
            let mut face_success = None;
            if key_decides {
                face_success = Some(scan);
            } else {
                let scan_end = if final_verdict == Verdict::Allow {
                    // A face `Allow` is a successful owner authentication: it restarts the
                    // dead-man countdown (GitHub #570, batch 9 / #486).
                    if let Some(ref rule) = self.dead_man {
                        rule.record_success();
                    }
                    ScanEnd::Recognized
                } else {
                    ScanEnd::NotRecognized
                };
                scan.finish(scan_end, self.now_nanos().ok());
            }

            // 8g: Opt-in spoof evidence (GitHub #261 / PAD-14): one snapshot of the capture
            // that vetoed the request, sealed off the response path. GitHub #507: the same
            // veto arms the escalating face back-off.
            if decision == ConsensusDecision::SpoofVetoed {
                self.capture_spoof_evidence(pipe, req.uid_hint, spoof_capture);
                self.record_spoof_veto(req.uid_hint, unix_now_ns);
            }

            if req.service.contains("gdm")
                || req.service.contains("lock")
                || req.service.contains("screen")
            {
                pipe.camera.notify_activity();
            }

            // VPAD-01 (#631): held after scan.finish and the spoof-evidence spawn, and
            // immediately before build_response stamps issued_monotonic_ns.
            self.hold_denial_until_floor(final_verdict, deadline, now_ns)
                .await;
            let encoded =
                self.build_response(peer_uid, req.request_id, final_verdict, final_reason)?;
            return Ok(ResponseOutput {
                encoded_response: encoded,
                completion_error: None,
                face_success,
            });
        }

        // Fail-closed fallback: never authorize authentication without an initialized pipeline
        self.log_rejection(|suppressed| {
            warn!(
                request_id = %short_request_id(&req.request_id),
                suppressed,
                "Rejecting authentication request: daemon pipeline is not initialized"
            );
        });
        let encoded = self.build_response(
            peer_uid,
            req.request_id,
            Verdict::Unavailable,
            ReasonClass::InternalError,
        )?;
        Ok(ResponseOutput {
            encoded_response: encoded,
            completion_error: None,
            face_success: None,
        })
    }

    /// Answers one `RequestKind::LostMode` request (security review 2026-11-10, PPHY-02 /
    /// GitHub #570).
    ///
    /// Runs after wire validation and the `SO_PEERCRED` check (step 6 above already proved
    /// `peer_uid` is root or equals `uid_hint`, exactly [`authorize_lost_mode`]'s own rule, so
    /// it is not re-checked here). Arming is idempotent and audited: a transition to armed
    /// logs one `warn` line naming both UIDs; an already-armed latch logs nothing, so a
    /// request loop cannot spam the journal (§6 of
    /// `AI/architect_spec_face_service_scope.md`). No `lost_mode` configured (every harness
    /// that never calls [`ConnectionDispatcher::with_lost_mode`]) answers
    /// `Unavailable`/`InternalError`.
    fn handle_lost_mode_request(
        &self,
        peer_uid: u32,
        uid_hint: u32,
        request_id: RequestId,
    ) -> Result<ResponseOutput, DaemonError> {
        let Some(ref lost_mode) = self.lost_mode else {
            let encoded = self.build_response(
                peer_uid,
                request_id,
                Verdict::Unavailable,
                ReasonClass::InternalError,
            )?;
            return Ok(ResponseOutput {
                encoded_response: encoded,
                completion_error: None,
                face_success: None,
            });
        };
        match lost_mode.arm() {
            Ok(LostModeArm::Armed) => {
                warn!(
                    peer_uid = peer_uid,
                    target_uid = uid_hint,
                    "Lost mode armed: face authentication and presence unlock are suspended \
                     until an administrator clears it"
                );
            }
            Ok(LostModeArm::ArmedUntilReboot) => {
                warn!(
                    peer_uid = peer_uid,
                    target_uid = uid_hint,
                    "Lost mode armed in the runtime directory only (the persistent latch could \
                     not be written): a reboot clears it"
                );
            }
            Ok(LostModeArm::AlreadyArmed) => {}
            Err(err) => {
                warn!(error = %err, "Failed to arm lost mode");
                let encoded = self.build_response(
                    peer_uid,
                    request_id,
                    Verdict::Unavailable,
                    ReasonClass::InternalError,
                )?;
                return Ok(ResponseOutput {
                    encoded_response: encoded,
                    completion_error: Some(err.into()),
                    face_success: None,
                });
            }
        }
        // `Verdict::Allow` here means "the latch is now armed", not a biometric match;
        // `ReasonClass::PolicyRefused` keeps the daemon log unambiguous that this is a policy
        // action. `Response::is_allow` is consulted only by the PAM `Auth` client, which never
        // sends `LostMode`.
        let encoded = self.build_response(
            peer_uid,
            request_id,
            Verdict::Allow,
            ReasonClass::PolicyRefused,
        )?;
        Ok(ResponseOutput {
            encoded_response: encoded,
            completion_error: None,
            face_success: None,
        })
    }

    /// Answers one `RequestKind::LostModeSign` request (GitHub #908, owner decision 4 of
    /// 2026-12-23): the per-peer-UID lock-screen quota (`ProtocolError`/`RateLimited` beyond it),
    /// then a `LostModeSignResponse` whose `show` is true only while the sign is on and the
    /// latch is armed, the contact line only then. Read-only: no attempt, no camera, no unlock,
    /// no arming (the dead-man rule is not evaluated here). Logged at `debug` only.
    async fn handle_lost_mode_sign(
        &self,
        peer_uid: u32,
        request_id: RequestId,
    ) -> Result<ResponseOutput, DaemonError> {
        let within_quota = match self.now_nanos() {
            Ok(now_ns) => self
                .lock_state_limiter
                .lock()
                .await
                .check_and_record(peer_uid, now_ns)
                .is_ok(),
            Err(_) => false,
        };
        if !within_quota {
            debug!(
                peer_uid = peer_uid,
                "Lost-mode sign request refused (quota or clock)"
            );
            let encoded = self.build_response(
                peer_uid,
                request_id,
                Verdict::ProtocolError,
                ReasonClass::RateLimited,
            )?;
            return Ok(ResponseOutput {
                encoded_response: encoded,
                completion_error: None,
                face_success: None,
            });
        }
        let engaged = self.lost_mode.as_ref().is_some_and(LostMode::is_engaged);
        let (show, contact) = self.lost_mode_sign.answer(engaged);
        let response = LostModeSignResponse {
            version: CURRENT_VERSION,
            request_id,
            marker: LOST_MODE_SIGN_MARKER,
            show,
            contact: contact.to_owned(),
        };
        Ok(ResponseOutput {
            encoded_response: Zeroizing::new(encode(&response)?),
            completion_error: None,
            face_success: None,
        })
    }

    /// Answers one `RequestKind::LastUnlock` request (GitHub #921): the lock-screen quota
    /// (`ProtocolError`/`RateLimited` beyond it), then the recent yes of `uid_hint`, which step 6
    /// proved to be the peer's own account (root: any). Read-only, and the same whatever the
    /// other settings and states of the daemon. Logged at `debug` only.
    async fn handle_last_unlock(
        &self,
        peer_uid: u32,
        uid_hint: u32,
        request_id: RequestId,
    ) -> Result<ResponseOutput, DaemonError> {
        let within_quota = match self.now_nanos() {
            Ok(now_ns) => self
                .lock_state_limiter
                .lock()
                .await
                .check_and_record(peer_uid, now_ns)
                .is_ok(),
            Err(_) => false,
        };
        let encoded_response = if within_quota {
            let now = (self.boot_clock_fn)().ok();
            Zeroizing::new(encode(&LastUnlockResponse {
                version: CURRENT_VERSION,
                request_id,
                marker: LAST_UNLOCK_MARKER,
                grant: now.and_then(|now| self.unlock_grants.view(uid_hint, now)),
            })?)
        } else {
            debug!(peer_uid, "Last unlock request refused (quota or clock)");
            self.build_response(
                peer_uid,
                request_id,
                Verdict::ProtocolError,
                ReasonClass::RateLimited,
            )?
        };
        Ok(ResponseOutput {
            encoded_response,
            completion_error: None,
            face_success: None,
        })
    }

    /// Answers one `RequestKind::RemoteUnlockPermit` request (GitHub #817, owner decision of
    /// 2026-12-19: "key required" means required everywhere).
    ///
    /// Runs after wire validation and the `SO_PEERCRED` check (step 6 proved `peer_uid` is root
    /// or equals `uid_hint`). No camera wake, no inference, no unlock. `Allow`/`PolicyRefused`
    /// means "the mode permits a remote unlock" (never a biometric match; `Response::is_allow` is
    /// consulted only by the PAM `Auth` client, which never sends this kind);
    /// `Deny`/`PolicyRefused` means the mode requires the security key. With tap unlock on
    /// (GitHub #684, owner decision of 2026-12-23) a permitting mode then passes
    /// [`Self::shared_unlock_limit`], which records a permit as an unlock attempt of `uid_hint`
    /// and may answer `Deny`/`RateLimited` or `Unavailable`/`RateLimited`; off, nothing is
    /// recorded. Logged at `debug` only, so a local request loop cannot flood the journal.
    fn handle_remote_unlock_permit(
        &self,
        peer_uid: u32,
        uid_hint: u32,
        request_id: RequestId,
    ) -> Result<ResponseOutput, DaemonError> {
        // GitHub #908 (owner decision 3 of 2026-12-23): lost mode means "password only"; the
        // remote unlock is refused first, before the key mode and the shared limit, and nothing
        // is recorded.
        if self.lost_mode_refuses() {
            return self.lost_mode_permit_refusal(peer_uid, uid_hint, request_id);
        }
        let verdict = if self.key_mode.allows_remote_unlock() {
            Verdict::Allow
        } else {
            debug!(
                peer_uid = peer_uid,
                target_uid = uid_hint,
                mode = self.key_mode.as_str(),
                "Remote unlock refused: the security key mode requires the key"
            );
            Verdict::Deny
        };
        // GitHub #684 (owner decision of 2026-12-23): with tap unlock on, the rate limit shared
        // with the tap path applies to this kind too, so a companion that asks with it (an
        // older one, or one whose `RemoteUnlockGate` connection was closed) cannot pass a tap
        // lockout. Older companions read these answers as errors and refuse (fail closed).
        let (verdict, reason) = match verdict {
            Verdict::Allow => self
                .shared_unlock_limit(peer_uid, uid_hint)
                .unwrap_or((Verdict::Allow, ReasonClass::PolicyRefused)),
            refused => (refused, ReasonClass::PolicyRefused),
        };
        let encoded = self.build_response(peer_uid, request_id, verdict, reason)?;
        Ok(ResponseOutput {
            encoded_response: encoded,
            completion_error: None,
            face_success: None,
        })
    }

    /// Whether lost mode refuses a remote unlock now (GitHub #908): the opt-in dead-man rule is
    /// evaluated first (an expired window arms the latch), then the latch in both locations,
    /// fail closed. No latch wired (harnesses): never.
    fn lost_mode_refuses(&self) -> bool {
        self.dead_man.as_ref().is_some_and(|rule| rule.enforce())
            || self.lost_mode.as_ref().is_some_and(LostMode::is_engaged)
    }

    /// The lost-mode refusal of both remote unlock permit kinds (GitHub #908, owner decision 3
    /// of 2026-12-23): `Unavailable`/`PolicyRefused`, which the companion answers with its
    /// existing `403 unlock_disabled`. Logged at `debug` only (no journal flood).
    fn lost_mode_permit_refusal(
        &self,
        peer_uid: u32,
        uid_hint: u32,
        request_id: RequestId,
    ) -> Result<ResponseOutput, DaemonError> {
        debug!(
            peer_uid = peer_uid,
            target_uid = uid_hint,
            "Remote unlock refused: lost mode is armed (password only)"
        );
        let encoded = self.build_response(
            peer_uid,
            request_id,
            Verdict::Unavailable,
            ReasonClass::PolicyRefused,
        )?;
        Ok(ResponseOutput {
            encoded_response: encoded,
            completion_error: None,
            face_success: None,
        })
    }

    /// The rate limit shared by the tap unlock and the remote unlock for a remote unlock of
    /// `uid_hint` the key mode permits (GitHub #684, owner decision of 2026-12-23, option A):
    /// `None` when it may go on (no board, tap unlock off: nothing is recorded; with a board the
    /// permit is recorded as an attempt of `uid_hint`), otherwise the refusal to answer:
    /// `Deny`/`RateLimited` within 2 s of an attempt of `uid_hint` on either path or while its
    /// tap unlock is in flight, `Unavailable`/`RateLimited` while its tap path is locked out,
    /// `Unavailable`/`InternalError` on a clock failure or a poisoned board (fail closed).
    fn shared_unlock_limit(&self, peer_uid: u32, uid_hint: u32) -> Option<(Verdict, ReasonClass)> {
        let board = self.unlock_arbiter.as_ref()?;
        let Ok(now_ns) = self.now_nanos() else {
            return Some((Verdict::Unavailable, ReasonClass::InternalError));
        };
        let now_ms = now_ns / 1_000_000;
        let refusal = match board.remote_permit(uid_hint, now_ms) {
            Some(RemoteGate::Open) => return None,
            Some(RemoteGate::RateLimited) => (Verdict::Deny, ReasonClass::RateLimited),
            Some(RemoteGate::LockedOut) => (Verdict::Unavailable, ReasonClass::RateLimited),
            None => (Verdict::Unavailable, ReasonClass::InternalError),
        };
        debug!(
            peer_uid = peer_uid,
            target_uid = uid_hint,
            "Remote unlock refused: the rate limit shared with the tap unlock"
        );
        Some(refusal)
    }

    /// Answers one `RequestKind::RemoteUnlockGate` request (GitHub #684, owner decision of
    /// 2026-12-23, option A; ADR 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the
    /// Paired Phone" item (16)).
    ///
    /// Runs after wire validation and the `SO_PEERCRED` check (step 6 proved `peer_uid` is root
    /// or equals `uid_hint`). The security key mode first, exactly as
    /// [`Self::handle_remote_unlock_permit`]; then [`Self::shared_unlock_limit`]; otherwise
    /// `Allow`/`PolicyRefused`. Since the permit kind applies the same limit, the two kinds
    /// answer alike; this one exists so that the companion can tell an older daemon (which
    /// closes the connection on it) and fall back. No camera, inference or unlock. Logged at
    /// `debug` only, so a local request loop cannot flood the journal.
    fn handle_remote_unlock_gate(
        &self,
        peer_uid: u32,
        uid_hint: u32,
        request_id: RequestId,
    ) -> Result<ResponseOutput, DaemonError> {
        let answer = |verdict, reason| -> Result<ResponseOutput, DaemonError> {
            Ok(ResponseOutput {
                encoded_response: self.build_response(peer_uid, request_id, verdict, reason)?,
                completion_error: None,
                face_success: None,
            })
        };
        // GitHub #908: lost mode refuses this kind first too, exactly like the permit kind.
        if self.lost_mode_refuses() {
            return self.lost_mode_permit_refusal(peer_uid, uid_hint, request_id);
        }
        if !self.key_mode.allows_remote_unlock() {
            debug!(
                peer_uid = peer_uid,
                target_uid = uid_hint,
                mode = self.key_mode.as_str(),
                "Remote unlock refused: the security key mode requires the key"
            );
            return answer(Verdict::Deny, ReasonClass::PolicyRefused);
        }
        let (verdict, reason) = self
            .shared_unlock_limit(peer_uid, uid_hint)
            .unwrap_or((Verdict::Allow, ReasonClass::PolicyRefused));
        answer(verdict, reason)
    }

    /// Answers one `RequestKind::TapUnlockNotice` request (GitHub #684, ADR 2026-12-19
    /// "Proximity Tap Unlock: Signed Challenge From the Paired Phone" item (15)).
    ///
    /// Runs after wire validation and the `SO_PEERCRED` check (step 6 proved `peer_uid` is root
    /// or equals `uid_hint`). With tap unlock off there is no desk: the answer is the fixed
    /// refusal `Deny`/`PolicyRefused` and no state is read. Otherwise: clock (error:
    /// `Unavailable`), the per-peer-UID quota (`ProtocolError`/`RateLimited` beyond it), then
    /// the record of `uid_hint` (the neutral record for a UID without a tap unlock). Read-only:
    /// no attempt, no camera wake, no inference, no unlock and no session lookup; the answer is
    /// never an authorization. Logged at `debug` only, so a local request loop cannot flood the
    /// journal.
    async fn handle_tap_unlock_notice(
        &self,
        peer_uid: u32,
        uid_hint: u32,
        request_id: RequestId,
    ) -> Result<ResponseOutput, DaemonError> {
        let refusal = |verdict, reason| -> Result<ResponseOutput, DaemonError> {
            Ok(ResponseOutput {
                encoded_response: self.build_response(peer_uid, request_id, verdict, reason)?,
                completion_error: None,
                face_success: None,
            })
        };
        let Some(desk) = self.tap_notice.as_ref() else {
            debug!(
                peer_uid = peer_uid,
                "Tap unlock notice not served: tap unlock is off"
            );
            return refusal(Verdict::Deny, ReasonClass::PolicyRefused);
        };
        let Ok(now_ns) = self.now_nanos() else {
            return refusal(Verdict::Unavailable, ReasonClass::InternalError);
        };
        let Some(record) = desk.read(peer_uid, uid_hint, now_ns).await else {
            debug!(
                peer_uid = peer_uid,
                "Tap unlock notice quota exceeded; refusing"
            );
            return refusal(Verdict::ProtocolError, ReasonClass::RateLimited);
        };
        let response = TapUnlockNoticeResponse {
            version: CURRENT_VERSION,
            request_id,
            sequence: record.sequence,
            last_unix_ms: record.last_unix_ms,
            phone: record.phone,
        };
        Ok(ResponseOutput {
            encoded_response: Zeroizing::new(encode(&response)?),
            completion_error: None,
            face_success: None,
        })
    }

    /// Answers one `RequestKind::LockState` request (GitHub #380, ADR 2026-10-13
    /// "Read-Only Lock-Screen State Channel").
    ///
    /// Runs after wire validation and the `SO_PEERCRED` check (an unprivileged peer only for
    /// its own UID). Order: clock (error: neutral answer, nothing recorded), the per-peer-UID
    /// quota (`ProtocolError`/`RateLimited` beyond it), the local seat session of `uid_hint`
    /// (none: neutral answer), then the snapshot view. Read-only: no attempt, no wake, no
    /// inference, no unlock.
    ///
    /// `with_face` (a `RequestKind::LockStateFace` request, GitHub #840): the answer is a
    /// `LockStateFaceResponse` whose face-in-view bit is read only for a UID with a local seat
    /// session (`false` in every neutral answer); otherwise the answer is unchanged.
    async fn handle_lock_state_request(
        &self,
        peer_uid: u32,
        uid_hint: u32,
        request_id: RequestId,
        with_face: bool,
    ) -> Result<ResponseOutput, DaemonError> {
        let Ok(now_ns) = self.now_nanos() else {
            if with_face {
                return encode_lock_state_face(LockStateView::neutral(), false, false);
            }
            return encode_lock_state(LockStateView::neutral(), false);
        };
        let within_quota = self
            .lock_state_limiter
            .lock()
            .await
            .check_and_record(peer_uid, now_ns)
            .is_ok();
        if !within_quota {
            debug!(
                peer_uid = peer_uid,
                "Lock-screen request quota exceeded; refusing"
            );
            let encoded = self.build_response(
                peer_uid,
                request_id,
                Verdict::ProtocolError,
                ReasonClass::RateLimited,
            )?;
            return Ok(ResponseOutput {
                encoded_response: encoded,
                completion_error: None,
                face_success: None,
            });
        }
        // The logind sessions scan is blocking directory I/O: run it on the blocking pool under
        // a bound; expiry or a failed job answers the neutral view.
        let validator = self.session_validator.clone();
        let local_seat = tokio::time::timeout(
            Duration::from_millis(LOCK_STATE_SESSION_CHECK_TIMEOUT_MS),
            tokio::task::spawn_blocking(move || validator.has_local_seat_session(uid_hint)),
        )
        .await;
        // The remote view flag (GitHub #763) is device-wide but, like the scan state, only
        // answered to a UID with a local seat session: the neutral answer carries `false`.
        let local = matches!(local_seat, Ok(Ok(true)));
        let (view, remote_view) = if local {
            (
                self.lock_state.view(uid_hint, now_ns),
                self.lock_state.remote_view_active(now_ns),
            )
        } else {
            (LockStateView::neutral(), false)
        };
        debug!(peer_uid = peer_uid, "Served lock-screen snapshot");
        if with_face {
            // GitHub #840: the face-in-view bit, like the scan state, only for a local seat.
            let face_in_view = local && self.lock_state.face_in_view(uid_hint, now_ns);
            return encode_lock_state_face(view, remote_view, face_in_view);
        }
        encode_lock_state(view, remote_view)
    }

    /// Seals the capture that vetoed a request as a presentation attack into the evidence
    /// store (GitHub #261 / PAD-14).
    ///
    /// Opt-in: nothing happens unless `[pipeline.evidence] enabled` is set. The write runs
    /// on the blocking pool without delaying the `Deny`/`PadFailed` response, tracked in
    /// [`ConnectionDispatcher::evidence_writes`] so that shutdown can drain it (GitHub
    /// #287); the evidence store enforces `daily_cap_per_uid`, the global daily cap,
    /// encryption and retention. At most one snapshot per request: the consensus loop stops
    /// at the first spoof.
    fn capture_spoof_evidence(
        &self,
        pipe: &PipelineComponents,
        target_uid: u32,
        capture: Option<Arc<Frame>>,
    ) {
        if !pipe.evidence_store.config().enabled {
            return;
        }
        let Some(frame) = capture else {
            warn!(
                uid = target_uid,
                "No spoof capture retained for the evidence snapshot"
            );
            return;
        };
        info!(
            uid = target_uid,
            "Presentation attack vetoed the request; capturing evidence snapshot"
        );
        let store = Arc::clone(&pipe.evidence_store);
        self.evidence_writes.spawn_blocking(move || {
            store_evidence_capture(
                &store,
                target_uid,
                PAD_FAILED_EVIDENCE_REASON,
                &frame,
                CapHeadroom::NONE,
            );
        });
    }

    /// Authorizes and serves one `RequestKind::PreviewFrame` request.
    ///
    /// Order of checks (each one fails closed with zero pixel bytes on the wire):
    /// 1. `authorize_preview`: root peer, or `enabled` + allow-listed + `peer_uid == uid_hint`;
    /// 2. unprivileged peer: origin from the peer cgroup, classified once per connection
    ///    (unreadable or malformed refuses, GitHub #345);
    /// 3. the remote companion (`soos-remote.service`) is refused unless `remote_view`;
    /// 4. unprivileged peer: a local seat session of the peer UID (the root `Auth` predicate,
    ///    ADR 2026-10-07 LC-3a), then its placement on every request (its own local seat
    ///    session, or its own user manager without a remote session of the UID; ADR
    ///    2026-10-12 S-5);
    /// 5. per-peer-UID rate limit (`[preview] max_requests_per_sec`), root included.
    ///
    /// Only then is the camera woken (`notify_activity`) and the latest capture copied.
    async fn handle_preview_request(
        &self,
        peer_uid: u32,
        peer_pid: Option<i32>,
        req: &Request,
        preview_state: &mut PreviewPeerState,
    ) -> Result<ResponseOutput, DaemonError> {
        if let Err(denied) = authorize_preview(&self.preview, peer_uid, req.uid_hint) {
            self.log_rejection(|suppressed| {
                warn!(
                    peer_uid = peer_uid,
                    target_uid = req.uid_hint,
                    reason = %denied,
                    suppressed,
                    "Preview request refused by authorization policy"
                );
            });
            let encoded = self.build_response(
                peer_uid,
                req.request_id,
                Verdict::ProtocolError,
                ReasonClass::UidMismatch,
            )?;
            return Ok(ResponseOutput {
                encoded_response: encoded,
                completion_error: None,
                face_success: None,
            });
        }

        let (origin, placement) = if peer_uid == 0 {
            (PreviewPeerOrigin::Local, PeerPlacement::Other)
        } else if let (Some(origin), Some(placement)) =
            (preview_state.origin, preview_state.placement.clone())
        {
            (origin, placement)
        } else {
            match self.classify_preview_peer(peer_uid, peer_pid) {
                Ok((origin, placement)) => {
                    preview_state.origin = Some(origin);
                    preview_state.placement = Some(placement.clone());
                    (origin, placement)
                }
                Err(_) => {
                    self.log_rejection(|suppressed| {
                        warn!(
                            peer_uid = peer_uid,
                            suppressed,
                            "Preview peer cgroup unreadable or malformed; refusing preview request"
                        );
                    });
                    return self.refuse_preview(peer_uid, req);
                }
            }
        };

        if origin == PreviewPeerOrigin::RemoteCompanion && !self.preview.remote_view {
            self.log_rejection(|suppressed| {
                warn!(
                    peer_uid = peer_uid,
                    suppressed,
                    "Preview request from soos-remote refused: [preview] remote_view is false"
                );
            });
            return self.refuse_preview(peer_uid, req);
        }

        if peer_uid != 0 && !self.session_validator.has_local_seat_session(peer_uid) {
            self.log_rejection(|suppressed| {
                warn!(
                    peer_uid = peer_uid,
                    suppressed,
                    "Preview peer has no active local seat session; refusing preview request"
                );
            });
            let encoded = self.build_response(
                peer_uid,
                req.request_id,
                Verdict::ProtocolError,
                ReasonClass::UidMismatch,
            )?;
            return Ok(ResponseOutput {
                encoded_response: encoded,
                completion_error: None,
                face_success: None,
            });
        }

        // 6c-2a (ADR 2026-10-12, S-5): the peer process itself must run in a local seat
        // session of its UID, or under its own user manager while the UID owns no remote
        // session. Evaluated on every request: the session may end or turn remote.
        if peer_uid != 0 {
            if let Err(denial) = self
                .session_policy
                .authorize_preview_placement(peer_uid, &placement)
            {
                self.log_rejection(|suppressed| {
                    warn!(
                        peer_uid = peer_uid,
                        reason = denial.as_str(),
                        suppressed,
                        "Preview peer placement refused; refusing preview request"
                    );
                });
                return self.refuse_preview(peer_uid, req);
            }
        }

        let now_ns = match self.now_nanos() {
            Ok(ns) => ns,
            Err(err) => {
                warn!(error = %err, "Failed to query monotonic clock; refusing preview request");
                let encoded = self.build_response(
                    peer_uid,
                    req.request_id,
                    Verdict::Unavailable,
                    ReasonClass::InternalError,
                )?;
                return Ok(ResponseOutput {
                    encoded_response: encoded,
                    completion_error: Some(err),
                    face_success: None,
                });
            }
        };

        {
            let mut limiter = self.preview_limiter.lock().await;
            if let Err(err) = limiter.check_and_record(peer_uid, now_ns) {
                self.log_rejection(|suppressed| {
                    warn!(
                        peer_uid = peer_uid,
                        error = %err,
                        suppressed,
                        "Preview request quota exceeded; refusing preview request"
                    );
                });
                let encoded = self.build_response(
                    peer_uid,
                    req.request_id,
                    Verdict::ProtocolError,
                    ReasonClass::RateLimited,
                )?;
                return Ok(ResponseOutput {
                    encoded_response: encoded,
                    completion_error: None,
                    face_success: None,
                });
            }
        }

        let Some(ref pipe) = self.pipeline else {
            let preview_resp = PreviewResponse {
                version: CURRENT_VERSION,
                sequence: 0,
                width: 0,
                height: 0,
                format: PREVIEW_FORMAT_EMPTY,
                timestamp_monotonic_ns: 0,
                data: Vec::new(),
            };
            let encoded = Zeroizing::new(encode_preview(&preview_resp)?);
            return Ok(ResponseOutput {
                encoded_response: encoded,
                completion_error: None,
                face_success: None,
            });
        };

        pipe.camera.notify_activity();
        // GitHub #763: an admitted soos-remote view request raises the device-wide remote view
        // flag of the lock-state snapshot before any pixel is read, so an adapter shows it
        // within one of its poll intervals of the view start (ADR 2026-12-12 "On-Screen Remote
        // View Indicator").
        if origin == PreviewPeerOrigin::RemoteCompanion {
            self.lock_state.mark_remote_view(now_ns);
        }
        if !pipe.camera.is_ready() {
            let max_wake = self
                .config
                .connection_timeout
                .saturating_sub(Duration::from_millis(100))
                .min(Duration::from_millis(1000));
            let wake_start = Instant::now();
            while !pipe.camera.is_ready() && wake_start.elapsed() < max_wake {
                tokio::time::sleep(Duration::from_millis(15)).await;
            }
        }

        let empty_preview = || PreviewResponse {
            version: CURRENT_VERSION,
            sequence: 0,
            width: 0,
            height: 0,
            format: PREVIEW_FORMAT_EMPTY,
            timestamp_monotonic_ns: 0,
            data: Vec::new(),
        };
        let preview_resp = if let Some(captured) = pipe.camera.latest_frame() {
            // Frames wider than the preview width or above the 2 MiB preview budget are
            // downscaled; unconvertible ones become an explicit empty image (GitHub #196).
            // The remote companion has no image decoder: it receives Grey, YUYV or RGB24
            // within 640x480 (ADR 2026-10-12, S-8d).
            let mut image = if origin == PreviewPeerOrigin::RemoteCompanion {
                remote_preview_image_for_frame(&captured)
            } else {
                preview_image_for_frame(&captured)
            };
            PreviewResponse {
                version: CURRENT_VERSION,
                sequence: captured.sequence,
                width: image.width,
                height: image.height,
                format: image.format,
                timestamp_monotonic_ns: captured.timestamp_mono_ns,
                data: std::mem::take(&mut image.data),
            }
        } else {
            empty_preview()
        };

        // `PreviewResponse` zeroizes its pixel buffer on drop; the encoded copy is wrapped
        // in `Zeroizing` so both copies are erased once written to the peer. An oversize
        // payload is answered with an empty preview instead of closing the connection.
        let encoded = match encode_preview(&preview_resp) {
            Ok(bytes) => Zeroizing::new(bytes),
            Err(CodecError::MessageTooLarge { .. }) => {
                self.log_rejection(|suppressed| {
                    warn!(
                        peer_uid = peer_uid,
                        suppressed,
                        "Preview frame exceeds the preview message limit; sending an empty preview"
                    );
                });
                Zeroizing::new(encode_preview(&empty_preview())?)
            }
            Err(err) => return Err(err.into()),
        };
        debug!(peer_uid = peer_uid, "Generated preview response");
        if origin == PreviewPeerOrigin::RemoteCompanion
            && !preview_resp.data.is_empty()
            && !preview_state.first_frame_announced
        {
            preview_state.first_frame_announced = true;
            info!(
                peer_uid = peer_uid,
                "Remote camera view: first preview frame served to soos-remote on this connection"
            );
        }
        Ok(ResponseOutput {
            encoded_response: encoded,
            completion_error: None,
            face_success: None,
        })
    }

    /// Classifies the origin and the placement of an unprivileged preview peer from one read
    /// of its `/proc/<pid>/cgroup`.
    fn classify_preview_peer(
        &self,
        peer_uid: u32,
        peer_pid: Option<i32>,
    ) -> Result<(PreviewPeerOrigin, PeerPlacement), PreviewPeerError> {
        let pid = peer_pid
            .filter(|pid| *pid > 0)
            .ok_or(PreviewPeerError::MissingPid)?;
        let content = self
            .preview_peer_source
            .cgroup_of_pid(pid)
            .map_err(|_| PreviewPeerError::Unreadable)?
            .ok_or(PreviewPeerError::Unreadable)?;
        let origin = classify_preview_peer_cgroup(&content, peer_uid)?;
        let placement =
            classify_peer_placement(&content).map_err(|_| PreviewPeerError::Malformed)?;
        Ok((origin, placement))
    }

    /// Standard preview refusal: `ProtocolError` / `UidMismatch`, zero pixel bytes.
    fn refuse_preview(&self, peer_uid: u32, req: &Request) -> Result<ResponseOutput, DaemonError> {
        let encoded = self.build_response(
            peer_uid,
            req.request_id,
            Verdict::ProtocolError,
            ReasonClass::UidMismatch,
        )?;
        Ok(ResponseOutput {
            encoded_response: encoded,
            completion_error: None,
            face_success: None,
        })
    }

    /// Encodes one `Response`, stamping it from the dispatcher's monotonic clock through
    /// [`stamp_response`] (GitHub #258).
    fn build_response(
        &self,
        peer_uid: u32,
        request_id: RequestId,
        verdict: Verdict,
        reason_class: ReasonClass,
    ) -> Result<Zeroizing<Vec<u8>>, DaemonError> {
        // GitHub #573: the detailed reason stays in the daemon log; a non-root peer gets the
        // disclosed one (no PAD-versus-match oracle on the wire).
        if reason_class != disclosed_reason(self.reason_disclosure, peer_uid, reason_class) {
            debug!(peer_uid, reason = ?reason_class, "Detailed reason withheld from a non-root peer");
        }
        let reason_class = disclosed_reason(self.reason_disclosure, peer_uid, reason_class);
        let resp = stamp_response(request_id, verdict, reason_class, self.now_nanos());

        // GitHub #521: one line per response would let any peer flood the journal; the
        // security outcomes have their own lines (consensus, spoof veto, refusals).
        debug!(
            verdict = ?resp.verdict,
            reason = ?resp.reason_class,
            "Rendered authentication response"
        );

        encode(&resp).map(Zeroizing::new).map_err(DaemonError::from)
    }

    async fn write_response(
        &self,
        stream: &mut UnixStream,
        encoded_resp: &[u8],
    ) -> Result<(), DaemonError> {
        timeout(self.config.connection_timeout, async {
            stream.write_all(encoded_resp).await?;
            stream.flush().await?;
            Ok::<(), std::io::Error>(())
        })
        .await
        .map_err(|_| {
            self.log_rejection(|suppressed| {
                warn!(suppressed, "Response transmission timed out");
            });
            DaemonError::Timeout
        })?
        .map_err(DaemonError::Io)?;

        debug!("Response delivered successfully");
        Ok(())
    }
}

/// Encodes a `LockStateResponse` for `view` and the device-wide `remote_view` flag (bounded
/// by `MAX_MESSAGE_SIZE`).
fn encode_lock_state(
    view: LockStateView,
    remote_view: bool,
) -> Result<ResponseOutput, DaemonError> {
    let response = LockStateResponse {
        version: CURRENT_VERSION,
        state: view.state,
        sequence: view.sequence,
        remote_view,
    };
    Ok(ResponseOutput {
        encoded_response: Zeroizing::new(encode(&response)?),
        completion_error: None,
        face_success: None,
    })
}

/// Encodes a `LockStateFaceResponse` (GitHub #840): the fields of [`encode_lock_state`] and the
/// face-in-view bit (bounded by `MAX_MESSAGE_SIZE`).
fn encode_lock_state_face(
    view: LockStateView,
    remote_view: bool,
    face_in_view: bool,
) -> Result<ResponseOutput, DaemonError> {
    let response = LockStateFaceResponse {
        version: CURRENT_VERSION,
        state: view.state,
        sequence: view.sequence,
        remote_view,
        face_in_view,
    };
    Ok(ResponseOutput {
        encoded_response: Zeroizing::new(encode(&response)?),
        completion_error: None,
        face_success: None,
    })
}

/// Steps 2-3 of a request: the 4-byte big-endian length prefix, the bounded size check
/// (`0 < size <= MAX_MESSAGE_SIZE`, before any allocation) and the body.
pub(crate) async fn read_client_frame(stream: &mut UnixStream) -> Result<Vec<u8>, DaemonError> {
    let mut len_bytes = [0u8; 4];
    stream.read_exact(&mut len_bytes).await?;
    let declared_size = usize::try_from(u32::from_be_bytes(len_bytes)).map_err(|_| {
        DaemonError::OversizedPayload {
            size: usize::MAX,
            max: MAX_MESSAGE_SIZE,
        }
    })?;

    if declared_size > MAX_MESSAGE_SIZE || declared_size == 0 {
        // GitHub #521: logged once, throttled, by the connection handler's caller.
        debug!(
            declared_size = declared_size,
            max = MAX_MESSAGE_SIZE,
            "Rejected oversized message"
        );
        return Err(DaemonError::OversizedPayload {
            size: declared_size,
            max: MAX_MESSAGE_SIZE,
        });
    }

    let mut body_buffer = vec![0u8; declared_size];
    stream.read_exact(&mut body_buffer).await?;
    Ok(body_buffer)
}
