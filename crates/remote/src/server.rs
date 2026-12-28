//! Accept loop, request handling, SSE streams, the lock flow (spec §2.8, D4–D9) and the
//! opt-in unlock flow (ADR 2026-10-06).
//!
//! Every bound is a `tokio::time` primitive (constants in the crate root): the connection
//! count (`MAX_CONNECTIONS`, excess accepted streams are dropped without a byte), the head
//! read (`REQUEST_HEAD_TIMEOUT_MS`), every write (`RESPONSE_WRITE_TIMEOUT_MS`), every
//! logind snapshot (`SNAPSHOT_DEADLINE_MS`), the whole lock flow (`LOCK_FLOW_DEADLINE_MS`),
//! the number and lifetime of streams (`MAX_SSE_STREAMS`, `MAX_SSE_STREAM_MS`).
//!
//! Dispatch order on a parsed head (spec §6 of the Funnel/passkey ADR): HTTP error → `Host`
//! (`421`) → classification (tailnet identity or Funnel marker, `403`) → Funnel class permit
//! (`503 busy`) and Funnel host = `rp_id` (`421`) → route → Funnel session (revocation, then
//! validation; `403 login_required`, register routes `403 forbidden`) and anonymous permit →
//! tailnet session of the state-changing tailnet routes and of `/api/activity` when `rp_id` is
//! configured (GitHub #751, #921; `403 login_required`) → route CSRF (`403`) → route gates
//! (`allow_unlock`, `rp_id`, body presence, lockout) → anonymous body-read reservation → bounded body read (no mutex
//! held) → handler. No logind call, stream slot, subscriber registration or body read happens
//! before every check has passed, and every unlock needs a fresh passkey assertion with user
//! verification.
//!
//! Readings: one poller task reads logind every `poll_interval_ms` while at least one
//! stream is open and publishes every read on a `watch` channel with a strictly increasing
//! `seq` reserved when the read **starts** (R3-1). Each stream starts with its own fresh read
//! and then forwards readings whose `seq` is above the last one it sent when the view
//! changed, or as a keep-alive so that an event reaches the phone at least every
//! `SSE_KEEPALIVE_MS`; a reading is sent at most once and never re-stamped.
//!
//! Failed-password alerts (ADR 2026-10-06 "Failed-Password Alerts in `soos-remote` From the
//! System Journal"): when `password_alerts = true` and a journal source is wired, `serve`
//! draws a per-start epoch, reads the acknowledgement marker and supervises the journal
//! follower next to the poller (it never ends `serve` on its own). `GET /api/alerts` and
//! `POST /api/alerts/ack` are authenticated routes (never Funnel-public); event streams add
//! `event: alerts` (at most one per `ALERT_EVENT_MIN_INTERVAL_MS`), re-validating a Funnel
//! session before each one.
//!
//! Web Push (ADR 2026-10-06 "Web Push Notifications for Failed-Password Alerts Through a
//! Separate Sender Unit"): when `push_notifications = true` and a transport is wired, `serve`
//! loads or creates the push store, hands the alerts runtime a live-attempt sink and
//! supervises the push dispatcher. `GET /api/push` and the three push `POST` routes are
//! authenticated (never Funnel-public); every push `POST` is checked (CSRF, enabled,
//! available, rate gate) before any body byte is read.
//!
//! Live camera view (ADR 2026-10-07 "Live Camera View in `soos-remote` Through the Daemon
//! Preview Channel"): when `camera_view = true` and a preview source factory is wired, a fresh
//! user-verified passkey assertion of purpose `CameraView` reserves the single view slot and
//! returns a single-use stream token; `GET /api/camera/stream/<token>` answers its `200` head
//! only once the first JPEG is ready and then streams `soosframe` multipart parts until
//! an end condition. Tailnet only unless `camera_view_funnel = true`. Never recorded.
//!
//! Offline history (ADR 2026-10-13 "Offline History and Back-Online Push Notifications in
//! `soos-remote`"): when `offline_alerts = true` (with push) and a source is wired, `serve`
//! starts the offline runtime after the push store, supervises its watcher, and on a clean
//! shutdown writes the stop marker under `OFFLINE_STOP_DEADLINE_MS`. `GET /api/offline` has
//! the visibility of `/api/alerts` (never Funnel-public).
//!
//! Lock and unlock history (ADR 2026-12-26 "History of Locks and Unlocks in Memory"): with
//! `unlock_history = true` and `rp_id`, `serve` supervises a task that reads logind every 5 s,
//! stream or not, and keeps what changed in memory. `GET /api/activity` needs a web session on
//! both paths and never extends it.
//!
//! Battery level (ADR 2026-10-07 "Live Battery Level in `soos-remote`"): when
//! `battery_status = true` and a source is wired, `serve` supervises a sampler that reads the
//! source every `BATTERY_SAMPLE_INTERVAL_MS` only while a stream is open. `GET /api/battery`
//! has the visibility of `/api/status` (never Funnel-public); event streams add
//! `event: battery` after the first status (and alerts) event, then only when the view
//! changes, re-validating a Funnel session before each one.

use std::future::Future;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::io::{AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{watch, Mutex, Notify, OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinSet;
use tokio::time::{sleep, sleep_until, timeout, timeout_at, Instant};
use tracing::debug;

use subtle::ConstantTimeEq;
use zeroize::{Zeroize, Zeroizing};

use crate::alerts::{run_follower, AckRefusal, AlertSettings, AlertsRuntime, AlertsView};
use crate::assets::asset;
use crate::audit;
use crate::auth::{
    decode_assertion, decode_register_options, decode_registration, system_random, AnonymousPermit,
    AssertionFailure, AuthState, BodyReadGuard, Capacity, FunnelStreamGuard, LimitKey,
    RandomSource, Verified,
};
use crate::battery::{run_sampler, BatteryRuntime, BatterySource, BatteryView};
use crate::camera::{
    finish_view, log_unshown_end, CameraRuntime, CameraSettings, FirstFrame, SessionCheck,
    ViewContext, ViewEnd, ViewGuard,
};
use crate::camera_ipc::PreviewSourceFactory;
use crate::camera_slot::{SlotError, SlotPhase, ViewAttribution, ViewOwner, ViewToken};
use crate::challenge::{
    ChallengeBinding, ChallengeError, ChallengePurpose, PendingRegistration, Taken,
};
use crate::config::resolve_passkey_baseline_path;
use crate::config::{AndroidAppConfig, RemoteConfig, RemoteGates};
use crate::credentials::device_bound::{DeviceBoundAction, DeviceBoundPolicy};
use crate::credentials::{
    allow_credentials, credential_fingerprint, credential_hash, CredentialStore, PasskeyFile,
    PasskeyRecord, StoreError, STORE_LOCK_RETRY_MS,
};
use crate::enroll::{normalized_code_hash, read_code_file, remove_code_file, EnrollError};
use crate::http::{
    encode_camera_stream_head, encode_response, encode_response_head, encode_sse_alerts_event,
    encode_sse_battery_event, encode_sse_event, encode_sse_head, parse_request, read_body,
    write_bounded, BodyError, BodyFraming, HttpError, Method, ParsedRequest, RequestHead, Response,
    WriteError,
};
use crate::identity::{
    check_host, classify_request, client_hint, Caller, ClientHint, PathClass, TailnetCaller,
};
use crate::intruder::{
    attempt_channel, spawn_engine, AlarmLight, EngineProbe, FileLight, IntruderRuntime,
    IntruderWiring,
};
use crate::journal::JournalSource;
use crate::logind::{SessionSource, SourceError};
use crate::lost_mode::LostModeSink;
use crate::offline::{NetworkSource, OfflineClock, OfflineRuntime, OfflineSettings, OfflineView};
use crate::passkey_watch::{PasskeyChangeSink, PasskeySetChange, PasskeyWatch};
use crate::push::{
    run_dispatcher, ActivityNotice, PushRuntime, PushSettings, PushTransport, PushView,
};
use crate::ring::{RingRuntime, RingSettings};
use crate::routes::{
    accepts_body, allow_header, camera_stream_token, check_alerts_ack_csrf, check_auth_csrf,
    check_camera_csrf, check_lock_csrf, check_push_csrf, check_read_fetch_metadata,
    check_unlock_csrf, is_funnel_public, parse_alerts_ack_headers, requires_tailnet_session, route,
    Route, ASSET_LINKS_PATH,
};
use crate::self_origin::{
    check_tailnet_origin, system_self_addresses, OriginError, SelfAddressCache, SelfAddressSource,
};
use crate::session::{select_session, SessionProps};
use crate::sessions_revoke::{take_revoke_request, RevokeRequest};
use crate::status::{status_from, view_changed, Reading, StatusView};
use crate::tap_notice::{run_tap_notice, TapNoticeSource};
use crate::unlock_history::{HistoryRuntime, HistoryWiring};
use crate::unlock_permit::{UnlockPermit, UnlockPermitSource};
use crate::webauthn::{
    b64url_encode, parse_client_data, verify_registration, CeremonyType, RelyingParty,
};
use crate::websession::{clear_cookie_header, session_token_hash, set_cookie_header, Touch};
use crate::MAX_WEB_SESSIONS;
use crate::OFFLINE_STOP_DEADLINE_MS;
use crate::SELF_ADDRESS_CACHE_MS;
use crate::{
    ACTION_CAMERA_OPTIONS, ACTION_CAMERA_STOP, ACTION_CAMERA_STREAM, ACTION_CAMERA_VIEW,
    CAMERA_FIRST_FRAME_TIMEOUT_MS, CAMERA_VIEW_TOKEN_BYTES, CAMERA_VIEW_TOKEN_TTL_MS,
    MAX_CAMERA_VIEWS, MAX_FUNNEL_CONNECTIONS, MAX_FUNNEL_SSE_STREAMS,
};
use crate::{
    ACTION_LOGIN, ACTION_LOGIN_OPTIONS, ACTION_LOGOUT, ACTION_REGISTER, ACTION_REGISTER_OPTIONS,
    ACTION_UNLOCK_OPTIONS, CHALLENGE_BYTES, ENROLL_CODE_TTL_S, FUNNEL_REFUSAL_LINGER_MS,
    LOCK_FLOW_DEADLINE_MS, LOST_MODE_FLOW_DEADLINE_MS, MAX_CONNECTIONS, MAX_PASSKEYS,
    MAX_REQUEST_HEAD_BYTES, MAX_SSE_STREAMS, MAX_SSE_STREAM_MS, MIN_LOCK_INTERVAL_MS,
    MIN_UNLOCK_INTERVAL_MS, REQUEST_HEAD_TIMEOUT_MS, RESPONSE_WRITE_TIMEOUT_MS,
    SESSION_TOKEN_BYTES, SNAPSHOT_DEADLINE_MS, SSE_KEEPALIVE_MS, STORE_LOCK_TIMEOUT_MS,
    UNLOCK_FLOW_DEADLINE_MS, USER_HANDLE_BYTES, WEBAUTHN_TIMEOUT_MS,
};
use crate::{ACTION_LOST_MODE, ACTION_LOST_MODE_OPTIONS};
use crate::{
    ACTION_PUSH_RECEIPT, ACTION_PUSH_SUBSCRIBE, ACTION_PUSH_TEST, ACTION_PUSH_UNSUBSCRIBE,
    MAX_PUSH_RECEIPT_BODY_BYTES,
};
use crate::{ALERT_EVENT_MIN_INTERVAL_MS, MIN_ALERT_ACK_INTERVAL_MS};
use crate::{
    INTRUDER_REFUSED_AUDIT_MIN_INTERVAL_MS, RING_REFUSED_AUDIT_MIN_INTERVAL_MS,
    RING_RESTORE_DEADLINE_MS,
};
use crate::{MAX_PASSKEYS as PASSKEY_LIST_BOUND, UNLOCK_REFUSED_AUDIT_MIN_INTERVAL_MS};
use soos_ring::RingControl;

mod activity_handlers;
mod intruder_handlers;
mod locate_handlers;
mod ring_handlers;

// Streams hold their connection permit for their whole lifetime; request permits must
// always remain.
const _: () = assert!(MAX_SSE_STREAMS < MAX_CONNECTIONS);
// A camera view holds its connection (and, on the Funnel, its `funnel` class permit) for its
// whole lifetime, next to the event streams (ADR 2026-10-07).
const _: () = assert!(MAX_SSE_STREAMS + MAX_CAMERA_VIEWS < MAX_CONNECTIONS);
const _: () = assert!(MAX_FUNNEL_SSE_STREAMS + MAX_CAMERA_VIEWS < MAX_FUNNEL_CONNECTIONS);

/// `from + after` as a `tokio::time::Instant`; an unrepresentable deadline (never in
/// practice) falls back to `from`, which fails closed (the bound fires at once).
fn deadline(from: Instant, after: Duration) -> Instant {
    from.checked_add(after).unwrap_or(from)
}

/// Bytes read at a time while assembling a request head.
const HEAD_CHUNK_BYTES: usize = 1024;
/// Fixed buffer of a stream's read half: bytes are discarded, EOF ends the stream.
const STREAM_SINK_BYTES: usize = 64;
/// Most bytes discarded by the lingering close before the connection is dropped.
const LINGER_MAX_BYTES: usize = 64 * 1024;

/// What `with_offline_alerts` wires: settings, bus source and clock.
type OfflineWiring = (
    OfflineSettings,
    Arc<dyn NetworkSource>,
    Arc<dyn OfflineClock>,
);

/// Source of `checked_unix_ms` (Unix time in ms); production uses `SystemTime::now`. Defined in
/// `soos-companion-state` (GitHub #671 PR 8) and re-exported at its former path.
pub use soos_companion_state::UnixClock;

/// Test hook of the web-session clock (GitHub #769): replaces the suspend-aware reading of
/// `crate::websession::suspend_aware_now` so the 15 min idle and 8 h absolute limits follow a
/// test clock instead of the host's `CLOCK_BOOTTIME - CLOCK_MONOTONIC`. Never set in
/// production.
pub type SessionClock = Arc<dyn Fn() -> Instant + Send + Sync>;

/// The test hook of the intruder alarm light (spec §2.6): `Some(started_unix_ms)` for a
/// `show`, `None` for a `clear`.
pub type IntruderLightHook = Arc<dyn Fn(Option<u64>) + Send + Sync>;

/// The test hook of the intruder alarm light heartbeat (spec §2b.4, Revision 8): called with
/// `(since_unix_ms, now_unix_ms)` for every `refresh` while the flash lasts.
pub type IntruderLightRefreshHook = Arc<dyn Fn(u64, u64) + Send + Sync>;

/// Shared server state: configuration, own uid, logind source and clocks.
pub struct ServerState<S: SessionSource> {
    config: RemoteConfig,
    uid: u32,
    source: S,
    unix_clock: UnixClock,
    /// Test hook of the web-session clock (GitHub #769); `None` in production.
    session_clock: Option<SessionClock>,
    seq_start: u64,
    random: RandomSource,
    credentials_path: Option<PathBuf>,
    file_owner_uid: u32,
    password_alerts: Option<(AlertSettings, Arc<dyn JournalSource>)>,
    push: Option<(PushSettings, Arc<dyn PushTransport>)>,
    camera: Option<(CameraSettings, PreviewSourceFactory)>,
    ring: Option<(RingSettings, Arc<dyn RingControl>)>,
    battery: Option<Arc<dyn BatterySource>>,
    offline: Option<OfflineWiring>,
    android: Option<AndroidAppConfig>,
    gates: RemoteGates,
    kill_switch: Option<PathBuf>,
    /// Arms the daemon's lost-mode latch (GitHub #570); `None` answers the route `503`.
    lost_mode: Option<Arc<dyn LostModeSink>>,
    /// Asks the daemon whether `[hwkey] mode` permits a remote unlock (GitHub #817); `None`
    /// asks nothing (test harnesses only: the service binary always wires the daemon client).
    unlock_permit: Option<Arc<dyn UnlockPermitSource>>,
    /// Reads the daemon's record of accepted proximity tap unlocks for the activity notice
    /// (GitHub #684); `None` polls nothing (test harnesses: the service binary always wires the
    /// daemon client, and the poll task starts only when Web Push is active).
    tap_notice: Option<Arc<dyn TapNoticeSource>>,
    /// The position source of `locate = "on_request"` (GitHub #679); `None` (the `off`
    /// default) hides both locate routes behind `404`.
    locate: Option<Arc<dyn soos_locate::PositionSource>>,
    /// `locate_funnel` (GitHub #679); `false` (the default) answers Funnel callers of both
    /// locate routes `403 locate_tailnet_only`.
    locate_funnel: bool,
    /// `device_bound_actions` (GitHub #354); `Default` (the policy off) unless applied.
    device_bound: DeviceBoundPolicy,
    /// `unlock_history` (GitHub #921); `None` (the default): nothing is read nor kept.
    unlock_history: Option<HistoryWiring>,
    /// The intruder alarm state file (GitHub #743); `None` keeps the alarm disarmed.
    intruder_state_path: Option<PathBuf>,
    /// Test hook of the intruder engine tick (GitHub #743); never set in production.
    intruder_probe: Option<EngineProbe>,
    /// The runtime directory of the alarm signal file (spec §2.3, `FileLight`).
    intruder_light_dir: Option<PathBuf>,
    /// Test hook of the alarm light (spec §2.6 tests 6 to 11); never set in production.
    intruder_light_hook: Option<IntruderLightHook>,
    intruder_light_refresh_hook: Option<IntruderLightRefreshHook>,
    /// The host's own addresses, read at request time (GitHub #601, review RIDN-01).
    self_addresses: SelfAddressCache,
}

impl<S: SessionSource> ServerState<S> {
    /// Production state: `SystemTime` clock, reading counter starting at 0 (first seq 1).
    #[must_use]
    pub fn new(config: RemoteConfig, uid: u32, source: S) -> Self {
        Self {
            config,
            uid,
            source,
            unix_clock: Arc::new(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
            }),
            session_clock: None,
            seq_start: 0,
            random: system_random(),
            credentials_path: None,
            file_owner_uid: uid,
            password_alerts: None,
            push: None,
            camera: None,
            ring: None,
            battery: None,
            offline: None,
            android: None,
            gates: RemoteGates::permissive(),
            kill_switch: None,
            lost_mode: None,
            unlock_permit: None,
            tap_notice: None,
            locate: None,
            locate_funnel: false,
            device_bound: DeviceBoundPolicy::default(),
            unlock_history: None,
            intruder_state_path: None,
            intruder_probe: None,
            intruder_light_dir: None,
            intruder_light_hook: None,
            intruder_light_refresh_hook: None,
            self_addresses: SelfAddressCache::new(
                Arc::new(system_self_addresses),
                Duration::from_millis(SELF_ADDRESS_CACHE_MS),
            ),
        }
    }

    /// Replaces the source of the host's own addresses (tests; production reads
    /// `getifaddrs`). A tailnet request whose `X-Forwarded-For` is one of them is refused on
    /// every route (GitHub #601, review RIDN-01).
    #[must_use]
    pub fn with_self_addresses(mut self, source: SelfAddressSource) -> Self {
        self.self_addresses =
            SelfAddressCache::new(source, Duration::from_millis(SELF_ADDRESS_CACHE_MS));
        self
    }

    /// Wires the lost-mode sink (security review 2026-11-10, PPHY-02 / GitHub #570): the client
    /// that asks the daemon to arm its latch. The service binary always wires the daemon
    /// client; without it `POST /api/lost-mode` answers `503`. Arming is never gated by
    /// `allow_unlock`, the unlock gates or the kill switch: it only ever adds a restriction.
    #[must_use]
    pub fn with_lost_mode(mut self, sink: Arc<dyn LostModeSink>) -> Self {
        self.lost_mode = Some(sink);
        self
    }

    /// Wires the remote unlock permit (GitHub #817, owner decision of 2026-12-19): the client
    /// that asks the daemon, right before `UnlockSession`, whether `[hwkey] mode` permits a
    /// remote unlock. The service binary always wires the daemon client; a mode that requires
    /// the security key answers `403 key_required`, no answer `503 unavailable`.
    #[must_use]
    pub fn with_unlock_permit(mut self, permit: Arc<dyn UnlockPermitSource>) -> Self {
        self.unlock_permit = Some(permit);
        self
    }

    /// Wires the tap unlock notice (GitHub #684): the source `serve` polls for the daemon's
    /// record of accepted proximity tap unlocks, to send the activity notice. Polled only when
    /// Web Push is active; a daemon that does not serve the record is asked once a minute.
    #[must_use]
    pub fn with_tap_notice(mut self, source: Arc<dyn TapNoticeSource>) -> Self {
        self.tap_notice = Some(source);
        self
    }

    /// Wires locate-on-request (GitHub #679): `source` is kept only when `mode` is
    /// `on_request`; otherwise both locate routes answer `404` and `source` is never asked for a
    /// fix. The service binary builds the GeoClue source only for `on_request`.
    #[must_use]
    pub fn with_locate(
        mut self,
        mode: soos_locate::LocateMode,
        source: Arc<dyn soos_locate::PositionSource>,
    ) -> Self {
        self.locate = mode.enabled().then_some(source);
        self
    }

    /// Lets Funnel callers locate too (`locate_funnel = true`, GitHub #679); without this call
    /// the locate routes are tailnet only, like the camera view without `camera_view_funnel`.
    #[must_use]
    pub fn with_locate_funnel(mut self, funnel: bool) -> Self {
        self.locate_funnel = funnel;
        self
    }

    /// Applies `device_bound_actions` (GitHub #354): the listed actions accept only an assertion
    /// from a device-bound credential (`BE = 0`); without this call the policy stays off.
    #[must_use]
    pub fn with_device_bound(mut self, policy: DeviceBoundPolicy) -> Self {
        self.device_bound = policy;
        self
    }

    /// Applies the remote gates read from `remote.toml` (security review 2026-11-10, GitHub
    /// #607 and #595). Without this call the state keeps [`RemoteGates::permissive`]; the
    /// service binary always applies the configured gates.
    #[must_use]
    pub fn with_gates(mut self, gates: RemoteGates) -> Self {
        self.gates = gates;
        self
    }

    /// Checks this kill-switch flag on every unlock and camera request (GitHub #637): any
    /// entry at `path` (a dangling symlink included) refuses them, and so does any `lstat`
    /// error other than "not found". The service binary wires `KILL_SWITCH_PATH`.
    #[must_use]
    pub fn with_kill_switch_path(mut self, path: PathBuf) -> Self {
        self.kill_switch = Some(path);
        self
    }

    /// The remote gates in force.
    #[must_use]
    pub fn gates(&self) -> RemoteGates {
        self.gates
    }

    /// Wires the live camera view (production and tests): the settings resolved from the
    /// configuration and the preview source factory. Ignored unless `config.camera.enabled`
    /// (opt-in, ADR 2026-10-07).
    #[must_use]
    pub fn with_camera(mut self, settings: CameraSettings, factory: PreviewSourceFactory) -> Self {
        if self.config.camera.enabled {
            self.camera = Some((settings, factory));
        }
        self
    }

    /// Wires the find-my-PC ring (GitHub #678): the watcher settings and the supervisor handle.
    /// Ignored unless `config.ring.enabled` (opt-in, needs `rp_id`).
    #[must_use]
    pub fn with_ring(mut self, settings: RingSettings, control: Arc<dyn RingControl>) -> Self {
        if self.config.ring.enabled {
            self.ring = Some((settings, control));
        }
        self
    }

    /// Overrides the built-in Android app of the Digital Asset Links statement with the
    /// `[android]` table (a self-built APK; ADR 2026-12-11).
    #[must_use]
    pub fn with_android_app(mut self, app: AndroidAppConfig) -> Self {
        self.android = Some(app);
        self
    }

    /// Turns the lock and unlock history on (`unlock_history = true`, GitHub #921). Ignored without
    /// `rp_id`: nobody could sign in to read it, so nothing is kept.
    #[must_use]
    pub fn with_unlock_history(mut self, wiring: HistoryWiring) -> Self {
        self.unlock_history = self.config.auth.rp_id.is_some().then_some(wiring);
        self
    }

    /// Wires the battery level (production and tests). Ignored unless
    /// `config.battery.enabled` (ADR 2026-10-07 "Live Battery Level in `soos-remote`" item (4)).
    #[must_use]
    pub fn with_battery(mut self, source: Arc<dyn BatterySource>) -> Self {
        if self.config.battery.enabled {
            self.battery = Some(source);
        }
        self
    }

    /// Wires the offline history and back-online push (production and tests): the settings
    /// resolved by `main`, the bus source and the clock. Ignored unless both
    /// `config.offline.enabled` and `config.push.enabled` (ADR 2026-10-13; the configuration
    /// already refuses the first without the second).
    #[must_use]
    pub fn with_offline_alerts(
        mut self,
        settings: OfflineSettings,
        source: Arc<dyn NetworkSource>,
        clock: Arc<dyn OfflineClock>,
    ) -> Self {
        if self.config.offline.enabled && self.config.push.enabled {
            self.offline = Some((settings, source, clock));
        }
        self
    }

    /// Wires Web Push (production and tests): the settings resolved by `main` and the
    /// transport to `soos-push-sender`. Ignored unless `config.push.enabled` (opt-in, W-2).
    #[must_use]
    pub fn with_push(mut self, settings: PushSettings, transport: Arc<dyn PushTransport>) -> Self {
        if self.config.push.enabled {
            self.push = Some((settings, transport));
        }
        self
    }

    /// Wires the failed-password alerts (production and tests): the settings resolved by
    /// `main` and the journal source. Ignored unless `config.alerts.enabled` (opt-in, A-2).
    #[must_use]
    pub fn with_password_alerts(
        mut self,
        settings: AlertSettings,
        source: Arc<dyn JournalSource>,
    ) -> Self {
        if self.config.alerts.enabled {
            self.password_alerts = Some((settings, source));
        }
        self
    }

    /// Wires the intruder alarm state file (GitHub #743, spec §1b.6): the service binary passes
    /// `soos_intruder::state_path_next_to(<remote.toml>)`. The engine runs iff
    /// `config.intruder.enabled` and the failed-password alerts are wired.
    #[must_use]
    pub fn with_intruder_state_path(mut self, path: PathBuf) -> Self {
        self.intruder_state_path = Some(path);
        self
    }

    /// Test hook (GitHub #743, spec §1b.6 test 30): called at the start of every engine tick;
    /// a panic inside it is a panic of the engine future.
    #[must_use]
    pub fn with_intruder_engine_probe(mut self, probe: Arc<dyn Fn() + Send + Sync>) -> Self {
        self.intruder_probe = Some(probe);
        self
    }

    /// Wires the intruder alarm light (GitHub #743, spec §2.3): the service binary passes the
    /// validated `$XDG_RUNTIME_DIR` (`ring_runtime_dir`); the engine writes
    /// `soos_intruder::alarm_signal::ALARM_SIGNAL_FILE_NAME` there, owned by `file_owner_uid`,
    /// while the alarm rings.
    #[must_use]
    pub fn with_intruder_light_dir(mut self, dir: PathBuf) -> Self {
        self.intruder_light_dir = Some(dir);
        self
    }

    /// Test hook (GitHub #743, spec §2.6 tests 6 to 11): replaces the light by a recording
    /// double; `Some(started_unix_ms)` is a `show`, `None` a `clear`. Never set in production;
    /// it wins over `with_intruder_light_dir` when both are set.
    #[doc(hidden)]
    #[must_use]
    pub fn with_intruder_light_hook(mut self, hook: IntruderLightHook) -> Self {
        self.intruder_light_hook = Some(hook);
        self
    }

    /// Test hook (GitHub #743, spec §2b.4 and §2b.7 test 12, Revision 8): records every
    /// heartbeat `refresh(since_unix_ms, now_unix_ms)` of the light set by
    /// `with_intruder_light_hook`; without that hook it does nothing. Never set in production.
    #[doc(hidden)]
    #[must_use]
    pub fn with_intruder_light_refresh_hook(mut self, hook: IntruderLightRefreshHook) -> Self {
        self.intruder_light_refresh_hook = Some(hook);
        self
    }

    /// Test hook: injected CSPRNG (scripted or failing).
    #[must_use]
    pub fn with_random(mut self, random: RandomSource) -> Self {
        self.random = random;
        self
    }

    /// The resolved credential store path (`resolve_credentials_path`); `None` keeps every
    /// passkey route fail-closed (`503 store_unavailable`).
    #[must_use]
    pub fn with_credentials_path(mut self, path: PathBuf) -> Self {
        self.credentials_path = Some(path);
        self
    }

    /// Test hook: uid that must own the credential store and the enrollment code file
    /// (default: the state's uid, i.e. the service uid).
    #[must_use]
    pub fn with_file_owner_uid(mut self, uid: u32) -> Self {
        self.file_owner_uid = uid;
        self
    }

    /// The injected CSPRNG.
    #[must_use]
    pub fn random(&self) -> &RandomSource {
        &self.random
    }

    /// The credential store path.
    #[must_use]
    pub fn credentials_path(&self) -> Option<&std::path::Path> {
        self.credentials_path.as_deref()
    }

    /// The uid that must own the store and code files.
    #[must_use]
    pub fn file_owner_uid(&self) -> u32 {
        self.file_owner_uid
    }

    /// Test hook: injected `checked_unix_ms` source.
    #[must_use]
    pub fn with_unix_clock(mut self, clock: UnixClock) -> Self {
        self.unix_clock = clock;
        self
    }

    /// Test hook: clock of the web-session lifetimes (GitHub #769). Production reads
    /// `crate::websession::suspend_aware_now`, whose suspend offset is sampled from two kernel
    /// clocks and can grow by 1 ms between two readings; a test pins the clock here so the
    /// exact idle and absolute boundaries are deterministic.
    #[must_use]
    pub fn with_session_clock(mut self, clock: SessionClock) -> Self {
        self.session_clock = Some(clock);
        self
    }

    /// The web-session time: `suspend_aware` (the production reading) unless a test clock
    /// is injected with [`ServerState::with_session_clock`].
    fn session_time(&self, suspend_aware: Instant) -> Instant {
        self.session_clock
            .as_ref()
            .map_or(suspend_aware, |clock| clock())
    }

    /// Test hook: value the shared reading counter holds before the first reservation
    /// (`u64::MAX` makes the first `checked_add` fail and ends the poller).
    #[must_use]
    pub fn with_seq_start(mut self, seq_start: u64) -> Self {
        self.seq_start = seq_start;
        self
    }

    /// The configuration.
    #[must_use]
    pub fn config(&self) -> &RemoteConfig {
        &self.config
    }

    /// The own uid.
    #[must_use]
    pub fn uid(&self) -> u32 {
        self.uid
    }

    /// The logind source.
    #[must_use]
    pub fn source(&self) -> &S {
        &self.source
    }

    /// The injected Unix clock.
    #[must_use]
    pub fn unix_clock(&self) -> &UnixClock {
        &self.unix_clock
    }

    /// The initial value of the reading counter.
    #[must_use]
    pub fn seq_start(&self) -> u64 {
        self.seq_start
    }
}

/// Why `serve` returned without a clean shutdown (`main` exits `EXIT_RUNTIME`).
#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    /// The poller task ended.
    #[error("poller task ended")]
    PollerEnded,
    /// The accept loop ended with an I/O error.
    #[error("accept loop ended: {0:?}")]
    Accept(std::io::ErrorKind),
    /// A supervised task panicked.
    #[error("server task panicked")]
    TaskPanicked,
}

