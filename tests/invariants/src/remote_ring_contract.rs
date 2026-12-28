//! Static contracts of the find-my-PC ring (GitHub #678, architect spec
//! `AI/architect_spec_remote_ring.md`, PR 1; matrix RNG1 to RNG15). Grouped by theme, run with
//! the filter `remote_ring_contract`:
//!
//! - RNG-S5 tools by absolute root-owned path, cleared environment, no `PATH` lookup;
//! - RNG-S6 / S7 crate hygiene, dependency allow-list, only `soos-remote` depends on it;
//! - RNG-S11 audit functions, RNG-F3 no device name in a response;
//! - RNG-S14 the ring restore inside `serve` is not guarded by the `Ok` result;
//! - RNG-S15 the ring never names the lock or unlock calls;
//! - RNG-S16 crate registered everywhere, RNG-S17 unit hardening unchanged;
//! - RNG-S18 / F5 / F6 / F13 audio moved out of scope, web app, documentation, `sw.js`;
//! - RNG-F10 no port, profile, default-sink or mixer command.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use crate::remote_companion_contract::{
    exists, production_part, read, remote_family_rust_files, rust_files, strip_comments, toml_table,
};

const RING_SRC: &str = "crates/ring/src";
const RING_RS: &str = "crates/remote/src/ring.rs";
const SERVER_RS: &str = "crates/remote/src/server.rs";
// GitHub #671 (planned contract migration): the audit lines moved to `soos-companion-audit`.
const AUDIT_RS: &str = "crates/companion-audit/src/audit.rs";
const SW_JS: &str = "crates/remote/assets/sw.js";
const APP_JS: &str = "crates/remote/assets/app.js";
const INDEX: &str = "crates/remote/assets/index.html";
const REMOTE_DOC: &str = "Docs/REMOTE_COMPANION.md";
const RING_DOC: &str = "Docs/RING_CRATE.md";
const UNIT: &str = "packaging/soos-remote.service";

/// Names of the keys of a `[dependencies]` table.
fn dependency_keys(manifest: &str) -> Vec<String> {
    let mut keys: Vec<String> = toml_table(manifest, "dependencies")
        .iter()
        .filter_map(|l| l.split(['=', ' ', '.']).next())
        .map(str::to_string)
        .collect();
    keys.sort();
    keys
}

fn ring_sources() -> Vec<(String, String)> {
    let files = rust_files(RING_SRC);
    assert!(
        !files.is_empty(),
        "{RING_SRC} must hold the ring crate sources"
    );
    files
}

// ---------------------------------------------------------------------------------------
// RNG-S5: tools
// ---------------------------------------------------------------------------------------

/// RNG-S5: every `Command::new(` of the ring crate lives in `tools.rs`, is fed by a resolved
/// absolute path (never a bare name, never a `PATH` lookup), and the spawn clears the
/// environment.
#[test]
fn test_rng_s5_no_bare_command_name() {
    let mut spawns = 0;
    for (path, content) in ring_sources() {
        let code = strip_comments(production_part(&content));
        // T-7 (audit constraints 8, 10, 15): no shell, no env program, no unsafe escape hatch.
        let hardened = code.replace("forbid(unsafe_code)", "");
        for forbidden in [
            "/bin/sh",
            "sh -c",
            "\"-c\"",
            "bash",
            "/usr/bin/env",
            ".shell(",
            "pre_exec",
            "libc::",
            "O_NOFOLLOW",
            "unsafe",
        ] {
            assert!(
                !hardened.contains(forbidden),
                "{path} must not contain `{forbidden}` (RNG-S5, T-7)"
            );
        }
        for forbidden in [
            "which(",
            "\"PATH\"",
            "env::var(\"PATH",
            "search_path",
            "current_exe",
        ] {
            assert!(
                !code.contains(forbidden),
                "{path} must not use {forbidden} (RNG-S5)"
            );
        }
        let count = code.matches("Command::new(").count();
        if count > 0 {
            assert!(
                path.ends_with("/tools.rs"),
                "{path}: Command::new only in tools.rs (RNG-S5)"
            );
        }
        for (at, _) in code.match_indices("Command::new(") {
            let arg: String = code[at + "Command::new(".len()..]
                .chars()
                .take_while(|c| *c != ')')
                .collect();
            let arg = arg.trim();
            assert!(
                !arg.starts_with('"') || arg.starts_with("\"/"),
                "{path}: a bare command name `{arg}` is forbidden (RNG-S5)"
            );
        }
        spawns += count;
    }
    assert!(spawns >= 1, "tools.rs must spawn the audio tools (RNG-S5)");
    let tools = strip_comments(&read(&format!("{RING_SRC}/tools.rs")));
    assert!(
        tools.contains(".env_clear()"),
        "the spawn clears the environment (RNG-S5)"
    );
    assert!(
        tools.contains("XDG_RUNTIME_DIR"),
        "and sets only the runtime dir (RNG-S5)"
    );
    assert!(
        tools.contains("current_dir(\"/\")"),
        "and runs in / (RNG-S5)"
    );
    for tool in ["wpctl", "pw-cat", "pw-dump", "pactl", "pacat"] {
        for dir in [
            "/usr/bin/",
            "/run/current-system/sw/bin/",
            "/usr/local/bin/",
        ] {
            assert!(
                tools.contains(&format!("{dir}{tool}")),
                "candidate {dir}{tool}"
            );
        }
    }
}

