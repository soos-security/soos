//! `soos-cli`, the terminal entry point (GitHub #832 PR 2, ADR 2026-12-18 "Two User-Facing Entry
//! Points: `soos` and `soos-cli`", PR 2 amendment; matrix SCL9–SCL14). SCL1–SCL8 live in
//! `crates/cli/tests/it`.
//!
//! The forwarding rule: `soos-cli admin ARGS` and `soos-cli enroll ARGS` replace the process with
//! the sibling `soos-admin` or `soos-enroll` of the running `soos-cli` (`/proc/self/exe`), never a
//! `PATH` lookup, with the arguments unchanged; the exit code is the program's own. `soos-cli`
//! adds no privilege: no setuid, no polkit action, no `pkexec` call. The menu runs its root entries
//! through `sudo` (owner decision of 2026-12-28), in `elevate.rs` only (SCM9).

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    reason = "Contract tests utilize direct assertions and panics"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::installer_contract::{
    combined, run_script, scratch_dir, stage_fixture_artifacts, staging_args,
};

const CRATE_DIR: &str = "crates/cli";
const ADR_TITLE: &str = "Two User-Facing Entry Points: `soos` and `soos-cli`";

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

/// Lines of the TOML table `[name]` (up to the next table header).
fn table<'a>(toml: &'a str, name: &str) -> Vec<&'a str> {
    let header = format!("[{name}]");
    toml.lines()
        .skip_while(|l| l.trim() != header)
        .skip(1)
        .take_while(|l| !l.trim_start().starts_with('['))
        .collect()
}

/// Code of every `.rs` file of the crate's `src/`, comment lines dropped.
fn src_code() -> Vec<(String, String)> {
    let src = root().join(CRATE_DIR).join("src");
    let mut out = Vec::new();
    for entry in fs::read_dir(&src).unwrap().flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let code = fs::read_to_string(&path)
            .unwrap()
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        out.push((path.display().to_string(), code));
    }
    out.sort();
    out
}

/// SCL9: workspace member, package `soos-cli` with one program `soos-cli`, workspace lints,
/// `#![forbid(unsafe_code)]` in the library and the binary, a registered business crate, its
/// crate page and its entries in the workspace trees.
#[test]
fn test_scl9_crate_registered_and_forbids_unsafe() {
    let workspace = read("Cargo.toml");
    let members = workspace
        .split("members = [")
        .nth(1)
        .and_then(|m| m.split(']').next())
        .expect("members");
    assert!(members.contains(&format!("\"{CRATE_DIR}\"")));

    let manifest = read(&format!("{CRATE_DIR}/Cargo.toml"));
    let package = table(&manifest, "package").join("\n");
    assert!(package.contains("name = \"soos-cli\""));
    assert_eq!(manifest.matches("[[bin]]").count(), 1);
    let bin = table(&manifest, "[bin]").join("\n");
    assert!(bin.contains("name = \"soos-cli\""));
    assert!(table(&manifest, "lints")
        .iter()
        .any(|l| l.trim() == "workspace = true"));

    for file in ["src/lib.rs", "src/main.rs"] {
        assert!(
            read(&format!("{CRATE_DIR}/{file}")).contains("#![forbid(unsafe_code)]"),
            "{file} forbids unsafe code"
        );
    }
    let lib = read("tests/invariants/src/lib.rs");
    let list = lib
        .split("fn test_business_crates_forbid_unsafe_code()")
        .nth(1)
        .and_then(|rest| rest.split("];").next())
        .expect("business crate list");
    assert!(list.contains("\"cli\","), "soos-cli is a business crate");

    let page = read("Docs/SOOS_CLI_CRATE.md");
    for needle in [
        "/proc/self/exe",
        "PATH",
        "soos-admin",
        "soos-enroll",
        "exit code",
    ] {
        assert!(
            page.contains(needle),
            "Docs/SOOS_CLI_CRATE.md covers `{needle}`"
        );
    }
    for rel in ["AGENTS.md", "AI/ARCHITECTURE.md"] {
        let text = read(rel);
        assert!(
            text.lines()
                .any(|l| l.contains("cli/") && l.contains("soos-cli")),
            "{rel}: the workspace tree lists crates/cli"
        );
    }
    assert!(
        read(".agents/skills/dev-workflow/references/project-facts.md")
            .contains("| `crates/cli` | `soos-cli`")
    );
}

