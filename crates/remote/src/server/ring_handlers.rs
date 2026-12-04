//! Route handlers and session watcher of the find-my-PC ring (GitHub #678, spec
//! `AI/architect_spec_remote_ring.md` sections 6 and 8).
//!
//! A child of `server`, so it shares the private request context and shared state without
//! growing `server.rs`. Start gate order (spec 6.1): CSRF, ring enabled, kill switch, `rp_id`,
//! body present, host, lockout, ring pre-check, logind snapshot, bounded body, strict decode,
//! request bounds, passkey assertion with user verification (purpose `Ring`), counter, audit,
//! start. Every refusal before the passkey check consumes nothing and counts no failure.

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Deserializer};
use tokio::net::UnixStream;
use tokio::time::{sleep, timeout, Instant};
use tracing::debug;

use soos_ring::{
    EndReason, RingError, RingPhase, RingRequest, RingStarted, DEFAULT_DURATION_S,
    DEFAULT_VOLUME_PERCENT, OUTPUT_PROBE_DEADLINE_MS,
};

use super::{
    json_value, read_request_body, rp_host_gate, store_error_response, BodyOutcome,
    OptionsCredentials, RequestContext, Shared,
};
use crate::audit;
use crate::auth::{decode_assertion_body, AssertionBody, AssertionFailure};
use crate::challenge::ChallengePurpose;
use crate::http::Response;
use crate::identity::PathClass;
use crate::logind::SessionSource;
use crate::push::ActivityNotice;
use crate::ring::{
    busy_response, gate_refusal_body, output_word, start_error_response, status_document,
    stop_and_wait, RingRuntime,
};
use crate::routes::check_ring_csrf;
use crate::session::select_session;
use crate::{ACTION_RING_OPTIONS, ACTION_RING_START, ACTION_RING_STOP};

/// A JSON number that must be an unsigned integer: `-1`, `1.5`, `"5"`, `null` and anything
/// over `u64` are refused by the decoder, never reaching `RingRequest::new`.
struct StrictU64(u64);

impl<'de> Deserialize<'de> for StrictU64 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        u64::deserialize(deserializer).map(Self)
    }
}

fn strict_field<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u64>, D::Error> {
    StrictU64::deserialize(deserializer).map(|v| Some(v.0))
}

/// The body of `POST /api/ring/start`: optional volume and duration, the nested assertion.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StartBody {
    #[serde(default, deserialize_with = "strict_field")]
    volume_percent: Option<u64>,
    #[serde(default, deserialize_with = "strict_field")]
    duration_s: Option<u64>,
    assertion: AssertionBody,
}

/// What the gate checks of a start request before the passkey, with the refusal to send.
type Refusal = Response;

/// The refusal for a gate failure: the fixed body, and the rate-gated audit line.
fn refused<S: SessionSource>(shared: &Shared<S>, response: Response) -> Response {
    if shared.ring_refused_audit.pass() {
        audit::ring_refused();
    }
    response
}

fn word(status: u16, result: &'static str) -> Response {
    Response::json(status, result)
}

/// The ring of this server when the feature is on; the refusal otherwise.
fn enabled_ring<S: SessionSource>(shared: &Shared<S>) -> Result<Arc<RingRuntime>, Refusal> {
    if !shared.state.config.ring.enabled {
        return Err(word(403, "ring_disabled"));
    }
    shared
        .ring
        .clone()
        .ok_or_else(|| word(503, "audio_unavailable"))
}

