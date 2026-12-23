//! Static contract of the `#enroll=` landing of the `soos-remote` web app after GitHub #899
//! (owner decision of 2026-12-22: "Open in the soos app" is offered on every `#enroll=` landing,
//! the Funnel sign-in screen included; spec `AI/architect_spec_phone_pairing_first_try.md`;
//! matrix PPF1 to PPF3 and PPF12):
//!
//! - PPF1: one pairing card outside the sign-in and enrollment cards holds the single intent
//!   link, built by the single `intent://` builder from the page origin only;
//! - PPF2: a fixed line says why the enrollment card is missing, only on a Funnel landing;
//! - PPF3: the landing stores nothing, sends nothing, runs no inline code and never starts a
//!   passkey prompt; the fragment is dropped;
//! - PPF12: documents.
//!
//! The browser behaviour was run on the Playwright bench out of tree (walkthrough 469); the
//! bench's spec-file list is pinned by RPW-S3 and `pairing.spec.mjs` stays unchanged.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use crate::remote_companion_contract::{exists, read};

const APP_JS: &str = "crates/remote/assets/app.js";
const INDEX_HTML: &str = "crates/remote/assets/index.html";
const PAIRING_SPEC: &str = "tests/browser/specs/pairing.spec.mjs";
const COMPANION_DOC: &str = "Docs/REMOTE_COMPANION.md";
const MATRIX: &str = "AI/VERIFICATION_MATRIX.md";
const WALKTHROUGH: &str = "AI/walkthroughs/469_phone_pairing_first_try.md";

/// The fixed line of a Funnel landing.
const FUNNEL_NOTE: &str = "This page reached the PC over the internet (Tailscale Funnel), not over your tailnet. Adding a passkey needs Tailscale connected on this phone, with Tailscale DNS on. The soos app can be paired right now with the link below.";

/// The hint of the sign-in card, unchanged (pinned by ATW3 and by the bench).
const FUNNEL_HINT: &str = "Connect Tailscale on this phone, then scan again";

/// The source of the top-level `function <name>(` in `code`, up to its matching closing brace.
/// The functions checked here hold no unbalanced brace inside a string literal.
fn js_function<'a>(code: &'a str, name: &str) -> &'a str {
    let start = code
        .find(&format!("\nfunction {name}("))
        .unwrap_or_else(|| panic!("app.js defines function {name}"));
    let open = start + code[start..].find('{').expect("function body");
    let mut depth = 0usize;
    for (offset, ch) in code[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return &code[start + 1..=open + offset];
                }
            }
            _ => {}
        }
    }
    panic!("function {name} is closed");
}

/// `text` without `//` comment lines and with every whitespace run removed.
fn squash(text: &str) -> String {
    text.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<String>()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

/// The opening tag of the pairing card, after `<section `. The card has a class and no id, like
/// the ring and intruder cards: the page's id set is pinned by RMC-S50 and RMO-S12.
const PAIRING_CARD: &str = "class=\"card pairing\" hidden>";

/// The `<section <head>...>` element of the page, to its `</section>`.
fn section<'a>(html: &'a str, head: &str) -> &'a str {
    let start = html
        .find(&format!("<section {head}"))
        .unwrap_or_else(|| panic!("section {head}"));
    let end = start + html[start..].find("</section>").expect("section end") + "</section>".len();
    &html[start..end]
}

