//! SPI10 (GitHub #819 PR 3): the helper's link to the daemon. The frame is exactly the one the
//! daemon decodes (`soos_protocol::sonar`), the pacer sends a change at once (at most every
//! 250 ms) and repeats the verdict every second with a growing sequence, the sender thread writes
//! each frame on its own Unix socket connection, survives a missing daemon and stops within a
//! bound, and `--monitor` forwards exactly the
//! reports it prints while the other modes forward nothing. No sound device is opened.

use std::io::Read;
use std::os::unix::net::UnixListener;
use std::time::{Duration, Instant};

use soos_protocol::message::{decode_client_message, MessageError};
use soos_protocol::sonar::{decode_sonar_report, SonarUnknownCause, SonarVerdict};
use soos_sonar::EchoAnalyzer;
use soos_sonar_helper::cli::{run_forwarding, Mode, EXIT_OK};
use soos_sonar_helper::flow::helper_config;
use soos_sonar_helper::link::{
    frame, DaemonLink, Pacer, CONNECT_TIMEOUT_MS, DAEMON_SOCKET, FRAME_LEN, HEARTBEAT_MS,
    MIN_GAP_MS, REPORT_TAG, SHUTDOWN_TIMEOUT_MS, WRITE_TIMEOUT_MS,
};
use soos_sonar_helper::message::{ReportUnknown, ReportVerdict, SonarReport};
use soos_sonar_helper::mock::{internal_route, MemoryStore, MockAudio, MockRoom};

fn all_verdicts() -> Vec<(ReportVerdict, SonarVerdict)> {
    vec![
        (ReportVerdict::Present, SonarVerdict::Present),
        (ReportVerdict::Absent, SonarVerdict::Absent),
        (ReportVerdict::Approaching, SonarVerdict::Approaching),
        (ReportVerdict::Leaving, SonarVerdict::Leaving),
        (
            ReportVerdict::Unknown(ReportUnknown::Settling),
            SonarVerdict::Unknown(SonarUnknownCause::Settling),
        ),
        (
            ReportVerdict::Unknown(ReportUnknown::WrongLength),
            SonarVerdict::Unknown(SonarUnknownCause::WrongLength),
        ),
        (
            ReportVerdict::Unknown(ReportUnknown::NonFinite),
            SonarVerdict::Unknown(SonarUnknownCause::NonFinite),
        ),
        (
            ReportVerdict::Unknown(ReportUnknown::Clipped),
            SonarVerdict::Unknown(SonarUnknownCause::Clipped),
        ),
        (
            ReportVerdict::Unknown(ReportUnknown::Silent),
            SonarVerdict::Unknown(SonarUnknownCause::Silent),
        ),
        (
            ReportVerdict::Unknown(ReportUnknown::OutputChanged),
            SonarVerdict::Unknown(SonarUnknownCause::OutputChanged),
        ),
        (
            ReportVerdict::Unknown(ReportUnknown::RouteNotInternal),
            SonarVerdict::Unknown(SonarUnknownCause::RouteNotInternal),
        ),
        (
            ReportVerdict::Unknown(ReportUnknown::AudioUnavailable),
            SonarVerdict::Unknown(SonarUnknownCause::AudioUnavailable),
        ),
    ]
}

#[test]
fn test_spi10_frame_matches_the_daemon_decoder() {
    assert_eq!(DAEMON_SOCKET, "/run/soos/daemon.sock");
    assert_eq!(FRAME_LEN, soos_protocol::sonar::SONAR_REPORT_FRAME_LEN);
    assert_eq!(REPORT_TAG, soos_protocol::sonar::MESSAGE_TAG_SONAR_REPORT);
    for (i, (ours, theirs)) in all_verdicts().into_iter().enumerate() {
        let report = SonarReport {
            seq: (i as u32).wrapping_mul(0x0101_0101) ^ 0x8000_0000,
            verdict: ours,
        };
        let bytes = frame(&report);
        assert_eq!(&bytes[..4], &[0, 0, 0, 9]);
        let decoded = decode_sonar_report(&bytes[4..]).unwrap();
        assert_eq!(decoded.seq, report.seq);
        assert_eq!(decoded.verdict, theirs);
        assert_eq!(
            bytes,
            soos_protocol::sonar::SonarReport {
                seq: report.seq,
                verdict: theirs
            }
            .encode_frame()
        );
        assert_eq!(
            decode_client_message(&bytes[4..]),
            Err(MessageError::UnknownTag(REPORT_TAG))
        );
    }
}

