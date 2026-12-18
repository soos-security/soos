//! STW26: the presence absence lock ("maximum security mode") in the wizard (GitHub #811, ADR
//! 2026-12-12 "Presence Absence Lock (Maximum Security Mode)", amendment of 2026-12-18; matrix
//! ABL11): asked only in the Advanced mode, off by default, with its costs in the question text,
//! mapped to `--absence-lock` / `--absence-lock-delay`, part of the presence phase retry.

use soos_setup_tui::answers::{parse_answers, Mode};
use soos_setup_tui::command::{root_phase_retry_args, setup_args, RootPhase};
use soos_setup_tui::decisions::{check_consistency, questions, Decision, Recommended};
use soos_setup_tui::progress::{parse_marker, RunReport, Verdict};
use soos_setup_tui::steps::Step;
use soos_setup_tui::wizard::{Action, Key, Screen, Wizard};
use soos_setup_tui::WizardError;

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// STW26: Advanced only, recommended off, right after Presence, and the text names the costs.
#[test]
fn test_stw26_advanced_only_off_by_default_with_its_costs() {
    let d = Decision::AbsenceLock;
    assert_eq!(d.key(), "absence_lock");
    assert_eq!(d.recommended(), Recommended::Off);
    assert!(d.advanced_only());
    assert!(!questions(Mode::Normal).contains(&d));
    let advanced = questions(Mode::Advanced);
    let at = advanced.iter().position(|x| *x == d).expect("asked");
    assert_eq!(advanced[at - 1], Decision::Presence);
    let text = d.explanation();
    assert!(text.is_ascii() && text.ends_with('.'), "{text}");
    for cost in ["locks", "camera", "LED", "battery", "poor light"] {
        assert!(text.contains(cost), "the question names `{cost}`: {text}");
    }
}

/// STW26: answers map to the exact options, after `--presence`; absent keys emit nothing; the
/// delay is passed through, never defaulted.
#[test]
fn test_stw26_answers_map_to_the_absence_lock_options() {
    let args = |text: &str| setup_args(&parse_answers(text).unwrap()).unwrap();
    assert_eq!(args("presence = true"), ["--yes", "--presence", "on"]);
    assert_eq!(
        args("presence = true\nabsence_lock = true\nlock_widget = true"),
        [
            "--yes",
            "--presence",
            "on",
            "--absence-lock",
            "on",
            "--lock-widget",
            "on"
        ]
    );
    assert_eq!(
        args("absence_lock = true\nabsence_lock_delay_s = 20"),
        [
            "--yes",
            "--absence-lock",
            "on",
            "--absence-lock-delay",
            "20"
        ]
    );
    assert_eq!(
        args("absence_lock = false\ncompanion = false"),
        ["--yes", "--absence-lock", "off", "--no-remote"]
    );
}

/// STW26: contradictions are refused: the mode with presence off, a delay without the mode on,
/// and a delay that `setup.sh` would refuse (it takes one to three digits).
#[test]
fn test_stw26_contradictions_are_refused() {
    let check = |text: &str| check_consistency(&parse_answers(text).unwrap());
    assert_eq!(
        check("absence_lock = true\npresence = false"),
        Err(WizardError::Conflict {
            dependent: "absence_lock",
            requirement: "presence"
        })
    );
    for text in [
        "absence_lock_delay_s = 20",
        "absence_lock = false\nabsence_lock_delay_s = 20",
    ] {
        assert_eq!(
            check(text),
            Err(WizardError::InvalidValue {
                field: "absence_lock_delay_s"
            }),
            "{text}"
        );
    }
    for text in [
        "absence_lock = true\nabsence_lock_delay_s = 0",
        "absence_lock = true\nabsence_lock_delay_s = 1000",
    ] {
        assert!(setup_args(&parse_answers(text).unwrap()).is_err(), "{text}");
    }
    assert!(parse_answers("absence_lock = true\nabsence_lock_delay_s = -5").is_err());
    assert!(parse_answers("absence_lock = \"on\"").is_err());
    for ok in [
        "absence_lock = false\npresence = false",
        "absence_lock = true\npresence = true\nabsence_lock_delay_s = 120",
    ] {
        assert!(check(ok).is_ok(), "{ok}");
    }
}

