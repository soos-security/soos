//! Rules of `soos-sonar-helper` (GitHub #819 PR 2, ADR 2026-12-19 "Experimental Ultrasonic Sonar
//! Presence Sensing", amendment "PR 2", matrix SAH15–SAH19; `AGENTS.md` "Crate Granularity").
//!
//! The user-level audio helper of the experimental sonar: registered as a business crate; no
//! audio on disk or in logs (no file write but the baseline of GitHub #819 PR 4, no logger,
//! printing only in the command line); tools
//! only from fixed absolute paths with a cleared environment, never `PATH`; no volume, mute, port,
//! profile or default change; its user unit hardened and shipped disabled, off by default, in
//! every package; never an unlock or lock call.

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

const CRATE_DIR: &str = "crates/sonar-helper";
const PACKAGE: &str = "soos-sonar-helper";
const DOC: &str = "Docs/SONAR_HELPER_CRATE.md";
const UNIT: &str = "packaging/soos-sonar-helper.service";
const PROJECT_FACTS: &str = ".agents/skills/dev-workflow/references/project-facts.md";
const ADR_TITLE: &str = "Experimental Ultrasonic Sonar Presence Sensing";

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

/// Entries of the TOML table `[name]`, without blank and comment lines.
fn entries<'a>(toml: &'a str, name: &str) -> Vec<&'a str> {
    let header = format!("[{name}]");
    toml.lines()
        .skip_while(|l| l.trim() != header)
        .skip(1)
        .take_while(|l| !l.trim_start().starts_with('['))
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect()
}

/// The crate's production sources (`src/`, the test-only `mock.rs` excluded) without comment
/// lines, keyed by file name.
fn production_code() -> Vec<(String, String)> {
    let src = workspace_root().join(CRATE_DIR).join("src");
    let mut files = Vec::new();
    for entry in fs::read_dir(&src).unwrap().flatten() {
        let path = entry.path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") || name == "mock.rs" {
            continue;
        }
        let text = fs::read_to_string(&path)
            .unwrap()
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        files.push((name, text));
    }
    assert!(files.len() >= 10, "the crate has its modules");
    files
}

/// SAH15: workspace member, business crate (`#![forbid(unsafe_code)]` in the library and the
/// binary, workspace lints, in the business list), `soos-sonar` and `zeroize` as its only normal
/// dependencies, the mock seam only from `[dev-dependencies]`, nothing depends on it, docs page,
/// trees, project facts, docs index and walkthrough 448.
#[test]
fn test_sah15_registered_business_crate() {
    let root = read("Cargo.toml");
    let members_start = root.find("members = [").expect("members");
    let members_end = members_start + root[members_start..].find(']').expect("members end");
    assert!(root[members_start..members_end].contains("\"crates/sonar-helper\""));
    let manifest = read(&format!("{CRATE_DIR}/Cargo.toml"));
    assert!(manifest.contains(&format!("name = \"{PACKAGE}\"")));
    assert!(entries(&manifest, "lints").contains(&"workspace = true"));
    let mut deps: Vec<&str> = entries(&manifest, "dependencies")
        .into_iter()
        .map(|l| l.split([' ', '=']).next().unwrap())
        .collect();
    deps.sort_unstable();
    assert_eq!(deps, vec!["soos-sonar", "zeroize"], "normal dependencies");
    assert!(entries(&manifest, "build-dependencies").is_empty());
    assert_eq!(
        entries(&manifest, "features"),
        vec!["default = []", "mock-audio = []"]
    );
    for (lib, file) in [("lib", "lib.rs"), ("bin", "main.rs")] {
        let text = read(&format!("{CRATE_DIR}/src/{file}"));
        assert!(text.contains("#![forbid(unsafe_code)]"), "{lib}");
    }
    let lib = read(&format!("{CRATE_DIR}/src/lib.rs"));
    assert!(lib.contains("#[cfg(feature = \"mock-audio\")]\npub mod mock;"));
    let invariants = read("tests/invariants/src/lib.rs");
    let list = invariants
        .split("fn test_business_crates_forbid_unsafe_code()")
        .nth(1)
        .and_then(|s| s.split("];").next())
        .expect("business crate list");
    assert!(list.contains("\"sonar-helper\""));

    let base = workspace_root();
    for dir in ["crates", "tests"] {
        for entry in fs::read_dir(base.join(dir)).unwrap().flatten() {
            let manifest = entry.path().join("Cargo.toml");
            if !manifest.is_file() || entry.path().ends_with("sonar-helper") {
                continue;
            }
            let text = fs::read_to_string(&manifest).unwrap();
            assert!(
                !text.lines().map(str::trim).any(|l| l.starts_with(PACKAGE)),
                "{}: nothing depends on {PACKAGE}",
                manifest.display()
            );
        }
    }

    let doc = read(DOC);
    for needle in [
        PACKAGE,
        "#![forbid(unsafe_code)]",
        "never unlocks",
        "experimental",
        "off by default",
        "pets",
        "internal-speaker rule",
        "pactl",
        "pw-cat",
        "pacat",
        "PATH",
        "zeroize",
        "SonarReport",
        "Limits",
        "#819",
    ] {
        assert!(doc.contains(needle), "{DOC} must describe `{needle}`");
    }
    assert!(read("Docs/README.md").contains("SONAR_HELPER_CRATE.md"));
    for tree in ["AGENTS.md", "AI/ARCHITECTURE.md"] {
        assert!(
            read(tree)
                .lines()
                .any(|l| l.contains("sonar-helper/") && l.contains(PACKAGE)),
            "{tree} workspace tree must list crates/sonar-helper"
        );
    }
    assert!(read(PROJECT_FACTS)
        .lines()
        .any(|l| l.contains("`crates/sonar-helper`")
            && l.contains(&format!("`{PACKAGE}`"))
            && l.contains("#![forbid(unsafe_code)]")));
    assert!(read("AI/MOCK_STRATEGY.md").contains("Sonar Audio Helper Doubles"));
    let found = fs::read_dir(base.join("AI/walkthroughs"))
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with("448_"));
    assert!(found, "walkthrough 448 exists");
}

