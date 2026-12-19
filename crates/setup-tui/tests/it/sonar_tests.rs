//! SSW7: the experimental ultrasonic sonar in the wizard (GitHub #819 PR 4, ADR 2026-12-19
//! "Experimental Ultrasonic Sonar Presence Sensing", amendment "PR 4"): asked only in the
//! Advanced mode and only when the absence lock is answered on, off by default, with the consent
//! text (some young people and most pets hear the tones), mapped to `--sonar`, part of the
//! presence phase retry.

use soos_setup_tui::answers::{parse_answers, Mode};
use soos_setup_tui::command::{root_phase_retry_args, setup_args, RootPhase};
use soos_setup_tui::decisions::{check_consistency, questions, Decision, Recommended};
use soos_setup_tui::progress::{parse_marker, RunReport, Verdict};
use soos_setup_tui::steps::Step;
use soos_setup_tui::wizard::{Action, Key, Screen, Wizard};
use soos_setup_tui::WizardError;

/// SSW7: Advanced only, recommended off, after the absence lock and the security key questions
/// of the presence phase, with the consent text.
#[test]
fn test_ssw7_advanced_only_off_by_default_with_consent_text() {
    let d = Decision::Sonar;
    assert_eq!(d.key(), "sonar");
    assert_eq!(d.recommended(), Recommended::Off);
    assert!(d.advanced_only());
    assert!(!questions(Mode::Normal).contains(&d));
    let advanced = questions(Mode::Advanced);
    let at = advanced.iter().position(|x| *x == d).expect("asked");
    assert_eq!(advanced[at - 1], Decision::KeyPlainStick);
    let absence = advanced
        .iter()
        .position(|x| *x == Decision::AbsenceLock)
        .unwrap();
    assert!(absence < at);
    let text = d.explanation();
    assert!(text.is_ascii() && text.ends_with('.'), "{text}");
    for needle in [
        "Experimental",
        "young people",
        "pets",
        "never unlocks",
        "no audio is stored",
        "--calibrate",
    ] {
        assert!(
            text.contains(needle),
            "the question names `{needle}`: {text}"
        );
    }
}

/// SSW7: answers map to `--sonar` after the absence lock options; the sonar on with the absence
/// lock off is a contradiction; the presence retry carries it; its marker is a Presence one.
#[test]
fn test_ssw7_answers_retry_and_marker() {
    let args = |text: &str| setup_args(&parse_answers(text).unwrap()).unwrap();
    assert_eq!(
        args("absence_lock = true\nabsence_lock_delay_s = 20\nsonar = true"),
        [
            "--yes",
            "--absence-lock",
            "on",
            "--absence-lock-delay",
            "20",
            "--sonar",
            "on"
        ]
    );
    assert_eq!(args("sonar = false"), ["--yes", "--sonar", "off"]);
    assert_eq!(
        check_consistency(&parse_answers("sonar = true\nabsence_lock = false").unwrap()),
        Err(WizardError::Conflict {
            dependent: "sonar",
            requirement: "absence_lock"
        })
    );
    assert!(parse_answers("sonar = \"on\"").is_err());
    let a = parse_answers("presence = true\nabsence_lock = true\nsonar = true").unwrap();
    let retry = root_phase_retry_args(&a, RootPhase::Presence).unwrap();
    assert!(
        retry.ends_with(&["--sonar".to_string(), "on".to_string()]),
        "{retry:?}"
    );
    for phase in [RootPhase::Access, RootPhase::LockWidget] {
        let retry = root_phase_retry_args(&a, phase).unwrap();
        assert!(!retry.iter().any(|x| x == "--sonar"));
    }
    assert_eq!(
        parse_marker("[FAIL] sonar: soos-admin sonar refused"),
        Some((Step::Presence, Verdict::Failed))
    );
}

/// SSW7: the interactive wizard never asks the sonar in the Normal mode nor with the absence
/// lock kept or off; asked after the absence lock on, the default keeps the current setting;
/// skipping the Presence step drops the answer.
#[test]
fn test_ssw7_interactive_wizard() {
    let mut w = Wizard::new("scripts/setup.sh");
    w.handle(Key::Enter);
    while let Screen::Question(d) = w.screen() {
        assert_ne!(d, Decision::Sonar);
        w.handle(Key::Enter);
    }

    // Advanced, every default kept (absence lock: keep the current setting): not asked.
    let mut w = Wizard::new("scripts/setup.sh");
    w.handle(Key::Down);
    w.handle(Key::Enter);
    while let Screen::Question(d) = w.screen() {
        assert_ne!(d, Decision::Sonar, "absence lock not on: not asked");
        w.handle(Key::Enter);
    }
    assert_eq!(w.answers().sonar, None);

    let mut w = Wizard::new("scripts/setup.sh");
    w.handle(Key::Down);
    w.handle(Key::Enter);
    let mut seen = false;
    while let Screen::Question(d) = w.screen() {
        match d {
            Decision::Presence | Decision::AbsenceLock => {
                w.handle(Key::Down); // on
            }
            Decision::Sonar => {
                seen = true;
                assert_eq!(w.option_values(), [None, Some(true), Some(false)]);
                assert_eq!(w.cursor(), 0, "keep the current setting is the default");
                w.handle(Key::Down); // on
            }
            _ => {}
        }
        w.handle(Key::Enter);
    }
    assert!(seen);
    assert_eq!(w.answers().sonar, Some(true));
    let Action::Run(run) = w.handle(Key::Enter) else {
        panic!("the review runs the command");
    };
    assert!(run.windows(2).any(|p| p == ["--sonar", "on"]));
    let mut report = RunReport::new();
    report.record(Step::Presence, Verdict::Failed);
    w.run_finished(Some(1), &report);
    let Action::Run(next) = w.handle(Key::Char('s')) else {
        panic!("the skip runs the rest");
    };
    assert_eq!(w.answers().sonar, None);
    assert!(!next.iter().any(|a| a == "--sonar"));
}
