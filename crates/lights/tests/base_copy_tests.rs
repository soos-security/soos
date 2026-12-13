//! Contract of the durable base copy of `soos-lights` (GitHub #743 Part 3b, architect spec
//! `AI/architect_spec_intruder_alarm.md` §3b.3a; test contract §3b.7 test 5d (i) to (ix) and
//! the record-file half of §3b.3a "Storage rules"; matrix ITA54): the base-off devices' real
//! bases are kept in a 0600, owner-checked, atomic, bounded `<state_dir>/lights-base.json`,
//! written after the runtime record and before any base-off (no copy, no base-off), matched
//! with `match_record`, carried into the next alarm's record while the device reads its saving
//! mode all black, replayed at start under the same condition, and deleted after a verified
//! restore. Every test uses a per-test temporary `state_dir`; the real home is never touched.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use std::fs;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use common::fake_server::{FakeServer, Packet, ID_SETCUSTOMMODE, ID_UPDATELEDS, ID_UPDATEMODE};
use common::fixtures::{
    capture_g502, capture_legion, capture_wooting, captures, CAPTURE_LEGION_DIRECT,
    CAPTURE_LEGION_STATIC,
};
use common::{driver_frames, now_unix_ms, options, runtime_dir, visible_state, RecLog};
use soos_lights::base::BASE_COPY_FILE_NAME;
use soos_lights::lifecycle::{activate, run, DRIVER_JOIN_MS, RESTORE_DEADLINE_MS};
use soos_lights::record::{
    delete_record_file, encode_record, identity_hash, parse_record, read_record, read_record_file,
    snapshot, write_record_file, RecordError, RestoreRecord, RECORD_FILE_NAME, RECORD_VERSION,
};
use soos_lights::sdk::codec::Controller;
use soos_lights::{Clock, Log, Options, SystemClock};

// GitHub #743 Part 6 (ITA62): the copy replay shares the runtime record's memory.
use common::fake_server::Behaviour;
use soos_lights::record::write_record;
use soos_lights::sdk::codec::RED;

const WARN_NO_COPY: &str = "light base copy not written: base-off skipped";
const INFO_REPLAYED: &str = "light saving base replayed";
const WHITE: u32 = 0x00FF_FFFF;

fn clock() -> Arc<dyn Clock> {
    Arc::new(SystemClock::new())
}

fn is_change(p: &Packet) -> bool {
    matches!(p.id, ID_UPDATEMODE | ID_UPDATELEDS | ID_SETCUSTOMMODE)
}

fn state_dir(opts: &Options) -> PathBuf {
    opts.state_dir.clone().unwrap()
}

fn copy_path(opts: &Options) -> PathBuf {
    state_dir(opts).join(BASE_COPY_FILE_NAME)
}

/// The Legion capture as it reads after a base-off: `Static` (saving) all black.
fn legion_black() -> Controller {
    let mut c = capture_legion();
    c.colors = vec![0; c.colors.len()];
    c
}

fn copy_of(devices: &[&Controller], port: u16) -> RestoreRecord {
    RestoreRecord {
        v: RECORD_VERSION,
        written_unix_ms: now_unix_ms(),
        port,
        protocol: 4,
        devices: devices.iter().map(|c| snapshot(c, 4).unwrap()).collect(),
    }
}

/// Plants a copy file (0700 directory, 0600 file) written by the test, independent of the
/// crate's writer.
fn plant_copy(dir: &Path, record: &RestoreRecord) {
    fs::create_dir_all(dir).unwrap();
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
    let path = dir.join(BASE_COPY_FILE_NAME);
    fs::write(&path, encode_record(record).unwrap()).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
}

fn read_copy(path: &Path) -> RestoreRecord {
    parse_record(&fs::read(path).unwrap()).unwrap()
}

/// The Legion (device `d`) got a base-off: a saving `UPDATEMODE` before its `Direct`.
fn base_off_sent(packets: &[Packet], d: u32) -> bool {
    let mut saw_static = false;
    let mut saw_black = false;
    for p in packets.iter().filter(|p| p.device == d && is_change(p)) {
        if let Some((i, _)) = p.update_mode(4) {
            if i == CAPTURE_LEGION_DIRECT as i32 {
                return saw_static || saw_black;
            }
            saw_static |= i == CAPTURE_LEGION_STATIC as i32;
        }
        if p.leds()
            .is_some_and(|c| !c.is_empty() && c.iter().all(|x| *x == 0))
        {
            saw_black = true;
        }
    }
    saw_static || saw_black
}