/// Runtime state shared by the accept loop, the poller and every connection task.
struct Shared<S: SessionSource> {
    state: Arc<ServerState<S>>,
    /// Reading counter (reserved when a read starts, R3-1).
    seq: AtomicU64,
    /// Set when the counter overflowed: the poller returns and the server shuts down.
    fatal: AtomicBool,
    /// Open streams registered as poller subscribers.
    subscribers: AtomicUsize,
    /// Wakes the poller when the first subscriber registers (permit-storing).
    poller_wake: Notify,
    /// Latest reading while subscribers exist; `None` when idle.
    readings: watch::Sender<Option<Reading>>,
    /// Open streams (bounded by `MAX_SSE_STREAMS`).
    sse_slots: AtomicUsize,
    /// Last accepted lock of each recent caller (the lock gate serializes the whole flow).
    lock_gate: Mutex<LockGates>,
    /// Last accepted unlock (the unlock gate serializes the whole flow).
    unlock_gate: Mutex<Option<Instant>>,
    /// Rate gate of the `remote unlock refused` audit line (GitHub #478).
    unlock_refused_audit: AuditGate,
    /// Rate gate of the `remote lost mode refused` audit line (GitHub #570).
    lost_mode_refused_audit: AuditGate,
    /// Connection permits.
    connections: Arc<Semaphore>,
    /// Set to `true` at shutdown so every stream ends.
    closing: watch::Sender<bool>,
    /// Every mutable passkey structure; never held across a logind call nor a body read.
    auth: Mutex<AuthState>,
    /// Per-class connection capacity (outside the auth mutex).
    capacity: Capacity,
    /// The relying party (`None` when `rp_id` is not configured).
    rp: Option<RelyingParty>,
    /// The prebuilt `assetlinks.json` body: the `[android]` override, else the built-in app.
    asset_links: Vec<u8>,
    /// Failed-password alerts (`None` when `password_alerts` is off).
    alerts: Option<Arc<AlertsRuntime>>,
    /// Web Push (`None` when `push_notifications` is off or not wired).
    push: Option<Arc<PushRuntime>>,
    /// Live camera view (always present; without a wired factory no view can start).
    camera: Arc<CameraRuntime>,
    /// Battery level (`None` when `battery_status` is off or no source is wired).
    battery: Option<Arc<BatteryRuntime>>,
    /// Offline history (`None` when `offline_alerts` is off or not wired).
    offline: Option<Arc<OfflineRuntime>>,
    /// Find-my-PC ring (`None` when `ring` is off or no supervisor is wired).
    ring: Option<Arc<RingRuntime>>,
    /// Rate gate of the `ring refused` audit line (GitHub #678).
    ring_refused_audit: AuditGate,
    /// Intruder alarm (`None` when `intruder_alarm` is off or without the alerts runtime).
    intruder: Option<Arc<IntruderRuntime>>,
    /// Rate gate of the `intruder alarm disarm refused` audit line (GitHub #743 part 1c); used
    /// only by the disarm route.
    intruder_refused_audit: AuditGate,
    /// Locate-on-request (GitHub #679); `None` while `locate` is `off`.
    locate: Option<locate_handlers::LocateRuntime>,
    /// Lock and unlock history (GitHub #921); `None` while the switch is off.
    history: Option<Arc<HistoryRuntime>>,
}

impl<S: SessionSource> Shared<S> {
    fn new(
        state: Arc<ServerState<S>>,
        alerts: Option<Arc<AlertsRuntime>>,
        push: Option<Arc<PushRuntime>>,
        battery: Option<Arc<BatteryRuntime>>,
        offline: Option<Arc<OfflineRuntime>>,
        ring: Option<Arc<RingRuntime>>,
        intruder: Option<Arc<IntruderRuntime>>,
    ) -> Self {
        let push_for_watch = push.clone();
        Self {
            alerts,
            push,
            battery,
            offline,
            ring,
            intruder,
            ring_refused_audit: AuditGate::new(RING_REFUSED_AUDIT_MIN_INTERVAL_MS),
            locate: state
                .locate
                .clone()
                .map(|source| locate_handlers::LocateRuntime::new(source, state.locate_funnel)),
            history: state
                .unlock_history
                .clone()
                .map(|wiring| Arc::new(HistoryRuntime::new(wiring))),
            intruder_refused_audit: AuditGate::new(INTRUDER_REFUSED_AUDIT_MIN_INTERVAL_MS),
            seq: AtomicU64::new(state.seq_start),
            fatal: AtomicBool::new(false),
            subscribers: AtomicUsize::new(0),
            poller_wake: Notify::new(),
            readings: watch::Sender::new(None),
            sse_slots: AtomicUsize::new(0),
            lock_gate: Mutex::new(LockGates::default()),
            unlock_gate: Mutex::new(None),
            unlock_refused_audit: AuditGate::new(UNLOCK_REFUSED_AUDIT_MIN_INTERVAL_MS),
            lost_mode_refused_audit: AuditGate::new(UNLOCK_REFUSED_AUDIT_MIN_INTERVAL_MS),
            connections: Arc::new(Semaphore::new(MAX_CONNECTIONS)),
            closing: watch::Sender::new(false),
            auth: Mutex::new(AuthState::new(state.credentials_path.clone().map(|path| {
                let store = CredentialStore::new(path.clone(), state.file_owner_uid);
                match resolve_passkey_baseline_path(&path) {
                    Ok(baseline) => store.with_watch(PasskeyWatch::new(
                        baseline,
                        state.file_owner_uid,
                        Arc::clone(&state.random),
                        passkey_change_sink(push_for_watch.clone()),
                    )),
                    Err(_) => store,
                }
            }))),
            capacity: Capacity::new(),
            rp: state.config.auth.rp_id.as_deref().map(RelyingParty::new),
            asset_links: state.android.as_ref().map_or_else(
                || AndroidAppConfig::built_in().asset_links_json(),
                AndroidAppConfig::asset_links_json,
            ),
            camera: Arc::new(match &state.camera {
                Some((settings, factory)) => {
                    CameraRuntime::new(*settings, Some(Arc::clone(factory)))
                }
                None => CameraRuntime::new(CameraSettings::from_config(&state.config.camera), None),
            }),
            state,
        }
    }

    fn uid(&self) -> u32 {
        self.state.uid
    }

    fn poll_interval(&self) -> Duration {
        Duration::from_millis(self.state.config.poll_interval_ms)
    }

    /// Reserves the next `seq` (`checked_add`); `None` on overflow.
    fn reserve_seq(&self) -> Option<u64> {
        self.seq
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_add(1))
            .ok()
            .and_then(|previous| previous.checked_add(1))
    }

    /// Records the counter overflow and wakes the poller so that it returns.
    fn set_fatal(&self) {
        self.fatal.store(true, Ordering::SeqCst);
        self.poller_wake.notify_one();
    }

    fn is_fatal(&self) -> bool {
        self.fatal.load(Ordering::SeqCst)
    }

    /// One fresh `own_sessions` read under `SNAPSHOT_DEADLINE_MS`; `checked_unix_ms` is
    /// taken from the injected clock when the read starts and never re-stamped.
    async fn fresh_read(&self) -> (u64, Result<Vec<SessionProps>, SourceError>) {
        let checked_unix_ms = (self.state.unix_clock)();
        let result = match timeout(
            Duration::from_millis(SNAPSHOT_DEADLINE_MS),
            self.state.source.own_sessions(self.uid()),
        )
        .await
        {
            Ok(result) => result,
            Err(_) => Err(SourceError::Timeout),
        };
        (checked_unix_ms, result)
    }

    /// One fresh view (D8).
    /// Whether the kill switch is engaged (GitHub #637): an entry at the configured path, or
    /// any `lstat` error other than "not found" (fail closed). `false` without a path.
    fn kill_switch_engaged(&self) -> bool {
        let Some(path) = self.state.kill_switch.as_deref() else {
            return false;
        };
        match std::fs::symlink_metadata(path) {
            Ok(_) => true,
            Err(err) if err.kind() == ErrorKind::NotFound => false,
            Err(err) => {
                debug!(kind = ?err.kind(), "kill switch unreadable: treated as engaged");
                true
            }
        }
    }

    /// The owner's session for the camera lock-state gate (GitHub #595): `Ok(())` while the
    /// gate is off or the selected session is locked; the refusal otherwise.
    async fn camera_lock_gate(&self) -> Result<(), Response> {
        if self.state.gates.camera_view_unlocked {
            return Ok(());
        }
        let (_, result) = self.fresh_read().await;
        let sessions = match result {
            Ok(sessions) => sessions,
            Err(err) => {
                debug!(%err, "camera lock-state snapshot failed");
                return Err(Response::json(503, "unavailable"));
            }
        };
        match select_session(&sessions, self.uid()) {
            None => Err(Response::json(409, "no_session")),
            Some(session) if !session.locked => Err(Response::json(409, "session_unlocked")),
            Some(_) => Ok(()),
        }
    }

    async fn fresh_view(&self) -> StatusView {
        let (checked_unix_ms, result) = self.fresh_read().await;
        status_from(&result, self.uid(), checked_unix_ms)
    }
}

