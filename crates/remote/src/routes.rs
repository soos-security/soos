//! Route table, the lock / unlock / alerts-ack CSRF checks and the acknowledgement snapshot
//! headers (spec §2.5, D4; ADR 2026-10-06, including "Failed-Password Alerts in
//! `soos-remote` From the System Journal").
//!
//! Paths are matched exactly (no normalisation, no case folding): anything that is not in
//! the table is `404`, a known path with a wrong method is `405`.

use crate::alerts::AlertsEpoch;
use crate::assets::AssetId;
use crate::camera_slot::ViewToken;
use crate::http::{Method, RequestHead};
use crate::{
    ACTION_ALERTS_ACK, ACTION_HEADER, ACTION_LOCK, ACTION_PUSH_RECEIPT, ACTION_PUSH_SUBSCRIBE,
    ACTION_PUSH_TEST, ACTION_PUSH_UNSUBSCRIBE, ACTION_UNLOCK, ALERTS_EPOCH_HEADER,
    ALERTS_THROUGH_HEADER, MAX_ALERTS_THROUGH_DIGITS,
};
use crate::{ACTION_CAMERA_STOP, ACTION_CAMERA_STREAM, ACTION_RING_STOP};

/// Resolved route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// A static asset.
    Asset(AssetId),
    /// `GET /api/status`.
    Status,
    /// `GET /api/events`.
    Events,
    /// `POST /api/lock`.
    Lock,
    /// `POST /api/unlock` (ADR 2026-10-06).
    Unlock,
    /// `GET|HEAD /api/auth/state`.
    AuthState,
    /// `POST /api/auth/login/options`.
    LoginOptions,
    /// `POST /api/auth/login/verify`.
    LoginVerify,
    /// `POST /api/auth/logout`.
    Logout,
    /// `POST /api/auth/unlock/options`.
    UnlockOptions,
    /// `POST /api/auth/register/options`.
    RegisterOptions,
    /// `POST /api/auth/register/verify`.
    RegisterVerify,
    /// `GET|HEAD /api/alerts`.
    Alerts,
    /// `POST /api/alerts/ack`.
    AlertsAck,
    /// `GET|HEAD /api/push`.
    Push,
    /// `POST /api/push/subscribe`.
    PushSubscribe,
    /// `POST /api/push/unsubscribe`.
    PushUnsubscribe,
    /// `POST /api/push/test`.
    PushTest,
    /// `POST /api/push/receipt` (GitHub #568): a delivery receipt from the phone's service
    /// worker, authenticated by the message's receipt tag only. Never Funnel-public; no
    /// tailnet web session needed (the tag is its proof).
    PushReceipt,
    /// `GET|HEAD /api/camera` (ADR 2026-10-07).
    Camera,
    /// `POST /api/auth/camera/options`.
    CameraOptions,
    /// `POST /api/camera/start` (body: the passkey assertion).
    CameraStart,
    /// `POST /api/camera/stop`.
    CameraStop,
    /// `GET|HEAD /api/ring` (GitHub #678).
    Ring,
    /// `POST /api/auth/ring/options`.
    RingOptions,
    /// `POST /api/ring/start` (body: volume, duration and the passkey assertion).
    RingStart,
    /// `POST /api/ring/stop`.
    RingStop,
    /// `GET|HEAD /api/intruder-alarm` (GitHub #743): the read-only intruder alarm status.
    IntruderAlarm,
    /// `POST /api/intruder-alarm/arm` (GitHub #743 part 1c): arms from the phone, no passkey.
    IntruderArm,
    /// `POST /api/auth/intruder-alarm/disarm/options`.
    IntruderDisarmOptions,
    /// `POST /api/intruder-alarm/disarm` (body: the passkey assertion).
    IntruderDisarm,
    /// `POST /api/auth/intruder-alarm/threshold/options` (GitHub #839).
    IntruderThresholdOptions,
    /// `POST /api/intruder-alarm/threshold` (GitHub #839; body: the threshold and the passkey
    /// assertion).
    IntruderThreshold,
    /// `POST /api/auth/lost-mode/options` (GitHub #570).
    LostModeOptions,
    /// `POST /api/lost-mode` (body: the passkey assertion): arms lost mode, never clears it.
    LostMode,
    /// `POST /api/auth/locate/options` (GitHub #679); `404` while `locate` is `off`.
    LocateOptions,
    /// `POST /api/locate` (body: the passkey assertion): one position of the PC in the answer
    /// only (GitHub #679); `404` while `locate` is `off`.
    Locate,
    /// `GET /api/camera/stream/<token>`; the token is never kept in the route (it is
    /// `Debug`-logged), the handler re-reads it from the path.
    CameraStream,
    /// `GET|HEAD /api/battery` (ADR 2026-10-07 "Live Battery Level in `soos-remote`").
    Battery,
    /// `GET|HEAD /api/offline` (ADR 2026-10-13 "Offline History and Back-Online Push
    /// Notifications in `soos-remote`").
    Offline,
    /// `GET|HEAD /api/activity` (GitHub #921): the lock and unlock history; a web session on both
    /// paths, never Funnel-public.
    Activity,
    /// `GET|HEAD /api/passkeys` (GitHub #478): the stored passkeys (number, registration
    /// time, backup class, fingerprint); authenticated, never Funnel-public.
    Passkeys,
    /// `/.well-known/assetlinks.json`, every method (ADR 2026-12-11 "Android App as a Trusted
    /// Web Activity Shell With a One-QR Install"): `200` on `GET`/`HEAD` on every install (the
    /// built-in app unless `[android]` overrides it), `405` otherwise.
    AssetLinks,
    /// `404`.
    NotFound,
    /// `405` with an `Allow` header.
    MethodNotAllowed,
}

