//! Split of `soos-remote` and `soos-daemon` (GitHub #671, split part; spec
//! AI/architect_spec_split_remote_daemon.md; ADRs 2026-12-10 "Split of `soos-remote` Into Domain
//! Crates" and "Split of `soos-daemon`: Admission Crate and Test-Binary Consolidation"; rows
//! SPL1-SPL4, SPL7, SPL11, SPL12, SPL18-SPL19).
//!
//! The extraction PRs add their own checks here (SPL1-SPL17). This first part keeps the owner's
//! decisions and the amended crate-granularity rule from drifting out of the documents every
//! agent reads first.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
)]

use crate::remote_companion_contract::{
    exists, family_rust_files_under, production_part, read, remote_family_rust_files,
    strip_comments, toml_table, workspace_root, REMOTE_FAMILY_SRC_DIRS,
};

const SPEC: &str = "AI/architect_spec_split_remote_daemon.md";
const REMOTE_ADR: &str = "Split of `soos-remote` Into Domain Crates";
const DAEMON_ADR: &str = "Split of `soos-daemon`: Admission Crate and Test-Binary Consolidation";

/// `text` with every run of whitespace collapsed to one space, so re-wrapping a paragraph never
/// changes the outcome.
fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The body of the `## <title>` section of `doc` (up to the next `## ` heading).
fn section<'a>(doc: &'a str, title: &str) -> &'a str {
    let heading = format!("## {title}");
    let start = doc
        .find(&heading)
        .unwrap_or_else(|| panic!("missing section '{heading}'"));
    let body = &doc[start + heading.len()..];
    let end = body.find("\n## ").unwrap_or(body.len());
    &body[..end]
}

/// The single ADR entry line of `AI/DECISIONS.md` whose title is `title`.
fn adr_entry(decisions: &str, title: &str) -> String {
    let marker = format!("] {title} (GitHub #671");
    let entries: Vec<&str> = decisions.lines().filter(|l| l.contains(&marker)).collect();
    assert_eq!(
        entries.len(),
        1,
        "AI/DECISIONS.md must hold exactly one ADR entry titled '{title}'"
    );
    squash(entries[0])
}

#[test]
fn test_spl18_split_adrs_are_accepted_with_the_owner_answers() {
    let decisions = read("AI/DECISIONS.md");
    for title in [REMOTE_ADR, DAEMON_ADR] {
        let entry = adr_entry(&decisions, title);
        assert!(
            entry.contains("Status: Accepted"),
            "ADR '{title}' must be Accepted (owner decision of 2026-12-10)"
        );
        assert!(
            !entry.contains("Proposed") && !entry.contains("pending owner approval"),
            "ADR '{title}' must no longer read as a proposal awaiting the owner"
        );
        assert!(
            entry.contains("owner decision of 2026-12-10"),
            "ADR '{title}' must cite the owner decision"
        );
    }
    let spec = read(SPEC);
    let answers = squash(section(&spec, "8. Owner decisions (2026-12-10)"));
    for question in ["Q1", "Q2", "Q3", "Q4", "Q5", "Q6", "Q7"] {
        assert!(
            answers.contains(&format!("**{question}.")),
            "the spec must record the owner's answer to {question}"
        );
    }
    assert!(
        !squash(&spec).contains("Status: Proposed") && !squash(&spec).contains("**Proposed"),
        "the spec must no longer describe the ADRs as Proposed"
    );
}

#[test]
fn test_spl19_granularity_rule_counts_src_lines() {
    let agents = read("AGENTS.md");
    let rule = squash(section(&agents, "Crate Granularity (MANDATORY)"));
    for needle in [
        "lines of Rust in its `src/`",
        "test binaries",
        "GitHub #671",
    ] {
        assert!(
            rule.contains(needle),
            "AGENTS.md 'Crate Granularity (MANDATORY)' must mention `{needle}` (owner decision \
             Q1 of #671)"
        );
    }
    assert!(
        !rule.contains("(tests included)"),
        "the split threshold no longer counts integration tests (owner decision Q1 of #671)"
    );

    let architect = read(".agents/skills/architect-agent/SKILL.md");
    let start = architect
        .find("8. **Crate granularity**")
        .expect("architect checklist item 8 must be the crate-granularity rule");
    let end = architect[start..]
        .find("\n9. ")
        .map_or(architect.len(), |i| start + i);
    assert!(
        squash(&architect[start..end]).contains("lines of Rust in its `src/`"),
        "the architect checklist must apply the `src/` threshold"
    );

    let decisions = read("AI/DECISIONS.md");
    let base = decisions
        .lines()
        .find(|l| l.contains("Fast Build and Test Loop and Crate Granularity (GitHub #670"))
        .expect("the 2026-12-02 ADR must exist");
    assert!(
        squash(base).contains(&format!(
            "Item (3) amended by ADR 2026-12-10 \"{REMOTE_ADR}\""
        )),
        "the 2026-12-02 ADR must point at the amendment of its item (3)"
    );
}