struct Running {
    stop: Arc<AtomicBool>,
    handle: JoinHandle<i32>,
    log: Arc<RecLog>,
}

/// Starts the service loop with no signal file (idle): only the startup recovery runs.
fn start(opts: Options) -> Running {
    let stop = Arc::new(AtomicBool::new(false));
    let log = Arc::new(RecLog::default());
    let (s, l) = (Arc::clone(&stop), Arc::clone(&log));
    let handle = thread::spawn(move || {
        let log: Arc<dyn Log> = l;
        run(&opts, clock(), s, log)
    });
    Running { stop, handle, log }
}

impl Running {
    fn stop(self) -> Arc<RecLog> {
        self.stop.store(true, Ordering::SeqCst);
        let bound = Duration::from_millis(DRIVER_JOIN_MS + RESTORE_DEADLINE_MS + 2000);
        let started = Instant::now();
        while !self.handle.is_finished() {
            assert!(started.elapsed() < bound, "run did not return");
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(self.handle.join().unwrap(), 0);
        self.log
    }
}

// ---------------------------------------------------------------------------------------
// Record files by name (§3b.3a "Storage rules")
// ---------------------------------------------------------------------------------------

/// ITA54 (§3b.3a): the record I/O takes the file name: an atomic 0600 write under that name
/// only, a bounded owner-checked read, a delete; a link and a group/other-readable file are
/// refused.
#[test]
fn test_ita54_record_file_io_by_name() {
    let dir = runtime_dir();
    let uid = common::uid();
    let rec = copy_of(&[&capture_legion()], 6742);
    assert_eq!(
        read_record_file(dir.path(), BASE_COPY_FILE_NAME, uid),
        Ok(None)
    );
    write_record_file(dir.path(), BASE_COPY_FILE_NAME, uid, &rec).unwrap();
    let path = dir.path().join(BASE_COPY_FILE_NAME);
    let meta = fs::symlink_metadata(&path).unwrap();
    assert!(meta.is_file());
    assert_eq!(meta.mode() & 0o777, 0o600);
    assert!(
        !dir.path().join(RECORD_FILE_NAME).exists(),
        "only that name"
    );
    assert_eq!(
        read_record_file(dir.path(), BASE_COPY_FILE_NAME, uid),
        Ok(Some(rec.clone()))
    );
    assert_eq!(read_record(dir.path(), uid), Ok(None));
    let names: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names, [BASE_COPY_FILE_NAME], "no temp file left");

    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(
        read_record_file(dir.path(), BASE_COPY_FILE_NAME, uid),
        Err(RecordError::InsecureMode)
    );
    assert_eq!(
        read_record_file(dir.path(), BASE_COPY_FILE_NAME, uid.wrapping_add(1)),
        Err(RecordError::WrongOwner)
    );
    delete_record_file(dir.path(), BASE_COPY_FILE_NAME).unwrap();
    assert!(!path.exists());
    assert_eq!(delete_record_file(dir.path(), BASE_COPY_FILE_NAME), Ok(()));

    let target = dir.path().join("elsewhere.json");
    fs::write(&target, encode_record(&rec).unwrap()).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
    symlink(&target, &path).unwrap();
    assert_eq!(
        read_record_file(dir.path(), BASE_COPY_FILE_NAME, uid),
        Err(RecordError::NotRegular)
    );
}

// ---------------------------------------------------------------------------------------
// Test 5d
// ---------------------------------------------------------------------------------------

