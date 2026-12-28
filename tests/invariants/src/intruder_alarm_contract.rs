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
        exists, production_part, read, remote_family_rust_files, rust_files, strip_comments,
        toml_table, workspace_root,
    };

    const LIB: &str = "crates/intruder/src/lib.rs";
    const MANIFEST: &str = "crates/intruder/Cargo.toml";
    const ENGINE: &str = "crates/remote/src/intruder.rs";
    const SWITCH: &str = "crates/gui-onboarding/src/intruder_switch.rs";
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

    /// ITA18: only `crates/remote`, `crates/gui` and (GitHub #743 part 3) `crates/lights` depend
    /// on `soos-intruder`, and all of them do.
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
        // GitHub #743 part 3 (spec §3.11 "Migrations"): soos-lights reads the alarm signal
        // and the strobe step table, the same precedent as the GUI. GitHub #743 part 4 (spec
        // §4.7, migration M2): soos-lockstatus reads the signal for the other lockers. GitHub
        // #671 (planned contract migration): the audit lines of the companion, which name
        // `ArmSource` and `ThresholdSource`, moved to soos-companion-audit. GitHub #920: the alarm
        // switch of the GUI moved to soos-gui-onboarding.
        assert_eq!(
            consumers,
            [
                "crates/companion-audit/Cargo.toml",
                "crates/gui-onboarding/Cargo.toml",
                "crates/lights/Cargo.toml",
                "crates/lockstatus/Cargo.toml",
                "crates/remote/Cargo.toml"
            ],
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
        let mut users: Vec<String> = remote_family_rust_files()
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
        for (rel, content) in ["crates/gui/src", "crates/gui-onboarding/src"]
            .into_iter()
            .flat_map(rust_files)
        {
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

/// Part 1c: phone arm and disarm, the card (spec §1c.3, §1c.4, §1c.7, §1c.8 "Invariants" and
/// test 38; matrix ITA21, ITA22, ITA23).
mod ia1c {
    use crate::remote_companion_contract::{production_part, read, strip_comments};

    const HANDLERS: &str = "crates/remote/src/server/intruder_handlers.rs";
    const ENGINE: &str = "crates/remote/src/intruder.rs";
    const ROUTES: &str = "crates/remote/src/routes.rs";
    // GitHub #671 (ADR 2026-12-19, path migration only): the challenge store moved to
    // `soos-companion-identity`.
    const CHALLENGE: &str = "crates/companion-identity/src/challenge.rs";
    const APP_JS: &str = "crates/remote/assets/app.js";
    const INDEX: &str = "crates/remote/assets/index.html";

    /// The doc and line comments of `rel` joined into one line, whitespace collapsed (a
    /// wrapped sentence of a doc comment becomes searchable).
    fn prose(rel: &str) -> String {
        read(rel)
            .lines()
            .map(|l| l.trim_start().trim_start_matches('/').trim())
            .collect::<Vec<_>>()
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The comment-free production code of `rel`.
    fn code(rel: &str) -> String {
        strip_comments(production_part(&read(rel)))
    }

    /// The top-level items of `code`, split at every line that starts (unindented) a function.
    fn functions(code: &str) -> Vec<String> {
        let starts = [
            "fn ",
            "async fn ",
            "pub(super) ",
            "pub(crate) ",
            "pub fn ",
            "pub async fn ",
        ];
        let mut out: Vec<String> = Vec::new();
        let mut current = String::new();
        for line in code.lines() {
            let starts_fn = starts.iter().any(|s| line.starts_with(s)) && line.contains("fn ");
            if starts_fn && !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            current.push_str(line);
            current.push('\n');
        }
        if !current.is_empty() {
            out.push(current);
        }
        out
    }

    /// The body of `fn name` in `code` (from its signature to the matching closing brace).
    fn fn_body<'a>(code: &'a str, name: &str) -> &'a str {
        let start = code
            .find(&format!("fn {name}("))
            .unwrap_or_else(|| panic!("fn {name} not found"));
        let open = start + code[start..].find('{').expect("body");
        let mut depth = 0usize;
        for (i, c) in code[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return &code[start..open + i + 1];
                    }
                }
                _ => {}
            }
        }
        panic!("fn {name} is not closed");
    }

    /// ITA22: the disarm handler checks the `IntruderDisarm` purpose.
    #[test]
    fn test_ia1c_disarm_checks_its_own_purpose() {
        let handlers = code(HANDLERS);
        assert!(
            handlers.contains("ChallengePurpose::IntruderDisarm"),
            "{HANDLERS} must issue and check ChallengePurpose::IntruderDisarm"
        );
        assert!(
            handlers.contains("check_assertion("),
            "{HANDLERS} checks the disarm assertion"
        );
    }

    /// ITA21 (D5, Q7): the arm handler (the one function naming `ACTION_INTRUDER_ARM`) never
    /// checks an assertion and never refuses on the kill switch.
    #[test]
    fn test_ia1c_arm_handler_has_no_passkey_and_no_kill_switch_refusal() {
        let handlers = code(HANDLERS);
        let arm: Vec<String> = functions(&handlers)
            .into_iter()
            .filter(|f| f.contains("ACTION_INTRUDER_ARM"))
            .collect();
        assert_eq!(
            arm.len(),
            1,
            "exactly one arm handler in {HANDLERS} names ACTION_INTRUDER_ARM"
        );
        let arm = &arm[0];
        for forbidden in [
            "check_assertion",
            "kill_switch",
            "ChallengePurpose",
            "read_request_body",
        ] {
            assert!(
                !arm.contains(forbidden),
                "the arm handler must not use {forbidden}:\n{arm}"
            );
        }
        assert!(
            arm.contains("check_intruder_arm_csrf"),
            "the arm handler checks its CSRF rules"
        );
    }

    /// §1c.2 step 4: `write_state(` appears in `intruder.rs` (the phone API writes the state
    /// file) and only inside `spawn_blocking` (it fsyncs and checks directories).
    #[test]
    fn test_ia1c_engine_writes_the_state_file_on_the_blocking_pool() {
        let engine = code(ENGINE);
        let mut found = 0usize;
        for (pos, _) in engine.match_indices("write_state(") {
            found += 1;
            let before = &engine[..pos];
            let spawn = before
                .rfind("spawn_blocking")
                .unwrap_or_else(|| panic!("{ENGINE}: write_state( outside spawn_blocking"));
            let between = &before[spawn..];
            assert!(
                between.len() < 400 && !between.contains("fn "),
                "{ENGINE}: write_state( must be inside the spawn_blocking closure:\n{between}"
            );
        }
        assert!(found >= 1, "{ENGINE} writes the state file for the phone");
        assert!(
            engine.contains("set_armed_from_phone"),
            "{ENGINE} exposes the serialized phone API"
        );
        assert!(
            engine.contains("INTRUDER_ROUTE_LOCK_WAIT_MS"),
            "{ENGINE} bounds the wait for the transition lock"
        );
    }

    /// F4: `accepts_body` lists `INTRUDER_DISARM_PATH` and not `INTRUDER_ARM_PATH` (nor the
    /// options path).
    #[test]
    fn test_ia1c_accepts_body_lists_disarm_not_arm() {
        let routes = code(ROUTES);
        let body = fn_body(&routes, "accepts_body");
        assert!(
            body.contains("INTRUDER_DISARM_PATH"),
            "accepts_body lists INTRUDER_DISARM_PATH:\n{body}"
        );
        for absent in ["INTRUDER_ARM_PATH", "INTRUDER_DISARM_OPTIONS_PATH"] {
            assert!(
                !body.contains(absent),
                "accepts_body must not list {absent}"
            );
        }
        assert!(
            // Contract migration (GitHub #568): `/api/push/receipt` is the eleventh body route.
            // Contract migration (GitHub #839): `/api/locate` (#679) made twelve body routes and
            // `/api/intruder-alarm/threshold` makes thirteen.
            prose(ROUTES).contains("true exactly for the thirteen body routes"),
            "the accepts_body doc comment counts thirteen routes"
        );
        // Contract migration (GitHub #839): the threshold route takes a body, its options
        // route does not.
        assert!(
            body.contains("INTRUDER_THRESHOLD_PATH"),
            "accepts_body lists INTRUDER_THRESHOLD_PATH:\n{body}"
        );
        assert!(
            !body.contains("INTRUDER_THRESHOLD_OPTIONS_PATH"),
            "accepts_body must not list INTRUDER_THRESHOLD_OPTIONS_PATH"
        );
    }

    /// Test 36: the per-session cap of the disarm pool is matched explicitly.
    #[test]
    fn test_ia1c_challenge_cap_arm_is_explicit() {
        let challenge = code(CHALLENGE);
        assert!(
            challenge.contains(
                "ChallengePurpose::IntruderDisarm => MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES"
            ),
            "{CHALLENGE} matches the IntruderDisarm cap explicitly"
        );
        // Contract migration (GitHub #839): the formula counted from `pool_of` (8 authenticated,
        // 8 tailnet caller-bound, 6 Funnel per-session pools), and the explicit threshold arm.
        assert!(
            prose(CHALLENGE).contains(
                "8 × MAX_PENDING_CHALLENGES + 8 × MAX_PENDING_TAILNET_CHALLENGES + \
                 6 × MAX_PENDING_CHALLENGES × MAX_WEB_SESSIONS + MAX_PENDING_ANONYMOUS_LOGIN_CHALLENGES"
            ),
            "{CHALLENGE} store-size doc formula (GitHub #839, spec §7.2)"
        );
        assert!(
            challenge.contains(
                "ChallengePurpose::IntruderThreshold => MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES"
            ),
            "{CHALLENGE} matches the IntruderThreshold cap explicitly (a separate arm)"
        );
    }

    /// The `<section class="card intruder" …>` of the page (to its `</section>`).
    fn intruder_section(html: &str) -> &str {
        let open = "<section class=\"card intruder fold\">";
        let start = html
            .find(open)
            .unwrap_or_else(|| panic!("{INDEX} has `{open}`"));
        let end = start + html[start..].find("</section>").expect("closed section");
        &html[start..end]
    }

    /// Test 38 (ITA23): the card is placed after "Find my PC", has no `id` and carries the
    /// fixed classes; `app.js` finds every node through `intruderSection.querySelector`.
    ///
    /// Owner-approved contract migration (2026-12-25, GitHub #921 section 12). Before: a hidden card
    /// that was one live region. Now: a row of Protect that opens; its state, its alert and its
    /// answers are three small live regions or lines, so a screen reader hears what changed only.
    #[test]
    fn test_ia1c_card_markup_is_class_only() {
        let html = read(INDEX);
        let section = intruder_section(&html);
        let ring = html
            .find("<section class=\"card ring fold\">")
            .expect("the ring card");
        assert!(
            html.find(section).unwrap() > ring,
            "the intruder card follows the Find my PC card"
        );
        assert!(!section.contains(" id="), "no new element id: {section}");
        assert!(
            section.contains("<h2><button class=\"row\" type=\"button\" aria-expanded=\"false\">")
                && section.contains("<span class=\"row-title\">Intruder alarm</span>"),
            "{section}"
        );
        for live in ["intruder-banner", "intruder-feedback"] {
            assert!(
                section
                    .lines()
                    .any(|line| line.contains(live) && line.contains("role=\"status\"")),
                "a screen reader hears .{live}"
            );
        }
        for class in [
            "intruder-state",
            "intruder-reason",
            "intruder-banner",
            "intruder-arm",
            "intruder-disarm",
            "intruder-stop",
            "intruder-feedback",
            "intruder-hint",
        ] {
            assert!(section.contains(class), "class {class} in the card");
        }
        let app = read(APP_JS);
        assert!(
            app.contains("document.querySelector(\"section.intruder\")"),
            "{APP_JS} finds the card by class"
        );
        for class in [
            "intruder-state",
            "intruder-reason",
            "intruder-banner",
            "intruder-arm",
            "intruder-disarm",
            "intruder-stop",
            "intruder-feedback",
        ] {
            assert!(
                app.contains(&format!("intruderSection.querySelector(\".{class}\")")),
                "{APP_JS} finds .{class} inside the card"
            );
        }
    }

    /// The fixed English strings of the alarm; `{…}` marks a value inserted by the page, so each
    /// literal piece between them must be present.
    ///
    /// Owner-approved contract migration (2026-12-25, GitHub #921 section 12): the words of the
    /// approved screen, exact (Annex A). The seven reasons and the results that say why nothing
    /// changed keep their words; every case of before still has one sentence of its own.
    const CARD_TEXTS: &[&str] = &[
        "\"Off\"",
        "It rings for 30 seconds. A closed lid or a switched-off PC cannot ring.",
        "Someone typed {threshold} on the lock screen. ",
        "The PC rings at full volume.",
        "Wrong passwords so far: {count}",
        "Armed, but it cannot ring now",
        "soos is turned off on the PC (/etc/soos/disabled); the alarm stays silent until it is turned back on.",
        "The PC cannot play sound right now.",
        "Failed-password alerts are not working on the PC.",
        "The PC is still reading its journal.",
        "The lock screen is not monitored (lock_screen_programs in remote.toml).",
        "The lock screen does not tell the system it is locked, so its passwords are not counted.",
        "The alarm stopped working on the PC; restart soos-remote.",
        "\"Starting\"",
        "Ringing, {remaining_s} s left",
        "The saved setting could not be read. The alarm is treated as off.",
        "Arm the alarm",
        "Disarm the alarm",
        "Stop the sound",
        "Armed: {threshold}",
        "Armed.",
        "Already armed.",
        "The alarm is off",
        "Disarmed. The alarm stopped, but the previous volume could not be restored yet.",
        "Already off.",
        "The PC could not save the setting; nothing changed.",
        "The alarm is not available on the PC right now; nothing changed, try again.",
        "The intruder alarm is off on the PC (intruder_alarm in remote.toml).",
        "The sound stopped. Still armed",
        "The alarm is not ringing.",
        "Counted on the lock screen only",
        // Part 2b (§2b.5, test 21): the `flashing` state and the hint sentence.
        "It went off, the screen flashes",
        "The sound is over. The lock screen flashes until you disarm the alarm or unlock the PC.",
        "Disarming stops the alarm. It never unlocks the PC.",
        "The PC no longer rings after wrong passwords.",
        " It stays locked.",
    ];

    /// Test 38 (ITA23): every intruder string is in the fixed tables of `app.js` or the page,
    /// the singular text for threshold 1 exists, no `innerHTML`, the disarm prompt key exists,
    /// the phone routes and actions are named, and the stop goes through `/api/ring/stop` with
    /// `ring-stop` (no intruder stop route).
    #[test]
    fn test_ia1c_card_strings_prompt_and_routes() {
        let app = read(APP_JS);
        let html = read(INDEX);
        for text in CARD_TEXTS {
            let mut rest = *text;
            while !rest.is_empty() {
                let (piece, tail) = match rest.find('{') {
                    Some(open) => {
                        let close = rest[open..].find('}').expect("closed placeholder") + open;
                        (&rest[..open], &rest[close + 1..])
                    }
                    None => (rest, ""),
                };
                if !piece.trim().is_empty() {
                    assert!(
                        app.contains(piece) || html.contains(piece),
                        "the card text piece `{piece}` (of `{text}`) is in {APP_JS} or {INDEX}"
                    );
                }
                rest = tail;
            }
        }
        assert!(!app.contains("innerHTML"), "{APP_JS} never uses innerHTML");
        assert!(
            app.contains("intruderDisarm: \"Disarm the alarm\","),
            "PASSKEY_TITLES.intruderDisarm"
        );
        assert!(
            app.contains("purpose: \"intruderDisarm\","),
            "the disarm shows its prompt"
        );
        // The singular of every counted sentence.
        assert!(app.contains("return plural(count, \"wrong password\");"));
        assert!(app.contains("return count + \" \" + word + (count === 1 ? \"\" : \"s\");"));
        for needle in [
            "/api/intruder-alarm/arm",
            "\"intruder-arm\"",
            "/api/auth/intruder-alarm/disarm/options",
            "\"intruder-disarm-options\"",
            "/api/intruder-alarm/disarm",
            "\"intruder-disarm\"",
            "/api/ring/stop",
            "\"ring-stop\"",
        ] {
            assert!(app.contains(needle), "{APP_JS} names {needle}");
        }
        assert!(
            !app.contains("/api/intruder-alarm/stop"),
            "the stop goes through the ring stop, not an intruder stop route"
        );
    }
}

