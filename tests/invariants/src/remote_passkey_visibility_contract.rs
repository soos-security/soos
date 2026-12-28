//! Static contracts of passkey visibility in `soos-remote` (security review 2026-11-10 batch
//! 1, GitHub #478; findings #566 `PPHN-01`, #567 `PPHN-02`, #569 `PPHY-01`, #585 `PUID-01`,
//! #608 `RUNL-02`, #611 `RUNLB-01`; spec `AI/architect_spec_remote_passkey_visibility.md`;
//! matrix RPV7, RPV9):
//!
//! - the service log filter is fixed in code: `main.rs` never reads `RUST_LOG`, and the user
//!   unit unsets it;
//! - the web app names the purpose of every passkey prompt;
//! - the service worker shows the activity notice under its own tag;
//! - the documentation, the ADR, the matrix rows and walkthrough 257 record the change.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use crate::remote_companion_contract::{exists, production_part, read, strip_comments};

const MAIN_RS: &str = "crates/remote/src/main.rs";
const LOGGING_RS: &str = "crates/remote/src/logging.rs";
const UNIT: &str = "packaging/soos-remote.service";
const APP_JS: &str = "crates/remote/assets/app.js";
const SW_JS: &str = "crates/remote/assets/sw.js";
const INDEX: &str = "crates/remote/assets/index.html";
const REMOTE_DOC: &str = "Docs/REMOTE_COMPANION.md";
const DECISIONS: &str = "AI/DECISIONS.md";
const MATRIX: &str = "AI/VERIFICATION_MATRIX.md";
const WALKTHROUGH: &str = "AI/walkthroughs/257_remote_passkey_visibility.md";
const ADR_TITLE: &str =
    "Passkey-Set Notices, Funnel Unlock Notices and Attributed Audit Lines in `soos-remote`";

/// Production code (comments stripped, trailing test module removed) of `rel`.
fn code_of(rel: &str) -> String {
    assert!(exists(rel), "{rel} must exist");
    strip_comments(production_part(&read(rel)))
}

/// The text of the `##` section of `doc` whose heading starts with `heading`.
fn section<'a>(doc: &'a str, heading: &str) -> &'a str {
    let start = doc
        .find(&format!("\n## {heading}"))
        .unwrap_or_else(|| panic!("section `## {heading}` exists"));
    let rest = &doc[start + 1..];
    let end = rest[3..].find("\n## ").map_or(rest.len(), |i| i + 3);
    &rest[..end]
}

/// RPV7 (RUNLB-01): the service builds its filter from `logging::service_filter` only; no
/// source of the binary reads `RUST_LOG` or an environment-derived filter; the user unit
/// removes an inherited `RUST_LOG` as defence in depth.
#[test]
fn test_rpv_log_filter_is_fixed_in_code() {
    let main = code_of(MAIN_RS);
    assert!(
        main.contains("service_filter()"),
        "main.rs uses service_filter()"
    );
    for forbidden in [
        "from_default_env",
        "try_from_default_env",
        "from_env(",
        "try_from_env(",
        "RUST_LOG",
    ] {
        assert!(
            !main.contains(forbidden),
            "main.rs must not read the environment filter ({forbidden})"
        );
    }
    let logging = code_of(LOGGING_RS);
    assert!(logging.contains("pub fn service_filter"));
    for forbidden in ["from_default_env", "from_env", "RUST_LOG", "env::var"] {
        assert!(
            !logging.contains(forbidden),
            "logging.rs must not read the environment ({forbidden})"
        );
    }
    let unit = read(UNIT);
    assert!(
        unit.lines()
            .any(|l| l.trim() == "UnsetEnvironment=RUST_LOG"),
        "{UNIT} unsets RUST_LOG"
    );
}