/// SAH16: no audio on disk or in logs. No logging dependency or macro, no file creation or write
/// API outside `store.rs`, printing only in the command line (`main.rs` and `cli.rs`, through
/// `writeln!` of classes), and the audio buffers are `zeroize`d. Planned, narrowed migration of
/// GitHub #819 PR 4 (owner decision of 2026-12-19, keep the calibrated baseline): old "no file
/// write anywhere in the crate" -> new "the only writer is `store.rs`, and it writes only the
/// baseline file (echo magnitudes, never audio), checked by `sonar_switch_contract` SSW10".
#[test]
fn test_sah16_no_audio_on_disk_or_in_logs() {
    let manifest = read(&format!("{CRATE_DIR}/Cargo.toml"));
    for banned in [
        "tracing",
        "log ",
        "log=",
        "env_logger",
        "syslog",
        "journald",
    ] {
        assert!(
            !entries(&manifest, "dependencies")
                .iter()
                .any(|l| l.starts_with(banned)),
            "no logging dependency: {banned}"
        );
    }
    for (name, text) in production_code() {
        // GitHub #819 PR 4: the baseline file store is the only writer (SSW10 pins it).
        if name == "store.rs" {
            continue;
        }
        for banned in [
            "File::create",
            "File::options",
            "OpenOptions",
            "fs::write",
            "fs::copy",
            "fs::rename",
            "create_dir",
            "set_permissions",
            "tempfile",
            "tracing",
            "log::",
            "println!",
            "eprintln!",
            "print!(",
            "eprint!(",
            "dbg!",
            "unsafe ",
            "extern ",
        ] {
            assert!(
                !text.contains(banned),
                "{name}: `{banned}` is not allowed in the sonar helper"
            );
        }
        if !matches!(name.as_str(), "main.rs" | "cli.rs") {
            assert!(
                !text.contains("writeln!")
                    && !text.contains("io::stdout")
                    && !text.contains("io::stderr"),
                "{name}: only the command line prints"
            );
        }
        // Every std::fs use is a metadata read (tool and runtime directory checks).
        for (at, _) in text.match_indices("std::fs::") {
            let rest = &text[at + "std::fs::".len()..];
            assert!(
                rest.starts_with("metadata("),
                "{name}: std::fs is only used for metadata reads"
            );
        }
    }
    let buffer = read(&format!("{CRATE_DIR}/src/buffer.rs"));
    assert!(buffer.contains("Zeroizing<Vec<f32>>") && buffer.contains("fn wipe("));
    let tools = read(&format!("{CRATE_DIR}/src/tools.rs"));
    assert!(
        tools.contains("Zeroizing<Vec<u8>>"),
        "capture chunks are wiped"
    );
}

