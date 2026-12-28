//! SCM1–SCM5: the look of `./setup.sh` on the menu, drawn on ratatui's `TestBackend`: the band of
//! slats with the pixel logo, the list in every window size, the opening and the padlock.

use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::Terminal;

use soos_cli::input::Key;
use soos_cli::menu::{Menu, ENTRIES};
use soos_cli::padlock::Padlock;
use soos_cli::report::Report;
use soos_cli::slats;
use soos_cli::style::Look;
use soos_cli::ui::{measure, render_menu, render_password, render_report, render_running};

const PALE: Color = Color::Rgb(237, 241, 255);
const BLUE: Color = Color::Rgb(0, 71, 187);
const PINK: Color = Color::Rgb(229, 155, 220);

fn draw(cols: u16, rows: u16, f: impl FnOnce(&mut ratatui::Frame<'_>)) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(cols, rows)).expect("terminal");
    terminal.draw(f).expect("draw");
    terminal.backend().buffer().clone()
}

fn menu_at(cols: u16, rows: u16, menu: &Menu, look: Look) -> Buffer {
    draw(cols, rows, |f| {
        render_menu(f, menu, look);
    })
}

fn row(buffer: &Buffer, y: u16) -> String {
    (0..buffer.area.width)
        .map(|x| buffer[(x, y)].symbol())
        .collect()
}

fn text(buffer: &Buffer) -> String {
    (0..buffer.area.height)
        .map(|y| row(buffer, y))
        .collect::<Vec<_>>()
        .join("\n")
}

fn menu_on(selected: usize) -> Menu {
    let mut menu = Menu::new(false);
    for _ in 0..selected {
        let _ = menu.handle(Key::Down);
    }
    menu
}

#[test]
fn test_scm1_the_look_follows_the_terminal() {
    assert_eq!(Look::of(u16::MAX, false), Look::Rgb);
    assert_eq!(Look::of(256, false), Look::Indexed);
    assert_eq!(Look::of(8, false), Look::Plain);
    assert_eq!(Look::of(u16::MAX, true), Look::Plain, "NO_COLOR");
}

#[test]
fn test_scm1_plain_is_ascii_without_a_colour_of_ours() {
    let buffer = menu_at(80, 24, &Menu::new(false), Look::Plain);
    assert!(text(&buffer).is_ascii(), "{}", text(&buffer));
    for cell in buffer.content() {
        assert!(!matches!(cell.fg, Color::Rgb(..) | Color::Indexed(_)));
        assert!(!matches!(cell.bg, Color::Rgb(..) | Color::Indexed(_)));
    }
}

#[test]
fn test_scm2_band_with_the_logo_above_a_pale_page() {
    for (cols, rows, scale) in [(80, 24, 1u16), (100, 34, 1), (160, 45, 2)] {
        let page = measure(Rect::new(0, 0, cols, rows), Look::Rgb);
        assert_eq!((page.head, page.width), (6 * scale, 76 * scale));
        let buffer = menu_at(cols, rows, &Menu::new(false), Look::Rgb);
        // The top bar of the first S is written in the colour of the page, on the slats.
        let (x, y) = (page.left + 4 * scale, scale);
        assert_eq!(buffer[(x, y)].bg, PALE, "{cols}x{rows}: the logo");
        assert_ne!(buffer[(0, 0)].bg, PALE, "{cols}x{rows}: the band");
        // Two round corners, then the pale page to the last row.
        assert_eq!(buffer[(0, page.head)].symbol(), "▛");
        assert_eq!(buffer[(cols - 1, page.head)].symbol(), "▜");
        for y in page.head + 1..rows {
            assert_eq!(buffer[(0, y)].bg, PALE, "{cols}x{rows}: row {y}");
        }
    }
    // The same band in 256 colours; one line of text when the window has no room for it.
    let buffer = menu_at(80, 24, &Menu::new(false), Look::Indexed);
    assert!(matches!(buffer[(0, 0)].bg, Color::Indexed(_)));
    let buffer = menu_at(70, 18, &Menu::new(false), Look::Rgb);
    assert!(row(&buffer, 0).contains("soos"));
    assert_eq!(buffer[(0, 0)].bg, BLUE);
}

#[test]
fn test_scm3_a_usual_terminal_shows_every_entry() {
    for look in [Look::Plain, Look::Indexed, Look::Rgb] {
        let shown = text(&menu_at(80, 24, &Menu::new(false), look));
        for entry in &ENTRIES {
            assert!(shown.contains(entry.title), "{look:?}: {}", entry.title);
        }
        assert!(shown.contains("Quit"), "{look:?}: the keys");
    }
}

/// F-061 of GitHub #965: what Enter runs is always on the screen.
#[test]
fn test_scm3_the_selected_entry_is_drawn_in_every_window() {
    for look in [Look::Plain, Look::Rgb] {
        for rows in 1..=26 {
            for (cols, at) in [(80, 0), (80, 6), (80, 11), (40, 9), (40, 11)] {
                let shown = text(&menu_at(cols, rows, &menu_on(at), look));
                let title = ENTRIES[at].title;
                let line = shown.lines().find(|l| l.contains(title));
                let line = line.unwrap_or_else(|| panic!("{look:?} {cols}x{rows}: {title}"));
                assert!(line.contains(if look == Look::Plain { '>' } else { '›' }));
            }
        }
    }
}

#[test]
fn test_scm3_no_window_is_too_small_to_draw() {
    let menu = Menu::new(false);
    let mut report = Report::new(
        "Cameras",
        "soos-cli admin camera list".into(),
        true,
        "a\nb\n",
    );
    for look in [Look::Plain, Look::Rgb] {
        for rows in 1..9 {
            for cols in 1..9 {
                let _ = menu_at(cols, rows, &menu, look);
                draw(cols, rows, |f| {
                    render_report(f, &mut report, look);
                    render_running(f, "Cameras", "soos-cli", 3, look);
                    render_password(f, "Cameras", "soos-cli", look);
                    Padlock::new(1).draw(f.buffer_mut(), look, 0);
                    slats::opening(f.buffer_mut(), look, 700);
                });
            }
        }
    }
}

#[test]
fn test_scm4_the_opening_covers_the_window_then_leaves_the_page() {
    let menu = Menu::new(false);
    let at = |t: u64| {
        draw(100, 34, |f| {
            render_menu(f, &menu, Look::Rgb);
            slats::opening(f.buffer_mut(), Look::Rgb, t);
        })
    };
    let start = text(&at(0));
    assert!(!start.contains("Daemon status"), "the slats cover the page");
    let middle = at(1400);
    assert!(text(&middle).contains("Daemon status") || middle[(50, 20)].bg == PALE);
    assert_eq!(
        at(slats::OPENING_MS),
        menu_at(100, 34, &menu, Look::Rgb),
        "it ends as the page"
    );
    // No opening without its band.
    let plain = draw(100, 34, |f| {
        render_menu(f, &menu, Look::Plain);
        slats::opening(f.buffer_mut(), Look::Plain, 0);
    });
    assert_eq!(plain, menu_at(100, 34, &menu, Look::Plain));
}

#[test]
fn test_scm5_the_padlock_stays_below_the_page() {
    let menu = Menu::new(false);
    let mut lock = Padlock::new(7);
    let mut seen_pink = false;
    for step in 0..900 {
        lock.step(100);
        let mut below = 0;
        let buffer = draw(100, 34, |f| {
            below = render_menu(f, &menu, Look::Rgb);
            lock.draw(f.buffer_mut(), Look::Rgb, below);
        });
        let clean = menu_at(100, 34, &menu, Look::Rgb);
        for y in 0..below {
            assert_eq!(row(&buffer, y), row(&clean, y), "step {step}: row {y}");
        }
        seen_pink |= buffer
            .content()
            .iter()
            .any(|c| c.fg == PINK || c.bg == PINK);
        if step == 300 {
            lock.joy();
        }
        if step == 500 {
            lock.worry();
        }
    }
    assert!(seen_pink, "it came out");
}

#[test]
fn test_scm5_no_padlock_without_room_or_colour() {
    let menu = Menu::new(false);
    let mut lock = Padlock::new(7);
    for _ in 0..60 {
        lock.step(80);
    }
    for (rows, look) in [(24, Look::Rgb), (34, Look::Plain)] {
        let buffer = draw(80, rows, |f| {
            let below = render_menu(f, &menu, look);
            lock.draw(f.buffer_mut(), look, below);
        });
        assert_eq!(buffer, menu_at(80, rows, &menu, look));
    }
}

#[test]
fn test_scm6_the_result_page_names_the_action_and_its_end() {
    let mut good = Report::new(
        "Daemon status",
        "soos-cli admin status".into(),
        true,
        "Unit: up\n",
    );
    let shown = text(&draw(80, 24, |f| {
        render_report(f, &mut good, Look::Rgb);
    }));
    assert!(shown.contains("✓  Daemon status"), "{shown}");
    assert!(shown.contains("soos-cli admin status"));
    assert!(shown.contains("Unit: up"));
    assert!(shown.contains("Back to the menu"));
    assert!(!shown.contains("Scroll"), "all of it is on the page");
    let mut bad = Report::new("Cameras", "it ended with exit 1".into(), false, "");
    let shown = text(&draw(80, 24, |f| {
        render_report(f, &mut bad, Look::Plain);
    }));
    assert!(shown.contains("x  Cameras"), "{shown}");
    assert!(shown.contains("exit 1"));
    assert!(shown.contains("wrote nothing"), "{shown}");
}

#[test]
fn test_scm6_a_long_result_scrolls_to_its_last_line() {
    let long: String = (1..=60).map(|i| format!("line {i} of 60\n")).collect();
    let mut report = Report::new("Logs", "soos-cli admin logs".into(), true, &long);
    let view = |report: &mut Report| {
        text(&draw(80, 24, |f| {
            render_report(f, report, Look::Rgb);
        }))
    };
    let first = view(&mut report);
    assert!(first.contains("line 1 of 60") && !first.contains("line 60 of 60"));
    assert!(first.contains("Scroll") && first.contains("of 60"));
    for _ in 0..200 {
        report.scroll(Key::Down);
        let _ = view(&mut report);
    }
    assert!(view(&mut report).contains("line 60 of 60"));
    // It did not run past the end: one step up is seen at once.
    report.scroll(Key::Up);
    assert!(!view(&mut report).contains("line 60 of 60"));
    report.to_end();
    assert!(view(&mut report).contains("line 60 of 60"));
}