/// `GET|HEAD /api/ring`: the status document; never blocks behind a start or a stop and never
/// names a device.
pub(super) async fn ring_status<S: SessionSource>(shared: &Shared<S>) -> Response {
    let enabled = shared.state.config.ring.enabled;
    let Some(ring) = shared.ring.clone().filter(|_| enabled) else {
        let phase = RingPhase::Idle;
        return json_value(200, &status_document(enabled, phase, None, None));
    };
    let control = Arc::clone(ring.control());
    let phase = control.phase();
    let since_last_end = control.since_last_end();
    let probe = {
        let control = Arc::clone(&control);
        tokio::task::spawn_blocking(move || control.current_output())
    };
    // Bounded here too: a probe stuck in the audio server answers with an unknown output.
    let output = match timeout(Duration::from_millis(OUTPUT_PROBE_DEADLINE_MS), probe).await {
        Ok(Ok(Ok(output))) => output,
        _ => None,
    };
    json_value(
        200,
        &status_document(enabled, phase, output, since_last_end),
    )
}

/// `POST /api/auth/ring/options`: CSRF (Origin required), enabled, kill switch, `rp_id` and
/// host, then a `Ring` challenge on the unlock limiter key (shared lockout).
pub(super) async fn ring_options<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
) -> Response {
    if let Err(response) = auth_route_gate_csrf_first(shared, ctx, ACTION_RING_OPTIONS) {
        return response;
    }
    if let Err(response) = enabled_ring(shared) {
        return response;
    }
    if shared.kill_switch_engaged() {
        debug!("ring options refused: kill switch engaged");
        return word(403, "ring_disabled");
    }
    if let Err(response) = rp_host_gate(shared, ctx) {
        return response;
    }
    shared
        .issue_options(
            ctx.unlock_key(),
            ctx.class,
            ChallengePurpose::Ring,
            ctx.unlock_binding(),
            OptionsCredentials::Registered,
        )
        .await
}

/// The CSRF half of [`auth_route_gate`]: the `rp_id` and host gates come after the enabled and
/// kill-switch checks for the ring (spec 6.1 steps 1 to 4).
fn auth_route_gate_csrf_first<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
    action: &str,
) -> Result<(), Response> {
    let rp_id = shared.state.config.auth.rp_id.as_deref();
    let csrf_host = rp_id.unwrap_or(ctx.normalized_host.as_str());
    if let Err(err) = crate::routes::check_auth_csrf(ctx.head(), csrf_host, action) {
        debug!(%err, "ring route refused");
        return Err(word(403, "forbidden"));
    }
    Ok(())
}

/// `POST /api/ring/start`: see the module documentation for the gate order.
pub(super) async fn ring_start<S: SessionSource>(
    shared: &Arc<Shared<S>>,
    ctx: &RequestContext,
    stream: &mut UnixStream,
) -> Option<Response> {
    if let Err(response) = auth_route_gate_csrf_first(shared, ctx, ACTION_RING_START) {
        return Some(response);
    }
    let ring = match enabled_ring(shared) {
        Ok(ring) => ring,
        Err(response) => return Some(response),
    };
    if shared.kill_switch_engaged() {
        debug!("ring start refused: kill switch engaged");
        return Some(refused(shared, word(403, "ring_disabled")));
    }
    if shared.state.config.auth.rp_id.is_none() {
        return Some(word(403, "passkeys_not_configured"));
    }
    if !ctx.parsed.has_body() {
        return Some(word(403, "passkey_required"));
    }
    if let Err(response) = rp_host_gate(shared, ctx) {
        return Some(response);
    }
    let key = ctx.unlock_key();
    if shared.auth.lock().await.locked_out(key, Instant::now()) {
        return Some(refused(shared, word(429, "rate_limited")));
    }
    if let Some(refusal) = precheck(&ring) {
        return Some(refused(shared, refusal));
    }
    let locked_at_start = match snapshot_lock_state(shared).await {
        Ok(locked) => locked,
        Err(response) => return Some(response),
    };
    let body = match read_request_body(stream, ctx).await {
        BodyOutcome::Body(body) => body,
        BodyOutcome::Refuse(response, counted) => {
            if counted {
                shared.fail(key).await;
            }
            return Some(refused(shared, response));
        }
        BodyOutcome::Close => return None,
    };
    let Ok(decoded) = serde_json::from_slice::<StartBody>(&body) else {
        drop(body);
        shared.fail(key).await;
        return Some(refused(shared, word(400, "bad_request")));
    };
    drop(body);
    let request = match RingRequest::new(
        decoded
            .volume_percent
            .unwrap_or(u64::from(DEFAULT_VOLUME_PERCENT)),
        decoded.duration_s.unwrap_or(u64::from(DEFAULT_DURATION_S)),
    ) {
        Ok(request) => request,
        Err(soos_ring::RequestError::VolumeOutOfRange) => {
            return Some(word(400, "invalid_volume"));
        }
        Err(soos_ring::RequestError::DurationOutOfRange) => {
            return Some(word(400, "invalid_duration"));
        }
    };
    let Ok(assertion) = decode_assertion_body(&decoded.assertion) else {
        drop(decoded);
        shared.fail(key).await;
        return Some(refused(shared, word(400, "bad_request")));
    };
    drop(decoded);
    let Some(rp) = shared.rp.as_ref() else {
        return Some(word(403, "passkeys_not_configured"));
    };
    let checked = {
        let mut auth = shared.auth.lock().await;
        let checked = auth.check_assertion(
            rp,
            ctx.class,
            ChallengePurpose::Ring,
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
            return Some(refused(shared, word(403, "passkey_rejected")));
        }
        Err(AssertionFailure::Store(err)) => return Some(store_error_response(err)),
    };
    if let Err(err) = shared.persist_counter(&verified).await {
        return Some(store_error_response(err));
    }
    audit::ring_requested(ctx.class, &verified.credential_hash);
    Some(run_start(shared, ctx, &ring, request, locked_at_start).await)
}

