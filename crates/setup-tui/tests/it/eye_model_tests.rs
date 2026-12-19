//! EMD7–EMD8: the opt-in eye-state model of the double blink in the wizard (GitHub #881, ADR
//! 2026-12-19 "Eye-State Model for the Double-Blink Intent Signal", amendment "Setup
//! download"): asked only in the Advanced mode, only when `daemon.toml` already asks for the
//! double blink and presence is not answered off, recommended on (the owner chose the gesture),
//! with the size, the source and the fail-closed rule; mapped to `--eye-model`, part of the
//! presence phase retry.

use soos_setup_tui::answers::{parse_answers, Mode};
use soos_setup_tui::command::{root_phase_retry_args, setup_args, RootPhase};
use soos_setup_tui::decisions::{check_consistency, questions, Decision, Recommended};
use soos_setup_tui::platform::double_blink_configured;
use soos_setup_tui::progress::{parse_marker, RunReport, Verdict};
use soos_setup_tui::steps::Step;
use soos_setup_tui::wizard::{Action, Key, Screen, Wizard};
use soos_setup_tui::WizardError;

/// EMD7: Advanced only, recommended on, right after the sonar, with the size, the source, the
/// pin and the fail-closed rule.
#[test]
fn test_emd7_advanced_only_recommended_on_with_source_and_size() {
    let d = Decision::EyeModel;
    assert_eq!(d.key(), "eye_model");
    assert_eq!(d.recommended(), Recommended::On);
    assert!(d.advanced_only());
    assert!(!questions(Mode::Normal).contains(&d));
    let advanced = questions(Mode::Advanced);
    let at = advanced.iter().position(|x| *x == d).expect("asked");
    assert_eq!(advanced[at - 1], Decision::Sonar);
    assert_eq!(advanced[at + 1], Decision::LockWidget);
    let text = d.explanation();
    assert!(text.is_ascii() && text.ends_with('.'), "{text}");
    for needle in [
        "double blink",
        "3.8 MB",
        "storage.googleapis.com",
        "SHA-256",
        "never unlocks",
    ] {
        assert!(
            text.contains(needle),
            "the question names `{needle}`: {text}"
        );
    }
}

/// EMD7: answers map to `--eye-model` after the security key options and before the lock
/// widget; with presence off it is a contradiction; the presence retry carries it; its markers
/// are Presence ones.
#[test]
fn test_emd7_answers_retry_and_marker() {
    let args = |text: &str| setup_args(&parse_answers(text).unwrap()).unwrap();
    assert_eq!(args("eye_model = true"), ["--yes", "--eye-model", "on"]);
    assert_eq!(args("eye_model = false"), ["--yes", "--eye-model", "off"]);
    assert_eq!(
        args("key_unlock = \"off\"\neye_model = true\nlock_widget = true"),
        [
            "--yes",
            "--key-unlock",
            "off",
            "--eye-model",
            "on",
            "--lock-widget",
            "on"
        ]
    );
    assert_eq!(
        check_consistency(&parse_answers("eye_model = true\npresence = false").unwrap()),
        Err(WizardError::Conflict {
            dependent: "eye_model",
            requirement: "presence"
        })
    );
    assert!(
        check_consistency(&parse_answers("eye_model = false\npresence = false").unwrap()).is_ok()
    );
    assert!(parse_answers("eye_model = \"on\"").is_err());
    let a = parse_answers("presence = true\neye_model = true").unwrap();
    let retry = root_phase_retry_args(&a, RootPhase::Presence).unwrap();
    assert!(
        retry.ends_with(&["--eye-model".to_string(), "on".to_string()]),
        "{retry:?}"
    );
    for phase in [RootPhase::Access, RootPhase::LockWidget] {
        let retry = root_phase_retry_args(&a, phase).unwrap();
        assert!(!retry.iter().any(|x| x == "--eye-model"));
    }
    assert_eq!(
        parse_marker("[FAIL] eye model: download or verification refused"),
        Some((Step::Presence, Verdict::Failed))
    );
    assert_eq!(
        parse_marker("[DONE] eye model: on (face_landmarker.task verified)"),
        Some((Step::Presence, Verdict::Done))
    );
    assert_eq!(
        parse_marker("[SKIP] eye model: not attested again after the reinstall"),
        Some((Step::Presence, Verdict::Skipped))
    );
}

