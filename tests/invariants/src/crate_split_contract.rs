//! Split of `soos-remote` and `soos-daemon` (GitHub #671, split part; spec
//! AI/architect_spec_split_remote_daemon.md; ADRs 2026-12-10 "Split of `soos-remote` Into Domain
//! Crates" and "Split of `soos-daemon`: Admission Crate and Test-Binary Consolidation"; rows
//! SPL1-SPL4, SPL7, SPL11-SPL25).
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
    daemon_family_rust_files, exists, family_rust_files_under, presence_family_rust_files,
    production_part, read, remote_family_rust_files, strip_comments, toml_table, workspace_root,
    DAEMON_FAMILY_SRC_DIRS, PRESENCE_FAMILY_SRC_DIRS, REMOTE_FAMILY_SRC_DIRS,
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

/// The assessment of the three crates that `AGENTS.md` left "assessed after" the `remote` and
/// `daemon` splits (GitHub #671, spec `AI/architect_spec_crate_size_assessment.md`).
const ASSESSMENT_ADR: &str =
    "Crate Size Assessment of `soos-daemon`, `soos-gui` and `soos-admin-cli`";

#[test]
fn test_spl21_crate_size_assessment_is_recorded() {
    let decisions = read("AI/DECISIONS.md");
    let entry = adr_entry(&decisions, ASSESSMENT_ADR);
    assert!(
        entry.contains("Status: Accepted"),
        "ADR '{ASSESSMENT_ADR}' must be Accepted"
    );
    // One decision per crate, each with the figures it rests on and the trigger that reopens it.
    for (krate, marker) in [
        ("soos-daemon", "**`soos-daemon`**"),
        ("soos-gui", "**`soos-gui`**"),
        ("soos-admin-cli", "**`soos-admin-cli`**"),
    ] {
        let at = entry
            .find(marker)
            .unwrap_or_else(|| panic!("ADR '{ASSESSMENT_ADR}' must assess {krate} ({marker})"));
        let rest = &entry[at + marker.len()..];
        let end = rest.find("**`soos-").unwrap_or(rest.len());
        let part = &rest[..end];
        assert!(
            part.contains("*Decision*:"),
            "ADR '{ASSESSMENT_ADR}' must record a decision for {krate}"
        );
        assert!(
            part.contains("*Reopen when*:"),
            "ADR '{ASSESSMENT_ADR}' must record the trigger that reopens {krate}"
        );
        assert!(
            part.contains("lines of `src/`"),
            "ADR '{ASSESSMENT_ADR}' must give the `src/` line count of {krate}"
        );
    }
    let agents = read("AGENTS.md");
    let rule = squash(section(&agents, "Crate Granularity (MANDATORY)"));
    assert!(
        rule.contains(&format!("ADR 2026-12-12 \"{ASSESSMENT_ADR}\"")),
        "AGENTS.md 'Crate Granularity (MANDATORY)' must cite the assessment ADR"
    );
    assert!(
        !rule.contains("are assessed after them"),
        "AGENTS.md no longer leaves `gui` and `admin-cli` to be assessed later"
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
// SPL14); PR 4: `soos-power-supply` (SPL1-SPL4, SPL7, SPL14); PR 5: `soos-admission`, the first
// crate extracted from `soos-daemon` (SPL1-SPL4, SPL7, SPL15); PR 8: `soos-companion-state`
// (SPL1-SPL4, SPL13; it moves no constant, so SPL7 has nothing to add); PR 10:
// `soos-presence-core` (SPL1-SPL4, SPL7, SPL16, SPL17); the push extraction: `soos-push-core`
// (SPL1-SPL4, SPL7, SPL20); the owner credentials: `soos-companion-credentials` (SPL1-SPL4,
// SPL7, SPL22).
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
    /// The source directories of the family it was extracted from (rule 5).
    family: &'static [&'static str],
}

/// Every crate extracted so far, in the order of spec section 6.
const EXTRACTED: [Extracted; 12] = [
    Extracted {
        dir: "crates/web-crypto",
        package: "soos-web-crypto",
        doc: "Docs/WEB_CRYPTO_CRATE.md",
        soos_deps: &["soos-push-protocol"],
        family: &REMOTE_FAMILY_SRC_DIRS,
    },
    Extracted {
        dir: "crates/preview-jpeg",
        package: "soos-preview-jpeg",
        doc: "Docs/PREVIEW_JPEG_CRATE.md",
        soos_deps: &["soos-protocol"],
        family: &REMOTE_FAMILY_SRC_DIRS,
    },
    Extracted {
        dir: "crates/companion-http",
        package: "soos-companion-http",
        doc: "Docs/COMPANION_HTTP_CRATE.md",
        soos_deps: &[],
        family: &REMOTE_FAMILY_SRC_DIRS,
    },
    Extracted {
        dir: "crates/power-supply",
        package: "soos-power-supply",
        doc: "Docs/POWER_SUPPLY_CRATE.md",
        soos_deps: &[],
        family: &REMOTE_FAMILY_SRC_DIRS,
    },
    Extracted {
        dir: "crates/admission",
        package: "soos-admission",
        doc: "Docs/ADMISSION_CRATE.md",
        soos_deps: &["soos-policy", "soos-protocol"],
        family: &DAEMON_FAMILY_SRC_DIRS,
    },
    Extracted {
        dir: "crates/companion-state",
        package: "soos-companion-state",
        doc: "Docs/COMPANION_STATE_CRATE.md",
        soos_deps: &[],
        family: &REMOTE_FAMILY_SRC_DIRS,
    },
    // PR 9.
    Extracted {
        dir: "crates/password-alerts",
        package: "soos-password-alerts",
        doc: "Docs/PASSWORD_ALERTS_CRATE.md",
        soos_deps: &["soos-companion-state", "soos-web-crypto"],
        family: &REMOTE_FAMILY_SRC_DIRS,
    },
    // The push extraction (ADR 2026-12-12 "Extraction of `soos-push-core` From `soos-remote`").
    Extracted {
        dir: "crates/push-core",
        package: "soos-push-core",
        doc: "Docs/PUSH_CORE_CRATE.md",
        soos_deps: &[
            "soos-companion-state",
            "soos-password-alerts",
            "soos-push-protocol",
            "soos-web-crypto",
        ],
        family: &REMOTE_FAMILY_SRC_DIRS,
    },
    Extracted {
        dir: "crates/presence-core",
        package: "soos-presence-core",
        doc: "Docs/PRESENCE_CORE_CRATE.md",
        // `soos-admission` for the session records (spec section 4 graph) and `soos-policy`
        // for the `AttentionConfig` of `[presence] attention*` (added after the spec, GitHub
        // #686; ADR 2026-12-12 "Extraction of `soos-presence-core` From `soos-daemon`").
        soos_deps: &["soos-admission", "soos-policy"],
        family: &DAEMON_FAMILY_SRC_DIRS,
    },
    // The owner credentials (ADR 2026-12-17 "Extraction of `soos-companion-credentials` From
    // `soos-remote`").
    Extracted {
        dir: "crates/companion-credentials",
        package: "soos-companion-credentials",
        doc: "Docs/COMPANION_CREDENTIALS_CRATE.md",
        soos_deps: &["soos-companion-state", "soos-web-crypto"],
        family: &REMOTE_FAMILY_SRC_DIRS,
    },
    // The request identity (ADR 2026-12-19 "Extraction of `soos-companion-identity` From
    // `soos-remote`").
    Extracted {
        dir: "crates/companion-identity",
        package: "soos-companion-identity",
        doc: "Docs/COMPANION_IDENTITY_CRATE.md",
        soos_deps: &["soos-companion-credentials", "soos-web-crypto"],
        family: &REMOTE_FAMILY_SRC_DIRS,
    },
    // The audit lines (ADR 2026-12-19 "Pure Locate Types in `soos-locate-types` and Extraction
    // of `soos-companion-audit` From `soos-remote`"): the outcome of the locate line comes from
    // the I/O-free `soos-locate-types`, never from `soos-locate` (LOC-S1).
    Extracted {
        dir: "crates/companion-audit",
        package: "soos-companion-audit",
        doc: "Docs/COMPANION_AUDIT_CRATE.md",
        soos_deps: &[
            "soos-companion-credentials",
            "soos-companion-identity",
            "soos-intruder",
            "soos-locate-types",
        ],
        family: &REMOTE_FAMILY_SRC_DIRS,
    },
];

/// The presence modules moved from `crates/daemon/src/presence` to `crates/presence-core/src` by
/// PR 10 and its follow-up (`switch`); the daemon re-exports each one at its former path (spec
/// rule 2).
const PRESENCE_CORE_MODULES: [&str; 6] = [
    "account", "config", "display", "period", "switch", "tracker",
];

/// The presence suites moved from `crates/daemon/tests` to `crates/presence-core/tests/it` by
/// PR 10 and its follow-up (`presence_display_tests`, with `PresenceSwitch`) (spec rule 4; owner
/// answer Q4 migrates their clock seams to `PresenceError`).
const PRESENCE_CORE_MOVED_SUITES: [&str; 3] = [
    "presence_account_tests",
    "presence_display_tests",
    "presence_followups_pam_conf_tests",
];

/// The admission modules moved from `crates/daemon/src` to `crates/admission/src` by PR 5; the
/// daemon re-exports each one at its former path (spec rule 2).
const ADMISSION_MODULES: [&str; 8] = [
    "event_gate",
    "limits",
    "log_throttle",
    "peer_origin",
    "preview_peer",
    "session",
    "session_policy",
    "subordinate_ids",
];

