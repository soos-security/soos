//! Static contracts of the intruder alarm lights `soos-lights` (GitHub #743 part 3, architect
//! spec `AI/architect_spec_intruder_alarm.md` §3.1, §3.3, §3.8 and §3.11 "Invariants",
//! Revision 9 and 10; matrix ITA37 and ITA42): the crate rules (forbid unsafe, the exact
//! dependency set, no dependent), the loopback-only transport in code (one connect site fed
//! by the loopback builder, no `ToSocketAddrs`, no `0.0.0.0`, no `/dev/` literal, never the
//! `SAVEMODE` id 1102), no controller count inside the driver loop, `soos-remote` opening
//! no IP socket (`AF_UNIX AF_NETLINK`), the user unit, the NixOS option and its OpenRGB warnings, the docs page,
//! the workspace trees, and the install, uninstall and packaging lists.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use std::fs;
use std::path::{Path, PathBuf};

use crate::remote_companion_contract::{read, workspace_root};

const CRATE_DIR: &str = "crates/lights";
const MANIFEST: &str = "crates/lights/Cargo.toml";
const UNIT: &str = "packaging/soos-lights.service";
const MODULE_NIX: &str = "nix/module.nix";
const CRATE_DOC: &str = "Docs/LIGHTS_CRATE.md";

/// Every `.rs` file under `crates/lights/src`, as (relative path, text).
fn crate_sources() -> Vec<(String, String)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
        let mut entries: Vec<PathBuf> = fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(&p, root, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let rel = p.strip_prefix(root).unwrap().to_string_lossy().into_owned();
                out.push((rel, fs::read_to_string(&p).unwrap()));
            }
        }
    }
    let root = workspace_root();
    let mut out = Vec::new();
    walk(&root.join(CRATE_DIR).join("src"), &root, &mut out);
    assert!(!out.is_empty(), "{CRATE_DIR}/src has Rust files");
    out
}