/// The refusals that need no body and no passkey: a running ring, the cooldown, the hourly cap.
fn precheck(ring: &RingRuntime) -> Option<Response> {
    if let Some((status, result)) = busy_response(ring.control().phase()) {
        return Some(word(status, result));
    }
    ring.gate()
        .check(Instant::now(), ring.control().since_last_end())
        .err()
        .map(|refusal| {
            let (status, body) = gate_refusal_body(refusal);
            json_value(status, &body)
        })
}

/// One fresh logind read: whether the owner's session is locked now. A read error is
/// `503 unavailable`, no owner session `409 no_session`; ringing is allowed locked or unlocked.
async fn snapshot_lock_state<S: SessionSource>(shared: &Shared<S>) -> Result<bool, Response> {
    let (_, result) = shared.fresh_read().await;
    let sessions = match result {
        Ok(sessions) => sessions,
        Err(err) => {
            debug!(%err, "ring snapshot failed");
            return Err(word(503, "unavailable"));
        }
    };
    match select_session(&sessions, shared.uid()) {
        Some(session) => Ok(session.locked),
        None => Err(word(409, "no_session")),
    }
}

/// The start itself, serialised with every other start: the gate is evaluated again after the
/// passkey (the pre-check ran before several awaits) and the start runs under the same lock.
async fn run_start<S: SessionSource>(
    shared: &Arc<Shared<S>>,
    ctx: &RequestContext,
    ring: &Arc<RingRuntime>,
    request: RingRequest,
    locked_at_start: bool,
) -> Response {
    let _serial = ring.start_lock().lock().await;
    if let Some(refusal) = precheck(ring) {
        return refused(shared, refusal);
    }
    let control = Arc::clone(ring.control());
    let started = match tokio::task::spawn_blocking(move || control.start(request)).await {
        Ok(result) => result,
        Err(_) => Err(RingError::AudioUnavailable),
    };
    match started {
        Ok(started) => {
            ring.gate().record_start(Instant::now());
            audit::ring_started();
            spawn_watcher(shared, ring, locked_at_start, ctx.session);
            if ctx.class == PathClass::Funnel {
                if let Some(push) = shared.push.as_ref() {
                    push.note_activity(ActivityNotice {
                        funnel_rings: 1,
                        ..ActivityNotice::default()
                    });
                }
            }
            started_response(&started)
        }
        Err(error) => {
            let (status, result) = start_error_response(&error);
            refused(shared, word(status, result))
        }
    }
}

