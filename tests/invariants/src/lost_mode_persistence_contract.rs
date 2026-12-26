//! LMV11–LMV14 (GitHub #908, owner decisions of 2026-12-23; spec
//! `AI/architect_spec_lost_mode_v2.md`): the persistent lost-mode latch is tied to the unit
//! sandboxes that must allow it (the lesson of GitHub #898: a unit forbade what the code needed),
//! the daemon wires the state directory, the upgrade adoption and the lock on arming, and the
//! remote unlock is refused in lost mode with the existing companion reason.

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

/// Source text without comment lines and before the first `#[cfg(test)]` item.
fn code(rel: &str) -> String {
    let src = read(rel);
    let src = match src.find("\n#[cfg(test)]") {
        Some(end) => src[..end].to_owned(),
        None => src,
    };
    src.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The value of `name` in `crates/presence-core/src/lost_mode.rs`.
fn state_dir_constant() -> String {
    let src = code("crates/presence-core/src/lost_mode.rs");
    let line = src
        .lines()
        .find(|l| l.contains("pub const LOST_MODE_STATE_DIR: &str = \""))
        .expect("LOST_MODE_STATE_DIR is declared");
    line.split('"').nth(1).expect("string literal").to_owned()
}

/// Every active (non-comment) directive line of the packaged unit.
fn unit_directives() -> Vec<String> {
    read("packaging/soos-daemon.service")
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

/// `path` equals `dir` or lies under it.
fn is_under(path: &str, dir: &str) -> bool {
    path == dir || path.starts_with(&format!("{}/", dir.trim_end_matches('/')))
}

/// LMV11: the latch lives under the daemon's `StateDirectory=` (persistent, root-owned), which
/// both unit definitions make writable with `ProtectSystem=strict`, and no read-only or
/// inaccessible path covers it; the writable set is exactly what it was (nothing widened).
#[test]
fn test_lmv11_persistent_latch_is_writable_in_both_units_and_nothing_is_widened() {
    let state = state_dir_constant();
    assert_eq!(state, "/var/lib/soos/latch");
    assert!(!state.starts_with("/etc"), "never /etc/soos (G302-05)");

    let unit = unit_directives();
    let has = |d: &str| unit.iter().any(|l| l == d);
    assert!(has("ProtectSystem=strict"));
    assert!(has("StateDirectory=soos"));
    assert!(has("RuntimeDirectory=soos"));
    assert!(has("RuntimeDirectoryPreserve=yes"));
    let writable: Vec<&String> = unit
        .iter()
        .filter(|l| l.starts_with("ReadWritePaths="))
        .collect();
    assert_eq!(
        writable,
        [&"ReadWritePaths=/var/lib/soos /run/soos".to_owned()],
        "the writable set is unchanged: nothing is widened"
    );
    assert!(is_under(&state, "/var/lib/soos"));
    for line in unit.iter().filter(|l| {
        l.starts_with("ReadOnlyPaths=")
            || l.starts_with("InaccessiblePaths=")
            || l.starts_with("TemporaryFileSystem=")
    }) {
        let (_, paths) = line.split_once('=').unwrap();
        for path in paths.split_whitespace() {
            let path = path.trim_start_matches(['-', '+']);
            assert!(
                !is_under(&state, path),
                "{line} hides or freezes the lost-mode state directory"
            );
        }
    }

    let module = read("nix/module.nix");
    for needle in [
        "ProtectSystem = \"strict\";",
        "StateDirectory = \"soos\";",
        "RuntimeDirectory = \"soos\";",
        "RuntimeDirectoryPreserve = \"yes\";",
        "ReadWritePaths = [ \"/var/lib/soos\" \"/run/soos\" ];",
    ] {
        assert!(module.contains(needle), "nix/module.nix: {needle}");
    }
    assert_eq!(
        module
            .lines()
            .filter(|l| !l.trim_start().starts_with('#') && l.contains("ReadWritePaths"))
            .count(),
        unit.iter()
            .filter(|l| l.starts_with("ReadWritePaths="))
            .count(),
        "one writable set in each unit definition"
    );
    for forbidden in ["ReadOnlyPaths", "InaccessiblePaths", "TemporaryFileSystem"] {
        for line in module.lines().filter(|l| l.contains(forbidden)) {
            assert!(
                !line.contains("/var/lib/soos\"") && !line.contains(&state),
                "nix/module.nix: {line}"
            );
        }
    }

    let cli = code("crates/admin-cli/src/lost_mode.rs");
    assert!(cli.contains(&format!(
        "pub const DEFAULT_STATE_FLAG_DIR: &str = \"{state}\";"
    )));
}

/// LMV12: `main.rs` prepares the state directory, wires it into the one latch object, adopts a
/// runtime latch armed before the upgrade, and hands the same object to every consumer and to
/// the lock on arming.
#[test]
fn test_lmv12_daemon_wires_the_persistent_latch_and_the_lock_on_arming() {
    let main = code("crates/daemon/src/main.rs");
    let prepare = main
        .find("prepare_state_dir(")
        .expect("main prepares the state directory");
    let build = main
        .find(".with_state_dir(PathBuf::from(LOST_MODE_STATE_DIR))")
        .expect("the latch object gets the persistent directory");
    let adopt = main
        .find(".adopt_runtime_latch()")
        .expect("main adopts the runtime latch of an upgrade");
    assert!(prepare < build && build < adopt);
    assert!(main.contains(".with_lost_mode(lost_mode.clone())"));
    assert!(main.contains("spawn_lost_mode_lock("));
    assert!(
        !main.contains(".with_runtime_dir(lost_mode.dir().to_path_buf())"),
        "the presence switch probes the same two-location latch object"
    );

    let guard = code("crates/daemon/src/lost_mode_guard.rs");
    assert!(guard.contains(".lock_seat_sessions()"));
    for forbidden in [
        "unlock_session",
        "UnlockSession",
        "/etc/soos",
        "remove_file(",
    ] {
        assert!(
            !guard.contains(forbidden),
            "lost_mode_guard.rs only locks and never clears: {forbidden}"
        );
    }
    for forbidden in [".unwrap()", ".expect("] {
        assert!(!guard.contains(forbidden), "no panic path: {forbidden}");
    }
}

/// LMV13: the daemon refuses the remote unlock permit in lost mode before the key mode is read.
#[test]
fn test_lmv13_dispatcher_refuses_the_permit_in_lost_mode_first() {
    let dispatcher = code("crates/daemon/src/dispatcher.rs");
    let handler = dispatcher
        .split("fn handle_remote_unlock_permit(")
        .nth(1)
        .and_then(|rest| rest.split("\n    }\n").next())
        .expect("handler");
    let lost = handler
        .find("self.lost_mode_refuses()")
        .expect("the permit asks the latch");
    let key = handler
        .find("self.key_mode.allows_remote_unlock()")
        .expect("then the key mode");
    assert!(lost < key, "lost mode is checked first");
    assert!(
        handler.contains("return self.lost_mode_permit_refusal(peer_uid, uid_hint, request_id);")
    );
    let gate = dispatcher
        .split("fn handle_remote_unlock_gate(")
        .nth(1)
        .and_then(|rest| rest.split("\n    }\n").next())
        .expect("gate handler");
    let lost = gate
        .find("self.lost_mode_refuses()")
        .expect("kind 8 asks the latch");
    let key = gate
        .find("self.key_mode.allows_remote_unlock()")
        .expect("then the key mode");
    assert!(lost < key, "lost mode is checked first for kind 8 too");
    let refusal = dispatcher
        .split("fn lost_mode_permit_refusal(")
        .nth(1)
        .and_then(|rest| rest.split("\n    }\n").next())
        .expect("refusal");
    assert!(
        refusal.contains("Verdict::Unavailable") && refusal.contains("ReasonClass::PolicyRefused")
    );
    assert!(refusal.contains("debug!(") && !refusal.contains("warn!("));
    let helper = dispatcher
        .split("fn lost_mode_refuses(&self) -> bool {")
        .nth(1)
        .and_then(|rest| rest.split("\n    }\n").next())
        .expect("helper");
    assert!(helper.contains("rule.enforce()") && helper.contains("LostMode::is_engaged"));
}

/// LMV16 (owner requirement of 2026-12-23): lost mode refuses only what opens a session. The
/// ring, intruder alarm and locate handlers of the companion, and the history of locks and unlocks
/// (GitHub #921), never read lost mode or the unlock permit, and the server asks the daemon's permit at exactly one place (the unlock flow).
#[test]
fn test_lmv16_only_the_unlock_reads_lost_mode_in_the_companion() {
    for rel in [
        "crates/remote/src/server/ring_handlers.rs",
        "crates/remote/src/server/intruder_handlers.rs",
        "crates/remote/src/server/locate_handlers.rs",
        "crates/remote/src/ring.rs",
        "crates/remote/src/server/activity_handlers.rs",
        "crates/remote/src/unlock_history.rs",
        "crates/remote/src/unlock_grant.rs",
    ] {
        let src = code(rel);
        for needle in ["lost_mode", "LostMode", "unlock_permit", "UnlockPermit"] {
            assert!(
                !src.contains(needle),
                "{rel} must not read lost mode: {needle}"
            );
        }
    }
    let server = code("crates/remote/src/server.rs");
    assert_eq!(
        server.matches("permit.check().await").count(),
        1,
        "the permit is asked once, by the unlock flow"
    );
    let daemon_guard = code("crates/daemon/src/lost_mode_guard.rs");
    for needle in ["soos_ring", "ring_", "intruder", "alarm"] {
        assert!(
            !daemon_guard.to_lowercase().contains(needle),
            "the lock on arming never touches the ring or the alarm: {needle}"
        );
    }
}

/// LMV14: the companion maps the refusal to the existing `403 unlock_disabled`.
#[test]
fn test_lmv14_companion_reuses_the_unlock_disabled_reason() {
    let permit = code("crates/remote/src/unlock_permit.rs");
    assert!(permit.contains(
        "(Verdict::Unavailable, ReasonClass::PolicyRefused) => Ok(UnlockPermit::LostMode)"
    ));
    let server = code("crates/remote/src/server.rs");
    let arm = server
        .find("Ok(UnlockPermit::LostMode) => {")
        .expect("unlock_flow handles lost mode");
    let rest = &server[arm..];
    let end = rest.find('}').expect("arm end");
    assert!(rest[..end].contains("return Response::json(403, \"unlock_disabled\");"));
    let app = read("crates/remote/assets/app.js");
    assert!(app.contains("unlock_disabled:"), "the phone keeps its text");
}
