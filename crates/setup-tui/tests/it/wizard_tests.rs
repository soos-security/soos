//! STW14–STW15: the interactive wizard state machine, driven by keys and run results only
//! (no terminal, no script).

use soos_setup_tui::answers::Mode;
use soos_setup_tui::decisions::Decision;
use soos_setup_tui::flow::{Choice, FlowState, MAX_ATTEMPTS};
use soos_setup_tui::progress::{RunReport, Verdict};
use soos_setup_tui::steps::Step;
use soos_setup_tui::wizard::{Action, Key, Screen, Wizard};

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn typed(w: &mut Wizard, text: &str) {
    for c in text.chars() {
        assert_eq!(w.handle(Key::Char(c)), Action::None);
    }
}

/// Presses Enter until the review screen, keeping every default.
fn keep_all(w: &mut Wizard) -> usize {
    let mut asked = 0;
    while let Screen::Question(_) = w.screen() {
        assert_eq!(w.handle(Key::Enter), Action::None);
        asked += 1;
        assert!(asked <= 17, "at most 17 questions");
    }
    asked
}

/// The wizard on the review screen with every default kept, Normal mode.
fn at_review() -> Wizard {
    let mut w = Wizard::new("scripts/setup.sh");
    assert_eq!(w.handle(Key::Enter), Action::None);
    keep_all(&mut w);
    assert_eq!(w.screen(), Screen::Review);
    w
}

fn report(markers: &[(Step, Verdict)]) -> RunReport {
    let mut r = RunReport::new();
    for (s, v) in markers {
        r.record(*s, *v);
    }
    r
}

/// STW14: Normal mode asks the six Normal questions; yes/no questions default to keeping the
/// current setting; text answers are validated; the review runs exactly the mapped command.
#[test]
fn test_stw14_normal_mode_questions_and_command() {
    let mut w = Wizard::new("scripts/setup.sh");
    assert_eq!(w.screen(), Screen::Welcome);
    assert_eq!(w.handle(Key::Enter), Action::None);
    assert_eq!(w.mode(), Mode::Normal);
    assert_eq!(w.screen(), Screen::Question(Decision::Companion));
    assert_eq!(w.question_position(), Some((1, 6)));
    assert_eq!(w.option_values(), [None, Some(true), Some(false)]);
    assert_eq!(w.cursor(), 0, "keep the current setting is the default");
    w.handle(Key::Enter);
    assert_eq!(w.answers().companion, None);

    assert_eq!(w.screen(), Screen::Question(Decision::TailscaleLogin));
    typed(&mut w, "alice@example.com");
    assert_eq!(w.input(), "alice@example.com");
    w.handle(Key::Enter);
    assert_eq!(w.screen(), Screen::Question(Decision::RpId));
    typed(&mut w, "Bad");
    w.handle(Key::Enter);
    assert_eq!(
        w.screen(),
        Screen::Question(Decision::RpId),
        "invalid value stays"
    );
    assert_eq!(w.error(), Some("invalid value for rp_id"));
    for _ in 0..3 {
        w.handle(Key::Backspace);
    }
    assert_eq!(w.input(), "");
    typed(&mut w, "laptop.tail1.ts.net");
    w.handle(Key::Enter);
    assert_eq!(w.error(), None);

    assert_eq!(w.screen(), Screen::Question(Decision::Funnel));
    w.handle(Key::Down);
    w.handle(Key::Enter);
    assert_eq!(w.answers().funnel, Some(true));
    assert_eq!(w.screen(), Screen::Question(Decision::RemoteUnlock));
    w.handle(Key::Down);
    w.handle(Key::Down);
    w.handle(Key::Enter);
    assert_eq!(w.answers().remote_unlock, Some(false));
    assert_eq!(w.screen(), Screen::Question(Decision::Enroll));
    assert_eq!(w.question_position(), Some((6, 6)));
    w.handle(Key::Enter);
    assert_eq!(w.screen(), Screen::Review);
    assert!(w.command_line().starts_with("scripts/setup.sh --yes "));

    let expected = args(&[
        "--yes",
        "--tailscale-login",
        "alice@example.com",
        "--rp-id",
        "laptop.tail1.ts.net",
        "--funnel",
        "on",
        "--remote-unlock",
        "off",
    ]);
    assert_eq!(w.handle(Key::Enter), Action::Run(expected));
    assert_eq!(w.screen(), Screen::Running);
}