// ---------------------------------------------------------------------------------------
// Extraction PRs (spec section 6). PR 1: `soos-web-crypto` (SPL1-SPL4, SPL7, SPL11); PR 2:
// `soos-preview-jpeg` (SPL1-SPL4, SPL7, SPL12); PR 3: `soos-companion-http` (SPL1-SPL4, SPL7,
// SPL14); PR 4: `soos-power-supply` (SPL1-SPL4, SPL7, SPL14).
// ---------------------------------------------------------------------------------------

/// One crate extracted from `crates/remote` or `crates/daemon`.
struct Extracted {
    /// Directory under the workspace root.
    dir: &'static str,
    /// Package name.
    package: &'static str,
    /// Crate page under `Docs/`.
    doc: &'static str,
    /// The `soos-*` crates it may depend on in `[dependencies]` (spec section 4 graph).
    soos_deps: &'static [&'static str],
}

/// Every crate extracted so far, in the order of spec section 6.
const EXTRACTED: [Extracted; 4] = [
    Extracted {
        dir: "crates/web-crypto",
        package: "soos-web-crypto",
        doc: "Docs/WEB_CRYPTO_CRATE.md",
        soos_deps: &["soos-push-protocol"],
    },
    Extracted {
        dir: "crates/preview-jpeg",
        package: "soos-preview-jpeg",
        doc: "Docs/PREVIEW_JPEG_CRATE.md",
        soos_deps: &["soos-protocol"],
    },
    Extracted {
        dir: "crates/companion-http",
        package: "soos-companion-http",
        doc: "Docs/COMPANION_HTTP_CRATE.md",
        soos_deps: &[],
    },
    Extracted {
        dir: "crates/power-supply",
        package: "soos-power-supply",
        doc: "Docs/POWER_SUPPLY_CRATE.md",
        soos_deps: &[],
    },
];

/// The `soos-*` crates `soos-remote` may depend on in `[dependencies]`: the pre-split set plus
/// every crate extracted from it (spec section 4 graph).
const REMOTE_SOOS_DEPS: [&str; 8] = [
    "soos-protocol",
    "soos-push-protocol",
    "soos-ring",
    "soos-intruder",
    "soos-web-crypto",
    "soos-preview-jpeg",
    "soos-companion-http",
    "soos-power-supply",
];

/// The moved constants of PR 1, each defined once in `crates/web-crypto/src/lib.rs`.
const WEB_CRYPTO_CONSTANTS: [&str; 13] = [
    "MAX_CLIENT_DATA_JSON_BYTES",
    "MAX_ATTESTATION_OBJECT_BYTES",
    "ASSERTION_AUTH_DATA_LEN",
    "MAX_SIGNATURE_BYTES",
    "MAX_CREDENTIAL_ID_BYTES",
    "USER_HANDLE_BYTES",
    "CHALLENGE_BYTES",
    "COSE_ALG_ES256",
    "MAX_PUSH_PLAINTEXT_BYTES",
    "PUSH_RECORD_SIZE",
    "VAPID_JWT_LIFETIME_S",
    "VAPID_JWT_REUSE_S",
    "MIN_PLAUSIBLE_UNIX_S",
];

/// The moved constants of PR 2, each defined once in `crates/preview-jpeg/src/lib.rs`: the six
/// bounds of the JPEG path plus `CAMERA_FULL_WIDTH`, the value of `CameraWidth::Full` that the
/// moved tests pin against `CAMERA_HALF_WIDTH` (ADR 2026-12-12 "Extraction of
/// `soos-preview-jpeg`").
const PREVIEW_JPEG_CONSTANTS: [&str; 7] = [
    "CAMERA_FULL_WIDTH",
    "CAMERA_HALF_WIDTH",
    "CAMERA_MIN_SOURCE_DIM",
    "CAMERA_MAX_SOURCE_WIDTH",
    "CAMERA_MAX_SOURCE_HEIGHT",
    "CAMERA_MAX_SCRATCH_BYTES",
    "MAX_CAMERA_JPEG_BYTES",
];