impl<S: SessionSource> Shared<S> {
    /// Shutdown of the ring (audit constraint 19): the watcher is aborted, then the supervisor
    /// ends a ring in progress, restores the volume and latches closed, bounded by `deadline`.
    async fn finish_ring(&self, deadline: Duration) {
        let Some(ring) = self.ring.as_ref() else {
            return;
        };
        ring.abort_watcher();
        let was_active = ring.control().phase() != soos_ring::RingPhase::Idle;
        let control = Arc::clone(ring.control());
        let bound = deadline.saturating_add(Duration::from_secs(1));
        let _ = timeout(
            bound,
            tokio::task::spawn_blocking(move || control.shutdown(deadline)),
        )
        .await;
        if was_active {
            audit::ring_ended();
        }
    }
}

/// Passkey and session helpers of the shared state (spec §4.6, §5, §6).
impl<S: SessionSource> Shared<S> {
    /// Unix time in seconds from the injected clock (enrollment-code expiry).
    fn now_unix_s(&self) -> u64 {
        (self.state.unix_clock)() / 1000
    }

    /// The `0700` socket directory (home of the enrollment code file).
    fn socket_dir(&self) -> Option<&std::path::Path> {
        self.state.config.socket_path.parent()
    }

    /// The owner's `soos-remote sessions revoke-all` request (GitHub #749): when the request
    /// file was removed, every web session ends and one audit line counts them; an entry that
    /// cannot be removed ends every session (fail closed) and is audited only when a session
    /// actually ended. Called under the auth lock before every session validation, with the
    /// web-session time of that validation (`now`, GitHub #769), which counts the live sessions.
    fn take_owner_revocation(&self, auth: &mut AuthState, now: Instant) {
        let Some(dir) = self.socket_dir() else {
            return;
        };
        let request = take_revoke_request(dir);
        if request == RevokeRequest::None {
            return;
        }
        let ended = auth.sessions.revoke_all(now);
        if request == RevokeRequest::Stuck {
            debug!("session revocation request not removable: every session ends");
        }
        if request == RevokeRequest::Taken || ended > 0 {
            audit::web_sessions_revoked(u64::try_from(ended).unwrap_or(u64::MAX));
        }
    }

    /// Owner revocation, passkey revocation, then validation of a presented session (dispatch
    /// step 7, spec §4.3).
    async fn validate_session(
        &self,
        presented: Option<[u8; 32]>,
        touch: Touch,
    ) -> Option<[u8; 32]> {
        let mut auth = self.auth.lock().await;
        let now = self
            .state
            .session_time(crate::websession::suspend_aware_now());
        self.take_owner_revocation(&mut auth, now);
        auth.revoke();
        let hash = presented?;
        auth.sessions.validate(now, &hash, touch)
    }

    /// SSE keep-alive re-validation: revocations first, then [`Touch::Keep`].
    async fn session_still_valid(&self, hash: &[u8; 32]) -> bool {
        let mut auth = self.auth.lock().await;
        let now = self
            .state
            .session_time(crate::websession::suspend_aware_now());
        self.take_owner_revocation(&mut auth, now);
        auth.revoke();
        auth.sessions.validate(now, hash, Touch::Keep).is_some()
    }

    /// Records one counted authentication failure of `key`.
    async fn fail(&self, key: LimitKey) {
        let in_flight = self.capacity.hints_in_flight();
        self.auth
            .lock()
            .await
            .record_failure(key, Instant::now(), &in_flight);
    }

    /// A counted unlock failure of `key` (GitHub #478): the refusal audit line (rate gated)
    /// and, when this failure started the lockout, one `remote unlock locked out` line.
    async fn fail_unlock(&self, key: LimitKey, class: PathClass) {
        let in_flight = self.capacity.hints_in_flight();
        let locked_out_now = {
            let mut auth = self.auth.lock().await;
            auth.record_failure(key, Instant::now(), &in_flight);
            auth.locked_out(key, Instant::now())
        };
        self.audit_unlock_refused(class);
        if locked_out_now {
            audit::unlock_locked_out(class);
        }
    }

    /// `WARN remote unlock refused`, at most once per `UNLOCK_REFUSED_AUDIT_MIN_INTERVAL_MS`.
    fn audit_unlock_refused(&self, class: PathClass) {
        if self.unlock_refused_audit.pass() {
            audit::unlock_refused(class);
        }
    }

    /// `GET|HEAD /api/passkeys` (GitHub #478): number (the 1-based index of
    /// `soos-remote passkeys list|remove N`), registration time, backup class and the 8-hex
    /// fingerprint of every stored passkey, in store order; never the id, key, handle,
    /// counter or transports. A store error is `503 store_unavailable`.
    async fn passkeys_view(&self) -> Response {
        let snapshot = self.auth.lock().await.store_snapshot();
        let file = match snapshot {
            Ok(file) => file,
            Err(err) => return store_error_response(err),
        };
        let records = file.map(|f| f.passkeys).unwrap_or_default();
        let list: Vec<serde_json::Value> = (1usize..)
            .zip(records.iter().take(PASSKEY_LIST_BOUND))
            .map(|(number, record)| {
                let backup = match (record.backup_eligible, record.backup_state) {
                    (true, true) => "synced",
                    (true, false) => "sync_capable",
                    (false, _) => "device_bound",
                };
                serde_json::json!({
                    "number": number,
                    "created_unix_s": record.created_unix_s,
                    "backup": backup,
                    "fingerprint": credential_fingerprint(&record.credential_id),
                })
            })
            .collect();
        json_value(200, &serde_json::json!({ "passkeys": list }))
    }

    /// `GET /api/auth/state` (spec §4.6); never reads logind. A caller with a web session also
    /// learns which actions are open to it (GitHub #921); nobody else does.
    async fn auth_state_view(&self, ctx: &RequestContext) -> Response {
        let config = &self.state.config;
        let authenticated = match ctx.class {
            PathClass::Tailnet => true,
            PathClass::Funnel => ctx.session.is_some(),
        };
        let mode = match ctx.class {
            PathClass::Tailnet => "tailnet",
            PathClass::Funnel => "funnel",
        };
        if !authenticated {
            return json_value(
                200,
                &serde_json::json!({"mode": mode, "authenticated": false}),
            );
        }
        let passkeys = matches!(
            self.auth.lock().await.store_snapshot(),
            Ok(Some(file)) if !file.passkeys.is_empty()
        );
        let mut body = serde_json::json!({
            "mode": mode,
            "authenticated": true,
            "passkeys": passkeys,
            "unlock_enabled": config.allow_unlock && config.auth.rp_id.is_some(),
            "enrollment": ctx.class == PathClass::Tailnet && config.auth.rp_id.is_some(),
        });
        // GitHub #751: the tailnet page learns whether its state-changing actions need a web
        // session and whether it holds one (reads stay open, so `authenticated` stays true).
        if ctx.class == PathClass::Tailnet {
            if let Some(fields) = body.as_object_mut() {
                fields.insert(
                    "session_required".to_string(),
                    serde_json::Value::Bool(config.auth.rp_id.is_some()),
                );
                fields.insert(
                    "session".to_string(),
                    serde_json::Value::Bool(ctx.tailnet_session.is_some()),
                );
            }
        }
        if ctx.web_session().is_some() {
            let gates = self.state.gates;
            let open = |allowed: bool, over_the_internet: bool| match (allowed, ctx.class) {
                (false, _) => "off",
                (true, PathClass::Funnel) if !over_the_internet => "tailnet_only",
                (true, _) => "allowed",
            };
            if let Some(fields) = body.as_object_mut() {
                fields.insert(
                    "lock".to_string(),
                    open(gates.allow_lock, gates.allow_lock_funnel).into(),
                );
                fields.insert(
                    "locate".to_string(),
                    open(self.state.locate.is_some(), self.state.locate_funnel).into(),
                );
                fields.insert(
                    "camera_while_unlocked".to_string(),
                    gates.camera_view_unlocked.into(),
                );
            }
        }
        json_value(200, &body)
    }

    /// The common tail of the login, unlock and camera options routes: lockout and options
    /// limiter of `key`, a non-empty store, a fresh challenge issued into its pool. With
    /// [`OptionsCredentials::Registered`], the response names every registered credential,
    /// built from the same store snapshot that passed the non-empty check; no refusal ever
    /// carries a credential id.
    async fn issue_options(
        &self,
        key: LimitKey,
        class: PathClass,
        purpose: ChallengePurpose,
        binding: ChallengeBinding,
        credentials: OptionsCredentials,
    ) -> Response {
        let Some(rp) = self.rp.as_ref() else {
            return Response::json(403, "passkeys_not_configured");
        };
        let in_flight = self.capacity.hints_in_flight();
        let mut auth = self.auth.lock().await;
        let now = Instant::now();
        if auth.locked_out(key, now) || auth.options_exhausted(key, now) {
            return Response::json(429, "rate_limited");
        }
        let allow = match auth.store_snapshot() {
            Ok(Some(file)) if !file.passkeys.is_empty() => match credentials {
                OptionsCredentials::Discoverable => None,
                OptionsCredentials::Registered => Some(allow_credentials(&file)),
            },
            Ok(_) => return Response::json(409, "no_passkey"),
            Err(err) => return store_error_response(err),
        };
        let mut challenge = Zeroizing::new([0u8; CHALLENGE_BYTES]);
        if (self.state.random)(challenge.as_mut_slice()).is_err() {
            return Response::json(503, "unavailable");
        }
        match auth
            .challenges
            .issue(now, class, purpose, binding, None, *challenge)
        {
            Ok(_) => {}
            Err(ChallengeError::PoolFull) => return Response::json(429, "too_many_challenges"),
            Err(_) => return Response::json(503, "unavailable"),
        }
        auth.record_issuance(key, now, &in_flight);
        drop(auth);
        options_response(rp.rp_id(), &challenge, allow)
    }

    /// Persists the counter and backup state of a verified assertion when they changed
    /// (synced `0/0` passkeys never write).
    async fn persist_counter(&self, verified: &Verified) -> Result<(), StoreError> {
        if !verified.changed {
            return Ok(());
        }
        let id = verified.credential_id.clone();
        let outcome = verified.outcome;
        self.store_update(move |current| {
            let mut file = current.ok_or(StoreError::NoSuchPasskey)?;
            let record = file
                .passkeys
                .iter_mut()
                .find(|r| r.credential_id == id)
                .ok_or(StoreError::NoSuchPasskey)?;
            // Re-checked under the store lock: a concurrent assertion of the same
            // credential may already have stored a higher counter, which must never be
            // overwritten by a lower one (clone detection, last writer would otherwise win).
            if outcome.sign_count < record.sign_count {
                return Ok((file, ()));
            }
            record.sign_count = outcome.sign_count;
            record.backup_state = outcome.backup_state;
            Ok((file, ()))
        })
        .await
    }

    /// Read-modify-write of the credential store: non-blocking lock attempts every
    /// `STORE_LOCK_RETRY_MS` with `tokio::time::sleep` in between (never a blocking wait on
    /// the runtime, the auth mutex released while waiting), at most `STORE_LOCK_TIMEOUT_MS`
    /// (then `Busy`). A store failure other than `Busy` drops every web session.
    ///
    /// Accepted bound (candid review 2026-10-06): the read, `fsync` and `rename` of
    /// [`crate::credentials::CredentialStore::update_locked`] run synchronously on the
    /// current-thread runtime. They touch one local `0600` file of at most
    /// `MAX_CREDENTIAL_STORE_BYTES` (16 KiB) and happen only on a passkey registration,
    /// a removal or a counter change of a device-bound credential, so the stall is a
    /// single small local write; `spawn_blocking` is not used because the store lives
    /// behind the auth mutex and every caller already waits for its result.
    async fn store_update<T>(
        &self,
        f: impl FnOnce(Option<PasskeyFile>) -> Result<(PasskeyFile, T), StoreError>,
    ) -> Result<T, StoreError> {
        let started = Instant::now();
        let budget = Duration::from_millis(STORE_LOCK_TIMEOUT_MS);
        let lock = loop {
            let attempt = {
                let auth = self.auth.lock().await;
                match auth.store.as_ref() {
                    Some(store) => store.try_lock(),
                    None => Err(StoreError::Io),
                }
            };
            match attempt {
                Ok(Some(lock)) => break lock,
                Ok(None) => {}
                Err(err) => {
                    self.auth.lock().await.store_failed(err);
                    return Err(err);
                }
            }
            if started.elapsed() >= budget {
                return Err(StoreError::Busy);
            }
            sleep(Duration::from_millis(STORE_LOCK_RETRY_MS)).await;
        };
        let mut auth = self.auth.lock().await;
        let result = match auth.store.as_mut() {
            Some(store) => store.update_locked(&lock, &self.state.random, f),
            None => Err(StoreError::Io),
        };
        if let Err(err) = result {
            auth.store_failed(err);
        }
        drop(auth);
        drop(lock);
        result
    }

    /// Checks the enrollment code file (and, for register options, the typed `code`):
    /// absent, insecure, malformed, expired or future-dated files are refused (the last
    /// three removed); a wrong code counts one attempt and the `MAX_ENROLL_CODE_ATTEMPTS`th
    /// removes the file.
    async fn check_code(&self, typed: Option<&str>) -> CodeCheck {
        let Some(dir) = self.socket_dir() else {
            return CodeCheck::Rejected;
        };
        let file = match read_code_file(dir, self.state.file_owner_uid) {
            Ok(Some(file)) => file,
            Ok(None) => return CodeCheck::Rejected,
            Err(EnrollError::Malformed) => {
                remove_code_file(dir);
                return CodeCheck::Rejected;
            }
            Err(err) => {
                debug!(%err, "enrollment code file refused");
                return CodeCheck::Rejected;
            }
        };
        let now = self.now_unix_s();
        if file.expires_unix_s <= now || file.expires_unix_s > now.saturating_add(ENROLL_CODE_TTL_S)
        {
            remove_code_file(dir);
            self.auth.lock().await.reset_code_attempts();
            return CodeCheck::Rejected;
        }
        let Some(typed) = typed else {
            return CodeCheck::Valid(file.code_hash);
        };
        let matches =
            normalized_code_hash(typed).is_some_and(|hash| bool::from(hash.ct_eq(&file.code_hash)));
        if matches {
            return CodeCheck::Valid(file.code_hash);
        }
        if self.auth.lock().await.wrong_code(&file.code_hash) {
            remove_code_file(dir);
        }
        CodeCheck::Rejected
    }
}

/// At most one pass per interval (tokio clock), lock-free (GitHub #478).
pub(crate) struct AuditGate {
    origin: Instant,
    interval_ms: u64,
    /// Milliseconds since `origin` plus one of the last pass (`0`: never).
    last: AtomicU64,
}

impl AuditGate {
    pub(crate) fn new(interval_ms: u64) -> Self {
        Self {
            origin: Instant::now(),
            interval_ms,
            last: AtomicU64::new(0),
        }
    }

    /// Whether a line may be written now (the pass is recorded).
    pub(crate) fn pass(&self) -> bool {
        let now_ms = u64::try_from(
            Instant::now()
                .saturating_duration_since(self.origin)
                .as_millis(),
        )
        .unwrap_or(u64::MAX)
        .saturating_add(1);
        let last = self.last.load(Ordering::SeqCst);
        if last != 0 && now_ms.saturating_sub(last) < self.interval_ms {
            return false;
        }
        self.last
            .compare_exchange(last, now_ms, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }
}

/// The sink of the passkey-set watch (GitHub #478): one `WARN passkey set changed` line and,
/// when push is wired, an activity notice for every subscribed device.
fn passkey_change_sink(push: Option<Arc<PushRuntime>>) -> PasskeyChangeSink {
    Arc::new(move |change: PasskeySetChange| {
        audit::passkey_set_changed(change);
        if let Some(push) = push.as_ref() {
            push.note_activity(ActivityNotice {
                passkeys_added: change.added,
                passkeys_removed: change.removed,
                funnel_unlocks: 0,
                ..ActivityNotice::default()
            });
        }
    })
}

/// Frees an SSE slot on every exit path.
struct SlotGuard<S: SessionSource>(Arc<Shared<S>>);

impl<S: SessionSource> Drop for SlotGuard<S> {
    fn drop(&mut self) {
        let _ = self
            .0
            .sse_slots
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                Some(n.saturating_sub(1))
            });
    }
}

/// Unregisters a poller subscriber on every exit path.
struct SubscriberGuard<S: SessionSource>(Arc<Shared<S>>);

impl<S: SessionSource> Drop for SubscriberGuard<S> {
    fn drop(&mut self) {
        let _ = self
            .0
            .subscribers
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                Some(n.saturating_sub(1))
            });
    }
}

