//! STW18–STW19: a failed face enrollment is retried alone (`setup.sh --only-phase enrollment`),
//! every other failure keeps the full idempotent re-run; the result screen shows camera tips
//! (third slice of GitHub #707, spec `AI/architect_spec_setup_phase_retry.md`).

use ratatui::backend::TestBackend;
use ratatui::Terminal;

use soos_setup_tui::answers::parse_answers;
use soos_setup_tui::command::enrollment_retry_args;
use soos_setup_tui::flow::{Choice, FlowState, MAX_ATTEMPTS};
use soos_setup_tui::progress::{RunReport, StepStatus, Verdict};
use soos_setup_tui::steps::Step;
use soos_setup_tui::ui::render;
use soos_setup_tui::wizard::{Action, Key, RetryScope, Screen, Wizard, MAX_FAILED_RUNS};
use soos_setup_tui::WizardError;

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn report(markers: &[(Step, Verdict)]) -> RunReport {
    let mut r = RunReport::new();
    for (s, v) in markers {
        r.record(*s, *v);
    }
    r
}

/// The wizard after its first run, with every default kept (Normal mode).
fn ran() -> Wizard {
    let mut w = Wizard::new("scripts/setup.sh");
    w.handle(Key::Enter);
    while let Screen::Question(_) = w.screen() {
        w.handle(Key::Enter);
    }
    assert_eq!(w.handle(Key::Enter), Action::Run(args(&["--yes"])));
    w
}

fn enrollment_failed() -> RunReport {
    report(&[
        (Step::Build, Verdict::Done),
        (Step::System, Verdict::Done),
        (Step::DaemonCheck, Verdict::Done),
        (Step::Enrollment, Verdict::Failed),
    ])
}

