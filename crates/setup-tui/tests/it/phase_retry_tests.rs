//! STW18–STW19: a failed face enrollment is retried alone (`setup.sh --only-phase enrollment`),
//! every other failure keeps the full idempotent re-run; the result screen shows camera tips
//! (third slice of GitHub #707, spec `AI/architect_spec_setup_phase_retry.md`). STW21–STW22: a
//! failed phone companion (exit 5) is retried alone (`setup.sh --only-phase companion`, GitHub
//! #707.8, spec `AI/architect_spec_setup_phase_model.md`). STW23–STW25: a failed root flag phase
//! (access, presence, lock widget; exit 1) is retried alone, then the full command runs at once
//! (GitHub #707.8 second PR, spec `AI/architect_spec_setup_root_phase_retry.md`).

use ratatui::backend::TestBackend;
use ratatui::Terminal;

use soos_setup_tui::answers::parse_answers;
use soos_setup_tui::command::{
    companion_retry_args, enrollment_retry_args, root_phase_retry_args, setup_args, RootPhase,
};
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

fn companion_failed() -> RunReport {
    report(&[
        (Step::Build, Verdict::Done),
        (Step::System, Verdict::Done),
        (Step::DaemonCheck, Verdict::Done),
        (Step::Enrollment, Verdict::Done),
        (Step::Companion, Verdict::Failed),
    ])
}

/// The wizard after its first run with the companion login and node name answered (Advanced).
fn ran_with_companion() -> Wizard {
    let mut w = Wizard::new("scripts/setup.sh");
    w.handle(Key::Down);
    w.handle(Key::Enter);
    while let Screen::Question(d) = w.screen() {
        let text = match d.key() {
            "tailscale_login" => Some("alice@example.com"),
            "rp_id" => Some("pc.tail1234.ts.net"),
            _ => None,
        };
        if let Some(t) = text {
            for c in t.chars() {
                w.handle(Key::Char(c));
            }
        }
        w.handle(Key::Enter);
    }
    assert_eq!(
        w.handle(Key::Enter),
        Action::Run(args(&[
            "--yes",
            "--tailscale-login",
            "alice@example.com",
            "--rp-id",
            "pc.tail1234.ts.net"
        ]))
    );
    w
}

/// STW21: the companion retry command is `--yes --only-phase companion`, a validated `--user`,
/// then exactly the companion options of the full command, in the same order; no option of
/// another phase; `companion = false`, inconsistent answers and invalid values give no command.
#[test]
fn test_stw21_companion_retry_args() {
    let none = parse_answers("").unwrap();
    assert_eq!(
        companion_retry_args(&none).unwrap(),
        ["--yes", "--only-phase", "companion"]
    );
    let full = parse_answers(
        "user = \"alice\"\nenroll = false\npresence = false\nlock_widget = false\n\
         tailscale_login = \"alice@example.com\"\nrp_id = \"pc.tail1234.ts.net\"\n\
         funnel = true\nremote_unlock = false\npassword_alerts = true\npush = true\n\
         offline_alerts = false\ncamera_view = true\ncamera_view_funnel = false\nring = true\n",
    )
    .unwrap();
    let retry = companion_retry_args(&full).unwrap();
    assert_eq!(
        retry,
        [
            "--yes",
            "--only-phase",
            "companion",
            "--user",
            "alice",
            "--tailscale-login",
            "alice@example.com",
            "--rp-id",
            "pc.tail1234.ts.net",
            "--funnel",
            "on",
            "--remote-unlock",
            "off",
            "--password-alerts",
            "on",
            "--push",
            "on",
            "--offline-alerts",
            "off",
            "--camera-view",
            "on",
            "--camera-view-funnel",
            "off",
            "--ring",
            "on",
        ]
    );
    // The companion part is the tail of the full command, unchanged.
    let full_args = setup_args(&full).unwrap();
    let tail = &retry[5..];
    assert!(full_args.ends_with(tail), "{full_args:?} / {tail:?}");
    for other in ["--no-enroll", "--presence", "--lock-widget", "--no-remote"] {
        assert!(
            !retry.iter().any(|a| a == other),
            "{other} never reaches it"
        );
    }
    let off = parse_answers("companion = false\n").unwrap();
    assert_eq!(companion_retry_args(&off), Err(WizardError::CompanionOff));
    let bad = parse_answers("rp_id = \"Not A Host\"\n").unwrap();
    assert_eq!(
        companion_retry_args(&bad),
        Err(WizardError::InvalidValue { field: "rp_id" })
    );
    let bad_user = parse_answers("user = \"root\"\n").unwrap();
    assert_eq!(
        companion_retry_args(&bad_user),
        Err(WizardError::InvalidValue { field: "user" })
    );
    let conflict = parse_answers("password_alerts = false\npush = true\n").unwrap();
    assert!(matches!(
        companion_retry_args(&conflict),
        Err(WizardError::Conflict { .. })
    ));
}

