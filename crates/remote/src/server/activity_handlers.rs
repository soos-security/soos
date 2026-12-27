//! Readings and route of the lock and unlock history (GitHub #921, spec
//! `AI/architect_spec_phone_activity.md` section 6).
//!
//! A child of `server`, because a reading of logind belongs to the shared state. The route needs a
//! web session on both paths and never extends it. Nothing here writes a log or an audit line: a
//! line with a time would copy the history to the journal.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tokio::time::timeout;

use super::{json_value, RequestContext, Shared};
use crate::http::Response;
use crate::logind::SessionSource;
use crate::session::select_session;
use crate::unlock_history::{disabled_view, HistoryRuntime, Questions};

/// Longest wait of a request: for the reading in progress, then for its own.
const REQUEST_DEADLINE_MS: u64 = 2_500;

/// One reading and the question it may lead to. `None` when it failed: an old history is not an
/// answer.
async fn read<S: SessionSource>(
    shared: &Shared<S>,
    history: &HistoryRuntime,
    questions: &mut Questions,
) -> Option<Value> {
    let sessions = shared.fresh_read().await.1.ok()?;
    let at = history.observe(select_session(&sessions, shared.uid()))?;
    history.ask(questions).await;
    history.view(at)
}

/// The task of the history: reads, probes the daemon when it is time to, waits. Never returns.
pub(super) async fn run_history<S: SessionSource>(
    shared: Arc<Shared<S>>,
    history: Arc<HistoryRuntime>,
) {
    loop {
        {
            let mut questions = history.turn().await;
            read(&shared, &history, &mut questions).await;
            history.probe(&mut questions).await;
        }
        history.pause().await;
    }
}

/// `GET|HEAD /api/activity`.
pub(super) async fn activity<S: SessionSource>(
    shared: &Shared<S>,
    ctx: &RequestContext,
) -> Response {
    // Without `rp_id` the dispatcher asks for no session on the tailnet: nobody can sign in.
    if shared.rp.is_none() {
        return Response::json(403, "passkeys_not_configured");
    }
    // The dispatcher already refused this case. Checked again: it is the one read that says when
    // a person was in front of the PC.
    if ctx.web_session().is_none() {
        return Response::json(403, "login_required");
    }
    let Some(history) = shared.history.as_ref() else {
        return json_value(200, &disabled_view());
    };
    let answer = async {
        let mut questions = history.turn().await;
        read(shared, history, &mut questions).await
    };
    match timeout(Duration::from_millis(REQUEST_DEADLINE_MS), answer).await {
        Ok(Some(view)) => json_value(200, &view),
        Ok(None) | Err(_) => Response::json(503, "unavailable"),
    }
}
