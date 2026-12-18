//! The app program is `soos` and `soos-gui` is its deprecated alias (GitHub #832, ADR
//! 2026-12-18 "Two User-Facing Entry Points: `soos` and `soos-cli`"; matrix AEP1–AEP2).

use std::ffi::OsStr;
use std::path::Path;

use soos_gui::entry_point::{
    started_through_deprecated_alias, APP_BINARY, DEPRECATED_ALIAS, DEPRECATED_ALIAS_NOTICE,
};

/// AEP1: the package builds exactly one program, named `soos` (Cargo sets `CARGO_BIN_EXE_<name>`
/// for every binary target of the package under test).
#[test]
fn test_aep1_the_package_program_is_soos() {
    assert_eq!(APP_BINARY, "soos");
    assert_eq!(DEPRECATED_ALIAS, "soos-gui");
    let program = Path::new(env!("CARGO_BIN_EXE_soos"));
    assert_eq!(program.file_name(), Some(OsStr::new("soos")));
}

/// AEP2: only the alias name, bare or as the last path component, is the deprecated alias.
#[test]
fn test_aep2_alias_detection() {
    for alias in [
        "soos-gui",
        "/usr/bin/soos-gui",
        "./soos-gui",
        "/nix/store/x/bin/soos-gui",
    ] {
        assert!(
            started_through_deprecated_alias(OsStr::new(alias)),
            "{alias}"
        );
    }
    for other in [
        "soos",
        "/usr/bin/soos",
        "",
        "/",
        "soos-gui-old",
        "xsoos-gui",
        "/opt/soos-gui/soos",
        ".soos-gui-wrapped",
    ] {
        assert!(
            !started_through_deprecated_alias(OsStr::new(other)),
            "{other}"
        );
    }
}

/// AEP2: the notice names both programs and nothing else variable.
#[test]
fn test_aep2_notice_names_both_programs() {
    assert!(DEPRECATED_ALIAS_NOTICE.starts_with("soos-gui is a deprecated alias of soos"));
    assert!(DEPRECATED_ALIAS_NOTICE.contains("run soos"));
    assert!(!DEPRECATED_ALIAS_NOTICE.contains('/'));
}
