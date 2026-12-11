//! Static contracts of the intruder alarm (GitHub #743, architect spec
//! `AI/architect_spec_intruder_alarm.md`; ADR draft "Intruder Alarm").
//!
//! - `ia1a` (Part 1a, §1a.4 and §1a.5, matrix ITA3): the NixOS module exposes the stable
//!   root-owned lock-screen path `/etc/soos/lock-screen/<name>` through
//!   `services.soos.remote.lockScreenPrograms`, with the name assertion. CI has no `nix`, so
//!   this static check is the CI gate of the option; the module evaluation itself is host
//!   evidence (E4), not a `cargo test`.
//! - `ia1b` (Part 1b, §1b.1, §1b.11 "Invariants", matrix ITA8, ITA17, ITA18): the
//!   `soos-intruder` crate rules, its two consumers, the one passkey-free ring start in
//!   `crates/remote/src/intruder.rs`, the state file name owned by the crate, the GUI never
//!   turning the alarm on, the workspace trees and the ADR.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

/// Part 1a: `journalctl` on NixOS and a stable lock-screen path.
mod ia1a {
    use crate::remote_companion_contract::read;

    const MODULE_NIX: &str = "nix/module.nix";

    /// The module text without `#` comment lines (a needle in a comment does not count).
    fn module_code() -> String {
        read(MODULE_NIX)
            .lines()
            .filter(|line| !line.trim_start().starts_with('#'))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// ITA3: `lockScreenPrograms` (an attribute set of paths), the `/etc` entry
    /// `soos/lock-screen/<name>` and the name assertion regex are present in the module.
    #[test]
    fn test_ia1a_nix_module_exposes_stable_lock_screen_path() {
        let module = module_code();
        for needle in [
            "lockScreenPrograms",
            "lib.types.attrsOf lib.types.path",
            "\"soos/lock-screen/${name}\"",
            "builtins.match \"[a-z0-9][a-z0-9-]{0,31}\"",
        ] {
            assert!(
                module.contains(needle),
                "{MODULE_NIX} must contain {needle} (spec §1a.4)"
            );
        }
    }

    /// ITA3: the option never manages the kill switch `/etc/soos/disabled`.
    #[test]
    fn test_ia1a_nix_module_never_manages_the_kill_switch() {
        let module = module_code();
        assert!(
            !module.contains("\"soos/disabled\""),
            "{MODULE_NIX} must never manage /etc/soos/disabled"
        );
    }
}

/// Part 1b: the alarm on the PC.
mod ia1b {
    use crate::remote_companion_contract::{
        exists, production_part, read, rust_files, strip_comments, toml_table, workspace_root,
    };

    const LIB: &str = "crates/intruder/src/lib.rs";
    const MANIFEST: &str = "crates/intruder/Cargo.toml";
    const ENGINE: &str = "crates/remote/src/intruder.rs";
    const SWITCH: &str = "crates/gui/src/intruder_switch.rs";
    const CRATE_DOC: &str = "Docs/INTRUDER_CRATE.md";
    const STATE_FILE_LITERAL: &str = "\"remote-intruder-alarm.json\"";

    /// Keys of a manifest table.
    fn keys(manifest: &str, table: &str) -> Vec<String> {
        let mut keys: Vec<String> = toml_table(manifest, table)
            .iter()
            .filter_map(|line| line.split(['=', '.', ' ']).next())
            .map(|key| key.trim().to_string())
            .filter(|key| !key.is_empty())
            .collect();
        keys.sort();
        keys
    }

    /// ITA18: `lib.rs` starts with `#![forbid(unsafe_code)]` (first line that is not a
    /// comment or blank).
    #[test]
    fn test_ia1b_intruder_crate_forbids_unsafe_code() {
        let lib = read(LIB);
        let first = lib
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with("//"))
            .unwrap_or("");
        assert_eq!(first, "#![forbid(unsafe_code)]", "{LIB} must start with it");
        let manifest = read(MANIFEST);
        assert!(manifest.contains("name = \"soos-intruder\""));
        assert!(
            toml_table(&manifest, "lints").contains(&"workspace = true"),
            "{MANIFEST} uses the workspace lints"
        );
        assert!(
            toml_table(&manifest, "package").contains(&"publish.workspace = true"),
            "{MANIFEST} is not published"
        );
    }

    /// ITA18: `[dependencies]` are exactly `serde`, `serde_json`, `thiserror`, `libc`; no Tokio
    /// and no soos crate anywhere in the manifest.
    #[test]
    fn test_ia1b_intruder_dependencies_are_exact() {
        let manifest = read(MANIFEST);
        assert_eq!(
            keys(&manifest, "dependencies"),
            ["libc", "serde", "serde_json", "thiserror"],
            "{MANIFEST} [dependencies]"
        );
        for line in manifest.lines().map(str::trim) {
            let key = line.split(['=', '.', ' ']).next().unwrap_or("");
            assert!(
                key != "tokio" && !key.starts_with("soos-"),
                "{MANIFEST} must not name {key}"
            );
        }
        let root = read("Cargo.toml");
        assert!(root.contains("\"crates/intruder\""), "workspace member");
        assert!(
            root.contains("soos-intruder = { path = \"crates/intruder\", version = \"0.1.0\" }")
        );
    }

