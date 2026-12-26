//! Repository-wide pins for the presence defaults and the remote half of lost mode (security
//! review 2026-11-10 batch 9, GitHub #486: findings #516 DPRS-02, #518 DPRSC-01 and #570
//! PPHY-02; owner rulings of 2026-12-03; matrix rows DPRS02-7, DPRSC01-1 and RMCLM-3).
//!
//! These checks pin the properties a future change could silently break without failing a
//! behavioural test: that every production enrollment path applies the per-user presence
//! default, that the daemon only ever *reads* the marker, that the absence arm is wired and
//! measures light on the presence path only, that the setup warning is read from the authselect
//! configuration file and never from a name-based scan, and that the companion has no route
//! that clears lost mode.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn workspace_root() -> PathBuf {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set");
    Path::new(&manifest_dir)
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// Source text before the first `#[cfg(test)]` item.
fn production(rel: &str) -> String {
    let src = read(rel);
    match src.find("\n#[cfg(test)]") {
        Some(end) => src[..end].to_owned(),
        None => src,
    }
}

/// The lines of `src` that do not start with the comment marker `prefix`.
fn code_lines<'a>(src: &'a str, prefix: &str) -> Vec<&'a str> {
    src.lines()
        .filter(|line| !line.trim_start().starts_with(prefix))
        .collect()
}

/// DPRS02-7: every production path that creates a template uses the presence-default variants;
/// the plain `enroll` / `enroll_if_absent` of the store stay neutral and are never called by
/// the enrollment tool or the GUI directly.
#[test]
fn test_pdc_enrollment_paths_apply_the_presence_default() {
    for rel in [
        "crates/enrollment-cli/src/service.rs",
        "crates/enrollment-cli/src/main.rs",
        "crates/gui/src/store_tasks.rs",
        "crates/gui/src/app.rs",
    ] {
        let src = production(rel);
        for line in code_lines(&src, "//") {
            assert!(
                !line.contains("store.enroll(") && !line.contains(".enroll_if_absent("),
                "{rel}: a production enrollment must use the *_with_presence_default variants \
                 (a new enrollment defaults to presence off): {line}"
            );
            assert!(
                !line.contains(".enroll(&template)"),
                "{rel}: a production enrollment must use enroll_with_presence_default: {line}"
            );
        }
    }
    let service = production("crates/enrollment-cli/src/service.rs");
    assert!(service.contains("enroll_with_presence_default(&template)"));
    assert!(service.contains("enroll_if_absent_with_presence_default(&template)"));
    let tasks = production("crates/gui/src/store_tasks.rs");
    assert!(tasks.contains("enroll_with_presence_default(&template)"));
    // The primitives stay neutral: an existing enrollment (no marker) keeps presence.
    let presence = production("crates/biometric-store/src/presence.rs");
    assert!(presence.contains("pub const PRESENCE_OFF_SUFFIX: &str = \".presence-off\";"));
    let store = production("crates/biometric-store/src/store.rs");
    assert!(
        !store.contains("presence-off") && !store.contains("PRESENCE_OFF_SUFFIX"),
        "the plain enroll / enroll_if_absent must stay neutral (no marker): upgrade impact is nil"
    );
}

/// DPRS02-7: the daemon only reads the marker (it never creates or removes one) and reads it
/// before the template.
#[test]
fn test_pdc_daemon_only_reads_the_marker() {
    // The daemon family: the daemon and every crate extracted from it (GitHub #671, SPL4).
    for dir in crate::remote_companion_contract::DAEMON_FAMILY_SRC_DIRS {
        for entry in fs::read_dir(workspace_root().join(dir)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "rs") {
                let rel = format!("{dir}/{}", path.file_name().unwrap().to_string_lossy());
                let src = production(&rel);
                assert!(
                    !src.contains("set_presence_enabled") && !src.contains("with_presence_default"),
                    "{rel}: the daemon must never write the presence marker"
                );
            }
        }
    }
    let worker = production("crates/daemon/src/presence/worker.rs");
    let opt_in = worker
        .find("presence_enabled(entry.uid)")
        .expect("the worker consults the per-user opt-in");
    let template = worker
        .find("biometric_store.get(entry.uid)")
        .expect("the worker reads the template");
    assert!(
        opt_in < template,
        "the opt-in is checked before the template is read"
    );
}

/// DPRS02-7: the absence arm is wired in the shipped daemon, measures light on the background
/// (presence) priority only, and its outcome refuses the unlock.
#[test]
fn test_pdc_daemon_wires_the_absence_arm_and_measures_light() {
    let main = production("crates/daemon/src/main.rs");
    assert!(
        main.contains(".with_absence_arm()"),
        "main.rs must enable the absence arm"
    );
    let consensus = production("crates/daemon/src/consensus.rs");
    assert!(consensus.contains("frame_scene_usable"));
    assert!(
        consensus.contains("ctx.priority == InferencePriority::Background"),
        "only the presence path measures the scene: the PAM path is unchanged"
    );
    let worker = production("crates/daemon/src/presence/worker.rs");
    assert!(worker.contains("ScanOutcome::AwaitingAbsence"));
    assert!(worker.contains("ABSENCE_ARM_CAPTURES"));
}

