//! The intruder alarm routes and the engine's view of the server (GitHub #743, spec
//! `AI/architect_spec_intruder_alarm.md` §1b.6, §1b.7 and §1c.4).
//!
//! A child of `server`, so it reads the private shared state without growing `server.rs`.
//! `GET|HEAD /api/intruder-alarm` only snapshots the runtime: it never reads the state file,
//! never steps the machine, never touches the ring and never takes `start_lock`.
//!
//! The three mutating phone routes (part 1c) change the state only through
//! `IntruderRuntime::set_armed_from_phone`, serialized with the engine:
//! - `POST /api/intruder-alarm/arm`: a signed-in caller, the custom action header, no passkey
//!   and no body (D5, Q7);
//! - `POST /api/auth/intruder-alarm/disarm/options`: an `IntruderDisarm` challenge on the
//!   unlock limiter key (shared lockout);
//! - `POST /api/intruder-alarm/disarm`: a fresh user-verified passkey assertion of purpose
//!   `IntruderDisarm`. Every refusal before the body read consumes and counts nothing; a
//!   malformed body, an undecodable or rejected assertion counts one failure.
//!
//! The kill switch never refuses an arm or a disarm.

use serde::Deserialize;
use serde_json::{json, Value};
use soos_intruder::Phase;
use soos_ring::RingPhase;
use tokio::net::UnixStream;
use tokio::sync::watch;
use tokio::time::Instant;
use tracing::debug;

use super::{
    json_value, read_request_body, rp_host_gate, store_error_response, BodyOutcome,
    OptionsCredentials, RequestContext, Shared,
};
use crate::alerts::{AlertsState, LockScreenCoverage};
use crate::audit;
use crate::auth::{decode_assertion_body, AssertionBody, AssertionFailure};
use crate::challenge::ChallengePurpose;
use crate::http::Response;
use crate::intruder::{IntruderHost, IntruderSnapshot, LockRead, PhoneArmOutcome};
use crate::logind::SessionSource;
use crate::ring::ceil_secs;
use crate::routes::{check_auth_csrf, check_intruder_arm_csrf};
use crate::session::select_session;
use crate::{ACTION_INTRUDER_DISARM, ACTION_INTRUDER_DISARM_OPTIONS};

impl<S: SessionSource> IntruderHost for Shared<S> {
    fn now_us(&self) -> u64 {
        (self.state.unix_clock)().saturating_mul(1000)
    }

    fn kill_switch_engaged(&self) -> bool {
        Shared::kill_switch_engaged(self)
    }

    async fn read_lock(&self) -> LockRead {
        let (_, result) = self.fresh_read().await;
        match result {
            Err(_) => LockRead::Failed,
            Ok(sessions) => match select_session(&sessions, self.uid()) {
                None => LockRead::SessionGone,
                Some(session) => LockRead::Locked(session.locked),
            },
        }
    }

    fn closing(&self) -> watch::Receiver<bool> {
        self.closing.subscribe()
    }
}

/// `GET|HEAD /api/intruder-alarm`: the fixed 9-key document (no account, time, source or
/// path).
pub(super) fn intruder_status<S: SessionSource>(shared: &Shared<S>) -> Response {
    let config = shared.state.config.intruder;
    let threshold = config.threshold.get();
    if !config.enabled {
        return json_value(200, &disabled_document(threshold));
    }
    let Some(runtime) = shared.intruder.as_ref() else {
        // Enabled without an engine (no alerts runtime): never armed.
        return json_value(
            200,
            &document(Status {
                armed: false,
                reason: None,
                phase: Phase::Watching,
                count: 0,
                threshold,
                remaining_s: None,
                unreadable: false,
                flashing: false,
                engine_failed: false,
            }),
        );
    };
    let snapshot = runtime.snapshot();
    let alerts = shared.alerts.as_ref().map(|a| a.state_and_coverage());
    let reason = snapshot.armed.then(|| reason(&snapshot, alerts)).flatten();
    let remaining_s = remaining(&snapshot);
    json_value(
        200,
        &document(Status {
            armed: snapshot.armed,
            reason,
            phase: snapshot.phase,
            count: snapshot.count,
            threshold: snapshot.threshold.get(),
            remaining_s,
            unreadable: snapshot.state_unreadable,
            flashing: snapshot.flashing,
            engine_failed: snapshot.engine_failed,
        }),
    )
}

/// Why an armed alarm is not watching, first match wins (spec §1b.7).
fn reason(
    snapshot: &IntruderSnapshot,
    alerts: Option<(AlertsState, Option<LockScreenCoverage>)>,
) -> Option<&'static str> {
    if snapshot.engine_failed {
        return Some("engine_failed");
    }
    if snapshot.kill_switch {
        return Some("kill_switch");
    }
    if snapshot.ring.is_none() {
        return Some("ring_unavailable");
    }
    match alerts {
        None | Some((AlertsState::Unavailable | AlertsState::Disabled, _)) => {
            return Some("alerts_unavailable")
        }
        Some((AlertsState::Starting, _)) => return Some("alerts_starting"),
        Some((AlertsState::Active, Some(LockScreenCoverage::NotConfigured))) => {
            return Some("lock_screen_not_monitored")
        }
        Some((AlertsState::Active, _)) => {}
    }
    snapshot
        .lock_state_not_reported
        .then_some("lock_state_not_reported")
}