/// Part 2: the screen vignette (spec §2.4, §2.6 tests 13 to 18, Revisions 5 to 7b; matrix
/// ITA27, ITA29, ITA30). Text only: `tests/invariants` takes no dependency on
/// `soos-intruder` (it would break `test_ia1b_only_remote_and_gui_depend_on_intruder`), so
/// the constants are read from the crate's sources with their exact line shapes.
mod ia2 {
    use crate::remote_companion_contract::{
        production_part, read, remote_family_rust_files, strip_comments,
    };

    const DOC: &str = "Docs/LOCKSCREEN_WIDGET.md";
    const LIB: &str = "crates/intruder/src/lib.rs";
    const SIGNAL: &str = "crates/intruder/src/alarm_signal.rs";
    const ENGINE: &str = "crates/remote/src/intruder.rs";
    const SECTION_12: &str = "## 12. Intruder alarm vignette (quickshell)";
    const SECTION_11: &str = "## 11. GNOME Shell";

    /// The value `N` of the line `pub const {name}: {ty} = N;` of `rel` (exact shape; a
    /// missing or reshaped line fails).
    fn const_line(rel: &str, name: &str, ty: &str) -> String {
        let prefix = format!("pub const {name}: {ty} = ");
        let src = read(rel);
        let values: Vec<String> = src
            .lines()
            .map(str::trim)
            .filter_map(|l| l.strip_prefix(prefix.as_str()))
            .map(|rest| {
                rest.strip_suffix(';')
                    .unwrap_or_else(|| panic!("{rel}: `{prefix}…` must end with `;`: {rest}"))
                    .to_string()
            })
            .collect();
        assert_eq!(
            values.len(),
            1,
            "{rel} must define `{prefix}N;` exactly once (exact line shape)"
        );
        values[0].clone()
    }