/// Path of the locate `POST` route (GitHub #679).
pub const LOCATE_PATH: &str = "/api/locate";
/// Path of the locate options `POST` route (GitHub #679).
pub const LOCATE_OPTIONS_PATH: &str = "/api/auth/locate/options";
/// Path of the lock `POST` route.
pub const LOCK_PATH: &str = "/api/lock";
/// Path of the unlock `POST` route.
pub const UNLOCK_PATH: &str = "/api/unlock";

/// Path of `GET|HEAD /api/alerts`.
pub const ALERTS_PATH: &str = "/api/alerts";
/// Path of `POST /api/alerts/ack`.
pub const ALERTS_ACK_PATH: &str = "/api/alerts/ack";

/// Path of `GET|HEAD /api/push`.
pub const PUSH_PATH: &str = "/api/push";
/// Path of `POST /api/push/subscribe`.
pub const PUSH_SUBSCRIBE_PATH: &str = "/api/push/subscribe";
/// Path of `POST /api/push/unsubscribe`.
pub const PUSH_UNSUBSCRIBE_PATH: &str = "/api/push/unsubscribe";
/// Path of `POST /api/push/test`.
pub const PUSH_TEST_PATH: &str = "/api/push/test";
/// Path of `POST /api/push/receipt` (GitHub #568). `sw.js` mirrors it as `RECEIPT_PATH`.
pub const PUSH_RECEIPT_PATH: &str = "/api/push/receipt";
/// Path of `GET|HEAD /api/camera` (ADR 2026-10-07).
pub const CAMERA_PATH: &str = "/api/camera";
/// Path of `POST /api/auth/camera/options`.
pub const CAMERA_OPTIONS_PATH: &str = "/api/auth/camera/options";
/// Path of `POST /api/camera/start`.
pub const CAMERA_START_PATH: &str = "/api/camera/start";
/// Path of `POST /api/auth/lost-mode/options` (security review 2026-11-10, GitHub #570).
pub const LOST_MODE_OPTIONS_PATH: &str = "/api/auth/lost-mode/options";
/// Path of `POST /api/lost-mode` (GitHub #570). There is deliberately no route that clears
/// lost mode: clearing is `soos-admin lost-mode clear` as root on the PC.
pub const LOST_MODE_PATH: &str = "/api/lost-mode";
/// Path of `POST /api/camera/stop`.
pub const CAMERA_STOP_PATH: &str = "/api/camera/stop";
/// Path of `GET|HEAD /api/ring` (GitHub #678).
pub const RING_PATH: &str = "/api/ring";
/// Path of `POST /api/auth/ring/options`.
pub const RING_OPTIONS_PATH: &str = "/api/auth/ring/options";
/// Path of `POST /api/ring/start`.
pub const RING_START_PATH: &str = "/api/ring/start";
/// Path of `POST /api/ring/stop`.
pub const RING_STOP_PATH: &str = "/api/ring/stop";
/// Path of `POST /api/intruder-alarm/arm` (GitHub #743 part 1c).
pub const INTRUDER_ARM_PATH: &str = "/api/intruder-alarm/arm";
/// Path of `POST /api/auth/intruder-alarm/disarm/options`.
pub const INTRUDER_DISARM_OPTIONS_PATH: &str = "/api/auth/intruder-alarm/disarm/options";
/// Path of `POST /api/intruder-alarm/disarm`.
pub const INTRUDER_DISARM_PATH: &str = "/api/intruder-alarm/disarm";
/// Path of `POST /api/auth/intruder-alarm/threshold/options` (GitHub #839).
pub const INTRUDER_THRESHOLD_OPTIONS_PATH: &str = "/api/auth/intruder-alarm/threshold/options";
/// Path of `POST /api/intruder-alarm/threshold` (GitHub #839).
pub const INTRUDER_THRESHOLD_PATH: &str = "/api/intruder-alarm/threshold";
/// Prefix of `GET /api/camera/stream/<token>`.
pub const CAMERA_STREAM_PREFIX: &str = "/api/camera/stream/";

