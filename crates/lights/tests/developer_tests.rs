//! Developer-added tests of the Phase 3 auditor constraints of `soos-lights` (GitHub #743
//! part 3, `AI/auditor_constraints_intruder_alarm_3.md`): C4 (reply matching), C11 (an
//! auto-saving flash mode is held steady), C13 (a stored mode index at or above the mode count
//! is never sent), C14 (a device shuffle mid-flash restores each device to its own snapshot),
//! C19 (a driver still negotiating is awaited, never written over), C25 (a future-dated
//! record is dropped), C26 (a kept record is carried into the next activation) and C27 (a
//! single instance per runtime directory). Additive; the Phase 2 contract is unchanged.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "Developer test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use common::blob;
use common::fake_server::{Behaviour, FakeServer, ID_SETCUSTOMMODE, ID_UPDATELEDS, ID_UPDATEMODE};
use common::fixtures;
use common::{now_unix_ms, of, options, runtime_dir, visible_state, RecLog};
use soos_lights::lifecycle::{activate, recover_once, RecoveryOutcome};
use soos_lights::record::{
    read_record, replay_decision, snapshot, write_record, ReplayDecision, RestoreRecord,
    RECORD_FILE_NAME, RECORD_VERSION, RESTORE_MAX_AGE_S,
};
use soos_lights::sdk::codec::{Controller, MODE_FLAG_AUTOMATIC_SAVE, RED};
use soos_lights::sdk::transport::{Connection, Endpoint, SdkError};
use soos_lights::{Clock, Log, SystemClock};

fn clock() -> Arc<dyn Clock> {
    Arc::new(SystemClock::new())
}

fn alarmed(c: &Controller, direct: usize) -> Controller {
    let mut a = c.clone();
    a.active_mode = direct;
    a.colors = vec![RED; c.colors.len()];
    a
}

fn flashing(server: &FakeServer, device: u32) -> bool {
    server.wait_until(Duration::from_secs(4), |s| {
        s.packets
            .iter()
            .any(|p| p.device == device && matches!(p.id, ID_UPDATELEDS | ID_UPDATEMODE))
    })
}

fn is_change(id: u32) -> bool {
    matches!(id, ID_UPDATEMODE | ID_UPDATELEDS | ID_SETCUSTOMMODE)
}

/// C4: a reply whose packet id is not the request's is a refusal, never a skip; a
/// controller reply for another device index is refused too.
#[test]
fn test_ita37_reply_with_another_id_or_device_is_refused() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut req = [0u8; 20];
        s.read_exact(&mut req).unwrap();
        // A controller-count reply to the protocol request.
        s.write_all(&blob::packet(0, 0, &5u32.to_le_bytes()))
            .unwrap();
        let (mut s, _) = listener.accept().unwrap();
        let mut req = [0u8; 20];
        s.read_exact(&mut req).unwrap();
        s.write_all(&blob::packet(0, 40, &4u32.to_le_bytes()))
            .unwrap();
        let mut name = [0u8; 28];
        s.read_exact(&mut name).unwrap();
        let mut data_req = [0u8; 20];
        s.read_exact(&mut data_req).unwrap();
        // Device 1 asked; the reply claims device 0.
        let body = blob::controller(&fixtures::g502(), 4);
        s.write_all(&blob::packet(0, 1, &body)).unwrap();
        thread::sleep(Duration::from_millis(300));
    });
    let endpoint = Endpoint { port, ipv6: false };
    let mut c = Connection::connect(&endpoint).unwrap();
    assert_eq!(c.negotiate(), Err(SdkError::Unexpected));
    assert!(c.is_broken(), "the stream is discarded after a refusal");
    let mut c = Connection::connect(&endpoint).unwrap();
    assert_eq!(c.negotiate(), Ok(4));
    assert_eq!(c.controller(1, 4).err(), Some(SdkError::Unexpected));
    server.join().unwrap();
}

