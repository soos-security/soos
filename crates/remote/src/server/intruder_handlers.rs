//! The intruder alarm status route and the engine's view of the server (GitHub #743, spec
//! `AI/architect_spec_intruder_alarm.md` §1b.6 and §1b.7).
//!
//! A child of `server`, so it reads the private shared state without growing `server.rs`.
//! `GET|HEAD /api/intruder-alarm` only snapshots the runtime: it never reads the state file,
//! never steps the machine, never touches the ring and never takes `start_lock`. 1b adds no
//! mutating intruder route.

use serde_json::{json, Value};
use soos_intruder::Phase;
use soos_ring::RingPhase;
use tokio::sync::watch;

use super::{json_value, Shared};
use crate::alerts::{AlertsState, LockScreenCoverage};
use crate::http::Response;
use crate::intruder::{IntruderHost, IntruderSnapshot, LockRead};
use crate::logind::SessionSource;
use crate::ring::ceil_secs;
use crate::session::select_session;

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
}

fn document(status: Status) -> Value {
    let state = if !status.armed {
        "disarmed"
    } else {
        match status.phase {
            Phase::Watching => "watching",
            Phase::Triggered => "triggered",
            Phase::Ringing => "ringing",
        }
    };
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