/// Path of `GET|HEAD /api/battery` (ADR 2026-10-07).
pub const BATTERY_PATH: &str = "/api/battery";
/// Path of `GET|HEAD /api/offline` (ADR 2026-10-13).
pub const OFFLINE_PATH: &str = "/api/offline";
/// Path of `GET|HEAD /api/activity` (GitHub #921).
pub const ACTIVITY_PATH: &str = "/api/activity";
/// Path of `GET|HEAD /api/passkeys` (GitHub #478).
pub const PASSKEYS_PATH: &str = "/api/passkeys";
/// Path of the Digital Asset Links statement (ADR 2026-10-13).
pub const ASSET_LINKS_PATH: &str = "/.well-known/assetlinks.json";
/// Path of the Web Push service worker.
pub const SERVICE_WORKER_PATH: &str = "/sw.js";

/// Path of `GET|HEAD /api/auth/state`.
pub const AUTH_STATE_PATH: &str = "/api/auth/state";
/// Path of `POST /api/auth/login/options`.
pub const LOGIN_OPTIONS_PATH: &str = "/api/auth/login/options";
/// Path of `POST /api/auth/login/verify`.
pub const LOGIN_VERIFY_PATH: &str = "/api/auth/login/verify";
/// Path of `POST /api/auth/logout`.
pub const LOGOUT_PATH: &str = "/api/auth/logout";
/// Path of `POST /api/auth/unlock/options`.
pub const UNLOCK_OPTIONS_PATH: &str = "/api/auth/unlock/options";
/// Path of `POST /api/auth/register/options`.
pub const REGISTER_OPTIONS_PATH: &str = "/api/auth/register/options";
/// Path of `POST /api/auth/register/verify`.
pub const REGISTER_VERIFY_PATH: &str = "/api/auth/register/verify";

