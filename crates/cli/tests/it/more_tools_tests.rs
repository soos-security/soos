//! SCF1–SCF3 (GitHub #832 PR 3): `setup`, `lights` and `lockstatus` forward to `soos-setup`,
//! `soos-lights` and `soos-lockstatus` on exactly the PR 2 rule (sibling of `/proc/self/exe`,
//! raw arguments, 127/126); the menu gains only the user-facing modes of the two
//! last, and never offers the setup wizard (owner decision of 2026-12-28).

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use soos_cli::args::{parse, Invocation, USAGE};
use soos_cli::forward::{failure_message, sibling_path, Tool};
use soos_cli::input::Key;
use soos_cli::menu::{command_line, Menu, MenuAction, Privilege, ENTRIES};

fn os(items: &[&str]) -> Vec<OsString> {
    items.iter().map(OsString::from).collect()
}

fn select(menu: &mut Menu, index: usize) {
    for _ in 0..ENTRIES.len() {
        let _ = menu.handle(Key::Up);
    }
    for _ in 0..index {
        let _ = menu.handle(Key::Down);
    }
    assert_eq!(menu.selected(), index);
}

fn index_of(tool: Tool, args: &[&str]) -> usize {
    ENTRIES
        .iter()
        .position(|e| e.tool == tool && e.args == args)
        .unwrap_or_else(|| panic!("menu entry {tool:?} {args:?}"))
}

#[test]
fn test_scf1_new_tools_name_their_programs_and_siblings() {
    for (tool, sub, program) in [
        (Tool::Setup, "setup", "soos-setup"),
        (Tool::Lights, "lights", "soos-lights"),
        (Tool::Lockstatus, "lockstatus", "soos-lockstatus"),
    ] {
        assert_eq!(tool.subcommand(), sub);
        assert_eq!(tool.program(), program);
        assert_eq!(Tool::from_subcommand(OsStr::new(sub)), Some(tool));
        assert_eq!(Tool::from_subcommand(OsStr::new(program)), None);
        assert_eq!(
            sibling_path(Path::new("/usr/bin/soos-cli"), tool),
            Some(PathBuf::from(format!("/usr/bin/{program}")))
        );
        assert_eq!(sibling_path(Path::new("soos-cli"), tool), None);
        assert!(
            USAGE.contains(&format!("soos-cli {sub} [ARGS...]")),
            "usage: {sub}"
        );
        assert!(USAGE.contains(program), "usage names {program}");
    }
    for word in [
        "Setup",
        "light",
        "lock-status",
        "soos-lockstatus",
        "--setup",
    ] {
        assert_eq!(Tool::from_subcommand(OsStr::new(word)), None, "{word}");
    }
}

#[test]
fn test_scf1_new_subcommands_forward_every_argument_unchanged() {
    let not_utf8 = OsString::from_vec(vec![b'-', 0xfe, b'x']);
    for (sub, tool) in [
        ("setup", Tool::Setup),
        ("lights", Tool::Lights),
        ("lockstatus", Tool::Lockstatus),
    ] {
        let mut args = os(&[sub, "--watch", "--alarm", "", "a b", "--help"]);
        args.push(not_utf8.clone());
        let mut rest = os(&["--watch", "--alarm", "", "a b", "--help"]);
        rest.push(not_utf8.clone());
        assert_eq!(
            parse(args),
            Invocation::Forward { tool, args: rest },
            "{sub}"
        );
        // Bare: the program without arguments (the lights service, the setup wizard).
        assert_eq!(
            parse(os(&[sub])),
            Invocation::Forward {
                tool,
                args: Vec::new()
            },
            "{sub}"
        );
    }
}

#[test]
fn test_scf2_missing_program_message_names_the_path_and_a_fixed_hint() {
    let missing = io::Error::from(io::ErrorKind::NotFound);
    let denied = io::Error::from(io::ErrorKind::PermissionDenied);
    let path = Path::new("/usr/bin/soos-setup");
    let message = failure_message(Tool::Setup, path, &missing);
    assert!(message.contains("/usr/bin/soos-setup"), "{message}");
    assert!(message.contains("source checkout"), "{message}");
    assert!(message.contains("scripts/setup.sh"), "{message}");
    for tool in [Tool::Lights, Tool::Lockstatus] {
        let path = PathBuf::from(format!("/usr/bin/{}", tool.program()));
        let message = failure_message(tool, &path, &missing);
        assert!(message.contains(&path.display().to_string()), "{message}");
        assert!(message.contains("optional"), "{message}");
    }
    // The old tools keep their message; a program that exists but cannot run gets no hint.
    for tool in [Tool::Admin, Tool::Enroll] {
        assert_eq!(tool.missing_hint(), None);
    }
    let message = failure_message(Tool::Setup, path, &denied);
    assert!(!message.contains("source checkout"), "{message}");
    assert!(message.contains("/usr/bin/soos-setup"), "{message}");
}

#[test]
fn test_scf3_menu_has_only_the_user_facing_modes_of_the_new_tools() {
    for (tool, args, privilege) in [
        (Tool::Lockstatus, &["--once"][..], Privilege::AnyUser),
        (Tool::Lights, &["probe", "list"][..], Privilege::AnyUser),
    ] {
        let entry = ENTRIES.get(index_of(tool, args)).expect("entry");
        assert_eq!(entry.privilege, privilege, "{args:?}");
    }
    // Service and locker modes are never menu entries.
    for entry in &ENTRIES {
        for internal in [
            "--watch",
            "--alarm-frame",
            "--alarm-svg",
            "flash",
            "kbd-flash",
        ] {
            assert!(
                !entry.args.contains(&internal),
                "{}: `{internal}` is not a menu mode",
                entry.title
            );
        }
        assert!(
            !(entry.tool == Tool::Lights && entry.args.is_empty()),
            "the lights service is not a menu entry"
        );
    }
    assert_eq!(
        command_line(
            ENTRIES
                .get(index_of(Tool::Lockstatus, &["--once"]))
                .expect("e")
        ),
        "soos-cli lockstatus --once"
    );
}

#[test]
fn test_scf3_new_any_user_entries_run_for_a_user_and_for_root() {
    for is_root in [false, true] {
        let mut menu = Menu::new(is_root);
        select(&mut menu, index_of(Tool::Lights, &["probe", "list"]));
        assert_eq!(
            menu.handle(Key::Enter),
            MenuAction::Run {
                tool: Tool::Lights,
                args: vec!["probe".to_string(), "list".to_string()]
            }
        );
    }
}

/// No package installs `soos-setup`: its entry only ever failed on an installed soos.
#[test]
fn test_scf3_the_setup_wizard_is_not_a_menu_entry() {
    assert!(ENTRIES.iter().all(|e| e.tool != Tool::Setup));
    // It is still a subcommand.
    assert_eq!(
        Tool::from_subcommand(OsStr::new("setup")),
        Some(Tool::Setup)
    );
}
