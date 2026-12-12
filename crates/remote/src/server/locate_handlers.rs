//! Route handlers of locate-on-request (GitHub #679, ADR 2026-12-12 "Locate the PC on Request
//! From the Phone: a Narrow Exception to the No-Location Rule").
//!
//! A child of `server`, so it shares the private request context and shared state without
//! growing `server.rs`. With `locate = "off"` [`visible`] turns both paths into `404` before any
//! other check, so the feature is indistinguishable from an unknown path and no fix is ever
//! asked. With `on_request`, both routes are tailnet only unless `locate_funnel = true`
//! (`403 locate_tailnet_only`, the camera-view rule), need a web session (tailnet and Funnel:
//! the dispatcher refuses before routing) and the CSRF rules of the passkey routes (action header and `Origin`
//! required). The locate gate order: CSRF, `rp_id`, body present, host, lockout, request gate
//! pre-check, bounded body, `Locate` assertion with user verification (single use, bound to
//! the caller), counter, request gate, one fix under `LOCATE_DEADLINE_MS`.
//!
//! The position leaves this module only as the response body: never logged, stored, cached or
//! pushed. Each request that reaches the passkey or the source writes one `remote location
//! request` audit line with its outcome word only.

use std::sync::Arc;
use std::time::Duration;

use tokio::net::UnixStream;
use tokio::time::Instant;
use tracing::debug;

use soos_locate::{locate_within, LocateGate, LocateOutcome, PositionSource, LOCATE_DEADLINE_MS};

use super::{
    read_request_body, rp_host_gate, store_error_response, AuditGate, BodyOutcome, ClassPermits,
    OptionsCredentials, RequestContext, Shared,
};
use crate::audit;
use crate::auth::{decode_assertion, AssertionFailure};
use crate::challenge::ChallengePurpose;
use crate::http::Response;
use crate::identity::PathClass;
use crate::logind::SessionSource;
use crate::routes::{check_auth_csrf, Route, LOCATE_OPTIONS_PATH, LOCATE_PATH};
use crate::{ACTION_LOCATE, ACTION_LOCATE_OPTIONS, UNLOCK_REFUSED_AUDIT_MIN_INTERVAL_MS};

/// The locate state of one server: the source, the Funnel switch, the request gate and the
/// rate gate of the refusal audit lines (`refused`, `rate_limited`, `busy`).
pub(super) struct LocateRuntime {
    source: Arc<dyn PositionSource>,
    funnel: bool,
    gate: Arc<LocateGate>,
    refused_audit: AuditGate,
}

impl LocateRuntime {
    pub(super) fn new(source: Arc<dyn PositionSource>, funnel: bool) -> Self {
        Self {
            source,
            funnel,
            gate: Arc::new(LocateGate::new()),
            refused_audit: AuditGate::new(UNLOCK_REFUSED_AUDIT_MIN_INTERVAL_MS),
        }
    }

    /// A refusal: its rate-gated audit line, then the response.
    fn refused(&self, outcome: LocateOutcome, response: Response) -> Response {
        if self.refused_audit.pass() {
            audit::locate_request(outcome);
        }
        response
    }

    /// The request gate pre-check (no challenge issued or consumed when it refuses).
    fn precheck(&self) -> Result<(), Response> {
        self.gate.check(Instant::now()).map_err(|refusal| {
            self.refused(
                LocateOutcome::from(refusal),
                Response::json(refusal.status(), refusal.word()),
            )
        })
    }
}

/// `resolved`, or [`Route::NotFound`] for every method on both locate paths while `locate` is
/// `off` (GitHub #679: the route answers `404`).
pub(super) fn visible<S: SessionSource>(shared: &Shared<S>, resolved: Route, path: &str) -> Route {
    let path = path.split('?').next().unwrap_or(path);
    if shared.locate.is_none() && (path == LOCATE_PATH || path == LOCATE_OPTIONS_PATH) {
        Route::NotFound
    } else {
        resolved
    }
}

