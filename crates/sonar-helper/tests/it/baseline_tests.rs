//! SSW2–SSW4 (GitHub #819 PR 4): the baseline kept between starts. The record holds echo
//! magnitudes only (fewer values than one frame of samples), is bounded and strictly decoded,
//! and is bound to the configuration and the route; the file is the owner's, 0600, written
//! atomically, the only file the helper writes; `--calibrate` saves it and `--monitor` loads it
//! and never calibrates.

use std::fs;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};

use proptest::prelude::*;
use soos_sonar::{EchoAnalyzer, SampleRate, SonarConfig};
use soos_sonar_helper::baseline::{
    decode_baseline, encode_baseline, route_fingerprint, BASELINE_HEADER_LEN, BASELINE_MAGIC,
    MAX_BASELINE_BYTES,
};
use soos_sonar_helper::cli::{run, Mode, EXIT_FAILED, EXIT_OK, EXIT_REFUSED};
use soos_sonar_helper::error::BaselineError;
use soos_sonar_helper::flow::{calibrate_on_route, helper_config, CalibrationPlan};
use soos_sonar_helper::mock::{
    internal_route, internal_route_named, MemoryStore, MockAudio, MockRoom,
};
use soos_sonar_helper::route::{InternalRoute, Route, RouteRefusal};
use soos_sonar_helper::store::{state_dir, BaselineStore, FileStore, BASELINE_FILE_NAME};

fn uid() -> u32 {
    fs::metadata("/proc/self").unwrap().uid()
}

fn the_route() -> InternalRoute {
    match internal_route() {
        Route::Internal(route) => route,
        Route::Refused(refusal) => panic!("the mock route is internal: {refusal:?}"),
    }
}

fn empty_room() -> MockAudio {
    let guard = EchoAnalyzer::new(&helper_config()).guard_lags();
    MockAudio::new(
        vec![Ok(internal_route())],
        vec![vec![(0, MockRoom::empty(guard))]],
    )
}

fn record() -> (soos_sonar::Baseline, Vec<u8>) {
    let config = helper_config();
    let (route, baseline) =
        calibrate_on_route(&mut empty_room(), &config, CalibrationPlan::CALIBRATION).unwrap();
    let bytes = encode_baseline(&baseline, &config, &route).unwrap();
    (baseline, bytes)
}

/// One calibrated record shared by the property cases (a calibration per case is slow).
fn cached_record() -> &'static [u8] {
    static RECORD: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    RECORD.get_or_init(|| record().1)
}

/// SSW2: the record is the header and one magnitude per echo bin, smaller than one analysed
/// frame of samples, so it cannot hold audio; it round-trips exactly and is bound to the route.
#[test]
fn test_ssw2_record_is_bounded_magnitudes_and_round_trips() {
    let config = helper_config();
    let analyzer = EchoAnalyzer::new(&config);
    let (baseline, bytes) = record();
    assert_eq!(bytes.len(), BASELINE_HEADER_LEN + analyzer.echo_lags() * 4);
    assert!(bytes.len() <= MAX_BASELINE_BYTES);
    assert!(
        bytes.len() < analyzer.frame_len() * 4,
        "smaller than one frame of f32 samples"
    );
    const { assert!(MAX_BASELINE_BYTES < soos_sonar::MAX_FRAME_SAMPLES * 4) };
    assert_eq!(&bytes[..8], &BASELINE_MAGIC);
    let stored = decode_baseline(&bytes, &config).unwrap();
    assert!(stored.matches(&the_route()));
    assert_eq!(stored.fingerprint(), route_fingerprint(&the_route()));
    assert_eq!(stored.into_baseline(), baseline);

    let Route::Internal(other) = internal_route_named(
        "alsa_output.pci-0000_00_1f.3.analog-stereo",
        "alsa_input.pci-0000_00_1f.3.analog-stereo.2",
    ) else {
        panic!("valid names")
    };
    assert!(!decode_baseline(&bytes, &config).unwrap().matches(&other));
}