/// C11: a Static-only device whose mode auto-saves is held steady: one red `UPDATEMODE`
/// during the flash, then nothing until the restore.
#[test]
fn test_ita38_auto_saving_mode_color_device_held_steady() {
    let mut strip = fixtures::static_only();
    strip.modes[fixtures::STATIC_ONLY_STATIC].flags |= MODE_FLAG_AUTOMATIC_SAVE;
    let server = FakeServer::start(vec![strip.clone()]);
    let dir = runtime_dir();
    let log = Arc::new(RecLog::default());
    let a = activate(
        &options(&server, &dir),
        clock(),
        Arc::clone(&log) as Arc<dyn Log>,
    )
    .unwrap();
    assert!(flashing(&server, 0));
    thread::sleep(Duration::from_millis(1600));
    let during = of(&server.packets(), 0, ID_UPDATEMODE);
    assert_eq!(during.len(), 1, "one write at the start only");
    let (index, mode) = during[0].update_mode(4).unwrap();
    assert_eq!(index, fixtures::STATIC_ONLY_STATIC as i32);
    assert!(mode.colors.iter().all(|c| *c == RED));
    let report = a.deactivate();
    assert_eq!(report.failed, 0);
    assert_eq!(visible_state(&server.devices()[0]), visible_state(&strip));
    assert_eq!(
        log.count_containing("held steady"),
        1,
        "one INFO line for the auto-saving device"
    );
}

/// C13: a stored mode index equal to the mode count is never sent (the upstream
/// `SetModeDescription` off-by-one); the device fails and the record is kept.
#[test]
fn test_ita40_replay_never_sends_mode_index_at_mode_count() {
    let original = fixtures::wooting();
    let server = FakeServer::start(vec![alarmed(&original, 0)]);
    let dir = runtime_dir();
    let now = now_unix_ms();
    let mut device = snapshot(&original, 4).unwrap();
    device.mode_index = u32::try_from(original.modes.len()).unwrap();
    let record = RestoreRecord {
        v: RECORD_VERSION,
        written_unix_ms: now,
        port: server.port,
        protocol: 4,
        devices: vec![device],
    };
    write_record(dir.path(), common::uid(), &record).unwrap();
    let log = RecLog::default();
    assert_eq!(
        recover_once(&options(&server, &dir), now, &log),
        RecoveryOutcome::Kept
    );
    assert!(of(&server.packets(), 0, ID_UPDATEMODE).is_empty());
    assert!(read_record(dir.path(), common::uid()).unwrap().is_some());
}

/// C14: the server's devices swap indices mid-flash; each device is restored to its own
/// snapshot, found by identity.
#[test]
fn test_ita40_device_shuffle_mid_flash_restores_each_device_by_identity() {
    let legion = fixtures::legion(4);
    let wooting = fixtures::wooting();
    let server = FakeServer::start(vec![legion.clone(), wooting.clone()]);
    let dir = runtime_dir();
    let a = activate(
        &options(&server, &dir),
        clock(),
        Arc::new(RecLog::default()) as Arc<dyn Log>,
    )
    .unwrap();
    assert!(flashing(&server, 0) && flashing(&server, 1));
    thread::sleep(Duration::from_millis(300));
    let now = server.devices();
    server.set_devices(vec![now[1].clone(), now[0].clone()]);
    thread::sleep(Duration::from_millis(300));
    let report = a.deactivate();
    assert_eq!(report.failed, 0, "{report:?}");
    let after = server.devices();
    assert_eq!(visible_state(&after[0]), visible_state(&wooting));
    assert_eq!(visible_state(&after[1]), visible_state(&legion));
}

