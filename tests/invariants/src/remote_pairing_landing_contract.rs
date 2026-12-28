//! Static contract of the `#enroll=` landing of the `soos-remote` web app after GitHub #899
//! (owner decision of 2026-12-22: "Open in the soos app" is offered on every `#enroll=` landing,
//! the Funnel sign-in screen included; spec `AI/architect_spec_phone_pairing_first_try.md`;
//! matrix PPF1 to PPF3 and PPF12):
//!
//! - PPF1: one pairing line of "Link this phone" holds the single intent link, built by the single
//!   `intent://` builder from the page origin only;
//! - PPF2: a fixed sentence says why the code field is missing, only when the page came over Funnel;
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

/// The fixed sentence of a landing over the Internet.
const FUNNEL_NOTE: &str = "This page came over the Internet. To link this phone, connect Tailscale on it, with Tailscale DNS on, then scan the code again.";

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

/// The line that holds the link to the Android app, at the end of "Link this phone". It has a class
/// and no id: the page's id set is pinned by RMC-S50 and RMO-S12.
///
/// Owner-approved contract migration (2026-12-25, GitHub #921 section 12): it was a card of its own,
/// `<section class="card pairing" hidden>`.
const PAIRING_LINE: &str = "<p class=\"pairing\" hidden><a class=\"open-in-app\"></a></p>";

/// The `<section <head>...>` element of the page, to its `</section>`.
fn section<'a>(html: &'a str, head: &str) -> &'a str {
    let start = html
        .find(&format!("<section {head}"))
        .unwrap_or_else(|| panic!("section {head}"));
    let end = start + html[start..].find("</section>").expect("section end") + "</section>".len();
    &html[start..end]
}

/// Owner-approved contract migration (2026-12-25, GitHub #921 section 12). Before: a card "soos app for
/// Android" after the enrollment card, and a hint on the sign-in card. Now: one line of the screen
/// "Link this phone", which every landing opens, on the own network and over the Internet.
///
/// PPF1: the page has one pairing line, in "Link this phone" and not in the sign-in screen, hidden
/// until a landing; it holds the only intent link element. `readEnrollLanding` builds the link
/// from the page origin and the APK fallback only, shows the card on every `#enroll=` landing
/// and still returns `true`; the builder is the only `intent://` text of the script.
#[test]
fn test_ppf1_pairing_card_holds_the_single_intent_link() {
    let html = read(INDEX_HTML);
    assert_eq!(html.matches(PAIRING_LINE).count(), 1);
    assert_eq!(html.matches("class=\"pairing\"").count(), 1);
    assert!(
        !html.contains("id=\"pairing\""),
        "{INDEX_HTML}: the line has no id"
    );
    assert_eq!(
        html.matches("open-in-app").count(),
        1,
        "{INDEX_HTML}: one intent link element"
    );
    assert!(
        !section(&html, "id=\"login\"").contains("pairing"),
        "{INDEX_HTML}: #login holds no pairing link"
    );
    // The link follows the code and the button: create the passkey, then open the app.
    let enroll = section(&html, "id=\"enroll\"");
    let link = enroll.find(PAIRING_LINE).expect("in Link this phone");
    for before in [
        "<div class=\"enroll-form\">",
        "id=\"enroll-button\"",
        "<div class=\"enroll-internet\" hidden>",
    ] {
        assert!(enroll.find(before).is_some_and(|at| at < link), "{before}");
    }

    let app = read(APP_JS);
    for decl in [
        "const pairingSection = enrollSection.querySelector(\".pairing\");",
        "const openInAppLink = pairingSection.querySelector(\"a.open-in-app\");",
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
             enrollLanding=true;returntrue;}"
        ),
        "every landing shows the pairing line: {landing}"
    );
    assert!(
        landing.starts_with(
            "functionreadEnrollLanding(){consthash=window.location.hash;\
             if(!hash.startsWith(ENROLL_FRAGMENT)){returnfalse;}"
        ),
        "no line without an #enroll= fragment: {landing}"
    );
    assert_eq!(
        app.matches("pairingSection.hidden").count(),
        1,
        "only a landing shows the line; nothing hides it again"
    );
    assert_eq!(app.matches("openInAppLink").count(), 3);
    assert!(exists(PAIRING_SPEC), "the bench pins the landing");
}