    fn const_u64(rel: &str, name: &str) -> u64 {
        let value = const_line(rel, name, "u64");
        value
            .parse()
            .unwrap_or_else(|_| panic!("{rel}: {name} = {value} is not a plain integer"))
    }

    fn const_usize(rel: &str, name: &str) -> usize {
        let value = const_line(rel, name, "usize");
        value
            .parse()
            .unwrap_or_else(|_| panic!("{rel}: {name} = {value} is not a plain integer"))
    }

    fn const_str(rel: &str, name: &str) -> String {
        let value = const_line(rel, name, "&str");
        value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .unwrap_or_else(|| panic!("{rel}: {name} = {value} is not a plain string literal"))
            .to_string()
    }

    /// Section 12 of the doc (to the next `## ` heading), appended after section 11.
    fn section_12() -> String {
        let doc = read(DOC);
        let start = doc
            .find(SECTION_12)
            .unwrap_or_else(|| panic!("{DOC} must have the section `{SECTION_12}`"));
        let eleven = doc
            .find(SECTION_11)
            .unwrap_or_else(|| panic!("{DOC} keeps `{SECTION_11}`"));
        assert!(start > eleven, "section 12 is appended after section 11");
        let body_start = start + SECTION_12.len();
        let end = doc[body_start..]
            .find("\n## ")
            .map_or(doc.len(), |i| body_start + i);
        doc[start..end].to_string()
    }

    /// Every fenced ```qml block of section 12, joined.
    fn snippet() -> String {
        let section = section_12();
        let mut out = String::new();
        let mut rest = section.as_str();
        while let Some(open) = rest.find("```qml\n") {
            let body = &rest[open + "```qml\n".len()..];
            let close = body.find("```").expect("closed qml block");
            out.push_str(&body[..close]);
            out.push('\n');
            rest = &body[close + 3..];
        }
        assert!(!out.is_empty(), "section 12 holds the qml snippet");
        out
    }

    /// The integers of the array on the line holding `name: [`.
    fn qml_array(snippet: &str, name: &str) -> Vec<u64> {
        let needle = format!("{name}: [");
        let line = snippet
            .lines()
            .find(|l| l.contains(&needle))
            .unwrap_or_else(|| panic!("the snippet defines `{needle}…]`"));
        let open = line.find(&needle).unwrap() + needle.len();
        let close = open + line[open..].find(']').expect("closed array");
        line[open..close]
            .split(',')
            .map(|n| {
                n.trim()
                    .parse()
                    .unwrap_or_else(|_| panic!("`{name}` holds integers only: {line}"))
            })
            .collect()
    }

