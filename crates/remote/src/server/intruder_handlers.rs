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
//! The threshold pair (GitHub #839) takes the disarm posture with its own purpose; the kill
//! switch never refuses an arm, a disarm or a threshold change.

use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use soos_intruder::{Phase, Threshold};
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
use crate::auth::{decode_assertion_body, AssertionBody, AssertionFailure, Verified};
use crate::challenge::ChallengePurpose;
use crate::http::Response;
use crate::identity::PathClass;
use crate::intruder::{IntruderHost, IntruderRuntime, IntruderSnapshot, LockRead, PhoneArmOutcome};
use crate::logind::SessionSource;
use crate::ring::ceil_secs;
use crate::routes::{check_auth_csrf, check_intruder_arm_csrf};
use crate::session::select_session;
use crate::{
    ACTION_INTRUDER_DISARM, ACTION_INTRUDER_DISARM_OPTIONS, ACTION_INTRUDER_THRESHOLD,
    ACTION_INTRUDER_THRESHOLD_OPTIONS,
};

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

/// The strict body of `POST /api/intruder-alarm/threshold` (GitHub #839).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ThresholdBody {
    threshold: u64,
    assertion: AssertionBody,
}

fn word(status: u16, result: &'static str) -> Response {
    Response::json(status, result)
}

