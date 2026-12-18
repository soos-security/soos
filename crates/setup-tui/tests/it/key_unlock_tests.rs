//! HWU5: the physical security key unlock in the wizard (GitHub #817 PR 5, ADR 2026-12-18
//! "Physical Security Key Sandbox Drop-ins and Review Follow-ups", amendment of the second
//! part): the mode is a choice asked only in the Advanced mode, off by default; the plain stick
//! is asked only for `key_and_face`, with its copy warning and the "no stronger than the face
//! alone" disclosure; mapped to `--key-unlock` / `--key-plain-stick`, part of the presence phase
//! retry.

use soos_setup_tui::answers::{parse_answers, Mode};
use soos_setup_tui::command::{root_phase_retry_args, setup_args, RootPhase};
use soos_setup_tui::decisions::{
    check_consistency, questions, Decision, Recommended, KEY_UNLOCK_MODES,
};
use soos_setup_tui::progress::{parse_marker, RunReport, Verdict};
use soos_setup_tui::steps::Step;
use soos_setup_tui::wizard::{choice_options, is_choice, Action, Key, Screen, Wizard};
use soos_setup_tui::WizardError;

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// HWU5: both questions are Advanced only, recommended off, right after the absence lock; the
/// mode is a choice among soos-daemon's names (keep first); the plain stick text carries the
/// copy warning and the disclosure.
#[test]
fn test_hwu5_advanced_only_off_by_default_with_the_warnings() {
    for d in [Decision::KeyUnlock, Decision::KeyPlainStick] {
        assert_eq!(d.recommended(), Recommended::Off);
        assert!(d.advanced_only());
        assert!(!questions(Mode::Normal).contains(&d));
        let text = d.explanation();
        assert!(text.is_ascii() && text.ends_with('.'), "{text}");
    }
    assert_eq!(Decision::KeyUnlock.key(), "key_unlock");
    assert_eq!(Decision::KeyPlainStick.key(), "key_plain_stick");
    let advanced = questions(Mode::Advanced);
    let at = advanced
        .iter()
        .position(|x| *x == Decision::KeyUnlock)
        .expect("asked");
    assert_eq!(advanced[at - 1], Decision::AbsenceLock);
    assert_eq!(advanced[at + 1], Decision::KeyPlainStick);
    assert!(is_choice(Decision::KeyUnlock));
    assert!(!is_choice(Decision::KeyPlainStick));
    assert_eq!(
        KEY_UNLOCK_MODES,
        ["off", "key_only", "key_and_face", "fallback"]
    );
    let options = choice_options(Decision::KeyUnlock);
    assert_eq!(options[0], None, "keep the current setting comes first");
    assert_eq!(
        options[1..].iter().map(|o| o.unwrap()).collect::<Vec<_>>(),
        KEY_UNLOCK_MODES
    );
    let mode = Decision::KeyUnlock.explanation();
    for needle in [
        "key_only",
        "key_and_face",
        "fallback",
        "password",
        "PIN",
        "soos-admin key enroll",
    ] {
        assert!(mode.contains(needle), "`{needle}`: {mode}");
    }
    let stick = Decision::KeyPlainStick.explanation();
    for needle in [
        "copied",
        "only after the genuine stick was used again",
        "together with the face only",
        "no stronger than the face alone",
    ] {
        assert!(stick.contains(needle), "`{needle}`: {stick}");
    }
}