/// Seconds left of the alarm ring, rounded up; only while the alarm rings.
fn remaining(snapshot: &IntruderSnapshot) -> Option<u64> {
    if snapshot.phase != Phase::Ringing {
        return None;
    }
    match snapshot.ring.as_ref()?.control().phase() {
        RingPhase::Ringing { remaining } => Some(ceil_secs(remaining)),
        RingPhase::Idle | RingPhase::Starting | RingPhase::Stopping(_) => None,
    }
}

struct Status {
    armed: bool,
    reason: Option<&'static str>,
    phase: Phase,
    count: u8,
    threshold: u8,
    remaining_s: Option<u64>,
    unreadable: bool,
    /// The machine's flash flag (spec §2b.4).
    flashing: bool,
    engine_failed: bool,
}

/// The `state` value, first match wins (spec §2b.4, Revision 8 status precedence): not armed
/// gives `disarmed`; a new alarm in flight gives `triggered` or `ringing`; then `flashing`,
/// never with `engine_failed` (the light is closed for good on that path); else `watching`.
fn state_word(armed: bool, phase: Phase, flashing: bool, engine_failed: bool) -> &'static str {
    if !armed {
        return "disarmed";
    }
    match phase {
        Phase::Triggered => "triggered",
        Phase::Ringing => "ringing",
        Phase::Watching if flashing && !engine_failed => "flashing",
        Phase::Watching => "watching",
    }
}

fn document(status: Status) -> Value {
    let state = state_word(
        status.armed,
        status.phase,
        status.flashing,
        status.engine_failed,
    );
    json!({
        "enabled": true,
        "armed": status.armed,
        "watching": status.armed && status.reason.is_none(),
        "reason": status.reason,
        "state": state,
        "count": status.count,
        "threshold": status.threshold,
        "remaining_s": status.remaining_s,
        "state_file": if status.unreadable { "unreadable" } else { "ok" },
    })
}

fn disabled_document(threshold: u8) -> Value {
    json!({
        "enabled": false,
        "armed": false,
        "watching": false,
        "reason": null,
        "state": "disarmed",
        "count": 0,
        "threshold": threshold,
        "remaining_s": null,
        "state_file": "ok",
    })
}

/// The strict body of `POST /api/intruder-alarm/disarm`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DisarmBody {
    assertion: AssertionBody,
}

fn word(status: u16, result: &'static str) -> Response {
    Response::json(status, result)
}

/// The rate-gated `intruder alarm disarm refused` line of a lockout or a counted refusal.
fn disarm_refused<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
    response: Response,
) -> Response {
    if shared.intruder_refused_audit.pass() {
        audit::intruder_alarm_disarm_refused(ctx.class);
    }
    response
}

/// The Origin-required CSRF rules of the disarm ceremony (`rp_id` host when configured).
fn disarm_csrf<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
    action: &str,
) -> Result<(), Response> {
    let rp_id = shared.state.config.auth.rp_id.as_deref();
    let csrf_host = rp_id.unwrap_or(ctx.normalized_host.as_str());
    check_auth_csrf(ctx.head(), csrf_host, action).map_err(|err| {
        debug!(%err, "intruder route refused");
        word(403, "forbidden")
    })
}

/// `POST /api/intruder-alarm/arm` (D5, Q7): CSRF (action header, Origin optional), enabled,
/// runtime present, then the serialized arm. No passkey and no body.
pub(super) async fn intruder_arm<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
) -> Response {
    if let Err(err) =
        check_intruder_arm_csrf(ctx.head(), &ctx.normalized_host, crate::ACTION_INTRUDER_ARM)
    {
        debug!(%err, "intruder arm refused");
        return word(403, "forbidden");
    }
    if !shared.state.config.intruder.enabled {
        return word(403, "intruder_alarm_disabled");
    }
    let Some(runtime) = shared.intruder.as_ref() else {
        return word(503, "unavailable");
    };
    let now_us = IntruderHost::now_us(shared);
    match runtime.set_armed_from_phone(true, now_us).await {
        PhoneArmOutcome::Armed => {
            audit::intruder_alarm_armed_by_phone(ctx.class);
            word(200, "armed")
        }
        PhoneArmOutcome::AlreadyArmed => word(200, "already_armed"),
        PhoneArmOutcome::NotSaved => word(503, "state_not_saved"),
        PhoneArmOutcome::Unavailable
        | PhoneArmOutcome::Disarmed { .. }
        | PhoneArmOutcome::AlreadyDisarmed => word(503, "unavailable"),
    }
}