/// SCL10: light dependencies only (ratatui and signal-hook, the stack of the setup wizard), no
/// soos crate (the forwarded programs are run, never linked; `soos-setup-tui` stays without
/// dependents, STW12), no build script, and no crate depends on `soos-cli`.
#[test]
fn test_scl10_light_dependencies_and_no_dependents() {
    let manifest = read(&format!("{CRATE_DIR}/Cargo.toml"));
    let deps: Vec<String> = table(&manifest, "dependencies")
        .iter()
        .filter_map(|l| l.split('=').next())
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty() && !k.starts_with('#'))
        .collect();
    assert_eq!(deps, ["ratatui", "signal-hook"]);
    assert!(
        !manifest.contains("target."),
        "no target-specific dependency"
    );
    assert!(table(&manifest, "build-dependencies").is_empty());
    assert!(!root().join(CRATE_DIR).join("build.rs").exists());

    let base = root();
    for dir in ["crates", "tests"] {
        for entry in fs::read_dir(base.join(dir)).unwrap().flatten() {
            let path = entry.path().join("Cargo.toml");
            if !path.is_file() || entry.path() == base.join(CRATE_DIR) {
                continue;
            }
            let text = fs::read_to_string(&path).unwrap();
            assert!(
                !text
                    .lines()
                    .map(str::trim)
                    .any(|l| l.starts_with("soos-cli ") || l.starts_with("soos-cli=")),
                "{}: no crate depends on soos-cli",
                path.display()
            );
        }
    }
}

/// SCL11: the forwarding rule in the source. The program is resolved from `/proc/self/exe`
/// (`read_link`), joined to the bare program name, and the process is replaced (`exec`) with
/// `argv[0]` set to the program name and the arguments as `OsString`. No `PATH` or environment
/// read, no shell, `pkexec` or setuid anywhere in the crate. `sudo` is named in `elevate.rs` only, by
/// two absolute paths, and started in one place (ADR 2026-12-28).
#[test]
fn test_scl11_forwarding_rule_in_the_source() {
    let forward = read(&format!("{CRATE_DIR}/src/forward.rs"));
    for needle in [
        "pub const SELF_EXE: &str = \"/proc/self/exe\";",
        "fs::read_link(SELF_EXE)",
        "dir.join(tool.program())",
        "cmd.arg0(tool.program()).args(args);",
        "command(&path, tool, args).exec()",
        "pub fn exec(tool: Tool, args: &[OsString])",
        "Tool::Admin => \"soos-admin\",",
        "Tool::Enroll => \"soos-enroll\",",
    ] {
        assert!(forward.contains(needle), "forward.rs: `{needle}`");
    }
    let args = read(&format!("{CRATE_DIR}/src/args.rs"));
    assert!(
        args.contains("args: iter.collect(),"),
        "the rest is passed through unchanged"
    );

    let code = src_code();
    assert!(code.len() >= 7);
    for (path, text) in &code {
        for banned in [
            "env::var",
            "var_os",
            "\"PATH\"",
            "Command::new(tool.program())",
            "Command::new(\"",
            "\"sh\"",
            "\"-c\"",
            "\"sudo\"",
            "bin/pkexec",
            "\"pkexec\"",
            "setuid",
            "set_uid",
        ] {
            assert!(!text.contains(banned), "{path}: `{banned}` is not allowed");
        }
        let spawns = text.matches("Command::new(").count();
        if path.ends_with("elevate.rs") {
            assert_eq!(spawns, 1, "{path}: one command, built from a fixed path");
            assert!(text.contains("[&str; 2] = [\"/run/wrappers/bin/sudo\", \"/usr/bin/sudo\"];"));
            continue;
        }
        assert!(!text.contains("bin/sudo"), "{path}: sudo is in elevate.rs");
        if path.ends_with("forward.rs") {
            assert_eq!(
                spawns, 1,
                "{path}: one command, built from the sibling path"
            );
        } else {
            assert_eq!(spawns, 0, "{path}: every run goes through forward::command");
        }
    }
    let main = read(&format!("{CRATE_DIR}/src/main.rs"));
    assert!(main.contains("std::env::args_os().skip(1)"));
    assert!(main.contains("let (code, message) = exec(tool, &args);"));
    let terminal = read(&format!("{CRATE_DIR}/src/terminal.rs"));
    assert!(terminal.contains("resolve_sibling(tool)"));
    assert!(terminal.contains("command(&path, tool, &os_args).status()"));
}

/// Staged install with the fixture artifacts and a `soos-cli` artifact; returns the stage.
fn staged_install(tag: &str, with_cli: bool) -> (PathBuf, PathBuf) {
    let stage = scratch_dir(&format!("scl_{tag}_stage"));
    let artifacts = scratch_dir(&format!("scl_{tag}_artifacts"));
    stage_fixture_artifacts(&artifacts);
    if with_cli {
        let cli = artifacts.join("soos-cli");
        fs::write(&cli, b"fixture:soos-cli\n").expect("write soos-cli");
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).expect("chmod soos-cli");
    }
    let mut args = staging_args(&stage, &artifacts);
    args.push(PathBuf::from("--skip-models"));
    let out = run_script("scripts/install.sh", &args);
    assert!(
        out.status.success(),
        "install.sh must succeed; output:\n{}",
        combined(&out)
    );
    (stage, artifacts)
}