/// HWU5: answers map to the exact options, after the absence lock options; absent keys emit
/// nothing; an unknown mode, or the plain stick without the mode, gives no command at all.
#[test]
fn test_hwu5_answers_map_to_the_key_unlock_options() {
    let args = |text: &str| setup_args(&parse_answers(text).unwrap());
    assert_eq!(
        args("absence_lock = true\nkey_unlock = \"key_only\"\nlock_widget = true").unwrap(),
        [
            "--yes",
            "--absence-lock",
            "on",
            "--key-unlock",
            "key_only",
            "--lock-widget",
            "on"
        ]
    );
    assert_eq!(
        args("key_unlock = \"key_and_face\"\nkey_plain_stick = true").unwrap(),
        [
            "--yes",
            "--key-unlock",
            "key_and_face",
            "--key-plain-stick",
            "on"
        ]
    );
    assert_eq!(
        args("key_unlock = \"off\"\nkey_plain_stick = false\ncompanion = false").unwrap(),
        [
            "--yes",
            "--key-unlock",
            "off",
            "--key-plain-stick",
            "off",
            "--no-remote"
        ]
    );
    assert_eq!(
        args("presence = true").unwrap(),
        ["--yes", "--presence", "on"]
    );
    for bad in [
        "key_unlock = \"KEY_ONLY\"",
        "key_unlock = \"on\"",
        "key_unlock = \"\"",
    ] {
        assert_eq!(
            args(bad),
            Err(WizardError::InvalidValue {
                field: "key_unlock"
            }),
            "{bad}"
        );
    }
    assert!(parse_answers("key_unlock = true").is_err(), "a mode name");
    assert_eq!(
        check_consistency(&parse_answers("key_plain_stick = true").unwrap()),
        Err(WizardError::InvalidValue {
            field: "key_plain_stick"
        })
    );
}

/// HWU5: the presence retry carries the key unlock options, the other root phases never do,
/// and the `key unlock` markers are shown under the Presence step.
#[test]
fn test_hwu5_presence_retry_and_marker() {
    let a = parse_answers("presence = true\nkey_unlock = \"key_and_face\"\nkey_plain_stick = true")
        .unwrap();
    assert_eq!(
        root_phase_retry_args(&a, RootPhase::Presence).unwrap(),
        strings(&[
            "--yes",
            "--only-phase",
            "presence",
            "--presence",
            "on",
            "--key-unlock",
            "key_and_face",
            "--key-plain-stick",
            "on"
        ])
    );
    for phase in [RootPhase::Access, RootPhase::LockWidget] {
        let retry = root_phase_retry_args(&a, phase).unwrap();
        assert!(!retry.iter().any(|x| x.starts_with("--key-")));
    }
    assert_eq!(
        parse_marker("[FAIL] key unlock: soos-daemon --check-config refused"),
        Some((Step::Presence, Verdict::Failed))
    );
    assert_eq!(
        parse_marker("[DONE] key unlock: already done (key_only)"),
        Some((Step::Presence, Verdict::Done))
    );
}