/// The moved constants of PR 3, each defined once in `crates/companion-http/src/lib.rs`.
const COMPANION_HTTP_CONSTANTS: [&str; 10] = [
    "MAX_REQUEST_HEAD_BYTES",
    "MAX_HEADERS",
    "MAX_PATH_LEN",
    "RESPONSE_WRITE_TIMEOUT_MS",
    "MAX_AUTH_BODY_BYTES",
    "BODY_READ_TIMEOUT_MS",
    "MAX_BODY_CHUNKS",
    "MAX_CHUNK_SIZE_DIGITS",
    "CAMERA_STREAM_BOUNDARY",
    "CAMERA_STREAM_CONTENT_TYPE",
];

/// The moved constants of PR 4, each defined once in `crates/power-supply/src/lib.rs`.
const POWER_SUPPLY_CONSTANTS: [&str; 8] = [
    "POWER_SUPPLY_ROOT",
    "MAX_POWER_SUPPLIES",
    "MAX_BATTERIES",
    "MAX_POWER_SUPPLY_NAME_LEN",
    "MAX_SYSFS_VALUE_BYTES",
    "MAX_SYSFS_MICRO_DIGITS",
    "BATTERY_READ_TIMEOUT_MS",
    "BATTERY_SAMPLE_INTERVAL_MS",
];

/// Dependency keys of a manifest table (`name = …`, `name.workspace = true`).
fn dependency_keys(manifest: &str, table: &str) -> Vec<String> {
    toml_table(manifest, table)
        .iter()
        .filter_map(|line| {
            let key = line.split('=').next()?.trim();
            let key = key.split('.').next()?.trim().trim_matches('"');
            (!key.is_empty()).then(|| key.to_string())
        })
        .collect()
}

/// Every `Cargo.toml` of a workspace member (`crates/*`, `tests/*`) as `(path, content)`.
fn member_manifests() -> Vec<(String, String)> {
    let root = workspace_root();
    let mut out = Vec::new();
    for parent in ["crates", "tests"] {
        for entry in std::fs::read_dir(root.join(parent)).unwrap().flatten() {
            let manifest = entry.path().join("Cargo.toml");
            if manifest.is_file() {
                let rel = manifest
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                out.push((rel, std::fs::read_to_string(&manifest).unwrap()));
            }
        }
    }
    out.sort();
    out
}

#[test]
fn test_spl1_extracted_crates_are_registered() {
    let root = read("Cargo.toml");
    let members = toml_table(&root, "workspace");
    let workspace_deps = toml_table(&root, "workspace.dependencies");
    let agents_tree = read("AGENTS.md");
    let architecture = read("AI/ARCHITECTURE.md");
    let business = read("tests/invariants/src/lib.rs");
    let business_list = {
        let start = business
            .find("fn test_business_crates_forbid_unsafe_code")
            .expect("the forbid-unsafe invariant exists");
        let end = business[start..]
            .find("for crate_name in business_crates")
            .map_or(business.len(), |i| start + i);
        &business[start..end]
    };
    for crate_ in &EXTRACTED {
        let leaf = crate_.dir.rsplit('/').next().unwrap();
        assert!(
            members.contains(&format!("\"{}\",", crate_.dir).as_str()),
            "{} must be a workspace member",
            crate_.dir
        );
        assert!(
            workspace_deps.contains(
                &format!(
                    "{} = {{ path = \"{}\", version = \"0.1.0\" }}",
                    crate_.package, crate_.dir
                )
                .as_str()
            ),
            "[workspace.dependencies] must carry the path entry of {}",
            crate_.package
        );
        let manifest = read(&format!("{}/Cargo.toml", crate_.dir));
        let package = toml_table(&manifest, "package");
        assert!(
            package.contains(&format!("name = \"{}\"", crate_.package).as_str()),
            "{}: package name {}",
            crate_.dir,
            crate_.package
        );
        for field in [
            "version",
            "edition",
            "rust-version",
            "license",
            "repository",
            "publish",
        ] {
            assert!(
                package.contains(&format!("{field}.workspace = true").as_str()),
                "{}: {field}.workspace = true",
                crate_.dir
            );
        }
        assert_eq!(
            toml_table(&manifest, "lints"),
            vec!["workspace = true"],
            "{}: [lints] workspace = true",
            crate_.dir
        );
        for parent in ["soos-remote", "soos-daemon"] {
            assert!(
                !crate_.package.contains(parent) && !manifest.contains(parent),
                "{}: the name and manifest never contain the text {parent} (RMC-S4)",
                crate_.dir
            );
        }
        assert!(
            read(&format!("{}/src/lib.rs", crate_.dir)).contains("#![forbid(unsafe_code)]"),
            "{} is a business crate: #![forbid(unsafe_code)]",
            crate_.dir
        );
        assert!(
            business_list.contains(&format!("\"{leaf}\"")),
            "test_business_crates_forbid_unsafe_code must list {leaf}"
        );
        for (doc, text) in [
            ("AGENTS.md", &agents_tree),
            ("AI/ARCHITECTURE.md", &architecture),
        ] {
            assert!(
                text.contains(&format!("── {leaf}/")) && text.contains(crate_.package),
                "{doc} must list {}/ with its package {} in its workspace tree",
                crate_.dir,
                crate_.package
            );
        }
        let page = read(crate_.doc);
        assert!(
            page.contains(crate_.package) && page.contains("GitHub #671"),
            "{} must describe {} and cite GitHub #671",
            crate_.doc,
            crate_.package
        );
    }
}