/// The `soos-*` crates `soos-remote` may depend on in `[dependencies]`: the pre-split set plus
/// every crate extracted from it (spec section 4 graph).
const REMOTE_SOOS_DEPS: [&str; 16] = [
    "soos-protocol",
    "soos-push-protocol",
    "soos-ring",
    "soos-intruder",
    "soos-web-crypto",
    "soos-preview-jpeg",
    "soos-companion-http",
    "soos-power-supply",
    "soos-companion-state",
    "soos-password-alerts",
    "soos-push-core",
    "soos-companion-credentials",
    "soos-companion-identity",
    "soos-companion-audit",
    // GitHub #679: locate the PC on request (ADR 2026-12-12 "Locate the PC on Request From the
    // Phone: a Narrow Exception to the No-Location Rule").
    "soos-locate",
    // GitHub #921: the lock and unlock history (ADR 2026-12-26 "History of Locks and Unlocks in
    // Memory"). A new crate, not an extracted one.
    "soos-activity",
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

/// The moved constants of PR 9, each defined once in `crates/password-alerts/src/lib.rs`: the
/// journal parsing bounds and the correlation and alert history bounds the moved code reads
/// (ADR 2026-12-12 "Extraction of `soos-password-alerts` From `soos-remote`").
const PASSWORD_ALERTS_CONSTANTS: [&str; 20] = [
    "MAX_JOURNAL_LINE_BYTES",
    "MAX_MESSAGE_BYTES",
    "MAX_FIELD_BYTES",
    "MAX_CURSOR_LEN",
    "JOURNAL_READ_CHUNK_BYTES",
    "HISTORY_REBUILD_WINDOW_S",
    "PAIR_WINDOW_US",
    "ANCHOR_WINDOW_US",
    "MAX_PENDING_CHECKS",
    "MAX_RECENT_FAILURES",
    "MAX_ALERT_HISTORY",
    "MAX_ACKNOWLEDGED_ALERTS",
    "ACKNOWLEDGED_ALERTS_RETENTION_S",
    "ALERT_COALESCE_WINDOW_US",
    "MAX_ALERTS_ACK_FILE_BYTES",
    "ALERTS_EPOCH_HEX_LEN",
    "PUSH_MAX_ATTEMPT_AGE_MS",
    // The lock-screen resolution bounds (ADR 2026-12-12 "Offline History and Lock-Screen
    // Resolution Join the Tokio-Free Crates").
    "MAX_LOCK_SCREEN_PROGRAMS",
    "MAX_CANONICAL_HISTORY",
    "MAX_TRUSTED_LOCK_SCREEN_EXES",
];

/// The moved constants of the push extraction, each defined once in
/// `crates/push-core/src/lib.rs`: the store and scheduler bounds the moved code reads (ADR
/// 2026-12-12 "Extraction of `soos-push-core` From `soos-remote`").
const PUSH_CORE_CONSTANTS: [&str; 9] = [
    "MAX_PUSH_SUBSCRIPTIONS",
    "MAX_PUSH_STORE_BYTES",
    "PUSH_COALESCE_MS",
    "PUSH_MIN_INTERVAL_MS",
    "PUSH_MAX_PER_HOUR",
    // The offline history bounds (ADR 2026-12-12 "Offline History and Lock-Screen Resolution
    // Join the Tokio-Free Crates").
    "MAX_NETWORK_STORE_BYTES",
    "MAX_OFFLINE_INTERVALS",
    "OFFLINE_MIN_INTERVAL_MS",
    "OFFLINE_UNMONITORED_RELEASE_TICKS",
];

/// The moved constants of the owner-credentials extraction, each defined once in
/// `crates/companion-credentials/src/lib.rs`: the passkey store, web-session, enrolment-code,
/// store-lock and passkey baseline bounds the moved code reads (ADR 2026-12-17 "Extraction of
/// `soos-companion-credentials` From `soos-remote`").
const COMPANION_CREDENTIALS_CONSTANTS: [&str; 16] = [
    "MAX_PASSKEYS",
    "MAX_CREDENTIAL_STORE_BYTES",
    "MAX_WEB_SESSIONS",
    "WEB_SESSION_IDLE_MS",
    "WEB_SESSION_EVICT_IDLE_MS",
    "WEB_SESSION_ABSOLUTE_MS",
    "SESSION_TOKEN_BYTES",
    "SESSION_COOKIE_NAME",
    "SESSION_COOKIE_ATTRIBUTES",
    "ENROLL_CODE_LEN",
    "ENROLL_CODE_ALPHABET",
    "ENROLL_CODE_TTL_S",
    "ENROLL_CODE_FILE_NAME",
    "MAX_ENROLL_CODE_FILE_BYTES",
    "STORE_LOCK_TIMEOUT_MS",
    "MAX_PASSKEY_BASELINE_BYTES",
];

/// The moved constants of the request-identity extraction, each defined once in
/// `crates/companion-identity/src/lib.rs`: the host, identity and Funnel header bounds and names,
/// the `allowed_logins` bound and the challenge store bounds the moved code reads (ADR
/// 2026-12-19 "Extraction of `soos-companion-identity` From `soos-remote`").
const COMPANION_IDENTITY_CONSTANTS: [&str; 20] = [
    "MAX_ALLOWED_LOGINS",
    "MAX_LOGIN_LEN",
    "MAX_HOST_LEN",
    "TS_NET_SUFFIX",
    "IDENTITY_HEADER",
    "FORWARDED_HOST_HEADER",
    "FORWARDED_PROTO_HEADER",
    "FORWARDED_PROTO_HTTPS",
    "FUNNEL_HEADER",
    "FUNNEL_HEADER_VALUE",
    "FORWARDED_FOR_HEADER",
    "MAX_PENDING_ANONYMOUS_LOGIN_CHALLENGES",
    "MAX_LOGIN_CHALLENGES_PER_HINT",
    "CHALLENGE_TTL_MS",
    "MAX_PENDING_CHALLENGES",
    "MAX_PENDING_TAILNET_CHALLENGES",
    "MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES",
    "MAX_PENDING_FUNNEL_CAMERA_CHALLENGES",
    "MAX_PENDING_FUNNEL_RING_CHALLENGES",
    "MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES",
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
    // PR 5: the daemon depends on `soos-admission`, and nothing else does except
    // `soos-presence-core` (PR 10), which the daemon also depends on and nothing else does (spec
    // section 4 graph: `soos-daemon -> soos-presence-core -> soos-admission`).
    let daemon = read("crates/daemon/Cargo.toml");
    for (dependency, dependents) in [
        (
            "soos-admission",
            &[
                "crates/daemon/Cargo.toml",
                "crates/admission/Cargo.toml",
                "crates/presence-core/Cargo.toml",
            ][..],
        ),
        (
            "soos-presence-core",
            &[
                "crates/daemon/Cargo.toml",
                "crates/presence-core/Cargo.toml",
            ][..],
        ),
    ] {
        assert!(
            dependency_keys(&daemon, "dependencies").contains(&dependency.to_string()),
            "crates/daemon [dependencies] must name {dependency}"
        );
        for (rel, manifest) in member_manifests() {
            if dependents.contains(&rel.as_str()) {
                continue;
            }
            for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
                assert!(
                    !dependency_keys(&manifest, table).contains(&dependency.to_string()),
                    "{rel} [{table}] must not depend on {dependency} (only soos-daemon does)"
                );
            }
        }
    }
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
            crate_.family.contains(&src.as_str()),
            "the family source directories of {} must include {src}",
            crate_.package
        );
    }
    let daemon_family = daemon_family_rust_files();
    for moved in [
        "crates/admission/src/limits.rs",
        "crates/admission/src/session_policy.rs",
        "crates/presence-core/src/account.rs",
        "crates/daemon/src/dispatcher.rs",
    ] {
        assert!(
            daemon_family.iter().any(|(rel, _)| rel == moved),
            "the daemon family scan reads {moved}"
        );
    }
    let family = remote_family_rust_files();
    for moved in [
        "crates/web-crypto/src/webauthn.rs",
        "crates/preview-jpeg/src/camera_jpeg.rs",
        "crates/companion-http/src/http.rs",
        "crates/power-supply/src/battery.rs",
        "crates/companion-state/src/state_file.rs",
        "crates/password-alerts/src/journal.rs",
        "crates/password-alerts/src/alerts.rs",
        "crates/push-core/src/push.rs",
        "crates/push-core/src/offline.rs",
        "crates/companion-credentials/src/credentials.rs",
        "crates/companion-identity/src/challenge.rs",
        "crates/companion-audit/src/audit.rs",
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

    // Every invariant module that scans `crates/daemon/src` as a directory also scans every
    // crate extracted from the daemon (through `DAEMON_FAMILY_SRC_DIRS`,
    // `daemon_family_rust_files()` or an explicit `crates/admission/src` entry).
    let mut uncovered = Vec::new();
    for (rel, content) in crate::remote_companion_contract::rust_files("tests/invariants/src") {
        if rel == "tests/invariants/src/crate_split_contract.rs"
            || rel == "tests/invariants/src/remote_companion_contract.rs"
        {
            continue; // the family itself is defined (and named as literals) there
        }
        let code = strip_comments(&content);
        let scans_daemon_src = code.contains("\"crates/daemon/src\"");
        let covers_family = code.contains("DAEMON_FAMILY_SRC_DIRS")
            || code.contains("daemon_family_rust_files()")
            || (code.contains("\"crates/admission/src\"")
                && code.contains("\"crates/presence-core/src\""));
        if scans_daemon_src && !covers_family {
            uncovered.push(rel.clone());
        }
        // PR 10: a scan of the presence directory also reads the presence state moved to
        // `soos-presence-core`.
        let scans_presence_dir = code.contains("rust_files(\"crates/daemon/src/presence\")")
            || code.contains("read_dir(\"crates/daemon/src/presence\")");
        if scans_presence_dir {
            uncovered.push(format!("{rel} (presence directory)"));
        }
    }
    assert!(
        uncovered.is_empty(),
        "directory scans of crates/daemon/src (resp. crates/daemon/src/presence) must cover the \
         daemon family (resp. presence_family_rust_files()): {uncovered:?}"
    );
    let presence_family = presence_family_rust_files();
    for moved in [
        "crates/daemon/src/presence/worker.rs",
        "crates/presence-core/src/account.rs",
    ] {
        assert!(
            presence_family.iter().any(|(rel, _)| rel == moved),
            "the presence family scan reads {moved}"
        );
    }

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
    write(
        "crates/companion-state/src/planted.rs",
        "pub fn planted() { let _ = rand::thread_rng(); }\n",
    );
    write(
        "crates/password-alerts/src/planted.rs",
        "pub fn planted() { let _ = rand::thread_rng(); }\n",
    );
    write(
        "crates/push-core/src/planted.rs",
        "pub fn planted() { let _ = rand::thread_rng(); }\n",
    );
    write(
        "crates/companion-credentials/src/planted.rs",
        "pub fn planted() { let _ = rand::thread_rng(); }\n",
    );
    write(
        "crates/companion-identity/src/planted.rs",
        "pub fn planted() { let _ = rand::thread_rng(); }\n",
    );
    write(
        "crates/companion-audit/src/planted.rs",
        "pub fn planted() { let _ = rand::thread_rng(); }\n",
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
            "crates/companion-audit/src/planted.rs",
            "crates/companion-credentials/src/planted.rs",
            "crates/companion-identity/src/planted.rs",
            "crates/companion-state/src/planted.rs",
            "crates/password-alerts/src/planted.rs",
            "crates/power-supply/src/planted.rs",
            "crates/preview-jpeg/src/planted.rs",
            "crates/push-core/src/planted.rs",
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

    // The same fixture for the daemon family (PR 5).
    let fixture = std::env::temp_dir().join(format!(
        "soos-spl4-daemon-fixture-{}-{}",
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
    write("crates/daemon/src/lib.rs", "pub mod clean;\n");
    write("crates/daemon/src/clean.rs", "pub fn clean() {}\n");
    write(
        "crates/admission/src/planted.rs",
        "pub fn planted() { let _ = rand::thread_rng(); }\n",
    );
    write(
        "crates/presence-core/src/planted.rs",
        "pub fn planted() { let _ = rand::thread_rng(); }\n",
    );
    let files = family_rust_files_under(&fixture, &DAEMON_FAMILY_SRC_DIRS);
    let presence_files = family_rust_files_under(&fixture, &PRESENCE_FAMILY_SRC_DIRS);
    let _ = std::fs::remove_dir_all(&fixture);
    let caught: Vec<&str> = files
        .iter()
        .filter(|(_, code)| code.contains("thread_rng"))
        .map(|(rel, _)| rel.as_str())
        .collect();
    assert_eq!(
        caught,
        vec![
            "crates/admission/src/planted.rs",
            "crates/presence-core/src/planted.rs"
        ],
        "a forbidden pattern planted in a crate extracted from the daemon must be caught"
    );
    assert!(
        presence_files
            .iter()
            .any(|(rel, code)| rel == "crates/presence-core/src/planted.rs"
                && code.contains("thread_rng")),
        "a forbidden pattern planted in soos-presence-core must be caught by the presence scan"
    );
    assert!(
        files
            .iter()
            .any(|(rel, _)| rel == "crates/daemon/src/clean.rs"),
        "the daemon family scan still reads the daemon itself"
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
        (
            "crates/password-alerts",
            "soos_password_alerts",
            &PASSWORD_ALERTS_CONSTANTS[..],
        ),
        (
            "crates/push-core",
            "soos_push_core",
            &PUSH_CORE_CONSTANTS[..],
        ),
        (
            "crates/companion-credentials",
            "soos_companion_credentials",
            &COMPANION_CREDENTIALS_CONSTANTS[..],
        ),
        (
            "crates/companion-identity",
            "soos_companion_identity",
            &COMPANION_IDENTITY_CONSTANTS[..],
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

    // PR 5: the daemon kept its constants in their modules (its `lib.rs` held none), so they
    // moved verbatim with those modules; each is defined exactly once in the daemon family,
    // in `crates/admission/src`, and the daemon only reaches it through the re-exported module.
    let family = daemon_family_rust_files();
    let mut admission_constants = Vec::new();
    for (rel, content) in &family {
        if !rel.starts_with("crates/admission/src/") {
            continue;
        }
        for line in strip_comments(production_part(content)).lines() {
            if let Some(rest) = line.trim_start().strip_prefix("pub const ") {
                if rest.starts_with("fn ") {
                    continue; // a `const fn`, not a constant
                }
                let name = rest.split(':').next().unwrap_or("").trim().to_string();
                admission_constants.push((name, rel.clone()));
            }
        }
    }
    for must in [
        "DEFAULT_PROC_ROOT",
        "DEFAULT_SUBUID_PATH",
        "ROOT_CONNECTIONS_PER_INVOKER",
    ] {
        assert!(
            admission_constants.iter().any(|(name, _)| name == must),
            "{must} is defined in crates/admission/src"
        );
    }
    // PR 10: the presence constants of `presence/mod.rs` moved to `crates/presence-core/src/lib.rs`
    // (spec section 4); the other presence constants moved with their modules. Each is defined
    // exactly once in the daemon family, and `presence/mod.rs` only re-exports.
    for line in strip_comments(production_part(&read("crates/presence-core/src/lib.rs"))).lines() {
        if let Some(rest) = line.trim_start().strip_prefix("pub const ") {
            if rest.starts_with("fn ") {
                continue;
            }
            let name = rest.split(':').next().unwrap_or("").trim().to_string();
            admission_constants.push((name, "crates/presence-core/src/lib.rs".to_string()));
        }
    }
    for must in [
        "SYSTEM_BUS_ADDRESS",
        "PRESENCE_WAKE_SETTLE_MS",
        "MAX_TALLY_BYTES",
        "DEFAULT_KILL_SWITCH_DIR",
    ] {
        assert!(
            admission_constants
                .iter()
                .any(|(name, owner)| name == must && owner == "crates/presence-core/src/lib.rs"),
            "{must} is defined in crates/presence-core/src/lib.rs"
        );
    }
    let presence_mod = strip_comments(&read("crates/daemon/src/presence/mod.rs"));
    assert!(
        !presence_mod.contains("pub const "),
        "crates/daemon/src/presence/mod.rs defines no constant: it re-exports soos-presence-core"
    );
    for (name, owner) in &admission_constants {
        let definition = format!("const {name}:");
        let sites: Vec<&str> = family
            .iter()
            .filter(|(_, content)| strip_comments(content).contains(&definition))
            .map(|(rel, _)| rel.as_str())
            .collect();
        assert_eq!(
            sites,
            vec![owner.as_str()],
            "{name} is defined exactly once in the daemon family ({owner})"
        );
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

/// The closed public API of `soos-companion-state` (owner answer Q3 of GitHub #671, SPL13): the
/// owner-checked state-file primitives of `credentials.rs`, the I/O part of its store error and
/// the change stamp they return, plus the two seam aliases. Nothing else may be `pub`.
const COMPANION_STATE_API: [&str; 10] = [
    "BoxFuture",
    "FileStamp",
    "StateFileError",
    "StoreLock",
    "UnixClock",
    "check_parent_dir",
    "read_owned_file",
    "read_owned_file_with_capacity",
    "try_lock_file",
    "write_atomic",
];

/// Every name a source file makes `pub` (items, re-exports, fields and methods alike); a
/// restricted visibility (`pub(crate)`, `pub(super)`, `pub(in …)`) is not public API.
fn public_names(code: &str) -> Vec<String> {
    let ident = |text: &str| -> String {
        text.trim()
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect()
    };
    let mut names = Vec::new();
    let mut rest = code;
    while let Some(at) = rest.find("pub ") {
        let boundary = at == 0
            || !rest[..at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        let after = &rest[at + 4..];
        rest = after;
        if !boundary {
            continue;
        }
        if let Some(body) = after.strip_prefix("use ") {
            let end = body.find(';').expect("a `pub use` ends with `;`");
            let path = &body[..end];
            assert!(!path.contains('*'), "no glob re-export: pub use {path}");
            let leaves: Vec<&str> = match (path.find('{'), path.rfind('}')) {
                (Some(open), Some(close)) => path[open + 1..close].split(',').collect(),
                _ => vec![path],
            };
            for leaf in leaves {
                let leaf = leaf.trim();
                if leaf.is_empty() {
                    continue;
                }
                let name = leaf
                    .rsplit(" as ")
                    .next()
                    .unwrap_or(leaf)
                    .rsplit("::")
                    .next()
                    .unwrap_or(leaf);
                names.push(ident(name));
            }
            continue;
        }
        let mut item = after.trim_start();
        for keyword in [
            "const ", "async ", "unsafe ", "extern ", "fn ", "struct ", "enum ", "type ",
            "static ", "trait ", "mod ", "union ", "mut ",
        ] {
            while let Some(stripped) = item.strip_prefix(keyword) {
                item = stripped.trim_start();
            }
        }
        names.push(ident(item));
    }
    names
}

#[test]
fn test_spl13_public_names_parser() {
    let names = public_names(
        "pub use a::{b, c::D, e as F};\npub(crate) fn hidden() {}\npub const fn g() {}\n\
         pub struct H(u8);\npub type I<'a> = &'a u8;\nfn republic() {}\npub mod j;\n",
    );
    assert_eq!(names, vec!["b", "D", "F", "g", "H", "I", "j"]);
}

#[test]
fn test_spl13_companion_state_api_is_closed() {
    // The crate exports exactly the allow-list, every name once, and no module of its own.
    let sources = crate::remote_companion_contract::rust_files("crates/companion-state/src");
    assert!(
        sources
            .iter()
            .any(|(rel, _)| rel == "crates/companion-state/src/state_file.rs"),
        "crates/companion-state/src/state_file.rs must exist"
    );
    let mut exported = Vec::new();
    for (rel, content) in &sources {
        let code = strip_comments(production_part(content));
        assert!(
            !code.contains("pub mod "),
            "{rel}: soos-companion-state exposes no module (closed API, SPL13)"
        );
        for forbidden in [
            "tracing",
            "tokio",
            "zbus",
            "soos_remote",
            "soos_web_crypto",
            "std::process",
            "create_dir",
        ] {
            assert!(
                !code.contains(forbidden),
                "{rel} must not use {forbidden} (no logging, runtime, bus, spawn or mkdir)"
            );
        }
        exported.extend(public_names(&code));
    }
    exported.sort();
    exported.dedup();
    let mut expected: Vec<String> = COMPANION_STATE_API.iter().map(|s| s.to_string()).collect();
    expected.sort();
    assert_eq!(
        exported, expected,
        "soos-companion-state exports exactly the allow-listed items (SPL13)"
    );
    let lib = strip_comments(&read("crates/companion-state/src/lib.rs"));
    let mut from_root = public_names(&lib);
    from_root.sort();
    assert_eq!(
        from_root, expected,
        "every allow-listed item is reachable from the crate root (SPL13)"
    );

    // Its only dependencies are the ones of the spec section 4 table.
    let manifest = read("crates/companion-state/Cargo.toml");
    let mut deps = dependency_keys(&manifest, "dependencies");
    deps.sort();
    assert_eq!(
        deps,
        vec!["nix".to_string(), "thiserror".to_string()],
        "soos-companion-state [dependencies] are exactly nix and thiserror"
    );
    for table in ["features", "dev-dependencies", "build-dependencies"] {
        assert!(
            toml_table(&manifest, table).is_empty(),
            "soos-companion-state has no [{table}]"
        );
    }

    // Single source: the companion no longer defines a moved item; it re-exports the public
    // ones at their former paths (spec rule 2) and maps the I/O error variant for variant.
    for (rel, content) in remote_family_rust_files() {
        if rel.starts_with("crates/companion-state/") {
            continue;
        }
        let code = strip_comments(&content);
        for definition in [
            "fn read_owned_file(",
            "fn read_owned_file_with_capacity(",
            "fn check_parent_dir(",
            "fn write_atomic(",
            "fn try_lock_file(",
            "struct StoreLock",
            "struct FileStamp",
            "type UnixClock",
            "type BoxFuture",
        ] {
            assert!(
                !code.contains(definition),
                "{rel} must not define `{definition}` again (single source: soos-companion-state)"
            );
        }
    }
    for (rel, reexport) in [
        // `credentials.rs` moved verbatim to `soos-companion-credentials` (ADR 2026-12-17
        // "Extraction of `soos-companion-credentials` From `soos-remote`"; path migration only).
        (
            "crates/companion-credentials/src/credentials.rs",
            "pub use soos_companion_state::{FileStamp, StoreLock};",
        ),
        (
            "crates/remote/src/server.rs",
            "pub use soos_companion_state::UnixClock;",
        ),
        (
            "crates/remote/src/journal.rs",
            "pub use soos_companion_state::BoxFuture;",
        ),
    ] {
        assert!(
            strip_comments(&read(rel)).contains(reexport),
            "{rel} keeps the former public path: {reexport}"
        );
    }
    let credentials = strip_comments(&read("crates/companion-credentials/src/credentials.rs"));
    let mapping = credentials
        .find("impl From<StateFileError> for StoreError")
        .map(|at| &credentials[at..])
        .expect("credentials.rs maps StateFileError onto StoreError");
    for arm in [
        "StateFileError::Io => Self::Io,",
        "StateFileError::Insecure => Self::Insecure,",
        "StateFileError::TooLarge => Self::TooLarge,",
    ] {
        assert!(
            mapping.contains(arm),
            "StoreError keeps its variants and messages: {arm}"
        );
    }

    // Only the companion, `soos-password-alerts` (PR 9), `soos-push-core` (the push
    // extraction), `soos-lock-eyes` (GitHub #840, owner-authorized migration of 2026-12-14:
    // the atomic write of the lock-screen eyes setting) and `soos-companion-credentials` (the
    // owner-credentials extraction: the stores that already used it moved there) depend on it
    // (spec section 4 graph), and `soos-gui-onboarding` (GitHub #920.6: the app writes the settings
    // of the person with the lock and the folder check of the companion).
    for (rel, manifest) in member_manifests() {
        if rel == "crates/remote/Cargo.toml"
            || rel == "crates/companion-state/Cargo.toml"
            || rel == "crates/password-alerts/Cargo.toml"
            || rel == "crates/push-core/Cargo.toml"
            || rel == "crates/lock-eyes/Cargo.toml"
            || rel == "crates/companion-credentials/Cargo.toml"
            || rel == "crates/gui-onboarding/Cargo.toml"
        {
            continue;
        }
        for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
            assert!(
                !dependency_keys(&manifest, table).contains(&"soos-companion-state".to_string()),
                "{rel} [{table}] must not depend on soos-companion-state (only soos-remote, \
                 soos-password-alerts, soos-push-core, soos-lock-eyes, \
                 soos-companion-credentials and soos-gui-onboarding do)"
            );
        }
    }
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

/// The closed top-level API of `soos-password-alerts` (GitHub #671 PR 9, SPL14): per module, the
/// items that lived in `crates/remote/src/journal.rs` and `alerts.rs` and moved, plus
/// `probe_line_is_root`, the probe-line check the companion's `journalctl` adapter calls.
const PASSWORD_ALERTS_JOURNAL_API: [&str; 30] = [
    "AccountClass",
    "BoundedLineReader",
    "BoxFuture",
    "EXE_DELETED_SUFFIX",
    "EntryError",
    "FOREIGN_UID_AUTH_PROGRAMS",
    "FollowStart",
    "HelperSide",
    "JournalCursor",
    "JournalEntry",
    "JournalError",
    "JournalLines",
    "JournalSource",
    "LOCK_SCREEN_SERVICES",
    "LOGIN_SERVICES",
    "LineRead",
    "OwnerLogin",
    "SETUID_AUTH_PROGRAMS",
    "SUDO_SERVICES",
    "Signal",
    "SourceClass",
    "TrustContext",
    "UNIX_CHKPWD_PATHS",
    "classify_entry",
    "exe_for_comparison",
    "follow_args",
    "parse_entry",
    "probe_args",
    "probe_line_is_root",
    "scoped_follow_args",
];

/// See [`PASSWORD_ALERTS_JOURNAL_API`]: the moved items of `alerts.rs`, plus the Web Push
/// trigger rule and the lock-screen resolution that joined them (ADR 2026-12-12 "Offline History
/// and Lock-Screen Resolution Join the Tokio-Free Crates"; `reresolve_with_coverage` was private
/// to the companion's `alerts.rs` and is now the follower's entry point).
const PASSWORD_ALERTS_HISTORY_API: [&str; 23] = [
    "AckFileError",
    "AlertBook",
    "AlertRecord",
    "AlertSettings",
    "AlertsEpoch",
    "AlertsState",
    "AlertsView",
    "Attempt",
    "AttemptKind",
    "BookError",
    "Correlator",
    "LockScreenCoverage",
    "Recorded",
    "UnavailableReason",
    "read_ack_file",
    "write_ack_file",
    "is_live",
    "is_pushable",
    "LockScreenHistory",
    "resolve_lock_screen_programs",
    "reresolve_lock_screen_programs",
    "reresolve_with_coverage",
    "lock_screen_coverage",
];

/// The names made `pub` by the top-level items of a source file (lines starting with `pub `
/// at column 0: items and re-exports, not fields or methods).
fn top_level_public_names(code: &str) -> Vec<String> {
    // A multi-line `pub use … {` re-export continues on indented lines up to `};`.
    let mut text = String::new();
    let mut in_use = false;
    for line in code.lines() {
        if in_use || line.starts_with("pub use ") {
            in_use = !line.contains(';');
            text.push_str(line);
            text.push('\n');
        } else if line.starts_with("pub ") {
            // Only the item header matters: cut at the first `(`, `<`, `{`, `:` or `=`.
            let head: String = line
                .chars()
                .take_while(|c| !matches!(c, '(' | '<' | '{' | ':' | '=' | ';'))
                .collect();
            text.push_str(head.trim_end());
            text.push_str(" {}\n");
        }
    }
    public_names(&text)
}

#[test]
fn test_spl14_top_level_public_names_parser() {
    let names = top_level_public_names(
        "pub use a::B;\npub use c::{\n    d, E,\n};\npub struct F(u8);\npub struct G<R: Read> {\n    \
         pub field: u8,\n}\nimpl G {\n    pub fn method(&self) {}\n}\npub const H: usize = 1;\n\
         pub(crate) fn hidden() {}\npub trait I: Send {}\npub fn j() -> u8 {\n    0\n}\n",
    );
    assert_eq!(names, vec!["B", "d", "E", "F", "G", "H", "I", "j"]);
}

#[test]
fn test_spl14_password_alerts_owns_the_journal_parser_and_alert_history() {
    // PR 9: the parser and the alert history moved; the companion keeps the `journalctl`
    // adapter and the alerts runtime in modules of the same names, which re-export every moved
    // public item at its former path (spec rule 2).
    for (module, api) in [
        ("journal", &PASSWORD_ALERTS_JOURNAL_API[..]),
        ("alerts", &PASSWORD_ALERTS_HISTORY_API[..]),
    ] {
        let moved = format!("crates/password-alerts/src/{module}.rs");
        assert!(exists(&moved), "{moved} must exist");
        let code = strip_comments(production_part(&read(&moved)));
        let mut exported = top_level_public_names(&code);
        exported.sort();
        let mut expected: Vec<String> = api.iter().map(|s| s.to_string()).collect();
        expected.sort();
        assert_eq!(
            exported, expected,
            "{moved} exports exactly its allow-listed top-level items (SPL14)"
        );
        let facade_rel = format!("crates/remote/src/{module}.rs");
        let facade = strip_comments(&read(&facade_rel));
        let opener = format!("pub use soos_password_alerts::{module}::{{");
        let at = facade
            .find(&opener)
            .unwrap_or_else(|| panic!("{facade_rel} re-exports soos_password_alerts::{module}"));
        let end = at + facade[at..].find("};").expect("closed re-export");
        let reexported: Vec<&str> = facade[at + opener.len()..end]
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .filter(|token| !token.is_empty())
            .collect();
        for name in api {
            // `probe_line_is_root` is new API used privately by the adapter, and
            // `reresolve_with_coverage` by the follower (both were private); `BoxFuture` keeps
            // its own re-export from `soos-companion-state` (SPL13).
            if *name == "probe_line_is_root"
                || *name == "reresolve_with_coverage"
                || *name == "BoxFuture"
            {
                continue;
            }
            assert!(
                reexported.contains(name),
                "{facade_rel} keeps the former public path of {name} (spec rule 2)"
            );
        }
    }
    let lib = strip_comments(&read("crates/password-alerts/src/lib.rs"));
    let mut modules: Vec<&str> = lib
        .lines()
        .filter_map(|line| line.strip_prefix("pub mod "))
        .collect();
    modules.sort_unstable();
    assert_eq!(
        modules,
        vec!["alerts;", "journal;"],
        "soos-password-alerts exposes exactly its two modules"
    );

    // Single source: no other file of the family defines a moved item again.
    for (rel, content) in remote_family_rust_files() {
        if rel.starts_with("crates/password-alerts/") {
            continue;
        }
        let code = strip_comments(&content);
        for definition in [
            "fn parse_entry(",
            "fn classify_entry(",
            "fn exe_for_comparison(",
            "fn probe_args(",
            "fn follow_args(",
            "fn scoped_follow_args(",
            "fn probe_line_is_root(",
            "fn read_fields(",
            "struct JournalEntry",
            "struct JournalCursor",
            "struct OwnerLogin",
            "struct TrustContext",
            "struct BoundedLineReader",
            "trait JournalSource",
            "trait JournalLines",
            "enum LineRead",
            "enum JournalError",
            "struct Correlator",
            "struct AlertBook",
            "struct AlertsEpoch",
            "struct AlertRecord",
            "struct AlertsView",
            "struct AlertSettings",
            "fn read_ack_file(",
            "fn write_ack_file(",
            "fn is_live(at_us",
            "fn is_pushable(",
            "fn canonical_program(",
            "fn resolve_lock_screen_programs(",
            "fn reresolve_lock_screen_programs(",
            "fn reresolve_with_coverage(",
            "fn lock_screen_coverage(",
            "struct LockScreenHistory",
        ] {
            assert!(
                !code.contains(definition),
                "{rel} must not define `{definition}` again (single source: soos-password-alerts)"
            );
        }
    }

    // The crate never logs, spawns, opens a socket or talks to the bus; tokio is used for the
    // line reader's `AsyncRead` only; the web cryptography crate for its CSPRNG seam only.
    for (rel, content) in crate::remote_companion_contract::rust_files("crates/password-alerts/src")
    {
        let code = strip_comments(production_part(&content));
        for forbidden in [
            "tracing",
            "tokio::process",
            "std::process",
            "Command::new(",
            "zbus",
            "soos_remote",
            "UnixStream",
            "UnixListener",
            "tokio::spawn",
            "tokio::net",
            "webauthn",
            "webpush",
        ] {
            assert!(
                !code.contains(forbidden),
                "{rel} must not use {forbidden} (no logging, spawn, socket, bus or Web crypto)"
            );
        }
        for line in code.lines().filter(|l| l.contains("soos_web_crypto")) {
            assert!(
                line.trim() == "use soos_web_crypto::{system_random, RandomError, RandomSource};",
                "{rel}: soos-web-crypto is used for its CSPRNG seam only: {line}"
            );
        }
        for line in code.lines().filter(|l| l.contains("tokio::")) {
            assert!(
                line.contains("tokio::io::"),
                "{rel}: tokio is used for the line reader's AsyncRead only: {line}"
            );
        }
    }

    // Its dependencies are the ones of the spec section 4 table (plus the serde, zeroize and
    // thiserror the moved code already used), without a feature, dev or build table.
    let manifest = read("crates/password-alerts/Cargo.toml");
    let mut deps = dependency_keys(&manifest, "dependencies");
    deps.sort();
    assert_eq!(
        deps,
        vec![
            "nix",
            "serde",
            "serde_json",
            "soos-companion-state",
            "soos-web-crypto",
            "thiserror",
            "tokio",
            "zeroize",
        ],
        "soos-password-alerts [dependencies]"
    );
    assert!(
        toml_table(&manifest, "dependencies").contains(&"tokio = { workspace = true }"),
        "soos-password-alerts takes tokio from the workspace without extra features"
    );
    for table in ["features", "dev-dependencies", "build-dependencies"] {
        assert!(
            toml_table(&manifest, table).is_empty(),
            "soos-password-alerts has no [{table}]"
        );
    }

    // Only the companion and `soos-push-core` (the attempt enums of the alert summary) depend
    // on it (spec section 4 graph).
    for (rel, manifest) in member_manifests() {
        if rel == "crates/remote/Cargo.toml"
            || rel == "crates/password-alerts/Cargo.toml"
            || rel == "crates/push-core/Cargo.toml"
        {
            continue;
        }
        for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
            assert!(
                !dependency_keys(&manifest, table).contains(&"soos-password-alerts".to_string()),
                "{rel} [{table}] must not depend on soos-password-alerts (only soos-remote and \
                 soos-push-core do)"
            );
        }
    }
}

/// The closed top-level API of `soos-push-core` (GitHub #671, SPL20): the items of
/// `crates/remote/src/push.rs` that moved, plus `config::PushPreviews` and the three route-body
/// schemas of the subscribe and unsubscribe routes.
const PUSH_CORE_PUSH_API: [&str; 45] = [
    "ActivityNotice",
    "AlarmNotice",
    "DueMessage",
    "LastDelivery",
    "PushDeviceView",
    "PushPreviews",
    "PushScheduler",
    "PushService",
    "PushSettings",
    "PushSocketCandidate",
    "PushState",
    "PushStore",
    "PushStoreError",
    "PushStoreFile",
    "PushSubscription",
    "PushSummary",
    "PushTransport",
    "PushUnavailableReason",
    "PushView",
    "RenewResult",
    "SecretText",
    "SenderState",
    "SubscribeBody",
    "SubscribeKeys",
    "TransportError",
    "UnsubscribeBody",
    "UpsertResult",
    "activity_payload",
    "activity_payload_with",
    "alert_payload",
    "back_online_payload",
    "push_socket_candidates",
    "subscription_line",
    "test_payload",
    "utc_minute_label",
    // GitHub #568 follow-ups (ADR 2026-12-12 "Web Push Sequence Numbers and Authenticated
    // Delivery Receipts"): the sequence numbers, the receipt tags, the stamped payloads and
    // the receipt view.
    "PushStamp",
    "ReceiptKey",
    "next_sequence",
    "receipt_matches",
    "receipt_tag",
    "PushReceiptView",
    "activity_payload_stamped",
    "alert_payload_stamped",
    "back_online_payload_stamped",
    "test_payload_stamped",
];

/// See [`PUSH_CORE_PUSH_API`]: the back-online notice part of `crates/remote/src/offline.rs`,
/// plus the reading classifier, the run marker, the tracker, the store and the view types that
/// joined it (ADR 2026-12-12 "Offline History and Lock-Screen Resolution Join the Tokio-Free
/// Crates").
const PUSH_CORE_OFFLINE_API: [&str; 20] = [
    "OfflineInterval",
    "OfflineNotice",
    "OfflineReason",
    "duration_label",
    "ClockSample",
    "NmReading",
    "NetworkObservation",
    "classify",
    "nm_reads_allowed",
    "RunMarker",
    "previous_run_interval",
    "TickOutcome",
    "OfflineTracker",
    "NetworkStoreFile",
    "NetworkStoreError",
    "NetworkStore",
    "OfflineState",
    "OfflineUnavailableReason",
    "NetworkMonitor",
    "OfflineView",
];

#[test]
fn test_spl20_push_core_owns_the_tokio_free_push_domain() {
    // The store, the scheduler, the payloads, the notices, the transport seam and the view
    // types moved; the companion keeps the Unix-socket transport, the runtime and the
    // dispatcher in `push.rs` and the NetworkManager poller in `offline.rs`, which re-export
    // every moved public item at its former path (spec rule 2).
    for (module, api) in [
        ("push", &PUSH_CORE_PUSH_API[..]),
        ("offline", &PUSH_CORE_OFFLINE_API[..]),
    ] {
        let moved = format!("crates/push-core/src/{module}.rs");
        assert!(exists(&moved), "{moved} must exist");
        let code = strip_comments(production_part(&read(&moved)));
        let mut exported = top_level_public_names(&code);
        exported.sort();
        let mut expected: Vec<String> = api.iter().map(|s| s.to_string()).collect();
        expected.sort();
        assert_eq!(
            exported, expected,
            "{moved} exports exactly its allow-listed top-level items (SPL20)"
        );
        let facade_rel = format!("crates/remote/src/{module}.rs");
        let facade = strip_comments(&read(&facade_rel));
        let opener = format!("pub use soos_push_core::{module}::{{");
        let at = facade
            .find(&opener)
            .unwrap_or_else(|| panic!("{facade_rel} re-exports soos_push_core::{module}"));
        let end = at + facade[at..].find("};").expect("closed re-export");
        let reexported: Vec<&str> = facade[at + opener.len()..end]
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .filter(|token| !token.is_empty())
            .collect();
        for name in api {
            // `PushPreviews` keeps its former path in `config`; `SecretText` was private.
            if *name == "PushPreviews" || *name == "SecretText" {
                continue;
            }
            assert!(
                reexported.contains(name),
                "{facade_rel} keeps the former public path of {name} (spec rule 2)"
            );
        }
    }
    assert!(
        strip_comments(&read("crates/remote/src/config.rs"))
            .contains("pub use soos_push_core::push::PushPreviews;"),
        "crates/remote/src/config.rs keeps the former public path of PushPreviews"
    );
    let lib = strip_comments(&read("crates/push-core/src/lib.rs"));
    let mut modules: Vec<&str> = lib
        .lines()
        .filter_map(|line| line.strip_prefix("pub mod "))
        .collect();
    modules.sort_unstable();
    assert_eq!(
        modules,
        vec!["offline;", "push;"],
        "soos-push-core exposes exactly its two modules"
    );

    // Single source: no other file of the family defines a moved item again.
    for (rel, content) in remote_family_rust_files() {
        if rel.starts_with("crates/push-core/") {
            continue;
        }
        let code = strip_comments(&content);
        for definition in [
            "struct PushStore ",
            "struct PushStore{",
            "struct PushStoreFile",
            "struct PushSubscription",
            "struct PushSummary",
            "struct PushScheduler",
            "enum DueMessage",
            "fn alert_payload(",
            "fn test_payload(",
            "fn back_online_payload(",
            "fn activity_payload(",
            "fn activity_payload_with(",
            "fn utc_minute_label(",
            "struct ActivityNotice",
            "struct AlarmNotice",
            "trait PushTransport",
            "fn push_socket_candidates(",
            "struct PushView",
            "enum PushPreviews",
            "struct SubscribeBody",
            "enum OfflineReason",
            "struct OfflineInterval",
            "struct OfflineNotice",
            "fn duration_label(",
            "struct ClockSample",
            "struct NmReading",
            "enum NetworkObservation",
            "fn classify(",
            "fn nm_reads_allowed(",
            "enum RunMarker",
            "fn previous_run_interval(",
            "struct TickOutcome",
            "struct OfflineTracker",
            "struct NetworkStoreFile",
            "enum NetworkStoreError",
            "struct NetworkStore ",
            "struct NetworkStore{",
            "enum OfflineState",
            "enum OfflineUnavailableReason",
            "enum NetworkMonitor",
            "struct OfflineView",
        ] {
            assert!(
                !code.contains(definition),
                "{rel} must not define `{definition}` again (single source: soos-push-core)"
            );
        }
    }

    // The crate never logs, spawns, opens a socket, talks to the bus or uses tokio.
    for (rel, content) in crate::remote_companion_contract::rust_files("crates/push-core/src") {
        let code = strip_comments(production_part(&content));
        for forbidden in [
            "tracing",
            "tokio",
            "std::process",
            "Command::new(",
            "zbus",
            "soos_remote",
            "UnixStream",
            "UnixListener",
            "spawn",
            "SystemTime",
            "Instant",
        ] {
            assert!(
                !code.contains(forbidden),
                "{rel} must not use {forbidden} (no logging, runtime, spawn, socket, bus or clock)"
            );
        }
    }

    // Its dependencies: the moved code's own, without a feature, dev or build table.
    let manifest = read("crates/push-core/Cargo.toml");
    let mut deps = dependency_keys(&manifest, "dependencies");
    deps.sort();
    assert_eq!(
        deps,
        vec![
            "base64ct",
            // GitHub #568 follow-ups: the receipt tag (HMAC-SHA-256, constant-time check).
            "hmac",
            "serde",
            "serde_json",
            "sha2",
            "soos-companion-state",
            "soos-password-alerts",
            "soos-push-protocol",
            "soos-web-crypto",
            "subtle",
            "thiserror",
            "zeroize",
        ],
        "soos-push-core [dependencies]"
    );
    for table in ["features", "dev-dependencies", "build-dependencies"] {
        assert!(
            toml_table(&manifest, table).is_empty(),
            "soos-push-core has no [{table}]"
        );
    }

    // Only the companion depends on it (spec section 4 graph).
    for (rel, manifest) in member_manifests() {
        if rel == "crates/remote/Cargo.toml" || rel == "crates/push-core/Cargo.toml" {
            continue;
        }
        for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
            assert!(
                !dependency_keys(&manifest, table).contains(&"soos-push-core".to_string()),
                "{rel} [{table}] must not depend on soos-push-core (only soos-remote does)"
            );
        }
    }
}

/// The modules moved whole from `crates/remote/src` to `crates/companion-credentials/src` (ADR
/// 2026-12-17 "Extraction of `soos-companion-credentials` From `soos-remote`"); the companion
/// re-exports each one at its former path (spec rule 2).
const COMPANION_CREDENTIALS_MODULES: [&str; 4] =
    ["credentials", "enroll", "passkey_watch", "websession"];

#[test]
fn test_spl22_companion_credentials_owns_the_owner_credentials() {
    // The four modules moved whole; the companion keeps their paths through one re-export.
    for module in COMPANION_CREDENTIALS_MODULES {
        let moved = format!("crates/companion-credentials/src/{module}.rs");
        assert!(exists(&moved), "{moved} must exist");
        let former = format!("crates/remote/src/{module}.rs");
        assert!(
            !exists(&former),
            "{former} moved to soos-companion-credentials"
        );
    }
    let remote_lib = strip_comments(&read("crates/remote/src/lib.rs"));
    assert!(
        remote_lib.contains(
            "pub use soos_companion_credentials::{credentials, enroll, passkey_watch, websession};"
        ),
        "crates/remote/src/lib.rs keeps the former module paths (spec rule 2)"
    );
    for module in COMPANION_CREDENTIALS_MODULES {
        assert!(
            !remote_lib.contains(&format!("mod {module};")),
            "crates/remote/src/lib.rs no longer declares the module {module}"
        );
    }
    let lib = strip_comments(&read("crates/companion-credentials/src/lib.rs"));
    let mut modules: Vec<&str> = lib
        .lines()
        .filter_map(|line| line.strip_prefix("pub mod "))
        .collect();
    modules.sort_unstable();
    assert_eq!(
        modules,
        vec!["credentials;", "enroll;", "passkey_watch;", "websession;"],
        "soos-companion-credentials exposes exactly its four modules"
    );

    // Single source: no other file of the family defines a moved item again.
    for (rel, content) in remote_family_rust_files() {
        if rel.starts_with("crates/companion-credentials/") {
            continue;
        }
        let code = strip_comments(&content);
        for definition in [
            "struct CredentialStore",
            "struct PasskeyFile",
            "struct PasskeyRecord",
            "enum StoreError",
            "struct TransportSet",
            "struct PasskeyWatch",
            "struct PasskeySetChange",
            "struct EnrollCode",
            "enum EnrollError",
            "enum IssueCodeError",
            "fn issue_code(",
            "struct WebSessionStore",
            "enum WebSessionError",
            "fn suspend_aware_now(",
        ] {
            assert!(
                !code.contains(definition),
                "{rel} must not define `{definition}` again (single source: \
                 soos-companion-credentials)"
            );
        }
    }

    // The crate never logs, spawns, opens a socket or talks to the bus; tokio is used for its
    // monotonic `Instant` only.
    for (rel, content) in
        crate::remote_companion_contract::rust_files("crates/companion-credentials/src")
    {
        let code = strip_comments(production_part(&content));
        for forbidden in [
            "tracing",
            "std::process",
            "Command::new(",
            "zbus",
            "soos_remote",
            "UnixStream",
            "UnixListener",
            "spawn",
            "SystemTime",
        ] {
            assert!(
                !code.contains(forbidden),
                "{rel} must not use {forbidden} (no logging, spawn, socket, bus or wall clock)"
            );
        }
        let tokio_uses: Vec<&str> = code
            .lines()
            .filter(|line| line.contains("tokio"))
            .map(str::trim)
            .collect();
        for line in tokio_uses {
            assert_eq!(
                line, "use tokio::time::Instant;",
                "{rel}: tokio is used for its monotonic Instant only"
            );
        }
    }

    // Its dependencies: the moved code's own, without a feature, dev or build table.
    let manifest = read("crates/companion-credentials/Cargo.toml");
    let mut deps = dependency_keys(&manifest, "dependencies");
    deps.sort();
    assert_eq!(
        deps,
        vec![
            "nix",
            "p256",
            "serde",
            "serde_json",
            "sha2",
            "soos-companion-state",
            "soos-web-crypto",
            "subtle",
            "thiserror",
            "tokio",
            "zeroize",
        ],
        "soos-companion-credentials [dependencies]"
    );
    for table in ["features", "dev-dependencies", "build-dependencies"] {
        assert!(
            toml_table(&manifest, table).is_empty(),
            "soos-companion-credentials has no [{table}]"
        );
    }

    // `p256` and `sha2` left the companion with the store and the sessions.
    let remote = read("crates/remote/Cargo.toml");
    for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
        for key in dependency_keys(&remote, table) {
            assert!(
                !["p256", "sha2"].contains(&key.as_str()),
                "crates/remote [{table}] must not regain {key} (moved to soos-companion-credentials)"
            );
        }
    }

    // Only the companion depends on it (spec section 4 graph), and `soos-companion-identity`,
    // extracted from the companion after it, for `MAX_WEB_SESSIONS` (ADR 2026-12-19, planned
    // contract migration), and `soos-companion-audit`, extracted after both, for
    // `PasskeySetChange` (ADR 2026-12-19 "Pure Locate Types in `soos-locate-types` and
    // Extraction of `soos-companion-audit` From `soos-remote`", planned contract migration).
    for (rel, manifest) in member_manifests() {
        if rel == "crates/remote/Cargo.toml"
            || rel == "crates/companion-credentials/Cargo.toml"
            || rel == "crates/companion-identity/Cargo.toml"
            || rel == "crates/companion-audit/Cargo.toml"
        {
            continue;
        }
        for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
            assert!(
                !dependency_keys(&manifest, table)
                    .contains(&"soos-companion-credentials".to_string()),
                "{rel} [{table}] must not depend on soos-companion-credentials (only soos-remote, \
                 soos-companion-identity and soos-companion-audit do)"
            );
        }
    }
}

/// The modules moved whole from `crates/remote/src` to `crates/companion-identity/src` (ADR
/// 2026-12-19 "Extraction of `soos-companion-identity` From `soos-remote`"); the companion
/// re-exports each one at its former path (spec rule 2).
const COMPANION_IDENTITY_MODULES: [&str; 2] = ["challenge", "identity"];

/// The suites moved from `crates/remote/tests/it` to `crates/companion-identity/tests/it` with
/// the modules they test (spec rule 4).
const COMPANION_IDENTITY_MOVED_SUITES: [&str; 2] = ["challenge_tests", "identity_tests"];

#[test]
fn test_spl23_companion_identity_owns_the_request_identity() {
    // The two modules moved whole; the companion keeps their paths through one re-export.
    for module in COMPANION_IDENTITY_MODULES {
        let moved = format!("crates/companion-identity/src/{module}.rs");
        assert!(exists(&moved), "{moved} must exist");
        let former = format!("crates/remote/src/{module}.rs");
        assert!(
            !exists(&former),
            "{former} moved to soos-companion-identity"
        );
    }
    let remote_lib = strip_comments(&read("crates/remote/src/lib.rs"));
    assert!(
        remote_lib.contains("pub use soos_companion_identity::{challenge, identity};"),
        "crates/remote/src/lib.rs keeps the former module paths (spec rule 2)"
    );
    for module in COMPANION_IDENTITY_MODULES {
        assert!(
            !remote_lib.contains(&format!("mod {module};")),
            "crates/remote/src/lib.rs no longer declares the module {module}"
        );
    }
    // `TailscaleLogin` moved verbatim out of `config.rs`, which re-exports it at its former path.
    let config = strip_comments(&read("crates/remote/src/config.rs"));
    assert!(
        config.contains("pub use soos_companion_identity::login::TailscaleLogin;"),
        "crates/remote/src/config.rs keeps the former path of TailscaleLogin"
    );
    let lib = strip_comments(&read("crates/companion-identity/src/lib.rs"));
    let mut modules: Vec<&str> = lib
        .lines()
        .filter_map(|line| line.strip_prefix("pub mod "))
        .collect();
    modules.sort_unstable();
    assert_eq!(
        modules,
        vec!["challenge;", "identity;", "login;"],
        "soos-companion-identity exposes exactly its three modules"
    );

    // Single source: no other file of the family defines a moved item again.
    for (rel, content) in remote_family_rust_files() {
        if rel.starts_with("crates/companion-identity/") {
            continue;
        }
        let code = strip_comments(&content);
        for definition in [
            "struct TailscaleLogin",
            "enum AuthError",
            "enum HostError",
            "enum PathClass",
            "enum Caller ",
            "struct TailnetCaller",
            "struct ClientHint",
            "fn authorize(",
            "fn check_host(",
            "fn classify_request(",
            "fn client_hint(",
            "fn is_valid_host_name(",
            "enum ChallengePurpose",
            "enum ChallengeBinding",
            "struct ChallengeStore",
            "enum ChallengeError",
        ] {
            assert!(
                !code.contains(definition),
                "{rel} must not define `{definition}` again (single source: \
                 soos-companion-identity)"
            );
        }
    }

    // The crate never logs, spawns, opens a file or a socket or talks to the bus; tokio is used
    // for its monotonic `Instant` only.
    for (rel, content) in
        crate::remote_companion_contract::rust_files("crates/companion-identity/src")
    {
        let code = strip_comments(production_part(&content));
        for forbidden in [
            "tracing",
            "std::process",
            "Command::new(",
            "zbus",
            "soos_remote",
            "soos_locate",
            "std::fs",
            "File::",
            "UnixStream",
            "UnixListener",
            "spawn",
            "SystemTime",
        ] {
            assert!(
                !code.contains(forbidden),
                "{rel} must not use {forbidden} (no logging, spawn, file, socket, bus or wall \
                 clock)"
            );
        }
        let tokio_uses: Vec<&str> = code
            .lines()
            .filter(|line| line.contains("tokio"))
            .map(str::trim)
            .collect();
        for line in tokio_uses {
            assert_eq!(
                line, "use tokio::time::Instant;",
                "{rel}: tokio is used for its monotonic Instant only"
            );
        }
    }

    // Its dependencies: the moved code's own, without a feature, dev or build table.
    let manifest = read("crates/companion-identity/Cargo.toml");
    let mut deps = dependency_keys(&manifest, "dependencies");
    deps.sort();
    assert_eq!(
        deps,
        vec![
            "soos-companion-credentials",
            "soos-web-crypto",
            "subtle",
            "thiserror",
            "tokio",
        ],
        "soos-companion-identity [dependencies]"
    );
    for table in ["features", "dev-dependencies", "build-dependencies"] {
        assert!(
            toml_table(&manifest, table).is_empty(),
            "soos-companion-identity has no [{table}]"
        );
    }

    // The suites of the moved modules moved with them into the crate's single `tests/it`
    // target (SPL16); the companion's `it` target no longer declares them.
    let remote_it = read("crates/remote/tests/it/main.rs");
    let identity_it = read("crates/companion-identity/tests/it/main.rs");
    for suite in COMPANION_IDENTITY_MOVED_SUITES {
        assert!(
            exists(&format!("crates/companion-identity/tests/it/{suite}.rs")),
            "{suite}.rs moved to crates/companion-identity/tests/it"
        );
        assert!(
            !exists(&format!("crates/remote/tests/it/{suite}.rs")),
            "{suite}.rs left crates/remote/tests/it"
        );
        assert!(
            identity_it.contains(&format!("mod {suite};")),
            "crates/companion-identity/tests/it/main.rs declares mod {suite}"
        );
        assert!(
            !remote_it.contains(&format!("mod {suite};")),
            "crates/remote/tests/it/main.rs no longer declares mod {suite}"
        );
    }
    let mut tests_entries: Vec<String> =
        std::fs::read_dir(workspace_root().join("crates/companion-identity/tests"))
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
    tests_entries.sort();
    assert_eq!(
        tests_entries,
        vec!["it"],
        "soos-companion-identity has one integration test target, tests/it"
    );

    // Only the companion depends on it (spec section 4 graph), and `soos-companion-audit`,
    // extracted from the companion after it, for `PathClass` (ADR 2026-12-19 "Pure Locate Types
    // in `soos-locate-types` and Extraction of `soos-companion-audit` From `soos-remote`",
    // planned contract migration).
    for (rel, manifest) in member_manifests() {
        if rel == "crates/remote/Cargo.toml"
            || rel == "crates/companion-identity/Cargo.toml"
            || rel == "crates/companion-audit/Cargo.toml"
        {
            continue;
        }
        for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
            assert!(
                !dependency_keys(&manifest, table).contains(&"soos-companion-identity".to_string()),
                "{rel} [{table}] must not depend on soos-companion-identity (only soos-remote \
                 and soos-companion-audit do)"
            );
        }
    }
}

/// The suites of the companion's audit lines that stay in `crates/remote`: each drives the
/// companion's service filter or its server harness, so none is a pure suite of the moved
/// module (spec rule 4); no suite moves with `audit`.
const COMPANION_AUDIT_KEPT_SUITE: &str = "crates/remote/tests/log_filter_tests.rs";

#[test]
fn test_spl24_companion_audit_owns_the_audit_lines() {
    // The module moved whole; the companion keeps its path through one re-export.
    assert!(
        exists("crates/companion-audit/src/audit.rs"),
        "crates/companion-audit/src/audit.rs must exist"
    );
    assert!(
        !exists("crates/remote/src/audit.rs"),
        "crates/remote/src/audit.rs moved to soos-companion-audit"
    );
    let remote_lib = strip_comments(&read("crates/remote/src/lib.rs"));
    assert!(
        remote_lib.contains("pub use soos_companion_audit::audit;"),
        "crates/remote/src/lib.rs keeps the former module path (spec rule 2)"
    );
    assert!(
        !remote_lib.contains("mod audit;"),
        "crates/remote/src/lib.rs no longer declares the module audit"
    );
    let lib = strip_comments(&read("crates/companion-audit/src/lib.rs"));
    let modules: Vec<&str> = lib
        .lines()
        .filter_map(|line| line.trim().strip_prefix("pub mod "))
        .collect();
    assert_eq!(
        modules,
        vec!["audit;"],
        "soos-companion-audit exposes exactly its one module"
    );
    assert!(
        !lib.contains("pub const") && !lib.contains("pub use"),
        "soos-companion-audit holds no constant and re-exports nothing"
    );

    // Single source: no other file of the family builds an audit callsite again.
    for (rel, content) in remote_family_rust_files() {
        if rel.starts_with("crates/companion-audit/") {
            continue;
        }
        let code = strip_comments(&content);
        for definition in [
            "struct AuditCallsite",
            "\"soos_remote::audit\"",
            "Metadata::new(",
        ] {
            assert!(
                !code.contains(definition),
                "{rel} must not define `{definition}` again (single source: soos-companion-audit)"
            );
        }
    }

    // The log target is unchanged: every audit line keeps `soos_remote::audit`, the target the
    // service filter and the journal show; no line takes this crate's name as its target.
    let audit = strip_comments(&read("crates/companion-audit/src/audit.rs"));
    let metadata = audit.matches("Metadata::new(").count();
    assert!(metadata >= 30, "audit callsites: {metadata}");
    assert_eq!(
        audit.matches("\"soos_remote::audit\",").count(),
        metadata,
        "every audit callsite keeps the target soos_remote::audit"
    );
    assert!(
        !audit.contains("\"soos_companion_audit"),
        "no audit line takes the new crate name as its target"
    );

    // The crate never reads a file, opens a socket, talks to a bus, spawns, runs a runtime or
    // names the GeoClue crate (LOC-S1): the outcome comes from the I/O-free soos-locate-types.
    for (rel, content) in crate::remote_companion_contract::rust_files("crates/companion-audit/src")
    {
        let code = strip_comments(production_part(&content));
        // The log target literal is the one allowed mention of the companion's name.
        let code = code.replace("\"soos_remote::audit\"", "");
        for forbidden in [
            "tokio",
            "std::process",
            "Command::new(",
            "zbus",
            "soos_remote::",
            "soos_locate::",
            "std::fs",
            "File::",
            "OpenOptions",
            "UnixStream",
            "UnixListener",
            "TcpStream",
            "spawn",
            "std::env",
            "SystemTime",
        ] {
            assert!(
                !code.contains(forbidden),
                "{rel} must not use {forbidden} (no file, socket, bus, spawn, runtime or \
                 soos-locate)"
            );
        }
    }

    // Its dependencies: the moved code's own, without a feature, dev or build table.
    let manifest = read("crates/companion-audit/Cargo.toml");
    let mut deps = dependency_keys(&manifest, "dependencies");
    deps.sort();
    assert_eq!(
        deps,
        vec![
            "soos-companion-credentials",
            "soos-companion-identity",
            "soos-intruder",
            "soos-locate-types",
            "tracing",
        ],
        "soos-companion-audit [dependencies]"
    );
    for table in ["features", "dev-dependencies", "build-dependencies"] {
        assert!(
            toml_table(&manifest, table).is_empty(),
            "soos-companion-audit has no [{table}]"
        );
    }
    assert!(
        !exists("crates/companion-audit/tests"),
        "no pure suite moved with audit, so the crate has no integration test target"
    );
    assert!(
        exists(COMPANION_AUDIT_KEPT_SUITE),
        "the audit filter suite stays with the companion's service filter"
    );

    // Only the companion depends on it (spec section 4 graph).
    for (rel, manifest) in member_manifests() {
        if rel == "crates/remote/Cargo.toml" || rel == "crates/companion-audit/Cargo.toml" {
            continue;
        }
        for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
            assert!(
                !dependency_keys(&manifest, table).contains(&"soos-companion-audit".to_string()),
                "{rel} [{table}] must not depend on soos-companion-audit (only soos-remote does)"
            );
        }
    }
}

/// The preview frame preparation moved from `soos-daemon` to `soos-vision` (ADR 2026-12-26
/// "Preview Frame Preparation Moves From `soos-daemon` to `soos-vision`"). It is not in
/// `EXTRACTED`: no crate is created, the host already owned the conversion the module calls.
const PREVIEW_IMAGE: &str = "crates/vision/src/preview_image.rs";

#[test]
fn test_spl25_vision_owns_the_preview_frame_preparation() {
    // The module moved whole; the daemon keeps its paths through re-exports.
    assert!(exists(PREVIEW_IMAGE), "{PREVIEW_IMAGE} must exist");
    assert!(
        !exists("crates/daemon/src/preview_image.rs"),
        "crates/daemon/src/preview_image.rs moved to soos-vision"
    );
    let daemon_lib = strip_comments(&read("crates/daemon/src/lib.rs"));
    assert!(
        daemon_lib.contains("pub use soos_vision::preview_image;")
            && !daemon_lib.contains("mod preview_image;"),
        "crates/daemon/src/lib.rs re-exports the module at its former path"
    );
    assert!(
        read("crates/daemon/src/preview.rs").contains("pub use crate::preview_image::{"),
        "soos_daemon::preview keeps re-exporting the preparation"
    );

    // Single source: no file of the daemon family defines an item of the module again.
    let module = strip_comments(production_part(&read(PREVIEW_IMAGE)));
    for definition in [
        "pub struct PreviewImage {",
        "pub fn preview_image_for_frame(",
        "pub fn remote_preview_image_for_frame(",
        "pub const fn wire_format_code(",
        "fn infrared_luma(",
        "fn downscale_within(",
        "pub const MAX_PREVIEW_WIDTH: u32 = 640;",
        "pub const REMOTE_PREVIEW_MAX_WIDTH: u32 = 640;",
        "pub const REMOTE_PREVIEW_MAX_HEIGHT: u32 = 480;",
        "pub const PREVIEW_FORMAT_EMPTY: u8 = soos_protocol::types::PREVIEW_FORMAT_EMPTY;",
        "pub const PREVIEW_HEADER_RESERVE: usize = 1024;",
        "pub const MAX_PREVIEW_PIXEL_BYTES: usize = MAX_PREVIEW_MESSAGE_SIZE - PREVIEW_HEADER_RESERVE;",
    ] {
        assert_eq!(
            module.matches(definition).count(),
            1,
            "{PREVIEW_IMAGE} defines `{definition}` once"
        );
        let head = definition.trim_start_matches("pub ");
        let head = head.strip_prefix("const ").filter(|h| h.starts_with("fn ")).unwrap_or(head);
        let head = head.split([':', '{']).next().unwrap().trim_end();
        for (rel, content) in daemon_family_rust_files() {
            assert!(
                !strip_comments(&content).contains(head),
                "{rel} must not define `{head}` again (single source: {PREVIEW_IMAGE})"
            );
        }
    }

    // Pixels are biometric data: the module still erases them, and has no way to log, store or
    // send them.
    assert!(
        module.contains("impl Drop for PreviewImage {") && module.contains("self.data.zeroize();"),
        "a PreviewImage still erases its pixels on drop"
    );
    for forbidden in [
        "tracing",
        "log::",
        "print!(",
        "println!(",
        "dbg!(",
        "std::{",
        "std::io",
        "std::fs",
        "std::net",
        "std::os",
        "std::process",
        "std::env",
        "std::time",
        "tokio",
        "spawn",
    ] {
        assert!(
            !module.contains(forbidden),
            "{PREVIEW_IMAGE} must not use {forbidden}"
        );
    }

    // The authentication modules of the crate know neither the wire protocol nor the preview.
    let manifest = read("crates/vision/Cargo.toml");
    assert!(
        dependency_keys(&manifest, "dependencies").contains(&"soos-protocol".to_string()),
        "crates/vision takes the preview bounds from soos-protocol"
    );
    for (rel, content) in crate::remote_companion_contract::rust_files("crates/vision/src") {
        if rel == PREVIEW_IMAGE {
            continue;
        }
        let code = strip_comments(&content);
        let code = if rel == "crates/vision/src/lib.rs" {
            code.replace("pub mod preview_image;", "")
        } else {
            code
        };
        for forbidden in ["soos_protocol", "preview_image", "PreviewImage"] {
            assert!(
                !code.contains(forbidden),
                "{rel} must not use {forbidden} (only {PREVIEW_IMAGE} does)"
            );
        }
    }
}

#[test]
fn test_spl15_admission_is_tokio_free() {
    // The admission group moved; the daemon re-exports every module at its former path.
    let daemon_lib = strip_comments(&read("crates/daemon/src/lib.rs"));
    let admission_lib = strip_comments(&read("crates/admission/src/lib.rs"));
    for module in ADMISSION_MODULES.iter().chain(["peercred"].iter()) {
        assert!(
            exists(&format!("crates/admission/src/{module}.rs")),
            "crates/admission/src/{module}.rs must exist"
        );
        assert!(
            admission_lib.contains(&format!("\npub mod {module};\n")),
            "soos-admission declares `pub mod {module};`"
        );
    }
    for module in ADMISSION_MODULES {
        assert!(
            !exists(&format!("crates/daemon/src/{module}.rs")),
            "crates/daemon/src/{module}.rs moved to soos-admission"
        );
        assert!(
            daemon_lib.contains(&format!("pub use soos_admission::{module};"))
                && !daemon_lib.contains(&format!("pub mod {module};")),
            "crates/daemon/src/lib.rs re-exports `soos_admission::{module}` (spec rule 2)"
        );
    }
    for moved in [
        "event_gate_tests.rs",
        "subordinate_ids_tests.rs",
        "session_followups_tests.rs",
    ] {
        assert!(
            exists(&format!("crates/admission/tests/{moved}"))
                && !exists(&format!("crates/daemon/tests/{moved}"))
                && !exists(&format!("crates/daemon/tests/it/{moved}")),
            "{moved} moved with the admission group (spec rule 4)"
        );
    }

    // No Tokio: neither in any dependency table nor in the code.
    let manifest = read("crates/admission/Cargo.toml");
    for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
        for key in dependency_keys(&manifest, table) {
            for forbidden in [
                "tokio",
                "nix",
                "zbus",
                "soos-biometric-store",
                "soos-evidence-store",
                "soos-camera-v4l",
                "soos-inference-ort",
                "soos-vision",
                "soos-pam",
            ] {
                assert!(
                    key != forbidden,
                    "crates/admission [{table}] must not depend on {forbidden} (SPL15)"
                );
            }
        }
    }
    for (rel, content) in crate::remote_companion_contract::rust_files("crates/admission") {
        let code = strip_comments(&content);
        assert!(
            !code.contains("tokio"),
            "{rel} must not use Tokio (soos-admission is Tokio-free)"
        );
        assert!(
            !code.contains("DaemonError") && !code.contains("soos_daemon"),
            "{rel} must not name the daemon (one-way graph)"
        );
    }

    // `PeerCredentials` moved; the `SO_PEERCRED` query on a Tokio stream and the UID check that
    // returns `DaemonError` stay in the daemon, as does `mod mlock` (DUS1-DUS3 unchanged).
    let admission_peercred = strip_comments(&read("crates/admission/src/peercred.rs"));
    assert!(admission_peercred.contains("pub struct PeerCredentials {"));
    let daemon_peercred = strip_comments(&read("crates/daemon/src/peercred.rs"));
    assert!(
        daemon_peercred.contains("pub use soos_admission::peercred::PeerCredentials;")
            && !daemon_peercred.contains("pub struct PeerCredentials"),
        "crates/daemon/src/peercred.rs re-exports PeerCredentials"
    );
    for function in [
        "pub fn get_peer_credentials(",
        "pub fn verify_peer_credentials(",
    ] {
        assert!(
            daemon_peercred.contains(function),
            "`{function}` stays in crates/daemon/src/peercred.rs"
        );
        for (rel, content) in crate::remote_companion_contract::rust_files("crates/admission") {
            assert!(
                !content.contains(function),
                "{rel} must not define `{function}`"
            );
        }
    }
    assert!(
        exists("crates/daemon/src/mlock.rs") && !exists("crates/admission/src/mlock.rs"),
        "mod mlock stays in the daemon"
    );
    assert!(daemon_lib.contains("pub mod mlock;"));
    assert!(
        admission_lib.contains("#![forbid(unsafe_code)]"),
        "soos-admission forbids unsafe code"
    );

    // Configuration errors: the admission crate's own type, mapped by `From` to
    // `DaemonError::Config` with the message unchanged.
    assert!(
        admission_lib.contains("#[error(\"{0}\")]\npub struct AdmissionConfigError(pub String);"),
        "AdmissionConfigError displays its message alone"
    );
    let limits = strip_comments(production_part(&read("crates/admission/src/limits.rs")));
    assert!(
        limits.contains(
            "pub fn validate(&self, max_concurrent_connections: usize) -> Result<(), AdmissionConfigError>"
        ),
        "PeerLimitsConfig::validate returns AdmissionConfigError"
    );
    let error = strip_comments(&read("crates/daemon/src/error.rs"));
    let compact: String = error.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        compact.contains(
            "impl From<soos_admission::AdmissionConfigError> for DaemonError { \
             fn from(error: soos_admission::AdmissionConfigError) -> Self { \
             DaemonError::Config(error.0) } }"
        ),
        "crates/daemon/src/error.rs maps AdmissionConfigError to DaemonError::Config(message)"
    );
}