/// Serves `listener` until `shutdown` resolves (clean: `Ok(())`, the socket file at
/// `config.socket_path` removed) or a supervised task (accept loop, poller) ends (`Err`).
///
/// # Errors
///
/// [`ServeError`].
pub async fn serve<S: SessionSource>(
    listener: UnixListener,
    state: Arc<ServerState<S>>,
    shutdown: impl Future<Output = ()> + Send,
) -> Result<(), ServeError> {
    let socket_path = state.config.socket_path.clone();
    let push = state.push.as_ref().map(|(settings, transport)| {
        PushRuntime::new(
            settings.clone(),
            Arc::clone(transport),
            Arc::clone(&state.random),
            Arc::clone(&state.unix_clock),
            state.file_owner_uid,
        )
    });
    // The sink ignores attempts until the store is open (`start`, after the alerts set-up).
    let live_sink = push.as_ref().map(PushRuntime::live_sink);
    // The intruder alarm (GitHub #743): its attempt sender lives only in the alerts sink.
    let (intruder_sink, intruder_attempts) =
        if state.config.intruder.enabled && state.config.alerts.enabled {
            let (sink, attempts) = attempt_channel();
            (Some(sink), Some(attempts))
        } else {
            (None, None)
        };
    let (alerts, follower) = if state.config.alerts.enabled {
        let (runtime, context) = AlertsRuntime::setup(
            state.password_alerts.as_ref().map(|(settings, _)| settings),
            &state.random,
            Arc::clone(&state.unix_clock),
            state.file_owner_uid,
            state.uid,
            live_sink,
            intruder_sink,
        );
        let follower = match (context, state.password_alerts.as_ref()) {
            (Some(context), Some((settings, source))) => Some((
                Arc::clone(&runtime),
                Arc::clone(source),
                context,
                settings.lock_screen_programs.clone(),
            )),
            _ => None,
        };
        (Some(runtime), follower)
    } else {
        (None, None)
    };
    if let Some(runtime) = push.as_ref() {
        runtime.start();
    }
    let dispatcher = push.as_ref().filter(|runtime| runtime.is_active()).cloned();
    // GitHub #684: the tap unlock notice is polled only with a wired source and active push
    // (without push the notice would have nowhere to go).
    let tap_notice = state
        .tap_notice
        .clone()
        .zip(dispatcher.clone())
        .map(|(source, runtime)| (source, runtime, (state.unix_clock)()));
    let battery = state
        .battery
        .as_ref()
        .map(|source| Arc::new(BatteryRuntime::new(Arc::clone(source))));
    let sampler = battery.clone();
    // The offline history starts after the push store (its sink drops notices until then).
    let offline = match state.offline.as_ref() {
        Some((settings, source, clock)) => {
            let runtime = OfflineRuntime::new(
                settings,
                state.file_owner_uid,
                Arc::clone(&state.random),
                Arc::clone(clock),
                Arc::clone(source),
                push.as_ref().map(PushRuntime::offline_sink),
            );
            runtime.start().await;
            Some(runtime)
        }
        None => None,
    };
    let watcher = offline
        .as_ref()
        .filter(|runtime| runtime.is_active())
        .cloned();
    let stopper = offline.clone();
    let ring = state
        .ring
        .as_ref()
        .map(|(settings, control)| Arc::new(RingRuntime::new(*settings, Arc::clone(control))));
    let intruder = intruder_attempts.map(|attempts| {
        Arc::new(IntruderRuntime::new(IntruderWiring {
            threshold: state.config.intruder.threshold,
            state_path: state.intruder_state_path.clone(),
            file_owner_uid: state.file_owner_uid,
            ring: ring.clone(),
            push: push.clone(),
            attempts,
            probe: state.intruder_probe.clone(),
            light: intruder_light(&state),
            now_us: (state.unix_clock)().saturating_mul(1000),
        }))
    });
    let shared = Arc::new(Shared::new(
        state,
        alerts,
        push,
        battery,
        offline,
        ring,
        intruder.clone(),
    ));
    // The first observation of the passkey set: a change made while the service was stopped
    // is reported now, before any request (GitHub #478).
    // A `sessions revoke-all` request written while the service was stopped is consumed now
    // (GitHub #749). No web session exists before the first connection is accepted, so the
    // instant that counts the live sessions cannot change the (zero) count: the session clock
    // is not read here (GitHub #769).
    {
        let mut auth = shared.auth.lock().await;
        auth.revoke();
        shared.take_owner_revocation(&mut auth, Instant::now());
    }
    let connections: Arc<Mutex<JoinSet<()>>> = Arc::new(Mutex::new(JoinSet::new()));
    let mut supervised: JoinSet<ServeError> = JoinSet::new();
    supervised.spawn(poller(Arc::clone(&shared)));
    if let Some((runtime, source, context, configured)) = follower {
        // The follower never ends `serve` on its own (C-26): a panic is `TaskPanicked`.
        supervised.spawn(async move {
            run_follower(runtime, source, context, configured).await;
            std::future::pending::<ServeError>().await
        });
    }
    if let Some(runtime) = dispatcher {
        // No push error ends the dispatcher; a panic is `TaskPanicked` (supervised set).
        supervised.spawn(async move {
            run_dispatcher(runtime).await;
            std::future::pending::<ServeError>().await
        });
    }
    if let Some((source, runtime, started_unix_ms)) = tap_notice {
        // The poll task never ends `serve` on its own; a panic is `TaskPanicked`.
        supervised.spawn(async move {
            run_tap_notice(source, runtime, started_unix_ms).await;
            std::future::pending::<ServeError>().await
        });
    }
    if let Some(runtime) = watcher {
        // The offline watcher never ends `serve` on its own; a panic is `TaskPanicked`.
        supervised.spawn(async move {
            runtime.run_watcher().await;
            std::future::pending::<ServeError>().await
        });
    }
    if let Some(runtime) = sampler {
        // The sampler never ends `serve` on its own; a panic is `TaskPanicked`.
        supervised.spawn(async move {
            run_sampler(runtime).await;
            std::future::pending::<ServeError>().await
        });
    }
    if let Some(history) = shared.history.clone() {
        // The history never ends `serve` on its own; a panic is `TaskPanicked`.
        let shared = Arc::clone(&shared);
        supervised.spawn(async move {
            activity_handlers::run_history(shared, history).await;
            std::future::pending::<ServeError>().await
        });
    }
    supervised.spawn(accept_loop(
        listener,
        Arc::clone(&shared),
        Arc::clone(&connections),
    ));
    // Outside `supervised`: a failing alarm engine never ends `serve` (F16, R7).
    let mut intruder_engine = intruder.map(|runtime| spawn_engine(runtime, Arc::clone(&shared)));

    let mut shutdown = pin!(shutdown);
    let result = tokio::select! {
        () = &mut shutdown => Ok(()),
        finished = supervised.join_next() => match finished {
            Some(Ok(err)) => Err(err),
            Some(Err(_)) => Err(ServeError::TaskPanicked),
            None => Err(ServeError::PollerEnded),
        },
    };

    shared.closing.send_replace(true);
    supervised.abort_all();
    while supervised.join_next().await.is_some() {}
    // The alarm engine stops its own ring on `closing`, bounded; then it is aborted.
    if let Some(engine) = intruder_engine.as_mut() {
        let _ = timeout(
            Duration::from_millis(RING_RESTORE_DEADLINE_MS),
            &mut *engine,
        )
        .await;
        engine.abort();
    }
    // Clean stop marker of the offline history, after the watcher ended (bounded).
    if let (Ok(()), Some(runtime)) = (&result, stopper.as_ref()) {
        let _ = timeout(
            Duration::from_millis(OFFLINE_STOP_DEADLINE_MS),
            runtime.stop(),
        )
        .await;
    }
    // The ring is silenced and its volume restored whatever ended the server (`Ok` or `Err`).
    shared
        .finish_ring(Duration::from_millis(RING_RESTORE_DEADLINE_MS))
        .await;
    // The alarm light is cleared and closed for good, even when the engine was aborted before
    // its own terminal clear (spec §2.3; auditor constraint C10).
    if let Some(intruder) = shared.intruder.as_ref() {
        intruder.clear_light_final();
    }
    {
        let mut set = connections.lock().await;
        set.abort_all();
        while set.join_next().await.is_some() {}
    }
    if std::fs::symlink_metadata(&socket_path)
        .is_ok_and(|m| std::os::unix::fs::FileTypeExt::is_socket(&m.file_type()))
    {
        let _ = std::fs::remove_file(&socket_path);
    }
    match &result {
        Ok(()) => debug!("server stopped on shutdown"),
        Err(err) => debug!(%err, "server stopped"),
    }
    result
}

/// The alarm light of the intruder engine (spec §2.3): the test hook when set, else the
/// production `FileLight` in the wired runtime directory, else none.
fn intruder_light<S: SessionSource>(state: &ServerState<S>) -> Option<Arc<dyn AlarmLight>> {
    if let Some(hook) = state.intruder_light_hook.clone() {
        return Some(Arc::new(HookLight {
            show_clear: hook,
            refresh: state.intruder_light_refresh_hook.clone(),
        }));
    }
    state
        .intruder_light_dir
        .clone()
        .map(|dir| Arc::new(FileLight::new(dir, state.file_owner_uid)) as Arc<dyn AlarmLight>)
}

/// The adapter of [`IntruderLightHook`] (test rigs only).
struct HookLight {
    show_clear: IntruderLightHook,
    refresh: Option<IntruderLightRefreshHook>,
}

impl AlarmLight for HookLight {
    fn show(&self, started_unix_ms: u64) {
        (self.show_clear)(Some(started_unix_ms));
    }

    fn refresh(&self, since_unix_ms: u64, now_unix_ms: u64) {
        if let Some(hook) = self.refresh.as_ref() {
            hook(since_unix_ms, now_unix_ms);
        }
    }

    fn clear(&self) {
        (self.show_clear)(None);
    }
}

/// Reads logind every `poll_interval_ms` while at least one stream is open and publishes
/// every read; idle otherwise (zero D-Bus traffic without a stream). Returns only when the
/// reading counter overflowed.
async fn poller<S: SessionSource>(shared: Arc<Shared<S>>) -> ServeError {
    let interval = shared.poll_interval();
    loop {
        if shared.is_fatal() {
            return ServeError::PollerEnded;
        }
        while shared.subscribers.load(Ordering::SeqCst) == 0 {
            shared.poller_wake.notified().await;
            if shared.is_fatal() {
                return ServeError::PollerEnded;
            }
        }
        let Some(seq) = shared.reserve_seq() else {
            shared.set_fatal();
            return ServeError::PollerEnded;
        };
        let view = shared.fresh_view().await;
        shared.readings.send_replace(Some(Reading { seq, view }));
        sleep(interval).await;
        if shared.subscribers.load(Ordering::SeqCst) == 0 {
            shared.readings.send_replace(None);
        }
    }
}

/// Accepts connections; a connection beyond `MAX_CONNECTIONS` is dropped at once.
async fn accept_loop<S: SessionSource>(
    listener: UnixListener,
    shared: Arc<Shared<S>>,
    connections: Arc<Mutex<JoinSet<()>>>,
) -> ServeError {
    loop {
        let (stream, _) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::ConnectionAborted | ErrorKind::Interrupted | ErrorKind::WouldBlock
                ) =>
            {
                continue;
            }
            Err(e) => return ServeError::Accept(e.kind()),
        };
        let Ok(permit) = Arc::clone(&shared.connections).try_acquire_owned() else {
            debug!("connection limit reached, dropping an accepted connection");
            drop(stream);
            continue;
        };
        let mut set = connections.lock().await;
        while set.try_join_next().is_some() {}
        set.spawn(handle_connection(stream, permit, Arc::clone(&shared)));
    }
}

/// Why a request head could not be obtained.
enum HeadRead {
    /// A parse error with a status (or `Incomplete` at the deadline).
    Http(HttpError),
    /// EOF or a read error before a complete head.
    Closed,
}

/// Assembles the request head in a buffer capped at `MAX_REQUEST_HEAD_BYTES + 1` bytes,
/// re-parsing after every read with [`parse_request`]; bytes after the head terminator are
/// never read on purpose, and those already received are the body prefix of a body route
/// (ignored on every other route).
async fn read_head(stream: &mut UnixStream, buf: &mut Vec<u8>) -> Result<ParsedRequest, HeadRead> {
    let capacity = MAX_REQUEST_HEAD_BYTES.saturating_add(1);
    loop {
        match parse_request(buf, accepts_body) {
            Ok(parsed) => return Ok(parsed),
            Err(HttpError::Incomplete) => {}
            Err(err) => return Err(HeadRead::Http(err)),
        }
        let room = capacity.saturating_sub(buf.len());
        if room == 0 {
            return Err(HeadRead::Http(HttpError::HeadTooLarge));
        }
        let mut chunk = [0u8; HEAD_CHUNK_BYTES];
        let take = room.min(HEAD_CHUNK_BYTES);
        let Some(window) = chunk.get_mut(..take) else {
            return Err(HeadRead::Closed);
        };
        match stream.read(window).await {
            Ok(0) | Err(_) => return Err(HeadRead::Closed),
            Ok(n) => buf.extend_from_slice(window.get(..n).unwrap_or_default()),
        }
    }
}

/// Lingering close: shuts the write side down, then discards whatever the client still
/// sends (an ignored body, a pipelined request) until it closes, bounded by `linger` and
/// `LINGER_MAX_BYTES`, so that unread input never turns the response into a connection
/// reset. Nothing read here is parsed or kept.
async fn finish(stream: &mut UnixStream, linger: Duration) {
    let _ = stream.shutdown().await;
    let mut sink = [0u8; HEAD_CHUNK_BYTES];
    let mut discarded = 0usize;
    let _ = timeout(linger, async {
        loop {
            match stream.read(&mut sink).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    discarded = discarded.saturating_add(n);
                    if discarded > LINGER_MAX_BYTES {
                        break;
                    }
                }
            }
        }
    })
    .await;
}

/// The lingering bound of a served response (and of every classified tailnet response).
fn served_linger() -> Duration {
    Duration::from_millis(RESPONSE_WRITE_TIMEOUT_MS)
}

/// The lingering bound of a refusal before classification, of a refused Funnel request, and of
/// any Funnel response without a web session (review RHTTP-01).
fn refusal_linger() -> Duration {
    Duration::from_millis(FUNNEL_REFUSAL_LINGER_MS)
}

/// Writes a fully computed response (head only for `HEAD`) under the write bound and
/// closes the connection after a lingering close of at most `linger`.
async fn respond_with(
    stream: &mut UnixStream,
    method: Method,
    response: &Response,
    linger: Duration,
) {
    let mut bytes = if method == Method::Head {
        encode_response_head(response)
    } else {
        encode_response(response)
    };
    debug!(status = response.status, "response");
    let written = write_bounded(stream, &bytes).await.is_ok();
    // GitHub #679: the encoded copy of the body (a located answer carries the position) is
    // wiped as soon as it is written; the caller wipes the response itself.
    bytes.zeroize();
    if written {
        finish(stream, linger).await;
    }
}

/// [`respond_with`] with the served-response linger.
async fn respond(stream: &mut UnixStream, method: Method, response: &Response) {
    respond_with(stream, method, response, served_linger()).await;
}

/// Class permits of one connection; every refusal and every anonymous Funnel response
/// releases them before lingering.
#[derive(Default)]
struct ClassPermits {
    funnel: Option<OwnedSemaphorePermit>,
    anonymous: Option<AnonymousPermit>,
    body_read: Option<BodyReadGuard>,
    stream: Option<FunnelStreamGuard>,
}

impl ClassPermits {
    fn release(&mut self) {
        *self = Self::default();
    }
}

/// What the dispatcher knows about a classified request.
struct RequestContext {
    parsed: ParsedRequest,
    /// Body bytes received together with the head (zeroized on drop).
    prefix: Zeroizing<Vec<u8>>,
    normalized_host: String,
    class: PathClass,
    /// The tailnet caller (`Some` exactly for the tailnet class).
    tailnet: Option<TailnetCaller>,
    /// SHA-256 of a valid web-session token presented on the tailnet path (GitHub #751): read
    /// only with `rp_id` configured, on the state-changing tailnet routes, `/api/activity`, the
    /// auth state, the login verification and the logout. Kept apart from [`Self::session`] so the limiter
    /// keys, challenge bindings, camera view owner and stream of a tailnet caller never change.
    tailnet_session: Option<[u8; 32]>,
    /// Anonymous rate-limit bucket (Funnel only; `UNKNOWN` on the tailnet, never used there).
    hint: ClientHint,
    /// SHA-256 of a valid web-session token (Funnel only).
    session: Option<[u8; 32]>,
}

impl RequestContext {
    fn head(&self) -> &RequestHead {
        &self.parsed.head
    }

    /// The limiter key of the unlock, camera and register routes: the caller's own key on the
    /// tailnet (review PTSN-03), one bucket per web session on Funnel (GitHub #607, review
    /// RWAN-01). A Funnel request without a session never reaches these routes (they are not
    /// Funnel-public); should one, it falls back to its anonymous bucket.
    fn unlock_key(&self) -> LimitKey {
        match (self.tailnet, self.session) {
            (Some(caller), _) => LimitKey::Tailnet(caller),
            (None, Some(hash)) => LimitKey::FunnelSession(hash),
            (None, None) => LimitKey::FunnelAnonymous(self.hint),
        }
    }

    /// The limiter key of malformed register bodies (owner decision Q1 on GitHub #584): the
    /// caller's own register bucket on the tailnet, apart from its unlock key, so a malformed
    /// register request never locks the caller's unlock or camera view. The register routes
    /// are tailnet only; should another caller reach them, it falls back to
    /// [`Self::unlock_key`].
    fn register_body_key(&self) -> LimitKey {
        self.tailnet
            .map_or_else(|| self.unlock_key(), LimitKey::TailnetRegister)
    }

    /// The limiter key of the login routes: the anonymous bucket of the client hint on Funnel,
    /// the caller's own key on the tailnet (GitHub #751; shared with its unlock lockout).
    fn login_key(&self) -> LimitKey {
        match self.tailnet {
            Some(caller) => LimitKey::Tailnet(caller),
            None => LimitKey::FunnelAnonymous(self.hint),
        }
    }

    /// The binding of a login challenge: the anonymous Funnel bucket, or the tailnet caller
    /// (GitHub #751), so one allowed login never redeems another's challenge.
    fn login_binding(&self) -> ChallengeBinding {
        match self.tailnet {
            Some(caller) => ChallengeBinding::Tailnet(caller),
            None => ChallengeBinding::Login(self.hint),
        }
    }

    /// The valid web session of this request on either path (logout, login replacement).
    fn web_session(&self) -> Option<[u8; 32]> {
        self.session.or(self.tailnet_session)
    }

    /// The lock-gate caller of this request (GitHub #607).
    fn lock_caller(&self) -> LockCaller {
        match self.class {
            PathClass::Tailnet => LockCaller::Tailnet,
            PathClass::Funnel => LockCaller::FunnelSession(self.session.unwrap_or([0u8; 32])),
        }
    }

    /// The binding of an unlock or camera-view challenge of this caller: the tailnet caller
    /// (review PTSN-03) or the Funnel web session.
    fn unlock_binding(&self) -> ChallengeBinding {
        match (self.tailnet, self.class, self.session) {
            (Some(caller), _, _) => ChallengeBinding::Tailnet(caller),
            (None, PathClass::Funnel, Some(hash)) => ChallengeBinding::WebSession(hash),
            _ => ChallengeBinding::None,
        }
    }
}

/// Sends `response` for a request of `class`: a Funnel refusal (status ≥ 400) releases every
/// class permit first and lingers at most `FUNNEL_REFUSAL_LINGER_MS`; a served Funnel response
/// without a web session (it holds an anonymous permit) releases every class permit once its
/// bounded write is done and lingers at most `FUNNEL_REFUSAL_LINGER_MS` too, so that a client
/// that never closes holds neither an anonymous, a Funnel nor, for long, a global connection
/// permit (review RHTTP-01, caveat G202-02); anything else keeps the served-response linger.
async fn answer(
    stream: &mut UnixStream,
    method: Method,
    response: &Response,
    class: PathClass,
    permits: &mut ClassPermits,
) {
    if class == PathClass::Funnel && response.status >= 400 {
        permits.release();
        respond_with(stream, method, response, refusal_linger()).await;
    } else if class == PathClass::Funnel && permits.anonymous.is_some() {
        let mut bytes = if method == Method::Head {
            encode_response_head(response)
        } else {
            encode_response(response)
        };
        debug!(status = response.status, "response");
        let written = write_bounded(stream, &bytes).await.is_ok();
        bytes.zeroize();
        permits.release();
        if written {
            finish(stream, refusal_linger()).await;
        }
    } else {
        respond(stream, method, response).await;
    }
}

/// A JSON response with an arbitrary object body.
fn json_value(status: u16, value: &serde_json::Value) -> Response {
    match serde_json::to_vec(value) {
        Ok(body) => Response {
            status,
            content_type: "application/json",
            body,
            extra_headers: Vec::new(),
        },
        Err(_) => Response::json(503, "unavailable"),
    }
}

/// The result string of a head refusal.
fn head_refusal_result(err: HttpError, status: u16) -> &'static str {
    match (err, status) {
        (HttpError::BodyTooLarge, _) => "body_too_large",
        (_, 400) => "bad_request",
        (_, 413) => "body_not_allowed",
        (_, 414) => "path_too_long",
        _ => "head_too_large",
    }
}