#[test]
fn test_spl2_edges_match_the_documented_graph() {
    for crate_ in &EXTRACTED {
        let manifest = read(&format!("{}/Cargo.toml", crate_.dir));
        let mut soos: Vec<String> = dependency_keys(&manifest, "dependencies")
            .into_iter()
            .filter(|k| k.starts_with("soos-"))
            .collect();
        soos.sort();
        let mut expected: Vec<String> = crate_.soos_deps.iter().map(|s| s.to_string()).collect();
        expected.sort();
        assert_eq!(
            soos, expected,
            "{} [dependencies] soos crates must be exactly the documented edges",
            crate_.dir
        );
        for table in ["dev-dependencies", "build-dependencies"] {
            for key in dependency_keys(&manifest, table) {
                assert!(
                    !key.starts_with("soos-") || key == crate_.package,
                    "{} [{table}] must not depend on {key} (only itself, for a test-only feature)",
                    crate_.dir
                );
            }
        }
    }
    let remote = read("crates/remote/Cargo.toml");
    let mut soos: Vec<String> = dependency_keys(&remote, "dependencies")
        .into_iter()
        .filter(|k| k.starts_with("soos-"))
        .collect();
    soos.sort();
    let mut expected: Vec<String> = REMOTE_SOOS_DEPS.iter().map(|s| s.to_string()).collect();
    expected.sort();
    assert_eq!(
        soos, expected,
        "crates/remote [dependencies] soos crates must be exactly the documented edges"
    );
    // No member depends on either binary crate, so the graph stays one-way and acyclic.
    for (rel, manifest) in member_manifests() {
        for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
            for key in dependency_keys(&manifest, table) {
                assert!(
                    key != "soos-remote" && key != "soos-daemon",
                    "{rel} [{table}] must not depend on {key}"
                );
            }
        }
    }
}

#[test]
fn test_spl3_extracted_crates_have_no_adapter_dependencies() {
    for crate_ in &EXTRACTED {
        let manifest = read(&format!("{}/Cargo.toml", crate_.dir));
        for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
            for line in toml_table(&manifest, table) {
                let key = line
                    .split('=')
                    .next()
                    .unwrap_or("")
                    .split('.')
                    .next()
                    .unwrap_or("")
                    .trim();
                for forbidden in [
                    "zbus",
                    "ort",
                    "soos-inference-ort",
                    "soos-vision",
                    "soos-camera-v4l",
                    "egui",
                    "eframe",
                    "soos-ring",
                    "v4l",
                    "pam-bindings",
                    "pam_bindings",
                ] {
                    assert!(
                        key != forbidden,
                        "{} [{table}] must not depend on {forbidden} (SPL3)",
                        crate_.dir
                    );
                }
                assert!(
                    !(key == "tokio" && line.contains("process")),
                    "{} [{table}] must not enable tokio's `process` feature (SPL3, RMC-S27)",
                    crate_.dir
                );
            }
        }
    }
}