    /// Test 13 (ITA29): the strobe table of the snippet equals `[ON, OFF] × FLASHES` with the
    /// last OFF replaced by `OFF + PAUSE`, read from `crates/intruder/src/lib.rs`; its length
    /// is `2 × FLASHES` and its sum `STROBE_PERIOD_MS`; the reduced-motion switch is present.
    #[test]
    fn test_ia2_snippet_strobe_matches_the_intruder_constants() {
        let on = const_u64(LIB, "STROBE_FLASH_ON_MS");
        let off = const_u64(LIB, "STROBE_FLASH_OFF_MS");
        let flashes = const_u64(LIB, "STROBE_FLASHES_PER_BURST");
        let pause = const_u64(LIB, "STROBE_BURST_PAUSE_MS");
        let period = const_u64(LIB, "STROBE_PERIOD_MS");
        let mut table = Vec::new();
        for _ in 0..flashes {
            table.push(on);
            table.push(off);
        }
        *table.last_mut().expect("at least one flash") = off + pause;

        let snippet = snippet();
        let steps = qml_array(&snippet, "soosAlarmStrobeSteps");
        assert_eq!(steps, table, "soosAlarmStrobeSteps");
        assert_eq!(steps.len() as u64, 2 * flashes);
        assert_eq!(steps.iter().sum::<u64>(), period);

        assert_eq!(
            qml_array(&snippet, "soosAlarmReducedSteps"),
            [500, 500],
            "the 1 Hz reduced-motion pulse"
        );
        for needle in [
            "readonly property var soosAlarmReducedSteps: [500, 500]",
            "readonly property bool soosAlarmReduced: Quickshell.env(\"SOOS_REDUCE_MOTION\") === \"1\"",
            "readonly property var soosAlarmSteps: soosAlarmReduced ? soosAlarmReducedSteps : soosAlarmStrobeSteps",
        ] {
            assert!(snippet.contains(needle), "the snippet has `{needle}`");
        }
    }

    /// The TTL of `alarm_signal.rs`, read as text: the line
    /// `pub const ALARM_SIGNAL_TTL_MS: u64 = ALARM_DURATION_S as u64 * 1000 + 5000; // N` with
    /// `ALARM_DURATION_S` from `lib.rs`; the trailing `N` must equal the computed value.
    fn ttl_ms() -> u64 {
        let prefix =
            "pub const ALARM_SIGNAL_TTL_MS: u64 = ALARM_DURATION_S as u64 * 1000 + 5000; // ";
        let src = read(SIGNAL);
        let lines: Vec<&str> = src
            .lines()
            .map(str::trim)
            .filter(|l| l.starts_with(prefix))
            .collect();
        assert_eq!(
            lines.len(),
            1,
            "{SIGNAL} keeps the TTL line shape `{prefix}N`"
        );
        let commented: u64 = lines[0][prefix.len()..]
            .replace('_', "")
            .trim()
            .parse()
            .expect("the TTL comment is an integer");
        let duration: u64 = const_line(LIB, "ALARM_DURATION_S", "u16")
            .parse()
            .expect("ALARM_DURATION_S is a plain integer");
        assert_eq!(
            commented,
            duration * 1000 + 5000,
            "{SIGNAL}: the TTL comment"
        );
        commented
    }

    /// Test 14 (ITA29), migrated by Part 2b test 19 (§2b.9; ITA33): the snippet reads
    /// `ALARM_SIGNAL_FILE_NAME` with the keys of the v2 signal, the skew
    /// `ALARM_SIGNAL_SKEW_MS`, the TTL bound relative to the last refresh and the size bound
    /// `MAX_ALARM_SIGNAL_BYTES`, read from `crates/intruder/src/alarm_signal.rs`; the version
    /// line is `pub const ALARM_SIGNAL_VERSION: u32 = 2;`; nothing of v1 is left.
    #[test]
    fn test_ia2_snippet_reads_the_signal_contract() {
        let name = const_str(SIGNAL, "ALARM_SIGNAL_FILE_NAME");
        let skew = const_u64(SIGNAL, "ALARM_SIGNAL_SKEW_MS");
        let max = const_usize(SIGNAL, "MAX_ALARM_SIGNAL_BYTES");
        let ttl = ttl_ms();
        assert_eq!(name, "soos-intruder-alarm.json");
        assert_eq!(
            const_line(SIGNAL, "ALARM_SIGNAL_VERSION", "u32"),
            "2",
            "pub const ALARM_SIGNAL_VERSION: u32 = 2;"
        );
        let snippet = snippet();
        assert!(
            snippet.contains(&format!("\"/{name}\"")),
            "the snippet names {name}"
        );
        for needle in [
            "s.v === 2".to_string(),
            "s.flash === true".to_string(),
            "typeof s.refreshed_unix_ms === \"number\"".to_string(),
            "typeof s.until_unix_ms === \"number\"".to_string(),
            format!("now >= soosAlarmRefreshed - {skew}"),
            "now < soosAlarmUntil".to_string(),
            format!("now < soosAlarmRefreshed + {ttl}"),
            format!("text.length <= {max}"),
        ] {
            assert!(snippet.contains(&needle), "the snippet has `{needle}`");
        }
        for gone in [
            "soosAlarmStarted",
            "ringing",
            "started_unix_ms",
            "s.v === 1",
        ] {
            assert!(!snippet.contains(gone), "the v2 snippet has no `{gone}`");
        }
    }

    /// Test 15 (ITA29, V3): the vignette never takes input and keeps a transparent centre;
    /// the reader and strobe logic is pinned exactly (signal v2 since Part 2b test 19).
    #[test]
    fn test_ia2_snippet_never_takes_input_and_pins_its_logic() {
        let snippet = snippet();
        for needle in [
            "enabled: false",
            "focus: false",
            "activeFocusOnTab: false",
            "z: 1000",
            "Qt.rgba(1, 0, 0, 0)",
            "0.18",
            "soosAlarmStep % 2 === 0",
            // Part 2b test 19 (§2b.9): the window is relative to the last refresh.
            "now >= soosAlarmRefreshed - 1000",
            "now < soosAlarmUntil",
            // Auditor constraint C17 (V2): a forged expiry is capped at refreshed + 35 s.
            "now < soosAlarmRefreshed + 35000",
            "property real soosAlarmRefreshed: 0",
        ] {
            assert!(snippet.contains(needle), "the snippet has `{needle}`");
        }
    }

    /// Test 16 (ITA29, F2-e): no `MouseArea`, and nothing a Nix indented string treats as
    /// special (`${`, `''`).
    #[test]
    fn test_ia2_snippet_has_no_mouse_area_and_pastes_into_nix() {
        let snippet = snippet();
        for forbidden in ["MouseArea", "${", "''"] {
            assert!(
                !snippet.contains(forbidden),
                "the snippet must not contain `{forbidden}`"
            );
        }
    }

    /// Test 17 (ITA30, Q9, V6): section 12 carries the photosensitivity warning and its
    /// mitigation.
    #[test]
    fn test_ia2_section_warns_about_photosensitivity() {
        let section = section_12();
        for needle in ["WCAG 2.3.1", "SOOS_REDUCE_MOTION=1", "1 Hz"] {
            assert!(section.contains(needle), "section 12 names `{needle}`");
        }
    }

    /// The span of the body of `fn name` in `code` (signature to matching brace).
    fn fn_span(code: &str, name: &str) -> (usize, usize) {
        let start = code
            .find(&format!("fn {name}("))
            .unwrap_or_else(|| panic!("fn {name} not found"));
        let open = start + code[start..].find('{').expect("body");
        let mut depth = 0usize;
        for (i, c) in code[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return (start, open + i + 1);
                    }
                }
                _ => {}
            }
        }
        panic!("fn {name} is not closed");
    }

    /// Test 18 (ITA27): `write_alarm_signal(` appears in `crates/remote/src` only in
    /// `intruder.rs` (`FileLight`), and `.show(` only inside `fn sync_light` (the one sync
    /// point of the light).
    #[test]
    fn test_ia2_signal_written_only_by_file_light_and_shown_only_by_sync_light() {
        let mut writers = Vec::new();
        let mut showers = Vec::new();
        for (rel, content) in remote_family_rust_files() {
            let code = strip_comments(production_part(&content));
            if code.contains("write_alarm_signal(") {
                writers.push(rel.clone());
            }
            if code.contains(".show(") {
                showers.push(rel);
            }
        }
        assert_eq!(writers, [ENGINE], "write_alarm_signal( callers");
        assert_eq!(showers, [ENGINE], ".show( callers");
        let engine = strip_comments(production_part(&read(ENGINE)));
        let (start, end) = fn_span(&engine, "sync_light");
        let mut found = 0usize;
        for (pos, _) in engine.match_indices(".show(") {
            found += 1;
            assert!(
                (start..end).contains(&pos),
                "{ENGINE}: `.show(` outside fn sync_light at byte {pos}"
            );
        }
        assert!(found >= 1, "sync_light shows the light");
    }
}

