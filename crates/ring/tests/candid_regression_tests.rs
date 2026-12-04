//! Regression tests of the three MINOR defects of the Phase 5 candid review (GitHub #678, spec
//! section 20.6): an abandoned queued start, concurrent idle probes, and the backend of a
//! leftover restore record.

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
    bluetooth, build, dir_uid, hdmi, internal, original, private_tempdir, req, wait_until,
    Recorder, INTERNAL_NAME,
};
use soos_ring::mock::{Call, MockSink, Op};
use soos_ring::{
    Backend, Level, ManualClock, RestoreFile, RestoreRecord, RingControl, RingPhase,
    RingSupervisor, SinkId, OUTPUT_PROBE_CACHE_MS,
};

/// Parks the supervisor thread inside `op` until the returned sender fires or is dropped.
fn park(handle: &soos_ring::mock::MockHandle, op: Op) -> (mpsc::Receiver<()>, mpsc::Sender<()>) {
    let (in_tx, in_rx) = mpsc::channel();
    let (go_tx, go_rx) = mpsc::channel::<()>();
    let go_rx = Mutex::new(go_rx);
    handle.set_hook(op, move || {
        let _ = in_tx.send(());
        let _ = go_rx.lock().unwrap().recv_timeout(Duration::from_secs(30));
    });
    (in_rx, go_tx)
}

fn mutations(calls: &[Call]) -> Vec<&Call> {
    calls
        .iter()
        .filter(|c| {
            matches!(
                c,
                Call::Snapshot(_)
                    | Call::ForceLevel(..)
                    | Call::StartPlayback(_)
                    | Call::Restore { .. }
            )
        })
        .collect()
}

/// Candid defect 1: a `Start` still queued when its caller gave up (the supervisor was busy for
/// longer than the start deadline) must never ring later, with no watcher, no cap entry and no
/// audit line behind it. The caller's wait is real time (the supervisor is a thread), so this
/// test takes about as long as the start deadline.
#[test]
fn test_rng_abandoned_queued_start_never_rings() {
    let rig = build(bluetooth(), vec![bluetooth(), internal(), hdmi()]);
    let (in_hook, release) = park(&rig.handle, Op::ListSinks);

    // A probe keeps the supervisor busy.
    let probing = {
        let sup = Arc::clone(&rig.sup);
        std::thread::spawn(move || sup.current_output())
    };
    in_hook.recv_timeout(Duration::from_secs(10)).unwrap();

    // The start queues behind it and its caller gives up.
    let starter = {
        let sup = Arc::clone(&rig.sup);
        std::thread::spawn(move || sup.start(req(100, 30)))
    };
    let answer = starter.join().unwrap();
    assert!(
        answer.is_err(),
        "the caller got the timeout error: {answer:?}"
    );
    let _ = probing.join().unwrap();

    // The supervisor is free again.
    drop(release);
    // A stale cache makes this probe queue behind the abandoned start, so its answer proves
    // the start was dequeued.
    rig.clock
        .advance(Duration::from_millis(OUTPUT_PROBE_CACHE_MS));
    let sup = Arc::clone(&rig.sup);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(sup.current_output());
    });
    rx.recv_timeout(Duration::from_secs(10))
        .expect("the supervisor answers again")
        .unwrap();

    let calls = rig.calls();
    assert!(
        mutations(&calls).is_empty(),
        "an abandoned start must not touch the audio server: {calls:?}"
    );
    assert_eq!(rig.sup.phase(), RingPhase::Idle);
    assert!(!rig.restore.path().exists(), "no restore record is written");
    assert!(!rig.handle.playback_alive());
    assert_eq!(rig.handle.playback_starts(), 0);
}