#[test]
fn test_spl4_family_scans_cover_extracted_crates() {
    // Every extracted crate's sources are part of the family scanned by the invariants.
    for crate_ in &EXTRACTED {
        let src = format!("{}/src", crate_.dir);
        assert!(
            REMOTE_FAMILY_SRC_DIRS.contains(&src.as_str()),
            "REMOTE_FAMILY_SRC_DIRS must include {src}"
        );
    }
    let family = remote_family_rust_files();
    for moved in [
        "crates/web-crypto/src/webauthn.rs",
        "crates/preview-jpeg/src/camera_jpeg.rs",
        "crates/companion-http/src/http.rs",
        "crates/power-supply/src/battery.rs",
    ] {
        assert!(
            family.iter().any(|(rel, _)| rel == moved),
            "the family scan reads the extracted crate ({moved})"
        );
    }

    // No invariant module scans the companion's own `src/` directly any more.
    let mut direct = Vec::new();
    for (rel, content) in crate::remote_companion_contract::rust_files("tests/invariants/src") {
        if rel == "tests/invariants/src/crate_split_contract.rs" {
            continue; // the needles below are written here as literals
        }
        for needle in [
            "rust_files(\"crates/remote/src\")",
            "rust_files(REMOTE_SRC)",
            "read_dir(\"crates/remote/src\")",
        ] {
            if content.contains(needle) {
                direct.push(format!("{rel}: {needle}"));
            }
        }
    }
    assert!(
        direct.is_empty(),
        "directory scans of crates/remote/src must use remote_family_rust_files(): {direct:?}"
    );

    // Fixture: a pattern planted in an extracted crate is caught by a family scan; a planted
    // test-only fixture module is not production code and stays out of it.
    let fixture = std::env::temp_dir().join(format!(
        "soos-spl4-fixture-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    let write = |rel: &str, text: &str| {
        let path = fixture.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("crates/remote/src/lib.rs", "pub mod clean;\n");
    write("crates/remote/src/clean.rs", "pub fn clean() {}\n");
    write(
        "crates/web-crypto/src/planted.rs",
        "pub fn planted() { let _ = rand::thread_rng(); }\n",
    );
    write(
        "crates/web-crypto/src/soft_authenticator.rs",
        "pub fn fixture() { let _ = rand::thread_rng(); }\n",
    );
    write(
        "crates/preview-jpeg/src/planted.rs",
        "pub fn planted() { let _ = rand::thread_rng(); }\n",
    );
    write(
        "crates/power-supply/src/planted.rs",
        "pub fn planted() { let _ = rand::thread_rng(); }\n",
    );
    write(
        "crates/power-supply/src/fake_sysfs.rs",
        "pub fn fixture() { let _ = rand::thread_rng(); }\n",
    );
    let files = family_rust_files_under(&fixture, &REMOTE_FAMILY_SRC_DIRS);
    let _ = std::fs::remove_dir_all(&fixture);
    let caught: Vec<&str> = files
        .iter()
        .filter(|(_, code)| code.contains("thread_rng"))
        .map(|(rel, _)| rel.as_str())
        .collect();
    assert_eq!(
        caught,
        vec![
            "crates/power-supply/src/planted.rs",
            "crates/preview-jpeg/src/planted.rs",
            "crates/web-crypto/src/planted.rs"
        ],
        "a forbidden pattern planted in an extracted crate must be caught by the family scan"
    );
    assert!(
        files
            .iter()
            .any(|(rel, _)| rel == "crates/remote/src/clean.rs"),
        "the family scan still reads the companion itself"
    );
}

/// The names re-exported by `crates/remote/src/lib.rs` from `lib` through `pub use <lib>::{…};`.
fn remote_reexports_from(lib: &str) -> Vec<String> {
    let remote_lib = read("crates/remote/src/lib.rs");
    let opener = format!("pub use {lib}::{{");
    let mut out = Vec::new();
    let mut rest = remote_lib.as_str();
    while let Some(start) = rest.find(&opener) {
        let after = &rest[start..];
        let end = after.find("};").expect("closed re-export");
        out.extend(
            after[opener.len()..end]
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .filter(|token| !token.is_empty())
                .map(str::to_string),
        );
        rest = &after[end..];
    }
    out
}

#[test]
fn test_spl7_moved_constants_are_single_sourced() {
    for (dir, lib_name, constants) in [
        (
            "crates/web-crypto",
            "soos_web_crypto",
            &WEB_CRYPTO_CONSTANTS[..],
        ),
        (
            "crates/preview-jpeg",
            "soos_preview_jpeg",
            &PREVIEW_JPEG_CONSTANTS[..],
        ),
        (
            "crates/companion-http",
            "soos_companion_http",
            &COMPANION_HTTP_CONSTANTS[..],
        ),
        (
            "crates/power-supply",
            "soos_power_supply",
            &POWER_SUPPLY_CONSTANTS[..],
        ),
    ] {
        let lib_rel = format!("{dir}/src/lib.rs");
        let lib = read(&lib_rel);
        let reexports = remote_reexports_from(lib_name);
        for name in constants {
            let definition = format!("pub const {name}:");
            assert_eq!(
                lib.matches(&definition).count(),
                1,
                "{name} is defined exactly once in {lib_rel}"
            );
            for (rel, content) in remote_family_rust_files() {
                if rel == lib_rel {
                    continue;
                }
                assert!(
                    !content.contains(&format!("const {name}:")),
                    "{rel} must not define {name} again (single source: {lib_rel})"
                );
            }
            assert!(
                reexports.iter().any(|token| token == name),
                "crates/remote/src/lib.rs re-exports {name} from {lib_name}"
            );
        }
    }
}

#[test]
fn test_spl11_web_crypto_owns_the_web_cryptography() {
    for module in ["webauthn.rs", "webpush.rs", "random.rs"] {
        assert!(
            exists(&format!("crates/web-crypto/src/{module}")),
            "crates/web-crypto/src/{module} must exist"
        );
    }
    for module in ["webauthn.rs", "webpush.rs"] {
        assert!(
            !exists(&format!("crates/remote/src/{module}")),
            "crates/remote/src/{module} moved to soos-web-crypto"
        );
    }
    let auth = strip_comments(&read("crates/remote/src/auth.rs"));
    for item in [
        "pub type RandomSource",
        "pub fn system_random",
        "pub enum RandomError",
    ] {
        assert!(
            !auth.contains(item),
            "crates/remote/src/auth.rs no longer defines `{item}` (the CSPRNG seam moved)"
        );
    }
    assert!(
        auth.contains("pub use soos_web_crypto::{system_random, RandomError, RandomSource};"),
        "crates/remote/src/auth.rs re-exports the CSPRNG seam (spec rule 2)"
    );

    // `getrandom::fill` is the only random source, in the seam only.
    let fill_sites: Vec<String> = remote_family_rust_files()
        .into_iter()
        .filter(|(_, content)| strip_comments(production_part(content)).contains("getrandom::fill"))
        .map(|(rel, _)| rel)
        .collect();
    assert_eq!(
        fill_sites,
        vec!["crates/web-crypto/src/random.rs".to_string()],
        "getrandom::fill is called from the CSPRNG seam only"
    );

    let remote = read("crates/remote/Cargo.toml");
    for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
        for key in dependency_keys(&remote, table) {
            assert!(
                !["ciborium", "hmac", "aes-gcm", "getrandom"].contains(&key.as_str()),
                "crates/remote [{table}] must not regain {key} (moved to soos-web-crypto)"
            );
        }
    }

    // The test-only feature: declared, never default, gated module, and enabled only from
    // `[dev-dependencies]` tables (owner answer Q5).
    let manifest = read("crates/web-crypto/Cargo.toml");
    let features = toml_table(&manifest, "features");
    assert!(
        features.contains(&"soft-authenticator = []"),
        "soos-web-crypto declares `soft-authenticator = []`: {features:?}"
    );
    assert!(
        features.contains(&"default = []"),
        "soos-web-crypto has no default feature: {features:?}"
    );
    let lib = read("crates/web-crypto/src/lib.rs");
    assert!(
        lib.contains("#[cfg(feature = \"soft-authenticator\")]\npub mod soft_authenticator;"),
        "the software authenticator is compiled only under `soft-authenticator`"
    );
    for (rel, content) in member_manifests() {
        let mut table = String::new();
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                table = trimmed.to_string();
                continue;
            }
            if trimmed.starts_with('#') || !trimmed.contains("soft-authenticator") {
                continue;
            }
            assert!(
                table == "[dev-dependencies]" || (rel == "crates/web-crypto/Cargo.toml" && table == "[features]"),
                "{rel}: `soft-authenticator` may only be enabled from [dev-dependencies], found in {table}: {trimmed}"
            );
        }
    }
}