/// STW14: the companion off skips its questions and clears their answers; Back returns to the
/// previous question; Advanced asks all fourteen and skips the questions that no longer apply.
#[test]
fn test_stw14_dependent_questions_back_and_advanced() {
    let mut w = Wizard::new("scripts/setup.sh");
    w.handle(Key::Enter);
    w.handle(Key::Enter); // companion: keep
    typed(&mut w, "alice@example.com");
    w.handle(Key::Enter);
    assert_eq!(w.screen(), Screen::Question(Decision::RpId));
    w.handle(Key::Back);
    w.handle(Key::Back);
    assert_eq!(w.screen(), Screen::Question(Decision::Companion));
    w.handle(Key::Down);
    w.handle(Key::Down);
    w.handle(Key::Enter); // companion: off
    assert_eq!(w.screen(), Screen::Question(Decision::Enroll));
    w.handle(Key::Enter);
    assert_eq!(w.screen(), Screen::Review);
    assert_eq!(
        w.answers().tailscale_login,
        None,
        "answers that no longer apply are cleared"
    );
    assert_eq!(
        w.handle(Key::Enter),
        Action::Run(args(&["--yes", "--no-remote"]))
    );

    let mut w = Wizard::new("scripts/setup.sh");
    w.handle(Key::Down);
    w.handle(Key::Enter);
    assert_eq!(w.mode(), Mode::Advanced);
    assert_eq!(w.question_position(), Some((1, 16)));
    assert_eq!(keep_all(&mut w), 16);
    w.handle(Key::Back);
    assert_eq!(w.screen(), Screen::Question(Decision::Ring));

    let mut w = Wizard::new("scripts/setup.sh");
    w.handle(Key::Down);
    w.handle(Key::Enter);
    let mut asked = Vec::new();
    while let Screen::Question(d) = w.screen() {
        asked.push(d);
        if matches!(d, Decision::PasswordAlerts | Decision::CameraView) {
            w.handle(Key::Down);
            w.handle(Key::Down);
        }
        w.handle(Key::Enter);
    }
    for gone in [
        Decision::Push,
        Decision::OfflineAlerts,
        Decision::CameraViewFunnel,
    ] {
        assert!(!asked.contains(&gone), "{gone:?} no longer applies");
    }
    assert_eq!(asked.len(), 13);
}

/// STW14: quitting before any run changes nothing (exit 1); `q` is text inside a text
/// question; Back on the first question returns to the welcome screen.
#[test]
fn test_stw14_quit_before_any_run() {
    let mut w = Wizard::new("scripts/setup.sh");
    assert_eq!(w.handle(Key::Char('q')), Action::Quit(1));
    let mut w = Wizard::new("scripts/setup.sh");
    w.handle(Key::Enter);
    w.handle(Key::Back);
    assert_eq!(w.screen(), Screen::Welcome);
    w.handle(Key::Enter);
    w.handle(Key::Enter);
    assert_eq!(w.handle(Key::Char('q')), Action::None, "text input");
    assert_eq!(w.input(), "q");
    assert_eq!(w.handle(Key::Quit), Action::Quit(1));
    let mut w = at_review();
    assert_eq!(w.handle(Key::Char('q')), Action::Quit(1));
}

/// STW15: a successful run finishes the flow; the wizard leaves with exit 0.
#[test]
fn test_stw15_success_finishes() {
    let mut w = at_review();
    assert_eq!(w.handle(Key::Enter), Action::Run(args(&["--yes"])));
    w.run_finished(
        Some(0),
        &report(&[(Step::Build, Verdict::Done), (Step::System, Verdict::Done)]),
    );
    assert_eq!(w.screen(), Screen::Done);
    assert_eq!(w.flow().state(), FlowState::Finished);
    assert_eq!(w.report().completed(), 2);
    assert!(w
        .final_summary()
        .iter()
        .any(|l| l.contains("Setup finished")));
    assert_eq!(w.handle(Key::Enter), Action::Quit(0));
}