/// STW26: the presence retry carries the absence lock options, and the `absence lock` marker
/// is shown under the Presence step.
#[test]
fn test_stw26_presence_retry_and_marker() {
    let a =
        parse_answers("presence = true\nabsence_lock = true\nabsence_lock_delay_s = 9").unwrap();
    assert_eq!(
        root_phase_retry_args(&a, RootPhase::Presence).unwrap(),
        [
            "--yes",
            "--only-phase",
            "presence",
            "--presence",
            "on",
            "--absence-lock",
            "on",
            "--absence-lock-delay",
            "9"
        ]
    );
    for phase in [RootPhase::Access, RootPhase::LockWidget] {
        let retry = root_phase_retry_args(&a, phase).unwrap();
        assert!(!retry.iter().any(|x| x.starts_with("--absence-lock")));
    }
    assert_eq!(
        parse_marker("[FAIL] absence lock: soos-daemon --check-config refused"),
        Some((Step::Presence, Verdict::Failed))
    );
    assert_eq!(
        parse_marker("[DONE] absence lock: already done (on)"),
        Some((Step::Presence, Verdict::Done))
    );
}

/// STW26: the interactive wizard asks the mode in the Advanced mode only, never when presence
/// is answered off, never asks for a delay, and skipping the Presence step drops the answer.
#[test]
fn test_stw26_interactive_wizard() {
    // Normal: never asked.
    let mut w = Wizard::new("scripts/setup.sh");
    w.handle(Key::Enter);
    while let Screen::Question(d) = w.screen() {
        assert_ne!(d, Decision::AbsenceLock);
        w.handle(Key::Enter);
    }

    // Advanced: answered on after presence on.
    let mut w = Wizard::new("scripts/setup.sh");
    w.handle(Key::Down);
    w.handle(Key::Enter);
    let mut seen = false;
    while let Screen::Question(d) = w.screen() {
        match d {
            Decision::Presence => {
                w.handle(Key::Down); // on
            }
            Decision::AbsenceLock => {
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
    assert_eq!(w.answers().absence_lock, Some(true));
    assert_eq!(w.answers().absence_lock_delay_s, None, "no delay question");
    let Action::Run(run) = w.handle(Key::Enter) else {
        panic!("the review runs the command");
    };
    assert!(run
        .windows(2)
        .any(|p| p == strings(&["--absence-lock", "on"]).as_slice()));
    assert!(!run.iter().any(|a| a == "--absence-lock-delay"));
    // The absence lock step fails (its marker is a Presence marker); skipping it drops both
    // the presence and the absence lock answers from the next run.
    let mut report = RunReport::new();
    report.record(Step::Presence, Verdict::Failed);
    w.run_finished(Some(1), &report);
    assert_eq!(w.screen(), Screen::Result);
    let Action::Run(next) = w.handle(Key::Char('s')) else {
        panic!("the skip runs the rest");
    };
    assert_eq!(w.answers().absence_lock, None);
    assert!(!next.iter().any(|a| a.starts_with("--absence-lock")));
    assert!(!next.iter().any(|a| a == "--presence"));

    // Advanced with presence off: not asked.
    let mut w = Wizard::new("scripts/setup.sh");
    w.handle(Key::Down);
    w.handle(Key::Enter);
    while let Screen::Question(d) = w.screen() {
        assert_ne!(d, Decision::AbsenceLock, "presence off: not asked");
        if d == Decision::Presence {
            w.handle(Key::Down);
            w.handle(Key::Down); // off
        }
        w.handle(Key::Enter);
    }
    assert_eq!(w.answers().absence_lock, None);
}
