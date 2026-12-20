//! Static contracts of the automatic passkey prompt on the web app sign-in screen (GitHub #893;
//! owner decisions of 2026-12-20; ADR "[2026-12-20] Automatic Passkey Prompt on the Web App
//! Sign-In Screen"; spec `AI/architect_spec_remote_passkey_auto_prompt.md`; rows RAP1-RAP8):
//!
//! - RAP-S1: the state of the automatic prompt and its wiring into `showLogin` / `showApp`;
//! - RAP-S2: the two triggers (first landing, session end) and the Sign out suppression;
//! - RAP-S3: the run gate (visible page, WebAuthn, no ceremony in flight), one attempt;
//! - RAP-S4: `requestLogin(automatic)`: same ceremony, no concurrent run, silent refusal;
//! - RAP-S5: an `#enroll=` landing never prompts; the tour and the click wiring are unchanged;
//! - RAP-S6: documentation, ADR, matrix rows and walkthrough.
//!
//! The browser behaviour (one prompt on load, none after Sign out, one after a session end,
//! silent fallback) was proven on Chromium, Firefox and WebKit by a local run of the Playwright
//! bench (walkthrough 464); the bench's spec-file list is pinned by RPW-S3.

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
const REMOTE_DOC: &str = "Docs/REMOTE_COMPANION.md";
const DECISIONS: &str = "AI/DECISIONS.md";
const MATRIX: &str = "AI/VERIFICATION_MATRIX.md";
const WALKTHROUGH: &str = "AI/walkthroughs/464_remote_passkey_auto_prompt.md";
const ADR_TITLE: &str = "[2026-12-20] Automatic Passkey Prompt on the Web App Sign-In Screen";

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

/// Byte offset of `needle` in `hay`, failing with `what`.
fn at(hay: &str, needle: &str, what: &str) -> usize {
    hay.find(needle)
        .unwrap_or_else(|| panic!("{what}: `{needle}` not found in {hay}"))
}

/// RAP-S1 (RAP1, RAP2, RAP4): the state is seven top-level `let`s and three constants with
/// fixed values; `showLogin` keeps its line on a repeat screen or during a ceremony, arms first
/// (with the signed-out flag of the previous screen) and runs last; `showApp` settles (a
/// session shown needs no prompt).
#[test]
fn test_rap_s1_state_and_screen_wiring() {
    let app = read(APP_JS);
    for decl in [
        "let autoSignInFirstScreen = true;",
        "let autoSignInOnLanding = true;",
        "let autoSignInArmed = false;",
        "let autoSignInSuppressed = false;",
        "let autoSignInText = \" \";",
        "let loginPending = false;",
        "let autoSignInAt = 0;",
        "const LOGIN_REQUEST_TIMEOUT_MS = 15000;",
        "const AUTO_SIGN_IN_REPEAT_MS = 60000;",
        "const LOGIN_TIMEOUT_TEXT = \"The PC did not answer in time: check the connection and try again\";",
    ] {
        assert_eq!(
            app.lines().filter(|l| *l == decl).count(),
            1,
            "one top-level `{decl}`"
        );
    }
    let login = squash(js_function(&app, "showLogin"));
    assert!(
        login.starts_with(
            "functionshowLogin(message){\
             constkeepLine=loginPending||(signedOut&&message===undefined);\
             armAutoSignIn(signedOut,message);signedOut=true;"
        ),
        "showLogin arms before it marks the page signed out: {login}"
    );
    assert!(
        login.ends_with("runAutoSignIn();}"),
        "showLogin runs the armed attempt last: {login}"
    );
    assert!(login.contains("loginButton.disabled=loginPending||!browserCapabilities().webauthn;"));
    assert!(
        login.contains("if(!keepLine){setText(loginFeedback,loginButton.disabled?PASSKEY_UNSUPPORTED_TEXT:message||\"\");}"),
        "a running ceremony keeps its prompt line: {login}"
    );
    let show_app = squash(js_function(&app, "showApp"));
    assert!(
        show_app.starts_with("functionshowApp(state){signedOut=false;settleAutoSignIn();"),
        "showApp settles the automatic prompt: {show_app}"
    );
    let settle = squash(js_function(&app, "settleAutoSignIn"));
    assert_eq!(
        settle,
        "functionsettleAutoSignIn(){autoSignInFirstScreen=false;autoSignInArmed=false;}"
    );
    assert_eq!(
        app.matches("armAutoSignIn(").count(),
        2,
        "defined + showLogin"
    );
    assert_eq!(
        app.matches("settleAutoSignIn(").count(),
        2,
        "defined + showApp"
    );
    assert_eq!(
        app.matches("runAutoSignIn(").count(),
        2,
        "defined + showLogin"
    );
}

