//! SAH13: the command line prints only result classes and bounded numbers.

use soos_sonar::EchoAnalyzer;
use soos_sonar_helper::cli::{parse_args, run, Mode, EXIT_FAILED, EXIT_OK, EXIT_REFUSED, USAGE};
use soos_sonar_helper::error::AudioError;
use soos_sonar_helper::flow::helper_config;
use soos_sonar_helper::mock::{internal_route, MemoryStore, MockAudio, MockRoom};
use soos_sonar_helper::route::{Route, RouteRefusal};

fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| (*w).to_string()).collect()
}

fn empty_room_mock(route: Result<Route, AudioError>) -> MockAudio {
    let guard = EchoAnalyzer::new(&helper_config()).guard_lags();
    MockAudio::new(vec![route], vec![vec![(0, MockRoom::empty(guard))]])
}

fn run_text(mode: Mode, mock: &mut MockAudio) -> (u8, String) {
    let mut out = Vec::new();
    // GitHub #819 PR 4: `--monitor` loads the baseline `--calibrate` saved (setup only).
    let mut store = MemoryStore::calibrated();
    let code = run(mode, mock, &mut store, &mut out);
    (code, String::from_utf8(out).unwrap())
}

/// Lines carry classes and integer counts only: no decimal point, so no level or SNR.
fn assert_no_levels(text: &str) {
    for line in text.lines() {
        assert!(!line.contains('.'), "{line}");
        assert!(line.len() < 80, "{line}");
    }
}

/// SAH13: exactly one mode; `--seconds` only with `--monitor` and bounded.
#[test]
fn test_sah13_arguments() {
    assert_eq!(parse_args(&args(&["--check-route"])), Ok(Mode::CheckRoute));
    assert_eq!(parse_args(&args(&["--self-test"])), Ok(Mode::SelfTest));
    assert_eq!(parse_args(&args(&["--calibrate"])), Ok(Mode::Calibrate));
    assert_eq!(parse_args(&args(&["--monitor"])), Ok(Mode::Monitor(None)));
    assert_eq!(
        parse_args(&args(&["--seconds", "30", "--monitor"])),
        Ok(Mode::Monitor(Some(30)))
    );
    for bad in [
        &[][..],
        &["--self-test", "--calibrate"][..],
        &["--monitor", "--seconds"][..],
        &["--monitor", "--seconds", "0"][..],
        &["--monitor", "--seconds", "86401"][..],
        &["--monitor", "--seconds", "1", "--seconds", "2"][..],
        &["--calibrate", "--seconds", "5"][..],
        &["--output", "/tmp/audio.raw"][..],
    ] {
        assert!(parse_args(&args(bad)).is_err(), "{bad:?}");
    }
    assert!(USAGE.contains("pets"));
}

/// SAH13: the route check plays nothing and prints the class.
#[test]
fn test_sah13_check_route_output() {
    let mut mock = empty_room_mock(Ok(internal_route()));
    assert_eq!(
        run_text(Mode::CheckRoute, &mut mock),
        (EXIT_OK, "route internal\n".to_string())
    );
    assert!(mock.log.lock().unwrap().runs.is_empty());
    let mut mock = empty_room_mock(Ok(Route::Refused(RouteRefusal::SinkExternal)));
    assert_eq!(
        run_text(Mode::CheckRoute, &mut mock),
        (
            EXIT_REFUSED,
            "route refused route output-external\n".to_string()
        )
    );
}

/// SAH13: self-test, calibration and monitor print classes and counts only.
#[test]
fn test_sah13_flow_output_has_no_levels() {
    let mut mock = empty_room_mock(Ok(internal_route()));
    let (code, text) = run_text(Mode::SelfTest, &mut mock);
    assert_eq!(code, EXIT_OK);
    assert_eq!(text, "self-test ok pings 16 silences 4 rate 48000\n");

    let mut mock = empty_room_mock(Ok(internal_route()));
    let (code, text) = run_text(Mode::Calibrate, &mut mock);
    assert_eq!(code, EXIT_OK);
    assert_no_levels(&text);

    let mut mock = empty_room_mock(Ok(internal_route()));
    let (code, text) = run_text(Mode::Monitor(Some(1)), &mut mock);
    assert_eq!(code, EXIT_OK, "{text}");
    assert!(text.contains("verdict "), "{text}");
    assert!(text.ends_with("monitor done\n"), "{text}");
    assert_no_levels(&text);

    let mut mock = empty_room_mock(Ok(Route::Refused(RouteRefusal::SourceUnknown)));
    let (code, text) = run_text(Mode::Calibrate, &mut mock);
    assert_eq!(code, EXIT_REFUSED);
    assert_eq!(
        text,
        "calibration refused route input-not-internal-microphone\n"
    );

    let mut mock = empty_room_mock(Err(AudioError::NotFound));
    let (code, text) = run_text(Mode::SelfTest, &mut mock);
    assert_eq!(code, EXIT_FAILED);
    assert_eq!(text, "self-test failed audio tool-not-found\n");
}