/// ITA54 (§3b.7 test 5d (i)): during the alarm `lights-base.json` holds the Legion's real
/// base (`Static` white) only, mode 0600, written before the base-off; after a verified
/// restore it is gone.
#[test]
fn test_ita54_copy_holds_the_real_base_during_the_alarm() {
    let originals = captures();
    let server = FakeServer::start(originals.clone());
    let dir = runtime_dir();
    let opts = options(&server, &dir);
    server.watch(copy_path(&opts));
    let a = activate(&opts, clock(), Arc::new(RecLog::default()) as Arc<dyn Log>).unwrap();
    thread::sleep(Duration::from_millis(600));
    let meta = fs::symlink_metadata(copy_path(&opts)).expect("the copy exists during the alarm");
    assert!(meta.is_file());
    assert_eq!(meta.mode() & 0o777, 0o600);
    assert_eq!(meta.uid(), common::uid());
    let copy = read_copy(&copy_path(&opts));
    assert_eq!(copy.devices, [snapshot(&originals[0], 4).unwrap()]);
    assert!(copy.devices[0].colors.iter().all(|c| *c == WHITE));
    let sd = fs::symlink_metadata(state_dir(&opts)).unwrap();
    assert!(sd.is_dir());
    assert_eq!(sd.mode() & 0o777, 0o700);

    let report = a.deactivate();
    assert_eq!(report.failed, 0);
    let packets = server.packets();
    assert!(base_off_sent(&packets, 0), "the Legion got its base-off");
    let base_off: Vec<&Packet> = packets
        .iter()
        .filter(|p| p.conn == 0 && p.device == 0 && is_change(p))
        .collect();
    assert!(!base_off.is_empty());
    assert!(
        base_off.iter().all(|p| p.watched_exists),
        "the copy is written before the base-off"
    );
    assert!(
        !copy_path(&opts).exists(),
        "deleted after a verified restore"
    );
}

/// ITA54 (§3b.7 test 5d (ii)): a reboot during the alarm (no runtime record, the copy
/// present, the Legion served as `Static` all black) → the startup replays `Static` white and
/// deletes the copy.
#[test]
fn test_ita54_startup_replays_the_copy_after_a_reboot() {
    let server = FakeServer::start(vec![legion_black()]);
    let dir = runtime_dir();
    let opts = options(&server, &dir);
    plant_copy(
        &state_dir(&opts),
        &copy_of(&[&capture_legion()], server.port),
    );
    let running = start(opts.clone());
    let want = visible_state(&capture_legion());
    assert!(
        server.wait_until(Duration::from_secs(4), |s| visible_state(&s.devices[0])
            == want),
        "the white base is written back"
    );
    assert!(server.wait_until(Duration::from_secs(2), |_| !copy_path(&opts).exists()));
    let log = running.stop();
    assert_eq!(log.count_containing(INFO_REPLAYED), 1, "{:?}", log.all());
}

/// ITA54 (§3b.7 test 5d (iii)): the Legion served as `Static` white (restored or re-set since)
/// → no write and the entry is dropped (the empty copy is removed).
#[test]
fn test_ita54_startup_drops_an_entry_already_restored() {
    let server = FakeServer::start(vec![capture_legion()]);
    let dir = runtime_dir();
    let opts = options(&server, &dir);
    plant_copy(
        &state_dir(&opts),
        &copy_of(&[&capture_legion()], server.port),
    );
    let running = start(opts.clone());
    assert!(server.wait_until(Duration::from_secs(4), |_| !copy_path(&opts).exists()));
    thread::sleep(Duration::from_millis(300));
    let _ = running.stop();
    assert!(server.packets().iter().all(|p| !is_change(p)), "no write");
}

/// ITA54 (§3b.7 test 5d (iv)): the device absent → the entry is kept, no write.
#[test]
fn test_ita54_startup_keeps_the_entry_of_an_absent_device() {
    let server = FakeServer::start(vec![capture_wooting()]);
    let dir = runtime_dir();
    let opts = options(&server, &dir);
    let copy = copy_of(&[&capture_legion()], server.port);
    plant_copy(&state_dir(&opts), &copy);
    let running = start(opts.clone());
    thread::sleep(Duration::from_millis(1500));
    let _ = running.stop();
    assert!(server.packets().iter().all(|p| !is_change(p)), "no write");
    assert_eq!(read_copy(&copy_path(&opts)), copy, "the entry is kept");
}