/// C19: a driver still inside its negotiation when the stop comes is awaited inside the
/// restore; it writes nothing after the stop and the device is restored.
#[test]
fn test_ita40_driver_in_negotiation_is_awaited_before_the_restore() {
    let original = fixtures::wooting();
    let mut b = Behaviour::default();
    // Connection 0 is the control connection; connection 1 is the driver.
    b.delay_protocol_reply_ms.insert(1, 1800);
    let server = FakeServer::with(vec![original.clone()], b);
    let dir = runtime_dir();
    let a = activate(
        &options(&server, &dir),
        clock(),
        Arc::new(RecLog::default()) as Arc<dyn Log>,
    )
    .unwrap();
    thread::sleep(Duration::from_millis(100));
    let started = Instant::now();
    let report = a.deactivate();
    assert!(started.elapsed() < Duration::from_secs(6));
    assert_eq!(report.failed, 0);
    let packets = server.packets();
    assert!(
        packets
            .iter()
            .filter(|p| p.conn == 1)
            .all(|p| !is_change(p.id)),
        "the driver never wrote"
    );
    assert_eq!(
        visible_state(&server.devices()[0]),
        visible_state(&original)
    );
    assert!(!dir.path().join(RECORD_FILE_NAME).exists());
}

/// C25: a record dated more than `RESTORE_MAX_AGE_S` in the future is dropped with a WARN.
#[test]
fn test_ita40_future_dated_record_dropped() {
    let now = now_unix_ms();
    let hour = RESTORE_MAX_AGE_S * 1000;
    let mut record = RestoreRecord {
        v: RECORD_VERSION,
        written_unix_ms: now + hour + 1,
        port: 6742,
        protocol: 4,
        devices: vec![snapshot(&fixtures::wooting(), 4).unwrap()],
    };
    assert_eq!(replay_decision(&record, now, 6742, 4), ReplayDecision::Drop);
    record.written_unix_ms = now + hour;
    assert_eq!(
        replay_decision(&record, now, 6742, 4),
        ReplayDecision::Replay
    );

    let server = FakeServer::start(vec![fixtures::wooting()]);
    let dir = runtime_dir();
    record.port = server.port;
    record.written_unix_ms = now + 2 * hour;
    write_record(dir.path(), common::uid(), &record).unwrap();
    let log = RecLog::default();
    assert_eq!(
        recover_once(&options(&server, &dir), now, &log),
        RecoveryOutcome::Dropped
    );
    assert_eq!(log.warns().len(), 1);
    assert_eq!(read_record(dir.path(), common::uid()), Ok(None));
}

/// C26: a failed restore keeps the record; the next alarm carries the kept entry instead of
/// a snapshot of the alarmed state, so the original lighting comes back at its end.
#[test]
fn test_ita40_kept_record_carried_into_the_next_activation() {
    let original = fixtures::legion(4);
    let server = FakeServer::start(vec![original.clone()]);
    let dir = runtime_dir();
    let opts = options(&server, &dir);
    let log = Arc::new(RecLog::default());

    let a = activate(&opts, clock(), Arc::clone(&log) as Arc<dyn Log>).unwrap();
    assert!(flashing(&server, 0));
    thread::sleep(Duration::from_millis(300));
    server.behaviour(|b| {
        b.close_on_update_mode.insert(0, usize::MAX);
    });
    let report = a.deactivate();
    assert_eq!(report.failed, 1);
    assert!(!report.record_deleted);
    assert_ne!(
        visible_state(&server.devices()[0]),
        visible_state(&original),
        "still alarmed"
    );

    server.behaviour(|b| b.close_on_update_mode.clear());
    let a = activate(&opts, clock(), Arc::clone(&log) as Arc<dyn Log>).unwrap();
    thread::sleep(Duration::from_millis(500));
    let report = a.deactivate();
    assert_eq!(report.failed, 0);
    assert!(report.record_deleted);
    assert_eq!(
        visible_state(&server.devices()[0]),
        visible_state(&original),
        "the original lighting is back"
    );
}