/// SSW2: decoding is strict: every truncation, extension, wrong magic, version, configuration
/// or value is refused with its class.
#[test]
fn test_ssw2_strict_decode() {
    let config = helper_config();
    let (_, bytes) = record();
    for cut in [0, 7, 8, 12, BASELINE_HEADER_LEN - 1, bytes.len() - 1] {
        assert!(
            decode_baseline(&bytes[..cut], &config).is_err(),
            "cut {cut}"
        );
    }
    let mut longer = bytes.clone();
    longer.extend_from_slice(&[0; 4]);
    assert_eq!(
        decode_baseline(&longer, &config).unwrap_err(),
        BaselineError::Malformed
    );
    let huge = vec![0_u8; MAX_BASELINE_BYTES + 1];
    assert_eq!(
        decode_baseline(&huge, &config).unwrap_err(),
        BaselineError::TooLarge
    );
    let mut magic = bytes.clone();
    magic[0] ^= 1;
    assert_eq!(
        decode_baseline(&magic, &config).unwrap_err(),
        BaselineError::Malformed
    );
    for at in [8, 10] {
        let mut version = bytes.clone();
        version[at] ^= 1;
        assert_eq!(
            decode_baseline(&version, &config).unwrap_err(),
            BaselineError::Version
        );
    }
    let other = SonarConfig::new(SampleRate::Hz48000, 18_750, 20_750, 10, 2, 0.05, 100).unwrap();
    assert_eq!(
        decode_baseline(&bytes, &other).unwrap_err(),
        BaselineError::ConfigChanged
    );
    let mut amplitude = bytes.clone();
    amplitude[12 + 5 * 4] ^= 1;
    assert_eq!(
        decode_baseline(&amplitude, &config).unwrap_err(),
        BaselineError::ConfigChanged
    );
    // The noise floor set to zero: the gates refuse the stored values.
    let mut noise = bytes.clone();
    let at = BASELINE_HEADER_LEN - 4;
    noise[at..at + 4].copy_from_slice(&0.0_f32.to_bits().to_le_bytes());
    assert_eq!(
        decode_baseline(&noise, &config).unwrap_err(),
        BaselineError::Rejected
    );
    let mut nan = bytes.clone();
    nan[BASELINE_HEADER_LEN..BASELINE_HEADER_LEN + 4]
        .copy_from_slice(&f32::NAN.to_bits().to_le_bytes());
    assert_eq!(
        decode_baseline(&nan, &config).unwrap_err(),
        BaselineError::Rejected
    );
    // A baseline of another configuration is never encoded under this one.
    let (baseline, _) = record();
    assert_eq!(
        encode_baseline(&baseline, &other, &the_route()).unwrap_err(),
        BaselineError::ConfigChanged
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]
    /// SSW2: arbitrary bytes never panic the decoder.
    #[test]
    fn prop_ssw2_decode_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..3000)) {
        let _ = decode_baseline(&bytes, &helper_config());
    }

    /// SSW2: any single flipped byte of a valid record is refused or decodes to the same route
    /// binding (a flipped fingerprint no longer matches).
    #[test]
    fn prop_ssw2_flipped_byte(at in 0_usize..1404, bit in 0_u8..8) {
        let mut bytes = cached_record().to_vec();
        prop_assume!(at < bytes.len());
        bytes[at] ^= 1 << bit;
        if let Ok(stored) = decode_baseline(&bytes, &helper_config()) {
            let in_fingerprint = (44..52).contains(&at);
            prop_assert_eq!(stored.matches(&the_route()), !in_fingerprint);
        }
    }
}

/// SSW3: the file store writes `sonar-baseline` 0600 in a 0700 `soos` directory it creates, and
/// nothing else is left in it; it reads the record back.
#[test]
fn test_ssw3_file_store_writes_one_owner_only_file() {
    let home = tempfile::tempdir().unwrap();
    let dir = state_dir(None, Some(home.path().to_str().unwrap())).unwrap();
    assert!(dir.ends_with(".local/state/soos"));
    let mut store = FileStore::new(Some(dir.clone()), uid());
    assert_eq!(store.load().unwrap_err(), BaselineError::Missing);
    let (_, bytes) = record();
    store.save(&bytes).unwrap();
    let meta = fs::symlink_metadata(dir.join(BASELINE_FILE_NAME)).unwrap();
    assert!(meta.is_file());
    assert_eq!(meta.mode() & 0o777, 0o600);
    assert_eq!(
        fs::metadata(&dir).unwrap().mode() & 0o777,
        0o700,
        "created owner-only"
    );
    let names: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec![BASELINE_FILE_NAME.to_string()], "no temp left");
    assert_eq!(store.load().unwrap(), bytes);
    // A second save replaces it atomically.
    store.save(&bytes).unwrap();
    assert_eq!(store.load().unwrap(), bytes);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    assert_eq!(
        store.save(&vec![0; MAX_BASELINE_BYTES + 1]).unwrap_err(),
        BaselineError::TooLarge
    );
    assert_eq!(
        state_dir(Some("/x/state"), Some("/home/a")).unwrap(),
        std::path::Path::new("/x/state/soos")
    );
    assert_eq!(state_dir(Some("rel"), Some("also-rel")), None);
    let mut none = FileStore::new(None, uid());
    assert_eq!(none.load().unwrap_err(), BaselineError::NoStateDir);
    assert_eq!(none.save(&bytes).unwrap_err(), BaselineError::NoStateDir);
}

