//! STW13: progress markers of `scripts/setup.sh`, the bounded line splitter, the output relay
//! and the step a failed run is attributed to.

use std::io::{self, Cursor, Write};

use soos_setup_tui::command::SetupOutcome;
use soos_setup_tui::progress::{
    failure_step, parse_marker, relay, LineSplitter, RunReport, StepStatus, Verdict, MAX_LINE_BYTES,
};
use soos_setup_tui::steps::Step;

/// STW13: every phase label setup.sh prints maps to its step; other lines are ignored and the
/// text after the label is never needed.
#[test]
fn test_stw13_markers_map_to_steps() {
    use Step::*;
    let cases = [
        (
            "[DONE] packages: installed a b (kept on any later failure)",
            Packages,
            Verdict::Done,
        ),
        ("[FAIL] packages", Packages, Verdict::Failed),
        ("[DONE] toolchain", Toolchain, Verdict::Done),
        ("[FAIL] build", Build, Verdict::Failed),
        ("[DONE] build: /home/u/target/release", Build, Verdict::Done),
        ("[DONE] system", System, Verdict::Done),
        ("[FAIL] system", System, Verdict::Failed),
        (
            "[DONE] access: alice is in the soos group",
            Access,
            Verdict::Done,
        ),
        ("[SKIP] presence: unchanged", Presence, Verdict::Skipped),
        ("[DONE] lock widget: on", LockScreen, Verdict::Done),
        (
            "[SKIP] lock screen (GNOME): extension missing",
            LockScreen,
            Verdict::Skipped,
        ),
        ("[DONE] verify: daemon ready", DaemonCheck, Verdict::Done),
        ("[FAIL] verify", DaemonCheck, Verdict::Failed),
        (
            "[FAIL] enrollment: retry at the PC",
            Enrollment,
            Verdict::Failed,
        ),
        (
            "[DONE] enrollment: alice enrolled",
            Enrollment,
            Verdict::Done,
        ),
        ("[DONE] companion config: written", Companion, Verdict::Done),
        (
            "[SKIP] companion units: linger",
            Companion,
            Verdict::Skipped,
        ),
        ("[FAIL] companion", Companion, Verdict::Failed),
        ("[DONE] push sender: on", Companion, Verdict::Done),
        ("[FAIL] camera view (daemon)", Companion, Verdict::Failed),
    ];
    for (line, step, verdict) in cases {
        assert_eq!(parse_marker(line), Some((step, verdict)), "{line}");
    }
    for line in [
        "",
        "[INFO]  Building",
        "[DONE] state",
        "[FAIL] state",
        "[FAIL] preflight: cargo not found",
        "[PLAN] build: will run - cargo build",
        "[DONE]packages",
        " [DONE] packages",
        "[DONE] package",
        "[DONE] companion code 123456",
        "[done] packages",
    ] {
        assert_eq!(parse_marker(line), None, "{line:?}");
    }
}

/// STW13: a report keeps the strongest status per step; a newer run replaces only the steps it
/// reported.
#[test]
fn test_stw13_report_keeps_the_strongest_status_and_merges() {
    let mut r = RunReport::new();
    assert!(Step::ALL
        .iter()
        .all(|s| r.status(*s) == StepStatus::Pending));
    assert_eq!(r.completed(), 0);
    assert!(r.record(Step::Companion, Verdict::Skipped));
    assert!(r.record(Step::Companion, Verdict::Done));
    assert!(!r.record(Step::Companion, Verdict::Skipped));
    assert!(r.record(Step::Companion, Verdict::Failed));
    assert!(!r.record(Step::Companion, Verdict::Done));
    assert_eq!(r.status(Step::Companion), StepStatus::Failed);
    assert!(r.record(Step::Build, Verdict::Done));
    assert!(r.record(Step::Presence, Verdict::Skipped));
    assert_eq!(r.completed(), 2, "done and skipped count, failed does not");
    assert_eq!(r.first_failed(), Some(Step::Companion));

    let mut newer = RunReport::new();
    newer.record(Step::Companion, Verdict::Done);
    r.merge(&newer);
    assert_eq!(r.status(Step::Companion), StepStatus::Done);
    assert_eq!(
        r.status(Step::Build),
        StepStatus::Done,
        "unreported steps are kept"
    );
    assert_eq!(r.first_failed(), None);
}