/// C27: a second instance in the same runtime directory exits 78 (the lock is held).
#[test]
fn test_ita42_second_instance_exits_78() {
    let runtime = runtime_dir();
    let config = runtime_dir();
    let state = runtime_dir();
    let spawn = || {
        Command::new(env!("CARGO_BIN_EXE_soos-lights"))
            .env_clear()
            .env("XDG_RUNTIME_DIR", runtime.path())
            .env("XDG_CONFIG_HOME", config.path())
            .env("XDG_STATE_HOME", state.path())
            .args(["--port", "1"])
            // Part 5 §5.10 (L10): never reach the real system bus.
            .args(["--keyboard-backlight", "off"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    };
    let mut first = spawn();
    thread::sleep(Duration::from_millis(400));
    assert!(first.try_wait().unwrap().is_none(), "the first one runs");
    let mut second = spawn();
    let started = Instant::now();
    let code = loop {
        if let Some(status) = second.try_wait().unwrap() {
            break status.code();
        }
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "second instance hangs"
        );
        thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(code, Some(78));
    let _ = first.kill();
    let _ = first.wait();
    assert!(fs::symlink_metadata(runtime.path().join("soos-lights.lock")).is_ok());
}

// ---------------------------------------------------------------------------------------
// Candid review follow-ups (additive)
// ---------------------------------------------------------------------------------------

/// A minimal raw SDK server: answers the protocol version (5), the count and the controller
/// data of `devices`; the first controller-data reply for device 0 is `first_bad` (a header
/// without the magic, or one declaring more than 1 MiB). Returns the port and the accepted
/// connection count.
fn raw_server(
    devices: Vec<Controller>,
    first_bad: Vec<u8>,
) -> (u16, Arc<std::sync::atomic::AtomicUsize>) {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let conns = Arc::new(AtomicUsize::new(0));
    let bad_pending = Arc::new(AtomicBool::new(true));
    let devices = Arc::new(devices);
    let first_bad = Arc::new(first_bad);
    let counter = Arc::clone(&conns);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { return };
            counter.fetch_add(1, Ordering::SeqCst);
            let (devices, bad_pending, first_bad) = (
                Arc::clone(&devices),
                Arc::clone(&bad_pending),
                Arc::clone(&first_bad),
            );
            thread::spawn(move || loop {
                let mut head = [0u8; 16];
                if s.read_exact(&mut head).is_err() {
                    return;
                }
                let word = |i: usize| u32::from_le_bytes(head[i..i + 4].try_into().unwrap());
                let (device, id, size) = (word(4), word(8), word(12));
                let mut data = vec![0u8; size as usize];
                if s.read_exact(&mut data).is_err() {
                    return;
                }
                let reply = match id {
                    40 => blob::packet(0, 40, &5u32.to_le_bytes()),
                    0 => blob::packet(0, 0, &(devices.len() as u32).to_le_bytes()),
                    1 if device == 0 && bad_pending.swap(false, Ordering::SeqCst) => {
                        first_bad.to_vec()
                    }
                    1 => match devices.get(device as usize) {
                        Some(c) => blob::packet(device, 1, &blob::controller(c, 4)),
                        None => continue,
                    },
                    _ => continue,
                };
                if s.write_all(&reply).is_err() {
                    return;
                }
            });
        }
    });
    (port, conns)
}

fn raw_options(port: u16, dir: &tempfile::TempDir) -> soos_lights::Options {
    soos_lights::Options {
        endpoint: Endpoint { port, ipv6: false },
        expected_server_uid: common::uid(),
        reduce_motion: false,
        runtime_dir: dir.path().to_path_buf(),
        uid: common::uid(),
        overrides: soos_lights::overrides::Overrides::default(),
        state_dir: Some(dir.path().join("soos")),
        // Part 5 §5.10 (L10): keyboard path disabled.
        kbd: soos_lights::kbd::KbdOptions::default(),
    }
}