#[test]
fn test_spi10_pacer_sends_changes_and_heartbeats() {
    let mut pacer = Pacer::new();
    assert_eq!(pacer.wait_ms(0), None, "nothing before the first verdict");
    assert_eq!(pacer.take(0), None);
    pacer.offer(ReportVerdict::Present);
    let first = pacer.take(10).unwrap();
    assert_eq!(first.verdict, ReportVerdict::Present);
    assert_eq!(pacer.take(11), None);
    // Repeated every second.
    assert_eq!(pacer.wait_ms(10 + HEARTBEAT_MS - 1), Some(1));
    let beat = pacer.take(10 + HEARTBEAT_MS).unwrap();
    assert_eq!(beat.verdict, ReportVerdict::Present);
    assert!(beat.seq > first.seq, "the sequence grows");
    // A change goes out after the minimum gap, not before.
    pacer.offer(ReportVerdict::Leaving);
    let t = 10 + HEARTBEAT_MS;
    assert_eq!(pacer.take(t + MIN_GAP_MS - 1), None);
    let change = pacer.take(t + MIN_GAP_MS).unwrap();
    assert_eq!(change.verdict, ReportVerdict::Leaving);
    assert!(change.seq > beat.seq);
    // The same verdict offered again is no change.
    pacer.offer(ReportVerdict::Leaving);
    assert_eq!(pacer.take(t + MIN_GAP_MS * 2), None);
    // At most four frames per second whatever the monitor does.
    let mut pacer = Pacer::new();
    let mut sent = 0;
    for ms in 0..1000 {
        pacer.offer(if ms % 2 == 0 {
            ReportVerdict::Present
        } else {
            ReportVerdict::Absent
        });
        if pacer.take(ms).is_some() {
            sent += 1;
        }
    }
    assert!(sent <= 4, "{sent} frames in one second");
}

#[test]
fn test_spi10_link_writes_one_frame_per_connection_and_survives_a_missing_daemon() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.sock");
    // No daemon yet: offers never block and nothing panics.
    let link = DaemonLink::spawn(path.clone()).unwrap();
    link.offer(ReportVerdict::Present);
    std::thread::sleep(Duration::from_millis(50));
    let listener = UnixListener::bind(&path).unwrap();
    link.offer(ReportVerdict::Approaching);
    let mut seqs = Vec::new();
    let start = Instant::now();
    while seqs.len() < 2 && start.elapsed() < Duration::from_secs(5) {
        let (mut conn, _) = listener.accept().unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        // The whole connection is exactly one frame: the helper closes it right after, so it
        // never holds one of the owner's per-UID connection slots between two reports.
        let mut all = Vec::new();
        conn.read_to_end(&mut all).unwrap();
        assert_eq!(
            all.len(),
            FRAME_LEN,
            "one frame, then the connection is closed"
        );
        let report = decode_sonar_report(&all[4..]).unwrap();
        assert_eq!(report.verdict, SonarVerdict::Approaching);
        seqs.push(report.seq);
    }
    assert_eq!(seqs.len(), 2, "the verdict is repeated (heartbeat)");
    assert!(seqs[1] > seqs[0], "the sequence grows");
    drop(link);
}

/// SPI10: dropping the link is bounded, with a daemon that never accepts or reads and with no
/// daemon at all.
#[test]
fn test_spi10_link_shutdown_is_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.sock");
    let _listener = UnixListener::bind(&path).unwrap();
    let link = DaemonLink::spawn(path.clone()).unwrap();
    link.offer(ReportVerdict::Present);
    std::thread::sleep(Duration::from_millis(100));
    let start = Instant::now();
    drop(link);
    assert!(
        start.elapsed() <= Duration::from_millis(SHUTDOWN_TIMEOUT_MS + 500),
        "drop waited {:?}",
        start.elapsed()
    );
    assert_eq!(
        (CONNECT_TIMEOUT_MS, WRITE_TIMEOUT_MS, SHUTDOWN_TIMEOUT_MS),
        (250, 250, 1_000),
        "the stop outlasts one bounded connect and write"
    );
    let link = DaemonLink::spawn(dir.path().join("missing.sock")).unwrap();
    link.offer(ReportVerdict::Absent);
    std::thread::sleep(Duration::from_millis(100));
    let start = Instant::now();
    drop(link);
    assert!(start.elapsed() <= Duration::from_millis(SHUTDOWN_TIMEOUT_MS + 500));
}

#[test]
fn test_spi10_monitor_forwards_what_it_prints_and_other_modes_forward_nothing() {
    let guard = EchoAnalyzer::new(&helper_config()).guard_lags();
    let mut mock = MockAudio::new(
        vec![Ok(internal_route())],
        vec![vec![(0, MockRoom::empty(guard))]],
    );
    let mut out = Vec::new();
    let mut forwarded = Vec::new();
    // GitHub #819 PR 4: `--monitor` loads the baseline `--calibrate` saved (setup only).
    let mut store = MemoryStore::calibrated();
    let code = run_forwarding(
        Mode::Monitor(Some(1)),
        &mut mock,
        &mut store,
        &mut out,
        &mut |r| {
            forwarded.push(r);
        },
    );
    let text = String::from_utf8(out).unwrap();
    assert_eq!(code, EXIT_OK, "{text}");
    let printed: Vec<&str> = text.lines().filter(|l| l.starts_with("verdict ")).collect();
    assert!(!forwarded.is_empty());
    assert_eq!(
        printed,
        forwarded.iter().map(SonarReport::line).collect::<Vec<_>>(),
        "every printed verdict is forwarded"
    );
    for mode in [Mode::SelfTest, Mode::Calibrate, Mode::CheckRoute] {
        let mut mock = MockAudio::new(
            vec![Ok(internal_route())],
            vec![vec![(0, MockRoom::empty(guard))]],
        );
        let mut count = 0;
        let mut store = MemoryStore::calibrated();
        let _ = run_forwarding(mode, &mut mock, &mut store, &mut Vec::new(), &mut |_| {
            count += 1
        });
        assert_eq!(count, 0, "{mode:?} forwards nothing");
    }
}
