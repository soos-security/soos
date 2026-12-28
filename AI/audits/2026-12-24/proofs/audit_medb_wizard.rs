//! Audit 2026-12-24, verifier V-med-B-full: unit-level proofs for F-035 and F-036 on the
//! `soos-setup` wizard state machine (no terminal, no script, no system access).

use ratatui::backend::TestBackend;
use ratatui::Terminal;

use soos_setup_tui::command::SetupOutcome;
use soos_setup_tui::flow::{Choice, FlowState};
use soos_setup_tui::progress::{relay, RunReport, Verdict};
use soos_setup_tui::steps::Step;
use soos_setup_tui::ui::render;
use soos_setup_tui::wizard::{Action, Key, RetryScope, Screen, Wizard};

/// The wizard on the review screen, Normal mode, every default kept.
fn at_review() -> Wizard {
    let mut w = Wizard::new("scripts/setup.sh");
    assert_eq!(w.handle(Key::Enter), Action::None);
    let mut asked = 0;
    while let Screen::Question(_) = w.screen() {
        assert_eq!(w.handle(Key::Enter), Action::None);
        asked += 1;
        assert!(asked <= 19, "at most 19 questions");
    }
    assert_eq!(w.screen(), Screen::Review);
    w
}

fn run_of(w: &mut Wizard, key: Key) -> Vec<String> {
    match w.handle(key) {
        Action::Run(args) => args,
        other => panic!("no run was started: {other:?}"),
    }
}

fn screen_text(w: &Wizard, width: u16, height: u16) -> String {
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

/// F-036: after exit 8 (companion installed and published, Funnel not verified) "Skip this
/// step" starts a whole new run with `--no-remote`; when that run exits 0 the wizard ends with
/// exit 0, "Setup finished." and "Skipped: Phone companion.".
#[test]
fn audit_f036_skip_after_exit_8_reruns_with_no_remote_and_reports_skipped() {
    let mut w = at_review();
    let first = run_of(&mut w, Key::Enter);
    println!("F-036 first run arguments: {first:?}");
    assert_eq!(first, vec!["--yes".to_string()], "defaults pass no --funnel and no --no-remote");

    // The engine finished every phase, the companion included, and ended with exit 8.
    let mut run = RunReport::new();
    for step in Step::ALL {
        if step != Step::PamStatus {
            run.record(step, Verdict::Done);
        }
    }
    w.run_finished(Some(8), &run);
    assert_eq!(w.outcome(), Some(SetupOutcome::FunnelUnverified));
    assert_eq!(w.screen(), Screen::Result);
    println!("F-036 flow after exit 8: {:?}, choices {:?}", w.flow().state(), w.choices());
    assert!(matches!(
        w.flow().state(),
        FlowState::AwaitingChoice { step: Step::Companion, .. }
    ));
    assert_eq!(w.retry_scope(), Some(RetryScope::FullRun));
    assert!(w.choices().contains(&Choice::Skip));

    let second = run_of(&mut w, Key::Char('s'));
    println!("F-036 run started by Skip: {second:?}");
    assert!(second.iter().any(|a| a == "--no-remote"));

    // `setup.sh --no-remote` only skips the companion phase; it exits 0.
    w.run_finished(Some(0), &RunReport::new());
    assert_eq!(w.screen(), Screen::Done);
    assert_eq!(w.exit_code(), 0);
    let summary = w.final_summary();
    println!("F-036 final summary: {summary:#?}");
    assert!(summary.contains(&"soos-setup: Setup finished.".to_string()));
    assert!(summary.contains(&"Skipped: Phone companion.".to_string()));
}

/// F-035: the wizard passes no `--pam` option; the `[FAIL] pam` marker and the engine's "could
/// NOT be restored" sentence are not read; exit 6 has one summary ("was restored"); after Skip
/// the wizard exits 0 with "Setup finished." and "setup never edits the PAM stack".
#[test]
fn audit_f035_exit_6_unrestored_is_reported_as_restored() {
    let mut w = at_review();
    let first = run_of(&mut w, Key::Enter);
    assert!(!first.iter().any(|a| a == "--pam"), "no --pam option: the engine default applies");

    // Output of an engine run whose PAM edit failed and could not be undone (the lines of
    // scripts/setup.sh phase_pam and finish_pam_failed, with scripts/pam_activate.sh's reason).
    let output: &[u8] = b"[DONE] packages: installed\n[DONE] toolchain\n[DONE] build: target/release\n\
[DONE] system: installed\n[DONE] access: done\n[DONE] presence: on\n[DONE] lock widget: on\n\
[DONE] verify: daemon healthy, camera selected\n[DONE] enrollment: alice enrolled\n\
[FAIL] pam: the post-check failed, and the restore is INCOMPLETE: copy /var/lib/soos/.pam-activate.x/system-auth back to /etc/pam.d/system-auth as root\n\
[ERROR] PAM activation FAILED and the PAM stack could NOT be restored automatically: follow the [FAIL] pam line above now, before you log out; to turn face authentication off at once: sudo touch /etc/soos/disabled\n\
[DONE] companion: installed in /home/USER/.local/bin\n";
    let mut run = RunReport::new();
    let mut copied = Vec::new();
    relay(output, &mut copied, &mut run, |_, _| {}).unwrap();
    println!("F-035 first failed step read from the output: {:?}", run.first_failed());
    assert_eq!(run.first_failed(), None, "the [FAIL] pam marker maps to no step");

    w.run_finished(Some(6), &run);
    assert_eq!(w.outcome(), Some(SetupOutcome::PamRolledBack));
    assert_eq!(w.screen(), Screen::Result);
    println!("F-035 flow after exit 6: {:?}, choices {:?}", w.flow().state(), w.choices());
    let result_screen = screen_text(&w, 200, 50);
    println!("F-035 result screen:\n{result_screen}");

    assert_eq!(w.handle(Key::Char('s')), Action::None);
    assert_eq!(w.screen(), Screen::Done);
    println!("F-035 exit code after Skip: {}", w.exit_code());
    let summary = w.final_summary();
    println!("F-035 final summary: {summary:#?}");
    assert!(summary
        .iter()
        .any(|l| l.contains("the PAM stack was restored; password login is unchanged")));
    assert_eq!(
        summary.last().map(String::as_str),
        Some("Password login keeps working: setup never edits the PAM stack.")
    );
    assert!(!summary.iter().any(|l| l.contains("NOT be restored") || l.contains("log out")));
    assert_eq!(w.exit_code(), 0);
}

/// F-035: the fixed texts.
#[test]
fn audit_f035_fixed_texts() {
    let w = Wizard::new("scripts/setup.sh");
    let welcome = screen_text(&w, 240, 50);
    println!(
        "F-035 welcome screen says 'setup never edits the PAM stack': {}",
        welcome.contains("setup never edits the PAM stack")
    );
    println!("F-035 welcome screen:\n{welcome}");
    assert!(Step::PamStatus
        .explanation()
        .contains("password login is never changed"));
    assert_eq!(
        SetupOutcome::from_exit(Some(6)).summary(),
        "soos is installed, but the PAM activation failed and the PAM stack was restored; password login is unchanged."
    );
}