/// One connection: bounded head read, then the dispatch order of spec §6.
async fn handle_connection<S: SessionSource>(
    mut stream: UnixStream,
    _permit: OwnedSemaphorePermit,
    shared: Arc<Shared<S>>,
) {
    let head_deadline = deadline(
        Instant::now(),
        Duration::from_millis(REQUEST_HEAD_TIMEOUT_MS),
    );
    let mut buf = Zeroizing::new(Vec::with_capacity(MAX_REQUEST_HEAD_BYTES.saturating_add(1)));
    let parsed = match timeout_at(head_deadline, read_head(&mut stream, &mut buf)).await {
        Ok(Ok(parsed)) => parsed,
        Ok(Err(HeadRead::Http(err))) => {
            if let Some(status) = err.status(&buf) {
                debug!(%err, "request head refused");
                let result = head_refusal_result(err, status);
                respond_with(
                    &mut stream,
                    Method::Get,
                    &Response::json(status, result),
                    refusal_linger(),
                )
                .await;
            }
            return;
        }
        Ok(Err(HeadRead::Closed)) => return,
        Err(_) => {
            debug!("request head deadline, connection closed");
            return;
        }
    };
    let prefix = Zeroizing::new(buf.get(parsed.head_len..).unwrap_or_default().to_vec());
    drop(buf);

    let config = &shared.state.config;
    let method = parsed.head.method;
    let (normalized_host, caller, hint, presented) = {
        let headers: Vec<(&str, &[u8])> = parsed
            .head
            .headers
            .iter()
            .map(|(n, v)| (n.as_str(), v.as_slice()))
            .collect();
        let normalized_host = match check_host(&headers, &config.allowed_hosts) {
            Ok(normalized) => normalized,
            Err(err) => {
                debug!(%err, "misdirected request");
                let response = Response::json(421, "misdirected_request");
                respond_with(&mut stream, method, &response, refusal_linger()).await;
                return;
            }
        };
        let caller =
            match classify_request(&headers, &config.allowed_logins, config.auth.allow_funnel) {
                Ok(caller) => caller,
                Err(err) => {
                    debug!(%err, "identity refused");
                    let response = Response::json(403, "forbidden");
                    respond_with(&mut stream, method, &response, refusal_linger()).await;
                    return;
                }
            };
        if caller.class() == PathClass::Tailnet {
            // GitHub #601 (review RIDN-01): a tailnet request forwarded from one of the host's
            // own addresses was opened by a process of the PC itself; refused on every route.
            let own = &shared.state.self_addresses;
            let now = Instant::now().into_std();
            if let Err(err) = check_tailnet_origin(&headers, || own.addresses(now)) {
                debug!(%err, "tailnet origin refused");
                let response = match err {
                    OriginError::Unavailable => Response::json(503, "unavailable"),
                    OriginError::SelfOrigin | OriginError::Malformed => {
                        Response::json(403, "forbidden")
                    }
                };
                respond_with(&mut stream, method, &response, refusal_linger()).await;
                return;
            }
        }
        // A web-session cookie is read on both paths: on the tailnet it opens the
        // state-changing routes whenever `rp_id` is configured (GitHub #751).
        let hint = if caller.class() == PathClass::Funnel {
            client_hint(&headers)
        } else {
            ClientHint::UNKNOWN
        };
        let presented = session_token_hash(&headers);
        (normalized_host, caller, hint, presented)
    };
    let class = caller.class();
    let tailnet = match &caller {
        Caller::Tailnet(login) => match TailnetCaller::of(login, &config.allowed_logins) {
            Some(tailnet) => Some(tailnet),
            None => {
                debug!("tailnet caller not resolved");
                let response = Response::json(403, "forbidden");
                respond_with(&mut stream, method, &response, refusal_linger()).await;
                return;
            }
        },
        Caller::Funnel => None,
    };
    let mut permits = ClassPermits::default();

    if class == PathClass::Funnel {
        match shared.capacity.enter_funnel() {
            Ok(permit) => permits.funnel = Some(permit),
            Err(_) => {
                debug!("funnel capacity reached");
                answer(
                    &mut stream,
                    method,
                    &Response::json(503, "busy"),
                    class,
                    &mut permits,
                )
                .await;
                return;
            }
        }
        if config.auth.rp_id.as_deref() != Some(normalized_host.as_str()) {
            debug!("funnel host is not the relying party");
            let response = Response::json(421, "misdirected_request");
            answer(&mut stream, method, &response, class, &mut permits).await;
            return;
        }
    }

    let resolved =
        locate_handlers::visible(&shared, route(method, &parsed.head.path), &parsed.head.path);
    debug!(?resolved, "request");
    if let Err(err) = check_read_fetch_metadata(&parsed.head, resolved) {
        debug!(%err, "cross-site read refused");
        let response = Response::json(403, "forbidden");
        answer(&mut stream, method, &response, class, &mut permits).await;
        return;
    }
    let mut session = None;
    if class == PathClass::Funnel {
        let touch = match resolved {
            // The page asks for the history by itself: that is no use of the session (#921).
            Route::Asset(_)
            | Route::AssetLinks
            | Route::Activity
            | Route::NotFound
            | Route::MethodNotAllowed => Touch::Keep,
            _ => Touch::Refresh,
        };
        session = shared.validate_session(presented, touch).await;
        let refusal = if matches!(resolved, Route::RegisterOptions | Route::RegisterVerify) {
            Some(Response::json(403, "forbidden"))
        } else if !is_funnel_public(resolved) && session.is_none() {
            Some(Response::json(403, "login_required"))
        } else {
            None
        };
        if let Some(response) = refusal {
            debug!("funnel request refused before routing");
            answer(&mut stream, method, &response, class, &mut permits).await;
            return;
        }
        if session.is_none() {
            match shared.capacity.enter_anonymous_from(hint) {
                Ok(permit) => permits.anonymous = Some(permit),
                Err(_) => {
                    debug!("anonymous funnel capacity reached");
                    let response = Response::json(503, "busy");
                    answer(&mut stream, method, &response, class, &mut permits).await;
                    return;
                }
            }
        }
    }
    // GitHub #751 (second half of remedy (a) of review RIDN-01, GitHub #601): with `rp_id`
    // configured, the state-changing tailnet routes and `/api/activity` (#921) need a valid web
    // session, checked after the self-origin refusal and before any route work. The session is only read on the
    // routes that use it; without `rp_id` no session can exist and the tailnet stays one-tap.
    let mut tailnet_session = None;
    if class == PathClass::Tailnet && config.auth.rp_id.is_some() {
        if presented.is_some()
            && (requires_tailnet_session(resolved)
                || matches!(
                    resolved,
                    Route::AuthState | Route::LoginVerify | Route::Logout
                ))
        {
            let touch = if resolved == Route::Activity {
                Touch::Keep
            } else {
                Touch::Refresh
            };
            tailnet_session = shared.validate_session(presented, touch).await;
        }
        if requires_tailnet_session(resolved) && tailnet_session.is_none() {
            debug!("tailnet request refused before routing: no web session");
            let response = Response::json(403, "login_required");
            answer(&mut stream, method, &response, class, &mut permits).await;
            return;
        }
    }

    let ctx = RequestContext {
        parsed,
        prefix,
        normalized_host,
        class,
        tailnet,
        tailnet_session,
        hint,
        session,
    };
    let response = match resolved {
        Route::Asset(id) => {
            let embedded = asset(id);
            Some(Response {
                status: 200,
                content_type: embedded.content_type,
                body: embedded.body.to_vec(),
                extra_headers: Vec::new(),
            })
        }
        Route::Status => {
            let view = shared.fresh_view().await;
            Some(match serde_json::to_vec(&view) {
                Ok(body) => Response {
                    status: 200,
                    content_type: "application/json",
                    body,
                    extra_headers: Vec::new(),
                },
                Err(_) => Response::json(503, "unavailable"),
            })
        }
        Route::Events => {
            if method == Method::Head {
                if write_bounded(&mut stream, &encode_sse_head()).await.is_ok() {
                    finish(&mut stream, served_linger()).await;
                }
                return;
            }
            if class == PathClass::Funnel {
                match shared.capacity.enter_funnel_stream() {
                    Ok(slot) => permits.stream = Some(slot),
                    Err(_) => {
                        debug!("funnel stream limit reached");
                        let response = Response::json(503, "too_many_streams");
                        answer(&mut stream, method, &response, class, &mut permits).await;
                        return;
                    }
                }
            }
            serve_stream(stream, Arc::clone(&shared), class, ctx.session).await;
            drop(permits);
            return;
        }
        Route::Lock => Some(match check_lock_csrf(ctx.head(), &ctx.normalized_host) {
            Ok(()) => lock_route(&shared, &ctx).await,
            Err(err) => {
                debug!(%err, "lock refused");
                Response::json(403, "forbidden")
            }
        }),
        Route::Unlock => unlock_route(&shared, &ctx, &mut stream, &mut permits).await,
        Route::AuthState => Some(shared.auth_state_view(&ctx).await),
        Route::LoginOptions => Some(login_options(&shared, &ctx).await),
        Route::LoginVerify => login_verify(&shared, &ctx, &mut stream, &mut permits).await,
        Route::Logout => Some(logout(&shared, &ctx).await),
        Route::UnlockOptions => Some(unlock_options(&shared, &ctx).await),
        Route::LostModeOptions => Some(lost_mode_options(&shared, &ctx).await),
        Route::LostMode => lost_mode_route(&shared, &ctx, &mut stream, &mut permits).await,
        Route::LocateOptions => Some(locate_handlers::locate_options(&shared, &ctx).await),
        Route::Locate => locate_handlers::locate(&shared, &ctx, &mut stream, &mut permits).await,
        Route::RegisterOptions => register_options(&shared, &ctx, &mut stream).await,
        Route::RegisterVerify => register_verify(&shared, &ctx, &mut stream).await,
        Route::Alerts => Some(alerts_response(200, &alerts_view(&shared))),
        Route::AlertsAck => Some(alerts_ack(&shared, &ctx).await),
        Route::Push => Some(push_view_response(&shared).await),
        Route::Battery => Some(battery_response(&shared).await),
        Route::Passkeys => Some(shared.passkeys_view().await),
        Route::Offline => Some(offline_response(&shared)),
        Route::Activity => Some(activity_handlers::activity(&shared, &ctx).await),
        Route::PushSubscribe => {
            push_body_route(&shared, &ctx, &mut stream, PushBodyRoute::Subscribe).await
        }
        Route::PushUnsubscribe => {
            push_body_route(&shared, &ctx, &mut stream, PushBodyRoute::Unsubscribe).await
        }
        Route::PushTest => Some(push_test(&shared, &ctx).await),
        Route::PushReceipt => push_receipt(&shared, &ctx, &mut stream).await,
        Route::Camera => Some(camera_view_response(&shared, &ctx)),
        Route::CameraOptions => Some(camera_options(&shared, &ctx).await),
        Route::CameraStart => camera_start(&shared, &ctx, &mut stream).await,
        Route::CameraStop => Some(camera_stop(&shared, &ctx)),
        Route::CameraStream => camera_stream(&shared, &ctx, &mut stream).await,
        Route::AssetLinks => Some(asset_links_response(&shared, method)),
        Route::Ring => Some(ring_handlers::ring_status(&shared).await),
        Route::IntruderAlarm => Some(intruder_handlers::intruder_status(&shared)),
        Route::IntruderArm => Some(intruder_handlers::intruder_arm(&shared, &ctx).await),
        Route::IntruderDisarmOptions | Route::IntruderThresholdOptions => {
            let threshold = resolved == Route::IntruderThresholdOptions;
            Some(intruder_handlers::passkey_options(&shared, &ctx, threshold).await)
        }
        Route::IntruderDisarm => {
            intruder_handlers::intruder_disarm(&shared, &ctx, &mut stream).await
        }
        Route::IntruderThreshold => {
            intruder_handlers::intruder_threshold(&shared, &ctx, &mut stream).await
        }
        Route::RingOptions => Some(ring_handlers::ring_options(&shared, &ctx).await),
        Route::RingStart => ring_handlers::ring_start(&shared, &ctx, &mut stream).await,
        Route::RingStop => Some(ring_handlers::ring_stop(&shared, &ctx).await),
        Route::NotFound => Some(Response::json(404, "not_found")),
        Route::MethodNotAllowed => {
            let mut response = Response::json(405, "method_not_allowed");
            response
                .extra_headers
                .push(("Allow", allow_header(&ctx.head().path).to_string()));
            Some(response)
        }
    };
    match response {
        Some(mut response) => {
            answer(&mut stream, method, &response, class, &mut permits).await;
            // GitHub #679: every answered body is wiped once written (bounded: at most the
            // body just sent), so a located answer leaves no copy of the position behind.
            response.body.zeroize();
        }
        None => debug!("connection closed without a response"),
    }
}

/// `/.well-known/assetlinks.json` (ADR 2026-12-11): the prebuilt statement on `GET`/`HEAD` on
/// every install, `405` otherwise. Never a cookie, never a log line about the app.
fn asset_links_response<S: SessionSource>(shared: &Shared<S>, method: Method) -> Response {
    match method {
        Method::Get | Method::Head => Response {
            status: 200,
            content_type: "application/json",
            body: shared.asset_links.clone(),
            extra_headers: Vec::new(),
        },
        Method::Post | Method::Other => {
            let mut response = Response::json(405, "method_not_allowed");
            response
                .extra_headers
                .push(("Allow", allow_header(ASSET_LINKS_PATH).to_string()));
            response
        }
    }
}

// ---------------------------------------------------------------------------------------
// Passkey routes (spec §5, §5.1)
// ---------------------------------------------------------------------------------------

/// How a body read ended.
enum BodyOutcome {
    /// The bounded body.
    Body(Zeroizing<Vec<u8>>),
    /// A refusal; `counted` when it is an authentication failure of the caller's key.
    Refuse(Response, bool),
    /// Deadline or peer closed: the connection is closed without a response.
    Close,
}

/// Reads the body of a body route under `BODY_READ_TIMEOUT_MS`, with no mutex held.
async fn read_request_body(stream: &mut UnixStream, ctx: &RequestContext) -> BodyOutcome {
    match read_body(stream, &ctx.prefix, ctx.parsed.framing).await {
        Ok(body) => BodyOutcome::Body(body),
        Err(BodyError::Malformed) => BodyOutcome::Refuse(Response::json(400, "bad_request"), true),
        Err(BodyError::TooLarge) => {
            BodyOutcome::Refuse(Response::json(413, "body_too_large"), false)
        }
        Err(BodyError::Timeout | BodyError::Closed) => BodyOutcome::Close,
    }
}

/// The CSRF, `rp_id` and host gates of every `/api/auth/*` POST route (spec §5): `X-Soos-Action`
/// equal to `action` and the required `Origin` (`403 forbidden`), `rp_id` configured (`403
/// passkeys_not_configured`), effective host equal to `rp_id` (`421`).
fn auth_route_gate<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
    action: &str,
) -> Result<(), Response> {
    let rp_id = shared.state.config.auth.rp_id.as_deref();
    let csrf_host = rp_id.unwrap_or(ctx.normalized_host.as_str());
    if let Err(err) = check_auth_csrf(ctx.head(), csrf_host, action) {
        debug!(%err, "passkey route refused");
        return Err(Response::json(403, "forbidden"));
    }
    rp_host_gate(shared, ctx)
}

/// `rp_id` configured (`403 passkeys_not_configured`) and equal to the effective host (`421`).
fn rp_host_gate<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
) -> Result<(), Response> {
    match shared.state.config.auth.rp_id.as_deref() {
        None => Err(Response::json(403, "passkeys_not_configured")),
        Some(rp_id) if rp_id != ctx.normalized_host => {
            Err(Response::json(421, "misdirected_request"))
        }
        Some(_) => Ok(()),
    }
}

/// Whether an options response names the registered credentials (spec D-1, D-2; ADR
/// 2026-10-12 "Named Credentials on Authenticated Passkey Ceremonies of `soos-remote`").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OptionsCredentials {
    /// Login: discoverable flow, no credential id (OD-3).
    Discoverable,
    /// Unlock and camera: every registered credential as `allow_credentials` (OD-4).
    Registered,
}

/// The options response of a login, unlock or camera ceremony; `allow` is `Some` only for
/// [`OptionsCredentials::Registered`].
fn options_response(
    rp_id: &str,
    challenge: &[u8; CHALLENGE_BYTES],
    allow: Option<serde_json::Value>,
) -> Response {
    let mut body = serde_json::json!({
        "challenge": b64url_encode(challenge),
        "rp_id": rp_id,
        "timeout_ms": WEBAUTHN_TIMEOUT_MS,
    });
    if let (Some(allow), Some(object)) = (allow, body.as_object_mut()) {
        object.insert("allow_credentials".to_string(), allow);
    }
    json_value(200, &body)
}

/// `503 store_unavailable` (sessions already handled by the caller).
fn store_unavailable() -> Response {
    Response::json(503, "store_unavailable")
}

/// The outcome of a store failure on the auth routes.
fn store_error_response(err: StoreError) -> Response {
    debug!(%err, "credential store refused");
    store_unavailable()
}

/// `POST /api/auth/login/options`: Funnel (anonymous bucket of the client hint) or tailnet
/// (GitHub #751: the caller's own limiter key and challenge pool).
async fn login_options<S: SessionSource>(shared: &Shared<S>, ctx: &RequestContext) -> Response {
    if let Err(response) = auth_route_gate(shared, ctx, ACTION_LOGIN_OPTIONS) {
        return response;
    }
    shared
        .issue_options(
            ctx.login_key(),
            ctx.class,
            ChallengePurpose::Login,
            ctx.login_binding(),
            OptionsCredentials::Discoverable,
        )
        .await
}

/// `POST /api/auth/unlock/options` (tailnet, or Funnel with a session).
async fn unlock_options<S: SessionSource>(shared: &Shared<S>, ctx: &RequestContext) -> Response {
    let rp_id = shared.state.config.auth.rp_id.as_deref();
    let csrf_host = rp_id.unwrap_or(ctx.normalized_host.as_str());
    if let Err(err) = check_auth_csrf(ctx.head(), csrf_host, ACTION_UNLOCK_OPTIONS) {
        debug!(%err, "unlock options refused");
        return Response::json(403, "forbidden");
    }
    if !shared.state.config.allow_unlock {
        return Response::json(403, "unlock_disabled");
    }
    if shared.kill_switch_engaged() {
        debug!("unlock options refused: kill switch engaged");
        return Response::json(403, "unlock_disabled");
    }
    if let Err(response) = rp_host_gate(shared, ctx) {
        return response;
    }
    shared
        .issue_options(
            ctx.unlock_key(),
            ctx.class,
            ChallengePurpose::Unlock,
            ctx.unlock_binding(),
            OptionsCredentials::Registered,
        )
        .await
}

/// `POST /api/auth/logout` (Funnel or tailnet; with or without a session).
async fn logout<S: SessionSource>(shared: &Shared<S>, ctx: &RequestContext) -> Response {
    if let Err(response) = auth_route_gate(shared, ctx, ACTION_LOGOUT) {
        return response;
    }
    if let Some(hash) = ctx.web_session() {
        shared.auth.lock().await.sessions.remove(&hash);
    }
    let mut response = Response::json(200, "logged_out");
    response
        .extra_headers
        .push(("Set-Cookie", clear_cookie_header()));
    response
}

/// `POST /api/auth/login/verify`: Funnel, or tailnet (GitHub #751) with the caller's own
/// limiter key and challenge binding.
async fn login_verify<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
    stream: &mut UnixStream,
    permits: &mut ClassPermits,
) -> Option<Response> {
    if let Err(response) = auth_route_gate(shared, ctx, ACTION_LOGIN) {
        return Some(response);
    }
    let key = ctx.login_key();
    if shared.auth.lock().await.locked_out(key, Instant::now()) {
        return Some(Response::json(429, "rate_limited"));
    }
    if ctx.class == PathClass::Funnel && ctx.session.is_none() {
        match shared.capacity.reserve_anonymous_body_read(ctx.hint) {
            Ok(guard) => permits.body_read = Some(guard),
            Err(_) => return Some(Response::json(503, "busy")),
        }
    }
    let body = match read_request_body(stream, ctx).await {
        BodyOutcome::Body(body) => body,
        BodyOutcome::Refuse(response, counted) => {
            permits.body_read = None;
            if counted {
                shared.fail(key).await;
            }
            return Some(response);
        }
        BodyOutcome::Close => return None,
    };
    let Ok(assertion) = decode_assertion(&body) else {
        drop(body);
        shared.fail(key).await;
        permits.body_read = None;
        return Some(Response::json(400, "bad_request"));
    };
    drop(body);
    let Some(rp) = shared.rp.as_ref() else {
        return Some(Response::json(403, "passkeys_not_configured"));
    };
    let checked = {
        let mut auth = shared.auth.lock().await;
        let checked = auth.check_assertion(
            rp,
            ctx.class,
            ChallengePurpose::Login,
            &ctx.login_binding(),
            &assertion,
            Instant::now(),
        );
        if matches!(checked, Err(AssertionFailure::Rejected)) {
            auth.record_failure(key, Instant::now(), &shared.capacity.hints_in_flight());
        }
        checked
    };
    // The verified body is done with; the anonymous body-read slot is released before the
    // store and session work.
    drop(assertion);
    permits.body_read = None;
    let verified = match checked {
        Ok(verified) => verified,
        Err(AssertionFailure::Rejected) => return Some(Response::json(403, "passkey_rejected")),
        Err(AssertionFailure::Store(err)) => return Some(store_error_response(err)),
    };
    if let Err(err) = shared.persist_counter(&verified).await {
        return Some(store_error_response(err));
    }
    let mut token = Zeroizing::new([0u8; SESSION_TOKEN_BYTES]);
    if (shared.state.random)(token.as_mut_slice()).is_err() {
        return Some(Response::json(503, "unavailable"));
    }
    let created = {
        let mut auth = shared.auth.lock().await;
        if let Some(previous) = ctx.web_session() {
            auth.sessions.remove(&previous);
        }
        auth.sessions.create(
            shared
                .state
                .session_time(crate::websession::suspend_aware_now()),
            *token,
            verified.credential_hash,
        )
    };
    let Ok(issued) = created else {
        return Some(Response::json(429, "too_many_sessions"));
    };
    audit::login_accepted(ctx.class, &verified.credential_hash);
    let mut response = Response::json(200, "logged_in");
    response
        .extra_headers
        .push(("Set-Cookie", set_cookie_header(&issued)));
    Some(response)
}