/// Candid review finding 2 (C5, C6): a reply header without the magic, or declaring more than
/// 1 MiB, desynchronizes the stream: the connection is marked broken and the activation's one
/// reconnect reads every device.
#[test]
fn test_ita37_bad_header_breaks_the_connection_and_the_listing_reconnects() {
    let mut bad_magic = blob::packet(0, 1, &[0u8; 8]);
    bad_magic[0] = b'X';
    let oversize = blob::header(0, 1, 1024 * 1024 + 1);
    for first_bad in [bad_magic, oversize] {
        let (port, _) = raw_server(vec![fixtures::wooting()], first_bad.clone());
        let mut c = Connection::connect(&Endpoint { port, ipv6: false }).unwrap();
        assert_eq!(c.negotiate(), Ok(4));
        assert!(matches!(c.controller(0, 4), Err(SdkError::Codec(_))));
        assert!(
            c.is_broken(),
            "a header refusal leaves the stream desynchronized"
        );

        let (port, conns) = raw_server(vec![fixtures::wooting(), fixtures::g502()], first_bad);
        let dir = runtime_dir();
        let a = activate(
            &raw_options(port, &dir),
            clock(),
            Arc::new(RecLog::default()) as Arc<dyn Log>,
        )
        .unwrap();
        assert_eq!(a.device_count(), 2, "both devices read after the reconnect");
        assert!(conns.load(std::sync::atomic::Ordering::SeqCst) >= 2);
        let report = a.deactivate();
        assert_eq!(report.failed, 0);
    }
}

/// Candid review finding 3: two identical current devices (same full identity) never match a
/// record entry; one entry is never restored onto two devices.
#[test]
fn test_ita40_identical_devices_never_match_one_entry_twice() {
    use soos_lights::record::match_record;
    let rec = vec![snapshot(&fixtures::wooting(), 4).unwrap()];
    let current = vec![(0u32, fixtures::wooting()), (1u32, fixtures::wooting())];
    assert!(match_record(&rec, &current).is_empty());
    assert_eq!(match_record(&rec, &current[..1]), [(0, 0)]);
}

/// Candid review finding 4: a driver re-reads its device before the first change; a stale
/// index (another device, or a mode index at or above the mode count) or another identity
/// drops it without any change packet.
#[test]
fn test_ita38_driver_never_writes_to_a_stale_index() {
    use soos_lights::driver::{
        choose_plan, run_driver, run_driver_checked, DriverOutcome, DriverSpec,
    };
    use soos_lights::record::identity_hash;
    use std::sync::atomic::AtomicBool;
    // The plan of the Legion (Direct is mode 5) against a Wooting (one mode) at index 0.
    let server = FakeServer::start(vec![fixtures::wooting()]);
    let spec = DriverSpec {
        endpoint: server.endpoint(),
        device_index: 0,
        protocol: 4,
        plan: choose_plan(&fixtures::legion(4)),
        pattern: soos_lights::Pattern::Strobe,
        reduced: false,
        origin_ms: 0,
    };
    let stop = AtomicBool::new(false);
    let started = Instant::now();
    assert_eq!(
        run_driver(&spec, &SystemClock::new(), &stop),
        DriverOutcome::Dropped
    );
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(server.packets().iter().all(|p| !is_change(p.id)));

    // The right plan but another identity (a re-plugged twin at the same index).
    let server = FakeServer::start(vec![fixtures::wooting()]);
    let spec = DriverSpec {
        endpoint: server.endpoint(),
        plan: choose_plan(&fixtures::wooting()),
        ..spec
    };
    let mut twin = fixtures::wooting();
    twin.location = b"HID: /dev/hidraw40".to_vec();
    assert_eq!(
        run_driver_checked(
            &spec,
            Some(&identity_hash(&twin)),
            &SystemClock::new(),
            &stop
        ),
        DriverOutcome::Dropped
    );
    assert!(server.packets().iter().all(|p| !is_change(p.id)));
}
