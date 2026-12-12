//! The supervisor thread: restore guarantee, deadline, abort lifecycle, output choice (spec
//! sections 3.5, 5, 12; matrix RNG2, RNG12, RNG15; invariants RNG-S1, RNG-S2, RNG-F7, RNG-F8,
//! RNG-F10, RNG-F11). Every test runs on a `ManualClock` and the mock sink: no real waiting.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{
    bluetooth, build, hdmi, internal, original, req, rig, rig_bluetooth, wait_until, Rig,
    BLUETOOTH_NAME, INTERNAL_NAME,
};
use soos_ring::mock::{Call, Op};
use soos_ring::{
    AudioError, EndReason, Level, RingControl, RingError, RingOutput, RingPhase, RingStarted,
    PLAYBACK_RESTARTS, REASSERT_INTERVAL_MS,
};

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn is_ringing(p: RingPhase) -> bool {
    matches!(p, RingPhase::Ringing { .. })
}

fn restore_pos(calls: &[Call]) -> Option<usize> {
    calls.iter().position(|c| matches!(c, Call::Restore { .. }))
}

fn stopped_pos(calls: &[Call]) -> Option<usize> {
    calls
        .iter()
        .position(|c| matches!(c, Call::PlaybackStopped(_)))
}

/// Asserts the central invariant after a ring ended: previous level and mute back, silence
/// first, record deleted, the end recorded.
fn assert_restored(rig: &Rig, label: &str) {
    assert_restored_with(rig, label, true);
}

fn assert_restored_with(rig: &Rig, label: &str, playback_started: bool) {
    let calls = rig.calls();
    assert_eq!(
        rig.level(INTERNAL_NAME),
        original(),
        "{label}: level and mute restored"
    );
    assert!(!rig.handle.playback_alive(), "{label}: playback stopped");
    assert!(
        !rig.restore.path().exists(),
        "{label}: restore record deleted"
    );
    assert_eq!(rig.sup.phase(), RingPhase::Idle, "{label}");
    assert!(
        rig.sup.since_last_end().is_some(),
        "{label}: the end is recorded"
    );
    let (stop, restore) = (stopped_pos(&calls), restore_pos(&calls));
    assert!(restore.is_some(), "{label}: {calls:?}");
    if playback_started {
        assert!(stop.is_some(), "{label}: {calls:?}");
        assert!(
            stop < restore,
            "{label}: silence precedes the volume restore: {calls:?}"
        );
    }
}

fn kill_until_playback_failed(rig: &Rig) {
    for i in 0..=PLAYBACK_RESTARTS {
        rig.handle.kill_playback();
        rig.clock
            .advance(Duration::from_millis(REASSERT_INTERVAL_MS));
        if i < PLAYBACK_RESTARTS {
            wait_until("playback restarted", || {
                rig.handle.playback_starts() == i + 2 && rig.handle.playback_alive()
            });
        }
    }
}

// ---- start --------------------------------------------------------------------------------

#[test]
fn test_rng_start_reports_output_volume_duration_and_forces_the_level() {
    let rig = rig();
    assert_eq!(rig.sup.since_last_end(), None);
    assert_eq!(rig.sup.phase(), RingPhase::Idle);
    let started = rig.sup.start(req(80, 30));
    assert_eq!(
        started,
        Ok(RingStarted {
            output: RingOutput::DefaultOutput,
            volume_percent: 80,
            duration: secs(30)
        })
    );
    assert!(is_ringing(rig.sup.phase()));
    assert_eq!(
        rig.level(INTERNAL_NAME),
        (Level::Uniform { milli: 800 }, false),
        "forced and unmuted"
    );
    assert!(rig.handle.playback_alive());
    assert!(
        rig.restore.path().exists(),
        "the record exists while ringing"
    );
}