/// DPRS02-7: the scene thresholds are pinned; moving one is a security decision (darkness must
/// stay "not absence"), not a tuning tweak.
#[test]
fn test_pdc_scene_thresholds_are_pinned() {
    let scene = production("crates/vision/src/scene.rs");
    for pinned in [
        "pub const MIN_SCENE_MEAN_LUMA: f32 = 40.0;",
        "pub const MAX_SCENE_MEAN_LUMA: f32 = 230.0;",
        "pub const MIN_SCENE_BLOCK_SPREAD: f32 = 12.0;",
        "pub const SCENE_GRID: usize = 8;",
    ] {
        assert!(scene.contains(pinned), "{pinned}");
    }
    let presence = production("crates/presence-core/src/lib.rs");
    assert!(presence.contains("pub const ABSENCE_ARM_CAPTURES: u32 = 3;"));
}

/// DPRSC01-1: the setup warning reads the authselect configuration file, never runs the tool
/// and never scans the PAM stacks by module name (owner ruling of 2026-12-03).
#[test]
fn test_pdc_setup_warns_about_a_second_factor_without_scanning_pam() {
    let setup = read("scripts/setup.sh");
    let code: String = code_lines(&setup, "#").join("\n");
    assert!(code.contains("authselect_has_u2f_2fa()"));
    assert!(code.contains("with-pam-u2f-2fa"));
    assert!(code.contains("/authselect/authselect.conf"));
    for banned in ["pam_u2f", "pam_yubico", "pam_oath", "pam_u2f.so"] {
        assert!(
            !code.contains(banned),
            "setup.sh must not scan PAM stacks for {banned}: the review's name-based heuristic \
             was deliberately not implemented (matrix DPRSC01-1)"
        );
    }
    // Behavioural: run the real function against fixture files.
    let function_start = setup.find("authselect_has_u2f_2fa() {").expect("function");
    let rest = &setup[function_start..];
    let function = &rest[..rest.find("\n}\n").expect("function end") + 3];
    let dir = std::env::temp_dir().join(format!("soos-pdc-setup-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("authselect")).unwrap();
    let conf = dir.join("authselect/authselect.conf");
    let run = |content: Option<&str>| -> bool {
        match content {
            Some(text) => fs::write(&conf, text).unwrap(),
            None => {
                let _ = fs::remove_file(&conf);
            }
        }
        let script = format!(
            "set -euo pipefail\nSYSCONFDIR='{}'\n{function}\nif authselect_has_u2f_2fa; then echo yes; else echo no; fi",
            dir.display()
        );
        let out = Command::new("bash").arg("-c").arg(script).output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim() == "yes"
    };
    assert!(run(Some("sssd\nwith-faillock\nwith-pam-u2f-2fa\n")));
    assert!(run(Some("sssd\r\nwith-pam-u2f-2fa\r\n")));
    assert!(
        !run(Some("sssd\nwith-faillock\nwith-pam-u2f\n")),
        "only the 2fa feature warns"
    );
    assert!(
        !run(Some("sssd\nwith-pam-u2f-2fa-extra\n")),
        "an exact feature name"
    );
    assert!(!run(None), "no authselect configuration: no warning");
    let _ = fs::remove_dir_all(&dir);
}

/// DPRSC01-1: the limitation is stated where the choice is made, in the same plain words.
#[test]
fn test_pdc_the_limitation_is_stated_where_the_choice_is_made() {
    let daemon = read("Docs/DAEMON.md");
    assert!(daemon.contains("does not run the locker's own PAM stack"));
    assert!(daemon.contains("a second factor included"));
    let gui = read("crates/gui-onboarding/src/onboarding.rs");
    assert!(gui.contains("second factor included"));
    assert!(gui.contains("authentication modules"));
    let adr = read("AI/DECISIONS.md");
    assert!(adr.contains("**Amendment (2026-12-03, security review 2026-11-10 batch 9"));
    assert!(
        adr.contains("nothing changes for a current enrollment"),
        "the ADR must state the upgrade impact so nobody 'fixes' it later"
    );
    assert!(adr.contains("darkness is never absence"));
    assert!(adr.contains("deliberately not implemented"));
    let main = read("crates/enrollment-cli/src/main.rs");
    assert!(main.contains("second factor"));
}

/// RMCLM-3: the companion's route table has exactly the two lost-mode paths and no path that
/// clears, disarms or otherwise reverses lost mode; the only verb is `POST`.
#[test]
fn test_pdc_remote_has_no_route_that_clears_lost_mode() {
    let routes = production("crates/remote/src/routes.rs");
    let mut paths = Vec::new();
    for line in routes.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("pub const ") && trimmed.contains("_PATH") && trimmed.contains('"') {
            let value = trimmed.split('"').nth(1).unwrap_or("");
            if value.contains("lost") {
                paths.push(value.to_owned());
            }
        }
    }
    paths.sort();
    assert_eq!(
        paths,
        vec![
            "/api/auth/lost-mode/options".to_owned(),
            "/api/lost-mode".to_owned()
        ]
    );
    for banned in [
        "clear", "disarm", "unarm", "reset", "off", "disable", "remove",
    ] {
        assert!(
            !paths.iter().any(|p| p.contains(banned)),
            "no remote path may reverse lost mode: {banned}"
        );
    }
    let server = production("crates/remote/src/server.rs");
    assert!(
        !server.contains("lost_mode_clear") && !server.contains("clear_lost_mode"),
        "the server has no clearing handler"
    );
    let lost = production("crates/remote/src/lost_mode.rs");
    assert!(
        !lost.contains("RequestKind::Auth") && lost.contains("RequestKind::LostMode"),
        "the daemon client sends only the arming request"
    );
    let docs = read("Docs/REMOTE_COMPANION.md");
    assert!(docs.contains("There is no way to clear it from the phone, by design"));
}