/// Part 2b: the flash until disarm or unlock (spec §2b.3, §2b.4, §2b.7 test 20, §2b.8 V10;
/// matrix ITA33, ITA34). Text only, like `ia2`.
mod ia2b {
    use crate::remote_companion_contract::{
        production_part, read, remote_family_rust_files, strip_comments,
    };

    const SIGNAL: &str = "crates/intruder/src/alarm_signal.rs";
    const ENGINE: &str = "crates/remote/src/intruder.rs";
    const HANDLERS: &str = "crates/remote/src/server/intruder_handlers.rs";
    const WIDGET_DOC: &str = "Docs/LOCKSCREEN_WIDGET.md";
    const COMPANION_DOC: &str = "Docs/REMOTE_COMPANION.md";
    const NEVER_UNLOCKS: &str = "Disarming never unlocks the PC.";

    /// The section of `doc` that starts with the heading line beginning with `heading`, to the
    /// next heading of the same level.
    fn section(rel: &str, heading: &str) -> String {
        let doc = read(rel);
        let start = doc
            .find(heading)
            .unwrap_or_else(|| panic!("{rel} has the heading `{heading}…`"));
        let level = heading.split(' ').next().unwrap_or("##");
        let marker = format!("\n{level} ");
        let body = start + heading.len();
        let end = doc[body..].find(&marker).map_or(doc.len(), |i| body + i);
        doc[start..end].to_string()
    }

    /// The span of the body of `fn name` in `code` (signature to matching brace).
    fn fn_body<'a>(code: &'a str, name: &str) -> &'a str {
        let start = code
            .find(&format!("fn {name}("))
            .unwrap_or_else(|| panic!("fn {name} not found"));
        let open = start + code[start..].find('{').expect("body");
        let mut depth = 0usize;
        for (i, c) in code[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return &code[start..=open + i];
                    }
                }
                _ => {}
            }
        }
        panic!("fn {name} is not closed");
    }

    /// Test 20 (ITA34, V10): `LOCKSCREEN_WIDGET.md` §12 and the "Intruder alarm" section of
    /// `REMOTE_COMPANION.md` say that disarming never unlocks the PC; §12 says the flash lasts
    /// until the alarm is disarmed or the PC is unlocked.
    #[test]
    fn test_ia2b_docs_say_disarm_never_unlocks() {
        let widget = section(WIDGET_DOC, "## 12. Intruder alarm vignette (quickshell)");
        assert!(
            widget.contains(NEVER_UNLOCKS),
            "{WIDGET_DOC} §12 says `{NEVER_UNLOCKS}`"
        );
        assert!(
            widget.contains("until the alarm is disarmed or the PC is unlocked"),
            "{WIDGET_DOC} §12 warning names how the flash ends"
        );
        let companion = section(COMPANION_DOC, "## 2n. Intruder alarm");
        assert!(
            companion.contains(NEVER_UNLOCKS),
            "{COMPANION_DOC} \"Intruder alarm\" says `{NEVER_UNLOCKS}`"
        );
        assert!(
            companion.contains("`flashing`"),
            "{COMPANION_DOC} \"Intruder alarm\" names the status value `flashing`"
        );
    }

    /// Test 20 (ITA33): `alarm_signal.rs` has the exact heartbeat line and the compile-time
    /// assert that three missed heartbeats fit in the TTL.
    #[test]
    fn test_ia2b_signal_has_the_heartbeat_constant_and_assert() {
        let src = read(SIGNAL);
        let lines: Vec<&str> = src.lines().map(str::trim).collect();
        assert_eq!(
            lines
                .iter()
                .filter(|l| **l == "pub const ALARM_SIGNAL_REFRESH_MS: u64 = 10_000;")
                .count(),
            1,
            "{SIGNAL} has `pub const ALARM_SIGNAL_REFRESH_MS: u64 = 10_000;` once"
        );
        assert!(
            lines.iter().any(|l| l.starts_with(
                "const _: () = assert!(ALARM_SIGNAL_REFRESH_MS * 3 < ALARM_SIGNAL_TTL_MS);"
            )),
            "{SIGNAL} asserts `ALARM_SIGNAL_REFRESH_MS * 3 < ALARM_SIGNAL_TTL_MS` at compile time"
        );
    }

    /// Test 20 (ITA31, ITA35): `sync_light` computes `desired` from `flashing()` of the
    /// machine and no longer from the ring phase or the ring owner; it is the only caller of
    /// `.refresh(` in `crates/remote/src`.
    #[test]
    fn test_ia2b_sync_light_follows_the_flashing_flag() {
        let engine = strip_comments(production_part(&read(ENGINE)));
        let body = fn_body(&engine, "sync_light");
        assert!(
            body.contains(".flashing()"),
            "{ENGINE}: sync_light reads the machine's flashing(): {body}"
        );
        for gone in ["RingOwner::Intruder", ".owner()", "Phase::Ringing"] {
            assert!(
                !body.contains(gone),
                "{ENGINE}: sync_light no longer depends on `{gone}`"
            );
        }
        assert!(body.contains(".refresh("), "sync_light sends the heartbeat");
        let mut refreshers = Vec::new();
        for (rel, content) in remote_family_rust_files() {
            let code = strip_comments(production_part(&content));
            if code.contains(".refresh(") && rel.starts_with("crates/remote/src") {
                refreshers.push(rel);
            }
        }
        assert_eq!(
            refreshers,
            [ENGINE],
            "`.refresh(` callers in crates/remote/src"
        );
    }

    /// V10 (§2b.8): no disarm path can unlock the PC: the engine and the intruder handlers
    /// never call logind's `unlock_session`.
    #[test]
    fn test_ia2b_disarm_never_calls_unlock() {
        for rel in [ENGINE, HANDLERS] {
            let code = strip_comments(production_part(&read(rel)));
            for forbidden in ["unlock_session(", "UnlockSession"] {
                assert!(
                    !code.contains(forbidden),
                    "{rel} must never call `{forbidden}`"
                );
            }
        }
    }
}

/// Part 4 (GitHub #743, spec §4.6 tests 25–29, matrix ITA43–ITA46 and ITA48), text
/// only like `ia2`: the vignette constants of `soos-lockstatus` tied to the §12 snippet, the
/// forbid-unsafe count of project-facts tied to the list, the read-only adapters, and the
/// hyprlock section 13 of `Docs/LOCKSCREEN_WIDGET.md` (0.5 Hz blink), and the strobe scheduling
/// of `soos-lock-widget` (test 28, PR 4b).
mod ia4 {
    use crate::remote_companion_contract::{production_part, read, strip_comments, workspace_root};