/// SCL12: `install.sh` installs `<bindir>/soos-cli` 0755 (journaled) when the build has it and
/// skips it with a notice otherwise; `uninstall.sh` removes it.
#[test]
fn test_scl12_install_and_uninstall_soos_cli() {
    let install = read("scripts/install.sh");
    assert!(install.contains("CLI_ARTIFACT=\"soos-cli\""));
    assert!(install.contains(
        "tracked_install 0755 \"${ARTIFACT_PATHS[${CLI_ARTIFACT}]}\" \"${TARGET_BIN_DIR}/${CLI_ARTIFACT}\""
    ));
    assert!(read("scripts/uninstall.sh").contains("rm -f \"${TARGET_BIN_DIR}/soos-cli\""));

    let (stage, artifacts) = staged_install("with", true);
    let cli = stage.join("usr/bin/soos-cli");
    let meta = fs::symlink_metadata(&cli).expect("usr/bin/soos-cli installed");
    assert!(meta.file_type().is_file());
    assert_eq!(
        meta.permissions().mode() & 0o7777,
        0o755,
        "0755, never setuid"
    );
    assert_eq!(fs::read(&cli).expect("read"), b"fixture:soos-cli\n");
    let out = run_script(
        "scripts/uninstall.sh",
        [
            PathBuf::from("--destdir"),
            stage.clone(),
            PathBuf::from("--keep-data"),
            PathBuf::from("--skip-systemd"),
        ],
    );
    assert!(out.status.success(), "uninstall.sh:\n{}", combined(&out));
    assert!(fs::symlink_metadata(&cli).is_err(), "soos-cli removed");
    let _ = fs::remove_dir_all(&stage);
    let _ = fs::remove_dir_all(&artifacts);

    let (stage, artifacts) = staged_install("without", false);
    assert!(fs::symlink_metadata(stage.join("usr/bin/soos-cli")).is_err());
    let _ = fs::remove_dir_all(&stage);
    let _ = fs::remove_dir_all(&artifacts);
}

/// SCL13: the Arch and RPM recipes install `soos-cli` 0755 next to `soos-admin` and
/// `soos-enroll`; the Nix package builds and installs every workspace program in one `bin/`;
/// `setup.sh` compares `soos-cli` when the build has it; no polkit action names `soos-cli`.
#[test]
fn test_scl13_packaging_and_no_new_privilege() {
    let pkgbuild = read("packaging/arch/PKGBUILD");
    assert!(pkgbuild
        .contains("install -Dm755 \"target/release/soos-cli\" \"${pkgdir}/usr/bin/soos-cli\""));
    let spec = read("packaging/rpm/soos.spec");
    assert!(
        spec.contains("install -m 0755 target/release/soos-cli %{buildroot}%{_bindir}/soos-cli\n")
    );
    let files = spec.split("%files").nth(1).expect("%files");
    assert!(files.lines().any(|l| l.trim() == "%{_bindir}/soos-cli"));
    let nix = read("nix/package.nix");
    assert!(nix.contains("cargoBuildFlags = [ \"--workspace\" ];"));
    assert!(nix.contains("soos-cli"), "nix/package.nix names soos-cli");

    let setup = read("scripts/setup.sh");
    let body = setup
        .split("system_up_to_date() {")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .expect("system_up_to_date");
    assert!(
        body.contains("cmp -s -- \"${artifacts}/soos-cli\" \"${PREFIX}/bin/soos-cli\" || return 1")
    );

    assert!(!read("packaging/polkit/org.soos.policy").contains("soos-cli"));
    for rel in [
        "packaging/arch/PKGBUILD",
        "packaging/rpm/soos.spec",
        "scripts/install.sh",
    ] {
        let text = read(rel);
        for line in text.lines().filter(|l| l.contains("soos-cli")) {
            assert!(
                !line.contains("4755") && !line.contains("u+s"),
                "{rel}: soos-cli is never setuid: {line}"
            );
        }
    }
}

/// SCL14: the ADR records the PR 2 decisions; the README and the packaging page name `soos-cli`.
#[test]
fn test_scl14_adr_and_documentation() {
    let decisions = read("AI/DECISIONS.md");
    let amendment = decisions
        .lines()
        .find(|l| l.contains("PR 2 of") && l.contains(ADR_TITLE))
        .expect("the PR 2 amendment of the ADR is registered");
    for needle in [
        "/proc/self/exe",
        "PATH",
        "exec",
        "argv",
        "exit code",
        "STW12",
        "no deprecation notice",
        "optional artifact",
        "polkit",
    ] {
        assert!(
            amendment.contains(needle),
            "the amendment covers `{needle}`"
        );
    }
    assert!(read("README.md").contains("`soos-cli`"));
    assert!(read("Docs/PACKAGING_AND_PROVISIONING.md").contains("soos-cli"));
}