/// RPV9 (PPHN-02): the page names the purpose before every passkey prompt (sign in, unlock,
/// camera view, enrollment) instead of the generic text alone.
///
/// Owner-approved contract migration (2026-12-25, GitHub #921 section 12). Before: one line
/// "purpose. generic text" under each button. Now: the sheet, whose title is the purpose and whose
/// text is the generic one, for every ceremony; only the automatic sign-in, which has no sheet, keeps
/// its line.
#[test]
fn test_rpv_page_names_the_purpose_of_every_passkey_prompt() {
    let app = read(APP_JS);
    assert!(
        app.contains("const PASSKEY_PROMPTS = {") && app.contains("const PASSKEY_TITLES = {"),
        "the tables of prompts"
    );
    for purpose in [
        "login:",
        "unlock:",
        "cameraView:",
        "enroll:",
        "ring:",
        "locate:",
        "lostMode:",
        "intruderDisarm:",
        "intruderThreshold:",
    ] {
        assert!(app.contains(purpose), "PASSKEY_TITLES names {purpose}");
    }
    for text in [
        "Sign in to soos",
        "Unlock the PC",
        "Start the camera view",
        "Add this device's passkey",
    ] {
        assert!(app.contains(text), "app.js names the purpose `{text}`");
    }
    for use_site in [
        "PASSKEY_PROMPTS.login",
        "openQuestionSheet(PASSKEY_TITLES[purpose], PASSKEY_PROMPT_TEXT, moves);",
        "waitForPasskey(asked.purpose);",
        "waitForPasskey(\"login\");",
        "waitForPasskey(\"enroll\");",
    ] {
        assert!(app.contains(use_site), "app.js shows {use_site}");
    }
    // The pinned generic text (RAN-S6) stays defined, but every prompt shows it after the
    // purpose: it is never set on its own.
    assert!(
        !app.contains(", PASSKEY_PROMPT_TEXT)"),
        "no prompt without its purpose"
    );
    assert_eq!(
        app.matches("PASSKEY_PROMPT_TEXT").count(),
        3,
        "defined, the line of the automatic sign-in, and the sheet"
    );
}

/// RPV5, RPV9: the page lists the passkeys from `/api/passkeys` in a card built by `app.js`
/// (like the camera card: no element id, so the pinned id set of `index.html` is unchanged),
/// filled through `setText`, with the hint to remove an unknown passkey on the PC.
///
/// Owner-approved contract migration (2026-12-25, GitHub #921 section 12). Before: the card
/// built by the script. Now: the card and the hint in the markup, without an id; the rows are still
/// built from the answer of the PC, through `setText`.
#[test]
fn test_rpv_page_lists_the_passkeys() {
    let app = read(APP_JS);
    assert!(app.contains("const PASSKEYS_PATH = \"/api/passkeys\";"));
    assert!(app.contains("const passkeysSection = document.querySelector(\"section.passkeys\");"));
    let render = &app[app
        .find("function renderPasskeys(")
        .expect("renderPasskeys fills the card")..];
    let render = &render[..render.find("\n}\n").expect("end of renderPasskeys")];
    assert_eq!(
        render.matches("setText(").count(),
        3,
        "the summary, the name and the line of a passkey: {render}"
    );
    assert!(render.contains("passkeysHint.hidden = passkeys.length === 0;"));
    let index = read(INDEX);
    assert!(index.contains("<section class=\"card passkeys\">"));
    assert!(index.contains(
        "passkeys-hint\" hidden>One you do not know? Remove it on the PC, in Settings, Phone, or with <code>soos-remote passkeys remove N</code>."
    ));
    assert!(!index.contains("id=\"passkey"), "no new id in index.html");
}

/// RPV4: the service worker shows an activity notice under its own tag; it still has no
/// camera notification (M14).
#[test]
fn test_rpv_service_worker_knows_the_activity_notice() {
    let sw = read(SW_JS);
    assert!(sw.contains("data.soos.kind === \"activity\""));
    assert!(sw.contains("\"soos-activity\""));
}

/// RPV9: documentation, ADR, matrix and walkthrough record the change and its residuals.
#[test]
fn test_rpv_docs_record_passkey_visibility() {
    let doc = read(REMOTE_DOC);
    let residual = section(&doc, "8. Residual limitations");
    for needle in [
        "soos never shows a QR code",
        "Sharing the soos passkey",
        "remote-passkeys-seen.json",
        "soos-remote passkeys list",
        "soos-remote push reset",
        "#478",
    ] {
        assert!(
            residual.contains(needle),
            "{REMOTE_DOC} section 8 mentions `{needle}`"
        );
    }
    for needle in [
        "GET /api/passkeys",
        "remote unlock refused",
        "remote unlock locked out",
        "remote lock requested",
        "camera view authorized",
        "passkey set changed",
        "UnsetEnvironment=RUST_LOG",
    ] {
        assert!(doc.contains(needle), "{REMOTE_DOC} documents `{needle}`");
    }
    let out_of_scope = section(&doc, "9. Out of scope");
    assert!(
        out_of_scope.contains("camera view notifications"),
        "camera-view notices stay out of scope (M14)"
    );
    let decisions = read(DECISIONS);
    assert!(decisions.contains(ADR_TITLE), "{DECISIONS} records the ADR");
    let matrix = read(MATRIX);
    for row in [
        "RPV1", "RPV2", "RPV3", "RPV4", "RPV5", "RPV6", "RPV7", "RPV8", "RPV9",
    ] {
        assert!(
            matrix.contains(&format!("| {row} ")),
            "{MATRIX} has row {row}"
        );
    }
    assert!(exists(WALKTHROUGH), "{WALKTHROUGH} exists");
}