fn started_response(started: &RingStarted) -> Response {
    json_value(
        200,
        &serde_json::json!({
            "result": "ringing",
            "volume_percent": started.volume_percent,
            "duration_s": started.duration.as_secs(),
            "output": output_word(started.output),
        }),
    )
}

/// `POST /api/ring/stop`: CSRF (custom header, Origin optional) then enabled, then stop; any
/// authenticated caller may stop, no passkey, no body. The previous volume is back before the
/// reply unless `restored` says otherwise.
pub(super) async fn ring_stop<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
) -> Response {
    if let Err(err) = check_ring_csrf(ctx.head(), &ctx.normalized_host, ACTION_RING_STOP) {
        debug!(%err, "ring stop refused");
        return word(403, "forbidden");
    }
    let ring = match enabled_ring(shared) {
        Ok(ring) => ring,
        Err(response) if shared.state.config.ring.enabled => {
            // Enabled but no audio wired: there is nothing to stop.
            let _ = response;
            return word(200, "not_ringing");
        }
        Err(response) => return response,
    };
    let control = Arc::clone(ring.control());
    if control.phase() == RingPhase::Idle {
        return word(200, "not_ringing");
    }
    let restored = tokio::task::spawn_blocking(move || stop_and_wait(control.as_ref()))
        .await
        .unwrap_or(false);
    if restored {
        word(200, "stopped")
    } else {
        json_value(
            200,
            &serde_json::json!({"result": "stopped", "restored": false}),
        )
    }
}

/// One watcher per ring (spec 8.2): polls every `watch_interval` while the ring is running and
/// stops it on the unlock edge, a vanished session, the kill switch, a revoked web session or
/// shutdown. Read errors never stop it.
fn spawn_watcher<S: SessionSource>(
    shared: &Arc<Shared<S>>,
    ring: &Arc<RingRuntime>,
    locked_at_start: bool,
    web_session: Option<[u8; 32]>,
) {
    let arc = Arc::clone(shared);
    let ring_for_task = Arc::clone(ring);
    let handle = tokio::spawn(async move {
        watch(arc, ring_for_task, locked_at_start, web_session).await;
    });
    ring.set_watcher(handle.abort_handle());
}

async fn watch<S: SessionSource>(
    shared: Arc<Shared<S>>,
    ring: Arc<RingRuntime>,
    locked_at_start: bool,
    web_session: Option<[u8; 32]>,
) {
    let control = Arc::clone(ring.control());
    let interval = ring.settings().watch_interval;
    let mut closing = shared.closing.subscribe();
    let mut previous_locked = locked_at_start;
    loop {
        tokio::select! {
            () = sleep(interval) => {}
            _ = closing.wait_for(|closed| *closed) => {
                control.stop(EndReason::Shutdown);
                break;
            }
        }
        if !matches!(control.phase(), RingPhase::Ringing { .. }) {
            break;
        }
        if shared.kill_switch_engaged() {
            control.stop(EndReason::KillSwitch);
            break;
        }
        if let Some(hash) = web_session {
            if !shared.session_still_valid(&hash).await {
                control.stop(EndReason::SessionRevoked);
                break;
            }
        }
        let (_, read) = shared.fresh_read().await;
        // A read error keeps the previous observation: never "unlocked", never a stop.
        let Ok(sessions) = read else { continue };
        match select_session(&sessions, shared.uid()) {
            None => {
                control.stop(EndReason::SessionGone);
                break;
            }
            Some(session) => {
                if previous_locked && !session.locked {
                    control.stop(EndReason::Unlocked);
                    break;
                }
                previous_locked = session.locked;
            }
        }
    }
    audit::ring_ended();
}
