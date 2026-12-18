//! Crate rules of `soos-hwkey` and `soos-hwkey-adapter` (GitHub #817; ADR 2026-12-12 "Physical
//! Security Key Unlock (FIDO2) and Lock on Removal"; matrix HWK13–HWK16; `AGENTS.md` "Crate
//! Granularity").
//!
//! The first slice shipped the pure key logic and the adapter seam with a mock; the second
//! (ADR 2026-12-12 "Physical Security Key Transport and Enrolment") adds the CTAP2 transport,
//! `soos-admin key enroll | purge` and the daemon's lock on removal behind `[hwkey]
//! lock_on_removal` (off by default). The PAM module and every authentication path of the
//! daemon still never use them (byte-identical when `[hwkey]` is absent).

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

const PURE_DIR: &str = "crates/hwkey";
const PURE: &str = "soos-hwkey";
const ADAPTER_DIR: &str = "crates/hwkey-adapter";
const ADAPTER: &str = "soos-hwkey-adapter";
const ADR_TITLE: &str = "Physical Security Key Unlock (FIDO2) and Lock on Removal";
const PROJECT_FACTS: &str = ".agents/skills/dev-workflow/references/project-facts.md";
/// The only manifests allowed to name `soos-hwkey` (#817: the daemon since the transport
/// slice, for the lock on removal only).
const PURE_CONSUMERS: [&str; 3] = [
    "crates/hwkey-adapter/Cargo.toml",
    "crates/admin-cli/Cargo.toml",
    "crates/daemon/Cargo.toml",
];
/// The only manifests allowed to name `soos-hwkey-adapter`.
const ADAPTER_CONSUMERS: [&str; 2] = ["crates/admin-cli/Cargo.toml", "crates/daemon/Cargo.toml"];
/// The only daemon sources allowed to name the key crates: the lock-on-removal runner, the key
/// unlock of `[hwkey] mode` (GitHub #817 PR 3: `hwkey_unlock.rs` and its dispatcher wiring,
/// built only when the mode is not `off`) and their wiring. The pipeline and the presence code
/// never do.
const DAEMON_HWKEY_FILES: [&str; 6] = [
    "crates/daemon/src/hwkey.rs",
    "crates/daemon/src/hwkey_unlock.rs",
    "crates/daemon/src/dispatcher.rs",
    "crates/daemon/src/main.rs",
    "crates/daemon/src/config.rs",
    "crates/daemon/src/lib.rs",
];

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

/// Non-comment entries of the TOML table `[name]`.
fn table(toml: &str, name: &str) -> Vec<String> {
    let header = format!("[{name}]");
    toml.lines()
        .skip_while(|l| l.trim() != header)
        .skip(1)
        .take_while(|l| !l.trim_start().starts_with('['))
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

/// Code lines of every `.rs` file under `dir/src` (comment lines dropped).
fn source_code(dir: &str) -> Vec<(PathBuf, String)> {
    let src = workspace_root().join(dir).join("src");
    let mut out = Vec::new();
    for entry in fs::read_dir(&src).unwrap().flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let text: String = fs::read_to_string(&path)
            .unwrap()
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        out.push((path, text));
    }
    assert!(out.len() >= 4, "{dir} has its modules: {out:?}");
    out
}

/// HWK13: both crates are workspace members with workspace lints, `#![forbid(unsafe_code)]`
/// and an entry in the business crate list.
#[test]
fn test_hwk13_crates_registered_and_forbid_unsafe() {
    let root = read("Cargo.toml");
    let members_start = root.find("members = [").expect("members");
    let members_end = members_start + root[members_start..].find(']').expect("members end");
    let invariants = read("tests/invariants/src/lib.rs");
    let list = invariants
        .split("fn test_business_crates_forbid_unsafe_code()")
        .nth(1)
        .and_then(|s| s.split("];").next())
        .expect("business crate list");
    for (dir, package) in [(PURE_DIR, PURE), (ADAPTER_DIR, ADAPTER)] {
        assert!(
            root[members_start..members_end].contains(&format!("\"{dir}\"")),
            "{dir} is a workspace member"
        );
        let manifest = read(&format!("{dir}/Cargo.toml"));
        assert!(manifest.contains(&format!("name = \"{package}\"")));
        assert!(table(&manifest, "lints")
            .iter()
            .any(|l| l == "workspace = true"));
        assert!(read(&format!("{dir}/src/lib.rs")).contains("#![forbid(unsafe_code)]"));
        let short = dir.trim_start_matches("crates/");
        assert!(
            list.contains(&format!("\"{short}\"")),
            "{short} is a business crate"
        );
    }
}