    /// ITA18: only `crates/remote` and `crates/gui` depend on `soos-intruder`, and both do.
    #[test]
    fn test_ia1b_only_remote_and_gui_depend_on_intruder() {
        let root = workspace_root();
        let mut consumers = Vec::new();
        for parent in ["crates", "tests"] {
            for entry in std::fs::read_dir(root.join(parent)).unwrap().flatten() {
                let manifest = entry.path().join("Cargo.toml");
                if !manifest.is_file() {
                    continue;
                }
                let rel = manifest
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                let content = std::fs::read_to_string(&manifest).unwrap();
                if content.lines().map(str::trim).any(|l| {
                    l.starts_with("soos-intruder ")
                        || l.starts_with("soos-intruder=")
                        || l.starts_with("soos-intruder.")
                }) {
                    consumers.push(rel);
                }
            }
        }
        consumers.sort();
        assert_eq!(
            consumers,
            ["crates/gui/Cargo.toml", "crates/remote/Cargo.toml"],
            "the consumers of soos-intruder"
        );
    }

    /// ITA18: the crate has its documentation page.
    #[test]
    fn test_ia1b_intruder_crate_doc_exists() {
        assert!(exists(CRATE_DOC), "{CRATE_DOC} must exist");
        let doc = read(CRATE_DOC);
        for needle in [
            "soos-intruder",
            "IntruderMachine",
            "remote-intruder-alarm.json",
        ] {
            assert!(doc.contains(needle), "{CRATE_DOC} must describe {needle}");
        }
    }

    /// ITA8: `RingRequest::new(` appears in `crates/remote/src` only in
    /// `server/ring_handlers.rs` and `intruder.rs` (the one passkey-free start).
    #[test]
    fn test_ia1b_ring_request_only_in_ring_handlers_and_engine() {
        let mut users: Vec<String> = rust_files("crates/remote/src")
            .into_iter()
            .filter(|(_, content)| {
                strip_comments(production_part(content)).contains("RingRequest::new(")
            })
            .map(|(rel, _)| rel)
            .collect();
        users.sort();
        assert_eq!(
            users,
            [
                "crates/remote/src/intruder.rs",
                "crates/remote/src/server/ring_handlers.rs"
            ],
            "RingRequest::new( callers"
        );
    }

    /// ITA8: the engine builds its request from `ALARM_VOLUME_PERCENT` and
    /// `ALARM_DURATION_S`, never from a literal `100` or `30`.
    #[test]
    fn test_ia1b_engine_request_uses_alarm_constants() {
        assert!(exists(ENGINE), "{ENGINE} must exist");
        let code = strip_comments(production_part(&read(ENGINE)));
        for name in ["ALARM_VOLUME_PERCENT", "ALARM_DURATION_S"] {
            assert!(code.contains(name), "{ENGINE} must name {name}");
        }
        let mut found = false;
        let mut rest = code.as_str();
        while let Some(pos) = rest.find("RingRequest::new(") {
            found = true;
            let call = &rest[pos..];
            let mut depth = 0usize;
            let mut end = call.len();
            for (i, c) in call.char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            end = i;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let args = &call[..end];
            for literal in ["100", "30"] {
                assert!(
                    !args
                        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                        .any(|token| token == literal || token.starts_with(&format!("{literal}_"))),
                    "{ENGINE}: literal {literal} next to RingRequest: {args}"
                );
            }
            rest = &rest[pos + 1..];
        }
        assert!(found, "{ENGINE} builds the alarm request");
    }

    /// ITA13: the state file name literal lives only in `crates/intruder/src`.
    #[test]
    fn test_ia1b_state_file_name_only_in_intruder_crate() {
        let mut owners: Vec<String> = rust_files("crates")
            .into_iter()
            .filter(|(rel, _)| rel.contains("/src/"))
            .filter(|(_, content)| strip_comments(content).contains(STATE_FILE_LITERAL))
            .map(|(rel, _)| rel)
            .collect();
        owners.sort();
        assert!(!owners.is_empty(), "the crate defines STATE_FILE_NAME");
        for rel in owners {
            assert!(
                rel.starts_with("crates/intruder/src/"),
                "{rel} must use soos_intruder::STATE_FILE_NAME"
            );
        }
    }

    /// ITA17: no GUI source turns the alarm on in `remote.toml`; the switch module writes only
    /// the state file.
    #[test]
    fn test_ia1b_gui_never_writes_remote_toml_for_the_alarm() {
        for (rel, content) in rust_files("crates/gui/src") {
            assert!(
                !content.contains("intruder_alarm = true"),
                "{rel} must never write intruder_alarm = true"
            );
        }
        assert!(exists(SWITCH), "{SWITCH} must exist");
        let code = strip_comments(production_part(&read(SWITCH)));
        for forbidden in [
            "write_user_file_atomically",
            "disable_remote_keys",
            ".write(true)",
            "fs::write(",
            ".append(true)",
            "File::create(",
        ] {
            assert!(
                !code.contains(forbidden),
                "{SWITCH} must not call {forbidden}"
            );
        }
        assert!(
            code.contains("write_state("),
            "{SWITCH} writes through soos_intruder"
        );
        assert!(
            code.contains("read_user_file_bounded"),
            "{SWITCH} reads remote.toml bounded"
        );
    }

    /// ITA18: the workspace trees of `AGENTS.md` and `AI/ARCHITECTURE.md` list `intruder/`.
    #[test]
    fn test_ia1b_workspace_trees_list_intruder() {
        for doc in ["AGENTS.md", "AI/ARCHITECTURE.md"] {
            assert!(
                read(doc)
                    .lines()
                    .any(|l| l.contains("intruder/") && l.contains("soos-intruder")),
                "{doc} workspace tree must list crates/intruder (soos-intruder)"
            );
        }
    }

    /// The ADR of the feature is registered.
    #[test]
    fn test_ia1b_adr_registered() {
        assert!(
            read("AI/DECISIONS.md")
                .contains("Intruder Alarm: Local Lock-Screen Trigger of the Ring Through the New"),
            "AI/DECISIONS.md must register the intruder alarm ADR"
        );
    }
}