/// `POST /api/unlock` (spec §5.1): CSRF → `allow_unlock` → `rp_id` → body present → host →
/// lockout → body → assertion (`unlock` purpose, caller class and binding) → counter
/// persistence → the unchanged unlock flow.
async fn unlock_route<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
    stream: &mut UnixStream,
    permits: &mut ClassPermits,
) -> Option<Response> {
    if let Err(err) = check_unlock_csrf(ctx.head(), &ctx.normalized_host) {
        debug!(%err, "unlock refused");
        return Some(Response::json(403, "forbidden"));
    }
    if !shared.state.config.allow_unlock {
        debug!("unlock refused: allow_unlock is false");
        return Some(Response::json(403, "unlock_disabled"));
    }
    if shared.kill_switch_engaged() {
        debug!("unlock refused: kill switch engaged");
        return Some(Response::json(403, "unlock_disabled"));
    }
    if shared.state.config.auth.rp_id.is_none() {
        return Some(Response::json(403, "passkeys_not_configured"));
    }
    if !ctx.parsed.has_body() {
        debug!("unlock refused: no passkey assertion");
        return Some(Response::json(403, "passkey_required"));
    }
    if let Err(response) = rp_host_gate(shared, ctx) {
        return Some(response);
    }
    let key = ctx.unlock_key();
    if shared.auth.lock().await.locked_out(key, Instant::now()) {
        shared.audit_unlock_refused(ctx.class);
        return Some(Response::json(429, "rate_limited"));
    }
    let body = match read_request_body(stream, ctx).await {
        BodyOutcome::Body(body) => body,
        BodyOutcome::Refuse(response, counted) => {
            if counted {
                shared.fail_unlock(key, ctx.class).await;
            }
            return Some(response);
        }
        BodyOutcome::Close => return None,
    };
    let Ok(assertion) = decode_assertion(&body) else {
        drop(body);
        shared.fail_unlock(key, ctx.class).await;
        return Some(Response::json(400, "bad_request"));
    };
    drop(body);
    let Some(rp) = shared.rp.as_ref() else {
        return Some(Response::json(403, "passkeys_not_configured"));
    };
    let (checked, locked_out_now, device_bound_refused) = {
        let mut auth = shared.auth.lock().await;
        let checked = auth.check_assertion(
            rp,
            ctx.class,
            ChallengePurpose::Unlock,
            &ctx.unlock_binding(),
            &assertion,
            Instant::now(),
        );
        let policy = shared.state.device_bound;
        let device_bound_refused =
            matches!(&checked, Ok(v) if v.refused_by(policy, DeviceBoundAction::Unlock));
        let mut locked_out_now = false;
        if device_bound_refused || matches!(checked, Err(AssertionFailure::Rejected)) {
            auth.record_failure(key, Instant::now(), &shared.capacity.hints_in_flight());
            locked_out_now = auth.locked_out(key, Instant::now());
        }
        (checked, locked_out_now, device_bound_refused)
    };
    drop(assertion);
    let verified = match checked {
        Ok(verified) if device_bound_refused => {
            debug!("unlock refused: device-bound credential required");
            shared.audit_unlock_refused(ctx.class);
            // The assertion was valid: its counter is stored like on success (clone detection).
            if let Err(err) = shared.persist_counter(&verified).await {
                return Some(store_error_response(err));
            }
            if locked_out_now {
                audit::unlock_locked_out(ctx.class);
            }
            return Some(Response::json(403, "device_bound_required"));
        }
        Ok(verified) => verified,
        Err(AssertionFailure::Rejected) => {
            debug!("unlock refused: passkey assertion rejected");
            shared.audit_unlock_refused(ctx.class);
            if locked_out_now {
                audit::unlock_locked_out(ctx.class);
            }
            return Some(Response::json(403, "passkey_rejected"));
        }
        Err(AssertionFailure::Store(err)) => return Some(store_error_response(err)),
    };
    if let Err(err) = shared.persist_counter(&verified).await {
        return Some(store_error_response(err));
    }
    permits.body_read = None;
    Some(unlock_flow(shared, ctx.class, &verified.credential_hash).await)
}

/// `POST /api/auth/lost-mode/options` (tailnet, or Funnel with a session): CSRF (Origin
/// required) → `rp_id` and host → a `LostMode` challenge on the unlock limiter key (shared
/// lockout). Not gated by `allow_unlock` or the kill switch (GitHub #570).
async fn lost_mode_options<S: SessionSource>(shared: &Shared<S>, ctx: &RequestContext) -> Response {
    let rp_id = shared.state.config.auth.rp_id.as_deref();
    let csrf_host = rp_id.unwrap_or(ctx.normalized_host.as_str());
    if let Err(err) = check_auth_csrf(ctx.head(), csrf_host, ACTION_LOST_MODE_OPTIONS) {
        debug!(%err, "lost mode options refused");
        return Response::json(403, "forbidden");
    }
    if let Err(response) = rp_host_gate(shared, ctx) {
        return response;
    }
    shared
        .issue_options(
            ctx.unlock_key(),
            ctx.class,
            ChallengePurpose::LostMode,
            ctx.unlock_binding(),
            OptionsCredentials::Registered,
        )
        .await
}

/// A counted lost-mode failure of `key`: the shared lockout, and the refusal audit line (rate
/// gated).
async fn fail_lost_mode<S: SessionSource>(shared: &Shared<S>, key: LimitKey, class: PathClass) {
    let in_flight = shared.capacity.hints_in_flight();
    {
        let mut auth = shared.auth.lock().await;
        auth.record_failure(key, Instant::now(), &in_flight);
    }
    if shared.lost_mode_refused_audit.pass() {
        audit::lost_mode_refused(class);
    }
}

/// `POST /api/lost-mode` (GitHub #570): CSRF (Origin required) → `rp_id` → body present → host
/// → lockout → bounded body → `LostMode` assertion with user verification (caller class and
/// binding, single use) → counter persistence → the audit line → the daemon is asked to arm
/// its latch. The route can only **arm**; no route clears lost mode (`soos-admin lost-mode
/// clear` as root on the PC does), so a stolen session or passkey never removes the
/// restriction.
async fn lost_mode_route<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
    stream: &mut UnixStream,
    permits: &mut ClassPermits,
) -> Option<Response> {
    let rp_id = shared.state.config.auth.rp_id.as_deref();
    let csrf_host = rp_id.unwrap_or(ctx.normalized_host.as_str());
    if let Err(err) = check_auth_csrf(ctx.head(), csrf_host, ACTION_LOST_MODE) {
        debug!(%err, "lost mode refused");
        return Some(Response::json(403, "forbidden"));
    }
    if rp_id.is_none() {
        return Some(Response::json(403, "passkeys_not_configured"));
    }
    if !ctx.parsed.has_body() {
        debug!("lost mode refused: no passkey assertion");
        return Some(Response::json(403, "passkey_required"));
    }
    if let Err(response) = rp_host_gate(shared, ctx) {
        return Some(response);
    }
    let key = ctx.unlock_key();
    if shared.auth.lock().await.locked_out(key, Instant::now()) {
        if shared.lost_mode_refused_audit.pass() {
            audit::lost_mode_refused(ctx.class);
        }
        return Some(Response::json(429, "rate_limited"));
    }
    let body = match read_request_body(stream, ctx).await {
        BodyOutcome::Body(body) => body,
        BodyOutcome::Refuse(response, counted) => {
            if counted {
                fail_lost_mode(shared, key, ctx.class).await;
            }
            return Some(response);
        }
        BodyOutcome::Close => return None,
    };
    let Ok(assertion) = decode_assertion(&body) else {
        drop(body);
        fail_lost_mode(shared, key, ctx.class).await;
        return Some(Response::json(400, "bad_request"));
    };
    drop(body);
    let Some(rp) = shared.rp.as_ref() else {
        return Some(Response::json(403, "passkeys_not_configured"));
    };
    let checked = {
        let mut auth = shared.auth.lock().await;
        let checked = auth.check_assertion(
            rp,
            ctx.class,
            ChallengePurpose::LostMode,
            &ctx.unlock_binding(),
            &assertion,
            Instant::now(),
        );
        if matches!(checked, Err(AssertionFailure::Rejected)) {
            auth.record_failure(key, Instant::now(), &shared.capacity.hints_in_flight());
        }
        checked
    };
    drop(assertion);
    let verified = match checked {
        Ok(verified) => verified,
        Err(AssertionFailure::Rejected) => {
            debug!("lost mode refused: passkey assertion rejected");
            if shared.lost_mode_refused_audit.pass() {
                audit::lost_mode_refused(ctx.class);
            }
            return Some(Response::json(403, "passkey_rejected"));
        }
        Err(AssertionFailure::Store(err)) => return Some(store_error_response(err)),
    };
    if let Err(err) = shared.persist_counter(&verified).await {
        return Some(store_error_response(err));
    }
    permits.body_read = None;
    let Some(sink) = shared.state.lost_mode.as_ref() else {
        debug!("lost mode refused: no daemon client wired");
        return Some(Response::json(503, "unavailable"));
    };
    audit::lost_mode_requested(ctx.class, &verified.credential_hash);
    match timeout(
        Duration::from_millis(LOST_MODE_FLOW_DEADLINE_MS),
        sink.arm(),
    )
    .await
    {
        Ok(Ok(())) => Some(Response::json(202, "lost_mode_armed")),
        Ok(Err(err)) => {
            debug!(%err, "lost mode arm failed");
            Some(Response::json(503, "unavailable"))
        }
        Err(_) => {
            debug!("lost mode flow deadline");
            Some(Response::json(503, "unavailable"))
        }
    }
}

/// The verdict on a typed enrollment code against the code file.
enum CodeCheck {
    /// The code matches an unexpired code file with this hash.
    Valid([u8; 32]),
    /// No valid code (a counted failure).
    Rejected,
}

/// `POST /api/auth/register/options` (tailnet only).
async fn register_options<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
    stream: &mut UnixStream,
) -> Option<Response> {
    if let Err(response) = auth_route_gate(shared, ctx, ACTION_REGISTER_OPTIONS) {
        return Some(response);
    }
    let key = ctx.unlock_key();
    let body_key = ctx.register_body_key();
    {
        let mut auth = shared.auth.lock().await;
        let now = Instant::now();
        if auth.locked_out(key, now)
            || auth.locked_out(body_key, now)
            || auth.options_exhausted(key, now)
        {
            return Some(Response::json(429, "rate_limited"));
        }
    }
    let body = match read_request_body(stream, ctx).await {
        BodyOutcome::Body(body) => body,
        BodyOutcome::Refuse(response, counted) => {
            if counted {
                shared.fail(body_key).await;
            }
            return Some(response);
        }
        BodyOutcome::Close => return None,
    };
    let Ok(code) = decode_register_options(&body) else {
        drop(body);
        shared.fail(body_key).await;
        return Some(Response::json(400, "bad_request"));
    };
    drop(body);
    let code_hash = match shared.check_code(Some(&code)).await {
        CodeCheck::Valid(hash) => hash,
        CodeCheck::Rejected => {
            shared.fail(key).await;
            return Some(Response::json(403, "enroll_code_rejected"));
        }
    };
    drop(code);
    let Some(rp) = shared.rp.as_ref() else {
        return Some(Response::json(403, "passkeys_not_configured"));
    };
    let rp_id = rp.rp_id().to_string();
    let mut auth = shared.auth.lock().await;
    let (stored_handle, exclude) = match auth.store_snapshot() {
        Ok(Some(file)) => {
            if file.passkeys.len() >= MAX_PASSKEYS {
                return Some(Response::json(409, "passkey_limit"));
            }
            let exclude: Vec<String> = file
                .passkeys
                .iter()
                .map(|r| b64url_encode(&r.credential_id))
                .collect();
            (Some(file.user_handle), exclude)
        }
        Ok(None) => (None, Vec::new()),
        Err(err) => return Some(store_error_response(err)),
    };
    let user_handle = match stored_handle {
        Some(handle) => handle,
        None => {
            let mut fresh = [0u8; USER_HANDLE_BYTES];
            if (shared.state.random)(&mut fresh).is_err() {
                return Some(Response::json(503, "unavailable"));
            }
            fresh
        }
    };
    let mut challenge = Zeroizing::new([0u8; CHALLENGE_BYTES]);
    if (shared.state.random)(challenge.as_mut_slice()).is_err() {
        return Some(Response::json(503, "unavailable"));
    }
    let now = Instant::now();
    if auth
        .challenges
        .issue(
            now,
            PathClass::Tailnet,
            ChallengePurpose::Register,
            ChallengeBinding::EnrollCode(code_hash),
            Some(PendingRegistration { user_handle }),
            *challenge,
        )
        .is_err()
    {
        return Some(Response::json(429, "too_many_challenges"));
    }
    auth.record_issuance(key, now, &[]);
    drop(auth);
    Some(json_value(
        200,
        &serde_json::json!({
            "challenge": b64url_encode(challenge.as_slice()),
            "rp_id": rp_id,
            "timeout_ms": WEBAUTHN_TIMEOUT_MS,
            "user_id": b64url_encode(&user_handle),
            "exclude_credentials": exclude,
        }),
    ))
}

/// `POST /api/auth/register/verify` (tailnet only).
async fn register_verify<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
    stream: &mut UnixStream,
) -> Option<Response> {
    if let Err(response) = auth_route_gate(shared, ctx, ACTION_REGISTER) {
        return Some(response);
    }
    let key = ctx.unlock_key();
    let body_key = ctx.register_body_key();
    {
        let mut auth = shared.auth.lock().await;
        let now = Instant::now();
        if auth.locked_out(key, now) || auth.locked_out(body_key, now) {
            return Some(Response::json(429, "rate_limited"));
        }
    }
    let body = match read_request_body(stream, ctx).await {
        BodyOutcome::Body(body) => body,
        BodyOutcome::Refuse(response, counted) => {
            if counted {
                shared.fail(body_key).await;
            }
            return Some(response);
        }
        BodyOutcome::Close => return None,
    };
    let Ok(registration) = decode_registration(&body) else {
        drop(body);
        shared.fail(body_key).await;
        return Some(Response::json(400, "bad_request"));
    };
    drop(body);
    let Some(rp) = shared.rp.as_ref() else {
        return Some(Response::json(403, "passkeys_not_configured"));
    };
    let Ok(client) = parse_client_data(rp, &registration.client_data_json, CeremonyType::Create)
    else {
        shared.fail(key).await;
        return Some(Response::json(403, "passkey_rejected"));
    };
    let code_hash = match shared.check_code(None).await {
        CodeCheck::Valid(hash) => hash,
        CodeCheck::Rejected => {
            shared.fail(key).await;
            return Some(Response::json(403, "enroll_code_rejected"));
        }
    };
    let verified = {
        let mut auth = shared.auth.lock().await;
        let taken = auth.challenges.take(
            Instant::now(),
            PathClass::Tailnet,
            ChallengePurpose::Register,
            &ChallengeBinding::EnrollCode(code_hash),
            &client.challenge,
        );
        let checked = match taken {
            Ok(Taken::Register(pending)) => {
                verify_registration(rp, &registration.id, &registration.attestation_object)
                    .map(|credential| (pending, credential))
                    .ok()
            }
            Ok(Taken::Plain) | Err(_) => None,
        };
        if checked.is_none() {
            auth.record_failure(key, Instant::now(), &[]);
        }
        checked
    };
    let transports = registration.transports;
    drop(registration);
    let Some((pending, credential)) = verified else {
        return Some(Response::json(403, "passkey_rejected"));
    };
    let created_unix_s = shared.now_unix_s();
    let registered_hash = credential_hash(&credential.credential_id);
    let written = shared
        .store_update(move |current| {
            let record = PasskeyRecord {
                credential_id: credential.credential_id,
                public_key: credential.public_key,
                sign_count: credential.sign_count,
                backup_eligible: credential.backup_eligible,
                backup_state: credential.backup_state,
                created_unix_s,
                transports,
            };
            let mut file = match current {
                None => PasskeyFile {
                    user_handle: pending.user_handle,
                    passkeys: Vec::new(),
                },
                Some(file) => file,
            };
            if !bool::from(file.user_handle.ct_eq(&pending.user_handle)) {
                return Err(StoreError::UserHandleConflict);
            }
            if file.passkeys.iter().any(|r| {
                r.credential_id.len() == record.credential_id.len()
                    && bool::from(r.credential_id.ct_eq(&record.credential_id))
            }) {
                return Err(StoreError::Duplicate);
            }
            if file.passkeys.len() >= MAX_PASSKEYS {
                return Err(StoreError::Full);
            }
            file.passkeys.push(record);
            Ok((file, ()))
        })
        .await;
    match written {
        Ok(()) => {
            if let Some(dir) = shared.socket_dir() {
                remove_code_file(dir);
            }
            {
                let mut auth = shared.auth.lock().await;
                auth.reset_code_attempts();
                // Re-reads the store now, so the passkey-set watch reports the new passkey
                // at once (GitHub #478).
                auth.revoke();
            }
            audit::passkey_registered(&registered_hash);
            Some(Response::json(200, "registered"))
        }
        Err(StoreError::UserHandleConflict) => Some(Response::json(409, "registration_conflict")),
        Err(StoreError::Duplicate) => Some(Response::json(409, "already_registered")),
        Err(StoreError::Full) => Some(Response::json(409, "passkey_limit")),
        Err(err) => Some(store_error_response(err)),
    }
}

/// Who a lock-gate entry belongs to (GitHub #607). `Debug` redacted (session hash).
#[derive(Clone, Copy, PartialEq, Eq)]
enum LockCaller {
    /// Any tailnet caller.
    Tailnet,
    /// One Funnel web session (SHA-256 of its token).
    FunnelSession([u8; 32]),
}

impl std::fmt::Debug for LockCaller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Tailnet => f.write_str("LockCaller::Tailnet"),
            Self::FunnelSession(_) => f.write_str("LockCaller::FunnelSession(<redacted>)"),
        }
    }
}

/// The last accepted lock of each recent caller: at most `MAX_WEB_SESSIONS + 1` entries
/// (the tailnet and every web session that can be valid at once).
#[derive(Default)]
struct LockGates {
    entries: Vec<(LockCaller, Instant)>,
}

impl LockGates {
    fn interval() -> Duration {
        Duration::from_millis(MIN_LOCK_INTERVAL_MS)
    }

    /// Drops the entries older than `MIN_LOCK_INTERVAL_MS`; true when `caller` still has one.
    fn limited(&mut self, caller: LockCaller, now: Instant) -> bool {
        self.entries
            .retain(|(_, at)| now.saturating_duration_since(*at) < Self::interval());
        self.entries.iter().any(|(c, _)| *c == caller)
    }

    /// Records an accepted lock of `caller` (after [`LockGates::limited`] answered false),
    /// replacing the oldest entry when the table is full.
    fn record(&mut self, caller: LockCaller, now: Instant) {
        self.entries.retain(|(c, _)| *c != caller);
        if self.entries.len() > MAX_WEB_SESSIONS {
            let oldest = self
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, (_, at))| *at)
                .map(|(index, _)| index);
            if let Some(index) = oldest {
                self.entries.remove(index);
            }
        }
        self.entries.push((caller, now));
    }
}

/// `POST /api/lock` after its CSRF check: `allow_lock` → `allow_lock_funnel` on the Funnel
/// path → [`lock_flow`] (GitHub #607).
async fn lock_route<S: SessionSource>(shared: &Shared<S>, ctx: &RequestContext) -> Response {
    let gates = shared.state.gates;
    if !gates.allow_lock {
        debug!("lock refused: allow_lock is false");
        return Response::json(403, "lock_disabled");
    }
    if ctx.class == PathClass::Funnel && !gates.allow_lock_funnel {
        debug!("lock refused: allow_lock_funnel is false");
        return Response::json(403, "lock_tailnet_only");
    }
    lock_flow(shared, ctx.class, ctx.lock_caller()).await
}