/// SSW3: reading refuses a link, a file open to the group, a too large file and an unsafe
/// directory; writing refuses an unsafe directory.
#[test]
fn test_ssw3_file_store_refuses_unsafe_files() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("soos");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    let path = dir.join(BASELINE_FILE_NAME);
    let mut store = FileStore::new(Some(dir.clone()), uid());
    let (_, bytes) = record();

    let target = root.path().join("elsewhere");
    fs::write(&target, &bytes).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
    symlink(&target, &path).unwrap();
    assert_eq!(store.load().unwrap_err(), BaselineError::Unsafe);
    fs::remove_file(&path).unwrap();

    fs::write(&path, &bytes).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    assert_eq!(store.load().unwrap_err(), BaselineError::Unsafe);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(store.load().unwrap(), bytes);

    fs::write(&path, vec![0; MAX_BASELINE_BYTES + 1]).unwrap();
    assert_eq!(store.load().unwrap_err(), BaselineError::TooLarge);

    let mut other_owner = FileStore::new(Some(dir.clone()), uid().wrapping_add(1));
    assert_eq!(other_owner.load().unwrap_err(), BaselineError::Unsafe);

    fs::set_permissions(&dir, fs::Permissions::from_mode(0o777)).unwrap();
    assert_eq!(store.load().unwrap_err(), BaselineError::Unsafe);
    assert_eq!(store.save(&bytes).unwrap_err(), BaselineError::Unsafe);
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
}

/// SSW3 (review of PR 4): the writer and the reader apply the same rule. A linked ancestor
/// (such as `/home -> var/home`) is followed on both sides; the `soos` directory itself must not
/// be a link on either side.
#[test]
fn test_ssw3_linked_ancestor_allowed_linked_state_dir_refused() {
    let root = tempfile::tempdir().unwrap();
    let real = root.path().join("var-home");
    fs::create_dir(&real).unwrap();
    let home = root.path().join("home");
    symlink(&real, &home).unwrap();
    let (_, bytes) = record();
    let mut store = FileStore::new(Some(home.join(".local/state/soos")), uid());
    store.save(&bytes).unwrap();
    assert_eq!(store.load().unwrap(), bytes);
    assert!(real
        .join(".local/state/soos")
        .join(BASELINE_FILE_NAME)
        .is_file());

    let elsewhere = root.path().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::set_permissions(&elsewhere, fs::Permissions::from_mode(0o700)).unwrap();
    let state = root.path().join("state");
    fs::create_dir(&state).unwrap();
    symlink(&elsewhere, state.join("soos")).unwrap();
    let mut linked = FileStore::new(Some(state.join("soos")), uid());
    assert_eq!(linked.save(&bytes).unwrap_err(), BaselineError::Unsafe);
    assert_eq!(linked.load().unwrap_err(), BaselineError::Unsafe);
    assert_eq!(
        fs::read_dir(&elsewhere).unwrap().count(),
        0,
        "nothing written"
    );
}

/// SSW4 (review of PR 4): `--calibrate` prints the absolute path it saved to, and `--monitor`
/// prints the path it looked at when the baseline is missing (a shell with another
/// `XDG_STATE_HOME` than the user manager uses another file).
#[test]
fn test_ssw4_file_store_paths_printed() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("soos");
    let path = dir.join(BASELINE_FILE_NAME);
    let mut store = FileStore::new(Some(dir), uid());
    let line = format!("baseline path {}", path.display());

    let mut out = Vec::new();
    let code = run(
        Mode::Monitor(Some(1)),
        &mut empty_room(),
        &mut store,
        &mut out,
    );
    let text = String::from_utf8(out).unwrap();
    assert_eq!(code, EXIT_REFUSED, "{text}");
    assert_eq!(text, format!("monitor refused baseline missing\n{line}\n"));

    let mut out = Vec::new();
    let code = run(Mode::Calibrate, &mut empty_room(), &mut store, &mut out);
    let text = String::from_utf8(out).unwrap();
    assert_eq!(code, EXIT_OK, "{text}");
    assert!(text.ends_with(&format!(" saved\n{line}\n")), "{text}");
    assert!(path.is_file());
}

fn run_text(mode: Mode, mock: &mut MockAudio, store: &mut MemoryStore) -> (u8, String) {
    let mut out = Vec::new();
    let code = run(mode, mock, store, &mut out);
    (code, String::from_utf8(out).unwrap())
}