/// Answers every question with its default, except `on` for the listed decisions; returns
/// whether the eye model was asked and the wizard.
fn walk(mut w: Wizard, advanced: bool, on: &[Decision], off: &[Decision]) -> (bool, Wizard) {
    if advanced {
        w.handle(Key::Down);
    }
    w.handle(Key::Enter);
    let mut seen = false;
    while let Screen::Question(d) = w.screen() {
        if d == Decision::EyeModel {
            seen = true;
            assert_eq!(w.option_values(), [None, Some(true), Some(false)]);
            assert_eq!(w.cursor(), 0, "keep the current setting is the default");
        }
        if on.contains(&d) {
            w.handle(Key::Down);
        } else if off.contains(&d) {
            w.handle(Key::Down);
            w.handle(Key::Down);
        }
        w.handle(Key::Enter);
    }
    (seen, w)
}

/// EMD7: never asked in the Normal mode, nor when `daemon.toml` does not ask for the double
/// blink, nor with presence answered off; asked otherwise in the Advanced mode; the answer
/// reaches the command, and skipping the Presence step drops it.
#[test]
fn test_emd7_interactive_wizard() {
    let (seen, w) = walk(Wizard::new("scripts/setup.sh"), true, &[], &[]);
    assert!(!seen, "no double blink configured: not asked");
    assert_eq!(w.answers().eye_model, None);
    let detected = || Wizard::new("scripts/setup.sh").with_double_blink(true);
    let (seen, _) = walk(detected(), false, &[], &[]);
    assert!(!seen, "Normal mode: not asked");
    let (seen, w) = walk(detected(), true, &[], &[Decision::Presence]);
    assert!(!seen, "presence off: not asked");
    assert_eq!(w.answers().eye_model, None);

    let (seen, mut w) = walk(detected(), true, &[Decision::EyeModel], &[]);
    assert!(seen);
    assert_eq!(w.answers().eye_model, Some(true));
    let Action::Run(run) = w.handle(Key::Enter) else {
        panic!("the review runs the command");
    };
    assert!(
        run.windows(2).any(|p| p == ["--eye-model", "on"]),
        "{run:?}"
    );
    let mut report = RunReport::new();
    report.record(Step::Presence, Verdict::Failed);
    w.run_finished(Some(1), &report);
    let Action::Run(next) = w.handle(Key::Char('s')) else {
        panic!("the skip runs the rest");
    };
    assert_eq!(w.answers().eye_model, None);
    assert!(!next.iter().any(|a| a == "--eye-model"));
}

/// EMD8: `[presence] presence_intent = "double_blink"` is detected exactly: the key in another
/// table, another value, a comment or a quoted look-alike is not.
#[test]
fn test_emd8_double_blink_detection() {
    for yes in [
        "[presence]\npresence_intent = \"double_blink\"\n",
        "# soos\n[pipeline]\nmodels_dir = \"/x\"\n\n[presence]\nenabled = true\n  presence_intent=\"double_blink\"   # gesture\n",
        "[presence] # watch\r\npresence_intent = \"double_blink\"\r\n",
        "[presence]\npresence_intent = 'double_blink'\n",
    ] {
        assert!(double_blink_configured(yes), "{yes:?}");
    }
    for no in [
        "",
        "presence_intent = \"double_blink\"\n",
        "[pipeline]\npresence_intent = \"double_blink\"\n",
        "[presence]\npresence_intent = \"none\"\n",
        "[presence]\n# presence_intent = \"double_blink\"\n",
        "[presence]\npresence_intent = \"double_blink_x\"\n",
        "[presence]\n[presence.x]\npresence_intent = \"double_blink\"\n",
        "[presence]\npresence_intent_x = \"double_blink\"\n",
    ] {
        assert!(!double_blink_configured(no), "{no:?}");
    }
}