#[test]
fn test_rng_observer_sees_the_phase_sequence() {
    let rig = rig();
    rig.start_ok(100, 30);
    rig.sup.stop(EndReason::Stopped);
    rig.wait_idle();
    wait_until("observer saw Idle", || {
        rig.phases.0.lock().unwrap().last() == Some(&RingPhase::Idle)
    });
    let seen = rig.phases.0.lock().unwrap().clone();
    let names: Vec<&str> = seen
        .iter()
        .map(|p| match p {
            RingPhase::Idle => "idle",
            RingPhase::Starting => "starting",
            RingPhase::Ringing { .. } => "ringing",
            RingPhase::Stopping(EndReason::Stopped) => "stopping",
            RingPhase::Stopping(_) => "stopping-other",
        })
        .collect();
    assert_eq!(
        names,
        ["starting", "ringing", "stopping", "idle"],
        "{seen:?}"
    );
}

#[test]
fn test_rng_start_while_ringing_is_already_ringing() {
    let rig = rig();
    rig.start_ok(100, 30);
    let snapshots = || {
        rig.calls()
            .iter()
            .filter(|c| matches!(c, Call::Snapshot(_)))
            .count()
    };
    assert_eq!(snapshots(), 1);
    assert_eq!(rig.sup.start(req(50, 10)), Err(RingError::AlreadyRinging));
    assert_eq!(
        snapshots(),
        1,
        "a refused start must not take a second snapshot (it would remember the loud state)"
    );
    assert_eq!(rig.level(INTERNAL_NAME).0, Level::Uniform { milli: 1000 });
}

// ---- restore guarantee (RNG-S1) -----------------------------------------------------------

#[test]
fn test_rng_restore_on_every_end_reason() {
    let reasons = [
        EndReason::Stopped,
        EndReason::TimedOut,
        EndReason::Unlocked,
        EndReason::KillSwitch,
        EndReason::SessionRevoked,
        EndReason::SessionGone,
        EndReason::PlaybackFailed,
        EndReason::StartFailed,
        EndReason::Shutdown,
    ];
    for reason in reasons {
        let rig = rig();
        match reason {
            EndReason::StartFailed => {
                rig.handle
                    .fail_always(Op::StartPlayback, AudioError::Exit(1));
                assert_eq!(rig.sup.start(req(100, 120)), Err(RingError::StartFailed));
            }
            _ => rig.start_ok(100, 120),
        }
        match reason {
            EndReason::TimedOut => rig.clock.advance(secs(120)),
            EndReason::Shutdown => assert!(
                rig.sup.shutdown(secs(4)),
                "shutdown reports idle and restored"
            ),
            EndReason::PlaybackFailed => kill_until_playback_failed(&rig),
            EndReason::StartFailed => {}
            other => rig.sup.stop(other),
        }
        rig.wait_idle();
        assert_restored_with(
            &rig,
            &format!("{reason:?}"),
            reason != EndReason::StartFailed,
        );
        let seen = rig.phases.0.lock().unwrap().clone();
        if !matches!(reason, EndReason::StartFailed | EndReason::Shutdown) {
            assert!(
                seen.contains(&RingPhase::Stopping(reason)),
                "{reason:?}: {seen:?}"
            );
        }
    }
}

#[test]
fn test_rng_restore_when_start_fails_after_force() {
    let rig = rig();
    rig.handle.fail_always(Op::StartPlayback, AudioError::Spawn);
    assert_eq!(rig.sup.start(req(100, 30)), Err(RingError::StartFailed));
    rig.wait_idle();
    assert_eq!(
        rig.level(INTERNAL_NAME),
        original(),
        "the volume forced before the failure is restored"
    );
    assert!(!rig.restore.path().exists());
    let calls = rig.calls();
    assert!(
        calls.iter().any(|c| matches!(c, Call::ForceLevel(..))),
        "force had happened: {calls:?}"
    );
    assert!(restore_pos(&calls).is_some());
}

#[test]
fn test_rng_restore_on_supervisor_drop() {
    let rig = rig();
    rig.start_ok(100, 120);
    let common::Rig {
        sup, handle, dir, ..
    } = rig;
    drop(sup);
    assert_eq!(
        handle.level_of(INTERNAL_NAME).unwrap(),
        original(),
        "dropping the handle restores"
    );
    assert!(!handle.playback_alive());
    drop(dir);
}