/// A source text without `//` comment lines and without the trailing part of a line after
/// `//` (the needles below never legitimately sit in a comment).
fn code_only(text: &str) -> String {
    text.lines()
        .map(|l| match l.find("//") {
            Some(i) => &l[..i],
            None => l,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The `[dependencies]` lines of a manifest (until the next table).
fn dependency_lines(manifest: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut inside = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == "[dependencies]";
            continue;
        }
        if inside && !line.is_empty() && !line.starts_with('#') {
            out.push(line.to_owned());
        }
    }
    out
}

/// ITA42: a registered workspace member, package `soos-lights`, lib plus bin, with
/// `#![forbid(unsafe_code)]` in the library and the binary.
#[test]
fn test_lights_crate_registered_and_forbids_unsafe() {
    let root = read("Cargo.toml");
    assert!(root.contains("\"crates/lights\""), "workspace member");
    let manifest = read(MANIFEST);
    assert!(manifest.contains("name = \"soos-lights\""));
    assert!(manifest.contains("[[bin]]") && manifest.contains("src/main.rs"));
    assert!(manifest.contains("publish.workspace = true"));
    assert!(manifest.contains("[lints]\nworkspace = true"));
    for file in ["src/lib.rs", "src/main.rs"] {
        assert!(
            read(&format!("{CRATE_DIR}/{file}")).contains("#![forbid(unsafe_code)]"),
            "{CRATE_DIR}/{file} must forbid unsafe code"
        );
    }
}

/// ITA42 (§3.1, Revision 9 and 10): the dependency set is exactly `soos-intruder`, `serde`,
/// `serde_json`, `thiserror`, `signal-hook`, `sha2`, `nix`, `libc` and `toml`, each
/// `{ workspace = true }` (no Tokio, no HTTP or TLS crate, no `base64`); Part 5 (ITA61,
/// GitHub #743 UPower keyboard backlight fallback) adds `soos-kbd-backlight`.
#[test]
fn test_lights_dependency_set_is_exact() {
    let mut lines = dependency_lines(&read(MANIFEST));
    lines.sort();
    let mut expected: Vec<String> = [
        "soos-intruder",
        "serde",
        "serde_json",
        "thiserror",
        "signal-hook",
        "sha2",
        "nix",
        "libc",
        "toml",
        // Part 5 (§5.10 migration): the Tokio-free UPower keyboard backlight client.
        "soos-kbd-backlight",
    ]
    .iter()
    .map(|d| format!("{d} = {{ workspace = true }}"))
    .collect();
    expected.sort();
    assert_eq!(lines, expected, "{MANIFEST} [dependencies]");
}

/// ITA42 (§3.1): nothing depends on `soos-lights`.
#[test]
fn test_lights_has_no_dependent() {
    let root = workspace_root();
    for parent in ["crates", "tests"] {
        for entry in fs::read_dir(root.join(parent)).unwrap().flatten() {
            let manifest = entry.path().join("Cargo.toml");
            if !manifest.is_file() || entry.path().ends_with("lights") {
                continue;
            }
            let content = fs::read_to_string(&manifest).unwrap();
            assert!(
                !content.lines().map(str::trim).any(|l| {
                    l.starts_with("soos-lights ")
                        || l.starts_with("soos-lights=")
                        || l.starts_with("soos-lights.")
                }),
                "{} must not depend on soos-lights",
                manifest.display()
            );
        }
    }
    assert!(
        !read("Cargo.toml").contains("soos-lights = {"),
        "no workspace dependency entry: nothing may depend on soos-lights"
    );
}

/// ITA37 (§3.3 "Transport"): the only `TcpStream` connect site is `connect_timeout` in
/// `src/sdk/transport.rs`, fed by the loopback builder; the builder uses the two `LOCALHOST`
/// constants; no `ToSocketAddrs`, no string address, no listener, no UDP.
#[test]
fn test_lights_transport_is_loopback_only_in_code() {
    let mut sites = Vec::new();
    for (rel, text) in crate_sources() {
        let code = code_only(&text);
        for (n, line) in code.lines().enumerate() {
            if line.contains("TcpStream::connect") || line.contains(".connect(") {
                sites.push((rel.clone(), n + 1, line.trim().to_owned()));
            }
        }
        for needle in [
            "ToSocketAddrs",
            "to_socket_addrs",
            "\"0.0.0.0",
            "UNSPECIFIED",
            "TcpListener",
            "UdpSocket",
            "\"127.0.0.1",
            "\"localhost",
            "\"::1",
        ] {
            assert!(
                !code.contains(needle),
                "{rel}: `{needle}` is forbidden (loopback builder only)"
            );
        }
    }
    assert_eq!(sites.len(), 1, "exactly one connect site: {sites:?}");
    let (rel, _, line) = &sites[0];
    assert_eq!(rel, "crates/lights/src/sdk/transport.rs");
    assert!(line.contains("TcpStream::connect_timeout("), "{line}");
    assert!(
        line.contains("loopback_addr(") || line.contains(".socket_addr()"),
        "the connect address comes from the loopback builder: {line}"
    );
    let transport = code_only(&read("crates/lights/src/sdk/transport.rs"));
    assert!(transport.contains("Ipv4Addr::LOCALHOST"));
    assert!(transport.contains("Ipv6Addr::LOCALHOST"));
}

/// ITA42 (§3.8, L5): the process opens no device node (no `/dev/` literal outside comments)
/// and the `SAVEMODE` id 1102 is never encoded.
#[test]
fn test_lights_no_device_node_and_no_savemode() {
    for (rel, text) in crate_sources() {
        let code = code_only(&text);
        assert!(!code.contains("\"/dev/"), "{rel}: no /dev/ literal");
        assert!(
            !code.contains("1102"),
            "{rel}: SAVEMODE (1102) is never encoded"
        );
        assert!(!code.contains("SAVEMODE"), "{rel}: no SAVEMODE constant");
        for needle in ["tokio", "async fn", ".await"] {
            assert!(!code.contains(needle), "{rel}: no async ({needle})");
        }
    }
}

/// ITA39 (§3.4, Revision 9; test 8): no round-trip-based downgrade: the driver code never
/// requests the controller count.
#[test]
fn test_lights_no_controller_count_in_driver_loop() {
    let driver = code_only(&read("crates/lights/src/driver.rs"));
    for needle in [
        "PKT_REQUEST_CONTROLLER_COUNT",
        "encode_request_controller_count",
        "controller_count(",
    ] {
        assert!(!driver.contains(needle), "driver.rs must not use {needle}");
    }
}

/// ITA42 (§3.1): `soos-remote` opens no IP socket: its unit and NixOS module allow exactly
/// `AF_UNIX AF_NETLINK` (`AF_NETLINK` for `getifaddrs`, GitHub #898), and it never links the
/// lights.
#[test]
fn test_lights_remote_stays_af_unix_only() {
    let unit = read("packaging/soos-remote.service");
    let families: Vec<&str> = unit
        .lines()
        .filter(|l| l.starts_with("RestrictAddressFamilies="))
        .collect();
    assert_eq!(families, ["RestrictAddressFamilies=AF_UNIX AF_NETLINK"]);
    let module = read(MODULE_NIX);
    let start = module
        .find("systemd.user.services.soos-remote")
        .expect("soos-remote user unit in the module");
    let block = &module[start..];
    let block = &block[..block[1..]
        .find("\n    systemd.")
        .map_or(block.len(), |i| i + 1)];
    assert!(block.contains("RestrictAddressFamilies = \"AF_UNIX AF_NETLINK\";"));
    assert!(!read("crates/remote/Cargo.toml").contains("soos-lights"));
}

/// ITA42 (§3.8): the user unit carries the specified lines.
#[test]
fn test_lights_user_unit_lines() {
    let unit = read(UNIT);
    let lines: Vec<&str> = unit.lines().map(str::trim).collect();
    for needle in [
        "[Unit]",
        "Description=soos intruder alarm lights (OpenRGB)",
        "After=graphical-session.target",
        "[Service]",
        "Type=exec",
        "Restart=on-failure",
        "RestartSec=2",
        "RestartPreventExitStatus=78",
        "NoNewPrivileges=yes",
        "RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6",
        "IPAddressDeny=any",
        "IPAddressAllow=localhost",
        "LockPersonality=yes",
        "MemoryDenyWriteExecute=yes",
        "RestrictRealtime=yes",
        "RestrictSUIDSGID=yes",
        "SystemCallArchitectures=native",
        "SystemCallFilter=@system-service",
        "SystemCallErrorNumber=EPERM",
        "UMask=0077",
        "[Install]",
        "WantedBy=default.target",
    ] {
        assert!(lines.contains(&needle), "{UNIT} must carry `{needle}`");
    }
    let exec: Vec<&&str> = lines
        .iter()
        .filter(|l| l.starts_with("ExecStart="))
        .collect();
    assert_eq!(exec.len(), 1);
    assert!(exec[0].ends_with("/soos-lights"), "{}", exec[0]);
    for forbidden in ["DeviceAllow", "PrivateDevices", "probe"] {
        assert!(
            !unit.contains(forbidden),
            "{UNIT} must not carry {forbidden} (§3.8)"
        );
    }
}

/// ITA42 (§3.8, Revision 10): the NixOS module exposes `services.soos.lights.enable`, `port`
/// and `reduceMotion`, a user unit with the same sandbox, and the two OpenRGB warnings (the
/// server disabled; the server without `--server-host`, read through `lib.attrByPath` and
/// flattened with `lib.toList`); it never overrides the upstream `openrgb` unit.
#[test]
fn test_lights_nix_module_option_and_warnings() {
    let module: String = read(MODULE_NIX)
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    for needle in [
        "lights = {",
        "reduceMotion",
        "lib.types.port",
        "6742",
        "systemd.user.services.soos-lights",
        "/bin/soos-lights",
        "RestrictAddressFamilies = \"AF_UNIX AF_INET AF_INET6\";",
        "IPAddressAllow",
        "IPAddressDeny",
        "RestartPreventExitStatus = 78;",
        "SOOS_REDUCE_MOTION",
        "warnings",
        "services.hardware.openrgb.enable",
        "--server-host",
        "lib.attrByPath",
        "lib.toList",
    ] {
        assert!(
            module.contains(needle),
            "{MODULE_NIX} must contain {needle}"
        );
    }
    assert!(
        !module.contains("systemd.services.openrgb"),
        "the soos module never overrides the upstream openrgb unit"
    );
}

/// ITA42 (§3.13): the crate page exists and covers the SDK subset, bounds, restore, the
/// overrides, the unit and the photosensitivity warning; the workspace trees list the crate.
#[test]
fn test_lights_docs_and_workspace_trees() {
    assert!(
        workspace_root().join(CRATE_DOC).is_file(),
        "{CRATE_DOC} must exist"
    );
    let doc = read(CRATE_DOC);
    for needle in [
        "soos-lights",
        "#![forbid(unsafe_code)]",
        "OpenRGB",
        "SAVEMODE",
        "lights.toml",
        "id_stable",
        "soos-lights-restore.json",
        "--server-host 127.0.0.1",
        "SOOS_REDUCE_MOTION",
        "photosensitiv",
    ] {
        assert!(doc.contains(needle), "{CRATE_DOC} must describe {needle}");
    }
    for tree in ["AGENTS.md", "AI/ARCHITECTURE.md"] {
        assert!(
            read(tree)
                .lines()
                .any(|l| l.contains("lights/") && l.contains("soos-lights")),
            "{tree} workspace tree must list crates/lights (soos-lights)"
        );
    }
}

/// ITA42 (§3.1, QL2): the install script installs the binary and the user unit (disabled:
/// it never enables it), the uninstall script removes both, and the Arch and RPM packages
/// ship both.
#[test]
fn test_lights_install_uninstall_and_packaging_lists() {
    let install = read("scripts/install.sh");
    let uninstall = read("scripts/uninstall.sh");
    for (name, text) in [("install.sh", &install), ("uninstall.sh", &uninstall)] {
        assert!(text.contains("soos-lights.service"), "{name}: the unit");
        assert!(
            text.lines()
                .any(|l| l.contains("soos-lights") && !l.contains("soos-lights.service")),
            "{name}: the binary"
        );
    }
    for line in install.lines().filter(|l| !l.trim_start().starts_with('#')) {
        assert!(
            !(line.contains("enable") && line.contains("soos-lights")),
            "install.sh never enables soos-lights (QL2): {line}"
        );
    }
    let pkgbuild = read("packaging/arch/PKGBUILD");
    let spec = read("packaging/rpm/soos.spec");
    for (name, text) in [("PKGBUILD", &pkgbuild), ("soos.spec", &spec)] {
        assert!(
            text.contains("target/release/soos-lights"),
            "{name}: the binary"
        );
        assert!(text.contains("soos-lights.service"), "{name}: the unit");
    }
    assert!(spec.contains("%{_bindir}/soos-lights"), "soos.spec %files");
}

/// ITA42 (§3.8, QL2; auditor constraint C34, developer-added): `scripts/setup.sh` never turns
/// the lights unit on (no non-comment line names both `enable` and `soos-lights`).
#[test]
fn test_lights_setup_never_enables_the_unit() {
    let setup = read("scripts/setup.sh");
    for line in setup.lines().filter(|l| !l.trim_start().starts_with('#')) {
        assert!(
            !(line.contains("enable") && line.contains("soos-lights")),
            "setup.sh never enables soos-lights (QL2): {line}"
        );
    }
}

/// ITA42 (§3.1; candid review finding 1, additive): the RPM lists the binary and the user unit
/// in its `%files` section, not inside `%install`.
#[test]
fn test_lights_rpm_files_section_lists_binary_and_unit() {
    let spec = read("packaging/rpm/soos.spec");
    let section = |name: &str, next: &str| -> String {
        let start = spec.find(name).unwrap_or_else(|| panic!("{name} section"));
        let rest = &spec[start..];
        rest.find(next).map_or(rest, |end| &rest[..end]).to_owned()
    };
    let install = section("\n%install\n", "\n%pre\n");
    let files = section("\n%files\n", "\n%changelog");
    for entry in [
        "%{_bindir}/soos-lights\n",
        "%{_userunitdir}/soos-lights.service\n",
    ] {
        assert!(files.contains(entry), "%files lists {entry}");
        assert!(
            !install.lines().any(|l| format!("{l}\n") == entry),
            "{entry} must not sit in %install"
        );
    }
}