#[test]
fn test_spl12_jpeg_encoder_moves_with_its_licence_exception() {
    // The JPEG path and `CameraWidth` moved; the companion re-exports them (spec rule 2).
    assert!(
        exists("crates/preview-jpeg/src/camera_jpeg.rs"),
        "crates/preview-jpeg/src/camera_jpeg.rs must exist"
    );
    assert!(
        !exists("crates/remote/src/camera_jpeg.rs"),
        "crates/remote/src/camera_jpeg.rs moved to soos-preview-jpeg"
    );
    let preview_lib = strip_comments(&read("crates/preview-jpeg/src/lib.rs"));
    assert!(
        preview_lib.contains("pub enum CameraWidth"),
        "crates/preview-jpeg/src/lib.rs defines `CameraWidth`"
    );
    let config = strip_comments(&read("crates/remote/src/config.rs"));
    assert!(
        !config.contains("pub enum CameraWidth"),
        "crates/remote/src/config.rs no longer defines `CameraWidth`"
    );
    assert!(
        config.contains("pub use soos_preview_jpeg::CameraWidth;"),
        "crates/remote/src/config.rs re-exports `CameraWidth` (spec rule 2)"
    );
    assert!(
        strip_comments(&read("crates/remote/src/lib.rs"))
            .contains("pub use soos_preview_jpeg::camera_jpeg;"),
        "crates/remote/src/lib.rs re-exports the `camera_jpeg` module (spec rule 2)"
    );

    // `jpeg-encoder = { workspace = true }` exactly in `crates/preview-jpeg`, the only production
    // manifest that names it (LC-2 migrated). The one test-only use that predates the split,
    // the daemon's MJPEG fixtures of the remote preview conversion contract (RSH16, a
    // `[dev-dependencies]` line), is a closed exception: any other manifest, or any other table
    // of the daemon manifest, fails.
    const TEST_ONLY_JPEG_ENCODER: [(&str, &str); 1] =
        [("crates/daemon/Cargo.toml", "[dev-dependencies]")];
    let manifest = read("crates/preview-jpeg/Cargo.toml");
    assert!(
        toml_table(&manifest, "dependencies").contains(&"jpeg-encoder = { workspace = true }"),
        "crates/preview-jpeg/Cargo.toml declares exactly `jpeg-encoder = {{ workspace = true }}`"
    );
    for (rel, content) in member_manifests() {
        if rel == "crates/preview-jpeg/Cargo.toml" {
            continue;
        }
        let mut table = String::new();
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                table = trimmed.to_string();
                continue;
            }
            if trimmed.starts_with('#') || !trimmed.starts_with("jpeg-encoder") {
                continue;
            }
            assert!(
                TEST_ONLY_JPEG_ENCODER.contains(&(rel.as_str(), table.as_str())),
                "{rel} {table} must not name jpeg-encoder (only soos-preview-jpeg does): {trimmed}"
            );
        }
    }
    assert!(
        !manifest.contains("simd"),
        "crates/preview-jpeg/Cargo.toml must not mention `simd` (LC-2)"
    );

    // The workspace pin is unchanged: `=0.7.1`, default features, never `simd`.
    let root = read("Cargo.toml");
    let pins: Vec<&str> = toml_table(&root, "workspace.dependencies")
        .into_iter()
        .filter(|l| l.starts_with("jpeg-encoder ") || l.starts_with("jpeg-encoder="))
        .collect();
    assert_eq!(
        pins,
        vec!["jpeg-encoder = { version = \"=0.7.1\" }"],
        "the workspace pin of jpeg-encoder stays `=0.7.1` without features"
    );

    // The IJG licence exception stays scoped to jpeg-encoder alone.
    let deny = read("deny.toml");
    let exceptions: Vec<&str> = deny
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("exceptions"))
        .collect();
    assert_eq!(
        exceptions,
        vec!["exceptions = [{ crate = \"jpeg-encoder\", allow = [\"IJG\"] }]"],
        "deny.toml keeps exactly the crate-scoped IJG exception of jpeg-encoder"
    );
    assert_eq!(
        deny.matches("\"IJG\"").count(),
        1,
        "\"IJG\" appears exactly once in deny.toml"
    );
}