    const ALARM: &str = "crates/lockstatus/src/alarm.rs";
    const DOC: &str = "Docs/LOCKSCREEN_WIDGET.md";
    const FACTS: &str = ".agents/skills/dev-workflow/references/project-facts.md";
    const INVARIANTS_LIB: &str = "tests/invariants/src/lib.rs";
    const HYPRLOCK_CONF: &str = "packaging/lockscreen/hyprlock-soos.conf";
    const SECTION_12: &str = "## 12. Intruder alarm vignette (quickshell)";
    const SECTION_13: &str = "## 13. Intruder alarm vignette on other lockers";

    /// The `## ` section of `doc` starting at `heading`, to the next `## ` heading.
    fn section(doc: &str, heading: &str) -> String {
        let start = doc
            .find(heading)
            .unwrap_or_else(|| panic!("{DOC} must have the section `{heading}`"));
        let body = start + heading.len();
        let end = doc[body..].find("\n## ").map_or(doc.len(), |i| body + i);
        doc[start..end].to_string()
    }

    /// The `### ` subsection of `section` whose heading starts with `prefix`, to the next
    /// `### ` heading.
    fn subsection(section: &str, prefix: &str) -> String {
        let start = section
            .find(&format!("\n{prefix}"))
            .unwrap_or_else(|| panic!("section 13 must have a subsection `{prefix}…`"))
            + 1;
        let body = start + prefix.len();
        let end = section[body..]
            .find("\n### ")
            .map_or(section.len(), |i| body + i);
        section[start..end].to_string()
    }

    /// Every fenced ```qml block of section 12, joined.
    fn qml_snippet() -> String {
        let section = section(&read(DOC), SECTION_12);
        let mut out = String::new();
        let mut rest = section.as_str();
        while let Some(open) = rest.find("```qml\n") {
            let body = &rest[open + "```qml\n".len()..];
            let close = body.find("```").expect("closed qml block");
            out.push_str(&body[..close]);
            out.push('\n');
            rest = &body[close + 3..];
        }
        assert!(!out.is_empty(), "section 12 holds the qml snippet");
        out
    }

    /// Production `.rs` files directly under `crates/<name>/src`, comments stripped.
    fn production_sources(name: &str) -> Vec<(String, String)> {
        let dir = workspace_root().join("crates").join(name).join("src");
        let mut out = Vec::new();
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "rs") {
                let file = path.file_name().unwrap().to_string_lossy().into_owned();
                let src = std::fs::read_to_string(&path).unwrap();
                out.push((file, strip_comments(production_part(&src))));
            }
        }
        assert!(!out.is_empty(), "crates/{name}/src has Rust files");
        out
    }

    /// Test 25 (ITA45): the three vignette constants of `alarm.rs` keep their exact line shapes,
    /// and the §12 qml snippet uses the same fraction and edge colour.
    #[test]
    fn test_ia4_vignette_constants_match_the_quickshell_snippet() {
        let alarm = read(ALARM);
        let lines: Vec<&str> = alarm.lines().map(str::trim).collect();
        for exact in [
            "pub const VIGNETTE_BAND_FRACTION: f32 = 0.18;",
            "pub const VIGNETTE_EDGE_ALPHA: f32 = 0.85;",
            "pub const VIGNETTE_RGB: (u8, u8, u8) = (255, 0, 0);",
        ] {
            assert_eq!(
                lines.iter().filter(|l| **l == exact).count(),
                1,
                "{ALARM} must hold exactly once the line `{exact}`"
            );
        }
        let snippet = qml_snippet();
        assert!(
            snippet.contains("Math.min(width, height) * 0.18"),
            "the §12 snippet's band fraction is 0.18"
        );
        assert!(
            snippet.contains("Qt.rgba(1, 0, 0, 0.85)"),
            "the §12 snippet's edge colour is Qt.rgba(1, 0, 0, 0.85)"
        );
    }

    /// Test 26 (ITA48, spec §4.5.2): the integer of "(N crates" in project-facts equals the
    /// number of entries of `business_crates` in `test_business_crates_forbid_unsafe_code`.
    #[test]
    fn test_ia4_project_facts_forbid_unsafe_count_matches_the_list() {
        let lib = read(INVARIANTS_LIB);
        let start = lib
            .find("let business_crates = [")
            .expect("the business_crates list");
        let end = start + lib[start..].find("];").expect("the end of the list");
        let entries = strip_comments(&lib[start..end])
            .lines()
            .map(str::trim)
            .filter(|l| l.starts_with('"'))
            .count();
        assert!(entries >= 31, "the list has {entries} entries");

        let facts = read(FACTS);
        let mut counts = Vec::new();
        let mut rest = facts.as_str();
        while let Some(i) = rest.find(" crates") {
            let head = &rest[..i];
            let digits: String = head
                .chars()
                .rev()
                .take_while(char::is_ascii_digit)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            if !digits.is_empty() && head[..head.len() - digits.len()].ends_with('(') {
                counts.push(digits.parse::<usize>().unwrap());
            }
            rest = &rest[i + " crates".len()..];
        }
        assert_eq!(
            counts.len(),
            1,
            "{FACTS} states the forbid-unsafe count once as `(N crates`: {counts:?}"
        );
        assert_eq!(
            counts[0], entries,
            "{FACTS} says ({} crates but business_crates has {entries} entries",
            counts[0]
        );
        assert!(
            facts.contains("`lights` since GitHub #743"),
            "{FACTS} names `lights` in the forbid-unsafe list"
        );
    }

    /// Test 27 (ITA44): the adapters only read the signal: `read_alarm_signal(` appears in
    /// `crates/lockstatus/src` only in `alarm.rs`, never in `crates/lock-widget/src`;
    /// `write_alarm_signal(` in neither; `alarm.rs` opens nothing for writing.
    #[test]
    fn test_ia4_lock_adapters_never_write_the_signal() {
        let lockstatus = production_sources("lockstatus");
        let readers: Vec<&str> = lockstatus
            .iter()
            .filter(|(_, code)| code.contains("read_alarm_signal("))
            .map(|(file, _)| file.as_str())
            .collect();
        assert_eq!(
            readers,
            ["alarm.rs"],
            "read_alarm_signal( is called only in crates/lockstatus/src/alarm.rs"
        );
        for (file, code) in &lockstatus {
            assert!(
                !code.contains("write_alarm_signal("),
                "crates/lockstatus/src/{file} writes the signal"
            );
        }
        for (file, code) in production_sources("lock-widget") {
            for banned in ["read_alarm_signal(", "write_alarm_signal("] {
                assert!(
                    !code.contains(banned),
                    "crates/lock-widget/src/{file} calls {banned}"
                );
            }
        }
        let alarm = strip_comments(production_part(&read(ALARM)));
        for banned in [".write(true)", ".create(", "File::create", "fs::write"] {
            assert!(!alarm.contains(banned), "{ALARM} contains {banned}");
        }
    }

    /// Test 29 (ITA44, ITA45): section 13 of the lock-screen doc, after section 12, documents
    /// the hyprlock 0.5 Hz blink block and the honest limits table; the shipped hyprlock snippet
    /// is unchanged.
    #[test]
    fn test_ia4_lockscreen_doc_section_13_documents_hyprlock() {
        let doc = read(DOC);
        let twelve = doc.find(SECTION_12).expect("section 12 is kept");
        let thirteen = doc
            .find(SECTION_13)
            .unwrap_or_else(|| panic!("{DOC} must have the section `{SECTION_13}`"));
        assert!(thirteen > twelve, "section 13 comes after section 12");
        for anchor in ["### 12.1 ", "### 12.2 ", "### 12.3 ", "### 12.4 "] {
            let at = doc
                .find(anchor)
                .unwrap_or_else(|| panic!("section 12 keeps `{anchor}`"));
            assert!(at > twelve && at < thirteen, "{anchor} stays in section 12");
        }
        let section = section(&doc, SECTION_13);
        for word in ["WCAG 2.3.1", "SOOS_REDUCE_MOTION=1", "0.5 Hz"] {
            assert!(section.contains(word), "section 13 names {word}");
        }
        for prefix in ["### 13.1 ", "### 13.2 ", "### 13.3 ", "### 13.4 "] {
            let _ = subsection(&section, prefix);
        }
        let hyprlock = subsection(&section, "### 13.3 ");
        for needle in [
            "reload_time = 1",
            "soos-lockstatus --alarm-frame",
            "--on-path",
            "--off-path",
            "soos-lockstatus --alarm-svg",
            "--frame-size",
            "size =",
            "border_size = 0",
            "0.9.5",
            "not achievable",
            "0.5 Hz",
        ] {
            assert!(
                hyprlock.contains(needle),
                "section 13.3 contains `{needle}`"
            );
        }
        let limits = subsection(&section, "### 13.4 ");
        for row in [
            "| Flash pattern",
            "| Reduced motion",
            "| If the soos command fails",
        ] {
            assert!(limits.contains(row), "the limits table has the row `{row}`");
        }
        assert!(
            !read(HYPRLOCK_CONF).contains("alarm"),
            "{HYPRLOCK_CONF} stays unchanged (no alarm block)"
        );
    }

    const WIDGET_WAYLAND: &str = "crates/lock-widget/src/wayland.rs";
    const WIDGET_VIGNETTE: &str = "crates/lock-widget/src/vignette.rs";

    /// The body of `fn <name>(` in `code`, from its opening brace to the matching closing one.
    fn fn_body(code: &str, signature: &str) -> String {
        let start = code
            .find(signature)
            .unwrap_or_else(|| panic!("the source defines `{signature}`"));
        let open = start + code[start..].find('{').expect("a function body");
        let mut depth = 0usize;
        for (offset, c) in code[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return code[open..=open + offset].to_string();
                    }
                }
                _ => {}
            }
        }
        panic!("unbalanced body of `{signature}`");
    }

    /// Test 28 (ITA46, spec §4.3.2 and §4.3.3, PR 4b): the widget reads the alarm through
    /// `alarm_live` every `ALARM_WATCH_POLL_MS` and schedules the strobe on absolute deadlines
    /// (`TimeoutAction::ToInstant`) from the shared step table; `paint_vignette` only copies
    /// precomputed colours (no `vignette_alpha(` and no `mix(` in its body).
    #[test]
    fn test_ia4_lock_widget_strobes_on_absolute_deadlines_from_the_cache() {
        let wayland = strip_comments(production_part(&read(WIDGET_WAYLAND)));
        for needle in [
            "alarm_live(",
            "ALARM_WATCH_POLL_MS",
            "TimeoutAction::ToInstant",
        ] {
            assert!(
                wayland.contains(needle),
                "{WIDGET_WAYLAND} must contain `{needle}`"
            );
        }
        assert!(
            wayland.contains("strobe_steps") || wayland.contains("VignetteState"),
            "{WIDGET_WAYLAND} must drive the strobe from `strobe_steps` or `VignetteState`"
        );

        let vignette = strip_comments(production_part(&read(WIDGET_VIGNETTE)));
        let body = fn_body(&vignette, "pub fn paint_vignette(");
        for banned in ["vignette_alpha(", "mix("] {
            assert!(
                !body.contains(banned),
                "`paint_vignette` must paint from the cache only, not call `{banned}`"
            );
        }
    }
}

