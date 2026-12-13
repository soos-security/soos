//! Contract of the fixes of the candid review of Part 3b (GitHub #743, architect spec
//! `AI/architect_spec_intruder_alarm.md` §3b.3a; auditor constraints C3b-12 and C3b-14;
//! matrix ITA54): `probe flash` matches the base copy on the full listing (a twin's entry is
//! never bound to the flashed device), and the idle replay of the base copy backs off while the
//! server is down or a device is absent, logging an unchanged WARN once.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use std::fs;
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

use common::fake_server::{FakeServer, ID_SETCUSTOMMODE, ID_UPDATELEDS, ID_UPDATEMODE};
use common::fixtures::{capture_legion, capture_wooting};
use common::{now_unix_ms, options, runtime_dir, RecLog};
use soos_lights::base::BASE_COPY_FILE_NAME;
use soos_lights::lifecycle::{run, WARN_SERVER_NOT_LISTENING};
use soos_lights::overrides::Overrides;
use soos_lights::record::{encode_record, parse_record, snapshot, RestoreRecord, RECORD_VERSION};
use soos_lights::sdk::codec::Controller;
use soos_lights::sdk::transport::Endpoint;
use soos_lights::{Clock, Log, Options, SystemClock};

fn copy_of(devices: &[&Controller], port: u16) -> RestoreRecord {
    RestoreRecord {
        v: RECORD_VERSION,
        written_unix_ms: now_unix_ms(),
        port,
        protocol: 4,
        devices: devices.iter().map(|c| snapshot(c, 4).unwrap()).collect(),
    }
}

fn plant_copy(dir: &Path, record: &RestoreRecord) {
    fs::create_dir_all(dir).unwrap();
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
    let path = dir.join(BASE_COPY_FILE_NAME);
    fs::write(&path, encode_record(record).unwrap()).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
}

/// Runs `soos-lights probe <args>` with only temporary XDG directories; bounded.
fn probe(runtime: &Path, config: &Path, state: &Path, port: u16, args: &[&str]) -> Output {
    let child = Command::new(env!("CARGO_BIN_EXE_soos-lights"))
        .env_clear()
        .env("XDG_RUNTIME_DIR", runtime)
        .env("XDG_CONFIG_HOME", config)
        .env("XDG_STATE_HOME", state)
        .arg("probe")
        .args(args)
        .args([
            "--port",
            &port.to_string(),
            "--server-uid",
            &common::uid().to_string(),
        ])
        // Part 5 §5.10 (L10): never reach the real system bus.
        .args(["--keyboard-backlight", "off"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    rx.recv_timeout(Duration::from_secs(20))
        .expect("probe did not exit in time")
        .unwrap()
}

/// C3b-12 (candid review finding 1): two identical devices share `id_stable`; the copy holds
/// only twin B's real base, and B reads its black base. Flashing twin A never binds B's entry
/// to A: B's entry stays in the copy verbatim, B is never written, and A gets its own base-off.
#[test]
fn test_ita54_probe_flash_matches_the_copy_on_the_full_listing() {
    let mut a = capture_legion();
    a.location = b"HID: /dev/hidraw20".to_vec();
    let mut b_white = capture_legion();
    b_white.location = b"HID: /dev/hidraw21".to_vec();
    let mut b_black = b_white.clone();
    b_black.colors = vec![0; b_black.colors.len()];
    let server = FakeServer::start(vec![a, b_black]);
    let runtime = runtime_dir();
    let config = runtime_dir();
    let state = runtime_dir();
    let soos = state.path().join("soos");
    let copy = copy_of(&[&b_white], server.port);
    plant_copy(&soos, &copy);

    let out = probe(
        runtime.path(),
        config.path(),
        state.path(),
        server.port,
        &["flash", "--device", "0", "--seconds", "1"],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let packets = server.packets();
    assert!(
        packets
            .iter()
            .filter(|p| matches!(p.id, ID_UPDATEMODE | ID_UPDATELEDS | ID_SETCUSTOMMODE))
            .all(|p| p.device == 0),
        "twin B is never written"
    );
    let left = parse_record(&fs::read(soos.join(BASE_COPY_FILE_NAME)).unwrap()).unwrap();
    assert_eq!(
        left.devices, copy.devices,
        "twin B's entry is kept verbatim"
    );
    assert_eq!(server.devices()[1].colors, vec![0; b_white.colors.len()]);
}

/// C3b-14 (candid review finding 2): while the server is down, the idle replay of the base
/// copy backs off and the unchanged WARN is logged once; with an absent device the replay
/// does not connect every 5 s. Two loops run for about 11 s: without a back-off they would make
/// three attempts (0, 5 and 10 s).
#[test]
fn test_ita54_copy_replay_backs_off_and_warns_once() {
    // Server down: a free loopback port with no listener.
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let down_dir = runtime_dir();
    let down = Options {
        endpoint: Endpoint { port, ipv6: false },
        expected_server_uid: common::uid(),
        reduce_motion: false,
        runtime_dir: down_dir.path().to_path_buf(),
        uid: common::uid(),
        overrides: Overrides::default(),
        state_dir: Some(down_dir.path().join("soos")),
        // Part 5 §5.10 (L10): keyboard path disabled.
        kbd: soos_lights::kbd::KbdOptions::default(),
    };
    plant_copy(
        &down_dir.path().join("soos"),
        &copy_of(&[&capture_legion()], port),
    );

    // Absent device: the server serves only a Wooting, the copy holds the Legion.
    let server = FakeServer::start(vec![capture_wooting()]);
    let absent_dir = runtime_dir();
    let absent = options(&server, &absent_dir);
    plant_copy(
        &absent_dir.path().join("soos"),
        &copy_of(&[&capture_legion()], server.port),
    );

    let stop = Arc::new(AtomicBool::new(false));
    let logs: Vec<Arc<RecLog>> = vec![Arc::new(RecLog::default()), Arc::new(RecLog::default())];
    let handles: Vec<_> = [down, absent]
        .into_iter()
        .zip(&logs)
        .map(|(opts, log)| {
            let (stop, log) = (Arc::clone(&stop), Arc::clone(log));
            thread::spawn(move || {
                let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
                let log: Arc<dyn Log> = log;
                run(&opts, clock, stop, log)
            })
        })
        .collect();
    thread::sleep(Duration::from_millis(11_000));
    stop.store(true, Ordering::SeqCst);
    for h in handles {
        assert_eq!(h.join().unwrap(), 0);
    }
    assert_eq!(
        logs[0].count_containing(WARN_SERVER_NOT_LISTENING),
        1,
        "{:?}",
        logs[0].all()
    );
    assert!(
        server.connections() <= 2,
        "the absent-device replay backs off: {} connections",
        server.connections()
    );
}