/// STW15: a failed core step offers bounded retries (the same command) then abort only; abort
/// leaves with setup's exit code.
#[test]
fn test_stw15_core_failure_retry_then_abort() {
    let mut w = at_review();
    let first = w.handle(Key::Enter);
    let failed = report(&[
        (Step::Toolchain, Verdict::Done),
        (Step::Build, Verdict::Failed),
    ]);
    for attempt in 1..=MAX_ATTEMPTS {
        w.run_finished(Some(40), &failed);
        assert_eq!(w.screen(), Screen::Result);
        assert_eq!(
            w.flow().state(),
            FlowState::AwaitingChoice {
                step: Step::Build,
                attempts: attempt
            }
        );
        if attempt < MAX_ATTEMPTS {
            assert_eq!(w.choices(), [Choice::Retry, Choice::Abort]);
            assert_eq!(w.handle(Key::Enter), first, "retry runs the same command");
            assert_eq!(w.screen(), Screen::Running);
        }
    }
    assert_eq!(w.choices(), [Choice::Abort]);
    assert_eq!(w.handle(Key::Enter), Action::None);
    assert_eq!(w.screen(), Screen::Done);
    assert_eq!(w.flow().state(), FlowState::Aborted(Step::Build));
    assert_eq!(w.handle(Key::Enter), Action::Quit(40));
}

/// STW15: skipping enrollment after exit 3 (every other step finished) ends without a new run.
#[test]
fn test_stw15_skip_enrollment_finishes_without_a_run() {
    let mut w = at_review();
    w.handle(Key::Enter);
    w.run_finished(Some(3), &report(&[(Step::Enrollment, Verdict::Failed)]));
    assert_eq!(w.choices(), [Choice::Retry, Choice::Skip, Choice::Abort]);
    assert_eq!(w.handle(Key::Char('s')), Action::None);
    assert_eq!(w.screen(), Screen::Done);
    assert_eq!(w.skipped(), [Step::Enrollment]);
    assert!(w
        .final_summary()
        .iter()
        .any(|l| l.contains("Face enrollment")));
    assert_eq!(w.handle(Key::Enter), Action::Quit(0));
}

/// STW15: skipping packages or the companion re-runs setup with the step turned off.
#[test]
fn test_stw15_skip_turns_the_step_off_and_runs_again() {
    let mut w = at_review();
    w.handle(Key::Enter);
    w.run_finished(Some(1), &report(&[(Step::Packages, Verdict::Failed)]));
    assert_eq!(
        w.flow().state(),
        FlowState::AwaitingChoice {
            step: Step::Packages,
            attempts: 1
        }
    );
    w.handle(Key::Down);
    assert_eq!(w.cursor(), 1);
    assert_eq!(
        w.handle(Key::Enter),
        Action::Run(args(&["--yes", "--skip-packages"]))
    );
    w.run_finished(
        Some(1),
        &report(&[
            (Step::Build, Verdict::Done),
            (Step::Companion, Verdict::Failed),
        ]),
    );
    assert_eq!(
        w.flow().state(),
        FlowState::AwaitingChoice {
            step: Step::Companion,
            attempts: 1
        }
    );
    assert_eq!(
        w.handle(Key::Char('s')),
        Action::Run(args(&["--yes", "--skip-packages", "--no-remote"]))
    );
    w.run_finished(Some(0), &RunReport::new());
    assert_eq!(w.screen(), Screen::Done);
    assert_eq!(w.skipped(), [Step::Packages, Step::Companion]);
    assert_eq!(w.handle(Key::Enter), Action::Quit(0));
}

