//! Core-dump protection of `soos-gui` (GitHub #552, review finding GUI-07; matrix GND1-GND3).
//!
//! Every rendered preview frame is copied by `egui::ColorImage::from_rgb` into an ordinary
//! `Vec<Color32>` and uploaded as a GPU texture; those copies cannot be zeroized. A crash must
//! therefore not hand the GUI's memory to systemd-coredump: `disable_core_dumps` lowers
//! `RLIMIT_CORE` to zero (soft and hard) and clears the dumpable flag, and `main` calls it before
//! anything else runs.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Test suite assertions"
)]

use std::path::Path;

use nix::sys::resource::{getrlimit, Resource};
use soos_gui::process_guard::{disable_core_dumps, CoreDumpProtection};

fn read_crate_file(relative: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// GND1: both layers take effect, the process is no longer dumpable, and a second call is
/// idempotent.
#[test]
fn test_gnd1_disable_core_dumps_zeroes_rlimit_core_and_clears_dumpable() {
    let outcome: CoreDumpProtection = disable_core_dumps();
    assert!(
        outcome.core_limit_zero,
        "setrlimit(RLIMIT_CORE, 0) must succeed"
    );
    assert!(outcome.non_dumpable, "PR_SET_DUMPABLE 0 must succeed");
    assert!(outcome.is_complete());
    assert_eq!(
        getrlimit(Resource::RLIMIT_CORE).unwrap(),
        (0, 0),
        "soft and hard RLIMIT_CORE must both be 0"
    );
    assert!(
        !nix::sys::prctl::get_dumpable().unwrap(),
        "the GUI process must no longer be dumpable"
    );
    assert!(disable_core_dumps().is_complete(), "idempotent");
}

/// GND2: a refusal of either layer is reported as incomplete protection.
#[test]
fn test_gnd2_protection_is_incomplete_when_one_layer_failed() {
    assert!(!CoreDumpProtection {
        core_limit_zero: false,
        non_dumpable: true,
    }
    .is_complete());
    assert!(!CoreDumpProtection {
        core_limit_zero: true,
        non_dumpable: false,
    }
    .is_complete());
    assert!(CoreDumpProtection {
        core_limit_zero: true,
        non_dumpable: true,
    }
    .is_complete());
}

/// GND3: the GUI binary disables core dumps as its very first statement, before the logger,
/// the argument parser, the store, the camera or the window exist, and logs an incomplete
/// outcome at `warn` level instead of stopping.
#[test]
fn test_gnd3_main_disables_core_dumps_before_anything_else() {
    let main = read_crate_file("src/main.rs");
    let body_start = main.find("fn main()").expect("src/main.rs defines fn main");
    let body = &main[body_start..];
    let guard = body
        .find("soos_gui::process_guard::disable_core_dumps()")
        .expect("main calls soos_gui::process_guard::disable_core_dumps()");
    for later in [
        "soos_gui::logging::init()",
        "GuiArgs::parse()",
        "resolve_gui_store(",
        "eframe::run_native(",
    ] {
        let at = body
            .find(later)
            .unwrap_or_else(|| panic!("main still calls {later}"));
        assert!(guard < at, "disable_core_dumps() must run before {later}");
    }
    // The first statement of main is the guard: only comments may precede it.
    let open = body.find('{').expect("main has a body");
    let before_guard = &body[open + 1..guard];
    let lines: Vec<&str> = before_guard.lines().map(str::trim).collect();
    let (binding, earlier) = lines.split_last().expect("main body is not empty");
    for line in earlier {
        assert!(
            line.is_empty() || line.starts_with("//"),
            "only comments may precede the core-dump guard in main, found: {line}"
        );
    }
    assert!(
        binding.is_empty() || (binding.starts_with("let ") && binding.ends_with('=')),
        "the guard is the first statement of main, found: {binding}"
    );
    assert!(
        body.contains(".is_complete()") && body.contains("tracing::warn!"),
        "an incomplete protection is logged at warn level"
    );
}

/// GND3: the guard uses only the safe `nix` wrappers, so the crate stays
/// `#![forbid(unsafe_code)]`.
#[test]
fn test_gnd3_guard_is_safe_code_through_nix() {
    let guard = read_crate_file("src/process_guard.rs");
    assert!(guard.contains("#![forbid(unsafe_code)]"));
    assert!(guard.contains("setrlimit"));
    assert!(guard.contains("set_dumpable(false)"));
    assert!(!guard.contains("libc::"));
    let lib = read_crate_file("src/lib.rs");
    assert!(lib.contains("#![forbid(unsafe_code)]"));
    assert!(lib.contains("pub mod process_guard;"));
}