#[test]
fn test_spl14_remote_leaf_crates_own_their_domain() {
    // PR 3: `soos-companion-http` owns the HTTP framing, `httparse` and the HTTP head and body
    // bounds; the companion keeps the module path through a re-export (spec rule 2).
    assert!(
        exists("crates/companion-http/src/http.rs"),
        "crates/companion-http/src/http.rs must exist"
    );
    assert!(
        !exists("crates/remote/src/http.rs"),
        "crates/remote/src/http.rs moved to soos-companion-http"
    );
    assert!(
        read("crates/companion-http/src/lib.rs").contains("\npub mod http;\n"),
        "soos-companion-http declares its `http` module"
    );
    let remote_lib = strip_comments(&read("crates/remote/src/lib.rs"));
    assert!(
        remote_lib.contains("pub use soos_companion_http::http;")
            && !remote_lib.contains("pub mod http;"),
        "crates/remote/src/lib.rs re-exports the moved `http` module (spec rule 2)"
    );
    let http_manifest = read("crates/companion-http/Cargo.toml");
    assert!(
        dependency_keys(&http_manifest, "dependencies").contains(&"httparse".to_string()),
        "soos-companion-http declares httparse"
    );
    // `httparse` is used by the moved module only.
    let httparse_sites: Vec<String> = remote_family_rust_files()
        .into_iter()
        .filter(|(_, content)| strip_comments(production_part(content)).contains("httparse::"))
        .map(|(rel, _)| rel)
        .collect();
    assert_eq!(
        httparse_sites,
        vec!["crates/companion-http/src/http.rs".to_string()],
        "httparse is called from the HTTP framing module only"
    );
    for (rel, manifest) in member_manifests() {
        if rel == "crates/companion-http/Cargo.toml" {
            continue;
        }
        for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
            assert!(
                !dependency_keys(&manifest, table).contains(&"httparse".to_string()),
                "{rel} [{table}] must not declare httparse (owned by soos-companion-http)"
            );
        }
    }
    // No application state crosses into the framing crate: only its own constants and
    // external crates are named, never a companion module.
    let http = strip_comments(production_part(&read("crates/companion-http/src/http.rs")));
    for forbidden in ["soos_remote", "tracing::", "zbus", "tokio::process"] {
        assert!(
            !http.contains(forbidden),
            "crates/companion-http/src/http.rs must not use {forbidden}"
        );
    }
}