/// ITA54 (§3b.7 test 5d (v)): a symbolic link or a 0644 copy is refused, never followed, with
/// a WARN; nothing is written. (Another owner's file needs root to arrange; the owner check is
/// pinned by `test_ita54_record_file_io_by_name`.)
#[test]
fn test_ita54_unsafe_copy_refused_never_followed() {
    for case in ["symlink", "0644"] {
        let server = FakeServer::start(vec![legion_black()]);
        let dir = runtime_dir();
        let opts = options(&server, &dir);
        let copy = copy_of(&[&capture_legion()], server.port);
        let target = dir.path().join("target.json");
        match case {
            "symlink" => {
                let sd = state_dir(&opts);
                fs::create_dir(&sd).unwrap();
                fs::set_permissions(&sd, fs::Permissions::from_mode(0o700)).unwrap();
                fs::write(&target, encode_record(&copy).unwrap()).unwrap();
                fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
                symlink(&target, copy_path(&opts)).unwrap();
            }
            _ => {
                plant_copy(&state_dir(&opts), &copy);
                fs::set_permissions(copy_path(&opts), fs::Permissions::from_mode(0o644)).unwrap();
            }
        }
        let running = start(opts.clone());
        thread::sleep(Duration::from_millis(1500));
        let log = running.stop();
        assert!(
            server.packets().iter().all(|p| !is_change(p)),
            "{case}: nothing written"
        );
        assert!(!log.warns().is_empty(), "{case}: a WARN");
        if case == "symlink" {
            assert_eq!(read_copy(&target), copy, "the link target is untouched");
        }
    }
}

/// Asserts an activation on the Legion capture without any base-off: the strobe runs and the
/// restore is exact.
fn assert_no_base_off_activation(opts: &Options, server: &FakeServer, log: &Arc<RecLog>) {
    let a = activate(opts, clock(), Arc::clone(log) as Arc<dyn Log>).unwrap();
    thread::sleep(Duration::from_millis(900));
    let report = a.deactivate();
    assert_eq!(report.failed, 0);
    let packets = server.packets();
    assert!(!base_off_sent(&packets, 0), "no base-off packet");
    assert!(
        driver_frames(&packets, 0).len() >= 3,
        "the strobe still runs"
    );
    assert_eq!(
        visible_state(&server.devices()[0]),
        visible_state(&capture_legion()),
        "the restore is exact"
    );
}