/// Candid defect 2: probes past the cache age that pile up behind a probe in flight run the
/// tools once between them (the first fills the cache), never once each.
#[test]
fn test_rng_concurrent_probes_run_the_tools_at_most_once() {
    let rig = build(bluetooth(), vec![bluetooth(), internal(), hdmi()]);
    let (in_hook, release) = park(&rig.handle, Op::ListSinks);
    let mut callers = Vec::new();
    let first = {
        let sup = Arc::clone(&rig.sup);
        std::thread::spawn(move || sup.current_output())
    };
    callers.push(first);
    in_hook.recv_timeout(Duration::from_secs(10)).unwrap();
    for _ in 0..4 {
        let sup = Arc::clone(&rig.sup);
        callers.push(std::thread::spawn(move || sup.current_output()));
    }
    // Let the four callers queue their probes behind the one in flight (microseconds of work;
    // the callers wait up to OUTPUT_PROBE_DEADLINE_MS).
    std::thread::sleep(Duration::from_millis(300));
    drop(release);
    for caller in callers {
        let answer = caller.join().unwrap();
        assert!(answer.is_ok(), "{answer:?}");
    }
    let lists = |calls: &[Call]| {
        calls
            .iter()
            .filter(|c| matches!(c, Call::ListSinks))
            .count()
    };
    let defaults = |calls: &[Call]| {
        calls
            .iter()
            .filter(|c| matches!(c, Call::DefaultSink))
            .count()
    };
    let calls = rig.calls();
    assert_eq!(
        lists(&calls),
        1,
        "five concurrent probes, one tool run: {calls:?}"
    );
    assert_eq!(defaults(&calls), 1, "{calls:?}");

    // A probe dequeued after a fresh cache fill does not run the tools again.
    let sup = Arc::clone(&rig.sup);
    let again = sup.current_output().unwrap();
    assert!(again.is_some());
    assert_eq!(lists(&rig.calls()), 1);
}

/// Candid defect 3: a leftover record written by the Pulse family is adopted and restored
/// through its own backend (`prefer_backend` before `resolve`), not discarded because the sink
/// resolved through the wrong family.
#[test]
fn test_rng_leftover_record_is_restored_through_its_own_backend() {
    let dir = private_tempdir();
    let restore = RestoreFile::in_dir(dir.path().to_path_buf(), dir_uid(dir.path()));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let record = RestoreRecord {
        backend: Backend::Pulse,
        sink_name: SinkId::new(INTERNAL_NAME).unwrap(),
        level: Level::Uniform { milli: 780 },
        muted: false,
        saved_unix_s: now,
    };
    restore.persist(&record).unwrap();

    let (sink, handle) = MockSink::new(internal(), vec![internal()], original());
    handle.require_backend_for_resolve(Backend::Pulse);
    let clock = ManualClock::new();
    let sup = RingSupervisor::spawn_with_clock(
        sink,
        Box::new(Recorder::default()),
        restore.clone(),
        clock,
    );
    // The first start retries the owed restore before it changes anything.
    let started = sup.start(req(100, 30));
    assert!(started.is_ok(), "{started:?}");
    let calls = handle.calls();
    let first_restore = calls
        .iter()
        .find_map(|c| match c {
            Call::Restore { sink, level, muted } => Some((sink.clone(), level.clone(), *muted)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("the leftover record was discarded, not restored: {calls:?}"));
    assert_eq!(
        first_restore,
        (
            INTERNAL_NAME.to_string(),
            Level::Uniform { milli: 780 },
            false
        ),
        "the record's own level is written back"
    );
    let restore_at = calls
        .iter()
        .position(|c| matches!(c, Call::Restore { .. }))
        .unwrap();
    let force_at = calls
        .iter()
        .position(|c| matches!(c, Call::ForceLevel(..)))
        .unwrap();
    assert!(
        restore_at < force_at,
        "restored before the new ring forces the level: {calls:?}"
    );
    assert_eq!(handle.preferred_backend(), Some(Backend::Pulse));
    wait_until("ring stays up", || sup.phase() != RingPhase::Idle);
}