/// SAH17: external tools only from fixed absolute paths with a cleared environment, never through
/// `PATH`, and no volume, mute, port, profile or default change anywhere in the crate.
#[test]
fn test_sah17_fixed_tool_paths_and_no_mixer_change() {
    let code = production_code();
    let mut command_new = 0;
    for (name, text) in &code {
        command_new += text.matches("Command::new(").count();
        if text.contains("Command::new(") {
            assert_eq!(name, "tools.rs", "only tools.rs spawns a process");
            assert!(text.contains("Command::new(path)"));
            assert!(text.contains(".env_clear()"));
            assert!(text.contains("is_absolute()"));
        }
        for banned in [
            "\"PATH\"",
            "which::",
            "set-sink-volume",
            "set-sink-mute",
            "set-sink-port",
            "set-source-volume",
            "set-source-mute",
            "set-source-port",
            "set-default-sink",
            "set-default-source",
            "set-card-profile",
            "set-volume",
            "set-mute",
            "set-default",
            "set-profile",
            "\"--volume\"",
            "amixer",
            "alsactl",
        ] {
            assert!(
                !text.contains(banned),
                "{name}: `{banned}` is not allowed in the sonar helper"
            );
        }
    }
    assert_eq!(command_new, 1, "exactly one place builds a command");
    let tools = read(&format!("{CRATE_DIR}/src/tools.rs"));
    let candidates = tools
        .split("pub fn candidates(")
        .nth(1)
        .and_then(|s| s.split("\n}\n").next())
        .expect("candidates");
    let paths: Vec<&str> = candidates.split('"').skip(1).step_by(2).collect();
    assert_eq!(paths.len(), 6, "{paths:?}");
    for path in paths {
        assert!(
            [
                "/usr/bin/",
                "/usr/local/bin/",
                "/run/current-system/sw/bin/"
            ]
            .iter()
            .any(|dir| path.starts_with(dir)),
            "{path}"
        );
    }
    assert!(
        tools.contains("resolve_from(&list, 0)"),
        "root-owned tools only"
    );
    let route = read(&format!("{CRATE_DIR}/src/route.rs"));
    let queries = route
        .split("pub fn route_queries()")
        .nth(1)
        .and_then(|s| s.split("\n}\n").next())
        .expect("route_queries");
    for query in [
        "\"get-default-sink\"",
        "\"get-default-source\"",
        "\"list\", \"sinks\"",
        "\"list\", \"sources\"",
    ] {
        assert!(queries.contains(query), "{query}");
    }
}