/// The locate runtime and the CSRF verdict shared by both routes.
fn gate_csrf<'a, S: SessionSource>(
    shared: &'a Shared<S>,
    ctx: &RequestContext,
    action: &str,
) -> Result<&'a LocateRuntime, Response> {
    let Some(runtime) = shared.locate.as_ref() else {
        return Err(Response::json(404, "not_found"));
    };
    // `locate_funnel = false` (the default): tailnet only, the rule of the camera view.
    if ctx.class == PathClass::Funnel && !runtime.funnel {
        return Err(Response::json(403, "locate_tailnet_only"));
    }
    let rp_id = shared.state.config.auth.rp_id.as_deref();
    let csrf_host = rp_id.unwrap_or(ctx.normalized_host.as_str());
    if let Err(err) = check_auth_csrf(ctx.head(), csrf_host, action) {
        debug!(%err, "locate refused");
        return Err(Response::json(403, "forbidden"));
    }
    if rp_id.is_none() {
        return Err(Response::json(403, "passkeys_not_configured"));
    }
    Ok(runtime)
}

/// `POST /api/auth/locate/options`: CSRF (Origin required), `rp_id` and host, the request gate
/// pre-check, then a `Locate` challenge on the unlock limiter key (shared lockout).
pub(super) async fn locate_options<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
) -> Response {
    let runtime = match gate_csrf(shared, ctx, ACTION_LOCATE_OPTIONS) {
        Ok(runtime) => runtime,
        Err(response) => return response,
    };
    if let Err(response) = rp_host_gate(shared, ctx) {
        return response;
    }
    if let Err(response) = runtime.precheck() {
        return response;
    }
    shared
        .issue_options(
            ctx.unlock_key(),
            ctx.class,
            ChallengePurpose::Locate,
            ctx.unlock_binding(),
            OptionsCredentials::Registered,
        )
        .await
}

/// `POST /api/locate`: see the module documentation for the gate order.
pub(super) async fn locate<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
    stream: &mut UnixStream,
    permits: &mut ClassPermits,
) -> Option<Response> {
    let runtime = match gate_csrf(shared, ctx, ACTION_LOCATE) {
        Ok(runtime) => runtime,
        Err(response) => return Some(response),
    };
    if !ctx.parsed.has_body() {
        debug!("locate refused: no passkey assertion");
        return Some(Response::json(403, "passkey_required"));
    }
    if let Err(response) = rp_host_gate(shared, ctx) {
        return Some(response);
    }
    let key = ctx.unlock_key();
    if shared.auth.lock().await.locked_out(key, Instant::now()) {
        return Some(runtime.refused(LocateOutcome::Refused, Response::json(429, "rate_limited")));
    }
    if let Err(response) = runtime.precheck() {
        return Some(response);
    }
    let body = match read_request_body(stream, ctx).await {
        BodyOutcome::Body(body) => body,
        BodyOutcome::Refuse(response, counted) => {
            if counted {
                shared.fail(key).await;
            }
            return Some(runtime.refused(LocateOutcome::Refused, response));
        }
        BodyOutcome::Close => return None,
    };
    let Ok(assertion) = decode_assertion(&body) else {
        drop(body);
        shared.fail(key).await;
        return Some(runtime.refused(LocateOutcome::Refused, Response::json(400, "bad_request")));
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
            ChallengePurpose::Locate,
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
            debug!("locate refused: passkey assertion rejected");
            return Some(runtime.refused(
                LocateOutcome::Refused,
                Response::json(403, "passkey_rejected"),
            ));
        }
        Err(AssertionFailure::Store(err)) => return Some(store_error_response(err)),
    };
    if let Err(err) = shared.persist_counter(&verified).await {
        return Some(store_error_response(err));
    }
    permits.body_read = None;
    // The gate again, now that the passkey is spent: a concurrent request may have started.
    let in_flight = match runtime.gate.begin(Instant::now()) {
        Ok(in_flight) => in_flight,
        Err(refusal) => {
            return Some(runtime.refused(
                LocateOutcome::from(refusal),
                Response::json(refusal.status(), refusal.word()),
            ));
        }
    };
    let result = locate_within(
        runtime.source.as_ref(),
        Duration::from_millis(LOCATE_DEADLINE_MS),
    )
    .await;
    drop(in_flight);
    audit::locate_request(LocateOutcome::of(&result));
    Some(match result {
        Ok(fix) => Response {
            status: 200,
            content_type: "application/json",
            body: fix.response_body(),
            extra_headers: Vec::new(),
        },
        Err(error) => Response::json(error.status(), error.word()),
    })
}