/// The `POST`-only routes, by exact path.
fn post_route(path: &str) -> Option<Route> {
    match path {
        LOCK_PATH => Some(Route::Lock),
        UNLOCK_PATH => Some(Route::Unlock),
        ALERTS_ACK_PATH => Some(Route::AlertsAck),
        LOGIN_OPTIONS_PATH => Some(Route::LoginOptions),
        LOGIN_VERIFY_PATH => Some(Route::LoginVerify),
        LOGOUT_PATH => Some(Route::Logout),
        UNLOCK_OPTIONS_PATH => Some(Route::UnlockOptions),
        REGISTER_OPTIONS_PATH => Some(Route::RegisterOptions),
        REGISTER_VERIFY_PATH => Some(Route::RegisterVerify),
        PUSH_SUBSCRIBE_PATH => Some(Route::PushSubscribe),
        PUSH_UNSUBSCRIBE_PATH => Some(Route::PushUnsubscribe),
        PUSH_TEST_PATH => Some(Route::PushTest),
        PUSH_RECEIPT_PATH => Some(Route::PushReceipt),
        CAMERA_OPTIONS_PATH => Some(Route::CameraOptions),
        CAMERA_START_PATH => Some(Route::CameraStart),
        CAMERA_STOP_PATH => Some(Route::CameraStop),
        RING_OPTIONS_PATH => Some(Route::RingOptions),
        RING_START_PATH => Some(Route::RingStart),
        RING_STOP_PATH => Some(Route::RingStop),
        LOST_MODE_OPTIONS_PATH => Some(Route::LostModeOptions),
        LOST_MODE_PATH => Some(Route::LostMode),
        LOCATE_OPTIONS_PATH => Some(Route::LocateOptions),
        LOCATE_PATH => Some(Route::Locate),
        INTRUDER_ARM_PATH => Some(Route::IntruderArm),
        INTRUDER_DISARM_OPTIONS_PATH => Some(Route::IntruderDisarmOptions),
        INTRUDER_DISARM_PATH => Some(Route::IntruderDisarm),
        INTRUDER_THRESHOLD_OPTIONS_PATH => Some(Route::IntruderThresholdOptions),
        INTRUDER_THRESHOLD_PATH => Some(Route::IntruderThreshold),
        _ => None,
    }
}

/// The `Allow` header value of a `405` on `path`.
#[must_use]
pub fn allow_header(path: &str) -> &'static str {
    let path = path.split('?').next().unwrap_or(path);
    if post_route(path).is_some() {
        "POST"
    } else if camera_stream_token(path).is_some() {
        "GET"
    } else {
        "GET, HEAD"
    }
}

/// Pure. GET/HEAD for assets, `/api/status` and `/api/events`; POST only for `/api/lock`
/// and `/api/unlock`.
/// `/` → `Asset(Index)`. Query strings are ignored.
#[must_use]
pub fn route(method: Method, path: &str) -> Route {
    let path = path.split('?').next().unwrap_or(path);
    let read_route = match path {
        "/" | "/index.html" => Some(Route::Asset(AssetId::Index)),
        "/app.js" => Some(Route::Asset(AssetId::AppJs)),
        "/scene.js" => Some(Route::Asset(AssetId::SceneJs)),
        "/style.css" => Some(Route::Asset(AssetId::StyleCss)),
        "/manifest.webmanifest" => Some(Route::Asset(AssetId::Manifest)),
        "/icon.svg" => Some(Route::Asset(AssetId::IconSvg)),
        "/apple-touch-icon.png" => Some(Route::Asset(AssetId::AppleTouchIcon)),
        SERVICE_WORKER_PATH => Some(Route::Asset(AssetId::ServiceWorker)),
        "/icon-192.png" => Some(Route::Asset(AssetId::Icon192)),
        "/icon-512.png" => Some(Route::Asset(AssetId::Icon512)),
        "/icon-maskable-512.png" => Some(Route::Asset(AssetId::IconMaskable512)),
        "/badge-96.png" => Some(Route::Asset(AssetId::Badge96)),
        "/geist-6db7e691.woff2" => Some(Route::Asset(AssetId::Font)),
        "/api/status" => Some(Route::Status),
        "/api/events" => Some(Route::Events),
        AUTH_STATE_PATH => Some(Route::AuthState),
        ALERTS_PATH => Some(Route::Alerts),
        PUSH_PATH => Some(Route::Push),
        CAMERA_PATH => Some(Route::Camera),
        RING_PATH => Some(Route::Ring),
        crate::INTRUDER_PATH => Some(Route::IntruderAlarm),
        BATTERY_PATH => Some(Route::Battery),
        OFFLINE_PATH => Some(Route::Offline),
        ACTIVITY_PATH => Some(Route::Activity),
        PASSKEYS_PATH => Some(Route::Passkeys),
        _ => None,
    };
    if path == ASSET_LINKS_PATH {
        return Route::AssetLinks;
    }
    if let Some(found) = read_route {
        return match method {
            Method::Get | Method::Head => found,
            Method::Post | Method::Other => Route::MethodNotAllowed,
        };
    }
    if let Some(found) = post_route(path) {
        return match method {
            Method::Post => found,
            Method::Get | Method::Head | Method::Other => Route::MethodNotAllowed,
        };
    }
    if camera_stream_token(path).is_some() {
        return match method {
            Method::Get => Route::CameraStream,
            Method::Head | Method::Post | Method::Other => Route::MethodNotAllowed,
        };
    }
    Route::NotFound
}