/// The integration test binaries of `soos-remote` kept apart from the consolidated `tests/it`
/// target (spec section 4, PR 7): the suites that change process-global state. Closed list:
/// a new suite goes into `tests/it`, and a suite leaves it only by an amendment of the spec.
const REMOTE_SEPARATE_TEST_BINARIES: [&str; 3] = [
    "log_filter_tests",
    "process_guard_tests",
    "ring_server_tests",
];

/// The integration test binaries of `soos-daemon` kept apart from the consolidated `tests/it`
/// target (spec section 4, PR 6). Closed list: a new suite goes into `tests/it`, and a suite
/// leaves it only by an amendment of the spec or of the ADR 2026-12-12 "Daemon Test-Binary
/// Allow-List" (reasons in `Docs/DAEMON.md`, section "Integration test binaries"):
/// - process-global memory and dump state: `core_dump_protection_tests` (`RLIMIT_CORE`, the
///   dumpable flag), `hardening_tests`, `swap_protection_tests` and
///   `status_memory_locked_tests` (`mlockall`/`munlockall` of the whole process);
/// - the process panic hook: `panic_hook_tests`, `panic_hook_build_policy_tests`;
/// - a global `tracing` subscriber (`try_init`): `pad_evidence_tests`,
///   `pipeline_integration_tests`;
/// - `tracing` callsite interest, which is process-wide, for thread-local log captures
///   documented as needing their own process: `presence_logging_tests`,
///   `presence_period_logging_tests`;
/// - the process-wide account lookup cap of `soos_daemon::account_binding`:
///   `account_lookup_cap_tests` (fills it), `template_account_binding_tests` (holds one slot
///   for about 650 ms);
/// - ONNX Runtime sessions documented as making timing-sensitive tests flaky in the same
///   process: `pad_wiring_tests`, `pad_startup_validation_tests`, `pad_ensemble_wiring_tests`,
///   `pad_v1se_real_model_tests`;
/// - named as `--test` targets by scripts or docs: `pad_nonface_pipeline_real_model_tests`,
///   `system_onnxruntime_startup_tests` (`tests/docker/system_onnxruntime_test.sh`),
///   `pcx_wire_routing_tests` (`Docs/DEVELOPMENT_WORKFLOW.md`).
///
/// `presence_account_tests`, named by the spec allow-list, moved to `soos-presence-core` with
/// PR 10 (it holds no process-global state and joined that crate's `tests/it`).
const DAEMON_SEPARATE_TEST_BINARIES: [&str; 19] = [
    "account_lookup_cap_tests",
    "core_dump_protection_tests",
    "hardening_tests",
    "pad_ensemble_wiring_tests",
    "pad_evidence_tests",
    "pad_nonface_pipeline_real_model_tests",
    "pad_startup_validation_tests",
    "pad_v1se_real_model_tests",
    "pad_wiring_tests",
    "panic_hook_build_policy_tests",
    "panic_hook_tests",
    "pcx_wire_routing_tests",
    "pipeline_integration_tests",
    "presence_logging_tests",
    "presence_period_logging_tests",
    "status_memory_locked_tests",
    "swap_protection_tests",
    "system_onnxruntime_startup_tests",
    "template_account_binding_tests",
];

