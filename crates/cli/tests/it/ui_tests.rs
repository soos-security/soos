//! SCL5: the menu screen, drawn on ratatui's `TestBackend`.

use ratatui::backend::TestBackend;
use ratatui::Terminal;

use soos_cli::input::Key;
use soos_cli::menu::{command_line, Menu, Privilege, ENTRIES};
use soos_cli::ui::render;

fn screen(menu: &Menu) -> String {
    let mut terminal = Terminal::new(TestBackend::new(110, 30)).expect("terminal");
    terminal.draw(|f| render(f, menu)).expect("draw");
    let buffer = terminal.backend().buffer().clone();
    let width = usize::from(buffer.area.width);
    buffer
        .content()
        .chunks(width)
        .map(|row| row.iter().map(|c| c.symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn test_scl5_screen_lists_every_entry_and_marks_the_selection() {
    let menu = Menu::new(false);
    let text = screen(&menu);
    assert!(text.contains("soos-cli"));
    for entry in &ENTRIES {
        assert!(text.contains(entry.title), "{}", entry.title);
        assert!(text.contains(&command_line(entry)), "{}", entry.title);
    }
    let first = ENTRIES.first().expect("entries").title;
    assert!(text.contains(&format!("> {first}")));
    if ENTRIES.iter().any(|e| e.privilege == Privilege::Root) {
        assert!(text.contains("(root)"));
    }
    assert!(text.contains("Enter"));
    assert!(text.contains("q"));
}

#[test]
fn test_scl5_screen_shows_the_notice() {
    let mut menu = Menu::new(false);
    let root = ENTRIES
        .iter()
        .position(|e| e.privilege == Privilege::Root)
        .expect("a root entry");
    for _ in 0..root {
        let _ = menu.handle(Key::Down);
    }
    let _ = menu.handle(Key::Enter);
    let text = screen(&menu);
    assert!(text.contains("sudo soos-cli"), "{text}");
}