/// D9: rate limit of the caller → fresh snapshot → `select_session` → `LockSession`,
/// serialized under the lock gate and bounded by `LOCK_FLOW_DEADLINE_MS`. The interval is
/// recorded per caller only when `lock_session` is called (a failed call still counts;
/// `409`/`503` from the snapshot do not). Every accepted lock leaves one `info` audit line
/// naming the path class, without identity or session id.
async fn lock_flow<S: SessionSource>(
    shared: &Shared<S>,
    class: PathClass,
    caller: LockCaller,
) -> Response {
    let flow = async {
        let mut gate = shared.lock_gate.lock().await;
        if gate.limited(caller, Instant::now()) {
            return Response::json(429, "rate_limited");
        }
        let (_, result) = shared.fresh_read().await;
        let sessions = match result {
            Ok(sessions) => sessions,
            Err(err) => {
                debug!(%err, "lock snapshot failed");
                return Response::json(503, "unavailable");
            }
        };
        let Some(session) = select_session(&sessions, shared.uid()) else {
            return Response::json(409, "no_session");
        };
        if session.locked {
            return Response::json(409, "already_locked");
        }
        gate.record(caller, Instant::now());
        audit::lock_requested(class);
        match shared.state.source.lock_session(&session.id).await {
            Ok(()) => Response::json(202, "lock_requested"),
            Err(err) => {
                debug!(%err, "lock call failed");
                Response::json(503, "unavailable")
            }
        }
    };
    match timeout(Duration::from_millis(LOCK_FLOW_DEADLINE_MS), flow).await {
        Ok(response) => response,
        Err(_) => {
            debug!("lock flow deadline");
            Response::json(503, "unavailable")
        }
    }
}

/// ADR 2026-10-06: rate limit → fresh snapshot → `select_session` → `UnlockSession`,
/// serialized under the unlock gate and bounded by `UNLOCK_FLOW_DEADLINE_MS`; the mirror of
/// [`lock_flow`]. The interval is recorded only when `unlock_session` is called. Every accepted
/// unlock (one that reaches `unlock_session`) leaves one `info` audit line without identity or
/// session id.
async fn unlock_flow<S: SessionSource>(
    shared: &Shared<S>,
    class: PathClass,
    credential_hash: &[u8; 32],
) -> Response {
    // Set once `UnlockSession` is about to be written to the bus (GitHub #612): from then on
    // logind may execute it whatever happens to the reply, so a timeout is "unconfirmed".
    let sent = std::sync::atomic::AtomicBool::new(false);
    // Boot clock at that moment, for the history (GitHub #921).
    let sent_boot_ms = AtomicU64::new(0);
    let flow = async {
        let mut gate = shared.unlock_gate.lock().await;
        if let Some(last) = *gate {
            if Instant::now().saturating_duration_since(last)
                < Duration::from_millis(MIN_UNLOCK_INTERVAL_MS)
            {
                return Response::json(429, "rate_limited");
            }
        }
        let (_, result) = shared.fresh_read().await;
        let sessions = match result {
            Ok(sessions) => sessions,
            Err(err) => {
                debug!(%err, "unlock snapshot failed");
                return Response::json(503, "unavailable");
            }
        };
        let Some(session) = select_session(&sessions, shared.uid()) else {
            return Response::json(409, "no_session");
        };
        if !session.locked {
            return Response::json(409, "already_unlocked");
        }
        if shared.kill_switch_engaged() {
            debug!("unlock refused: kill switch engaged before UnlockSession");
            return Response::json(403, "unlock_disabled");
        }
        // GitHub #817 (owner decision of 2026-12-19): the daemon owns `[hwkey] mode`; a mode
        // that requires the security key refuses the remote unlock too. Asked last, so only an
        // authenticated request that would otherwise unlock reaches the daemon; no answer is a
        // refusal (fail closed).
        if let Some(permit) = shared.state.unlock_permit.as_ref() {
            match permit.check().await {
                Ok(UnlockPermit::Permitted) => {}
                Ok(UnlockPermit::KeyRequired) => {
                    debug!("unlock refused: the security key mode requires the key");
                    return Response::json(403, "key_required");
                }
                // GitHub #684 (owner decision of 2026-12-23): the rate limit the daemon shares
                // with the proximity tap unlock. Same answer as this flow's own interval and the
                // per-caller lockout; neither the interval nor a caller failure is recorded.
                Ok(UnlockPermit::RateLimited) => {
                    debug!("unlock refused: the rate limit shared with the tap unlock");
                    return Response::json(429, "rate_limited");
                }
                // GitHub #908 (owner decision 3 of 2026-12-23): lost mode refuses the remote
                // unlock with the existing class and wording of the kill switch (no new reason
                // on the wire); neither the interval nor a caller failure is recorded.
                Ok(UnlockPermit::LostMode) => {
                    debug!("unlock refused: lost mode is armed on the PC");
                    return Response::json(403, "unlock_disabled");
                }
                Ok(UnlockPermit::LockedOut) => {
                    debug!("unlock refused: the tap unlock path is locked out");
                    shared.audit_unlock_refused(class);
                    return Response::json(429, "rate_limited");
                }
                Err(err) => {
                    debug!(%err, "unlock refused: no remote unlock permit from the daemon");
                    return Response::json(503, "unavailable");
                }
            }
        }
        *gate = Some(Instant::now());
        audit::unlock_requested(class, credential_hash);
        sent.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(history) = shared.history.as_ref() {
            sent_boot_ms.store(history.boot_ms(), Ordering::SeqCst);
        }
        match shared.state.source.unlock_session(&session.id).await {
            Ok(()) => {
                note_own_unlock(shared, class, &sent_boot_ms);
                // An accepted unlock from the Internet is pushed to every subscribed device
                // (GitHub #478); a tailnet unlock is not.
                if class == PathClass::Funnel {
                    if let Some(push) = shared.push.as_ref() {
                        push.note_activity(ActivityNotice {
                            funnel_unlocks: 1,
                            ..ActivityNotice::default()
                        });
                    }
                }
                Response::json(202, "unlock_requested")
            }
            Err(SourceError::Timeout) => {
                debug!("unlock call sent, reply timed out");
                note_own_unlock(shared, class, &sent_boot_ms);
                unconfirmed_unlock(shared, class)
            }
            Err(err) => {
                debug!(%err, "unlock call failed");
                Response::json(503, "unavailable")
            }
        }
    };
    match timeout(Duration::from_millis(UNLOCK_FLOW_DEADLINE_MS), flow).await {
        Ok(response) => response,
        Err(_) if sent.load(std::sync::atomic::Ordering::SeqCst) => {
            debug!("unlock flow deadline after UnlockSession was sent");
            note_own_unlock(shared, class, &sent_boot_ms);
            unconfirmed_unlock(shared, class)
        }
        Err(_) => {
            debug!("unlock flow deadline");
            Response::json(503, "unavailable")
        }
    }
}

/// Tells the history that this unlock came from the phone page (GitHub #921). It is a proposal: the
/// history names an unlock only when it saw the PC open.
fn note_own_unlock<S: SessionSource>(shared: &Shared<S>, class: PathClass, sent_ms: &AtomicU64) {
    if let Some(history) = shared.history.as_ref() {
        history.note_own(class, sent_ms.load(Ordering::SeqCst));
    }
}

/// `UnlockSession` was written to the bus but its outcome is unknown (GitHub #612): logind may
/// have unlocked the session, so the answer is `202 unlock_unconfirmed` and the page waits for
/// the status stream instead of reporting a failure. A Funnel request is pushed like an
/// accepted one, so the owner hears about a possible unlock from the Internet.
fn unconfirmed_unlock<S: SessionSource>(shared: &Shared<S>, class: PathClass) -> Response {
    if class == PathClass::Funnel {
        if let Some(push) = shared.push.as_ref() {
            push.note_activity(ActivityNotice {
                funnel_unlocks: 1,
                ..ActivityNotice::default()
            });
        }
    }
    Response::json(202, "unlock_unconfirmed")
}

// ---------------------------------------------------------------------------------------
// Failed-password alerts (ADR 2026-10-06 "Failed-Password Alerts in `soos-remote` From the
// System Journal", architect spec §6)
// ---------------------------------------------------------------------------------------

/// The current alerts view (`disabled` when the feature is off).
fn alerts_view<S: SessionSource>(shared: &Shared<S>) -> AlertsView {
    shared
        .alerts
        .as_ref()
        .map_or_else(AlertsView::disabled, |runtime| runtime.view())
}

/// A JSON response carrying a view; a serialisation failure is `503 unavailable`.
fn alerts_response(status: u16, view: &AlertsView) -> Response {
    match serde_json::to_vec(view) {
        Ok(body) => Response {
            status,
            content_type: "application/json",
            body,
            extra_headers: Vec::new(),
        },
        Err(_) => Response::json(503, "unavailable"),
    }
}

/// `POST /api/alerts/ack`: CSRF → disabled → snapshot headers → rate gate → book →
/// epoch → `through` → apply and persist (spec §6 gate order).
async fn alerts_ack<S: SessionSource>(shared: &Shared<S>, ctx: &RequestContext) -> Response {
    if let Err(err) = check_alerts_ack_csrf(ctx.head(), &ctx.normalized_host) {
        debug!(%err, "alerts acknowledgement refused");
        return Response::json(403, "forbidden");
    }
    let Some(runtime) = shared.alerts.as_ref() else {
        return Response::json(403, "alerts_disabled");
    };
    let target = match parse_alerts_ack_headers(ctx.head()) {
        Ok(target) => target,
        Err(err) => {
            debug!(%err, "alerts acknowledgement refused");
            return Response::json(400, "bad_request");
        }
    };
    {
        let mut gate = runtime.ack_gate.lock().await;
        let now = Instant::now();
        if gate.is_some_and(|last| {
            now.duration_since(last) < Duration::from_millis(MIN_ALERT_ACK_INTERVAL_MS)
        }) {
            return Response::json(429, "rate_limited");
        }
        *gate = Some(now);
    }
    match runtime.acknowledge(target.epoch, target.through) {
        Ok(view) => alerts_response(200, &view),
        Err(AckRefusal::Unavailable) => Response::json(503, "unavailable"),
        Err(AckRefusal::StaleView) => Response::json(409, "stale_view"),
        Err(AckRefusal::BeyondNewest) => Response::json(400, "bad_request"),
    }
}

// ---------------------------------------------------------------------------------------
// Web Push (ADR 2026-10-06 "Web Push Notifications for Failed-Password Alerts Through a
// Separate Sender Unit", architect spec §6)
// ---------------------------------------------------------------------------------------

/// `GET|HEAD /api/push` (the disabled view when push is off).
async fn push_view_response<S: SessionSource>(shared: &Shared<S>) -> Response {
    let view = match shared.push.as_ref() {
        Some(runtime) => runtime.view().await,
        None => PushView::disabled(),
    };
    match serde_json::to_vec(&view) {
        Ok(body) => Response {
            status: 200,
            content_type: "application/json",
            body,
            extra_headers: Vec::new(),
        },
        Err(_) => Response::json(503, "unavailable"),
    }
}

/// The two push body routes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PushBodyRoute {
    Subscribe,
    Unsubscribe,
}

/// CSRF → enabled → available: the checks every push `POST` passes before its gate.
fn push_route_checks<'a, S: SessionSource>(
    shared: &'a Shared<S>,
    ctx: &RequestContext,
    action: &str,
) -> Result<&'a Arc<PushRuntime>, Response> {
    if let Err(err) = check_push_csrf(ctx.head(), &ctx.normalized_host, action) {
        debug!(%err, "push route refused");
        return Err(Response::json(403, "forbidden"));
    }
    let Some(runtime) = shared.push.as_ref() else {
        return Err(Response::json(403, "push_disabled"));
    };
    if let Err((status, result)) = runtime.availability() {
        return Err(Response::json(status, result));
    }
    Ok(runtime)
}

/// `POST /api/push/subscribe` and `POST /api/push/unsubscribe` (spec §6.2, §6.3): CSRF →
/// enabled → available → shared rate gate, all before the body; then the bounded body read
/// (no mutex held) and the handler.
async fn push_body_route<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
    stream: &mut UnixStream,
    which: PushBodyRoute,
) -> Option<Response> {
    let action = match which {
        PushBodyRoute::Subscribe => ACTION_PUSH_SUBSCRIBE,
        PushBodyRoute::Unsubscribe => ACTION_PUSH_UNSUBSCRIBE,
    };
    let runtime = match push_route_checks(shared, ctx, action) {
        Ok(runtime) => Arc::clone(runtime),
        Err(response) => return Some(response),
    };
    if !runtime.pass_route_gate().await {
        return Some(Response::json(429, "rate_limited"));
    }
    let body = match read_request_body(stream, ctx).await {
        BodyOutcome::Body(body) => body,
        BodyOutcome::Refuse(response, _) => return Some(response),
        BodyOutcome::Close => return None,
    };
    let (status, result) = match which {
        PushBodyRoute::Subscribe => runtime.subscribe(&body).await,
        PushBodyRoute::Unsubscribe => runtime.unsubscribe(&body).await,
    };
    Some(Response::json(status, result))
}

/// `POST /api/push/receipt` (GitHub #568): CSRF → enabled → available → receipt attempt
/// limit → declared length, all before the body; then the bounded body read and the receipt
/// check (with the device's own budget of valid receipts). The receipt tag is
/// the only credential: the route needs no web session on the tailnet, is never
/// Funnel-public (a Funnel caller needs a web session, checked before routing), and a valid
/// tag only marks its message delivered.
async fn push_receipt<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
    stream: &mut UnixStream,
) -> Option<Response> {
    let runtime = match push_route_checks(shared, ctx, ACTION_PUSH_RECEIPT) {
        Ok(runtime) => Arc::clone(runtime),
        Err(response) => return Some(response),
    };
    if !runtime.pass_receipt_gate().await {
        return Some(Response::json(429, "rate_limited"));
    }
    // A declared length above the receipt bound is refused before the body is read.
    if let BodyFraming::Length(declared) = ctx.parsed.framing {
        if declared > MAX_PUSH_RECEIPT_BODY_BYTES {
            return Some(Response::json(413, "body_too_large"));
        }
    }
    let body = match read_request_body(stream, ctx).await {
        BodyOutcome::Body(body) => body,
        BodyOutcome::Refuse(response, _) => return Some(response),
        BodyOutcome::Close => return None,
    };
    let (status, result) = runtime.receipt(&body).await;
    Some(Response::json(status, result))
}

/// `POST /api/push/test` (spec §6.4): CSRF → enabled → available → test gate → store →
/// queue.
async fn push_test<S: SessionSource>(shared: &Shared<S>, ctx: &RequestContext) -> Response {
    let runtime = match push_route_checks(shared, ctx, ACTION_PUSH_TEST) {
        Ok(runtime) => runtime,
        Err(response) => return response,
    };
    if !runtime.pass_test_gate().await {
        return Response::json(429, "rate_limited");
    }
    let (status, result) = runtime.queue_test().await;
    Response::json(status, result)
}

// ---------------------------------------------------------------------------------------
// Live camera view (ADR 2026-10-07 "Live Camera View in `soos-remote` Through the Daemon
// Preview Channel", architect spec §8)
// ---------------------------------------------------------------------------------------

/// Whether the caller's path may use the camera: always on the tailnet, on the Funnel only
/// with `camera_view_funnel = true`.
fn camera_reachable_for<S: SessionSource>(shared: &Shared<S>, class: PathClass) -> bool {
    class == PathClass::Tailnet || shared.state.config.camera.funnel
}

/// `camera_disabled` / `camera_tailnet_only` gates shared by every camera route but stop.
fn camera_gates<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
) -> Result<(), Response> {
    if !shared.state.config.camera.enabled {
        return Err(Response::json(403, "camera_disabled"));
    }
    if !camera_reachable_for(shared, ctx.class) {
        return Err(Response::json(403, "camera_tailnet_only"));
    }
    Ok(())
}

/// The JSON answer of a slot refusal.
fn camera_slot_refusal(err: SlotError) -> Response {
    match err {
        SlotError::Busy => Response::json(409, "view_in_progress"),
        SlotError::TokenRejected => Response::json(403, "view_token_rejected"),
    }
}

/// `GET|HEAD /api/camera`: enabled, reachable, slot state and the view settings; never a
/// token, an identity or a frame property.
fn camera_view_response<S: SessionSource>(shared: &Shared<S>, ctx: &RequestContext) -> Response {
    let config = &shared.state.config.camera;
    let settings = shared.camera.settings();
    let state = if config.enabled {
        match shared.camera.phase(Instant::now()) {
            SlotPhase::Idle => "idle",
            SlotPhase::Pending => "pending",
            SlotPhase::Starting => "starting",
            SlotPhase::Streaming => "streaming",
        }
    } else {
        "disabled"
    };
    json_value(
        200,
        &serde_json::json!({
            "enabled": config.enabled,
            "reachable": config.enabled && camera_reachable_for(shared, ctx.class),
            "state": state,
            "max_view_s": settings.max_view_s(),
            "fps": settings.fps,
            "width": settings.width_px(),
        }),
    )
}

/// `POST /api/auth/camera/options`: CSRF (Origin required) → enabled → Funnel flag → `rp_id`
/// and host → a `CameraView` challenge on the unlock limiter key (shared lockout).
async fn camera_options<S: SessionSource>(shared: &Shared<S>, ctx: &RequestContext) -> Response {
    let rp_id = shared.state.config.auth.rp_id.as_deref();
    let csrf_host = rp_id.unwrap_or(ctx.normalized_host.as_str());
    if let Err(err) = check_auth_csrf(ctx.head(), csrf_host, ACTION_CAMERA_OPTIONS) {
        debug!(%err, "camera options refused");
        return Response::json(403, "forbidden");
    }
    if let Err(response) = camera_gates(shared, ctx) {
        return response;
    }
    if shared.kill_switch_engaged() {
        debug!("camera options refused: kill switch engaged");
        return Response::json(403, "camera_disabled");
    }
    if let Err(response) = rp_host_gate(shared, ctx) {
        return response;
    }
    shared
        .issue_options(
            ctx.unlock_key(),
            ctx.class,
            ChallengePurpose::CameraView,
            ctx.unlock_binding(),
            OptionsCredentials::Registered,
        )
        .await
}