/// STW21: after exit 5 (every other phase finished) retry runs the companion alone with the
/// answered companion options; a new exit 5 is a new attempt of the same step; exit 0 finishes;
/// a refused companion-only run (exit 2) or any other failure gives the full retry; the caps
/// stay; a skip after exit 5 ends without a run.
#[test]
fn test_stw21_companion_failure_retries_the_companion_only() {
    let only = Action::Run(args(&[
        "--yes",
        "--only-phase",
        "companion",
        "--tailscale-login",
        "alice@example.com",
        "--rp-id",
        "pc.tail1234.ts.net",
    ]));
    let mut w = ran_with_companion();
    w.run_finished(Some(5), &companion_failed());
    assert_eq!(w.screen(), Screen::Result);
    assert_eq!(w.retry_scope(), Some(RetryScope::Companion));
    assert_eq!(w.choices(), [Choice::Retry, Choice::Skip, Choice::Abort]);
    assert_eq!(w.handle(Key::Enter), only, "retry runs the companion alone");
    w.run_finished(Some(5), &report(&[(Step::Companion, Verdict::Failed)]));
    assert_eq!(
        w.flow().state(),
        FlowState::AwaitingChoice {
            step: Step::Companion,
            attempts: 2
        }
    );
    assert_eq!(w.report().status(Step::Enrollment), StepStatus::Done);
    assert_eq!(w.handle(Key::Char('r')), only);
    w.run_finished(Some(0), &report(&[(Step::Companion, Verdict::Done)]));
    assert_eq!(w.screen(), Screen::Done);
    assert_eq!(w.flow().state(), FlowState::Finished);
    assert_eq!(w.handle(Key::Enter), Action::Quit(0));

    // A refused companion-only run (a precondition, exit 2) falls back to the full command.
    let full = Action::Run(args(&[
        "--yes",
        "--tailscale-login",
        "alice@example.com",
        "--rp-id",
        "pc.tail1234.ts.net",
    ]));
    let mut w = ran_with_companion();
    w.run_finished(Some(5), &companion_failed());
    assert_eq!(w.handle(Key::Char('r')), only);
    w.run_finished(Some(2), &RunReport::new());
    assert_eq!(w.retry_scope(), Some(RetryScope::FullRun));
    assert_eq!(w.handle(Key::Char('r')), full);
    // Exit 1 with the companion marked failed is a root failure: the full retry (STW18).
    w.run_finished(Some(1), &report(&[(Step::Companion, Verdict::Failed)]));
    assert_eq!(w.retry_scope(), Some(RetryScope::FullRun));

    // Caps: 3 attempts, then skip or abort; a skip after exit 5 ends without a run.
    let mut w = ran_with_companion();
    for attempt in 1..=MAX_ATTEMPTS {
        w.run_finished(Some(5), &companion_failed());
        assert_eq!(
            w.flow().state(),
            FlowState::AwaitingChoice {
                step: Step::Companion,
                attempts: attempt
            }
        );
        if attempt < MAX_ATTEMPTS {
            assert_eq!(w.handle(Key::Char('r')), only);
        }
    }
    assert_eq!(w.choices(), [Choice::Skip, Choice::Abort]);
    assert_eq!(w.handle(Key::Char('r')), Action::None);
    assert_eq!(
        w.handle(Key::Char('s')),
        Action::None,
        "no run after exit 5"
    );
    assert_eq!(w.screen(), Screen::Done);
    assert_eq!(w.skipped(), [Step::Companion]);

    // The enrollment scope is unchanged, and a companion turned off never gets the scope.
    let mut w = ran();
    w.run_finished(Some(3), &enrollment_failed());
    assert_eq!(w.retry_scope(), Some(RetryScope::Enrollment));
    let mut w = Wizard::new("scripts/setup.sh");
    w.handle(Key::Enter);
    // Normal mode: the first question is the companion; answer off.
    assert!(matches!(w.screen(), Screen::Question(d) if d.key() == "companion"));
    w.handle(Key::Down);
    w.handle(Key::Down);
    w.handle(Key::Enter);
    while let Screen::Question(_) = w.screen() {
        w.handle(Key::Enter);
    }
    assert_eq!(
        w.handle(Key::Enter),
        Action::Run(args(&["--yes", "--no-remote"]))
    );
    w.run_finished(Some(5), &companion_failed());
    assert_eq!(w.retry_scope(), Some(RetryScope::FullRun));
}