/// GitHub #839: the phone-set threshold (architect spec
/// `AI/architect_spec_intruder_threshold_phone.md` §3, §5, §9, §12; test contract §10 tests 44
/// to 47; matrix ITA70).
mod ia839 {
    use crate::remote_companion_contract::{production_part, read, rust_files, strip_comments};

    const THRESHOLD_FILE_LITERAL: &str = "\"remote-intruder-threshold.json\"";
    const ENGINE: &str = "crates/remote/src/intruder.rs";
    const APP_JS: &str = "crates/remote/assets/app.js";
    const INDEX: &str = "crates/remote/assets/index.html";

    /// The production `src/` Rust files of `crates/`, comments stripped: (path, code).
    fn production_sources() -> Vec<(String, String)> {
        rust_files("crates")
            .into_iter()
            .filter(|(rel, _)| rel.contains("/src/"))
            .map(|(rel, content)| {
                let code = strip_comments(production_part(&content));
                (rel, code)
            })
            .collect()
    }

    /// ITA70 (test 44): the literal `"remote-intruder-threshold.json"` lives only in
    /// `crates/intruder/src` (tests excluded).
    #[test]
    fn test_ia839_threshold_file_name_only_in_intruder_crate() {
        let mut owners: Vec<String> = production_sources()
            .into_iter()
            .filter(|(_, code)| code.contains(THRESHOLD_FILE_LITERAL))
            .map(|(rel, _)| rel)
            .collect();
        owners.sort();
        assert!(!owners.is_empty(), "the crate defines THRESHOLD_FILE_NAME");
        for rel in owners {
            assert!(
                rel.starts_with("crates/intruder/src/"),
                "{rel} must use soos_intruder::THRESHOLD_FILE_NAME"
            );
        }
    }

    /// ITA70 (test 45): `write_threshold(` appears in production sources only in
    /// `crates/intruder/src` and `crates/remote/src/intruder.rs` (the phone API, inside a
    /// `spawn_blocking` closure); never in the GUI, the lights or the lock-screen adapters.
    #[test]
    fn test_ia839_threshold_writers() {
        let mut writers: Vec<String> = production_sources()
            .into_iter()
            .filter(|(_, code)| code.contains("write_threshold("))
            .map(|(rel, _)| rel)
            .collect();
        writers.sort();
        for rel in &writers {
            assert!(
                rel.starts_with("crates/intruder/src/") || rel == ENGINE,
                "{rel} must not write the threshold file"
            );
            for forbidden in ["crates/gui/", "crates/lights/", "crates/lockstatus/"] {
                assert!(!rel.starts_with(forbidden), "{rel} must not write it");
            }
        }
        assert!(
            writers.iter().any(|rel| rel == ENGINE),
            "{ENGINE} writes the threshold file for the phone: {writers:?}"
        );
        let engine = strip_comments(production_part(&read(ENGINE)));
        for (pos, _) in engine.match_indices("write_threshold(") {
            let before = &engine[..pos];
            let spawn = before
                .rfind("spawn_blocking")
                .unwrap_or_else(|| panic!("{ENGINE}: write_threshold( outside spawn_blocking"));
            let between = &before[spawn..];
            assert!(
                between.len() < 400 && !between.contains("fn "),
                "{ENGINE}: write_threshold( must be inside the spawn_blocking closure:\n{between}"
            );
        }
        assert!(
            engine.contains("set_threshold_from_phone"),
            "{ENGINE} exposes the serialized phone API"
        );
    }

