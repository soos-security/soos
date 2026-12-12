//! Wiring of `soos-admin remote serve-check` (security review 2026-11-10, PWEB-01, GitHub #586,
//! item 2; matrix TSV10): the setup guide tells the owner to run it after publishing the
//! companion, the companion documentation describes it, and the NixOS package rewrites the
//! absolute `tailscale` path the check spawns.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contract tests utilize direct assertions and panics"
)]

use std::fs;
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// TSV10: setup prints the check in both publication branches (Funnel and tailnet-only), the
/// companion documentation describes it, and the NixOS package rewrites the program path.
#[test]
fn test_tsv10_serve_check_is_wired_into_setup_docs_and_nix() {
    let setup = read("scripts/setup.sh");
    let printed = setup
        .lines()
        .filter(|line| {
            line.trim_start().starts_with("info ") && line.contains("soos-admin remote serve-check")
        })
        .count();
    assert_eq!(
        printed, 2,
        "scripts/setup.sh prints `soos-admin remote serve-check` after the funnel and the serve command"
    );
    let doc = read("Docs/REMOTE_COMPANION.md");
    assert!(doc.contains("soos-admin remote serve-check"));
    assert!(doc.contains("tailscale serve status --json"));
    let nix = read("nix/package.nix");
    assert!(
        nix.contains(
            r#"--replace-fail '"/usr/bin/tailscale"' '"/run/current-system/sw/bin/tailscale"'"#
        ),
        "nix/package.nix rewrites the tailscale path of crates/admin-cli/src/programs.rs"
    );
    let source = read("crates/admin-cli/src/serve_check.rs");
    assert!(source.contains("Command::new(program)"));
    assert!(
        source.contains(".env_clear()"),
        "tailscale runs with a cleared environment"
    );
    assert!(
        !source.contains("tracing::") && !source.contains("println!"),
        "the module renders reports; it never prints or logs by itself"
    );
}