/// STW22: the result screen after exit 5 offers "Retry the phone companion only"; another failed
/// step does not.
#[test]
fn test_stw22_companion_result_offers_the_companion_only_retry() {
    let mut w = ran_with_companion();
    w.run_finished(Some(5), &companion_failed());
    let s = screen(&w);
    for needle in [
        "Phone companion failed",
        "Retry the phone companion only (the other steps are kept)",
        "Skip this step",
    ] {
        assert!(s.contains(needle), "{needle} missing:\n{s}");
    }
    assert!(!s.contains("run setup again"), "{s}");
    assert!(!s.contains("Camera tips"), "{s}");

    let mut w = ran();
    w.run_finished(Some(3), &enrollment_failed());
    assert!(!screen(&w).contains("Retry the phone companion only"));
}

/// The wizard after its first run in Advanced mode, with the given questions answered by
/// moving the cursor `n` options down (1 = on, 2 = off); returns the full command it ran.
fn ran_answering(choices: &[(&str, usize)]) -> (Wizard, Vec<String>) {
    let mut w = Wizard::new("scripts/setup.sh");
    w.handle(Key::Down);
    w.handle(Key::Enter);
    while let Screen::Question(d) = w.screen() {
        if let Some((_, n)) = choices.iter().find(|(k, _)| *k == d.key()) {
            for _ in 0..*n {
                w.handle(Key::Down);
            }
        }
        w.handle(Key::Enter);
    }
    let Action::Run(full) = w.handle(Key::Enter) else {
        panic!("the review screen runs the full command");
    };
    (w, full)
}

fn root_phase_failed(step: Step) -> RunReport {
    let mut markers = vec![
        (Step::Packages, Verdict::Done),
        (Step::Toolchain, Verdict::Done),
        (Step::Build, Verdict::Done),
        (Step::System, Verdict::Done),
    ];
    for s in [Step::Access, Step::Presence, Step::LockScreen] {
        if s == step {
            markers.push((s, Verdict::Failed));
            break;
        }
        markers.push((s, Verdict::Done));
    }
    report(&markers)
}

/// STW23: the root-flag-phase retry command is `--yes --only-phase <phase>`, a validated
/// `--user`, then only that phase's own option when answered, exactly as the full command
/// emits it; no option of another phase; inconsistent answers or an invalid value give no
/// command. The phases map to their steps and to the allow-list of `setup.sh`.
#[test]
fn test_stw23_root_phase_retry_args() {
    assert_eq!(
        RootPhase::ALL.map(RootPhase::only_phase),
        ["access", "presence", "lock-widget"]
    );
    assert_eq!(
        RootPhase::ALL.map(RootPhase::step),
        [Step::Access, Step::Presence, Step::LockScreen]
    );
    for phase in RootPhase::ALL {
        assert_eq!(RootPhase::of_step(phase.step()), Some(phase));
    }
    for step in [
        Step::System,
        Step::DaemonCheck,
        Step::Enrollment,
        Step::Companion,
    ] {
        assert_eq!(RootPhase::of_step(step), None);
    }

    let none = parse_answers("").unwrap();
    for phase in RootPhase::ALL {
        assert_eq!(
            root_phase_retry_args(&none, phase).unwrap(),
            ["--yes", "--only-phase", phase.only_phase()]
        );
    }
    let full = parse_answers(
        "user = \"alice\"\nenroll = false\npresence = false\nlock_widget = true\n\
         tailscale_login = \"alice@example.com\"\nrp_id = \"pc.tail1234.ts.net\"\nfunnel = true\n",
    )
    .unwrap();
    assert_eq!(
        root_phase_retry_args(&full, RootPhase::Access).unwrap(),
        ["--yes", "--only-phase", "access", "--user", "alice"]
    );
    assert_eq!(
        root_phase_retry_args(&full, RootPhase::Presence).unwrap(),
        [
            "--yes",
            "--only-phase",
            "presence",
            "--user",
            "alice",
            "--presence",
            "off"
        ]
    );
    assert_eq!(
        root_phase_retry_args(&full, RootPhase::LockWidget).unwrap(),
        [
            "--yes",
            "--only-phase",
            "lock-widget",
            "--user",
            "alice",
            "--lock-widget",
            "on"
        ]
    );
    let full_args = setup_args(&full).unwrap();
    for phase in RootPhase::ALL {
        let retry = root_phase_retry_args(&full, phase).unwrap();
        // Every option after `--only-phase <phase>` is an option pair of the full command.
        for pair in retry[3..].chunks(2) {
            assert!(
                full_args.windows(2).any(|w| w == pair),
                "{pair:?} not in {full_args:?}"
            );
        }
        for other in [
            "--no-enroll",
            "--tailscale-login",
            "--rp-id",
            "--funnel",
            "--no-remote",
        ] {
            assert!(
                !retry.iter().any(|a| a == other),
                "{other} never reaches {phase:?}"
            );
        }
    }
    let bad_user = parse_answers("user = \"root\"\n").unwrap();
    assert_eq!(
        root_phase_retry_args(&bad_user, RootPhase::Access),
        Err(WizardError::InvalidValue { field: "user" })
    );
    let conflict = parse_answers("password_alerts = false\npush = true\n").unwrap();
    assert!(matches!(
        root_phase_retry_args(&conflict, RootPhase::Presence),
        Err(WizardError::Conflict { .. })
    ));
}

