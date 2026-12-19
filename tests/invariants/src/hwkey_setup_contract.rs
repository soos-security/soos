//! The physical security key unlock in setup (GitHub #817 PR 5, second part; ADR 2026-12-18
//! "Physical Security Key Sandbox Drop-ins and Review Follow-ups", amendment of the second
//! part; matrix HWU6).
//!
//! The mode names live in `soos-hwkey` (`KeyMode::ALL`): the writer and setup never copy them,
//! and the wizard's mirror (its crate keeps light dependencies, STW12) is pinned equal here. The
//! uninstaller removes only the packaged drop-ins, and the docs record the change.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics and indexing"
)]

use std::fs;
use std::path::{Path, PathBuf};

const ADR_TITLE: &str = "Physical Security Key Sandbox Drop-ins and Review Follow-ups";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// Code lines only (`//` comment lines dropped).
fn code(rel: &str) -> String {
    read(rel)
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The quoted names of `soos_hwkey::KeyMode::ALL`, in order, through `as_str`.
fn key_mode_names() -> Vec<String> {
    let mode = code("crates/hwkey/src/mode.rs");
    let all = mode
        .split("pub const ALL: [KeyMode; 4] = [")
        .nth(1)
        .and_then(|rest| rest.split("];").next())
        .expect("KeyMode::ALL");
    all.split(',')
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(|variant| {
            let variant = variant.trim_start_matches("Self::");
            let arm = format!("Self::{variant} => \"");
            let start = mode
                .find(&arm)
                .unwrap_or_else(|| panic!("as_str of {variant}"))
                + arm.len();
            let end = mode[start..].find('"').unwrap() + start;
            mode[start..end].to_string()
        })
        .collect()
}

/// HWU6: the wizard's mirror equals `KeyMode::ALL`, `parse` uses that list, and neither the
/// writer nor setup copies it or the plain-stick rule.
#[test]
fn test_hwu6_mode_names_have_one_source() {
    let names = key_mode_names();
    assert_eq!(names, ["off", "key_only", "key_and_face", "fallback"]);
    let mode = code("crates/hwkey/src/mode.rs");
    assert!(mode.contains("Self::ALL.into_iter().find(|m| m.as_str() == text)"));

    let decisions = code("crates/setup-tui/src/decisions.rs");
    let quoted: Vec<String> = names.iter().map(|n| format!("\"{n}\"")).collect();
    assert!(
        decisions.contains(&format!(
            "pub const KEY_UNLOCK_MODES: [&str; 4] = [{}];",
            quoted.join(", ")
        )),
        "the wizard mirrors KeyMode::ALL in order"
    );
    assert!(decisions.contains("pub const KEY_UNLOCK_WITH_FACE: &str = \"key_and_face\";"));

    let writer = code("crates/admin-cli/src/key_unlock_config.rs");
    for needed in ["KeyMode::parse(", "KeyMode::ALL", "KeyPolicy::new("] {
        assert!(writer.contains(needed), "the writer uses `{needed}`");
    }
    for name in &quoted[1..] {
        assert!(
            !writer.contains(name.as_str()),
            "the writer copies no mode name {name}"
        );
    }
    let config = code("crates/daemon/src/config.rs");
    assert!(config.contains("soos_hwkey::KeyMode::parse(&mode)"));

    let setup: Vec<String> = read("scripts/setup.sh")
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .map(str::to_owned)
        .collect();
    for line in &setup {
        let t = line.trim_start();
        assert!(
            !(t.contains("key_only|") || t.contains("|key_and_face")),
            "setup copies no mode list: {line}"
        );
        assert!(
            !t.contains("!= key_and_face") && !t.contains("== key_and_face"),
            "the plain-stick rule is soos-admin's: {line}"
        );
    }
}

/// HWU6: the uninstaller removes the two drop-ins only when they carry the packaged marker
/// line, never through a symbolic link, and the marker is the first line of both files.
#[test]
fn test_hwu6_uninstall_removes_only_marked_drop_ins() {
    let marker = "# soos-daemon drop-in: ";
    for drop_in in ["hwkey-fido2.conf", "hwkey-stick.conf"] {
        let text = read(&format!("packaging/hwkey/{drop_in}"));
        assert!(text.starts_with(marker), "{drop_in} starts with the marker");
    }
    let uninstall = read("scripts/uninstall.sh");
    let block = uninstall
        .split("DAEMON_DROP_IN_DIR=\"${TARGET_SYSTEMD_DIR}/soos-daemon.service.d\"")
        .nth(1)
        .and_then(|rest| rest.split("\nfi\n").next())
        .expect("the drop-in block");
    for needle in [
        "if [[ -L \"${DAEMON_DROP_IN_DIR}\" ]]; then",
        "50-soos-hwkey-fido2.conf 50-soos-hwkey-stick.conf",
        "! -L \"${drop_in}\"",
        "[[ \"${drop_in_first}\" == \"# soos-daemon drop-in: \"* ]]",
        "rm -f -- \"${DAEMON_DROP_IN_DIR:?}/${drop_in_name:?}\"",
        "Keeping ${drop_in}: it is not a soos drop-in",
    ] {
        assert!(block.contains(needle), "uninstall: `{needle}`");
    }
}

/// HWU6: the ADR amendment, the docs, the matrix and the walkthrough record the change.
#[test]
fn test_hwu6_adr_docs_matrix_and_walkthrough() {
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .split("\n* **[")
        .find(|entry| entry.contains(ADR_TITLE) && entry.starts_with("2026-12-18]"))
        .expect("the PR 5 ADR");
    let amendment = adr
        .lines()
        .find(|l| l.contains("*Amendment of 2026-12-18 (second part of #817 PR 5"))
        .expect("the amendment of the second part");
    for needle in [
        "soos-admin key-unlock",
        "--key-unlock",
        "--key-plain-stick",
        "Advanced",
        "--check-config",
        "daemon-reload",
        "key_unlock_written",
        "never asks for a PIN",
        "no stronger than the face alone",
        "KeyMode::ALL",
        "STW12",
        "stick-lock-",
        "inode",
        "`ReadWritePaths` not narrowed",
        "GUI row deferred",
        "HWK17, HWP8 pending",
        "Test contract changes",
    ] {
        assert!(
            amendment.contains(needle),
            "the amendment covers `{needle}`"
        );
    }
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for row in [
        "| HWU1 |", "| HWU2 |", "| HWU3 |", "| HWU4 |", "| HWU5 |", "| HWU6 |",
    ] {
        assert!(matrix.contains(row), "matrix row {row}");
    }
    assert!(root()
        .join("AI/walkthroughs/440_hwkey_setup_advanced_mode.md")
        .is_file());
    let daemon = read("Docs/DAEMON.md");
    for needle in [
        "## 8c. Setting the Security Key Unlock Up (GitHub #817 PR 5)",
        "soos-admin key-unlock",
        "--key-unlock",
        "can always be",
    ] {
        assert!(daemon.contains(needle), "Docs/DAEMON.md: `{needle}`");
    }
    let pkg = read("Docs/PACKAGING_AND_PROVISIONING.md");
    assert!(pkg.contains("| key unlock | root |") && pkg.contains("--key-plain-stick"));
    let tui = read("Docs/SETUP_TUI_CRATE.md");
    assert!(tui.contains("`key_unlock`") && tui.contains("`key_plain_stick`"));
    let adapter = read("Docs/HWKEY_ADAPTER_CRATE.md");
    assert!(adapter.contains("stick_lock(&VolumeId)") && adapter.contains("stick_lock_tag"));
}

/// HWK40 (GitHub #817, review of PR #864): the presence unlock path reads the key mode. The one
/// `UnlockSession` call of the presence worker is preceded, in the same function, by the
/// key-mode check; the tick skips before the camera in a key mode; the daemon wires
/// `[hwkey] mode` into the worker; and the decision is `KeyMode::allows_presence_unlock`, false
/// exactly for the modes that require the key. Nothing else in the daemon calls
/// `unlock_session`.
#[test]
fn test_hwk40_presence_unlock_path_reads_the_key_mode() {
    let worker = code("crates/daemon/src/presence/worker.rs");
    let calls: Vec<usize> = worker
        .match_indices("self.logind.unlock_session(")
        .map(|(i, _)| i)
        .collect();
    assert_eq!(calls.len(), 1, "one UnlockSession call in the worker");
    let call = calls[0];
    let function_start = worker[..call]
        .rfind("\n    async fn ")
        .expect("enclosing fn");
    let check = worker[function_start..call]
        .rfind("if self.key_mode_refuses() {")
        .expect("the key-mode check precedes UnlockSession in the same function");
    assert!(
        worker[function_start + check..call].contains("return ScanOutcome::KeyModeRefused;"),
        "the check refuses the unlock"
    );
    let tick = worker
        .split("pub async fn tick(&mut self) -> PresenceTick {")
        .nth(1)
        .expect("tick");
    let skip = tick
        .find("return self.skip(SkipReason::KeyModeRequiresKey);")
        .expect("the tick skips in a key mode");
    let select = tick.find("self.select(due, &snapshot)").expect("select");
    assert!(skip < select, "before the template read and the camera");
    assert!(worker.contains("if self.key_mode_allows_presence {"));

    let main = code("crates/daemon/src/main.rs");
    assert!(
        main.contains(
            ".with_key_mode(\n            config.hwkey.mode.allows_presence_unlock(),\n            config.hwkey.mode.as_str(),\n        )"
        ),
        "the daemon wires [hwkey] mode into the presence worker"
    );
    let mode = code("crates/hwkey/src/mode.rs");
    let body = mode
        .split("pub fn allows_presence_unlock(self) -> bool {")
        .nth(1)
        .and_then(|rest| rest.split("\n    }\n").next())
        .expect("allows_presence_unlock");
    assert!(
        body.contains("Self::Off | Self::Fallback => true"),
        "{body}"
    );
    assert!(
        body.contains("Self::KeyOnly | Self::KeyAndFace => false"),
        "{body}"
    );
    assert!(!body.contains("_ =>"), "exhaustive: a new mode must decide");

    // The whole daemon family (SPL4): `soos-admission` and `soos-presence-core` included.
    for (rel, content) in crate::remote_companion_contract::daemon_family_rust_files() {
        if rel.ends_with("presence/worker.rs") || rel.ends_with("presence/logind.rs") {
            continue;
        }
        // GitHub #684: the tap unlock unlocks too, and reads the key mode first (the remote
        // unlock rule of HWK45: `key_only` and `key_and_face` refuse it).
        if rel.ends_with("proximity/tap_unlock.rs") {
            assert!(content.contains("remote_unlock_allowed: self.remote_unlock_allowed"));
            assert!(main.contains("config.hwkey.mode.allows_remote_unlock(),"));
            continue;
        }
        let code_only = content
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            !code_only.contains(".unlock_session("),
            "{rel} must not unlock a session"
        );
    }
}