/// RAP-S2 (RAP1, RAP2, RAP3, RAP4): the first screen arms when the landing may prompt; a later
/// screen arms only when it replaces the app (a session end) and no automatic sign-in opened
/// that session less than `AUTO_SIGN_IN_REPEAT_MS` ago; Sign out sets the suppression first
/// and only a successful sign-in clears it.
#[test]
fn test_rap_s2_triggers_and_sign_out_suppression() {
    let app = read(APP_JS);
    let arm = squash(js_function(&app, "armAutoSignIn"));
    assert_eq!(
        arm,
        "functionarmAutoSignIn(wasSignedOut,message){\
         constfirstScreen=autoSignInFirstScreen;\
         autoSignInFirstScreen=false;\
         if(autoSignInSuppressed){autoSignInArmed=false;return;}\
         constsessionEnd=wasSignedOut===false&&Date.now()-autoSignInAt>=AUTO_SIGN_IN_REPEAT_MS;\
         if(firstScreen?autoSignInOnLanding:sessionEnd){\
         autoSignInArmed=true;autoSignInText=message||\"\";}}",
        "the trigger rules of spec 1.2"
    );
    let logout = squash(js_function(&app, "requestLogout"));
    assert!(
        logout.starts_with(
            "functionrequestLogout(){autoSignInSuppressed=true;autoSignInArmed=false;dropPushSubscription()"
        ),
        "Sign out suppresses the prompt before any request: {logout}"
    );
    assert!(logout.contains("showLogin(\"Signedout\")"));
    // Only these functions write the trigger state.
    for (name, writers) in [
        ("autoSignInSuppressed = ", 3usize),
        ("autoSignInAt = ", 2),
        ("autoSignInFirstScreen = ", 3),
        ("autoSignInOnLanding = ", 2),
    ] {
        assert_eq!(app.matches(name).count(), writers, "writes of `{name}`");
    }
}

/// RAP-S3 (RAP2, RAP4, RAP6): the run gate drops the attempt without WebAuthn or while a
/// ceremony runs, keeps it on a hidden page, and disarms before the one `requestLogin(true)`.
#[test]
fn test_rap_s3_run_gate_and_single_attempt() {
    let app = read(APP_JS);
    let run = squash(js_function(&app, "runAutoSignIn"));
    assert_eq!(
        run,
        "functionrunAutoSignIn(){\
         if(!autoSignInArmed){return;}\
         if(loginPending||!browserCapabilities().webauthn){autoSignInArmed=false;return;}\
         if(document.visibilityState!==\"visible\"){return;}\
         autoSignInArmed=false;requestLogin(true);}",
        "the run gate of spec 1.3"
    );
    assert_eq!(
        app.matches("requestLogin(true)").count(),
        1,
        "the only automatic call"
    );
    assert_eq!(
        app.matches("requestLogin(").count(),
        2,
        "the definition and the automatic call; the button passes the function itself"
    );
    assert!(app.contains("loginButton.addEventListener(\"click\", requestLogin);"));
    // A hidden page is resumed (and so shown again) by the existing visibilitychange handler.
    let tail = squash(
        &app[at(
            &app,
            "document.addEventListener(\"visibilitychange\"",
            "wiring",
        )..],
    );
    assert!(tail.starts_with(
        "document.addEventListener(\"visibilitychange\",function(){if(document.visibilityState===\"visible\"){resume();}"
    ));
}

