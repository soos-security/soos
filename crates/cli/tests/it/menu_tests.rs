//! SCL3–SCL4: the menu model. Every entry is a subcommand of `soos-admin` or `soos-enroll` run
//! through the forwarding rule; an entry that needs root is run only when the menu runs as
//! root, otherwise its exact command is shown and nothing runs (the menu never calls `sudo`).

use soos_cli::forward::Tool;
use soos_cli::input::Key;
use soos_cli::menu::{command_line, Menu, MenuAction, Privilege, ENTRIES};

fn index_of(tool: Tool, args: &[&str]) -> usize {
    ENTRIES
        .iter()
        .position(|e| e.tool == tool && e.args == args)
        .unwrap_or_else(|| panic!("menu entry {tool:?} {args:?}"))
}

fn select(menu: &mut Menu, index: usize) {
    for _ in 0..ENTRIES.len() {
        assert_eq!(menu.handle(Key::Up), MenuAction::None);
    }
    for _ in 0..index {
        assert_eq!(menu.handle(Key::Down), MenuAction::None);
    }
    assert_eq!(menu.selected(), index);
}

#[test]
fn test_scl3_catalogue_is_small_and_names_existing_subcommands() {
    assert!((4..=12).contains(&ENTRIES.len()));
    for entry in &ENTRIES {
        assert!(!entry.title.is_empty());
        assert!(!entry.args.is_empty(), "{}", entry.title);
        let line = command_line(entry);
        assert!(line.starts_with(&format!("soos-cli {} ", entry.tool.subcommand())));
    }
    // Read-only checks run for any user; enrolment and the enrolled list need root.
    for (tool, args, privilege) in [
        (Tool::Admin, &["status"][..], Privilege::AnyUser),
        (Tool::Admin, &["camera", "list"][..], Privilege::AnyUser),
        (Tool::Admin, &["pam", "check"][..], Privilege::AnyUser),
        (
            Tool::Admin,
            &["lost-mode", "status"][..],
            Privilege::AnyUser,
        ),
        (Tool::Enroll, &["enroll"][..], Privilege::Root),
        (Tool::Enroll, &["verify"][..], Privilege::Root),
        (Tool::Enroll, &["list"][..], Privilege::Root),
    ] {
        let entry = ENTRIES.get(index_of(tool, args)).expect("entry");
        assert_eq!(entry.privilege, privilege, "{args:?}");
    }
    assert_eq!(
        command_line(
            ENTRIES
                .get(index_of(Tool::Admin, &["camera", "list"]))
                .expect("entry")
        ),
        "soos-cli admin camera list"
    );
}

#[test]
fn test_scl3_navigation_is_clamped_and_quit_leaves_with_zero() {
    let mut menu = Menu::new(false);
    assert_eq!(menu.selected(), 0);
    assert_eq!(menu.handle(Key::Up), MenuAction::None);
    assert_eq!(menu.selected(), 0);
    for _ in 0..(ENTRIES.len() + 3) {
        assert_eq!(menu.handle(Key::Down), MenuAction::None);
    }
    assert_eq!(menu.selected(), ENTRIES.len() - 1);
    assert_eq!(menu.handle(Key::Char('x')), MenuAction::None);
    assert_eq!(menu.handle(Key::Char('q')), MenuAction::Quit(0));
    assert_eq!(Menu::new(false).handle(Key::Quit), MenuAction::Quit(0));
}

#[test]
fn test_scl4_any_user_entry_runs_its_subcommand() {
    let mut menu = Menu::new(false);
    select(&mut menu, index_of(Tool::Admin, &["status"]));
    assert_eq!(
        menu.handle(Key::Enter),
        MenuAction::Run {
            tool: Tool::Admin,
            args: vec!["status".to_string()]
        }
    );
}

#[test]
fn test_scl4_root_entry_is_printed_not_run_without_root() {
    let mut menu = Menu::new(false);
    select(&mut menu, index_of(Tool::Enroll, &["list"]));
    assert_eq!(menu.handle(Key::Enter), MenuAction::None);
    let notice = menu.notice().expect("a notice").to_string();
    assert!(
        notice.contains("sudo soos-cli enroll list"),
        "the exact command is shown: {notice}"
    );
    // Moving clears the notice.
    assert_eq!(menu.handle(Key::Down), MenuAction::None);
    assert_eq!(menu.notice(), None);
}

#[test]
fn test_scl4_root_entry_runs_as_root() {
    let mut menu = Menu::new(true);
    select(&mut menu, index_of(Tool::Enroll, &["enroll"]));
    assert_eq!(
        menu.handle(Key::Enter),
        MenuAction::Run {
            tool: Tool::Enroll,
            args: vec!["enroll".to_string()]
        }
    );
    assert!(menu.is_root());
}

#[test]
fn test_scl4_run_finished_reports_the_exit() {
    let mut menu = Menu::new(false);
    select(&mut menu, index_of(Tool::Admin, &["status"]));
    let _ = menu.handle(Key::Enter);
    menu.run_finished(Some(3));
    let notice = menu.notice().expect("notice").to_string();
    assert!(notice.contains("soos-cli admin status"), "{notice}");
    assert!(notice.contains("exit 3"), "{notice}");
    menu.run_finished(None);
    assert!(menu.notice().expect("notice").contains("signal"));
}