/// PPF1: the page has one pairing card, a sibling of the sign-in and enrollment cards, hidden
/// until a landing; it holds the only intent link element. `readEnrollLanding` builds the link
/// from the page origin and the APK fallback only, shows the card on every `#enroll=` landing
/// and still returns `true`; the builder is the only `intent://` text of the script.
#[test]
fn test_ppf1_pairing_card_holds_the_single_intent_link() {
    let html = read(INDEX_HTML);
    let card = section(&html, PAIRING_CARD);
    assert_eq!(
        squash(card),
        squash(
            "<section class=\"card pairing\" hidden>\
             <h2>soos app for Android</h2>\
             <p class=\"detail pairing-funnel\" hidden></p>\
             <a class=\"open-in-app\"></a>\
             </section>"
        ),
        "{INDEX_HTML}: the pairing card"
    );
    assert_eq!(html.matches("class=\"card pairing\"").count(), 1);
    assert!(
        !html.contains("id=\"pairing\""),
        "{INDEX_HTML}: the card has no id"
    );
    assert_eq!(
        html.matches("open-in-app").count(),
        1,
        "{INDEX_HTML}: one intent link element"
    );
    for id in ["login", "enroll"] {
        let other = section(&html, &format!("id=\"{id}\""));
        assert!(
            !other.contains("open-in-app") && !other.contains("pairing-funnel"),
            "{INDEX_HTML}: #{id} holds no pairing link"
        );
    }
    // The card follows the enrollment card: create the passkey, then open the app.
    assert!(
        html.find("<section id=\"enroll\"").unwrap()
            < html.find("<section class=\"card pairing\"").unwrap()
    );
    // The sign-in card keeps its hint line.
    assert!(section(&html, "id=\"login\"")
        .contains("<p class=\"detail hint pairing-hint\" hidden></p>"));

    let app = read(APP_JS);
    for decl in [
        "const pairingSection = document.querySelector(\"section.pairing\");",
        "const openInAppLink = pairingSection.querySelector(\"a.open-in-app\");",
        "const pairingFunnelNote = pairingSection.querySelector(\"p.pairing-funnel\");",
        "const pairingHint = loginSection.querySelector(\"p.pairing-hint\");",
        "let enrollLanding = false;",
    ] {
        assert_eq!(
            app.lines().filter(|l| *l == decl).count(),
            1,
            "one top-level `{decl}`"
        );
    }
    assert_eq!(
        app.matches("intent://").count(),
        1,
        "one intent link builder"
    );
    let landing = squash(js_function(&app, "readEnrollLanding"));
    assert!(
        landing.contains(
            "openInAppLink.setAttribute(\"href\",\"intent://pair?origin=\"+\
             encodeURIComponent(window.location.origin)+\
             \"#Intent;scheme=soos;package=org.soos.remote;S.browser_fallback_url=\"+\
             encodeURIComponent(ANDROID_APK_URL)+\";end\",);"
        ),
        "the link carries the page origin and the APK fallback only: {landing}"
    );
    assert!(
        landing.ends_with(
            "setText(openInAppLink,OPEN_IN_APP_TEXT);pairingSection.hidden=false;\
             setText(pairingHint,PAIRING_FUNNEL_HINT);pairingHint.hidden=false;\
             enrollLanding=true;returntrue;}"
        ),
        "every landing shows the pairing card: {landing}"
    );
    assert!(
        landing.starts_with(
            "functionreadEnrollLanding(){consthash=window.location.hash;\
             if(!hash.startsWith(ENROLL_FRAGMENT)){returnfalse;}"
        ),
        "no card without an #enroll= fragment: {landing}"
    );
    assert_eq!(
        app.matches("pairingSection.hidden").count(),
        1,
        "only a landing shows the card; nothing hides it again"
    );
    assert_eq!(app.matches("openInAppLink").count(), 3);
    assert!(exists(PAIRING_SPEC), "the bench pins the landing");
}

/// PPF2: the Funnel line is one fixed text, shown only on an `#enroll=` landing whose auth state
/// says `funnel`; `resume` passes the mode before it chooses the screen. The hint of the sign-in
/// card is unchanged and the new line does not repeat it (the bench finds the hint by its text).
#[test]
fn test_ppf2_funnel_line_only_on_a_funnel_landing() {
    let app = read(APP_JS);
    assert_eq!(
        app.lines()
            .filter(|l| *l == format!("const PAIRING_FUNNEL_NOTE = \"{FUNNEL_NOTE}\";"))
            .count(),
        1,
        "the fixed Funnel line"
    );
    assert_eq!(
        app.lines()
            .filter(|l| *l == format!("const PAIRING_FUNNEL_HINT = \"{FUNNEL_HINT}\";"))
            .count(),
        1,
        "the hint is unchanged"
    );
    assert!(!FUNNEL_NOTE.contains(FUNNEL_HINT));
    for needle in [
        "over the internet",
        "Adding a passkey needs Tailscale",
        "Tailscale DNS",
        "paired right now",
    ] {
        assert!(FUNNEL_NOTE.contains(needle), "the line says: {needle}");
    }
    assert!(
        !FUNNEL_NOTE.contains("soos-remote") && !FUNNEL_NOTE.contains("http"),
        "the line names no command and no address"
    );
    assert_eq!(
        squash(js_function(&app, "showPairingMode")),
        "functionshowPairingMode(mode){if(enrollLanding){\
         setText(pairingFunnelNote,PAIRING_FUNNEL_NOTE);\
         pairingFunnelNote.hidden=mode!==\"funnel\";}}"
    );
    assert_eq!(
        app.matches("showPairingMode(").count(),
        2,
        "defined + resume"
    );
    let resume = squash(js_function(&app, "resume"));
    assert!(
        resume.contains(
            ".then(function(state){showPairingMode(state.mode);\
             if(state.mode===\"funnel\"&&state.authenticated!==true){showLogin();return;}\
             showApp(state);"
        ),
        "resume passes the mode before it chooses the screen: {resume}"
    );
    assert_eq!(app.matches("PAIRING_FUNNEL_NOTE").count(), 2);
    assert_eq!(app.matches("pairingFunnelNote").count(), 3);
    assert_eq!(app.matches("enrollLanding").count(), 3);
}