    /// The `<section class="card intruder" …>` of the page (to its `</section>`).
    fn intruder_section(html: &str) -> &str {
        let open = "<section class=\"card intruder fold\">";
        let start = html
            .find(open)
            .unwrap_or_else(|| panic!("{INDEX} has `{open}`"));
        let end = start + html[start..].find("</section>").expect("closed section");
        &html[start..end]
    }

    /// The top-level JavaScript item starting at `start` (to the first `\n}`).
    fn top_level_item<'a>(src: &'a str, start: &str) -> &'a str {
        let at = src
            .find(start)
            .unwrap_or_else(|| panic!("`{start}` not found in {APP_JS}"));
        let rest = &src[at..];
        let end = rest
            .find("\n}")
            .unwrap_or_else(|| panic!("end of `{start}` not found"));
        &rest[..end + 2]
    }

    /// The fixed English strings of the number; `{…}` marks a value inserted by the page.
    const THRESHOLD_TEXTS: &[&str] = &[
        "Wrong passwords before it rings",
        "Counted on the lock screen only",
        "\"Save \"{N}",
        "Change the alarm?",
        "It will ring after {N} on the lock screen.",
        "Save with my passkey",
        "It rings after {N}",
        "Choose a number from 1 to 10.",
    ];

    /// ITA70 (test 46, §5): the control is class-only (no `id`), the `.intruder-threshold`
    /// select sits inside a `<label>` with exactly ten options valued 1 to 10, the save button
    /// and the hint follow it; the §5 strings are in the page or the fixed tables of `app.js`;
    /// `PASSKEY_PROMPTS.intruderThreshold`; `function saveIntruderThreshold(` names both paths
    /// and both action words and asks for the registered credentials; no `innerHTML`.
    ///
    /// Owner-approved contract migration (2026-12-25, GitHub #921 section 12). Before: a `<select>` of ten
    /// options in a label. Now: one number between "Less" and "More", off until the PC gives its
    /// number, that never leaves 1 to 10; "Save" is hidden until the number differs from that of the
    /// PC, and the question of the page comes before the passkey.
    #[test]
    fn test_ia839_card_threshold_control() {
        let html = read(INDEX);
        let section = intruder_section(&html);
        assert!(!section.contains(" id="), "no new element id: {section}");
        let row = section
            .find("<div class=\"intruder-threshold-row\">")
            .unwrap_or_else(|| panic!("the threshold row in the card: {section}"));
        let reason = section.find("intruder-reason").expect("the reason line");
        let first_button = section
            .find("<button class=\"intruder-arm primary\"")
            .expect("arm");
        assert!(
            reason < row && row < first_button,
            "the row follows .intruder-reason and precedes the buttons"
        );
        let mut last = row;
        for part in [
            "<div class=\"stepper\" role=\"group\" aria-label=\"Wrong passwords before it rings\">",
            "<button class=\"intruder-less\" type=\"button\" aria-label=\"Less\" disabled>",
            "<output class=\"intruder-threshold\"></output>",
            "<button class=\"intruder-more\" type=\"button\" aria-label=\"More\" disabled>",
            "<button class=\"intruder-threshold-save\" type=\"button\" hidden></button>",
        ] {
            let at = section
                .find(part)
                .unwrap_or_else(|| panic!("the control has {part}: {section}"));
            assert!(last < at && at < first_button, "the order of {part}");
            last = at;
        }

        let app = read(APP_JS);
        for text in THRESHOLD_TEXTS {
            let mut rest = *text;
            while !rest.is_empty() {
                let (piece, tail) = match rest.find('{') {
                    Some(open) => {
                        let close = rest[open..].find('}').expect("closed placeholder") + open;
                        (&rest[..open], &rest[close + 1..])
                    }
                    None => (rest, ""),
                };
                if !piece.trim().is_empty() {
                    assert!(
                        app.contains(piece) || html.contains(piece),
                        "the threshold text piece `{piece}` (of `{text}`) is in {APP_JS} or {INDEX}"
                    );
                }
                rest = tail;
            }
        }
        assert!(!app.contains("innerHTML"), "{APP_JS} never uses innerHTML");
        for class in ["intruder-threshold", "intruder-threshold-save"] {
            assert!(
                app.contains(&format!("intruderSection.querySelector(\".{class}\")")),
                "{APP_JS} finds .{class} inside the card"
            );
        }
        for needle in [
            "const INTRUDER_THRESHOLD_OPTIONS_PATH = \"/api/auth/intruder-alarm/threshold/options\";",
            "const INTRUDER_THRESHOLD_PATH = \"/api/intruder-alarm/threshold\";",
            "const INTRUDER_MIN_THRESHOLD = 1;",
            "const INTRUDER_MAX_THRESHOLD = 10;",
            "boundedInteger(intruderThresholdChosen + by, INTRUDER_MIN_THRESHOLD, INTRUDER_MAX_THRESHOLD)",
            "intruderLessButton.disabled = fixed || chosen <= INTRUDER_MIN_THRESHOLD;",
            "intruderMoreButton.disabled = fixed || chosen >= INTRUDER_MAX_THRESHOLD;",
            "chosen === intruderThresholdValue;",
            "INTRUDER_THRESHOLD_RESULTS",
            "intruderThreshold: \"Change the alarm\",",
        ] {
            assert!(app.contains(needle), "{APP_JS} has {needle}");
        }
        let save = top_level_item(&app, "function saveIntruderThreshold(");
        for needle in [
            "INTRUDER_THRESHOLD_OPTIONS_PATH",
            "INTRUDER_THRESHOLD_PATH",
            "\"intruder-threshold-options\"",
            "\"intruder-threshold\"",
            "getAssertion(options.body, true)",
            "purpose: \"intruderThreshold\",",
        ] {
            assert!(
                save.contains(needle),
                "saveIntruderThreshold uses {needle}:\n{save}"
            );
        }
    }

    /// ITA70 (test 47, §12): the three docs name the threshold file; the companion doc names
    /// the route and the precedence rule.
    #[test]
    fn test_ia839_docs_name_the_threshold_file_and_route() {
        for doc in [
            "Docs/REMOTE_COMPANION.md",
            "Docs/INTRUDER_CRATE.md",
            "Docs/GUI_APPLICATION.md",
        ] {
            assert!(
                read(doc).contains("remote-intruder-threshold.json"),
                "{doc} names remote-intruder-threshold.json"
            );
        }
        let companion = read("Docs/REMOTE_COMPANION.md");
        assert!(
            companion.contains("Threshold from the phone"),
            "Docs/REMOTE_COMPANION.md has the subsection `Threshold from the phone`"
        );
        assert!(
            companion.contains("/api/intruder-alarm/threshold"),
            "Docs/REMOTE_COMPANION.md names the route"
        );
        assert!(
            companion.contains("/api/auth/intruder-alarm/threshold/options"),
            "Docs/REMOTE_COMPANION.md names the options route"
        );
        let flat = companion.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            flat.contains("instead of `intruder_alarm_threshold`"),
            "Docs/REMOTE_COMPANION.md states the precedence: the phone value is used instead of \
             `intruder_alarm_threshold` while its file is valid"
        );
    }
}