/// STW15: a failure on a step the flow already passed restarts the flow there; a run without a
/// marker is attributed to the first step not done; a skip that cannot change the command ends
/// the wizard and the summary lists the steps that did not run.
#[test]
fn test_stw15_regression_unknown_step_and_unchangeable_skip() {
    let mut w = at_review();
    w.handle(Key::Enter);
    w.run_finished(
        Some(1),
        &report(&[
            (Step::Toolchain, Verdict::Done),
            (Step::Build, Verdict::Done),
            (Step::System, Verdict::Done),
            (Step::Access, Verdict::Done),
            (Step::Presence, Verdict::Failed),
        ]),
    );
    assert_eq!(
        w.flow().state(),
        FlowState::AwaitingChoice {
            step: Step::Presence,
            attempts: 1
        }
    );
    // GitHub #707.8 second PR (STW24): a root flag phase that failed (exit 1) is retried alone.
    assert_eq!(
        w.handle(Key::Char('r')),
        Action::Run(args(&["--yes", "--only-phase", "presence"]))
    );
    w.run_finished(Some(40), &report(&[(Step::Build, Verdict::Failed)]));
    assert_eq!(
        w.flow().state(),
        FlowState::AwaitingChoice {
            step: Step::Build,
            attempts: 1
        }
    );
    w.handle(Key::Char('r'));
    w.run_finished(
        Some(130),
        &report(&[(Step::Build, Verdict::Done), (Step::System, Verdict::Done)]),
    );
    assert_eq!(
        w.flow().state(),
        FlowState::AwaitingChoice {
            step: Step::Access,
            attempts: 1
        },
        "first step not done after an interrupt without a marker"
    );
    w.handle(Key::Char('r'));
    w.run_finished(
        Some(1),
        &report(&[
            (Step::Access, Verdict::Done),
            (Step::Presence, Verdict::Failed),
        ]),
    );
    assert_eq!(
        w.handle(Key::Char('s')),
        Action::None,
        "presence kept: same command"
    );
    assert_eq!(w.screen(), Screen::Done);
    let summary = w.final_summary().join("\n");
    assert!(summary.contains("Presence auto-unlock"), "{summary}");
    assert!(summary.contains("Did not run"), "{summary}");
    assert!(summary.contains("Lock screen"), "{summary}");
    assert_eq!(
        w.handle(Key::Enter),
        Action::Quit(1),
        "not finished: setup's last exit code"
    );
}

/// STW15: Quit on the result screen aborts (never leaves a choice pending); a signal-killed
/// run leaves with 1 when aborted.
#[test]
fn test_stw15_quit_on_result_aborts() {
    let mut w = at_review();
    w.handle(Key::Enter);
    w.run_finished(None, &RunReport::new());
    assert_eq!(w.screen(), Screen::Result);
    assert_eq!(w.handle(Key::Quit), Action::None);
    assert_eq!(w.flow().state(), FlowState::Aborted(Step::Packages));
    assert_eq!(w.handle(Key::Char('q')), Action::Quit(1));
}

/// STW15 (review M1): retries are bounded across the whole session, not only per step: two
/// steps failing in turn stop offering a new run after `MAX_FAILED_RUNS` failed runs.
#[test]
fn test_stw15_total_failed_runs_are_bounded() {
    use soos_setup_tui::wizard::MAX_FAILED_RUNS;
    assert_eq!(MAX_FAILED_RUNS, 6);
    let mut w = at_review();
    w.handle(Key::Enter);
    let build = report(&[(Step::Build, Verdict::Failed)]);
    let system = report(&[
        (Step::Build, Verdict::Done),
        (Step::System, Verdict::Failed),
    ]);
    for run in 1..=MAX_FAILED_RUNS {
        let failed = if run % 2 == 1 { &build } else { &system };
        let code = if run % 2 == 1 { 40 } else { 1 };
        w.run_finished(Some(code), failed);
        assert_eq!(w.screen(), Screen::Result);
        if run < MAX_FAILED_RUNS {
            assert!(w.choices().contains(&Choice::Retry), "run {run}");
            assert_eq!(w.handle(Key::Char('r')), Action::Run(args(&["--yes"])));
        }
    }
    assert_eq!(
        w.choices(),
        [Choice::Abort],
        "no new run after the total cap"
    );
    assert_eq!(w.handle(Key::Char('r')), Action::None);
    assert_eq!(w.handle(Key::Enter), Action::None);
    assert_eq!(w.screen(), Screen::Done);

    // A skip that would start a new run ends instead once the cap is reached.
    let mut w = at_review();
    w.handle(Key::Enter);
    let packages = report(&[(Step::Packages, Verdict::Failed)]);
    for run in 1..MAX_FAILED_RUNS {
        let (code, failed) = if run % 2 == 1 {
            (40, &build)
        } else {
            (1, &system)
        };
        w.run_finished(Some(code), failed);
        assert_eq!(w.handle(Key::Char('r')), Action::Run(args(&["--yes"])));
    }
    w.run_finished(Some(1), &packages);
    assert!(w.choices().contains(&Choice::Skip));
    assert!(!w.choices().contains(&Choice::Retry));
    assert_eq!(
        w.handle(Key::Char('s')),
        Action::None,
        "no new run after the cap"
    );
    assert_eq!(w.screen(), Screen::Done);
}