/// The token of a stream path: `None` unless `path` is exactly [`CAMERA_STREAM_PREFIX`]
/// followed by a strict, canonical 43-character token.
#[must_use]
pub fn camera_stream_token(path: &str) -> Option<ViewToken> {
    path.strip_prefix(CAMERA_STREAM_PREFIX)
        .and_then(ViewToken::parse)
}

/// Pure: the lock CSRF rules with `action` ∈ {`camera-stream`, `camera-stop`} (Origin
/// optional, same host when present); any other `action` argument is refused (ADR
/// 2026-10-07).
///
/// # Errors
///
/// [`CsrfError`].
pub fn check_camera_csrf(
    head: &RequestHead,
    normalized_host: &str,
    action: &str,
) -> Result<(), CsrfError> {
    if ![ACTION_CAMERA_STREAM, ACTION_CAMERA_STOP].contains(&action) {
        return Err(CsrfError::MissingActionHeader);
    }
    check_action_csrf(head, normalized_host, action)
}

/// Pure: the lock CSRF rules of `POST /api/ring/stop` (GitHub #678; Origin optional, same host
/// when present); any other `action` argument is refused.
///
/// # Errors
///
/// [`CsrfError`].
pub fn check_ring_csrf(
    head: &RequestHead,
    normalized_host: &str,
    action: &str,
) -> Result<(), CsrfError> {
    if action != ACTION_RING_STOP {
        return Err(CsrfError::MissingActionHeader);
    }
    check_action_csrf(head, normalized_host, action)
}

/// Pure: the lock CSRF rules of `POST /api/intruder-alarm/arm` (GitHub #743 part 1c; Origin
/// optional, same host when present); any other `action` argument is refused.
///
/// # Errors
///
/// [`CsrfError`].
pub fn check_intruder_arm_csrf(
    head: &RequestHead,
    normalized_host: &str,
    action: &str,
) -> Result<(), CsrfError> {
    if action != crate::ACTION_INTRUDER_ARM {
        return Err(CsrfError::MissingActionHeader);
    }
    check_action_csrf(head, normalized_host, action)
}

/// CSRF refusal; every variant → `403`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CsrfError {
    /// `X-Soos-Action` absent, repeated or not the route's action.
    #[error("action header missing")]
    MissingActionHeader,
    /// `Sec-Fetch-Site` present and not `same-origin`.
    #[error("cross-site request")]
    CrossSite,
    /// `Origin` present and not `https://<normalized host>`.
    #[error("origin mismatch")]
    OriginMismatch,
}

/// Exactly one header `name` (names are already lowercased by the parser): `Ok(None)` when
/// absent, `Ok(Some(value))` when present once, `Err(())` when repeated.
fn optional_single<'a>(head: &'a RequestHead, name: &str) -> Result<Option<&'a [u8]>, ()> {
    let mut found = None;
    for (header, value) in &head.headers {
        if header == name {
            if found.is_some() {
                return Err(());
            }
            found = Some(value.as_slice());
        }
    }
    Ok(found)
}

