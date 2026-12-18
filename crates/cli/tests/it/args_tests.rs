//! SCL1: the command line of `soos-cli`: the first argument decides, the rest of a forwarded
//! subcommand is passed through unchanged (never parsed, never re-encoded).

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;

use soos_cli::args::{parse, Invocation, EXIT_USAGE, USAGE};
use soos_cli::forward::Tool;

fn os(items: &[&str]) -> Vec<OsString> {
    items.iter().map(OsString::from).collect()
}

#[test]
fn test_scl1_no_argument_is_the_menu() {
    assert_eq!(parse(Vec::<OsString>::new()), Invocation::Menu);
}

#[test]
fn test_scl1_admin_and_enroll_forward_the_rest_unchanged() {
    let not_utf8 = OsString::from_vec(vec![0x66, 0xff, 0x6f]);
    let mut args = os(&["admin", "status", "--format", "json", "a b", "", "--", "-h"]);
    args.push(not_utf8.clone());
    let mut rest = os(&["status", "--format", "json", "a b", "", "--", "-h"]);
    rest.push(not_utf8);
    assert_eq!(
        parse(args),
        Invocation::Forward {
            tool: Tool::Admin,
            args: rest
        }
    );
    assert_eq!(
        parse(os(&["enroll", "--help"])),
        Invocation::Forward {
            tool: Tool::Enroll,
            args: os(&["--help"])
        }
    );
    assert_eq!(
        parse(os(&["admin"])),
        Invocation::Forward {
            tool: Tool::Admin,
            args: Vec::new()
        }
    );
}

#[test]
fn test_scl1_help_version_and_unknown() {
    for help in ["-h", "--help", "help"] {
        assert_eq!(parse(os(&[help])), Invocation::Help, "{help}");
    }
    for version in ["-V", "--version"] {
        assert_eq!(parse(os(&[version])), Invocation::Version, "{version}");
    }
    for unknown in [
        &["status"][..],
        &["Admin"][..],
        &["--admin"][..],
        &["--help", "admin"][..],
        &["-V", "x"][..],
        &["soos-admin", "status"][..],
    ] {
        assert_eq!(parse(os(unknown)), Invocation::Unknown, "{unknown:?}");
    }
    assert_eq!(
        parse(vec![OsString::from_vec(vec![0xff])]),
        Invocation::Unknown
    );
    assert_eq!(EXIT_USAGE, 2);
    for needle in [
        "soos-cli admin",
        "soos-cli enroll",
        "soos-admin",
        "soos-enroll",
    ] {
        assert!(USAGE.contains(needle), "usage names `{needle}`");
    }
}