/// The rate-gated refusal `line` (disarm or threshold) of a lockout or a counted refusal.
fn refused<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
    line: fn(PathClass),
    response: Response,
) -> Response {
    if shared.intruder_refused_audit.pass() {
        line(ctx.class);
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

/// The disarm (or, with `threshold`, the threshold) options: CSRF (Origin required), enabled,
/// runtime, `rp_id` and host (before any issuance), then a challenge on the unlock key.
pub(super) async fn passkey_options<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
    threshold: bool,
) -> Response {
    let (action, purpose) = if threshold {
        (
            ACTION_INTRUDER_THRESHOLD_OPTIONS,
            ChallengePurpose::IntruderThreshold,
        )
    } else {
        (
            ACTION_INTRUDER_DISARM_OPTIONS,
            ChallengePurpose::IntruderDisarm,
        )
    };
    if let Err(response) = disarm_csrf(shared, ctx, action) {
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
    let (key, binding) = (ctx.unlock_key(), ctx.unlock_binding());
    let credentials = OptionsCredentials::Registered;
    shared
        .issue_options(key, ctx.class, purpose, binding, credentials)
        .await
}

/// The gates of the disarm and threshold routes in order (§1c.4, #839 §4.3); `check` is not
/// counted; a bad body or assertion counts (with `line`); `Err(None)` closes the connection.
async fn passkey_step<S: SessionSource, B: DeserializeOwned, T>(
    shared: &Shared<S>,
    ctx: &RequestContext,
    stream: &mut UnixStream,
    (action, purpose, line): (&str, ChallengePurpose, fn(PathClass)),
    check: impl FnOnce(&B) -> Result<T, Response>,
    assertion_of: fn(&B) -> &AssertionBody,
) -> Result<(Arc<IntruderRuntime>, T, Verified), Option<Response>> {
    disarm_csrf(shared, ctx, action).map_err(Some)?;
    if !shared.state.config.intruder.enabled {
        return Err(Some(word(403, "intruder_alarm_disabled")));
    }
    let Some(runtime) = shared.intruder.clone() else {
        return Err(Some(word(503, "unavailable")));
    };
    if shared.state.config.auth.rp_id.is_none() {
        return Err(Some(word(403, "passkeys_not_configured")));
    }
    if !ctx.parsed.has_body() {
        return Err(Some(word(403, "passkey_required")));
    }
    rp_host_gate(shared, ctx).map_err(Some)?;
    let key = ctx.unlock_key();
    if shared.auth.lock().await.locked_out(key, Instant::now()) {
        return Err(Some(refused(shared, ctx, line, word(429, "rate_limited"))));
    }
    let body = match read_request_body(stream, ctx).await {
        BodyOutcome::Body(body) => body,
        BodyOutcome::Refuse(response, true) => {
            shared.fail(key).await;
            return Err(Some(refused(shared, ctx, line, response)));
        }
        BodyOutcome::Refuse(response, false) => return Err(Some(response)),
        BodyOutcome::Close => return Err(None),
    };
    let Ok(decoded) = serde_json::from_slice::<B>(&body) else {
        drop(body);
        shared.fail(key).await;
        return Err(Some(refused(shared, ctx, line, word(400, "bad_request"))));
    };
    drop(body);
    let checked_value = check(&decoded).map_err(Some)?;
    let Ok(assertion) = decode_assertion_body(assertion_of(&decoded)) else {
        drop(decoded);
        shared.fail(key).await;
        return Err(Some(refused(shared, ctx, line, word(400, "bad_request"))));
    };
    drop(decoded);
    let Some(rp) = shared.rp.as_ref() else {
        return Err(Some(word(403, "passkeys_not_configured")));
    };
    let checked = {
        let mut auth = shared.auth.lock().await;
        let binding = ctx.unlock_binding();
        let checked =
            auth.check_assertion(rp, ctx.class, purpose, &binding, &assertion, Instant::now());
        if matches!(checked, Err(AssertionFailure::Rejected)) {
            auth.record_failure(key, Instant::now(), &shared.capacity.hints_in_flight());
        }
        checked
    };
    drop(assertion);
    let verified = match checked {
        Ok(verified) => verified,
        Err(AssertionFailure::Rejected) => {
            let response = word(403, "passkey_rejected");
            return Err(Some(refused(shared, ctx, line, response)));
        }
        Err(AssertionFailure::Store(err)) => return Err(Some(store_error_response(err))),
    };
    if let Err(err) = shared.persist_counter(&verified).await {
        return Err(Some(store_error_response(err)));
    }
    Ok((runtime, checked_value, verified))
}

/// `POST /api/intruder-alarm/disarm` (spec §1c.4): the passkey steps, then the serialized
/// disarm (which waits for an alarm ring to stop).
pub(super) async fn intruder_disarm<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
    stream: &mut UnixStream,
) -> Option<Response> {
    let line: fn(PathClass) = audit::intruder_alarm_disarm_refused;
    let step = (
        ACTION_INTRUDER_DISARM,
        ChallengePurpose::IntruderDisarm,
        line,
    );
    let ok = |_: &DisarmBody| Ok(());
    let (runtime, (), verified) =
        match passkey_step(shared, ctx, stream, step, ok, |b| &b.assertion).await {
            Ok(done) => done,
            Err(response) => return response,
        };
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

/// `POST /api/intruder-alarm/threshold` (#839 §4.3): out of 1..=10 is an uncounted `400`
/// before the assertion; the answer echoes only the validated integer.
pub(super) async fn intruder_threshold<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
    stream: &mut UnixStream,
) -> Option<Response> {
    let line: fn(PathClass) = audit::intruder_alarm_threshold_refused;
    let step = (
        ACTION_INTRUDER_THRESHOLD,
        ChallengePurpose::IntruderThreshold,
        line,
    );
    let in_range = |b: &ThresholdBody| {
        Threshold::new(b.threshold).map_err(|_| word(400, "threshold_out_of_range"))
    };
    let (runtime, threshold, verified) =
        match passkey_step(shared, ctx, stream, step, in_range, |b| &b.assertion).await {
            Ok(done) => done,
            Err(response) => return response,
        };
    let now_us = IntruderHost::now_us(shared);
    let (value, hash) = (threshold.get(), &verified.credential_hash);
    let result = match runtime.set_threshold_from_phone(threshold, now_us).await {
        Ok(true) => {
            audit::intruder_alarm_threshold_set_by_phone(ctx.class, hash, value);
            "threshold_set"
        }
        Ok(false) => "threshold_unchanged",
        Err(not_set) => return Some(word(503, not_set)),
    };
    let answer = json!({"result": result, "threshold": value});
    Some(json_value(200, &answer))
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