#[test]
fn test_spl14_power_supply_owns_the_power_supply_reader() {
    // PR 4: `soos-power-supply` holds the reader; the companion only re-exports it.
    assert!(
        exists("crates/power-supply/src/battery.rs"),
        "crates/power-supply/src/battery.rs must exist"
    );
    assert!(
        !exists("crates/remote/src/battery.rs"),
        "crates/remote/src/battery.rs moved to soos-power-supply"
    );
    let remote_lib = strip_comments(&read("crates/remote/src/lib.rs"));
    assert!(
        remote_lib.contains("pub use soos_power_supply::battery;")
            && !remote_lib.contains("pub mod battery;"),
        "crates/remote/src/lib.rs re-exports the battery module (spec rule 2)"
    );
    assert!(
        !exists("crates/remote/tests/battery_tests.rs")
            && exists("crates/power-supply/tests/battery_tests.rs"),
        "battery_tests.rs moved with the reader (spec rule 4)"
    );

    // The reader uses Tokio for its timers and blocking pool only: no `process`, no network,
    // no `zbus`, no logging (it never logged; RBS-S1 pins that on the module).
    let manifest = read("crates/power-supply/Cargo.toml");
    let deps = dependency_keys(&manifest, "dependencies");
    for forbidden in ["zbus", "tracing", "httparse", "soos-protocol", "soos-ring"] {
        assert!(
            !deps.iter().any(|k| k == forbidden),
            "crates/power-supply [dependencies] must not name {forbidden}"
        );
    }

    // The test-only feature: declared, never default, gated module, and enabled only from
    // `[dev-dependencies]` tables (owner answer Q5).
    let features = toml_table(&manifest, "features");
    assert!(
        features.contains(&"default = []"),
        "soos-power-supply has no default feature: {features:?}"
    );
    assert!(
        features.contains(&"fake-sysfs = [\"dep:tempfile\"]"),
        "soos-power-supply declares `fake-sysfs = [\"dep:tempfile\"]`: {features:?}"
    );
    assert!(
        toml_table(&manifest, "dependencies")
            .contains(&"tempfile = { workspace = true, optional = true }"),
        "tempfile is an optional dependency, pulled in only by `fake-sysfs`"
    );
    let lib = read("crates/power-supply/src/lib.rs");
    assert!(
        lib.contains("#[cfg(feature = \"fake-sysfs\")]\npub mod fake_sysfs;"),
        "the fake sysfs doubles are compiled only under `fake-sysfs`"
    );
    for (rel, content) in member_manifests() {
        let mut table = String::new();
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                table = trimmed.to_string();
                continue;
            }
            if trimmed.starts_with('#') || !trimmed.contains("fake-sysfs") {
                continue;
            }
            assert!(
                table == "[dev-dependencies]"
                    || (rel == "crates/power-supply/Cargo.toml" && table == "[features]"),
                "{rel}: `fake-sysfs` may only be enabled from [dev-dependencies], found in {table}: {trimmed}"
            );
        }
    }
}