/// HWK14: the pure crate depends only on the RustCrypto crates already in the workspace and
/// has no I/O, clock, randomness, thread or logging; the adapter has no FFI, no logging, no
/// CTAP or HID C library, and its mock is compiled only with the `mock` feature, which no
/// normal dependency table enables. Neither crate names logind's `LockSession`.
#[test]
fn test_hwk14_pure_has_no_io_and_adapter_has_no_ffi() {
    let manifest = read(&format!("{PURE_DIR}/Cargo.toml"));
    let deps: Vec<String> = table(&manifest, "dependencies")
        .iter()
        .map(|l| l.split('=').next().unwrap().trim().to_owned())
        .collect();
    assert_eq!(deps, ["p256", "sha2", "subtle"], "{PURE} dependencies");
    assert!(table(&manifest, "build-dependencies").is_empty());
    assert!(!manifest.contains("[target."));
    // #817 PR 5 (review of PR 4): one feature only, `test-support` (the proof-less
    // `confirm_stick_written`), empty, and never enabled by a normal dependency table.
    assert_eq!(
        table(&manifest, "features"),
        ["default = []", "test-support = []"],
        "{PURE} features"
    );
    for (path, text) in source_code(PURE_DIR) {
        for banned in [
            "std::fs",
            "std::io",
            "std::net",
            "std::os",
            "std::process",
            "std::thread",
            "std::env",
            "std::time",
            "SystemTime",
            "Instant",
            "getrandom",
            "rand::",
            "tokio",
            "zbus",
            "tracing",
            "log::",
            "println!",
            "eprintln!",
            "print!",
            "eprint!",
            "dbg!",
            "unsafe ",
            "LockSession",
        ] {
            assert!(
                !text.contains(banned),
                "{}: `{banned}` in the pure crate",
                path.display()
            );
        }
    }
    let adapter = read(&format!("{ADAPTER_DIR}/Cargo.toml"));
    for banned in [
        "libfido2",
        "fido2-sys",
        "hidapi",
        "ctap-hid-fido2",
        "authenticator",
        "udev",
        "-sys",
    ] {
        let normal = table(&adapter, "dependencies").join("\n");
        assert!(
            !normal.contains(banned),
            "{ADAPTER} must not depend on `{banned}`"
        );
    }
    for (path, text) in source_code(ADAPTER_DIR) {
        for banned in [
            "unsafe ",
            "extern \"C\"",
            "tracing",
            "log::",
            "println!",
            "eprintln!",
            "dbg!",
            "LockSession",
            "ioctl",
        ] {
            assert!(
                !text.contains(banned),
                "{}: `{banned}` in the adapter",
                path.display()
            );
        }
    }
    let lib = read(&format!("{ADAPTER_DIR}/src/lib.rs"));
    assert!(lib.contains("#[cfg(feature = \"mock\")]\npub mod mock;"));
    let root = workspace_root();
    for dir in ["crates", "tests"] {
        for entry in fs::read_dir(root.join(dir)).unwrap().flatten() {
            let path = entry.path().join("Cargo.toml");
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            for line in table(&text, "dependencies") {
                assert!(
                    !(line.starts_with(ADAPTER) && line.contains("mock")),
                    "{}: the mock authenticator is a dev-dependency only",
                    path.display()
                );
                assert!(
                    !line.contains("test-support"),
                    "{}: `test-support` is a dev-dependency feature only",
                    path.display()
                );
            }
        }
    }
}