/// STW13: lines are split on newlines, bounded, and an over-long line is dropped whole.
#[test]
fn test_stw13_line_splitter_is_bounded() {
    let mut s = LineSplitter::new();
    let mut lines = Vec::new();
    s.push(b"[DONE] buil", |l| lines.push(l.to_string()));
    assert!(lines.is_empty(), "no line before its newline");
    s.push(b"d\n[FAIL] sys", |l| lines.push(l.to_string()));
    s.push(b"tem\r\nno newline", |l| lines.push(l.to_string()));
    assert_eq!(lines, ["[DONE] build", "[FAIL] system"]);

    let mut s = LineSplitter::new();
    let mut lines = Vec::new();
    let long = vec![b'x'; MAX_LINE_BYTES + 10];
    s.push(&long, |l| lines.push(l.to_string()));
    s.push(b"[DONE] build\n[DONE] system\n", |l| {
        lines.push(l.to_string())
    });
    assert_eq!(
        lines,
        ["[DONE] system"],
        "the over-long line is dropped up to its newline"
    );
    s.push(&[0xff, 0xfe, b'\n'], |l| lines.push(l.to_string()));
    assert_eq!(lines.len(), 1, "a line that is not UTF-8 is ignored");
}

/// A writer that fails after `limit` bytes.
struct FailingWriter {
    written: Vec<u8>,
    limit: usize,
}

impl Write for FailingWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.written.len() + buf.len() > self.limit {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"));
        }
        self.written.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// STW13: the relay copies every byte (a prompt without a newline included), records the
/// markers, reports each change, and keeps reading after the terminal write fails.
#[test]
fn test_stw13_relay_copies_everything_and_records_markers() {
    let input = b"[INFO]  start\n[DONE] toolchain\n[DONE] build: /t\nPassword: ";
    let mut out = Vec::new();
    let mut report = RunReport::new();
    let mut changes = Vec::new();
    relay(Cursor::new(&input[..]), &mut out, &mut report, |s, st| {
        changes.push((s, st));
    })
    .unwrap();
    assert_eq!(out, input, "byte-for-byte copy");
    assert_eq!(
        changes,
        [
            (Step::Toolchain, StepStatus::Done),
            (Step::Build, StepStatus::Done)
        ]
    );

    let input = b"[DONE] toolchain\nlots of output that the terminal never gets\n[FAIL] build\n";
    let mut out = FailingWriter {
        written: Vec::new(),
        limit: 20,
    };
    let mut report = RunReport::new();
    relay(Cursor::new(&input[..]), &mut out, &mut report, |_, _| {}).unwrap();
    assert_eq!(
        report.status(Step::Build),
        StepStatus::Failed,
        "the whole output is read after the write error"
    );
}

/// STW13: the failed step comes from the exit code first, then from the report.
#[test]
fn test_stw13_failure_step() {
    let empty = RunReport::new();
    let mut build_failed = RunReport::new();
    build_failed.record(Step::Build, Verdict::Failed);
    let o = SetupOutcome::from_exit;
    assert_eq!(failure_step(o(Some(0)), &build_failed), None);
    assert_eq!(failure_step(o(Some(3)), &empty), Some(Step::Enrollment));
    assert_eq!(failure_step(o(Some(5)), &empty), Some(Step::Companion));
    assert_eq!(failure_step(o(Some(40)), &empty), Some(Step::Build));
    assert_eq!(failure_step(o(Some(4)), &empty), Some(Step::System));
    assert_eq!(failure_step(o(Some(70)), &empty), Some(Step::DaemonCheck));
    let mut enroll_not_ready = RunReport::new();
    enroll_not_ready.record(Step::Enrollment, Verdict::Failed);
    assert_eq!(
        failure_step(o(Some(70)), &enroll_not_ready),
        Some(Step::Enrollment)
    );
    assert_eq!(failure_step(o(Some(1)), &build_failed), Some(Step::Build));
    assert_eq!(failure_step(o(Some(1)), &empty), None);
    assert_eq!(failure_step(o(None), &empty), None);
    assert_eq!(failure_step(o(Some(2)), &empty), None);
}