#[test]
fn test_rng_restore_when_sink_call_panics() {
    let rig = rig();
    rig.start_ok(100, 120);
    rig.handle.panic_on(Op::ReadLevel);
    rig.clock
        .advance(Duration::from_millis(REASSERT_INTERVAL_MS));
    wait_until("best-effort restore after the panic", || {
        rig.handle.level_of(INTERNAL_NAME).unwrap() == original()
    });
    assert!(
        !rig.handle.playback_alive(),
        "the alarm is silenced when the supervisor unwinds"
    );
}

// ---- deadline (RNG-S2) --------------------------------------------------------------------

#[test]
fn test_rng_duration_enforced_by_supervisor_alone() {
    let rig = rig();
    rig.start_ok(100, 5);
    // No caller tick, no HTTP, no stop: only virtual time passes.
    rig.clock.advance(secs(4));
    assert!(
        is_ringing(rig.sup.phase()),
        "still ringing one second before the deadline"
    );
    rig.clock.advance(secs(1));
    rig.wait_idle();
    assert_restored(&rig, "timeout");
    assert!(rig
        .phases
        .0
        .lock()
        .unwrap()
        .contains(&RingPhase::Stopping(EndReason::TimedOut)));
}

/// The supervisor computes its wait from one `now()` and then starts the wait: a clock move in
/// between (a test thread's `advance`, or a long preemption on a real clock) must never push the
/// wake-up past the tick or the deadline it computed. The `ManualClock` hook makes that window
/// deterministic; before the fix the supervisor re-anchored the wait on the moved clock and never
/// saw the deadline (CI flake of `test_rng_restore_on_every_end_reason`, walkthrough 398).
#[test]
fn test_rng_deadline_seen_when_the_clock_moves_before_the_wait() {
    let rig = rig();
    rig.start_ok(100, 30);
    // The supervisor is blocked in its first ringing wait (until the first re-assert tick).
    wait_until("supervisor waiting", || rig.clock.is_waiting());
    // The tick runs, then the next wait begins after the whole duration went by.
    rig.clock.advance_at_next_wait(secs(30));
    rig.clock
        .advance(Duration::from_millis(REASSERT_INTERVAL_MS));
    rig.wait_idle();
    assert_restored(&rig, "deadline passed before the wait began");
    assert!(rig
        .phases
        .0
        .lock()
        .unwrap()
        .contains(&RingPhase::Stopping(EndReason::TimedOut)));
}

#[test]
fn test_rng_deadline_includes_setup_time() {
    let rig = rig();
    let clock = Arc::clone(&rig.clock);
    // The setup (here: force_level) takes two virtual seconds.
    rig.handle
        .set_hook(Op::ForceLevel, move || clock.advance(secs(2)));
    rig.start_ok(100, 5);
    rig.clock.advance(secs(3));
    rig.wait_idle();
    assert_restored(&rig, "deadline counted from acceptance");
}

#[test]
fn test_rng_since_last_end_set_by_timeout_inside_supervisor() {
    let rig = rig();
    rig.start_ok(100, 5);
    assert_eq!(
        rig.sup.since_last_end(),
        None,
        "no end recorded while ringing"
    );
    rig.clock.advance(secs(5));
    wait_until("end recorded by the supervisor itself", || {
        rig.sup.since_last_end().is_some()
    });
    rig.wait_idle();
    rig.clock.advance(secs(2));
    assert_eq!(
        rig.sup.since_last_end(),
        Some(secs(2)),
        "measured on the supervisor's clock"
    );
}

// ---- output choice (RNG-F10) --------------------------------------------------------------

#[test]
fn test_rng_override_and_restore_target_the_chosen_sink() {
    let rig = rig_bluetooth();
    let started = rig.sup.start(req(100, 30)).unwrap();
    assert_eq!(started.output, RingOutput::InternalSpeaker);
    rig.sup.stop(EndReason::Stopped);
    rig.wait_idle();
    for call in rig.calls() {
        match call {
            Call::Snapshot(n)
            | Call::ForceLevel(n, _)
            | Call::ReadLevel(n)
            | Call::StartPlayback(n)
            | Call::PlaybackStopped(n) => assert_eq!(n, INTERNAL_NAME, "wrong sink in {n}"),
            Call::Restore { sink, .. } => assert_eq!(sink, INTERNAL_NAME),
            Call::DefaultSink | Call::ListSinks | Call::Resolve(_) => {}
        }
    }
    assert_eq!(rig.level(INTERNAL_NAME), original());
}