/// HWK15: consumers are limited — `soos-hwkey` by the adapter, the admin CLI and the daemon,
/// `soos-hwkey-adapter` by the admin CLI and the daemon — and inside the daemon only the
/// lock-on-removal runner and its wiring name them, started only behind `[hwkey]
/// lock_on_removal`; the PAM module never does (off by default, byte-identical).
#[test]
fn test_hwk15_consumers_limited_and_never_pam() {
    let root = workspace_root();
    let mut manifests = Vec::new();
    for dir in ["crates", "tests"] {
        for entry in fs::read_dir(root.join(dir)).unwrap().flatten() {
            let manifest = entry.path().join("Cargo.toml");
            if manifest.is_file() {
                manifests.push(manifest);
            }
        }
    }
    assert!(manifests.len() >= 10);
    for manifest in manifests {
        let rel = manifest
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        if rel.starts_with(PURE_DIR) {
            continue;
        }
        let text = fs::read_to_string(&manifest).unwrap();
        let names = |package: &str| {
            text.lines().any(|l| {
                let l = l.trim_start();
                l.starts_with(&format!("{package} ")) || l.starts_with(&format!("{package}="))
            })
        };
        if !PURE_CONSUMERS.contains(&rel.as_str()) {
            assert!(
                !names(PURE),
                "{rel}: only {PURE_CONSUMERS:?} may depend on {PURE}"
            );
        }
        if !ADAPTER_CONSUMERS.contains(&rel.as_str()) && !rel.starts_with(ADAPTER_DIR) {
            assert!(
                !names(ADAPTER),
                "{rel}: only {ADAPTER_CONSUMERS:?} may depend on {ADAPTER}"
            );
        }
    }
    let pam = read("crates/pam/Cargo.toml");
    assert!(!pam.contains("hwkey") && !pam.contains("hidraw"));
    let mut wired = Vec::new();
    for (rel, text) in crate::remote_companion_contract::daemon_family_rust_files() {
        if text.contains("hwkey") {
            assert!(
                DAEMON_HWKEY_FILES.contains(&rel.as_str()),
                "{rel}: only {DAEMON_HWKEY_FILES:?} may name the key crates"
            );
            wired.push(rel);
        }
    }
    assert!(wired.iter().any(|r| r == "crates/daemon/src/hwkey.rs"));
    let main = read("crates/daemon/src/main.rs");
    let start = main
        .find("let hwkey_runner = if config.hwkey.lock_on_removal {")
        .expect("the runner starts only behind [hwkey] lock_on_removal");
    assert!(
        main[start..].contains("} else {\n        None\n    };"),
        "no runner without the opt-in"
    );
    assert_eq!(
        main.matches("spawn_removal_runner(").count(),
        1,
        "one runner, behind the opt-in"
    );
    // GitHub #817 PR 3: the key unlock is built only behind a mode other than `off`, and the
    // dispatcher drops a policy whose mode is `off` (byte-identical answers).
    let unlock = main
        .find("if config.hwkey.mode != soos_hwkey::KeyMode::Off {")
        .expect("the key unlock is built only behind [hwkey] mode");
    assert!(main[unlock..].contains(".with_hwkey_unlock("));
    assert_eq!(main.matches(".with_hwkey_unlock(").count(), 1);
    let dispatcher = read("crates/daemon/src/dispatcher.rs");
    assert!(dispatcher
        .contains("self.hwkey_unlock = (unlock.mode() != KeyMode::Off).then_some(unlock);"));
    assert_eq!(
        dispatcher.matches("hwkey_unlock: None,").count(),
        2,
        "off by default"
    );
}

/// HWK16: docs pages indexed, ADR recorded, workspace trees, project facts, mock strategy.
#[test]
fn test_hwk16_docs_adr_trees_and_project_facts() {
    let pure_doc = read("Docs/HWKEY_CRATE.md");
    for needle in [
        PURE,
        "#![forbid(unsafe_code)]",
        "CredentialStore",
        "ChallengeBook",
        "verify_unlock",
        "verify_presence",
        "RemovalWatch",
        "decide",
        "plain stick",
        "clone",
        "never",
        ADR_TITLE,
    ] {
        assert!(
            pure_doc.contains(needle),
            "Docs/HWKEY_CRATE.md must describe `{needle}`"
        );
    }
    let adapter_doc = read("Docs/HWKEY_ADAPTER_CRATE.md");
    for needle in [
        ADAPTER,
        "Authenticator",
        "MockAuthenticator",
        "CTAPHID",
        "hidraw",
        "0600",
        "flock",
        "libfido2",
        ADR_TITLE,
    ] {
        assert!(
            adapter_doc.contains(needle),
            "Docs/HWKEY_ADAPTER_CRATE.md must describe `{needle}`"
        );
    }
    let index = read("Docs/README.md");
    assert!(index.contains("HWKEY_CRATE.md") && index.contains("HWKEY_ADAPTER_CRATE.md"));
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .split("\n* **[")
        .find(|entry| entry.contains(ADR_TITLE))
        .expect("AI/DECISIONS.md records the security key ADR");
    for needle in [
        "#817",
        "libfido2",
        "hidraw",
        "PAM_IGNORE",
        "never",
        "0600",
        "PIN",
        "touch",
        "lock_session",
        "plain stick",
        "clone",
        "off by default",
        "revoke",
        "never logged",
    ] {
        assert!(
            adr.contains(needle),
            "the security key ADR must cover `{needle}`"
        );
    }
    for tree in ["AGENTS.md", "AI/ARCHITECTURE.md"] {
        let text = read(tree);
        for (dir, package) in [("hwkey/", PURE), ("hwkey-adapter/", ADAPTER)] {
            assert!(
                text.lines().any(|l| l.contains(dir) && l.contains(package)),
                "{tree} workspace tree must list {package}"
            );
        }
    }
    let facts = read(PROJECT_FACTS);
    for (dir, package) in [(PURE_DIR, PURE), (ADAPTER_DIR, ADAPTER)] {
        assert!(
            facts.lines().any(|l| l.contains(&format!("`{dir}`"))
                && l.contains(&format!("`{package}`"))
                && l.contains("#![forbid(unsafe_code)]")),
            "{PROJECT_FACTS} crate table must list {dir}"
        );
    }
    let mock = read("AI/MOCK_STRATEGY.md");
    assert!(mock.contains(PURE) && mock.contains("MockAuthenticator"));
}