/// RNG-F10: no port, profile, default-sink or mixer command anywhere in the crate.
#[test]
fn test_rng_f10_no_port_profile_default_or_mixer_commands() {
    for (path, content) in ring_sources() {
        let code = strip_comments(&content);
        for word in [
            "amixer",
            "set-default",
            "set-sink-port",
            "set-card-profile",
            "set-route",
            "set-profile",
            "set-source",
        ] {
            assert!(
                !code.contains(word),
                "{path} must not contain `{word}` (RNG-F10)"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------
// RNG-S6 / RNG-S7: hygiene
// ---------------------------------------------------------------------------------------

/// RNG-S6: the crate is `soos-ring` in `crates/ring`, forbids unsafe, has no async or network
/// dependency and exactly four normal dependencies; `mock-audio` is never default and never in
/// the production dependency line of `soos-remote`; the name does not collide with the
/// cryptography crate `ring` (exact-name comparison, never a substring scan).
#[test]
fn test_rng_s6_dependency_allowlist() {
    let manifest = read("crates/ring/Cargo.toml");
    assert!(manifest.contains("name = \"soos-ring\""));
    assert_eq!(
        dependency_keys(&manifest),
        ["serde", "serde_json", "thiserror", "tracing"],
        "soos-ring depends on thiserror, serde, serde_json and tracing only"
    );
    let features = toml_table(&manifest, "features");
    assert!(
        features.iter().any(|l| l.replace(' ', "") == "default=[]"),
        "default features are empty: {features:?}"
    );
    assert!(
        features.iter().any(|l| l.starts_with("mock-audio")),
        "{features:?}"
    );
    let lib = read("crates/ring/src/lib.rs");
    assert!(lib.contains("#![forbid(unsafe_code)]"));
    assert!(
        read("tests/invariants/src/lib.rs").contains("\"ring\","),
        "test_business_crates_forbid_unsafe_code lists the ring crate"
    );

    let remote = read("crates/remote/Cargo.toml");
    let prod: Vec<&str> = toml_table(&remote, "dependencies")
        .into_iter()
        .filter(|l| l.starts_with("soos-ring"))
        .collect();
    assert_eq!(
        prod,
        ["soos-ring = { workspace = true }"],
        "no feature in the production line"
    );
    assert!(
        toml_table(&remote, "dev-dependencies")
            .iter()
            .any(|l| l.starts_with("soos-ring") && l.contains("mock-audio")),
        "the tests get the mock through a dev-dependency only"
    );
}

#[test]
fn test_rng_s6_name_does_not_collide_with_crypto_ring() {
    let remote = read("crates/remote/Cargo.toml");
    let keys = dependency_keys(&remote);
    assert!(keys.iter().any(|k| k == "soos-ring"), "{keys:?}");
    assert!(
        !keys.iter().any(|k| k == "ring"),
        "the normal tree of soos-remote must not gain the cryptography crate `ring`: {keys:?}"
    );
    let root = read("Cargo.toml");
    assert!(root.contains("soos-ring = { path = \"crates/ring\""));
    assert!(root.contains("\"crates/ring\","));
    // The existing exact-name bans keep comparing whole names.
    for file in [
        "tests/invariants/src/remote_passkey_contract.rs",
        "tests/invariants/src/remote_push_contract.rs",
    ] {
        assert!(!read(file).is_empty(), "{file}");
    }
}

/// RNG-S7: only `soos-remote` (and the crate itself, for its test seam) names `soos-ring`.
#[test]
fn test_rng_s7_only_remote_depends_on_ring() {
    let root = crate::remote_companion_contract::workspace_root();
    let mut manifests = Vec::new();
    for dir in ["crates", "tests"] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap().flatten() {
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
        let text = std::fs::read_to_string(&manifest).unwrap();
        let names_ring = text
            .lines()
            .map(str::trim)
            .any(|l| l.starts_with("soos-ring ") || l.starts_with("soos-ring="));
        let allowed = rel == "crates/remote/Cargo.toml" || rel == "crates/ring/Cargo.toml";
        assert_eq!(
            names_ring, allowed,
            "{rel}: only soos-remote depends on soos-ring (RNG-S7); pam_soos.so and the daemon never do"
        );
    }
}

// ---------------------------------------------------------------------------------------
// RNG-S11, RNG-F3, RNG-S14, RNG-S15
// ---------------------------------------------------------------------------------------

#[test]
fn test_rng_s11_audit_fns_exist() {
    let audit = strip_comments(&read(AUDIT_RS));
    for name in [
        "ring_requested",
        "ring_started",
        "ring_ended",
        "ring_refused",
    ] {
        assert!(
            audit.contains(&format!("pub fn {name}(")),
            "audit::{name} (RNG-S11)"
        );
    }
    let requested = audit.split("pub fn ring_requested(").nth(1).unwrap_or("");
    let signature: String = requested.chars().take_while(|c| *c != '{').collect();
    assert!(
        signature.contains("PathClass") && signature.contains("credential_hash"),
        "ring_requested(class, credential_hash) is attributed: {signature}"
    );
}

#[test]
fn test_rng_f3_no_device_name_in_responses() {
    let ring = strip_comments(&read(RING_RS));
    for wire in ["\"internal_speaker\"", "\"default_output\""] {
        assert!(
            ring.contains(wire),
            "{wire} is the whole output vocabulary (RNG-F3)"
        );
    }
    for forbidden in [
        "node_name",
        "sink_name",
        ".description",
        "SinkId",
        "node.name",
    ] {
        assert!(
            !ring.contains(forbidden),
            "ring.rs must not touch `{forbidden}` (RNG-F3)"
        );
    }
}

/// RNG-S14: the `finish_ring` call of `serve` is not inside the `if let (Ok(..` guard of the
/// offline stop marker, so a failing server still silences the PC and restores the volume.
#[test]
fn test_rng_s14_finish_ring_not_guarded_by_ok_result() {
    let server = strip_comments(&read(SERVER_RS));
    let serve = server
        .split("pub async fn serve")
        .nth(1)
        .expect("serve exists");
    let at = serve
        .find("finish_ring(")
        .expect("serve calls finish_ring (RNG-S14)");
    let guard = serve
        .find("if let (Ok(()), Some(runtime))")
        .expect("the offline stop guard");
    assert!(
        guard < at,
        "the ring step comes after the watchers ended and the offline guard"
    );
    let mut depth = 0_i32;
    for c in serve[guard..at].chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
    }
    assert_eq!(
        depth, 0,
        "finish_ring is outside the `if let (Ok(..` block (RNG-S14)"
    );
    assert!(
        serve[at..].find("RING_RESTORE_DEADLINE_MS").is_some()
            || serve[at - 120..at + 120].contains("RING_RESTORE_DEADLINE_MS"),
        "finish_ring gets RING_RESTORE_DEADLINE_MS"
    );
}

/// RNG-S15: the ring never locks or unlocks (RMC-S3 extended to the ring sources).
#[test]
fn test_rng_s15_ring_never_names_lock_calls() {
    let mut sources = ring_sources();
    sources.push((RING_RS.to_string(), read(RING_RS)));
    for (path, content) in sources {
        let code = strip_comments(&content);
        for word in [
            "SetLockedHint",
            "UnlockSession",
            "LockSession",
            "unlock_session(",
            "lock_session(",
        ] {
            assert!(
                !code.contains(word),
                "{path} must not name `{word}` (RNG-S15)"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------
// RNG-S16 / S17 / S18
// ---------------------------------------------------------------------------------------

#[test]
fn test_rng_s16_crate_registered() {
    assert!(exists(RING_DOC), "{RING_DOC} must exist (RNG-S16)");
    let doc = read(RING_DOC);
    for needle in [
        "soos-ring",
        "supervisor",
        "RestoreFile",
        "AudioSink",
        "mock-audio",
    ] {
        assert!(doc.contains(needle), "{RING_DOC} must describe `{needle}`");
    }
    for tree in ["AGENTS.md", "AI/ARCHITECTURE.md"] {
        let text = read(tree);
        assert!(
            text.lines()
                .any(|l| l.contains("ring/") && l.contains("soos-ring")),
            "{tree} workspace tree must list crates/ring (soos-ring)"
        );
    }
    assert!(read(".claude/skills/dev-workflow/references/project-facts.md").contains("soos-ring"));
}

/// RNG-S17: the unit keeps its hardening and gains no filesystem or device relaxation.
#[test]
fn test_rng_s17_unit_keeps_hardening() {
    let unit = read(UNIT);
    for property in [
        "NoNewPrivileges=yes",
        "RestrictAddressFamilies=AF_UNIX AF_NETLINK",
        "LockPersonality=yes",
        "MemoryDenyWriteExecute=yes",
        "RestrictRealtime=yes",
        "RestrictSUIDSGID=yes",
        "SystemCallFilter=@system-service",
        "RestrictNamespaces=yes",
    ] {
        assert!(
            unit.lines().any(|l| l.trim() == property),
            "{UNIT} keeps {property}"
        );
    }
    for relaxed in [
        "PrivateDevices=no",
        "MemoryDenyWriteExecute=no",
        "AF_INET",
        "RestrictRealtime=no",
    ] {
        assert!(!unit.contains(relaxed), "{UNIT} must not relax: {relaxed}");
    }
}

/// RNG-S18: "audio" leaves the out-of-scope bullet of section 9 as capture only, and the
/// playback of the one alarm is documented in the new section 2m.
#[test]
fn test_rng_s18_audio_moved_out_of_out_of_scope() {
    let doc = read(REMOTE_DOC);
    assert!(
        !doc.contains("live camera** view (section 2f), audio,"),
        "the bare word audio must leave the camera out-of-scope bullet"
    );
    assert!(
        doc.contains("audio capture"),
        "audio capture and camera audio stay out of scope"
    );
    assert!(doc.contains("2m"), "section 2m documents the ring");
}

// ---------------------------------------------------------------------------------------
// RNG-F5 / F6 / F13
// ---------------------------------------------------------------------------------------

#[test]
fn test_rng_f5_web_app_card_slider_buttons_and_fixed_strings() {
    let index = read(INDEX);
    let app = strip_comments(&read(APP_JS));
    let at = index
        .find("Find my PC")
        .expect("index.html has the Find my PC card (RNG-F5)");
    let card: String = index[at..].chars().take(4000).collect();
    for needle in [
        "type=\"range\"",
        "min=\"1\"",
        "max=\"100\"",
        // GitHub #741: the slider starts at the 60 % default.
        "value=\"60\"",
    ] {
        assert!(card.contains(needle), "the volume slider carries {needle}");
    }
    for seconds in ["5", "15", "30", "60", "120"] {
        assert!(
            card.contains(&format!("value=\"{seconds}\"")),
            "duration option {seconds}"
        );
    }
    assert!(!card.contains(" style="), "no inline style (CSP)");
    // Owner-approved contract migration (2026-12-25, GitHub #921 section 12); before: "With
    // headphones plugged into the PC, the ring plays in the headphones."
    let note = "With headphones plugged in, the PC rings in the headphones.";
    assert!(
        index.contains(note) || app.contains(note),
        "fixed note: {note}"
    );
    for text in [
        "Ringing on the PC speakers",
        "Ringing on the current output",
    ] {
        assert!(app.contains(text), "fixed status text `{text}`");
    }
    for path in [
        "/api/ring",
        "/api/auth/ring/options",
        "/api/ring/start",
        "/api/ring/stop",
    ] {
        assert!(app.contains(&format!("\"{path}\"")), "app.js calls {path}");
    }
    for action in ["ring-options", "ring-start", "ring-stop"] {
        assert!(
            app.contains(&format!("\"{action}\"")),
            "X-Soos-Action {action}"
        );
    }
    for code in [
        "audio_unavailable",
        "restore_pending",
        "already_ringing",
        "ring_disabled",
    ] {
        assert!(app.contains(code), "a fixed English string for {code}");
    }
    assert!(
        !app.contains("node_name") && !app.contains("sink_name"),
        "no device name is ever shown"
    );
}

#[test]
fn test_rng_f6_docs_state_limits() {
    let doc = read(REMOTE_DOC);
    let at = doc.find("2m").expect("section 2m");
    let section: String = doc[at..]
        .chars()
        .take(9000)
        .collect::<String>()
        .to_lowercase();
    for needle in [
        "find my pc",
        "hardware mute",
        "headphone",
        "bluetooth",
        "hdmi",
        "suspended",
        "offline",
        "theft",
        "ring = false",
        "restores",
    ] {
        assert!(
            section.contains(needle),
            "{REMOTE_DOC} section 2m must state `{needle}` (RNG-F6)"
        );
    }
    assert!(
        doc.contains("/api/ring/start"),
        "the HTTP surface lists the ring routes"
    );
}

/// RNG-F13: `sw.js` reads nothing but `kind` of the `soos` object; its header comment names
/// the Internet rings.
#[test]
fn test_rng_f13_sw_js_reads_only_kind() {
    let sw = read(SW_JS);
    let code = strip_comments(&sw);
    let mut accessed: Vec<String> = Vec::new();
    for (at, _) in code.match_indices("soos.") {
        let name: String = code[at + 5..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if !name.is_empty() {
            accessed.push(name);
        }
    }
    accessed.sort();
    accessed.dedup();
    assert!(
        accessed.iter().all(|n| n == "kind"),
        "sw.js reads only soos.kind, never a count: {accessed:?}"
    );
    assert!(
        sw.contains("counts of passkey changes, Internet unlocks and Internet rings only"),
        "the header comment names the Internet rings"
    );
}

// ---------------------------------------------------------------------------------------
// Traceability: ADR, matrix, backlog
// ---------------------------------------------------------------------------------------

#[test]
fn test_rng_adr_and_matrix_rows_exist() {
    let decisions = read("AI/DECISIONS.md");
    assert!(
        decisions.contains("Find-My-PC Ring in `soos-remote` Through the New `soos-ring` Crate"),
        "the ADR of GitHub #678 (RNG11)"
    );
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for n in 1..=15 {
        assert!(
            matrix
                .lines()
                .any(|l| l.starts_with(&format!("| RNG{n} |"))),
            "matrix row RNG{n}"
        );
    }
    assert!(
        read("AI/BACKLOG.md").contains("#678"),
        "backlog entry of GitHub #678"
    );
}

/// Body of the top-level JavaScript `function <name>(` of `app` (comments already stripped), up
/// to the next top-level declaration.
fn js_function_body<'a>(app: &'a str, name: &str) -> &'a str {
    let at = app
        .find(&format!("function {name}("))
        .unwrap_or_else(|| panic!("app.js defines {name}"));
    let rest = &app[at..];
    let end = ["\nfunction ", "\nasync function ", "\nconst ", "\nlet "]
        .iter()
        .filter_map(|marker| rest[1..].find(marker).map(|i| i + 1))
        .min()
        .unwrap_or(rest.len());
    &rest[..end]
}

/// Owner report on PR #704: after a ring ended, "Ring the PC" stayed disabled until the page
/// was reloaded. GitHub #739 removed the cooldown that caused it: `renderRing` polls while the
/// ring is busy and nothing can keep the start button disabled after an end, so neither
/// `renderRing` nor `ringState` reads `retry_after_s` any more.
#[test]
fn test_rng_f5_card_polls_while_busy_and_never_disables_after_an_end() {
    let app = strip_comments(&read(APP_JS));
    let body = js_function_body(&app, "renderRing");
    let poll = body
        .find("startRingPolling()")
        .expect("renderRing starts the ring polling");
    let condition_start = body[..poll]
        .rfind("if (")
        .expect("the polling start is guarded by a condition");
    let condition = &body[condition_start..poll];
    assert!(
        condition.contains("busy"),
        "renderRing must poll while the ring is busy, got `{condition}`"
    );
    for name in ["renderRing", "ringState"] {
        assert!(
            !js_function_body(&app, name).contains("retry_after_s"),
            "{name} must not read retry_after_s: no cooldown keeps the button disabled (GitHub #739)"
        );
    }
}

/// GitHub #739 (owner decision 2026-12-10): the ring has no cooldown and no hourly cap. No
/// production source of `soos-remote` (comments stripped) names the removed constants or refusal
/// codes, and the web app has no message for them nor any `retry_after_s` in its ring card.
/// `crates/ring` is not scanned: `RingControl::since_last_end` stays there.
#[test]
fn test_rng_no_cooldown_or_hourly_cap() {
    let banned = [
        "RING_COOLDOWN_MS",
        "MAX_RINGS_PER_HOUR",
        "ring_too_soon",
        "ring_hourly_cap",
    ];
    let files = remote_family_rust_files();
    assert!(!files.is_empty(), "crates/remote/src holds the sources");
    for (path, src) in &files {
        let code = strip_comments(src);
        for word in banned {
            assert!(
                !code.contains(word),
                "{path} still names `{word}` (GitHub #739 removed the ring cooldown and hourly cap)"
            );
        }
    }
    let app = strip_comments(&read(APP_JS));
    for code in ["ring_too_soon", "ring_hourly_cap"] {
        assert!(
            !app.contains(code),
            "app.js still has a message for `{code}` (GitHub #739)"
        );
    }
    for name in [
        "ringReason",
        "ringState",
        "renderRing",
        "fetchRing",
        "requestRing",
        "stopRing",
    ] {
        assert!(
            !js_function_body(&app, name).contains("retry_after_s"),
            "the ring card function {name} must not read retry_after_s (GitHub #739)"
        );
    }
}

/// GitHub #741: the phone card's volume slider starts at the default ring volume (60 %), and its
/// label shows the same number, so the page and `GET /api/ring` agree before any interaction.
#[test]
fn test_rng_slider_starts_at_the_default_volume() {
    let request = read("crates/ring/src/request.rs");
    let default = request
        .lines()
        .find_map(|l| {
            l.trim()
                .strip_prefix("pub const DEFAULT_VOLUME_PERCENT: u8 = ")
        })
        .and_then(|rest| rest.strip_suffix(';'))
        .expect("DEFAULT_VOLUME_PERCENT is declared in crates/ring/src/request.rs");
    assert_eq!(default, "60", "the owner chose 60 % (GitHub #741)");
    let index = read(INDEX);
    let slider = index
        .lines()
        .find(|l| l.contains("class=\"ring-volume\""))
        .expect("index.html has the ring volume slider");
    assert!(
        slider.contains(&format!("value=\"{default}\"")),
        "the slider starts at {default}: {slider}"
    );
    assert!(
        index.contains(&format!(
            "<span class=\"ring-volume-value\">{default}</span>"
        )),
        "the slider label shows {default}"
    );
}
