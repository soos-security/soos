//! The `soos-remote` unit sandbox allows what the self-origin check needs (GitHub #898,
//! regression of GitHub #601 RIDN-01; ADR 2026-12-22 "The `soos-remote` Unit Allows
//! `AF_NETLINK` for the Self-Origin Enumeration"; matrix RSO8, RSO9):
//!
//! - RSO8 `self_origin::system_self_addresses` lists the host's addresses with `getifaddrs`,
//!   which glibc implements with an `AF_NETLINK` (`NETLINK_ROUTE`) socket. Under
//!   `RestrictAddressFamilies=AF_UNIX` that socket fails with `EAFNOSUPPORT`, the list is
//!   unavailable and every forwarded tailnet request is answered `503 unavailable`. Both
//!   definitions of the user unit (`packaging/soos-remote.service` and the `soos-remote` user
//!   unit of `nix/module.nix`) therefore carry exactly `AF_UNIX AF_NETLINK`: never an IP or
//!   packet family, and no other unit gains `AF_NETLINK`;
//! - RSO9 documentation, ADR, matrix rows and walkthrough 468.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use crate::remote_companion_contract::{exists, read, workspace_root};

const SELF_ORIGIN: &str = "crates/remote/src/self_origin.rs";
const REMOTE_UNIT: &str = "packaging/soos-remote.service";
const MODULE_NIX: &str = "nix/module.nix";
const REMOTE_NIX_UNIT: &str = "systemd.user.services.soos-remote = ";
const UNIT_FAMILIES: &str = "RestrictAddressFamilies=AF_UNIX AF_NETLINK";
const NIX_FAMILIES: &str = "RestrictAddressFamilies = \"AF_UNIX AF_NETLINK\";";
const ADR_TITLE: &str =
    "The `soos-remote` Unit Allows `AF_NETLINK` for the Self-Origin Enumeration";
const WALKTHROUGH: &str = "AI/walkthroughs/468_remote_netlink_self_origin.md";

/// Address families the companion must never be able to open.
const FORBIDDEN_FAMILIES: [&str; 3] = ["AF_INET", "AF_INET6", "AF_PACKET"];

/// The `soos-remote` user unit block of the NixOS module, up to its closing `};`.
fn remote_nix_block(module: &str) -> &str {
    let start = module
        .find(REMOTE_NIX_UNIT)
        .expect("nix/module.nix defines the soos-remote user unit");
    let block = &module[start..];
    let end = block
        .find("\n    };\n")
        .expect("the soos-remote user unit block is closed");
    &block[..end]
}

/// Whitespace-separated family names of an address-family value.
fn families(value: &str) -> Vec<&str> {
    value.split_whitespace().collect()
}

#[test]
fn test_rso8_remote_unit_allows_the_self_origin_enumeration() {
    // The tie: the production source enumerates the interfaces through getifaddrs.
    let code = read(SELF_ORIGIN);
    assert!(
        code.contains("nix::ifaddrs::getifaddrs()"),
        "{SELF_ORIGIN}: the production address source is getifaddrs; if it changes, revisit \
         the unit's address families (RSO8)"
    );

    // packaging/soos-remote.service: exactly one line, exactly AF_UNIX AF_NETLINK.
    let unit = read(REMOTE_UNIT);
    let lines: Vec<&str> = unit
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("RestrictAddressFamilies="))
        .collect();
    assert_eq!(
        lines,
        vec![UNIT_FAMILIES],
        "{REMOTE_UNIT}: getifaddrs needs AF_NETLINK; nothing else is allowed"
    );
    let value = lines[0].trim_start_matches("RestrictAddressFamilies=");
    assert_eq!(families(value), ["AF_UNIX", "AF_NETLINK"]);
    for forbidden in FORBIDDEN_FAMILIES {
        assert!(
            !families(value).contains(&forbidden),
            "{REMOTE_UNIT} must never allow {forbidden}"
        );
    }

    // nix/module.nix: the soos-remote user unit carries the same set.
    let module = read(MODULE_NIX);
    let block = remote_nix_block(&module);
    let nix_lines: Vec<&str> = block
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("RestrictAddressFamilies"))
        .collect();
    assert_eq!(
        nix_lines,
        vec![NIX_FAMILIES],
        "{MODULE_NIX}: the soos-remote user unit mirrors {REMOTE_UNIT}"
    );

    // No other unit gains AF_NETLINK.
    let netlink: Vec<&str> = module
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#') && l.contains("AF_NETLINK"))
        .collect();
    assert_eq!(
        netlink,
        vec![NIX_FAMILIES],
        "{MODULE_NIX}: only the soos-remote user unit allows AF_NETLINK"
    );
    for entry in std::fs::read_dir(workspace_root().join("packaging")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if name == "soos-remote.service" || !name.ends_with(".service") {
            continue;
        }
        assert!(
            !std::fs::read_to_string(&path)
                .unwrap()
                .contains("AF_NETLINK"),
            "packaging/{name} must not allow AF_NETLINK"
        );
    }
}

#[test]
fn test_rso9_docs_adr_matrix_walkthrough() {
    let doc = read("Docs/REMOTE_COMPANION.md");
    for needle in [UNIT_FAMILIES, "getifaddrs", "EAFNOSUPPORT", "AF_INET"] {
        assert!(
            doc.contains(needle),
            "Docs/REMOTE_COMPANION.md must name {needle}"
        );
    }
    assert!(
        read("AI/DECISIONS.md").contains(ADR_TITLE),
        "AI/DECISIONS.md must record ADR \"{ADR_TITLE}\""
    );
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for row in ["| RSO8 |", "| RSO9 |"] {
        assert!(matrix.contains(row), "matrix row {row} missing");
    }
    assert!(exists(WALKTHROUGH), "{WALKTHROUGH} must exist");
}