/// `POST /api/auth/intruder-alarm/disarm/options`: CSRF (Origin required), enabled, runtime
/// present, `rp_id` and host, then an `IntruderDisarm` challenge on the unlock limiter key.
pub(super) async fn intruder_disarm_options<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
) -> Response {
    if let Err(response) = disarm_csrf(shared, ctx, ACTION_INTRUDER_DISARM_OPTIONS) {
        return response;
    }
    if !shared.state.config.intruder.enabled {
        return word(403, "intruder_alarm_disabled");
    }
    if shared.intruder.is_none() {
        return word(503, "unavailable");
    }
    if let Err(response) = rp_host_gate(shared, ctx) {
        return response;
    }
    shared
        .issue_options(
            ctx.unlock_key(),
            ctx.class,
            ChallengePurpose::IntruderDisarm,
            ctx.unlock_binding(),
            OptionsCredentials::Registered,
        )
        .await
}

/// `POST /api/intruder-alarm/disarm` (spec §1c.4): CSRF, enabled, runtime, `rp_id`, body
/// present, host, lockout, bounded body, strict decode, the `IntruderDisarm` assertion with
/// user verification, the counter, then the serialized disarm (which waits for an alarm ring
/// to stop). `None` when the connection is closed without an answer.
pub(super) async fn intruder_disarm<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
    stream: &mut UnixStream,
) -> Option<Response> {
    if let Err(response) = disarm_csrf(shared, ctx, ACTION_INTRUDER_DISARM) {
        return Some(response);
    }
    if !shared.state.config.intruder.enabled {
        return Some(word(403, "intruder_alarm_disabled"));
    }
    let Some(runtime) = shared.intruder.clone() else {
        return Some(word(503, "unavailable"));
    };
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
        return Some(disarm_refused(shared, ctx, word(429, "rate_limited")));
    }
    let body = match read_request_body(stream, ctx).await {
        BodyOutcome::Body(body) => body,
        BodyOutcome::Refuse(response, counted) => {
            if counted {
                shared.fail(key).await;
                return Some(disarm_refused(shared, ctx, response));
            }
            return Some(response);
        }
        BodyOutcome::Close => return None,
    };
    let Ok(decoded) = serde_json::from_slice::<DisarmBody>(&body) else {
        drop(body);
        shared.fail(key).await;
        return Some(disarm_refused(shared, ctx, word(400, "bad_request")));
    };
    drop(body);
    let Ok(assertion) = decode_assertion_body(&decoded.assertion) else {
        drop(decoded);
        shared.fail(key).await;
        return Some(disarm_refused(shared, ctx, word(400, "bad_request")));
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
            ChallengePurpose::IntruderDisarm,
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
            return Some(disarm_refused(shared, ctx, word(403, "passkey_rejected")));
        }
        Err(AssertionFailure::Store(err)) => return Some(store_error_response(err)),
    };
    if let Err(err) = shared.persist_counter(&verified).await {
        return Some(store_error_response(err));
    }
    let now_us = IntruderHost::now_us(shared);
    let response = match runtime.set_armed_from_phone(false, now_us).await {
        PhoneArmOutcome::Disarmed { stopped, restored } => {
            audit::intruder_alarm_disarmed_by_phone(ctx.class, &verified.credential_hash);
            disarmed_response(stopped, restored)
        }
        PhoneArmOutcome::AlreadyDisarmed => word(200, "already_disarmed"),
        PhoneArmOutcome::NotSaved => word(503, "state_not_saved"),
        PhoneArmOutcome::Unavailable | PhoneArmOutcome::Armed | PhoneArmOutcome::AlreadyArmed => {
            word(503, "unavailable")
        }
    };
    Some(response)
}

/// The fixed answer of an accepted disarm.
fn disarmed_response(stopped: bool, restored: bool) -> Response {
    match (stopped, restored) {
        (false, _) => word(200, "disarmed"),
        (true, true) => json_value(200, &json!({"result": "disarmed", "stopped": true})),
        (true, false) => json_value(
            200,
            &json!({"result": "disarmed", "stopped": true, "restored": false}),
        ),
    }
}

#[cfg(test)]
mod tests {
    use soos_intruder::Phase;

    use super::state_word;

    /// Auditor constraint C6 of part 2b (tester gap 1): the status precedence of the pure
    /// mapping. `triggered` and `ringing` win over a flash; `engine_failed` never says
    /// `flashing`; a disarmed alarm is `disarmed` whatever the flag says.
    #[test]
    fn test_ita34_state_word_precedence() {
        assert_eq!(state_word(true, Phase::Triggered, true, false), "triggered");
        assert_eq!(state_word(true, Phase::Ringing, true, false), "ringing");
        assert_eq!(state_word(true, Phase::Watching, true, true), "watching");
        assert_eq!(state_word(false, Phase::Watching, true, false), "disarmed");
        assert_eq!(state_word(false, Phase::Ringing, true, true), "disarmed");
        assert_eq!(state_word(true, Phase::Watching, true, false), "flashing");
        assert_eq!(state_word(true, Phase::Watching, false, false), "watching");
    }
}