fn screen(w: &Wizard) -> String {
    let (width, height) = (110, 34);
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|f| render(f, w)).unwrap();
    let buffer = terminal.backend().buffer().clone();
    let mut out = String::new();
    for y in 0..height {
        for x in 0..width {
            out.push_str(buffer[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

/// STW18: the enrollment retry command is exactly `--yes --only-phase enrollment`, plus a
/// validated `--user`; no other answer reaches it.
#[test]
fn test_stw18_enrollment_retry_args() {
    let none = parse_answers("").unwrap();
    assert_eq!(
        enrollment_retry_args(&none).unwrap(),
        ["--yes", "--only-phase", "enrollment"]
    );
    let full = parse_answers(
        "user = \"alice\"\npresence = false\nlock_widget = false\ncompanion = false\n",
    )
    .unwrap();
    assert_eq!(
        enrollment_retry_args(&full).unwrap(),
        ["--yes", "--only-phase", "enrollment", "--user", "alice"],
        "only the account reaches the enrollment-only run"
    );
    let companion = parse_answers(
        "tailscale_login = \"alice@example.com\"\nrp_id = \"pc.tail1234.ts.net\"\nfunnel = true\n",
    )
    .unwrap();
    assert_eq!(
        enrollment_retry_args(&companion).unwrap(),
        ["--yes", "--only-phase", "enrollment"]
    );
    let bad = parse_answers("user = \"Bad;Name\"\n").unwrap();
    assert_eq!(
        enrollment_retry_args(&bad),
        Err(WizardError::InvalidValue { field: "user" })
    );
}

/// STW18: after exit 3 (every other phase finished) retry runs the enrollment alone; a new
/// exit 3 is a new attempt of the same step; success finishes the flow with exit 0.
#[test]
fn test_stw18_enrollment_failure_retries_enrollment_only() {
    let mut w = ran();
    assert_eq!(w.retry_scope(), None, "no scope while running");
    w.run_finished(Some(3), &enrollment_failed());
    assert_eq!(w.screen(), Screen::Result);
    assert_eq!(w.retry_scope(), Some(RetryScope::Enrollment));
    assert_eq!(w.choices(), [Choice::Retry, Choice::Skip, Choice::Abort]);
    let only = Action::Run(args(&["--yes", "--only-phase", "enrollment"]));
    assert_eq!(
        w.handle(Key::Enter),
        only,
        "retry runs the enrollment alone"
    );
    assert_eq!(w.screen(), Screen::Running);

    w.run_finished(
        Some(3),
        &report(&[
            (Step::DaemonCheck, Verdict::Done),
            (Step::Enrollment, Verdict::Failed),
        ]),
    );
    assert_eq!(
        w.flow().state(),
        FlowState::AwaitingChoice {
            step: Step::Enrollment,
            attempts: 2
        }
    );
    assert_eq!(w.report().status(Step::Build), StepStatus::Done);
    assert_eq!(w.handle(Key::Char('r')), only);

    w.run_finished(
        Some(0),
        &report(&[
            (Step::DaemonCheck, Verdict::Done),
            (Step::Enrollment, Verdict::Done),
        ]),
    );
    assert_eq!(w.screen(), Screen::Done);
    assert_eq!(w.flow().state(), FlowState::Finished);
    assert_eq!(w.handle(Key::Enter), Action::Quit(0));
}

/// STW18: the caps still apply to the enrollment-only retry: 3 attempts of the step, then only
/// skip or abort; a skip after exit 3 ends without a run.
#[test]
fn test_stw18_enrollment_retry_is_bounded() {
    let mut w = ran();
    for attempt in 1..=MAX_ATTEMPTS {
        w.run_finished(Some(3), &enrollment_failed());
        assert_eq!(
            w.flow().state(),
            FlowState::AwaitingChoice {
                step: Step::Enrollment,
                attempts: attempt
            }
        );
        if attempt < MAX_ATTEMPTS {
            assert_eq!(
                w.handle(Key::Char('r')),
                Action::Run(args(&["--yes", "--only-phase", "enrollment"]))
            );
        }
    }
    assert_eq!(w.choices(), [Choice::Skip, Choice::Abort]);
    assert_eq!(w.handle(Key::Char('r')), Action::None);
    assert_eq!(
        w.handle(Key::Char('s')),
        Action::None,
        "no run after exit 3"
    );
    assert_eq!(w.screen(), Screen::Done);
    assert_eq!(w.skipped(), [Step::Enrollment]);

    // The session cap counts enrollment-only runs too (two steps failing in turn).
    let build = report(&[(Step::Build, Verdict::Failed)]);
    let mut w = ran();
    for run in 1..=MAX_FAILED_RUNS {
        if run % 2 == 1 {
            w.run_finished(Some(40), &build);
            assert_eq!(w.retry_scope(), Some(RetryScope::FullRun));
            if run < MAX_FAILED_RUNS {
                assert_eq!(w.handle(Key::Char('r')), Action::Run(args(&["--yes"])));
            }
        } else {
            w.run_finished(Some(3), &enrollment_failed());
            assert_eq!(w.retry_scope(), Some(RetryScope::Enrollment));
            if run < MAX_FAILED_RUNS {
                assert_eq!(
                    w.handle(Key::Char('r')),
                    Action::Run(args(&["--yes", "--only-phase", "enrollment"]))
                );
            }
        }
    }
    assert_eq!(w.failed_runs(), MAX_FAILED_RUNS);
    assert!(
        !w.choices().contains(&Choice::Retry),
        "no run after the cap"
    );
    assert_eq!(w.handle(Key::Char('r')), Action::None);
}

/// STW18: every other failure keeps the full idempotent re-run: a core step, the daemon not
/// ready after the enrollment (exit 70), and a failed enrollment-only run that is not exit 3.
#[test]
fn test_stw18_other_failures_keep_the_full_retry() {
    let mut w = ran();
    w.run_finished(Some(40), &report(&[(Step::Build, Verdict::Failed)]));
    assert_eq!(w.retry_scope(), Some(RetryScope::FullRun));
    assert_eq!(w.handle(Key::Char('r')), Action::Run(args(&["--yes"])));

    w.run_finished(Some(70), &enrollment_failed());
    assert_eq!(
        w.flow().state(),
        FlowState::AwaitingChoice {
            step: Step::Enrollment,
            attempts: 1
        }
    );
    assert_eq!(
        w.retry_scope(),
        Some(RetryScope::FullRun),
        "exit 70: the daemon is not ready, the full run checks it again"
    );
    assert_eq!(w.handle(Key::Char('r')), Action::Run(args(&["--yes"])));

    w.run_finished(Some(3), &enrollment_failed());
    assert_eq!(
        w.handle(Key::Char('r')),
        Action::Run(args(&["--yes", "--only-phase", "enrollment"]))
    );
    w.run_finished(Some(2), &RunReport::new());
    assert_eq!(
        w.flow().state(),
        FlowState::AwaitingChoice {
            step: Step::Enrollment,
            attempts: 3
        }
    );
    assert_eq!(w.retry_scope(), Some(RetryScope::FullRun));
    assert_eq!(w.choices(), [Choice::Skip, Choice::Abort]);

    // A skip of the companion after a full run keeps the full command as its base.
    let mut w = ran();
    w.run_finished(Some(3), &enrollment_failed());
    w.handle(Key::Char('r'));
    w.run_finished(Some(1), &report(&[(Step::Companion, Verdict::Failed)]));
    assert_eq!(w.retry_scope(), Some(RetryScope::FullRun));
    assert_eq!(
        w.handle(Key::Char('s')),
        Action::Run(args(&["--yes", "--no-remote"])),
        "the skip changes the full command, never the enrollment-only one"
    );
}

/// STW19: the result screen of a failed enrollment shows the camera tips and the
/// enrollment-only retry; another failed step shows neither.
#[test]
fn test_stw19_enrollment_result_shows_camera_tips() {
    let mut w = ran();
    w.run_finished(Some(3), &enrollment_failed());
    let s = screen(&w);
    for needle in [
        "Face enrollment failed",
        "Camera tips",
        "arm's length",
        "light in front of you",
        "Retry enrollment only (the other steps are kept)",
        "Skip this step",
        "[!] Face enrollment",
        "[x] System install",
    ] {
        assert!(s.contains(needle), "{needle} missing:\n{s}");
    }
    assert!(!s.contains("run setup again"), "{s}");

    let mut w = ran();
    w.run_finished(Some(40), &report(&[(Step::Build, Verdict::Failed)]));
    let s = screen(&w);
    assert!(s.contains("Retry: run setup again"), "{s}");
    assert!(!s.contains("Camera tips"), "{s}");
    assert!(!s.contains("Retry enrollment only"), "{s}");
}