/// PPF3: the landing code stores nothing, sends nothing, writes no markup, starts no timer and
/// no passkey ceremony; the code of the fragment only pre-fills the enrollment field; the
/// fragment is replaced in place; the start-up branch still disables the tour and the automatic
/// passkey prompt on a landing. The pairing card holds no address, style or handler attribute.
#[test]
fn test_ppf3_landing_stores_and_sends_nothing() {
    let app = read(APP_JS);
    let landing = js_function(&app, "readEnrollLanding");
    let mode = js_function(&app, "showPairingMode");
    for (name, body) in [("readEnrollLanding", landing), ("showPairingMode", mode)] {
        for forbidden in [
            "fetch(",
            "postJson(",
            "XMLHttpRequest",
            "sendBeacon",
            "localStorage",
            "sessionStorage",
            "document.cookie",
            "innerHTML",
            "insertAdjacentHTML",
            "navigator.credentials",
            "requestLogin(",
            "requestEnroll(",
            "setTimeout",
            "setInterval",
            "console.",
            "document.referrer",
            ".click(",
        ] {
            assert!(!body.contains(forbidden), "{name} must not use {forbidden}");
        }
    }
    let squashed = squash(landing);
    assert!(squashed.contains(
        "if(ENROLL_FRAGMENT_PATTERN.test(hash)){enrollCode.value=hash.slice(ENROLL_FRAGMENT.length);}"
    ));
    assert_eq!(landing.matches("hash.slice(").count(), 1);
    assert_eq!(landing.matches("enrollCode").count(), 1);
    assert!(squashed.contains(
        "window.history.replaceState(null,\"\",window.location.pathname+window.location.search);"
    ));
    assert!(!landing.contains("pushState"));
    assert_eq!(
        app.lines()
            .filter(|l| *l == "const ENROLL_FRAGMENT_PATTERN = /^#enroll=[0-9A-Za-z-]{1,16}$/;")
            .count(),
        1,
        "the code pattern is unchanged"
    );
    let tail = squash(&app[app.find("\nif (readEnrollLanding()) {").expect("start-up")..]);
    assert!(
        tail.starts_with("if(readEnrollLanding()){tourOffered=true;autoSignInOnLanding=false;}"),
        "a landing offers no tour and no automatic passkey prompt: {tail}"
    );
    assert_eq!(
        app.matches("readEnrollLanding(").count(),
        2,
        "defined + start-up"
    );

    let html = read(INDEX_HTML);
    let card = section(&html, PAIRING_CARD);
    for forbidden in ["href", "style=", "onclick", "<script", "src=", "http"] {
        assert!(
            !card.contains(forbidden),
            "the pairing card holds no {forbidden}"
        );
    }
    for line in html.lines().filter(|l| l.contains("<script")) {
        assert!(
            line.contains(" src=\"") && line.trim_end().ends_with("></script>"),
            "{INDEX_HTML}: no inline script: {line}"
        );
    }
    assert!(
        !html.contains("<style"),
        "{INDEX_HTML}: no inline style sheet"
    );
}

/// PPF12: the companion guide explains the Funnel landing and the DNS bypass (other browsers,
/// a phone hotspot); the matrix rows and walkthrough 469 exist.
#[test]
fn test_ppf12_web_docs_matrix_walkthrough() {
    let doc = read(COMPANION_DOC);
    let heading = "\n## 2o. Android app (Trusted Web Activity)\n";
    let section = &doc[doc.find(heading).expect("section 2o")..];
    let section = &section[..section[3..].find("\n## ").map_or(section.len(), |i| i + 3)];
    for needle in [
        "**When the page comes over Funnel.**",
        "over the internet",
        "Tailscale DNS",
        "Brave",
        "hotspot",
        "every `#enroll=` landing",
    ] {
        assert!(
            section.contains(needle),
            "{COMPANION_DOC} §2o needs {needle}"
        );
    }
    let matrix = read(MATRIX);
    for row in ["PPF1", "PPF2", "PPF3"] {
        assert!(
            matrix.contains(&format!("\n| {row} | ")),
            "{MATRIX} needs row {row}"
        );
    }
    for needle in [
        "remote_pairing_landing_contract",
        "android_pairing_scan_contract",
        "PairingTest",
    ] {
        assert!(matrix.contains(needle), "{MATRIX} names {needle}");
    }
    let walkthrough = read(WALKTHROUGH);
    for needle in [
        "section.pairing",
        "showPairingMode",
        "Funnel",
        "out of tree",
    ] {
        assert!(walkthrough.contains(needle), "{WALKTHROUGH} needs {needle}");
    }
}