/// `POST /api/camera/start` (spec §8.5): CSRF → enabled → Funnel flag → `rp_id` → body
/// present → host → lockout and slot pre-check (no body byte read before) → bounded body →
/// `CameraView` assertion with UV → counter → CSPRNG token → slot reservation.
async fn camera_start<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
    stream: &mut UnixStream,
) -> Option<Response> {
    let rp_id = shared.state.config.auth.rp_id.as_deref();
    let csrf_host = rp_id.unwrap_or(ctx.normalized_host.as_str());
    if let Err(err) = check_auth_csrf(ctx.head(), csrf_host, ACTION_CAMERA_VIEW) {
        debug!(%err, "camera start refused");
        return Some(Response::json(403, "forbidden"));
    }
    if let Err(response) = camera_gates(shared, ctx) {
        return Some(response);
    }
    if shared.kill_switch_engaged() {
        debug!("camera start refused: kill switch engaged");
        shared.camera.audit_refused();
        return Some(Response::json(403, "camera_disabled"));
    }
    if rp_id.is_none() {
        return Some(Response::json(403, "passkeys_not_configured"));
    }
    if !ctx.parsed.has_body() {
        return Some(Response::json(403, "passkey_required"));
    }
    if let Err(response) = rp_host_gate(shared, ctx) {
        return Some(response);
    }
    let key = ctx.unlock_key();
    if shared.auth.lock().await.locked_out(key, Instant::now()) {
        shared.camera.audit_refused();
        return Some(Response::json(429, "rate_limited"));
    }
    if let Err(err) = shared.camera.check(Instant::now()) {
        shared.camera.audit_refused();
        return Some(camera_slot_refusal(err));
    }
    if let Err(response) = shared.camera_lock_gate().await {
        shared.camera.audit_refused();
        return Some(response);
    }
    let body = match read_request_body(stream, ctx).await {
        BodyOutcome::Body(body) => body,
        BodyOutcome::Refuse(response, counted) => {
            if counted {
                shared.fail(key).await;
            }
            shared.camera.audit_refused();
            return Some(response);
        }
        BodyOutcome::Close => return None,
    };
    let Ok(assertion) = decode_assertion(&body) else {
        drop(body);
        shared.fail(key).await;
        shared.camera.audit_refused();
        return Some(Response::json(400, "bad_request"));
    };
    drop(body);
    let Some(rp) = shared.rp.as_ref() else {
        return Some(Response::json(403, "passkeys_not_configured"));
    };
    let (checked, device_bound_refused) = {
        let mut auth = shared.auth.lock().await;
        let checked = auth.check_assertion(
            rp,
            ctx.class,
            ChallengePurpose::CameraView,
            &ctx.unlock_binding(),
            &assertion,
            Instant::now(),
        );
        let policy = shared.state.device_bound;
        let device_bound_refused =
            matches!(&checked, Ok(v) if v.refused_by(policy, DeviceBoundAction::Camera));
        if device_bound_refused || matches!(checked, Err(AssertionFailure::Rejected)) {
            auth.record_failure(key, Instant::now(), &shared.capacity.hints_in_flight());
        }
        (checked, device_bound_refused)
    };
    drop(assertion);
    let verified = match checked {
        Ok(verified) if device_bound_refused => {
            debug!("camera start refused: device-bound credential required");
            shared.camera.audit_refused();
            // The assertion was valid: its counter is stored like on success (clone detection).
            if let Err(err) = shared.persist_counter(&verified).await {
                return Some(store_error_response(err));
            }
            return Some(Response::json(403, "device_bound_required"));
        }
        Ok(verified) => verified,
        Err(AssertionFailure::Rejected) => {
            shared.camera.audit_refused();
            return Some(Response::json(403, "passkey_rejected"));
        }
        Err(AssertionFailure::Store(err)) => {
            shared.camera.audit_refused();
            return Some(store_error_response(err));
        }
    };
    if let Err(err) = shared.persist_counter(&verified).await {
        shared.camera.audit_refused();
        return Some(store_error_response(err));
    }
    audit::camera_view_authorized(ctx.class, &verified.credential_hash);
    let mut bytes = Zeroizing::new([0u8; CAMERA_VIEW_TOKEN_BYTES]);
    if (shared.state.random)(bytes.as_mut_slice()).is_err() {
        shared.camera.audit_refused();
        return Some(Response::json(503, "unavailable"));
    }
    let token = ViewToken::from_bytes(*bytes);
    let stream_path = Zeroizing::new(format!(
        "{}{}",
        crate::routes::CAMERA_STREAM_PREFIX,
        token.encode().as_str()
    ));
    let owner = ViewOwner {
        class: ctx.class,
        session: ctx.session,
    };
    let attribution = ViewAttribution {
        class: ctx.class,
        credential_hash: verified.credential_hash,
    };
    if let Err(err) = shared
        .camera
        .reserve(Instant::now(), owner, token, attribution)
    {
        shared.camera.audit_refused();
        return Some(camera_slot_refusal(err));
    }
    let settings = shared.camera.settings();
    let response = json_value(
        200,
        &serde_json::json!({
            "result": "view_ready",
            "stream_path": stream_path.as_str(),
            "token_ttl_ms": CAMERA_VIEW_TOKEN_TTL_MS,
            "max_view_s": settings.max_view_s(),
            "fps": settings.fps,
            "width": settings.width_px(),
        }),
    );
    Some(response)
}

/// `POST /api/camera/stop` (spec §8.8): CSRF → enabled → durable stop of whatever the slot
/// holds. Any authenticated caller may stop (stopping never reveals pixels).
fn camera_stop<S: SessionSource>(shared: &Shared<S>, ctx: &RequestContext) -> Response {
    if let Err(err) = check_camera_csrf(ctx.head(), &ctx.normalized_host, ACTION_CAMERA_STOP) {
        debug!(%err, "camera stop refused");
        return Response::json(403, "forbidden");
    }
    if !shared.state.config.camera.enabled {
        return Response::json(403, "camera_disabled");
    }
    if shared.camera.stop() {
        Response::json(200, "stopped")
    } else {
        Response::json(200, "no_view")
    }
}

/// `GET /api/camera/stream/<token>` (spec §8.6): CSRF (custom header) → enabled → Funnel flag
/// → token → first frame (no head byte before it; failures are JSON errors) → head and first
/// part → view loop → best-effort trailer. `None` when the connection closes without a
/// (further) response.
async fn camera_stream<S: SessionSource>(
    shared: &Arc<Shared<S>>,
    ctx: &RequestContext,
    stream: &mut UnixStream,
) -> Option<Response> {
    if let Err(err) = check_camera_csrf(ctx.head(), &ctx.normalized_host, ACTION_CAMERA_STREAM) {
        debug!(%err, "camera stream refused");
        return Some(Response::json(403, "forbidden"));
    }
    if let Err(response) = camera_gates(shared, ctx) {
        return Some(response);
    }
    let path = ctx.head().path.split('?').next().unwrap_or_default();
    let Some(token) = camera_stream_token(path) else {
        return Some(Response::json(404, "not_found"));
    };
    let owner = ViewOwner {
        class: ctx.class,
        session: ctx.session,
    };
    let runtime = Arc::clone(&shared.camera);
    // GitHub #637: a token issued just before the flag is never redeemed while it is engaged.
    if shared.kill_switch_engaged() {
        debug!("camera stream refused: kill switch engaged");
        runtime.audit_refused();
        return Some(Response::json(403, "camera_disabled"));
    }
    let (ticket, stop_rx) = match runtime.begin(Instant::now(), owner, &token) {
        Ok(begun) => begun,
        Err(err) => {
            runtime.audit_refused();
            return Some(camera_slot_refusal(err));
        }
    };
    drop(token);
    let mut guard = ViewGuard::new(Arc::clone(&runtime), &ticket);
    let Some(source) = runtime.new_source() else {
        runtime.audit_refused();
        return Some(Response::json(503, "camera_unavailable"));
    };
    let lock_gate = !shared.state.gates.camera_view_unlocked;
    let web_session = ctx.session;
    let kill_switch = shared.state.kill_switch.is_some();
    let session_check: Option<SessionCheck> = (web_session.is_some() || lock_gate || kill_switch)
        .then(|| {
            let checker = Arc::clone(shared);
            let check: SessionCheck = Box::new(move || {
                let checker = Arc::clone(&checker);
                Box::pin(async move {
                    if checker.kill_switch_engaged() {
                        return Some(ViewEnd::KillSwitch);
                    }
                    if let Some(hash) = web_session {
                        if !checker.session_still_valid(&hash).await {
                            return Some(ViewEnd::SessionExpired);
                        }
                    }
                    if lock_gate && checker.camera_lock_gate().await.is_err() {
                        return Some(ViewEnd::SessionUnlocked);
                    }
                    None
                })
            });
            check
        });
    let mut view = ViewContext {
        runtime: &runtime,
        ticket,
        stop_rx,
        closing: shared.closing.subscribe(),
        session_check,
    };
    let (mut read_half, mut write_half) = stream.split();
    let first_deadline = deadline(
        Instant::now(),
        Duration::from_millis(CAMERA_FIRST_FRAME_TIMEOUT_MS),
    );
    let (jpeg, sequence, source, pacer) = match view
        .first_frame(&mut read_half, source, first_deadline)
        .await
    {
        FirstFrame::Ready(jpeg, sequence, source, pacer) => (jpeg, sequence, source, pacer),
        FirstFrame::Ended(end) => {
            log_unshown_end(end);
            drop(view);
            drop(guard);
            return camera_first_frame_refusal(&runtime, end);
        }
    };
    runtime.mark_streaming(ticket.view);
    // A stop processed while the first frame was produced: no head, no part (S-8b).
    if runtime.stop_requested(ticket.view) {
        log_unshown_end(ViewEnd::Stopped);
        drop(jpeg);
        drop(view);
        drop(guard);
        return camera_first_frame_refusal(&runtime, ViewEnd::Stopped);
    }
    if write_bounded(&mut write_half, &encode_camera_stream_head())
        .await
        .is_err()
    {
        log_unshown_end(ViewEnd::WriteFailed);
        return None;
    }
    // A stop processed while the head was pending: no part, the view never counts as shown.
    if runtime.stop_requested(ticket.view) {
        runtime.audit_refused();
        drop(jpeg);
        finish_view(&mut write_half, ViewEnd::Stopped).await;
        drop(view);
        drop(guard);
        return None;
    }
    // From the first part on, pixels may reach the client even when the write fails half
    // way: the view counts as shown (`camera view started` / `ended`, attributed to the path
    // and passkey of the start; GitHub #591) before that write, never after it.
    guard.set_shown();
    if crate::camera::write_part(&mut write_half, &jpeg)
        .await
        .is_err()
    {
        return None;
    }
    drop(jpeg);
    let last_sent_at = Instant::now();
    let end = view
        .stream(
            &mut read_half,
            &mut write_half,
            (source, pacer, sequence),
            last_sent_at,
        )
        .await;
    finish_view(&mut write_half, end).await;
    drop(view);
    drop(guard);
    None
}

/// The JSON answer of a view that ended before its head (`None`: closed without a response).
fn camera_first_frame_refusal(runtime: &CameraRuntime, end: ViewEnd) -> Option<Response> {
    let response = match end {
        ViewEnd::DaemonRefused => Response::json(403, "camera_refused"),
        ViewEnd::CameraUnavailable | ViewEnd::Internal => Response::json(503, "camera_unavailable"),
        ViewEnd::UnsupportedFrame => Response::json(503, "camera_format_unsupported"),
        ViewEnd::SessionUnlocked => Response::json(409, "session_unlocked"),
        ViewEnd::KillSwitch => Response::json(403, "camera_disabled"),
        ViewEnd::Stopped
        | ViewEnd::ClientClosed
        | ViewEnd::Shutdown
        | ViewEnd::SessionExpired
        | ViewEnd::MaxDuration
        | ViewEnd::WriteFailed => {
            runtime.audit_refused();
            return None;
        }
    };
    runtime.audit_refused();
    Some(response)
}

/// `GET|HEAD /api/offline` (the disabled view when the offline history is off or unwired).
fn offline_response<S: SessionSource>(shared: &Shared<S>) -> Response {
    let view = shared
        .offline
        .as_ref()
        .map_or_else(OfflineView::disabled, |runtime| runtime.view());
    match serde_json::to_vec(&view) {
        Ok(body) => Response {
            status: 200,
            content_type: "application/json",
            body,
            extra_headers: Vec::new(),
        },
        Err(_) => Response::json(503, "unavailable"),
    }
}

/// `GET|HEAD /api/battery` (the disabled view when the battery level is off or unwired).
async fn battery_response<S: SessionSource>(shared: &Shared<S>) -> Response {
    let view = match shared.battery.as_ref() {
        Some(runtime) => runtime.current().await,
        None => BatteryView::disabled(),
    };
    match serde_json::to_vec(&view) {
        Ok(body) => Response {
            status: 200,
            content_type: "application/json",
            body,
            extra_headers: Vec::new(),
        },
        Err(_) => Response::json(503, "unavailable"),
    }
}

/// Serializes a battery view as one `event: battery` and writes it under the write bound.
async fn send_battery_event<W: AsyncWrite + Unpin>(
    writer: &mut W,
    view: &BatteryView,
) -> Result<(), WriteError> {
    let json = serde_json::to_string(view).map_err(|_| WriteError::Io)?;
    write_bounded(writer, &encode_sse_battery_event(&json)).await
}

/// Serializes an alerts view as one `event: alerts` and writes it under the write bound.
async fn send_alerts_event<W: AsyncWrite + Unpin>(
    writer: &mut W,
    view: &AlertsView,
) -> Result<(), WriteError> {
    let json = serde_json::to_string(view).map_err(|_| WriteError::Io)?;
    write_bounded(writer, &encode_sse_alerts_event(&json)).await
}

/// Serializes a view as one SSE event and writes it under the write bound.
async fn send_event<W: AsyncWrite + Unpin>(
    writer: &mut W,
    view: &StatusView,
) -> Result<(), WriteError> {
    let json = serde_json::to_string(view).map_err(|_| WriteError::Io)?;
    write_bounded(writer, &encode_sse_event(&json)).await
}

/// `GET /api/events` (D6): slot → subscriber → head → own fresh first read → forward
/// readings. A reading is sent when its view differs from the last one sent, or as a
/// keep-alive: a reading whose successor cannot be expected before the keep-alive deadline
/// (`last_sent_at + SSE_KEEPALIVE_MS`) is sent even if unchanged, so the phone receives an
/// event at least every `SSE_KEEPALIVE_MS` with an advancing `checked_unix_ms`. When the
/// deadline passes without a reading, the next reading is sent (`keepalive_pending`); a
/// hard fallback re-sends the newest unsent reading after one more poll interval plus the
/// snapshot deadline. The stream ends at EOF on its read half, on a write failure, after
/// `MAX_SSE_STREAM_MS`, at shutdown, or when the reading counter overflowed.
async fn serve_stream<S: SessionSource>(
    mut stream: UnixStream,
    shared: Arc<Shared<S>>,
    class: PathClass,
    session: Option<[u8; 32]>,
) {
    // A tailnet stream takes one of `MAX_SSE_STREAMS`; a Funnel stream already holds one of
    // `MAX_FUNNEL_SSE_STREAMS` (taken by the caller) and never a tailnet slot (review RWEB-01).
    let _slot = if class == PathClass::Tailnet {
        let acquired = shared
            .sse_slots
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                (n < MAX_SSE_STREAMS).then(|| n.saturating_add(1))
            });
        if acquired.is_err() {
            debug!("stream limit reached");
            respond(
                &mut stream,
                Method::Get,
                &Response::json(503, "too_many_streams"),
            )
            .await;
            return;
        }
        Some(SlotGuard(Arc::clone(&shared)))
    } else {
        None
    };
    let _ = shared
        .subscribers
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
            Some(n.saturating_add(1))
        });
    shared.poller_wake.notify_one();
    let _subscriber = SubscriberGuard(Arc::clone(&shared));
    let _battery_stream = shared.battery.as_ref().map(BatteryRuntime::register_stream);
    let mut readings = shared.readings.subscribe();
    let mut closing = shared.closing.subscribe();

    if write_bounded(&mut stream, &encode_sse_head())
        .await
        .is_err()
    {
        return;
    }
    let Some(seq) = shared.reserve_seq() else {
        shared.set_fatal();
        return;
    };
    let view = shared.fresh_view().await;
    let first = Reading { seq, view };
    let (mut read_half, mut write_half) = stream.into_split();
    if send_event(&mut write_half, &first.view).await.is_err() {
        return;
    }
    // Alerts: the first `event: alerts` right after the first status event; a Funnel
    // session is re-validated before every alerts event (F-4).
    let mut alert_versions = shared.alerts.as_ref().map(|runtime| runtime.subscribe());
    if let Some(runtime) = shared.alerts.as_ref() {
        if let Some(hash) = session.as_ref() {
            if !shared.session_still_valid(hash).await {
                debug!("stream session ended");
                return;
            }
        }
        if let Some(versions) = alert_versions.as_mut() {
            versions.borrow_and_update();
        }
        if send_alerts_event(&mut write_half, &runtime.view())
            .await
            .is_err()
        {
            return;
        }
    }
    // Battery: the first `event: battery` after the first status (and alerts) event. The
    // receiver is created right before the first read, with no `.await` in between, so every
    // view the sampler publishes later fires `changed()` (the cache is written before each
    // publication); a Funnel session is re-validated before every battery event.
    let mut battery_views = None;
    let mut last_battery = None;
    if let Some(runtime) = shared.battery.as_ref() {
        if let Some(hash) = session.as_ref() {
            if !shared.session_still_valid(hash).await {
                debug!("stream session ended");
                return;
            }
        }
        let views = runtime.subscribe();
        let view = runtime.current().await;
        if send_battery_event(&mut write_half, &view).await.is_err() {
            return;
        }
        last_battery = Some(view);
        battery_views = Some(views);
    }
    let alert_interval = Duration::from_millis(ALERT_EVENT_MIN_INTERVAL_MS);
    let mut last_alert_at = Instant::now();
    let mut alert_pending = false;
    debug!("stream opened");

    let opened_at = Instant::now();
    let end_at = deadline(opened_at, Duration::from_millis(MAX_SSE_STREAM_MS));
    let keepalive = Duration::from_millis(SSE_KEEPALIVE_MS);
    let poll_interval = shared.poll_interval();
    let pending_grace = poll_interval.saturating_add(Duration::from_millis(SNAPSHOT_DEADLINE_MS));
    let mut last_seq = first.seq;
    let mut newest = first.clone();
    let mut last_sent = first;
    let mut last_sent_at = opened_at;
    let mut keepalive_pending = false;
    let mut sink = [0u8; STREAM_SINK_BYTES];
    // A Funnel stream re-validates its web session (revocation first, `Touch::Keep`) at every
    // keep-alive tick and ends as soon as the session is gone (spec §5, F-4).
    let mut session_check_at = deadline(opened_at, keepalive);

    loop {
        let keepalive_at = deadline(last_sent_at, keepalive);
        let fallback_at = deadline(keepalive_at, pending_grace);
        tokio::select! {
            biased;
            closed = closing.changed() => {
                if closed.is_err() || *closing.borrow_and_update() {
                    break;
                }
            }
            changed = readings.changed() => {
                if changed.is_err() {
                    break;
                }
                let Some(reading) = readings.borrow_and_update().clone() else {
                    continue;
                };
                if reading.seq <= last_seq {
                    continue;
                }
                last_seq = reading.seq;
                let changed_view = view_changed(&last_sent.view, &reading.view);
                newest = reading;
                let next_read_too_late = Instant::now()
                    .checked_add(poll_interval)
                    .is_none_or(|next| next >= keepalive_at);
                if changed_view || keepalive_pending || next_read_too_late {
                    if send_event(&mut write_half, &newest.view).await.is_err() {
                        break;
                    }
                    last_sent = newest.clone();
                    last_sent_at = Instant::now();
                    keepalive_pending = false;
                }
            }
            () = sleep_until(keepalive_at), if !keepalive_pending => {
                // No reading landed in the last poll interval: the next one is sent.
                keepalive_pending = true;
            }
            () = sleep_until(fallback_at), if keepalive_pending => {
                if newest.seq > last_sent.seq {
                    if send_event(&mut write_half, &newest.view).await.is_err() {
                        break;
                    }
                    last_sent = newest.clone();
                }
                last_sent_at = Instant::now();
                keepalive_pending = false;
            }
            changed = async {
                match alert_versions.as_mut() {
                    Some(versions) => versions.changed().await,
                    None => std::future::pending().await,
                }
            }, if !alert_pending => {
                if changed.is_err() {
                    break;
                }
                alert_pending = true;
            }
            () = sleep_until(deadline(last_alert_at, alert_interval)), if alert_pending => {
                if let Some(hash) = session.as_ref() {
                    if !shared.session_still_valid(hash).await {
                        debug!("stream session ended");
                        break;
                    }
                }
                if let Some(versions) = alert_versions.as_mut() {
                    versions.borrow_and_update();
                }
                if let Some(runtime) = shared.alerts.as_ref() {
                    if send_alerts_event(&mut write_half, &runtime.view()).await.is_err() {
                        break;
                    }
                }
                last_alert_at = Instant::now();
                alert_pending = false;
            }
            changed = async {
                match battery_views.as_mut() {
                    Some(views) => views.changed().await,
                    None => std::future::pending().await,
                }
            } => {
                if changed.is_err() {
                    break;
                }
                let sampled = battery_views
                    .as_mut()
                    .and_then(|views| *views.borrow_and_update());
                if let Some(view) = sampled.filter(|view| Some(*view) != last_battery) {
                    if let Some(hash) = session.as_ref() {
                        if !shared.session_still_valid(hash).await {
                            debug!("stream session ended");
                            break;
                        }
                    }
                    if send_battery_event(&mut write_half, &view).await.is_err() {
                        break;
                    }
                    last_battery = Some(view);
                }
            }
            () = sleep_until(session_check_at), if session.is_some() => {
                if let Some(hash) = session.as_ref() {
                    if !shared.session_still_valid(hash).await {
                        debug!("stream session ended");
                        break;
                    }
                }
                session_check_at = deadline(Instant::now(), keepalive);
            }
            () = sleep_until(end_at) => {
                debug!("stream lifetime reached");
                break;
            }
            read = read_half.read(&mut sink) => {
                if matches!(read, Ok(0) | Err(_)) {
                    break;
                }
            }
        }
    }
    debug!("stream closed");
}