/// Owner-approved contract migration (2026-12-25, GitHub #921 section 12). Before: a line of the pairing
/// card and a hint of the sign-in card, both set by the script from the mode. Now: "Link this phone"
/// has two forms in the markup, and the script shows one. Without a session over the Internet it is
/// always the one that explains; with an answer of the PC, the one that the PC allows.
///
/// PPF2: the sentence of a page that came over the Internet is one fixed text of the markup, hidden
/// at load, with its two ways out; a landing shows it instead of the sign-in screen, and a page
/// opened without a pairing link shows the sign-in screen as before.
#[test]
fn test_ppf2_funnel_line_only_on_a_funnel_landing() {
    let html = read(INDEX_HTML);
    let enroll = section(&html, "id=\"enroll\"");
    let from = enroll
        .find("<div class=\"enroll-internet\" hidden>")
        .expect("the form over the Internet, hidden at load");
    let internet = &enroll[from..from + enroll[from..].find("</div>").expect("closed")];
    assert!(internet.contains(&format!("<p class=\"detail\">{FUNNEL_NOTE}</p>")));
    assert_eq!(html.matches(FUNNEL_NOTE).count(), 1, "said once");
    for way in [
        "<button class=\"retry primary\" type=\"button\">Try again</button>",
        "<button class=\"enroll-sign-in\" type=\"button\">",
    ] {
        assert!(internet.contains(way), "{way}");
    }
    for needle in [
        "over the Internet",
        "connect Tailscale on it",
        "Tailscale DNS",
        "scan the code again",
    ] {
        assert!(FUNNEL_NOTE.contains(needle), "the sentence says: {needle}");
    }
    assert!(
        !FUNNEL_NOTE.contains("soos-remote") && !FUNNEL_NOTE.contains("http"),
        "the sentence names no command and no address"
    );

    let app = read(APP_JS);
    assert_eq!(
        squash(js_function(&app, "showPairingMode")),
        "functionshowPairingMode(enrollment){enrollForm.hidden=!enrollment;\
         enrollInternet.hidden=enrollment;}"
    );
    assert_eq!(
        app.matches("showPairingMode(").count(),
        3,
        "defined, signed out, signed in"
    );
    assert_eq!(
        app.matches("enrollForm").count(),
        2,
        "nothing else shows it"
    );
    assert_eq!(app.matches("enrollInternet").count(), 2);
    let resume = squash(js_function(&app, "resume"));
    assert!(
        resume.contains(
            ".then(function(state){if(state.mode===\"funnel\"&&state.authenticated!==true){\
             access=state;showLogin();return;}showApp(state);"
        ),
        "resume chooses the screen from the answer of the PC: {resume}"
    );
    let login = squash(js_function(&app, "showLogin"));
    assert!(login.contains("showPairingMode(false);"));
    assert!(login.contains("showPanel(enrollLanding?\"enroll\":\"login\");"));
    let shown = squash(js_function(&app, "showApp"));
    assert!(shown.contains("showPairingMode(state.enrollment===true);"));
    assert!(
        shown.contains("if(enrollLanding){showPanel(\"enroll\");}"),
        "every landing opens the screen, also over the Internet, where it says why: {shown}"
    );
    assert!(
        shown.contains("enrollBack.hidden=false;enrollSignIn.hidden=true;")
            && login.contains("enrollBack.hidden=true;enrollSignIn.hidden=false;"),
        "a phone that is signed in is not asked to sign in"
    );
    assert_eq!(
        app.matches("enrollLanding").count(),
        5,
        "declared, set by a landing, read twice, and left with the screen"
    );
}

/// PPF3: the landing code stores nothing, sends nothing, writes no markup, starts no timer and
/// no passkey ceremony; the code of the fragment only pre-fills the enrollment field; the
/// fragment is replaced in place; the start-up branch still disables the tour and the automatic
/// passkey prompt on a landing. The pairing line holds no address, style or handler attribute.
///
/// Migrated with PPF1 (2026-12-25, GitHub #921 section 12): the line is read where the card was.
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
    assert!(html.contains(PAIRING_LINE));
    for forbidden in ["href", "style=", "onclick", "<script", "src=", "http"] {
        assert!(
            !PAIRING_LINE.contains(forbidden),
            "the pairing line holds no {forbidden}"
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