/// STW24: after exit 1 with a root flag phase failed in the run, retry runs that phase alone;
/// its success marks the step done and queues the full command, taken once and run without a
/// new confirmation; the full run then finishes the flow. A new exit 1 of the same phase is a
/// new attempt; any other exit gives the full retry; a run without the phase's own `[FAIL]`
/// marker, or another exit code, never gets the scope; the caps stay.
#[test]
fn test_stw24_root_phase_failure_retries_the_phase_then_the_rest() {
    let (mut w, full) = ran_answering(&[("presence", 2)]);
    assert_eq!(full, ["--yes", "--presence", "off"]);
    let presence_only = Action::Run(args(&[
        "--yes",
        "--only-phase",
        "presence",
        "--presence",
        "off",
    ]));
    w.run_finished(Some(1), &root_phase_failed(Step::Presence));
    assert_eq!(w.screen(), Screen::Result);
    assert_eq!(
        w.retry_scope(),
        Some(RetryScope::RootPhase(RootPhase::Presence))
    );
    assert_eq!(w.choices(), [Choice::Retry, Choice::Skip, Choice::Abort]);
    assert_eq!(w.handle(Key::Enter), presence_only);
    assert_eq!(
        w.take_continuation(),
        None,
        "nothing queued while the retry runs"
    );

    // A new exit 1 of the same phase: a new attempt in the same scope.
    w.run_finished(Some(1), &report(&[(Step::Presence, Verdict::Failed)]));
    assert_eq!(
        w.flow().state(),
        FlowState::AwaitingChoice {
            step: Step::Presence,
            attempts: 2
        }
    );
    assert_eq!(
        w.retry_scope(),
        Some(RetryScope::RootPhase(RootPhase::Presence))
    );
    assert_eq!(w.take_continuation(), None);
    assert_eq!(w.handle(Key::Char('r')), presence_only);

    // Success: the step is done, the full command follows at once, exactly once.
    w.run_finished(Some(0), &report(&[(Step::Presence, Verdict::Done)]));
    assert_eq!(
        w.screen(),
        Screen::Running,
        "no confirmation screen in between"
    );
    assert_eq!(w.flow().state(), FlowState::Running(Step::LockScreen));
    assert_eq!(w.take_continuation(), Some(full.clone()));
    assert_eq!(w.take_continuation(), None, "taken once");
    w.run_finished(
        Some(0),
        &report(&[
            (Step::Access, Verdict::Done),
            (Step::Presence, Verdict::Done),
            (Step::LockScreen, Verdict::Done),
            (Step::DaemonCheck, Verdict::Done),
            (Step::Enrollment, Verdict::Done),
        ]),
    );
    assert_eq!(
        w.take_continuation(),
        None,
        "no continuation after a full run"
    );
    assert_eq!(w.screen(), Screen::Done);
    assert_eq!(w.flow().state(), FlowState::Finished);
    assert_eq!(w.failed_runs(), 2);
    assert_eq!(w.handle(Key::Enter), Action::Quit(0));

    // The full run after the retry may fail later: the usual scopes apply to it.
    let (mut w, _) = ran_answering(&[]);
    w.run_finished(Some(1), &root_phase_failed(Step::Access));
    assert_eq!(
        w.retry_scope(),
        Some(RetryScope::RootPhase(RootPhase::Access))
    );
    assert_eq!(
        w.handle(Key::Char('r')),
        Action::Run(args(&["--yes", "--only-phase", "access"]))
    );
    w.run_finished(Some(0), &report(&[(Step::Access, Verdict::Done)]));
    assert_eq!(w.take_continuation(), Some(args(&["--yes"])));
    w.run_finished(Some(3), &enrollment_failed());
    assert_eq!(w.retry_scope(), Some(RetryScope::Enrollment));
    assert_eq!(w.take_continuation(), None);

    // A refused retry (a precondition, exit 2) or a refused root half (exit 4) gives the full
    // retry, and its success queues nothing.
    for refusal in [2, 4] {
        let (mut w, full) = ran_answering(&[("lock_widget", 2)]);
        w.run_finished(Some(1), &root_phase_failed(Step::LockScreen));
        assert_eq!(
            w.retry_scope(),
            Some(RetryScope::RootPhase(RootPhase::LockWidget))
        );
        assert_eq!(
            w.handle(Key::Char('r')),
            Action::Run(args(&[
                "--yes",
                "--only-phase",
                "lock-widget",
                "--lock-widget",
                "off"
            ]))
        );
        w.run_finished(Some(refusal), &RunReport::new());
        assert_eq!(w.retry_scope(), Some(RetryScope::FullRun), "exit {refusal}");
        assert_eq!(w.handle(Key::Char('r')), Action::Run(full.clone()));
        w.run_finished(Some(0), &RunReport::new());
        assert_eq!(w.take_continuation(), None);
        assert_eq!(w.screen(), Screen::Done);
    }

    // Never the scope: exit 1 without the phase's own [FAIL] marker, or another exit code.
    let (mut w, _) = ran_answering(&[]);
    w.run_finished(
        Some(1),
        &report(&[
            (Step::Packages, Verdict::Done),
            (Step::Toolchain, Verdict::Done),
            (Step::Build, Verdict::Done),
            (Step::System, Verdict::Done),
            (Step::Access, Verdict::Done),
        ]),
    );
    assert_eq!(
        w.flow().state(),
        FlowState::AwaitingChoice {
            step: Step::Presence,
            attempts: 1
        }
    );
    assert_eq!(w.retry_scope(), Some(RetryScope::FullRun));
    let (mut w, _) = ran_answering(&[]);
    w.run_finished(Some(70), &root_phase_failed(Step::Presence));
    assert_eq!(w.retry_scope(), Some(RetryScope::FullRun));
    let (mut w, _) = ran_answering(&[]);
    w.run_finished(Some(1), &report(&[(Step::System, Verdict::Failed)]));
    assert_eq!(w.retry_scope(), Some(RetryScope::FullRun));

    // Caps: 3 attempts of the step, then skip (presence) or abort only (access is core).
    let (mut w, _) = ran_answering(&[]);
    for attempt in 1..=MAX_ATTEMPTS {
        w.run_finished(Some(1), &root_phase_failed(Step::Access));
        assert_eq!(
            w.flow().state(),
            FlowState::AwaitingChoice {
                step: Step::Access,
                attempts: attempt
            }
        );
        if attempt < MAX_ATTEMPTS {
            assert_eq!(
                w.handle(Key::Char('r')),
                Action::Run(args(&["--yes", "--only-phase", "access"]))
            );
        }
    }
    assert_eq!(w.choices(), [Choice::Abort]);
    assert_eq!(w.handle(Key::Char('r')), Action::None);
}

/// STW25: the result screen of a failed root flag phase offers that phase alone, then the rest
/// of setup; another failed step does not.
#[test]
fn test_stw25_root_phase_result_offers_the_phase_only_retry() {
    for (step, label) in [
        (
            Step::Access,
            "Retry socket access only, then the rest of setup",
        ),
        (
            Step::Presence,
            "Retry presence auto-unlock only, then the rest of setup",
        ),
        (
            Step::LockScreen,
            "Retry the lock-screen widget only, then the rest of setup",
        ),
    ] {
        let (mut w, _) = ran_answering(&[]);
        w.run_finished(Some(1), &root_phase_failed(step));
        let s = screen(&w);
        assert!(s.contains(label), "{label} missing:\n{s}");
        assert!(!s.contains("run setup again"), "{s}");
        assert!(!s.contains("Camera tips"), "{s}");
    }
    let (mut w, _) = ran_answering(&[]);
    w.run_finished(Some(40), &report(&[(Step::Build, Verdict::Failed)]));
    let s = screen(&w);
    assert!(s.contains("Retry: run setup again"), "{s}");
    assert!(!s.contains("only, then the rest of setup"), "{s}");
}
