//! SCM8–SCM9: root entries through `sudo`. `sudo` is found at fixed paths, reads the password
//! itself, and gets the sibling program with the constant arguments of the entry.

use std::ffi::OsStr;
use std::path::Path;

use soos_cli::elevate::{ask, find_sudo_in, forget, run, ticket, SUDO_PATHS};
use soos_cli::forward::Tool;
use soos_cli::input::Key;
use soos_cli::menu::{Menu, MenuAction, Privilege, ENTRIES};

fn args(command: &std::process::Command) -> Vec<&OsStr> {
    command.get_args().collect()
}

fn on(menu: &mut Menu, privilege: Privilege, nth: usize) -> usize {
    let index = ENTRIES
        .iter()
        .enumerate()
        .filter(|(_, e)| e.privilege == privilege)
        .nth(nth)
        .map(|(i, _)| i)
        .expect("entry");
    while menu.selected() < index {
        let _ = menu.handle(Key::Down);
    }
    index
}

#[test]
fn test_scm8_every_root_entry_runs_as_root_when_sudo_is_there() {
    let count = ENTRIES
        .iter()
        .filter(|e| e.privilege == Privilege::Root)
        .count();
    assert_eq!(count, 5);
    for nth in 0..count {
        let mut menu = Menu::new(false);
        menu.allow_sudo();
        let entry = &ENTRIES[on(&mut menu, Privilege::Root, nth)];
        assert_eq!(
            menu.handle(Key::Enter),
            MenuAction::RunAsRoot {
                tool: entry.tool,
                args: entry.args.iter().map(ToString::to_string).collect()
            }
        );
        assert_eq!(menu.notice(), None);
    }
}

#[test]
fn test_scm8_the_other_entries_never_ask_for_root() {
    for (is_root, privilege) in [(false, Privilege::AnyUser), (true, Privilege::Root)] {
        let mut menu = Menu::new(is_root);
        menu.allow_sudo();
        on(&mut menu, privilege, 0);
        assert!(matches!(menu.handle(Key::Enter), MenuAction::Run { .. }));
    }
    let mut menu = Menu::new(false);
    menu.allow_sudo();
    on(&mut menu, Privilege::User, 0);
    assert!(matches!(
        menu.handle(Key::Enter),
        MenuAction::Run {
            tool: Tool::Setup,
            ..
        }
    ));
}

#[test]
fn test_scm8_a_refused_password_shows_the_command_and_enter_goes_back() {
    let mut menu = Menu::new(false);
    menu.allow_sudo();
    on(&mut menu, Privilege::Root, 0);
    let _ = menu.handle(Key::Enter);
    menu.sudo_failed("That did not work.");
    let notice = menu.notice().expect("notice").to_string();
    assert!(notice.contains("That did not work."), "{notice}");
    assert!(notice.contains("sudo soos-cli admin proximity status"));
    assert_eq!(
        menu.handle(Key::Enter),
        MenuAction::None,
        "back to the list"
    );
    assert_eq!(menu.notice(), None);
}

#[test]
fn test_scm9_the_commands_of_sudo() {
    let sudo = Path::new("/usr/bin/sudo");
    assert_eq!(args(&ticket(sudo)), ["-n", "-v"]);
    assert_eq!(args(&ask(sudo, "Password: ")), ["-v", "-p", "Password: "]);
    assert_eq!(args(&forget(sudo)), ["-k"]);
    let command = run(
        sudo,
        Path::new("/usr/bin/soos-enroll"),
        &["list".to_string()],
    );
    assert_eq!(
        args(&command),
        ["-n", "--", "/usr/bin/soos-enroll", "list"],
        "nothing after `--` is an option of sudo"
    );
    for command in [ticket(sudo), ask(sudo, ""), forget(sudo), command] {
        assert_eq!(command.get_program(), sudo.as_os_str());
    }
}

#[test]
fn test_scm9_sudo_is_never_searched_on_path() {
    assert_eq!(
        SUDO_PATHS,
        ["/run/wrappers/bin/sudo", "/usr/bin/sudo"],
        "absolute paths only"
    );
    let dir = tempfile::tempdir().expect("dir");
    let (missing, folder) = (dir.path().join("sudo"), dir.path().to_path_buf());
    let file = dir.path().join("real");
    std::fs::write(&file, "").expect("file");
    assert_eq!(find_sudo_in(&[&missing, &folder]), None);
    assert_eq!(find_sudo_in(&[&missing, &file]), Some(file.clone()));
}