/// Pure; spec D4. In order: exactly one `X-Soos-Action` whose bytes are exactly `lock`;
/// `Sec-Fetch-Site`, if present, exactly one with bytes `same-origin`; `Origin`, if present,
/// exactly one, ASCII-lowercased, equal to `https://<normalized_host>` or
/// `https://<normalized_host>:443`. `normalized_host` is the value returned by `check_host`.
///
/// # Errors
///
/// [`CsrfError`].
pub fn check_lock_csrf(head: &RequestHead, normalized_host: &str) -> Result<(), CsrfError> {
    check_action_csrf(head, normalized_host, ACTION_LOCK)
}

/// Pure; the rules of [`check_lock_csrf`] with the action value `unlock` (ADR 2026-10-06).
///
/// # Errors
///
/// [`CsrfError`].
pub fn check_unlock_csrf(head: &RequestHead, normalized_host: &str) -> Result<(), CsrfError> {
    check_action_csrf(head, normalized_host, ACTION_UNLOCK)
}

/// Pure; the rules of [`check_lock_csrf`] with the action value `alerts-ack` (ADR
/// 2026-10-06 "Failed-Password Alerts in `soos-remote` From the System Journal").
///
/// # Errors
///
/// [`CsrfError`].
pub fn check_alerts_ack_csrf(head: &RequestHead, normalized_host: &str) -> Result<(), CsrfError> {
    check_action_csrf(head, normalized_host, ACTION_ALERTS_ACK)
}

/// Pure; the lock CSRF rules with `action` ∈ {`push-subscribe`, `push-unsubscribe`,
/// `push-test`, `push-receipt`} (ADR 2026-10-06 "Web Push Notifications for Failed-Password
/// Alerts Through a Separate Sender Unit"; GitHub #568); any other `action` argument is
/// refused.
///
/// # Errors
///
/// [`CsrfError`].
pub fn check_push_csrf(
    head: &RequestHead,
    normalized_host: &str,
    action: &str,
) -> Result<(), CsrfError> {
    if ![
        ACTION_PUSH_SUBSCRIBE,
        ACTION_PUSH_UNSUBSCRIBE,
        ACTION_PUSH_TEST,
        ACTION_PUSH_RECEIPT,
    ]
    .contains(&action)
    {
        return Err(CsrfError::MissingActionHeader);
    }
    check_action_csrf(head, normalized_host, action)
}

/// The shared CSRF rules; `action` is the exact `X-Soos-Action` value of the route.
fn check_action_csrf(
    head: &RequestHead,
    normalized_host: &str,
    action: &str,
) -> Result<(), CsrfError> {
    match optional_single(head, ACTION_HEADER) {
        Ok(Some(value)) if value == action.as_bytes() => {}
        _ => return Err(CsrfError::MissingActionHeader),
    }
    match optional_single(head, "sec-fetch-site") {
        Ok(None) => {}
        Ok(Some(value)) if value == b"same-origin" => {}
        _ => return Err(CsrfError::CrossSite),
    }
    match optional_single(head, "origin") {
        Ok(None) => Ok(()),
        Ok(Some(value)) => {
            let text = std::str::from_utf8(value).map_err(|_| CsrfError::OriginMismatch)?;
            let lowered = text.to_ascii_lowercase();
            let expected = format!("https://{normalized_host}");
            let expected_with_port = format!("https://{normalized_host}:443");
            if lowered == expected || lowered == expected_with_port {
                Ok(())
            } else {
                Err(CsrfError::OriginMismatch)
            }
        }
        Err(()) => Err(CsrfError::OriginMismatch),
    }
}

// ---------------------------------------------------------------------------------------
// Passkey routes (architect spec §4.7).
// ---------------------------------------------------------------------------------------