#[test]
fn test_rng_playback_targets_chosen_sink_not_default() {
    let rig = rig_bluetooth();
    rig.start_ok(100, 30);
    let started: Vec<String> = rig
        .calls()
        .into_iter()
        .filter_map(|c| {
            if let Call::StartPlayback(n) = c {
                Some(n)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(started, vec![INTERNAL_NAME.to_string()]);
}

#[test]
fn test_rng_default_sink_never_modified_by_ring() {
    let rig = rig_bluetooth();
    rig.start_ok(100, 30);
    assert_eq!(
        rig.level(BLUETOOTH_NAME),
        original(),
        "the default sink keeps its level while ringing"
    );
    rig.clock
        .advance(Duration::from_millis(REASSERT_INTERVAL_MS * 3));
    rig.sup.stop(EndReason::Stopped);
    rig.wait_idle();
    assert_eq!(rig.level(BLUETOOTH_NAME), original());
    let touched_default = rig.calls().into_iter().any(|c| match c {
        Call::ForceLevel(n, _) | Call::StartPlayback(n) => n == BLUETOOTH_NAME,
        Call::Restore { sink, .. } => sink == BLUETOOTH_NAME,
        _ => false,
    });
    assert!(!touched_default, "no mutation names the default sink");
}

#[test]
fn test_rng_internal_default_rings_on_the_default_output() {
    let rig = build(internal(), vec![internal(), bluetooth(), hdmi()]);
    assert_eq!(
        rig.sup.start(req(100, 30)).unwrap().output,
        RingOutput::DefaultOutput
    );
}

// ---- abort lifecycle (finding 7, revision 3 B and 4) --------------------------------------

#[test]
fn test_rng_stop_during_starting_aborts_and_restores() {
    let rig = rig();
    let weak = rig.weak();
    rig.handle.set_hook(Op::ForceLevel, move || {
        if let Some(s) = weak.upgrade() {
            s.stop(EndReason::Stopped);
        }
    });
    assert_eq!(rig.sup.start(req(100, 30)), Err(RingError::Aborted));
    rig.wait_idle();
    assert_eq!(rig.level(INTERNAL_NAME), original());
    assert!(!rig.handle.playback_alive());
    assert!(!rig.restore.path().exists());
    assert!(
        rig.sup.since_last_end().is_some(),
        "aborted after the commit point anchors the cooldown"
    );
}

#[test]
fn test_rng_shutdown_during_starting_restores_within_deadline() {
    let rig = rig();
    let weak = rig.weak();
    // Called on the supervisor thread: a zero deadline latches closing and returns at once.
    rig.handle.set_hook(Op::ForceLevel, move || {
        if let Some(s) = weak.upgrade() {
            let _ = s.shutdown(Duration::ZERO);
        }
    });
    assert_eq!(rig.sup.start(req(100, 30)), Err(RingError::Aborted));
    assert!(
        rig.sup.shutdown(secs(4)),
        "idle and restored within the deadline"
    );
    assert_eq!(rig.level(INTERNAL_NAME), original());
    assert!(!rig.restore.path().exists());
}

#[test]
fn test_rng_stop_between_last_check_and_ringing_is_not_lost() {
    // The stop arrives inside start_playback: after the last between-step check, before the
    // transition to Ringing. It must neither be lost nor leave the ring running.
    let rig = rig();
    let weak = rig.weak();
    rig.handle.set_hook(Op::StartPlayback, move || {
        if let Some(s) = weak.upgrade() {
            s.stop(EndReason::Stopped);
        }
    });
    assert_eq!(rig.sup.start(req(100, 30)), Err(RingError::Aborted));
    rig.wait_idle();
    assert_eq!(rig.level(INTERNAL_NAME), original());
    assert!(
        !rig.handle.playback_alive(),
        "the playback that had just started is stopped"
    );
    assert_restored(&rig, "boundary stop");
    assert!(rig
        .phases
        .0
        .lock()
        .unwrap()
        .contains(&RingPhase::Stopping(EndReason::Stopped)));
}

#[test]
fn test_rng_stop_while_idle_does_not_abort_the_next_start() {
    let rig = rig();
    rig.sup.stop(EndReason::Stopped);
    rig.sup.stop(EndReason::Unlocked);
    assert_eq!(rig.sup.phase(), RingPhase::Idle);
    assert!(
        rig.calls().is_empty(),
        "a stop on an idle PC touches no sink"
    );
    assert!(
        rig.sup.start(req(100, 30)).is_ok(),
        "a late Stop press must not poison the next start"
    );
    assert!(is_ringing(rig.sup.phase()));
}

#[test]
fn test_rng_stop_after_a_completed_ring_does_not_abort_the_next_start() {
    let rig = rig();
    rig.start_ok(100, 30);
    rig.sup.stop(EndReason::Stopped);
    rig.wait_idle();
    rig.sup.stop(EndReason::Stopped);
    rig.sup.stop(EndReason::KillSwitch);
    assert!(rig.sup.start(req(100, 30)).is_ok());
    assert!(is_ringing(rig.sup.phase()));
}

#[test]
fn test_rng_stop_while_ringing_does_not_abort_the_next_start() {
    let rig = rig();
    rig.start_ok(100, 30);
    rig.sup.stop(EndReason::Stopped);
    rig.sup.stop(EndReason::Stopped);
    rig.wait_idle();
    rig.clock.advance(secs(1));
    assert!(
        rig.sup.start(req(60, 30)).is_ok(),
        "the abort flag is cleared when a start is dequeued"
    );
    assert!(is_ringing(rig.sup.phase()));
}

#[test]
fn test_rng_stop_during_starting_aborts() {
    let rig = rig();
    let weak = rig.weak();
    rig.handle.set_hook(Op::Snapshot, move || {
        if let Some(s) = weak.upgrade() {
            s.stop(EndReason::Stopped);
        }
    });
    assert_eq!(rig.sup.start(req(100, 30)), Err(RingError::Aborted));
    assert!(
        !rig.calls()
            .iter()
            .any(|c| matches!(c, Call::ForceLevel(..) | Call::StartPlayback(_))),
        "an abort at a check point stops the setup: nothing is forced after it"
    );
}

#[test]
fn test_rng_closing_is_never_cleared() {
    let rig = rig();
    assert!(rig.sup.shutdown(secs(4)));
    assert_eq!(rig.sup.start(req(100, 30)), Err(RingError::SupervisorGone));
    rig.clock.advance(secs(10));
    assert_eq!(
        rig.sup.start(req(100, 30)),
        Err(RingError::SupervisorGone),
        "closing stays latched"
    );
    assert!(rig
        .calls()
        .iter()
        .all(|c| !matches!(c, Call::ForceLevel(..))));
}

#[test]
fn test_rng_aborted_after_commit_anchors_since_last_end() {
    let rig = rig();
    let weak = rig.weak();
    rig.handle.set_hook(Op::ForceLevel, move || {
        if let Some(s) = weak.upgrade() {
            s.stop(EndReason::Stopped);
        }
    });
    assert_eq!(rig.sup.start(req(100, 30)), Err(RingError::Aborted));
    rig.wait_idle();
    rig.clock.advance(secs(3));
    assert_eq!(rig.sup.since_last_end(), Some(secs(3)));
}

#[test]
fn test_rng_aborted_before_commit_does_not_anchor() {
    let rig = rig();
    let weak = rig.weak();
    // Snapshot is before the persist, which is the commit point.
    rig.handle.set_hook(Op::DefaultSink, move || {
        if let Some(s) = weak.upgrade() {
            s.stop(EndReason::Stopped);
        }
    });
    assert_eq!(rig.sup.start(req(100, 30)), Err(RingError::Aborted));
    rig.wait_idle();
    assert_eq!(
        rig.sup.since_last_end(),
        None,
        "no record was persisted, no end is recorded"
    );
    assert!(!rig.restore.path().exists());
    assert!(rig
        .calls()
        .iter()
        .all(|c| !matches!(c, Call::ForceLevel(..) | Call::Restore { .. })));
}

#[test]
fn test_rng_pre_commit_refusal_does_not_anchor() {
    for (label, op, err) in [
        ("no default sink", Op::DefaultSink, AudioError::Gone),
        ("no tool", Op::DefaultSink, AudioError::NotFound),
        ("server unavailable", Op::DefaultSink, AudioError::Timeout),
        ("snapshot fails", Op::Snapshot, AudioError::BadOutput),
    ] {
        let rig = rig();
        rig.handle.fail_always(op, err);
        let result = rig.sup.start(req(100, 30));
        assert!(
            matches!(
                result,
                Err(RingError::NoAudioTool
                    | RingError::NoDefaultSink
                    | RingError::AudioUnavailable)
            ),
            "{label}: {result:?}"
        );
        rig.wait_idle();
        assert_eq!(
            rig.sup.since_last_end(),
            None,
            "{label}: nothing was persisted, nothing anchors"
        );
        assert!(!rig.restore.path().exists(), "{label}");
        assert!(
            rig.calls()
                .iter()
                .all(|c| !matches!(c, Call::ForceLevel(..))),
            "{label}"
        );
    }
}

#[test]
fn test_rng_start_failed_after_force_restores_and_reports() {
    let rig = rig();
    rig.handle
        .fail_always(Op::StartPlayback, AudioError::Exit(1));
    assert_eq!(rig.sup.start(req(100, 30)), Err(RingError::StartFailed));
    rig.wait_idle();
    assert_eq!(rig.level(INTERNAL_NAME), original());
    assert!(!rig.restore.path().exists());
    rig.clock.advance(secs(4));
    assert_eq!(
        rig.sup.since_last_end(),
        Some(secs(4)),
        "StartFailed after the commit point anchors the cooldown"
    );
    // A failure of force_level itself is also a StartFailed: the volume may have changed.
    let rig = self::rig();
    rig.handle.fail_always(Op::ForceLevel, AudioError::Exit(1));
    assert_eq!(rig.sup.start(req(100, 30)), Err(RingError::StartFailed));
    rig.wait_idle();
    assert_eq!(rig.level(INTERNAL_NAME), original());
}

// ---- Busy while starting, output probe ----------------------------------------------------

/// Runs `f` on a thread and fails (instead of hanging) when it does not finish.
fn within<T: Send + 'static>(what: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(Duration::from_secs(10))
        .unwrap_or_else(|_| panic!("{what} blocked"))
}

/// Parks the supervisor inside `force_level` until the returned sender fires.
fn park_in_force_level(rig: &Rig) -> (mpsc::Receiver<()>, mpsc::Sender<()>) {
    let (in_tx, in_rx) = mpsc::channel();
    let (go_tx, go_rx) = mpsc::channel::<()>();
    let go_rx = Mutex::new(go_rx);
    rig.handle.set_hook(Op::ForceLevel, move || {
        let _ = in_tx.send(());
        let _ = go_rx.lock().unwrap().recv_timeout(Duration::from_secs(10));
    });
    (in_rx, go_tx)
}

#[test]
fn test_rng_start_while_starting_is_busy() {
    let rig = rig();
    let (in_hook, release) = park_in_force_level(&rig);
    let sup = Arc::clone(&rig.sup);
    let first = std::thread::spawn(move || sup.start(req(100, 30)));
    in_hook.recv_timeout(Duration::from_secs(10)).unwrap();
    let sup = Arc::clone(&rig.sup);
    let second = within("a start during Starting", move || sup.start(req(50, 10)));
    assert_eq!(second, Err(RingError::Busy));
    release.send(()).unwrap();
    assert!(first.join().unwrap().is_ok());
}

#[test]
fn test_rng_current_output_does_not_block_while_starting() {
    let rig = rig_bluetooth();
    let (in_hook, release) = park_in_force_level(&rig);
    let sup = Arc::clone(&rig.sup);
    let first = std::thread::spawn(move || sup.start(req(100, 30)));
    in_hook.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(rig.sup.phase(), RingPhase::Starting);
    let sup = Arc::clone(&rig.sup);
    let out = within("current_output during Starting", move || {
        sup.current_output()
    });
    assert_eq!(
        out,
        Ok(None),
        "while Starting the probe answers at once with nothing"
    );
    release.send(()).unwrap();
    assert!(first.join().unwrap().is_ok());
}

#[test]
fn test_rng_current_output_idle_ringing_and_cache() {
    let rig = rig_bluetooth();
    let list_calls = |rig: &Rig| {
        rig.calls()
            .iter()
            .filter(|c| matches!(c, Call::ListSinks))
            .count()
    };
    assert_eq!(
        rig.sup.current_output(),
        Ok(Some(RingOutput::InternalSpeaker))
    );
    assert_eq!(list_calls(&rig), 1);
    assert_eq!(
        rig.sup.current_output(),
        Ok(Some(RingOutput::InternalSpeaker))
    );
    assert_eq!(
        list_calls(&rig),
        1,
        "a second probe inside OUTPUT_PROBE_CACHE_MS is served from the cache"
    );
    rig.clock
        .advance(Duration::from_millis(soos_ring::OUTPUT_PROBE_CACHE_MS));
    assert_eq!(
        rig.sup.current_output(),
        Ok(Some(RingOutput::InternalSpeaker))
    );
    assert_eq!(
        list_calls(&rig),
        2,
        "the cache expires after OUTPUT_PROBE_CACHE_MS"
    );
    rig.start_ok(100, 30);
    assert_eq!(
        rig.sup.current_output(),
        Ok(Some(RingOutput::InternalSpeaker)),
        "the output in use while ringing"
    );
    let idle_default = build(internal(), vec![internal(), bluetooth()]);
    assert_eq!(
        idle_default.sup.current_output(),
        Ok(Some(RingOutput::DefaultOutput))
    );
}

// ---- playback and re-assert (RNG-F7, RNG-F8) ----------------------------------------------

#[test]
fn test_rng_playback_restart_then_fail() {
    let rig = rig();
    rig.start_ok(100, 120);
    kill_until_playback_failed(&rig);
    rig.wait_idle();
    assert_eq!(
        rig.handle.playback_starts(),
        1 + PLAYBACK_RESTARTS,
        "restarted PLAYBACK_RESTARTS times"
    );
    assert!(rig
        .phases
        .0
        .lock()
        .unwrap()
        .contains(&RingPhase::Stopping(EndReason::PlaybackFailed)));
    assert_restored(&rig, "playback failed");
}

#[test]
fn test_rng_playback_restart_keeps_ringing_when_one_death_is_followed_by_success() {
    let rig = rig();
    rig.start_ok(100, 120);
    rig.handle.kill_playback();
    rig.clock
        .advance(Duration::from_millis(REASSERT_INTERVAL_MS));
    wait_until("one restart", || {
        rig.handle.playback_starts() == 2 && rig.handle.playback_alive()
    });
    assert!(
        is_ringing(rig.sup.phase()),
        "a single child death is not the end of the ring"
    );
}

#[test]
fn test_rng_reassert_corrects_tampering() {
    let rig = rig();
    rig.start_ok(100, 120);
    // Somebody lowers the volume and mutes behind the ring's back.
    rig.handle
        .set_level(INTERNAL_NAME, Level::Uniform { milli: 100 }, true);
    rig.clock
        .advance(Duration::from_millis(REASSERT_INTERVAL_MS));
    wait_until("level forced again", || {
        rig.handle.level_of(INTERNAL_NAME).unwrap() == (Level::Uniform { milli: 1000 }, false)
    });
    assert!(is_ringing(rig.sup.phase()));
    // The snapshot taken at the start is not replaced by the tampered state.
    rig.sup.stop(EndReason::Stopped);
    rig.wait_idle();
    assert_eq!(rig.level(INTERNAL_NAME), original());
}

#[test]
fn test_rng_reassert_failure_is_not_fatal() {
    let rig = rig();
    rig.start_ok(100, 120);
    rig.handle
        .set_level(INTERNAL_NAME, Level::Uniform { milli: 100 }, true);
    rig.handle.fail_always(Op::ForceLevel, AudioError::Exit(1));
    rig.clock
        .advance(Duration::from_millis(REASSERT_INTERVAL_MS));
    wait_until("the re-assert was attempted", || {
        rig.calls()
            .iter()
            .filter(|c| matches!(c, Call::ForceLevel(..)))
            .count()
            >= 2
    });
    assert!(
        is_ringing(rig.sup.phase()),
        "a failed re-assert is counted, not fatal"
    );
}

#[test]
fn test_rng_reassert_does_nothing_when_the_level_is_intact() {
    let rig = rig();
    rig.start_ok(100, 120);
    rig.clock
        .advance(Duration::from_millis(REASSERT_INTERVAL_MS * 2));
    wait_until("two read-backs", || {
        rig.calls()
            .iter()
            .filter(|c| matches!(c, Call::ReadLevel(_)))
            .count()
            >= 2
    });
    let forces = rig
        .calls()
        .iter()
        .filter(|c| matches!(c, Call::ForceLevel(..)))
        .count();
    assert_eq!(forces, 1, "an intact level is not forced again");
}

#[test]
fn test_rng_ring_end_reason_variants_are_distinct() {
    // Guards the nine reasons the restore table enumerates.
    let all = [
        EndReason::Stopped,
        EndReason::TimedOut,
        EndReason::Unlocked,
        EndReason::KillSwitch,
        EndReason::SessionRevoked,
        EndReason::SessionGone,
        EndReason::PlaybackFailed,
        EndReason::StartFailed,
        EndReason::Shutdown,
    ];
    for (i, a) in all.iter().enumerate() {
        for b in &all[i + 1..] {
            assert_ne!(a, b);
        }
    }
}

/// T-5 (constraints 2 to 4): after the supervisor thread died on a panic, the phase is `Idle`
/// (never `Ringing`), a start answers `SupervisorGone` within a bound, and `stop`, `shutdown` and
/// `Drop` neither panic nor hang.
#[test]
fn test_rng_after_a_supervisor_panic_everything_stays_safe() {
    let rig = rig();
    rig.start_ok(100, 120);
    rig.handle.panic_on(Op::ReadLevel);
    rig.clock
        .advance(Duration::from_millis(REASSERT_INTERVAL_MS));
    wait_until("restore after the panic", || {
        rig.handle.level_of(INTERNAL_NAME).unwrap() == original()
    });
    wait_until("phase Idle after the panic", || {
        rig.sup.phase() == RingPhase::Idle
    });
    let sup = Arc::clone(&rig.sup);
    let r = within("a start after the panic", move || sup.start(req(100, 30)));
    assert_eq!(r, Err(RingError::SupervisorGone));
    let sup = Arc::clone(&rig.sup);
    within("stop and shutdown after the panic", move || {
        sup.stop(EndReason::Stopped);
        sup.stop(EndReason::Shutdown);
        let _ = sup.shutdown(Duration::from_millis(200));
        sup.phase()
    });
    assert_eq!(rig.sup.phase(), RingPhase::Idle);
    assert!(!rig.handle.playback_alive());
    let Rig { sup, dir, .. } = rig;
    within("dropping a dead supervisor", move || drop(sup));
    drop(dir);
}

/// T-9 (constraint 7): once a stop or the closing latch is pending, a dead playback is not
/// restarted.
#[test]
fn test_rng_no_playback_restart_once_a_stop_or_closing_is_pending() {
    for closing in [false, true] {
        let rig = rig();
        rig.start_ok(100, 120);
        assert_eq!(rig.handle.playback_starts(), 1);
        rig.handle.kill_playback();
        if closing {
            let _ = rig.sup.shutdown(Duration::ZERO);
        } else {
            rig.sup.stop(EndReason::Stopped);
        }
        rig.clock
            .advance(Duration::from_millis(REASSERT_INTERVAL_MS));
        rig.settle();
        assert_eq!(
            rig.handle.playback_starts(),
            1,
            "closing {closing}: no new start_playback while ending"
        );
        assert_eq!(rig.level(INTERNAL_NAME), original());
    }
}