/// HWU5: the interactive wizard asks the mode in the Advanced mode only, as a choice; the plain
/// stick only after `key_and_face`; Back returns to the mode with the answer selected; skipping
/// the Presence step drops both answers.
#[test]
fn test_hwu5_interactive_wizard() {
    // Normal: never asked.
    let mut w = Wizard::new("scripts/setup.sh");
    w.handle(Key::Enter);
    while let Screen::Question(d) = w.screen() {
        assert!(!matches!(d, Decision::KeyUnlock | Decision::KeyPlainStick));
        w.handle(Key::Enter);
    }

    // Advanced, kept: the plain stick is not asked and nothing is emitted.
    let mut w = Wizard::new("scripts/setup.sh");
    w.handle(Key::Down);
    w.handle(Key::Enter);
    while let Screen::Question(d) = w.screen() {
        assert_ne!(d, Decision::KeyPlainStick, "kept mode: not asked");
        if d == Decision::KeyUnlock {
            assert_eq!(w.option_values(), Vec::new());
            assert_eq!(w.choice_values(), choice_options(d));
            assert_eq!(w.cursor(), 0, "keep the current setting is the default");
        }
        w.handle(Key::Enter);
    }
    assert_eq!(w.answers().key_unlock, None);
    let Action::Run(run) = w.handle(Key::Enter) else {
        panic!("the review runs the command");
    };
    assert!(!run.iter().any(|a| a.starts_with("--key-")));

    // Advanced, key_and_face with the plain stick on.
    let mut w = Wizard::new("scripts/setup.sh");
    w.handle(Key::Down);
    w.handle(Key::Enter);
    let mut stick_seen = false;
    while let Screen::Question(d) = w.screen() {
        match d {
            Decision::KeyUnlock => {
                for _ in 0..10 {
                    w.handle(Key::Down);
                }
                assert_eq!(w.cursor(), KEY_UNLOCK_MODES.len(), "bounded by the options");
                w.handle(Key::Up); // key_and_face
            }
            Decision::KeyPlainStick => {
                stick_seen = true;
                assert_eq!(w.option_values(), [None, Some(true), Some(false)]);
                // Back to the mode: the answer is selected again.
                w.handle(Key::Back);
                assert_eq!(w.screen(), Screen::Question(Decision::KeyUnlock));
                assert_eq!(w.cursor(), 3);
                w.handle(Key::Enter);
                assert_eq!(w.screen(), Screen::Question(Decision::KeyPlainStick));
                w.handle(Key::Down); // on
            }
            _ => {}
        }
        w.handle(Key::Enter);
    }
    assert!(stick_seen);
    assert_eq!(w.answers().key_unlock.as_deref(), Some("key_and_face"));
    assert_eq!(w.answers().key_plain_stick, Some(true));
    let Action::Run(run) = w.handle(Key::Enter) else {
        panic!("the review runs the command");
    };
    assert!(run
        .windows(2)
        .any(|p| p == strings(&["--key-unlock", "key_and_face"]).as_slice()));
    assert!(run
        .windows(2)
        .any(|p| p == strings(&["--key-plain-stick", "on"]).as_slice()));
    // The key unlock step fails (a Presence marker); skipping it drops both answers.
    let mut report = RunReport::new();
    report.record(Step::Presence, Verdict::Failed);
    w.run_finished(Some(1), &report);
    assert_eq!(w.screen(), Screen::Result);
    let Action::Run(next) = w.handle(Key::Char('s')) else {
        panic!("the skip runs the rest");
    };
    assert_eq!(w.answers().key_unlock, None);
    assert_eq!(w.answers().key_plain_stick, None);
    assert!(!next.iter().any(|a| a.starts_with("--key-")));

    // A mode other than key_and_face: the plain stick answer no longer applies and is cleared.
    let mut w = Wizard::new("scripts/setup.sh");
    w.handle(Key::Down);
    w.handle(Key::Enter);
    while let Screen::Question(d) = w.screen() {
        match d {
            Decision::KeyUnlock if w.answers().key_plain_stick.is_none() => {
                w.handle(Key::Down);
                w.handle(Key::Down);
                w.handle(Key::Down); // key_and_face
            }
            Decision::KeyPlainStick => {
                w.handle(Key::Down); // on
                w.handle(Key::Enter);
                // Back twice: the mode again, answered key_only this time.
                w.handle(Key::Back);
                assert_eq!(w.screen(), Screen::Question(Decision::KeyPlainStick));
                w.handle(Key::Back);
                assert_eq!(w.screen(), Screen::Question(Decision::KeyUnlock));
                w.handle(Key::Up); // key_only
                continue;
            }
            _ => {}
        }
        w.handle(Key::Enter);
    }
    assert_eq!(w.answers().key_unlock.as_deref(), Some("key_only"));
    assert_eq!(w.answers().key_plain_stick, None, "cleared at the review");
}

/// HWU10 (review suggestion of #864): the plain stick on is refused up front with any mode other
/// than `key_and_face`; off is accepted with every mode.
#[test]
fn test_hwu10_plain_stick_on_needs_key_and_face() {
    let consistency = |text: &str| check_consistency(&parse_answers(text).unwrap());
    for mode in KEY_UNLOCK_MODES {
        let on = consistency(&format!("key_unlock = \"{mode}\"\nkey_plain_stick = true"));
        if mode == "key_and_face" {
            assert_eq!(on, Ok(()), "{mode}");
        } else {
            assert_eq!(
                on,
                Err(WizardError::InvalidValue {
                    field: "key_plain_stick"
                }),
                "{mode}"
            );
            assert!(
                setup_args(
                    &parse_answers(&format!("key_unlock = \"{mode}\"\nkey_plain_stick = true"))
                        .unwrap()
                )
                .is_err(),
                "{mode}: no command"
            );
        }
        assert_eq!(
            consistency(&format!("key_unlock = \"{mode}\"\nkey_plain_stick = false")),
            Ok(()),
            "{mode}"
        );
    }
}
