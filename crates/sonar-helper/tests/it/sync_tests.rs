//! SAH6–SAH7: the ping train and the alignment of a ping run on the direct path.

use soos_sonar::{EchoAnalyzer, SonarConfig, MAX_AMPLITUDE};
use soos_sonar_helper::audio::{
    AudioBackend, Emission, PingTrain, MAX_PERIOD_SAMPLES, PINGS_PER_SECOND,
};
use soos_sonar_helper::buffer::{SampleBuf, MAX_BUFFER_SAMPLES};
use soos_sonar_helper::error::{AudioError, SyncError};
use soos_sonar_helper::mock::{internal_route, MockAudio, MockRoom};
use soos_sonar_helper::route::Route;
use soos_sonar_helper::sync::{find_direct_offset, sync_len, FrameCutter, DIRECT_LEAD_LAGS};

fn analyzer() -> EchoAnalyzer {
    EchoAnalyzer::new(&SonarConfig::default())
}

fn route() -> soos_sonar_helper::route::InternalRoute {
    match internal_route() {
        Route::Internal(route) => route,
        Route::Refused(r) => panic!("{r:?}"),
    }
}

/// SAH6: one period is the chirp then zeros, `max(frame, rate / 25)` samples, bounded, at most
/// the DSP amplitude cap.
#[test]
fn test_sah6_ping_train_is_one_bounded_chirp_per_period() {
    let analyzer = analyzer();
    let train = PingTrain::new(&analyzer).unwrap();
    let paced = (48_000 / PINGS_PER_SECOND) as usize;
    assert_eq!(train.period_len(), analyzer.frame_len().max(paced));
    assert!(train.period_len() <= MAX_PERIOD_SAMPLES);
    let chirp = analyzer.chirp().emission();
    assert_eq!(&train.samples()[..chirp.len()], chirp);
    assert!(train.samples()[chirp.len()..].iter().all(|s| *s == 0.0));
    assert!(train
        .samples()
        .iter()
        .all(|s| s.is_finite() && s.abs() <= MAX_AMPLITUDE));
    let debug = format!("{:?}", Emission::Pings(train));
    assert!(debug.contains("period") && !debug.contains('.'), "{debug}");
}

/// SAH7: the alignment finds the direct path of a simulated run and cuts frames with the
/// direct path `DIRECT_LEAD_LAGS` in.
#[test]
fn test_sah7_alignment_places_the_direct_path() {
    let analyzer = analyzer();
    let train = PingTrain::new(&analyzer).unwrap();
    let period = train.period_len();
    for latency in [0_usize, 100, 1_000, 7_013, 12_345] {
        let mut room = MockRoom::empty(analyzer.guard_lags());
        room.latency = latency;
        let mut mock = MockAudio::new(vec![Ok(internal_route())], vec![vec![(0, room)]]);
        let mut capture = mock
            .start(&route(), &Emission::Pings(train.clone()), 200_000)
            .unwrap();
        let mut warm = SampleBuf::new(MAX_BUFFER_SAMPLES).unwrap();
        for _ in 0..8 {
            capture.read(warm.as_mut_slice()).unwrap();
        }
        let mut cutter = FrameCutter::align(capture.as_mut(), &analyzer, period).unwrap();
        for _ in 0..5 {
            let frame = cutter.next_frame(capture.as_mut()).unwrap();
            assert_eq!(frame.len(), analyzer.frame_len());
            let profile = analyzer.analyze(frame).unwrap();
            assert!(
                profile.direct_lag().abs_diff(DIRECT_LEAD_LAGS) <= 1,
                "latency {latency}: direct at {}",
                profile.direct_lag()
            );
        }
    }
}

/// SAH7: silence, clipping and a short buffer are typed alignment failures.
#[test]
fn test_sah7_alignment_failures_are_typed() {
    let analyzer = analyzer();
    let period = PingTrain::new(&analyzer).unwrap().period_len();
    let len = sync_len(period, analyzer.frame_len());
    assert_eq!(
        find_direct_offset(&analyzer, &vec![0.0; len], period),
        Err(SyncError::MicrophoneSilent)
    );
    assert_eq!(
        find_direct_offset(&analyzer, &vec![1.0; len], period),
        Err(SyncError::Clipped)
    );
    assert_eq!(
        find_direct_offset(&analyzer, &vec![0.01; len - 1], period),
        Err(SyncError::BadFrame)
    );
    assert_eq!(
        find_direct_offset(&analyzer, &vec![f32::NAN; len], period),
        Err(SyncError::BadFrame)
    );
}

/// SAH9: a run never reads past its sample budget; buffers are bounded and wipe themselves.
#[test]
fn test_sah9_runs_and_buffers_are_bounded() {
    let analyzer = analyzer();
    let room = MockRoom::empty(analyzer.guard_lags());
    let mut mock = MockAudio::new(vec![Ok(internal_route())], vec![vec![(0, room)]]);
    let mut capture = mock.start(&route(), &Emission::Silence, 10).unwrap();
    let mut out = [0.0_f32; 8];
    capture.read(&mut out).unwrap();
    assert_eq!(capture.read(&mut out), Err(AudioError::RunExpired));

    assert_eq!(SampleBuf::new(0).unwrap_err(), AudioError::BadEmission);
    assert_eq!(
        SampleBuf::new(MAX_BUFFER_SAMPLES + 1).unwrap_err(),
        AudioError::BadEmission
    );
    let mut buf = SampleBuf::new(4).unwrap();
    buf.as_mut_slice()
        .copy_from_slice(&[0.5, -0.25, 0.125, 1.0]);
    buf.wipe();
    assert_eq!(buf.as_slice(), &[0.0; 4]);
    assert_eq!(buf.len(), 4);
    let debug = format!("{buf:?}");
    assert_eq!(debug, "SampleBuf { len: 4 }");
}