/// SSW4: `--calibrate` saves the baseline; `--monitor` loads it and plays only the ping runs of
/// the monitor (no emission-free calibration run); the self-test saves nothing.
#[test]
fn test_ssw4_calibrate_saves_and_monitor_loads() {
    let mut store = MemoryStore::default();
    let mut mock = empty_room();
    let (code, text) = run_text(Mode::Calibrate, &mut mock, &mut store);
    assert_eq!(code, EXIT_OK, "{text}");
    assert_eq!(
        text,
        "calibration ok pings 32 silences 8 rate 48000 saved\n"
    );
    assert_eq!(store.saves, 1);
    assert!(decode_baseline(store.bytes.as_ref().unwrap(), &helper_config()).is_ok());

    let mut mock = empty_room();
    let (code, text) = run_text(Mode::Monitor(Some(1)), &mut mock, &mut store);
    assert_eq!(code, EXIT_OK, "{text}");
    assert!(text.starts_with("baseline loaded rate 48000\n"), "{text}");
    assert!(text.contains("verdict "), "{text}");
    assert!(
        mock.log.lock().unwrap().runs.iter().all(|pings| *pings),
        "the monitor never records a silent calibration run"
    );
    assert_eq!(store.saves, 1, "the monitor never saves");

    let mut fresh = MemoryStore::default();
    let (code, _) = run_text(Mode::SelfTest, &mut empty_room(), &mut fresh);
    assert_eq!(code, EXIT_OK);
    assert_eq!(fresh.saves, 0);
}

/// SSW4: without a usable baseline the monitor plays nothing and exits refused (the unit does
/// not restart it); a calibration that fails or cannot be saved keeps the old record.
#[test]
fn test_ssw4_monitor_refuses_without_a_usable_baseline() {
    let mut store = MemoryStore::default();
    let mut mock = empty_room();
    let (code, text) = run_text(Mode::Monitor(None), &mut mock, &mut store);
    assert_eq!(
        (code, text.as_str()),
        (EXIT_REFUSED, "monitor refused baseline missing\n")
    );
    assert!(mock.log.lock().unwrap().runs.is_empty(), "nothing played");

    let mut store = MemoryStore::calibrated();
    store.bytes.as_mut().unwrap()[0] ^= 1;
    let mut mock = empty_room();
    let (code, text) = run_text(Mode::Monitor(None), &mut mock, &mut store);
    assert_eq!(
        (code, text.as_str()),
        (EXIT_REFUSED, "monitor refused baseline malformed\n")
    );
    assert!(mock.log.lock().unwrap().runs.is_empty());

    // Another built-in output or input at start: refused, nothing played.
    let other = internal_route_named(
        "alsa_output.pci-0000_00_1f.3.analog-stereo.2",
        "alsa_input.pci-0000_00_1f.3.analog-stereo",
    );
    let guard = EchoAnalyzer::new(&helper_config()).guard_lags();
    let mut mock = MockAudio::new(vec![Ok(other)], vec![vec![(0, MockRoom::empty(guard))]]);
    let mut store = MemoryStore::calibrated();
    let (code, text) = run_text(Mode::Monitor(None), &mut mock, &mut store);
    assert_eq!(
        (code, text.as_str()),
        (EXIT_REFUSED, "monitor refused baseline route-changed\n")
    );
    assert!(mock.log.lock().unwrap().runs.is_empty());

    // A refused calibration saves nothing; a failed save is an I/O failure.
    let mut store = MemoryStore::calibrated();
    let before = store.bytes.clone();
    let mut mock = MockAudio::new(vec![Ok(Route::Refused(RouteRefusal::SinkExternal))], vec![]);
    let (code, _) = run_text(Mode::Calibrate, &mut mock, &mut store);
    assert_eq!(code, EXIT_REFUSED);
    assert_eq!(store.bytes, before);
    let mut store = MemoryStore {
        save_error: Some(BaselineError::Io),
        ..MemoryStore::default()
    };
    let (code, text) = run_text(Mode::Calibrate, &mut empty_room(), &mut store);
    assert_eq!(
        (code, text.as_str()),
        (EXIT_FAILED, "calibration failed baseline io\n")
    );
}

/// SSW4: a route that changes to another built-in output during the monitor stops the emission
/// and reports `Unknown` until the calibrated route comes back (never a verdict on it).
#[test]
fn test_ssw4_monitor_refuses_an_uncalibrated_route_mid_run() {
    let other = internal_route_named(
        "alsa_output.pci-0000_00_1f.3.analog-stereo.2",
        "alsa_input.pci-0000_00_1f.3.analog-stereo",
    );
    let guard = EchoAnalyzer::new(&helper_config()).guard_lags();
    // Start check, first run check: the calibrated route; then the other one.
    let mut mock = MockAudio::new(
        vec![Ok(internal_route()), Ok(other)],
        vec![vec![(0, MockRoom::empty(guard))]],
    );
    let mut store = MemoryStore::calibrated();
    let (code, text) = run_text(Mode::Monitor(Some(1)), &mut mock, &mut store);
    assert_eq!(code, EXIT_OK, "{text}");
    assert!(
        text.contains("verdict unknown route-not-internal"),
        "{text}"
    );
    assert!(mock.log.lock().unwrap().runs.is_empty(), "nothing played");
    assert_eq!(RouteRefusal::NotCalibrated.class(), "route-not-calibrated");
}