/// The integration test binaries of `soos-gui` kept apart from the consolidated `tests/it`
/// target (ADR 2026-12-18 "Consolidation of the `soos-gui` and `soos-admin-cli` Integration
/// Test Binaries", the next step of ADR 2026-12-12 "Crate Size Assessment of `soos-daemon`,
/// `soos-gui` and `soos-admin-cli`"). Closed list: a new suite goes into `tests/it`, and a suite
/// leaves it only by an amendment of that ADR:
/// - `process_guard_tests`: lowers `RLIMIT_CORE` and clears the dumpable flag of its process;
/// - `camera_status_tests`: `soos_gui::logging::init` installs the process-global `tracing`
///   subscriber, and the suite asserts that the first call does;
/// - `readme_snapshots`: the README capture harness (`readme-capture` feature, own helper
///   directory `tests/readme_capture/`), run by `scripts/capture_readme_assets.sh` as
///   `--test readme_snapshots` (pinned by `readme_assets_contract`).
const GUI_SEPARATE_TEST_BINARIES: [&str; 3] = [
    "camera_status_tests",
    "process_guard_tests",
    "readme_snapshots",
];

/// The integration test binaries of `soos-admin-cli` kept apart from the consolidated
/// `tests/it` target (same ADR as [`GUI_SEPARATE_TEST_BINARIES`]). Closed list:
/// - `remote_serve_check_tests`: writes executable `tailscale` stubs and runs them; a stub
///   still open for writing is inherited by any child forked meanwhile, so a spawn of another
///   suite in the same process could make its exec fail with `ETXTBSY` (its `SPAWN_LOCK`
///   serializes only its own tests).
const ADMIN_CLI_SEPARATE_TEST_BINARIES: [&str; 1] = ["remote_serve_check_tests"];