/// RAP-S4 (RAP4, RAP5, RAP7): `requestLogin(automatic)` keeps the WebAuthn guard first, refuses
/// a second ceremony, runs the unchanged discoverable ceremony, shows no error for an automatic
/// `NotAllowedError` (the screen's own line comes back), and the usual fixed text otherwise.
#[test]
fn test_rap_s4_request_login_automatic_and_silent_refusal() {
    let app = read(APP_JS);
    let login = squash(js_function(&app, "requestLogin"));
    assert!(
        login.starts_with(
            "functionrequestLogin(automatic){\
             if(!browserCapabilities().webauthn){setText(loginFeedback,PASSKEY_UNSUPPORTED_TEXT);return;}\
             if(loginPending){return;}\
             loginPending=true;loginButton.disabled=true;\
             setText(loginFeedback,PASSKEY_PROMPTS.login);\
             beforeDeadline(postJson(LOGIN_OPTIONS_PATH,\"login-options\"),\
             Date.now()+LOGIN_REQUEST_TIMEOUT_MS,LOGIN_TIMEOUT_TEXT,)"
        ),
        "guard, single ceremony, same challenge path: {login}"
    );
    assert!(login.contains("getAssertion(options.body,false)"));
    assert!(login.contains(
        "returnbeforeDeadline(postJson(LOGIN_PATH,\"login\",assertionBody(credential)),\
         Date.now()+LOGIN_REQUEST_TIMEOUT_MS,LOGIN_TIMEOUT_TEXT,);"
    ));
    assert!(
        login.contains(
            "autoSignInSuppressed=false;if(automatic===true){autoSignInAt=Date.now();}setText(loginFeedback,\"\");resume();"
        ),
        "only a successful sign-in clears the Sign out suppression: {login}"
    );
    assert!(!login.contains("getAssertion(options.body,true)"));
    let catch_at = at(&login, ".catch(function(error){", "requestLogin");
    let catch = &login[catch_at..];
    assert!(
        catch.starts_with(
            ".catch(function(error){\
             if(automatic===true&&error&&error.fixed!==true&&error.name===\"NotAllowedError\"){\
             setText(loginFeedback,autoSignInText);return;}\
             setText(loginFeedback,failureText(error,PASSKEY_ERROR_TEXTS,\"Sign-incancelled\"));})"
        ),
        "silent automatic refusal, usual text otherwise: {catch}"
    );
    assert!(
        login.ends_with(
            ".finally(function(){loginPending=false;loginButton.disabled=!browserCapabilities().webauthn;});}"
        ),
        "the button comes back after every outcome: {login}"
    );
    assert_eq!(app.matches("loginPending = true;").count(), 1);
    assert_eq!(
        app.matches("loginPending = false;").count(),
        2,
        "the declaration and the finally block"
    );
    // Security unchanged: one assertion call site, user verification required, no mediation.
    assert_eq!(app.matches("navigator.credentials.get").count(), 1);
    assert!(app.contains("userVerification: \"required\""));
    assert!(!app.contains("mediation"));
    assert!(!app.contains("autocomplete=\"webauthn\""));
}

/// RAP-S5 (RAP6): an `#enroll=` landing never prompts (the same start-up branch that keeps the
/// tour away); `showLogin` still names no tour function.
#[test]
fn test_rap_s5_enroll_landing_never_prompts() {
    let app = read(APP_JS);
    let tail = squash(&app[at(&app, "\nif (readEnrollLanding()) {", "start-up")..]);
    assert!(
        tail.starts_with("if(readEnrollLanding()){tourOffered=true;autoSignInOnLanding=false;}"),
        "the enroll landing disables the landing prompt: {tail}"
    );
    assert!(!js_function(&app, "showLogin").contains("Tour"));
    for name in ["armAutoSignIn", "runAutoSignIn", "settleAutoSignIn"] {
        let body = js_function(&app, name);
        for forbidden in [
            "Tour",
            "localStorage",
            "sessionStorage",
            "setTimeout",
            "setInterval",
        ] {
            assert!(!body.contains(forbidden), "{name} must not use {forbidden}");
        }
    }
}

/// RAP-S6 (RAP8): the companion page, the ADR, the matrix rows and the walkthrough.
#[test]
fn test_rap_s6_docs_adr_matrix_walkthrough() {
    let doc = read(REMOTE_DOC);
    for needle in [
        "GitHub #893",
        "opens the passkey prompt by itself",
        "Sign out never",
        "NotAllowedError",
        "document.visibilityState",
    ] {
        assert!(doc.contains(needle), "{REMOTE_DOC}: {needle}");
    }
    let decisions = read(DECISIONS);
    let adr = decisions
        .lines()
        .find(|l| l.starts_with(&format!("* **{ADR_TITLE}")))
        .expect("the automatic passkey prompt ADR");
    for needle in ["GitHub #893", "NotAllowedError", "userVerification", "RAP1"] {
        assert!(adr.contains(needle), "ADR: {needle}");
    }
    let matrix = read(MATRIX);
    for row in [
        "| RAP1 |", "| RAP2 |", "| RAP3 |", "| RAP4 |", "| RAP5 |", "| RAP6 |", "| RAP7 |",
        "| RAP8 |",
    ] {
        assert_eq!(matrix.matches(row).count(), 1, "{MATRIX}: {row}");
    }
    assert!(exists(WALKTHROUGH), "{WALKTHROUGH}");
    assert!(read(WALKTHROUGH).contains("GitHub #893"));
}