/// Pure: true exactly for the thirteen body routes, `POST` only, query ignored:
/// `/api/unlock`, `/api/auth/login/verify`, `/api/auth/register/options`,
/// `/api/auth/register/verify`, `/api/push/subscribe`, `/api/push/unsubscribe`,
/// `/api/push/receipt` (GitHub #568), `/api/camera/start`, `/api/ring/start`,
/// `/api/lost-mode` (GitHub #570), `/api/intruder-alarm/disarm` (GitHub #743),
/// `/api/locate` (GitHub #679) and `/api/intruder-alarm/threshold` (GitHub #839).
#[must_use]
pub fn accepts_body(method: Method, path: &str) -> bool {
    let path = path.split('?').next().unwrap_or(path);
    method == Method::Post
        && matches!(
            path,
            UNLOCK_PATH
                | LOGIN_VERIFY_PATH
                | REGISTER_OPTIONS_PATH
                | REGISTER_VERIFY_PATH
                | PUSH_SUBSCRIBE_PATH
                | PUSH_UNSUBSCRIBE_PATH
                | PUSH_RECEIPT_PATH
                | CAMERA_START_PATH
                | RING_START_PATH
                | LOST_MODE_PATH
                | INTRUDER_DISARM_PATH
                | LOCATE_PATH
                | INTRUDER_THRESHOLD_PATH
        )
}

/// Pure: the routes reachable on the Funnel path without a web session: every asset, the
/// Digital Asset Links statement (ADR 2026-10-13),
/// `AuthState`, the login ceremony, `Logout` (an expired session can still clear its
/// cookie), `NotFound` and `MethodNotAllowed`.
#[must_use]
pub fn is_funnel_public(route: Route) -> bool {
    matches!(
        route,
        Route::Asset(_)
            | Route::AssetLinks
            | Route::AuthState
            | Route::LoginOptions
            | Route::LoginVerify
            | Route::Logout
            | Route::NotFound
            | Route::MethodNotAllowed
    )
}

/// Pure: the routes that need a web session on the tailnet path whenever
/// `rp_id` is configured (GitHub #751, second half of remedy (a) of review RIDN-01, GitHub #601;
/// owner decisions #601 Q1 a / Q2 a, extended to ring stop and intruder arm): `Lock`,
/// `AlertsAck`, `PushSubscribe`, `PushUnsubscribe`, `PushTest`, `CameraStop`, `RingStop`,
/// `IntruderArm`, the two locate routes, which need a web session **and** a fresh passkey
/// assertion (GitHub #679), and one read, `Activity`, which says when the owner was at the PC
/// (GitHub #921). The other reads stay open; the routes that verify a fresh passkey assertion per action
/// (unlock, lost mode, camera start, ring start, intruder disarm) and the enrollment routes
/// (enrollment code) keep their own proof.
#[must_use]
pub fn requires_tailnet_session(route: Route) -> bool {
    matches!(
        route,
        Route::Lock
            | Route::AlertsAck
            | Route::PushSubscribe
            | Route::PushUnsubscribe
            | Route::PushTest
            | Route::CameraStop
            | Route::RingStop
            | Route::IntruderArm
            | Route::LocateOptions
            | Route::Locate
            | Route::Activity
    )
}