/// Module names of `text` declared right after a `#[path = "../../…"]` attribute: helpers
/// included once from outside the crate's tests directory (the PAM fixture stamps of
/// `soos-admin-cli`, the build-script code of `soos-gui`), which have no file in
/// `tests/common/`.
fn external_includes(text: &str) -> Vec<String> {
    let stripped = strip_comments(text);
    let lines: Vec<&str> = stripped.lines().map(str::trim).collect();
    lines
        .windows(2)
        .filter(|w| w[0].starts_with("#[path = \"../../"))
        .filter_map(|w| {
            let t = w[1].strip_prefix("pub ").unwrap_or(w[1]);
            t.strip_prefix("mod ")?
                .strip_suffix(';')
                .map(str::to_string)
        })
        .collect()
}

/// Module names declared as `mod <name>;` (optionally `pub`) in `text`, in order.
fn file_module_declarations(text: &str) -> Vec<String> {
    strip_comments(text)
        .lines()
        .filter_map(|line| {
            let t = line.trim();
            let t = t.strip_prefix("pub ").unwrap_or(t);
            let name = t.strip_prefix("mod ")?.strip_suffix(';')?;
            (!name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
                .then(|| name.to_string())
        })
        .collect()
}

/// Every way the test layout of one crate departs from the consolidated shape of spec section 4
/// (PR 6 and PR 7): `tests/*.rs` holds exactly the `separate` suites, `tests/it/main.rs` is the
/// only directory target and declares exactly the `tests/it/*.rs` files (an undeclared file
/// would silently never compile, and its tests would vanish), the shared helpers of
/// `tests/common/` are declared once by `tests/common/mod.rs` and reach `tests/it` only through
/// it, and the manifest keeps Cargo's automatic test discovery. A crate without any
/// `tests/common/` file (`soos-presence-core`, PR 10) has no helper to include: its
/// `tests/it/main.rs` must then declare no `common` module at all. `tests/common/mod.rs` may
/// also include a helper from outside the crate's tests directory with a `#[path = "../../…"]`
/// attribute (`soos-gui`, `soos-admin-cli`): one copy, reached through `common` like the others.
/// `files` are the crate's `.rs` files as `(path relative to the crate's tests directory,
/// content)`.
fn test_layout_violations(
    files: &[(String, String)],
    manifest: &str,
    separate: &[&str],
) -> Vec<String> {
    let mut violations = Vec::new();
    let stems = |dir: &str| -> Vec<String> {
        let mut out: Vec<String> = files
            .iter()
            .filter_map(|(rel, _)| {
                let rest = if dir.is_empty() {
                    rel.as_str()
                } else {
                    rel.strip_prefix(dir)?.strip_prefix('/')?
                };
                (!rest.contains('/'))
                    .then(|| rest.strip_suffix(".rs"))
                    .flatten()
                    .map(str::to_string)
            })
            .collect();
        out.sort();
        out
    };
    let content = |rel: &str| {
        files
            .iter()
            .find(|(r, _)| r == rel)
            .map(|(_, c)| c.as_str())
    };

    let mut expected: Vec<String> = separate.iter().map(|s| s.to_string()).collect();
    expected.sort();
    let top = stems("");
    if top != expected {
        violations.push(format!(
            "tests/*.rs must be exactly the separate suites {expected:?}, found {top:?}"
        ));
    }

    let mut targets: Vec<&str> = files
        .iter()
        .filter_map(|(rel, _)| rel.strip_suffix("/main.rs"))
        .filter(|dir| !dir.contains('/'))
        .collect();
    targets.sort_unstable();
    if targets != ["it"] {
        violations.push(format!(
            "tests/it/main.rs must be the only directory test target, found {targets:?}"
        ));
    }

    match content("it/main.rs") {
        None => violations.push("tests/it/main.rs is missing".to_string()),
        Some(main) => {
            let mut declared: Vec<String> = file_module_declarations(main)
                .into_iter()
                .filter(|m| m != "common")
                .collect();
            declared.sort();
            let mut on_disk: Vec<String> =
                stems("it").into_iter().filter(|s| s != "main").collect();
            on_disk.sort();
            if declared != on_disk {
                violations.push(format!(
                    "tests/it/main.rs must declare exactly the tests/it/*.rs suites: declared {declared:?}, on disk {on_disk:?}"
                ));
            }
            let has_common = files.iter().any(|(rel, _)| rel.starts_with("common/"));
            if has_common && !main.contains("#[path = \"../common/mod.rs\"]\nmod common;") {
                violations.push(
                    "tests/it/main.rs must include the shared helpers once with `#[path = \"../common/mod.rs\"] mod common;`"
                        .to_string(),
                );
            }
            if !has_common && file_module_declarations(main).iter().any(|m| m == "common") {
                violations.push(
                    "tests/it/main.rs declares a `common` module but the crate has no tests/common/ helpers"
                        .to_string(),
                );
            }
        }
    }

    for (rel, text) in files {
        if rel.starts_with("it/") && rel != "it/main.rs" && strip_comments(text).contains("#[path")
        {
            violations.push(format!(
                "tests/{rel} must import the shared helpers as `use crate::common::<name>;`, not include its own copy with #[path]"
            ));
        }
    }

    let helpers: Vec<String> = stems("common").into_iter().filter(|s| s != "mod").collect();
    if !helpers.is_empty() {
        match content("common/mod.rs") {
            None => violations.push("tests/common/mod.rs is missing".to_string()),
            Some(module) => {
                let external = external_includes(module);
                let mut declared: Vec<String> = file_module_declarations(module)
                    .into_iter()
                    .filter(|m| !external.contains(m))
                    .collect();
                declared.sort();
                if declared != helpers {
                    violations.push(format!(
                        "tests/common/mod.rs must declare exactly the helper files: declared {declared:?}, on disk {helpers:?}"
                    ));
                }
            }
        }
    }

    let discovery_disabled = manifest
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .any(|l| l == "[[test]]" || l.starts_with("autotests"));
    if discovery_disabled {
        violations.push(
            "the manifest must keep Cargo's automatic test discovery (no [[test]], no autotests)"
                .to_string(),
        );
    }
    violations
}

/// The `.rs` files under `<crate_dir>/tests`, relative to that directory.
fn crate_test_files(crate_dir: &str) -> Vec<(String, String)> {
    let prefix = format!("{crate_dir}/tests/");
    crate::remote_companion_contract::rust_files_under(
        &workspace_root(),
        &format!("{crate_dir}/tests"),
    )
    .into_iter()
    .map(|(rel, content)| {
        let rel = rel.strip_prefix(&prefix).unwrap_or(&rel).to_string();
        (rel, content)
    })
    .collect()
}

#[test]
fn test_spl16_test_binaries_match_the_allow_list() {
    // PR 7: `soos-remote`. PR 6 (`soos-daemon`) has its own test below.
    let violations = test_layout_violations(
        &crate_test_files("crates/remote"),
        &read("crates/remote/Cargo.toml"),
        &REMOTE_SEPARATE_TEST_BINARIES,
    );
    assert!(
        violations.is_empty(),
        "crates/remote/tests departs from the consolidated layout (SPL16):\n{}",
        violations.join("\n")
    );
}

#[test]
fn test_spl16_daemon_test_binaries_match_the_allow_list() {
    // PR 6: `soos-daemon`. PR 7 (`soos-remote`) has its own test above.
    let violations = test_layout_violations(
        &crate_test_files("crates/daemon"),
        &read("crates/daemon/Cargo.toml"),
        &DAEMON_SEPARATE_TEST_BINARIES,
    );
    assert!(
        violations.is_empty(),
        "crates/daemon/tests departs from the consolidated layout (SPL16):\n{}",
        violations.join("\n")
    );
}

#[test]
fn test_spl16_gui_test_binaries_match_the_allow_list() {
    // ADR 2026-12-18: `soos-gui`, the next step of the crate size assessment.
    let violations = test_layout_violations(
        &crate_test_files("crates/gui"),
        &read("crates/gui/Cargo.toml"),
        &GUI_SEPARATE_TEST_BINARIES,
    );
    assert!(
        violations.is_empty(),
        "crates/gui/tests departs from the consolidated layout (SPL16):\n{}",
        violations.join("\n")
    );
}

#[test]
fn test_spl16_admin_cli_test_binaries_match_the_allow_list() {
    // ADR 2026-12-18: `soos-admin-cli`, the next step of the crate size assessment.
    let violations = test_layout_violations(
        &crate_test_files("crates/admin-cli"),
        &read("crates/admin-cli/Cargo.toml"),
        &ADMIN_CLI_SEPARATE_TEST_BINARIES,
    );
    assert!(
        violations.is_empty(),
        "crates/admin-cli/tests departs from the consolidated layout (SPL16):\n{}",
        violations.join("\n")
    );
}

#[test]
fn test_spl16_layout_check_catches_planted_departures() {
    let file = |rel: &str, text: &str| (rel.to_string(), text.to_string());
    let good = vec![
        file("a_tests.rs", "#[test]\nfn test_a() {}\n"),
        file("common/mod.rs", "//! doc\npub mod helper;\n"),
        file("common/helper.rs", "pub fn help() {}\n"),
        file(
            "it/main.rs",
            "//! doc\n#[path = \"../common/mod.rs\"]\nmod common;\n\nmod b_tests;\nmod c_tests;\n",
        ),
        file("it/b_tests.rs", "use crate::common::helper;\n"),
        file("it/c_tests.rs", "#[test]\nfn test_c() {}\n"),
    ];
    assert_eq!(
        test_layout_violations(&good, "[package]\n", &["a_tests"]),
        Vec::<String>::new(),
        "the consolidated layout passes"
    );

    // (what is planted, the files, the expected violation text)
    type Case = (&'static str, Vec<(String, String)>, &'static str);
    let planted: [Case; 6] = [
        (
            "an undeclared suite in tests/it",
            [good.clone(), vec![file("it/d_tests.rs", "")]].concat(),
            "must declare exactly the tests/it/*.rs suites",
        ),
        (
            "a new top-level test binary",
            [good.clone(), vec![file("e_tests.rs", "")]].concat(),
            "must be exactly the separate suites",
        ),
        (
            "a second directory target",
            [good.clone(), vec![file("other/main.rs", "")]].concat(),
            "only directory test target",
        ),
        (
            "a private helper copy",
            [
                good.clone(),
                vec![file(
                    "it/f_tests.rs",
                    "#[path = \"../common/helper.rs\"]\nmod helper;\n",
                )],
            ]
            .concat(),
            "not include its own copy",
        ),
        (
            "an undeclared helper",
            [good.clone(), vec![file("common/extra.rs", "")]].concat(),
            "must declare exactly the helper files",
        ),
        (
            "a declared suite without its file",
            good.iter()
                .filter(|(rel, _)| rel != "it/c_tests.rs")
                .cloned()
                .collect(),
            "must declare exactly the tests/it/*.rs suites",
        ),
    ];
    for (what, files, expected) in planted {
        let violations = test_layout_violations(&files, "[package]\n", &["a_tests"]);
        assert!(
            violations.iter().any(|v| v.contains(expected)),
            "{what} must be reported ({expected}), got {violations:?}"
        );
    }
    // A crate without shared helpers (PR 10): no `common` include is required, and a
    // dangling `mod common;` is reported.
    let no_common = vec![
        file("it/main.rs", "//! doc\nmod b_tests;\n"),
        file("it/b_tests.rs", "#[test]\nfn test_b() {}\n"),
    ];
    assert_eq!(
        test_layout_violations(&no_common, "[package]\n", &[]),
        Vec::<String>::new(),
        "a consolidated crate without helpers passes"
    );
    let dangling = vec![
        file(
            "it/main.rs",
            "//! doc\n#[path = \"../common/mod.rs\"]\nmod common;\nmod b_tests;\n",
        ),
        file("it/b_tests.rs", "#[test]\nfn test_b() {}\n"),
    ];
    let violations = test_layout_violations(&dangling, "[package]\n", &[]);
    assert!(
        violations
            .iter()
            .any(|v| v.contains("has no tests/common/ helpers")),
        "a dangling `mod common;` must be reported, got {violations:?}"
    );

    // A helper included once from outside the tests directory (ADR 2026-12-18) passes; a
    // `#[path]` declaration that stays inside it is still an undeclared-helper mismatch.
    let external = |path: &str| {
        [
            good.iter()
                .filter(|(rel, _)| rel != "common/mod.rs")
                .cloned()
                .collect::<Vec<_>>(),
            vec![file(
                "common/mod.rs",
                &format!("//! doc\n#[path = \"{path}\"]\npub mod outside;\npub mod helper;\n"),
            )],
        ]
        .concat()
    };
    assert_eq!(
        test_layout_violations(
            &external("../../build_support/outside.rs"),
            "[package]\n",
            &["a_tests"]
        ),
        Vec::<String>::new(),
        "an include from outside the tests directory passes"
    );
    let violations =
        test_layout_violations(&external("outside_copy.rs"), "[package]\n", &["a_tests"]);
    assert!(
        violations
            .iter()
            .any(|v| v.contains("must declare exactly the helper files")),
        "a #[path] declaration inside the tests directory must be reported, got {violations:?}"
    );

    let violations = test_layout_violations(&good, "[[test]]\nname = \"x\"\n", &["a_tests"]);
    assert!(
        violations
            .iter()
            .any(|v| v.contains("automatic test discovery")),
        "a [[test]] table must be reported, got {violations:?}"
    );
}

#[test]
fn test_spl17_presence_core_has_no_bus_or_runtime() {
    // PR 10 (owner answer Q4): the presence state moved; the daemon re-exports every module at
    // its former path and keeps the logind adapter and the worker. The follow-up of PR 10 moved
    // the kill switch and the lost-mode latch too (spec sections 4 and 6).
    let core_lib = strip_comments(&read("crates/presence-core/src/lib.rs"));
    let presence_mod = strip_comments(&read("crates/daemon/src/presence/mod.rs"));
    for module in PRESENCE_CORE_MODULES {
        assert!(
            exists(&format!("crates/presence-core/src/{module}.rs"))
                && !exists(&format!("crates/daemon/src/presence/{module}.rs")),
            "{module}.rs moved from crates/daemon/src/presence to crates/presence-core/src"
        );
        assert!(
            core_lib.contains(&format!("\npub mod {module};\n")),
            "soos-presence-core declares `pub mod {module};`"
        );
    }
    assert!(
        presence_mod.contains(
            "pub use soos_presence_core::{account, config, display, period, switch, tracker};"
        ),
        "crates/daemon/src/presence/mod.rs re-exports the moved modules (spec rule 2)"
    );
    for stays in ["logind", "worker"] {
        assert!(
            exists(&format!("crates/daemon/src/presence/{stays}.rs"))
                && presence_mod.contains(&format!("\npub mod {stays};\n")),
            "presence/{stays}.rs stays in the daemon"
        );
        assert!(
            !exists(&format!("crates/presence-core/src/{stays}.rs")),
            "{stays}.rs is not part of soos-presence-core"
        );
    }
    let daemon_lib = strip_comments(&read("crates/daemon/src/lib.rs"));
    assert!(
        exists("crates/presence-core/src/lost_mode.rs")
            && !exists("crates/daemon/src/lost_mode.rs")
            && core_lib.contains("\npub mod lost_mode;\n"),
        "lost_mode.rs moved from crates/daemon/src to crates/presence-core/src"
    );
    assert!(
        daemon_lib.contains("\npub use soos_presence_core::lost_mode;\n")
            && !daemon_lib.contains("pub mod lost_mode;"),
        "crates/daemon/src/lib.rs re-exports soos_presence_core::lost_mode at its former path"
    );

    // The session types of the logind adapter and the worker's `SkipReason` moved; the adapter
    // and the worker re-export them.
    let session_state = strip_comments(&read("crates/presence-core/src/session_state.rs"));
    assert!(
        session_state.contains("pub struct SessionId(String);")
            && session_state.contains("pub struct LogindSessionState {"),
        "SessionId and LogindSessionState live in soos-presence-core"
    );
    let logind = strip_comments(&read("crates/daemon/src/presence/logind.rs"));
    assert!(
        logind.contains(
            "pub use soos_presence_core::session_state::{LogindSessionState, SessionId};"
        ) && !logind.contains("pub struct SessionId")
            && !logind.contains("pub struct LogindSessionState"),
        "presence/logind.rs re-exports the session types"
    );
    assert!(
        read("crates/presence-core/src/skip_reason.rs").contains("pub enum SkipReason {"),
        "SkipReason lives in soos-presence-core"
    );
    let worker = strip_comments(&read("crates/daemon/src/presence/worker.rs"));
    assert!(
        worker.contains("pub use soos_presence_core::skip_reason::SkipReason;")
            && !worker.contains("pub enum SkipReason"),
        "presence/worker.rs re-exports SkipReason"
    );

    // No bus, no runtime, no model, no camera and no store: neither in any dependency table
    // nor in the code.
    let manifest = read("crates/presence-core/Cargo.toml");
    for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
        for key in dependency_keys(&manifest, table) {
            for forbidden in [
                "tokio",
                "zbus",
                "ort",
                "soos-biometric-store",
                "soos-evidence-store",
                "soos-camera-v4l",
                "soos-inference-ort",
                "soos-vision",
                "soos-pam",
                "soos-protocol",
            ] {
                assert!(
                    key != forbidden,
                    "crates/presence-core [{table}] must not depend on {forbidden} (SPL17)"
                );
            }
        }
    }
    for (rel, content) in crate::remote_companion_contract::rust_files("crates/presence-core") {
        let code = strip_comments(&content);
        for forbidden in [
            "tokio",
            "zbus",
            "soos_vision",
            "soos_inference_ort",
            "ort::",
        ] {
            assert!(
                !code.contains(forbidden),
                "{rel} must not use {forbidden} (soos-presence-core has no bus and no runtime)"
            );
        }
        assert!(
            !code.contains("DaemonError") && !code.contains("soos_daemon"),
            "{rel} must not name the daemon (one-way graph)"
        );
    }
    assert!(
        core_lib.contains("#![forbid(unsafe_code)]"),
        "soos-presence-core forbids unsafe code"
    );

    // Errors (owner answer Q4): `PresenceError` keeps the variants and messages of the
    // `DaemonError` variants it replaces, and the daemon maps each back to that variant.
    let squashed_lib: String = core_lib.split_whitespace().collect::<Vec<_>>().join(" ");
    for (message, variant) in [
        ("Clock error: {0}", "Clock(String)"),
        ("Configuration error: {0}", "Config(String)"),
        ("I/O error: {0}", "Io(#[from] std::io::Error)"),
    ] {
        assert!(
            squashed_lib.contains(&format!("#[error(\"{message}\")] {variant},")),
            "PresenceError::{variant} displays `{message}` like DaemonError"
        );
    }
    let error = strip_comments(&read("crates/daemon/src/error.rs"));
    let compact: String = error.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        compact.contains(
            "impl From<soos_presence_core::PresenceError> for DaemonError { \
             fn from(error: soos_presence_core::PresenceError) -> Self { match error { \
             soos_presence_core::PresenceError::Clock(message) => DaemonError::Clock(message), \
             soos_presence_core::PresenceError::Config(message) => DaemonError::Config(message), \
             soos_presence_core::PresenceError::Io(error) => DaemonError::Io(error), \
             } } }"
        ),
        "crates/daemon/src/error.rs maps each PresenceError variant to the same DaemonError variant"
    );
    let pipeline = strip_comments(&read("crates/daemon/src/pipeline.rs"));
    assert!(
        pipeline.contains(
            "soos_presence_core::clock::nanos_from_clock(clock_id).map_err(DaemonError::from)"
        ),
        "the daemon's clock reading delegates to the single copy in soos-presence-core"
    );

    // The off value of the face distance gate cannot name `soos-vision` from the core: the
    // daemon pins the two values equal at compile time.
    assert!(
        presence_mod.contains(
            "config::PRESENCE_MIN_FACE_RATIO_OFF.to_bits() == soos_vision::MIN_FACE_RATIO_OFF.to_bits()"
        ),
        "crates/daemon/src/presence/mod.rs pins PRESENCE_MIN_FACE_RATIO_OFF to the vision value"
    );

    // Moved suites: in the core's `tests/it`, gone from the daemon's tests and its allow-list.
    let daemon_main = read("crates/daemon/tests/it/main.rs");
    let core_main = read("crates/presence-core/tests/it/main.rs");
    for suite in PRESENCE_CORE_MOVED_SUITES {
        assert!(
            exists(&format!("crates/presence-core/tests/it/{suite}.rs"))
                && !exists(&format!("crates/daemon/tests/{suite}.rs"))
                && !exists(&format!("crates/daemon/tests/it/{suite}.rs")),
            "{suite} moved to crates/presence-core/tests/it (spec rule 4)"
        );
        assert!(
            core_main.contains(&format!("\nmod {suite};\n"))
                && !daemon_main.contains(&format!("mod {suite};"))
                && !DAEMON_SEPARATE_TEST_BINARIES.contains(&suite),
            "{suite} is declared by the core's tests/it/main.rs only"
        );
    }
    let violations =
        test_layout_violations(&crate_test_files("crates/presence-core"), &manifest, &[]);
    assert!(
        violations.is_empty(),
        "crates/presence-core/tests departs from the consolidated layout (SPL16, SPL17):\n{}",
        violations.join("\n")
    );
}