/// ITA54 (§3b.7 test 5d (vi)): an unwritable state directory → one WARN and no base-off; no
/// state directory (`state_dir = None`) → no base-off; the strobe and the exact restore still
/// run.
#[test]
fn test_ita54_no_copy_no_base_off() {
    if common::uid() != 0 {
        let server = FakeServer::start(vec![capture_legion()]);
        let dir = runtime_dir();
        let ro = dir.path().join("ro");
        fs::create_dir(&ro).unwrap();
        fs::set_permissions(&ro, fs::Permissions::from_mode(0o500)).unwrap();
        let mut opts = options(&server, &dir);
        opts.state_dir = Some(ro.join("soos"));
        let log = Arc::new(RecLog::default());
        assert_no_base_off_activation(&opts, &server, &log);
        assert_eq!(log.count_containing(WARN_NO_COPY), 1, "{:?}", log.all());
        fs::set_permissions(&ro, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let server = FakeServer::start(vec![capture_legion()]);
    let dir = runtime_dir();
    let mut opts = options(&server, &dir);
    opts.state_dir = None;
    let log = Arc::new(RecLog::default());
    assert_no_base_off_activation(&opts, &server, &log);
}

/// ITA54 (§3b.7 test 5d (vii)): the copy written for the Legion at `HID: /dev/hidraw3`, the
/// device then served at `HID: /dev/hidraw7` reading `Static` all black → matched by
/// `id_stable`, replayed, copy deleted.
#[test]
fn test_ita54_copy_matched_across_a_location_change() {
    let mut before = capture_legion();
    before.location = b"HID: /dev/hidraw3".to_vec();
    let mut moved = legion_black();
    moved.location = b"HID: /dev/hidraw7".to_vec();
    assert_ne!(identity_hash(&before), identity_hash(&moved));
    let server = FakeServer::start(vec![capture_wooting(), moved]);
    let dir = runtime_dir();
    let opts = options(&server, &dir);
    plant_copy(&state_dir(&opts), &copy_of(&[&before], server.port));
    let running = start(opts.clone());
    let want = visible_state(&capture_legion());
    assert!(
        server.wait_until(Duration::from_secs(4), |s| visible_state(&s.devices[1])
            == want),
        "replayed on the moved device"
    );
    assert!(server.wait_until(Duration::from_secs(2), |_| !copy_path(&opts).exists()));
    let _ = running.stop();
    assert!(
        server
            .packets()
            .iter()
            .filter(|p| is_change(p))
            .all(|p| p.device == 1),
        "only the Legion is written"
    );
}

/// ITA54 (§3b.7 test 5d (viii)): a stale copy and a new alarm: the server serves the Legion
/// as `Static` all black and the copy holds its real base → the runtime record holds `Static`
/// white (not the white `Direct` after-state), no base-off is sent, and after the alarm the
/// Legion shows `Static` white and the copy is gone.
#[test]
fn test_ita54_stale_copy_carried_into_a_new_alarm() {
    let server = FakeServer::start(vec![legion_black(), capture_g502()]);
    let dir = runtime_dir();
    let opts = options(&server, &dir);
    plant_copy(
        &state_dir(&opts),
        &copy_of(&[&capture_legion()], server.port),
    );
    let a = activate(&opts, clock(), Arc::new(RecLog::default()) as Arc<dyn Log>).unwrap();
    thread::sleep(Duration::from_millis(700));
    let rec = read_record(dir.path(), common::uid()).unwrap().unwrap();
    let entry = rec
        .devices
        .iter()
        .find(|d| d.id == identity_hash(&capture_legion()))
        .unwrap();
    assert_eq!(*entry, snapshot(&capture_legion(), 4).unwrap());
    assert_eq!(entry.mode_index, CAPTURE_LEGION_STATIC as u32);
    let report = a.deactivate();
    assert_eq!(report.failed, 0);
    let packets = server.packets();
    assert!(!base_off_sent(&packets, 0), "no extra saving write");
    assert_eq!(
        visible_state(&server.devices()[0]),
        visible_state(&capture_legion()),
        "the real base is back"
    );
    assert!(!copy_path(&opts).exists(), "the copy is gone");
}

/// ITA54 (§3b.7 test 5d (ix)): the activation creates the missing state directories one by
/// one with mode 0700; an existing `soos` that is a symbolic link or mode 0777 is refused with
/// one WARN and no base-off (another owner needs root to arrange).
#[test]
fn test_ita54_state_directory_creation_rule() {
    let server = FakeServer::start(vec![capture_legion()]);
    let dir = runtime_dir();
    let base = tempfile::tempdir().unwrap();
    let mut opts = options(&server, &dir);
    opts.state_dir = Some(base.path().join("a").join("b").join("soos"));
    let a = activate(&opts, clock(), Arc::new(RecLog::default()) as Arc<dyn Log>).unwrap();
    thread::sleep(Duration::from_millis(600));
    for p in [
        base.path().join("a"),
        base.path().join("a").join("b"),
        base.path().join("a").join("b").join("soos"),
    ] {
        let meta = fs::symlink_metadata(&p).unwrap_or_else(|_| panic!("{} created", p.display()));
        assert!(meta.is_dir());
        assert_eq!(meta.mode() & 0o777, 0o700, "{}", p.display());
    }
    let _ = a.deactivate();
    assert!(base_off_sent(&server.packets(), 0));

    for case in ["symlink", "0777"] {
        let server = FakeServer::start(vec![capture_legion()]);
        let dir = runtime_dir();
        let base = tempfile::tempdir().unwrap();
        let soos = base.path().join("soos");
        let real = base.path().join("real");
        match case {
            "symlink" => {
                fs::create_dir(&real).unwrap();
                fs::set_permissions(&real, fs::Permissions::from_mode(0o700)).unwrap();
                symlink(&real, &soos).unwrap();
            }
            _ => {
                fs::create_dir(&soos).unwrap();
                fs::set_permissions(&soos, fs::Permissions::from_mode(0o777)).unwrap();
            }
        }
        let mut opts = options(&server, &dir);
        opts.state_dir = Some(soos.clone());
        let log = Arc::new(RecLog::default());
        assert_no_base_off_activation(&opts, &server, &log);
        assert_eq!(
            log.count_containing(WARN_NO_COPY),
            1,
            "{case}: {:?}",
            log.all()
        );
        if case == "symlink" {
            assert_eq!(fs::read_dir(&real).unwrap().count(), 0, "never followed");
        } else {
            assert!(!soos.join(BASE_COPY_FILE_NAME).exists());
        }
    }
}

// ---------------------------------------------------------------------------------------
// Part 6 — the copy replay and the bounded runtime-record retry (GitHub #743, §6.6, ITA62)
// ---------------------------------------------------------------------------------------

/// The exact text of §6.2 (independent of the crate's constant).
const HELD: &str = "light saving restore not repeated";

/// The runtime record and the base copy both holding the Legion capture's real base
/// (`Static` white), served as `served` with `behaviour`; the loop started idle. Returns once
/// the startup runtime pass spent the Legion (or after 3 s, well before the 5 s retry), plus
/// 500 ms for the startup copy pass, with the loop stopped.
fn startup_with_spent_legion(
    served: Controller,
    behaviour: Behaviour,
) -> (FakeServer, tempfile::TempDir, Options, Arc<RecLog>) {
    let server = FakeServer::with(vec![served], behaviour);
    let dir = runtime_dir();
    let opts = options(&server, &dir);
    let real = copy_of(&[&capture_legion()], server.port);
    write_record(dir.path(), common::uid(), &real).unwrap();
    plant_copy(&state_dir(&opts), &real);
    let running = start(opts.clone());
    let end = Instant::now() + Duration::from_secs(3);
    while running.log.count_containing(&format!("{HELD} 0")) == 0 && Instant::now() < end {
        thread::sleep(Duration::from_millis(10));
    }
    thread::sleep(Duration::from_millis(500));
    let log = running.stop();
    (server, dir, opts, log)
}

fn update_modes0(server: &FakeServer) -> usize {
    server
        .packets()
        .iter()
        .filter(|p| p.device == 0 && p.id == ID_UPDATEMODE)
        .count()
}

/// ITA62 (R6-T15, F1/F2, real time): a Legion whose runtime restore was spent keeps its copy
/// entry whatever the device shows (here the alarm frame in `Direct`, not the base-off
/// state): no copy write, no drop, so the next process can still replay the real base.
#[test]
fn test_ita62_copy_keeps_a_spent_entry_whatever_the_device_shows() {
    let mut alarmed = capture_legion();
    alarmed.active_mode = CAPTURE_LEGION_DIRECT;
    alarmed.colors = vec![RED; alarmed.colors.len()];
    let mut b = Behaviour::default();
    b.ignore_update_mode.insert(0);
    let (server, _dir, opts, log) = startup_with_spent_legion(alarmed, b);
    assert!(
        copy_path(&opts).exists(),
        "the copy is kept: {:?}",
        log.all()
    );
    let copy = read_copy(&copy_path(&opts));
    assert_eq!(copy.devices, [snapshot(&capture_legion(), 4).unwrap()]);
    assert_eq!(
        update_modes0(&server),
        2,
        "the runtime attempt and its C13 retry only"
    );
    assert_eq!(log.count_containing(INFO_REPLAYED), 0);
    assert_eq!(
        log.count_containing(&format!("{HELD} 0")),
        1,
        "{:?}",
        log.all()
    );
}

/// ITA62 (R6-T16, F2, real time): the copy replay and the runtime record share one memory:
/// the Legion reads its base-off state (`Static` all black) and every `UPDATEMODE` is
/// received then the connection closed, so the runtime restore is spent after a first `Ok`
/// send and the copy replay of the same startup sends nothing (2 `UPDATEMODE` without the
/// shared memory).
#[test]
fn test_ita62_copy_replay_skips_an_entry_spent_by_the_runtime_record() {
    let mut b = Behaviour::default();
    b.close_on_update_mode.insert(0, usize::MAX);
    let (server, _dir, opts, log) = startup_with_spent_legion(legion_black(), b);
    assert_eq!(update_modes0(&server), 1, "{:?}", log.all());
    assert_eq!(log.count_containing(INFO_REPLAYED), 0);
    assert!(copy_path(&opts).exists(), "the copy keeps the entry");
    let copy = read_copy(&copy_path(&opts));
    assert_eq!(copy.devices, [snapshot(&capture_legion(), 4).unwrap()]);
    assert_eq!(
        log.count_containing(&format!("{HELD} 0")),
        1,
        "{:?}",
        log.all()
    );
}