/// HWK45 (owner decision of 2026-12-19 on #817: "key required" means required everywhere): the
/// companion's remote unlock asks the daemon before its one `UnlockSession`, and the daemon
/// answers from `[hwkey] mode`. The single `unlock_session(` call of `soos-remote` is preceded,
/// in `unlock_flow`, by the permit check whose `KeyRequired` arm returns `403 key_required`; the
/// service binary wires the daemon client; the dispatcher answers `RemoteUnlockPermit` before
/// any pipeline step from `KeyMode::allows_remote_unlock`, wired by `main.rs` for every mode; the
/// decision is exhaustive and false exactly for the modes that require the key; setup, the web
/// app and the docs say so.
#[test]
fn test_hwk45_remote_unlock_path_reads_the_key_mode() {
    // soos-remote: the permit precedes the one UnlockSession of the unlock flow.
    let server = code("crates/remote/src/server.rs");
    let calls: Vec<usize> = server
        .match_indices(".unlock_session(")
        .map(|(i, _)| i)
        .collect();
    assert_eq!(calls.len(), 1, "one UnlockSession call in the companion");
    let call = calls[0];
    let flow = server[..call]
        .rfind("\nasync fn unlock_flow<")
        .expect("the call is in unlock_flow");
    assert!(
        !server[flow + 1..call].contains("\nasync fn ")
            && !server[flow + 1..call].contains("\nfn "),
        "the UnlockSession call is inside unlock_flow"
    );
    let check = server[flow..call]
        .find("match permit.check().await {")
        .expect("the permit check precedes UnlockSession in unlock_flow");
    let refusal = &server[flow + check..call];
    assert!(
        refusal.contains("Ok(UnlockPermit::KeyRequired) => {")
            && refusal.contains("return Response::json(403, \"key_required\");"),
        "a key mode refuses the unlock"
    );
    assert!(
        refusal.contains("Err(err) => {")
            && refusal.contains("return Response::json(503, \"unavailable\");"),
        "no answer refuses the unlock"
    );
    let remote_main = code("crates/remote/src/main.rs");
    assert!(
        remote_main.contains(".with_unlock_permit(Arc::new(DaemonUnlockPermitClient::new("),
        "the companion binary wires the daemon permit client"
    );
    let permit = code("crates/remote/src/unlock_permit.rs");
    assert!(permit.contains(".send(RequestKind::RemoteUnlockPermit)"));
    assert!(permit
        .contains("(Verdict::Allow, ReasonClass::PolicyRefused) => Ok(UnlockPermit::Permitted)"));

    // soos-daemon: answered before the pipeline, from the configured mode.
    let dispatcher = code("crates/daemon/src/dispatcher.rs");
    let step = dispatcher
        .find("if req.kind == RequestKind::RemoteUnlockPermit {")
        .expect("the dispatcher answers the permit");
    let auth_only = dispatcher
        .find("if req.kind == RequestKind::PreviewFrame {")
        .expect("preview step");
    assert!(step < auth_only, "before the preview and Auth steps");
    let handler = dispatcher
        .split("fn handle_remote_unlock_permit(")
        .nth(1)
        .and_then(|rest| rest.split("\n    }\n").next())
        .expect("handler");
    assert!(
        handler.contains("if self.key_mode.allows_remote_unlock() {"),
        "{handler}"
    );
    assert!(handler.contains("Verdict::Deny"), "{handler}");
    let daemon_main = code("crates/daemon/src/main.rs");
    assert!(
        daemon_main
            .contains("dispatcher_builder = dispatcher_builder.with_key_mode(config.hwkey.mode);"),
        "the daemon wires [hwkey] mode into the dispatcher for every mode"
    );

    let mode = code("crates/hwkey/src/mode.rs");
    let body = mode
        .split("pub fn allows_remote_unlock(self) -> bool {")
        .nth(1)
        .and_then(|rest| rest.split("\n    }\n").next())
        .expect("allows_remote_unlock");
    assert!(
        body.contains("Self::Off | Self::Fallback => true"),
        "{body}"
    );
    assert!(
        body.contains("Self::KeyOnly | Self::KeyAndFace => false"),
        "{body}"
    );
    assert!(!body.contains("_ =>"), "exhaustive: a new mode must decide");

    assert!(read("scripts/setup.sh").contains("the phone's remote unlock is refused too"));
    assert!(read("crates/remote/assets/app.js").contains(
        "key_required: \"Remote unlock is disabled while a security key is required on the PC\""
    ));
    assert!(read("Docs/IPC_PROTOCOL.md").contains("| `RequestKind::RemoteUnlockPermit` | 5 |"));
    assert!(read("Docs/DAEMON.md").contains("| `RequestKind::RemoteUnlockPermit` (GitHub #817"));
    assert!(read("Docs/REMOTE_COMPANION.md").contains("`403 key_required`"));
    assert!(read("AI/DECISIONS.md")
        .contains("Remote unlock in a key mode (owner decision of 2026-12-19)"));
}