/// SAH18: the user unit is hardened (namespace-free, no network family) and shipped disabled,
/// off by default: no package, script or NixOS default turns it on.
#[test]
fn test_sah18_user_unit_hardened_and_off_by_default() {
    let unit = read(UNIT);
    for directive in [
        "ExecStart=/usr/bin/soos-sonar-helper --monitor",
        "RestartPreventExitStatus=2 78",
        "NoNewPrivileges=yes",
        "RestrictAddressFamilies=AF_UNIX\n",
        "IPAddressDeny=any",
        "LockPersonality=yes",
        "MemoryDenyWriteExecute=yes",
        "RestrictRealtime=yes",
        "RestrictSUIDSGID=yes",
        "SystemCallArchitectures=native",
        "UMask=0077",
        "LimitCORE=0",
        "MemorySwapMax=0",
        "SystemCallFilter=@system-service",
        "RestrictNamespaces=yes",
        "WantedBy=default.target",
    ] {
        assert!(unit.contains(directive), "{UNIT} must set `{directive}`");
    }
    let directives: Vec<&str> = unit
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect();
    for line in &directives {
        for banned in ["Protect", "Private", "Paths=", "IPAddressAllow", "AF_INET"] {
            assert!(
                !line.contains(banned),
                "{UNIT}: `{line}` (namespace-free user unit, no network)"
            );
        }
    }

    for script in [
        "scripts/install.sh",
        "scripts/uninstall.sh",
        "scripts/setup.sh",
        "packaging/arch/PKGBUILD",
        "packaging/arch/soos.install",
        "packaging/rpm/soos.spec",
        "packaging/debian/rules",
        "packaging/debian/postinst",
        "nix/module.nix",
        "nix/package.nix",
    ] {
        let text = read(script);
        for line in text.lines() {
            let trimmed = line.trim_start();
            if trimmed.starts_with('#') {
                continue;
            }
            let enables = (trimmed.contains("systemctl") && trimmed.contains("enable"))
                || trimmed.contains("systemd_user_post")
                || trimmed.contains("preset");
            assert!(
                !(enables && trimmed.contains("sonar")),
                "{script}: `{line}` must not turn the sonar helper on"
            );
        }
    }
    let install = read("scripts/install.sh");
    assert!(install.contains("SONAR_UNIT=\"soos-sonar-helper.service\""));
    assert!(install.contains(
        "s|^ExecStart=/usr/bin/${SONAR_ARTIFACT} |ExecStart=${PREFIX}/bin/${SONAR_ARTIFACT} |"
    ));
    assert!(read("scripts/uninstall.sh").contains("rm -f \"${SONAR_USER_UNIT}\""));
    assert!(read("packaging/arch/PKGBUILD")
        .contains("\"packaging/soos-sonar-helper.service\" \"${pkgdir}/usr/lib/systemd/user/soos-sonar-helper.service\""));
    let spec = read("packaging/rpm/soos.spec");
    assert!(spec.contains("%{_userunitdir}/soos-sonar-helper.service"));
    assert!(spec.contains("%{_bindir}/soos-sonar-helper"));
    assert!(read("packaging/debian/rules").contains("dh_installsystemduser --no-enable --no-start"));
    let module = read("nix/module.nix");
    let sonar = module
        .split("    sonar = {")
        .nth(1)
        .expect("services.soos.sonar option");
    let option = sonar.split("};").next().unwrap();
    assert!(
        option.contains("default = false;"),
        "the NixOS option is off by default"
    );
    assert!(
        module.contains("systemd.user.services.soos-sonar-helper = lib.mkIf cfg.sonar.enable {")
    );
    let service = module
        .split("systemd.user.services.soos-sonar-helper")
        .nth(1)
        .and_then(|s| s.split("\n    };\n").next())
        .unwrap();
    for setting in [
        "RestrictAddressFamilies = \"AF_UNIX\";",
        "IPAddressDeny = \"any\";",
        "MemoryDenyWriteExecute = true;",
        "NoNewPrivileges = true;",
        "LimitCORE = 0;",
        "MemorySwapMax = 0;",
    ] {
        assert!(service.contains(setting), "nix unit must set `{setting}`");
    }
}

/// SAH19: restrict-only in code (no unlock or lock call) and the ADR records the PR 2 decisions.
#[test]
fn test_sah19_restrict_only_and_adr_amendment() {
    for (name, text) in production_code() {
        let lower = text.to_ascii_lowercase();
        for banned in [
            "unlock",
            "lock_session",
            "request_lock",
            "lockedhint",
            "authenticate",
        ] {
            assert!(
                !lower.contains(banned),
                "{name}: `{banned}` must not appear in the sonar helper"
            );
        }
    }
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .lines()
        .find(|l| l.contains(ADR_TITLE) && l.contains("[2026-12-19]"))
        .expect("ADR 2026-12-19 on the ultrasonic sonar");
    let amendment = adr.split("*PR 2 amendment").nth(1).expect("PR 2 amendment");
    for needle in [
        "soos-sonar-helper",
        "pactl",
        "pw-cat",
        "pacat",
        "active port",
        "never `PATH`",
        "no volume, mute, port",
        "zeroize",
        "SonarReport",
        "8 bytes",
        "off by default",
        "226/NAMESPACE",
        "RestrictAddressFamilies=AF_UNIX",
        "SAH16",
        "PR 5",
    ] {
        assert!(
            amendment.contains(needle),
            "the PR 2 amendment must record `{needle}`"
        );
    }
}
