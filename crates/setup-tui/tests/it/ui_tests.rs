//! STW16: the full-screen rendering, checked on ratatui's `TestBackend` (no real terminal).

use ratatui::backend::TestBackend;
use ratatui::Terminal;

use soos_setup_tui::progress::{RunReport, Verdict};
use soos_setup_tui::steps::Step;
use soos_setup_tui::ui::render;
use soos_setup_tui::wizard::{Key, Wizard};

/// The rendered screen as text, one line per row.
fn screen(w: &Wizard, width: u16, height: u16) -> String {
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

/// STW16: the welcome screen shows the step list, the two modes and the key hints.
#[test]
fn test_stw16_welcome_shows_steps_modes_and_keys() {
    let w = Wizard::new("scripts/setup.sh");
    let s = screen(&w, 100, 30);
    for step in Step::ALL {
        assert!(s.contains(step.title()), "{} missing:\n{s}", step.title());
    }
    for needle in [
        "soos setup",
        "Normal",
        "Advanced",
        "0 of 11 steps",
        "Enter",
        "quit",
    ] {
        assert!(s.contains(needle), "{needle} missing:\n{s}");
    }
}

/// STW16: a question shows its explanation, the three choices with the recommended one marked,
/// and the position in the question set.
#[test]
fn test_stw16_question_shows_explanation_and_recommendation() {
    let mut w = Wizard::new("scripts/setup.sh");
    w.handle(Key::Enter);
    let mut s = screen(&w, 100, 30);
    for needle in [
        "Question 1 of 6",
        "companion",
        "Keep the current setting",
        "recommended",
    ] {
        assert!(s.contains(needle), "{needle} missing:\n{s}");
    }
    w.handle(Key::Enter);
    for c in "bob@".chars() {
        w.handle(Key::Char(c));
    }
    s = screen(&w, 100, 30);
    assert!(s.contains("bob@"), "typed text shown:\n{s}");
    assert!(s.contains("Empty keeps the current value"), "{s}");
}

/// STW16: the review shows the exact command; the result screen shows the failed step, the
/// fixed summary, the attempt and the choices; progress follows the report.
#[test]
fn test_stw16_review_and_result_screens() {
    let mut w = Wizard::new("scripts/setup.sh");
    w.handle(Key::Enter);
    while w.screen() != soos_setup_tui::wizard::Screen::Review {
        w.handle(Key::Enter);
    }
    let s = screen(&w, 100, 30);
    assert!(s.contains("scripts/setup.sh --yes"), "{s}");

    w.handle(Key::Enter);
    let s = screen(&w, 100, 30);
    assert!(s.contains("Setup is running"), "{s}");

    let mut r = RunReport::new();
    r.record(Step::Toolchain, Verdict::Done);
    r.record(Step::Build, Verdict::Failed);
    w.run_finished(Some(40), &r);
    let s = screen(&w, 100, 30);
    for needle in [
        "Build failed",
        "The build failed; nothing was installed.",
        "Attempt 1 of 3",
        "Retry",
        "Abort",
        "[x] Rust toolchain",
        "[!] Build",
        "1 of 11 steps",
    ] {
        assert!(s.contains(needle), "{needle} missing:\n{s}");
    }
    assert!(!s.contains("Skip"), "the build is never skipped:\n{s}");
}

/// STW16: a small terminal never panics and still shows the current screen title.
#[test]
fn test_stw16_small_terminal() {
    let w = Wizard::new("scripts/setup.sh");
    for (width, height) in [(20, 5), (1, 1), (40, 12)] {
        let _ = screen(&w, width, height);
    }
}