/// Pure; the fetch-metadata rule of the API read routes (review RWEB-01): the tailnet path is
/// authenticated by an identity header that `tailscale serve` adds to every request of a
/// tailnet node, an ambient credential, so a read of `/api/status`, `/api/events`,
/// `/api/auth/state`, `/api/alerts`, `/api/push`, `/api/camera`, `/api/camera/stream/<token>`,
/// `/api/ring`, `/api/battery`, `/api/offline`, `/api/activity` or `/api/passkeys` needs at most one `Sec-Fetch-Site`, equal to `same-origin`
/// (the page) or `none` (a typed or bookmarked address); browsers that send no fetch metadata
/// and native clients are unaffected. The event stream also needs at most one
/// `Sec-Fetch-Dest`, equal to `empty` (`EventSource`), so a navigation or a download never holds
/// a stream slot. Every other route (the page and its assets included) passes.
///
/// # Errors
///
/// [`CsrfError::CrossSite`].
pub fn check_read_fetch_metadata(head: &RequestHead, route: Route) -> Result<(), CsrfError> {
    let read = matches!(
        route,
        Route::Status
            | Route::Events
            | Route::AuthState
            | Route::Alerts
            | Route::Push
            | Route::Camera
            | Route::CameraStream
            | Route::Ring
            | Route::IntruderAlarm
            | Route::Battery
            | Route::Offline
            | Route::Activity
            | Route::Passkeys
    );
    if !read {
        return Ok(());
    }
    match optional_single(head, "sec-fetch-site") {
        Ok(None) => {}
        Ok(Some(value)) if value == b"same-origin" || value == b"none" => {}
        _ => return Err(CsrfError::CrossSite),
    }
    if route == Route::Events {
        match optional_single(head, "sec-fetch-dest") {
            Ok(None) => {}
            Ok(Some(value)) if value == b"empty" => {}
            _ => return Err(CsrfError::CrossSite),
        }
    }
    Ok(())
}

/// Pure; the lock CSRF rules with the route's `action`, and `Origin` **required**: exactly
/// one `Origin` equal (ASCII-lowercased) to `https://<rp_id>` or `https://<rp_id>:443`; an
/// absent `Origin` is [`CsrfError::OriginMismatch`]. `rp_id` comes from the configuration,
/// never from a request header.
///
/// # Errors
///
/// [`CsrfError`].
pub fn check_auth_csrf(head: &RequestHead, rp_id: &str, action: &str) -> Result<(), CsrfError> {
    check_action_csrf(head, rp_id, action)?;
    match optional_single(head, "origin") {
        Ok(Some(_)) => Ok(()),
        Ok(None) | Err(()) => Err(CsrfError::OriginMismatch),
    }
}

// ---------------------------------------------------------------------------------------
// Failed-password alerts (architect spec `AI/architect_spec_remote_auth_alerts.md` §6.1).
// ---------------------------------------------------------------------------------------

/// The snapshot an acknowledgement names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AckTarget {
    /// The per-start epoch of the displayed view.
    pub epoch: AlertsEpoch,
    /// The highest attempt seq of the displayed view.
    pub through: u64,
}

/// Malformed acknowledgement headers (fixed text; never echoes a value) → `400`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AckHeaderError {
    /// `X-Soos-Alerts-Epoch` absent, repeated or malformed.
    #[error("acknowledgement epoch header missing, repeated or malformed")]
    Epoch,
    /// `X-Soos-Alerts-Through` absent, repeated or malformed.
    #[error("acknowledgement through header missing, repeated or malformed")]
    Through,
}

/// Pure. Exactly one `x-soos-alerts-epoch` of 16 lowercase hex characters and exactly one
/// `x-soos-alerts-through` of 1..=`MAX_ALERTS_THROUGH_DIGITS` ASCII digits fitting `u64`
/// (leading zeros accepted). Never reads `head.path` and never echoes a value.
///
/// # Errors
///
/// [`AckHeaderError`].
pub fn parse_alerts_ack_headers(head: &RequestHead) -> Result<AckTarget, AckHeaderError> {
    let epoch = match optional_single(head, ALERTS_EPOCH_HEADER) {
        Ok(Some(value)) => AlertsEpoch::parse_hex(value).ok_or(AckHeaderError::Epoch)?,
        Ok(None) | Err(()) => return Err(AckHeaderError::Epoch),
    };
    let through = match optional_single(head, ALERTS_THROUGH_HEADER) {
        Ok(Some(value))
            if !value.is_empty()
                && value.len() <= MAX_ALERTS_THROUGH_DIGITS
                && value.iter().all(u8::is_ascii_digit) =>
        {
            std::str::from_utf8(value)
                .ok()
                .and_then(|text| text.parse::<u64>().ok())
                .ok_or(AckHeaderError::Through)?
        }
        _ => return Err(AckHeaderError::Through),
    };
    Ok(AckTarget { epoch, through })
}
