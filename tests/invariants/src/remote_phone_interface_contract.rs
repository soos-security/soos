//! Static contracts of the new interface of the `soos-remote` phone page (GitHub #921 PR 1, ADR
//! "[2026-12-25] New Interface of the Phone Page", spec `AI/architect_spec_phone_interface.md`;
//! matrix PHI4–PHI11). What the page keeps from before is pinned by the older contracts
//! (`remote_*_contract.rs`); this file pins what is new:
//!
//! - PHI4 the weight of a first load;
//! - PHI5 the sheet that asks before a protected action: nothing leaves before its button, a
//!   double tap or a held key never confirms, and "Cancel" stops everything;
//! - PHI6 the corners of the tab bar: the table of the iPhones, and the one number of the address;
//! - PHI7 five tabs; a function that is off keeps its place and says why;
//! - PHI8 nothing old is shown as current, and the page tries again by itself;
//! - PHI9 the thread of Activity: real records only, an attempt not looked at always in it;
//! - PHI10 one request of each kind at load, and a text for every refusal;
//! - PHI11 the documents.
//!
//! The project has no JavaScript runtime in CI: the checks are static, and the browser bench
//! (`tests/browser`) and `Docs/REMOTE_COMPANION.md` section 9 check the behaviour.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use crate::remote_companion_contract::{read, workspace_root};
use crate::remote_motion_contract::{css_rules, function_text, no_whitespace, strip_js_comments};

const ASSETS_DIR: &str = "crates/remote/assets";
const APP_JS: &str = "crates/remote/assets/app.js";
const SCENE_JS: &str = "crates/remote/assets/scene.js";
const INDEX: &str = "crates/remote/assets/index.html";

/// What a browser loads before the page can be used, and the limit of the whole in bytes
/// (#921 section 10: 260 kB without a font; 225 kB before).
const FIRST_LOAD: [&str; 6] = [
    "index.html",
    "style.css",
    "scene.js",
    "app.js",
    "icon.svg",
    "manifest.webmanifest",
];
const MAX_FIRST_LOAD_BYTES: u64 = 260_000;

/// Every iPhone whose screen size names its corner: width, height, corner, in CSS pixels
/// (#921 section 7). Any other size gets the most common corner, 55 px.
const IPHONES: [(u32, u32, u32); 13] = [
    (375, 812, 41),
    (414, 896, 40),
    (390, 844, 47),
    (428, 926, 53),
    (393, 852, 55),
    (430, 932, 55),
    (402, 874, 62),
    (440, 956, 62),
    (420, 912, 62),
    (320, 568, 0),
    (375, 667, 0),
    (414, 736, 0),
    (0, 0, 55),
];

fn app() -> String {
    strip_js_comments(&read(APP_JS))
}

/// The function `name`, without white space.
fn function(code: &str, name: &str) -> String {
    no_whitespace(function_text(code, name))
}

/// The listener `target.addEventListener("event", …)` written at top level, without white space.
fn listener(code: &str, target: &str, event: &str) -> String {
    let open = format!("\n{target}.addEventListener(\"{event}\", function (");
    let from: Vec<usize> = code.match_indices(&open).map(|(at, _)| at).collect();
    assert_eq!(from.len(), 1, "one `{event}` listener on {target}");
    let end = from[0] + code[from[0]..].find("\n});").expect("closed listener");
    no_whitespace(&code[from[0]..end])
}

/// PHI4: the first load weighs at most 260 kB, and `index.html` names nothing else to load.
#[test]
fn test_phi4_first_load_stays_within_the_budget() {
    let weight: u64 = FIRST_LOAD
        .iter()
        .map(|name| {
            std::fs::metadata(workspace_root().join(ASSETS_DIR).join(name))
                .unwrap_or_else(|e| panic!("{name}: {e}"))
                .len()
        })
        .sum();
    assert!(
        weight <= MAX_FIRST_LOAD_BYTES,
        "the first load weighs {weight} bytes, over {MAX_FIRST_LOAD_BYTES}"
    );
    let html = read(INDEX);
    let mut named: Vec<&str> = Vec::new();
    for attribute in ["src=\"", "href=\""] {
        for (at, _) in html.match_indices(attribute) {
            let from = at + attribute.len();
            named.push(&html[from..from + html[from..].find('"').expect("closed attribute")]);
        }
    }
    // A symbol of the page itself, and the one link that a person follows.
    named.retain(|name| !name.starts_with('#') && *name != "https://github.com/soos-security/soos");
    named.sort_unstable();
    assert_eq!(
        named,
        [
            "app.js",
            // Read by iOS only, when the page is added to the home screen.
            "apple-touch-icon.png",
            "icon.svg",
            "manifest.webmanifest",
            "scene.js",
            "style.css",
        ],
        "what the page loads"
    );
}

/// PHI5: one sheet asks before a protected action. Its button works half a second after the sheet
/// opened, for a press that started on it, never for a held key; `run`, the only thing that sends a
/// request, starts from there; the focus starts on "Cancel".
#[test]
fn test_phi5_a_question_is_answered_by_a_new_press_only() {
    let code = app();
    assert!(code.contains("\nconst SHEET_GUARD_MS = 500;\n"));
    assert_eq!(
        function(&code, "questionReady"),
        "functionquestionReady(){returnquestion!==null&&\
         performance.now()-question.openedAt>=SHEET_GUARD_MS;}"
    );
    let asks = function(&code, "askFirst");
    assert!(asks.contains(
        "question={run:run,purpose:words.purpose,openedAt:performance.now(),pressed:false,};"
    ));
    assert!(
        !asks.contains("run(") && !asks.contains("postJson(") && !asks.contains("fetch("),
        "asking sends nothing: {asks}"
    );
    let open = function(&code, "openQuestionSheet");
    assert!(open.contains("questionSheet.showModal();"), "a modal sheet");
    assert!(
        open.ends_with("questionCancel.focus();}"),
        "the focus starts on Cancel: {open}"
    );
    assert!(listener(&code, "questionConfirm", "pointerdown")
        .contains("if(question!==null){question.pressed=questionReady();}"));
    assert!(listener(&code, "questionConfirm", "keydown")
        .contains("if(event.repeat){event.preventDefault();}"));
    let click = listener(&code, "questionConfirm", "click");
    assert!(
        click.contains(
            "if(!questionReady()||(event.detail!==0&&!question.pressed)){return;}constasked=question;"
        ),
        "the guard comes first: {click}"
    );
    assert!(
        click.ends_with(
            "running.add(asked.purpose);renderFunctions();Promise.resolve(asked.run()).finally(function(){\
             running.delete(asked.purpose);renderFunctions();});"
        ),
        "{click}"
    );
    assert_eq!(
        code.matches(".run()").count(),
        1,
        "nothing else runs what was asked"
    );
}

/// PHI5: "Cancel", Escape, the back gesture and a tap outside stop the passkey check; its sheet closes
/// before the answer is used, and an answer that comes after "Cancel" is thrown away.
#[test]
fn test_phi5_cancel_never_comes_too_late() {
    let code = app();
    assert!(code.contains("\nquestionCancel.addEventListener(\"click\", cancelQuestion);\n"));
    assert!(listener(&code, "questionSheet", "cancel")
        .contains("event.preventDefault();cancelQuestion();"));
    assert!(listener(&code, "questionSheet", "click")
        .contains("if(event.target===questionSheet){cancelQuestion();}"));
    assert!(listener(&code, "questionSheet", "close")
        .contains("if(question!==null||check!==null){dropQuestion();}"));
    for name in ["cancelQuestion", "dropQuestion"] {
        assert!(
            function(&code, name).contains("if(check!==null){check.abort();check=null;"),
            "{name} stops the check"
        );
    }
    assert_eq!(
        function(&code, "answered"),
        "functionanswered(asked,answer){returnanswer.then(\
         function(credential){endCheck(asked);returnpassed(asked,credential);},\
         function(error){endCheck(asked);throwpassed(asked,error);});}"
    );
    assert_eq!(
        function(&code, "passed"),
        "functionpassed(asked,value){if(asked!==null&&asked.signal.aborted){\
         throwfixedError(\"\");}returnvalue;}"
    );
    for name in ["getAssertion", "requestEnroll"] {
        assert!(
            no_whitespace(&code).contains(&format!("function{name}(")),
            "{name} exists"
        );
    }
    assert_eq!(
        code.matches("navigator.credentials.get(").count()
            + code.matches("navigator.credentials.create(").count(),
        2,
        "two ceremonies"
    );
    assert_eq!(
        no_whitespace(&code)
            .matches("answered(asked,navigator.credentials.")
            .count(),
        2,
        "both answer through `answered`"
    );
}

/// PHI6: the table of the iPhones, in the home-screen app held upright only; a browser tab, a tablet
/// and a computer have no corner to follow. The bar takes the corner of the screen minus its distance
/// to the edge.
#[test]
fn test_phi6_the_bar_takes_the_corner_of_the_phone() {
    const UPRIGHT: &str = "(display-mode: standalone) and (orientation: portrait)";
    let rules = css_rules();
    let value = |at: Option<&str>, property: &str| -> Vec<String> {
        rules
            .iter()
            .filter(|r| r.at.as_deref() == at && r.selectors == [":root"])
            .flat_map(|r| &r.decls)
            .filter(|(p, _)| p == property)
            .map(|(_, v)| v.clone())
            .collect()
    };
    let mut seen = 0usize;
    for (width, height, corner) in IPHONES {
        let at = if width == 0 {
            format!("@media {UPRIGHT} and (max-width: 500px)")
        } else {
            format!(
                "@media {UPRIGHT} and (device-width: {width}px) and (device-height: {height}px)"
            )
        };
        assert_eq!(
            value(Some(&at), "--iphone"),
            [format!("{corner}px")],
            "{width} × {height}"
        );
        seen += 1;
    }
    let all = rules
        .iter()
        .flat_map(|r| &r.decls)
        .filter(|(p, _)| p == "--iphone")
        .count();
    assert_eq!(all, seen + 1, "the table, and the 0 of every other place");
    assert_eq!(value(None, "--iphone"), ["0px"]);
    assert_eq!(value(None, "--phone"), ["0px"]);
    assert_eq!(value(None, "--screen-radius"), ["var(--phone)"]);
    assert_eq!(
        value(
            Some("@supports (-webkit-touch-callout: none)"),
            "--screen-radius"
        ),
        ["var(--iphone)"],
        "the table is for iOS only"
    );
    assert_eq!(
        value(None, "--r-follow"),
        ["max(var(--r-bar), calc(var(--screen-radius) - 16px))"]
    );
}

/// PHI6: the soos app for Android gives the exact corner in the address, `#r=` and one or two
/// digits, 0 to 80; anything else is ignored. It is the only value of an address that reaches a
/// style, as a number.
#[test]
fn test_phi6_the_corner_of_an_address_is_a_checked_number() {
    let code = app();
    let read_fragment = function(&code, "readFragment");
    assert!(read_fragment.contains("constradius=/^#r=([0-9]{1,2})$/.exec(hash);"));
    assert!(read_fragment.contains(
        "elseif(radius!==null&&Number(radius[1])<=80){scene.corner(Number(radius[1]));}"
    ));
    assert_eq!(code.matches("scene.corner(").count(), 1);
    let scene = no_whitespace(&strip_js_comments(&read(SCENE_JS)));
    assert!(scene.contains(
        "functioncorner(radius){root.style.setProperty(\"--screen-radius\",radius+\"px\");}"
    ));
    assert_eq!(scene.matches("--screen-radius").count(), 1);
}

/// PHI7: five tabs, always there once signed in, each with its panel; `aria-current` names the open
/// one. Signed out there is none.
#[test]
fn test_phi7_five_tabs_and_their_panels() {
    let html = read(INDEX);
    let values = |attribute: &str| -> Vec<&str> {
        html.match_indices(attribute)
            .map(|(at, _)| {
                let from = at + attribute.len();
                &html[from..from + html[from..].find('"').expect("closed attribute")]
            })
            .collect()
    };
    assert_eq!(
        values("data-tab=\""),
        ["pc", "live", "protect", "activity", "settings"]
    );
    assert_eq!(
        values("data-panel=\""),
        ["pc", "live", "protect", "activity", "settings", "login", "enroll"]
    );
    let code = app();
    let show = function(&code, "showPanel");
    assert!(show.contains("constalone=name===\"login\"||name===\"enroll\";"));
    assert!(show.contains("tabsNode.hidden=alone;"));
    assert!(show.contains(
        "if(button.dataset.tab===openTab){button.setAttribute(\"aria-current\",\"page\");}\
         else{button.removeAttribute(\"aria-current\");}"
    ));
    assert!(
        show.contains("if(name!==\"live\"){stopCameraView("),
        "leaving Live stops the camera"
    );
}

/// PHI7: the cards of Protect are in the page whatever the PC allows: no script hides one, and a
/// function that is off on the PC, or that the browser cannot do, says so on its line.
#[test]
fn test_phi7_a_function_that_is_off_keeps_its_place() {
    let html = read(INDEX);
    let code = app();
    for (class, node) in [
        ("ring", "ringSection"),
        ("locate", "locateSection"),
        ("intruder", "intruderSection"),
        ("lost", "lostSection"),
    ] {
        assert!(
            html.contains(&format!("<section class=\"card {class} fold\">")),
            "{class} is in the page, shown"
        );
        assert!(
            !code
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '.')
                .any(|word| word == format!("{node}.hidden")),
            "no script hides {class}"
        );
    }
    assert!(
        code.contains("\"Off on this PC. It can be turned on in soos on the PC, in Settings.\"")
    );
    // The desktop app never turns `intruder_alarm` on: Settings gives the line to write.
    let alarm = html
        .split_once("<section class=\"card intruder fold\">")
        .and_then(|(_, rest)| rest.split_once("</section>"))
        .unwrap()
        .0;
    assert!(alarm.contains(
        "Off on this PC. Settings, Protection, in soos on the PC says how to turn it on."
    ));
    assert!(!alarm.contains("It can be turned on in soos"));
    for line in [
        "ringFeedback",
        "locateFeedback",
        "intruderFeedback",
        "lostFeedback",
    ] {
        assert!(
            code.contains(&format!("offReason({line},")),
            "{line} says why the function is off"
        );
    }
    // What the PC said about the lock, the unlock and the passkeys, one reason at a time.
    for (name, body) in [
        (
            "lockRefusal",
            "if(access.lock===\"off\"){returnLOCK_OFF_TEXT;}\
             if(access.lock===\"tailnet_only\"){returnLOCK_TAILNET_TEXT;}\
             returnactionsOffered()?null:PASSKEY_UNSUPPORTED_TEXT;}",
        ),
        (
            "unlockRefusal",
            "if(!browserCapabilities().webauthn){returnPASSKEY_UNSUPPORTED_TEXT;}\
             if(access.passkeys===false){returnNO_PASSKEY_TEXT;}\
             returnaccess.unlock_enabled===false?UNLOCK_OFF_TEXT:null;}",
        ),
        (
            "passkeyRefusal",
            "if(!answering){returnSILENT_TEXT;}\
             if(!browserCapabilities().webauthn){returnPASSKEY_UNSUPPORTED_TEXT;}\
             returnaccess.passkeys===false?NO_PASSKEY_TEXT:null;}",
        ),
    ] {
        assert_eq!(
            function(&code, name),
            format!("function{name}(){{{body}"),
            "{name}"
        );
    }
}

/// PHI7: the camera view ends with what showed it: the session, the page that is hidden, the page
/// that is left. Another tab is in `test_phi7_five_tabs_and_their_panels`.
#[test]
fn test_phi7_the_camera_closes_with_the_page() {
    let code = app();
    assert!(function(&code, "showLogin").contains("stopCameraView(null);"));
    let hidden = listener(&code, "document", "visibilitychange");
    let stop = hidden
        .find("stopCameraView(\"Cameraviewstopped(pagehidden)\");")
        .expect("a hidden page closes the camera");
    assert!(hidden.find("}else{").expect("hidden") < stop, "{hidden}");
    let left = listener(&code, "window", "pagehide");
    assert!(left.contains("stopCameraView(null);"), "{left}");
    assert!(
        left.contains("showLocateBefore();setText(locateFeedback,\"\");"),
        "neither the position nor the wait for it: {left}"
    );
}

/// PHI8 (#921 section 15, defect 2): after 45 s without news, or a failed request, the state is
/// "Unreachable", whatever the last answer was; the open question closes; the page asks again alone,
/// later and later, only while it is visible.
#[test]
fn test_phi8_nothing_old_is_shown_as_current() {
    let code = app();
    let updated = function(&code, "renderUpdated");
    let lost = updated
        .find("if(answering&&Date.now()-lastEventAt>STALE_UI_MS){loseThePc();}")
        .expect("the age of the last answer is read first");
    let drawn = updated
        .find("render(latest,answering);")
        .expect("then drawn");
    assert!(lost < drawn, "{updated}");
    let lose = function(&code, "loseThePc");
    for needle in [
        "answering=false;",
        "clearBattery();",
        "closeQuestion();",
        "stopRingPolling();stopIntruderPolling();",
        "render(latest===null?{state:\"unreachable\"}:latest,false);",
        "if(retryTimer===null&&!signedOut&&document.visibilityState===\"visible\"){",
        "retryWait=Math.min(2*retryWait,RETRY_MAX_MS);",
    ] {
        assert!(lose.contains(needle), "loseThePc: {needle}");
    }
    assert!(function(&code, "render").contains("conststate=reachable?view.state:\"unreachable\";"));
    for (name, value) in [
        ("STALE_UI_MS", "45000"),
        ("RETRY_FIRST_MS", "2000"),
        ("RETRY_MAX_MS", "30000"),
    ] {
        assert!(
            code.contains(&format!("\nconst {name} = {value};\n")),
            "{name}"
        );
    }
    let accept = function(&code, "accept");
    assert!(
        accept.contains("if(moved){stateMoved();"),
        "a question about another state closes: {accept}"
    );
    // One line writes the state, in `render`, from an answer of the PC; the two words are in the
    // list of labels and nowhere else.
    for write in [
        "setText(stateNode,",
        "stateNode.dataset.state =",
        "statTile.dataset.state =",
    ] {
        assert_eq!(code.matches(write).count(), 1, "`{write}` is written once");
        assert!(function_text(&code, "render").contains(write), "{write}");
    }
    for word in ["\"Locked\"", "\"Unlocked\""] {
        assert_eq!(code.matches(word).count(), 1, "{word} is a label only");
    }
}

/// PHI5 and PHI8: a question, and a passkey check that was started for the old state, stop when the PC
/// changes state. A hidden page and a silent PC close the question, so that no press is waiting when
/// the person comes back; they do not stop a check, because on a phone the window of the passkey
/// itself can hide the page, which closes the stream, and its answer is a new act of the person. A
/// page that is left keeps neither.
#[test]
fn test_phi5_what_was_asked_ends_with_what_it_was_asked_of() {
    let code = app();
    assert_eq!(
        function(&code, "stateMoved"),
        "functionstateMoved(){if(question!==null||(check!==null&&check.purpose!==\"login\"&&\
         check.purpose!==\"enroll\")){cancelQuestion();}}"
    );
    assert_eq!(code.matches("stateMoved();").count(), 1, "a new state");
    let accept = function(&code, "accept");
    assert!(
        accept.contains("constmoved=latest!==null&&latest.state!==view.state;"),
        "{accept}"
    );
    assert!(accept.contains("if(moved){stateMoved();"), "{accept}");
    assert_eq!(
        function(&code, "closeQuestion"),
        "functioncloseQuestion(){if(check===null){dropQuestion();}}"
    );
    assert_eq!(
        code.matches("closeQuestion();").count(),
        2,
        "a silent PC, a hidden page"
    );
    let lost = function(&code, "loseThePc");
    assert!(
        lost.contains("if(changed){clearBattery();closeQuestion();"),
        "{lost}"
    );
    let hidden = listener(&code, "document", "visibilitychange");
    assert!(
        hidden.contains("}else{closeQuestion();closeStream();stopRetry();"),
        "a hidden page closes the question: {hidden}"
    );
    let left = listener(&code, "window", "pagehide");
    assert!(left.contains("dropQuestion();"), "{left}");
}

/// PHI5: "Cancel" stops the request for the challenge too, and its failure is the one of a cancelled
/// check: it writes nothing on the line of a later question.
#[test]
fn test_phi5_a_cancelled_question_answers_nothing_later() {
    let post = function(&app(), "postJson");
    assert!(
        post.contains("headers:headers,signal:signalOf(asked)};"),
        "{post}"
    );
    assert!(
        post.contains("function(error){endCheck(asked);throwpassed(asked,error);}"),
        "{post}"
    );
}

/// PHI5: the lock is asked for once. Its three buttons (PC, Live, Activity) go off together at the
/// press, and are on or off together after each answer.
#[test]
fn test_phi5_the_three_lock_buttons_go_off_together() {
    let code = app();
    let ask = function(&code, "requestLock");
    let off = "lockButtons.forEach(function(button){button.disabled=true;});";
    assert!(
        ask.find(off).expect("all of them") < ask.find("fetch(LOCK_PATH").expect("sent"),
        "{ask}"
    );
    assert!(function(&code, "render")
        .contains("lockButtons.forEach(function(button){button.disabled=lockButton.disabled;});"));
    for alone in ["lockForView.disabled", "answerLockButton.disabled"] {
        assert!(!code.contains(alone), "{alone} is not decided apart");
    }
}

/// PHI8: an answer that the stream overtook is not drawn, whatever the clock of the PC says. What was
/// read before a silence is forgotten ("All quiet" comes from a new answer only), and what the stream
/// does not carry is asked again: the ring, the alarm and the camera at once, the rest with the next
/// try, whose pause starts again only once the state itself was read. A PC that refuses one question while its stream
/// works is not asked without a pause.
#[test]
fn test_phi8_a_late_answer_is_not_the_present() {
    let code = app();
    let status = function(&code, "fetchStatus");
    assert!(
        status.contains("{constbefore=latest;fetch(STATUS_PATH,"),
        "{status}"
    );
    assert!(
        status
            .contains("retryWait=RETRY_FIRST_MS;if(source===null||latest===before){accept(view);}"),
        "{status}"
    );
    let accept = function(&code, "accept");
    assert!(accept.starts_with("functionaccept(view){constback=!answering&&latest!==null;"));
    let forget = accept
        .find("if(back){alertsView=null;missed.add(fetchAlerts);}")
        .expect("old attempts are forgotten");
    assert!(forget < accept.find("render(view,true);").expect("drawn"));
    // The others are forgotten at the loss: an answer that comes before the state is kept.
    let lost = function(&code, "loseThePc");
    let forget = lost
        .find(
            "ringView=null;intruderView=null;cameraNow=null;\
             missed.add(fetchRing).add(fetchIntruder).add(fetchCamera);",
        )
        .expect("the ring, the alarm and the camera are forgotten");
    assert!(forget < lost.find("renderFunctions();").expect("drawn"));
    // What was forgotten or missed is asked with the news; the pause of the tries is kept.
    assert!(
        accept.ends_with("if(!back||retryTimer!==null){missed.forEach(function(ask){ask();});}}"),
        "{accept}"
    );
    for word in ["resume(", "stopRetry(", "retryWait"] {
        assert!(!accept.contains(word), "the pause is kept: {accept}");
    }
    assert!(function(&code, "resume")
        .starts_with("functionresume(){stopRetry();fetch(AUTH_STATE_PATH,"));
    assert!(function(&code, "openStream").starts_with(
        "functionopenStream(){closeStream();if(document.visibilityState!==\"visible\"){return;}"
    ));
    assert_eq!(
        code.matches("retryWait = RETRY_FIRST_MS;").count(),
        2,
        "at load, and once the state was read"
    );
}

/// PHI8: a ring or an alarm that cannot be read is not kept on screen. One failure is a busy PC: the
/// page asks again; after three in a row it says that it does not know. Opening Protect asks for both.
#[test]
fn test_phi8_a_ring_that_cannot_be_read_is_not_kept() {
    let code = app();
    assert!(code.contains("\nconst MISSES_MAX = 3;\n"));
    for (name, draw, stop) in [
        ("fetchRing", "renderRing(null);", "stopRingPolling"),
        (
            "fetchIntruder",
            "renderIntruder(null);",
            "stopIntruderPolling",
        ),
    ] {
        let ask = function(&code, name);
        let misses = if name == "fetchRing" {
            "ringMisses"
        } else {
            "intruderMisses"
        };
        assert!(
            ask.contains(&format!("{misses}=0;")),
            "{name}: an answer starts again"
        );
        assert!(
            ask.contains(&format!(
                ".catch(function(){{{misses}+=1;if({misses}>=MISSES_MAX&&!signedOut){{{draw}}}}});"
            )),
            "{name}: {ask}"
        );
        assert!(!ask.contains(stop), "{name} goes on after one failure");
    }
    // Both are asked again when Protect opens, and with the next news of the PC (every 15 s).
    assert!(function(&code, "showTab")
        .contains("if(name===\"protect\"&&answering){fetchRing();fetchIntruder();}"));
    for (name, misses) in [
        ("renderRing", "ringMisses"),
        ("renderIntruder", "intruderMisses"),
    ] {
        assert!(
            function(&code, name).contains(&format!("answering&&{misses}>=MISSES_MAX")),
            "{name} says that it does not know"
        );
    }
}

/// PHI8: one refused answer never leaves the page with an old state or without one. Every reader
/// says who asks, and what could not be read is asked again with the next news of the PC.
#[test]
fn test_phi8_what_was_missed_is_asked_again() {
    let code = app();
    assert_eq!(
        function(&code, "getJson"),
        "functiongetJson(path,ask){missed.delete(ask);\
         returnfetch(path,{method:\"GET\",cache:\"no-store\"})\
         .then(function(response){if(!response.ok){thrownewError(\"status\"+response.status);}\
         returnresponse.json();})\
         .catch(function(error){missed.add(ask);throwerror;});}"
    );
    let mut readers: Vec<&str> = code
        .match_indices("getJson(")
        .filter(|(at, _)| !code[..*at].ends_with("function "))
        .map(|(at, call)| {
            let args = &code[at + call.len()..];
            args[..args.find(')').expect("closed")]
                .split_once(", ")
                .expect("who asks")
                .1
        })
        .collect();
    readers.sort_unstable();
    assert_eq!(
        readers,
        [
            "fetchAlerts",
            "fetchCamera",
            "fetchIntruder",
            "fetchOffline",
            "fetchPasskeys",
            "fetchPush",
            "fetchRing"
        ]
    );
    for ask in readers {
        assert!(
            function(&code, ask).contains(&format!(",{ask})")),
            "{ask} is the reader that is asked again"
        );
    }
}

/// PHI7: the page never offers less because of the view that just ended here, and a view that is
/// open elsewhere is followed while Live is on screen, one question at a time: a slow network never
/// fills with them. Nothing is asked once the camera is idle, nor under a hidden page.
#[test]
fn test_phi7_the_camera_of_the_pc_is_followed() {
    let code = app();
    assert!(code.contains("\nconst CAMERA_FREE_MS = 3000;\n"));
    assert!(function(&code, "endCameraView").contains("cameraFreeAt=Date.now()+CAMERA_FREE_MS;"));
    assert!(function(&code, "renderCamera")
        .contains("conststreaming=view.state!==\"idle\"&&Date.now()>cameraFreeAt;"));
    assert_eq!(
        function(&code, "followCamera"),
        "functionfollowCamera(){if(shownPanel===\"live\"&&document.visibilityState===\"visible\"&&\
         cameraController===null&&cameraNow!==null&&cameraNow!==cameraAsked&&\
         cameraNow.enabled===true&&\
         cameraNow.state!==\"idle\"){cameraAsked=cameraNow;fetchCamera();}}"
    );
    assert_eq!(code.matches("followCamera();").count(), 1);
    assert!(
        code.contains("\nconst CAMERA_BUSY_TEXT = \"A camera view is already open on the PC.\";\n"),
        "the page cannot know whose view it is"
    );
    let tick = function(&code, "renderUpdated");
    assert!(
        tick.find("if(!answering){").expect("a silent PC first")
            < tick.find("followCamera();").expect("each second"),
        "{tick}"
    );
}

/// PHI8: a sentence that says "today" or "did not confirm" is true each time it is on screen, and
/// "Signed out" is said only when the PC ended the session.
#[test]
fn test_phi8_a_sentence_does_not_outlive_its_truth() {
    let code = app();
    assert!(function(&code, "renderLocate").contains(
        "setText(locateLine,\"Positionfound\"+whenText(locatePosition.at));\
         setText(locatePrecision,\"Within\"+locatePosition.within+\"m,\"+datedText(locatePosition.at));"
    ));
    assert_eq!(
        code.matches("\"today \"").count(),
        1,
        "written by datedText only"
    );
    assert!(function(&code, "accept").contains(
        "if(moved){stateMoved();[lockLine,feedbackNode].forEach(function(line){\
         if(line.textContent.startsWith(UNCONFIRMED_TEXT)){setText(line,\"\");}});}"
    ));
    let known = "\"The PC did not confirm";
    assert!(code.contains(&format!("\nconst UNCONFIRMED_TEXT = {known}\";\n")));
    assert!(function(&code, "requestLogout").ends_with(
        ".finally(function(){showLogin(\"Signedout\");}).then(function(outcome){\
         if(outcome.status!==200){throwfixedError(\"\");}}).catch(function(){\
         setText(loginFeedback,\"ThePCdidnotconfirm:thisphonemaystillbesignedin.\
         Openthepageagaintosignout.\");});}"
    ));
    assert!(function(&code, "renderOffline").contains("renderPush(pushView);"));
    assert!(function(&code, "armIntruder")
        .ends_with(".finally(function(){renderIntruder(intruderView);fetchIntruder();});}"));
}

/// PHI8: "The screen is locked" is said while the PC says so, and once it opened again the page no
/// longer says that lost mode is on: it cannot read it, and it offers it again.
#[test]
fn test_phi8_lost_mode_is_not_claimed_after_the_pc_opened() {
    let code = app();
    let accept = function(&code, "accept");
    assert!(
        accept.contains("if(changed){if(view.state===\"unlocked\"){lostModeSentAt=null;}"),
        "{accept}"
    );
    assert!(function(&code, "renderLostMode").contains(
        "lostSection.querySelector(\".lost-locked\").hidden=!(answering&&latest.state===\"locked\");"
    ));
    assert!(function(&code, "renderFunctions").contains("renderLostMode();"));
    assert!(read(INDEX).contains("<span class=\"lost-locked\">The screen is locked.</span>"));
}

/// PHI7 and PHI1: the rights of this phone are drawn each time the PC gives them, not only when its
/// state changes: a phone that was just linked can use lost mode and the position at once, and a
/// function that was turned off is no longer offered. "Ask again" is offered with "Ask the PC" only.
#[test]
fn test_phi7_the_rights_of_the_phone_are_drawn_when_they_are_read() {
    let code = app();
    let show = function(&code, "showApp");
    let read = show.find("access=state;").expect("the rights are kept");
    assert!(
        show[read..].ends_with("renderFunctions();offerTour();}"),
        "{show}"
    );
    assert!(function(&code, "renderLocate")
        .contains("running.has(\"locate\");locateAgainButton.disabled=locateButton.disabled;"));
}

/// PHI7: the full-screen camera is above every tile. Each tile is a layer of its own, so where the
/// browser has no full screen for an element (iPhone) the tile of the picture has to come first.
#[test]
fn test_phi7_no_tile_covers_the_full_screen_camera() {
    let rules = css_rules();
    let raised = rules
        .iter()
        .find(|r| r.selectors == ["html.camera-lock .card.camera"])
        .expect("the tile of the camera is raised");
    assert_eq!(raised.at, None, "whatever the screen");
    assert_eq!(raised.decls, [("z-index".to_string(), "1".to_string())]);
    assert!(
        no_whitespace(&read(INDEX))
            .contains("<sectionclass=\"cardcamera\"><divclass=\"camera-stage\""),
        "it is the tile that holds the picture"
    );
    assert!(function(&app(), "applyCameraFull").contains("toggle(\"camera-lock\",cameraFull);"));
}

/// PHI7: the button of an action is off from its question to the answer of the PC, and comes back
/// then, however the check ended; another button never waits for it. A view lasts what the PC said
/// when the question was asked.
#[test]
fn test_phi7_a_button_comes_back_once_the_pc_answered() {
    let code = app();
    // `running` is written by the press of the sheet only: test_phi5_a_question_is_answered_…
    assert_eq!(code.matches("running.add(").count(), 1);
    for (name, purpose, draw) in [
        ("requestLostMode", "lostMode", "renderLostMode"),
        ("requestLocate", "locate", "renderLocate"),
        ("startCameraView", "cameraView", "renderCamera"),
        ("requestRing", "ring", "renderRing"),
        ("disarmIntruder", "intruderDisarm", "renderIntruder"),
    ] {
        let ask = function(&code, name);
        assert!(ask.contains(&format!("purpose:\"{purpose}\"")), "{name}");
        assert!(
            ask.contains("returnpostJson(")
                && !ask.contains("{postJson(")
                && !ask.contains(";postJson("),
            "{name}: its end is known"
        );
        assert!(
            function(&code, draw).contains(&format!("||running.has(\"{purpose}\");")),
            "{draw} keeps the button off"
        );
    }
    assert!(
        !code.contains("|| check !== null;"),
        "a check stops no other button"
    );
    // An unlock whose answer never comes: the button comes back with "The PC did not confirm".
    assert!(function(&code, "requestUnlock").contains(
        "if(unlockRequestedAt!==0){running.delete(\"unlock\");unlockRequestedAt=0;syncPending();"
    ));
    let start = function(&code, "startCameraView");
    assert!(
        start.contains("constlasts=cameraNow.max_view_s;"),
        "{start}"
    );
    assert!(
        start.contains("returnopenCameraStream(path,lasts);"),
        "{start}"
    );
    let open = function(&code, "openCameraStream");
    assert!(open.starts_with("functionopenCameraStream(path,lasts){"));
    assert!(open.contains("cameraEndsAt=Date.now()+lasts*1000;"));
}

/// PHI9: the thread is made of what the PC answered and of nothing else: the attempts and the times
/// offline. The latest come first; an attempt that was not looked at is always in it; "nothing" is
/// said only when both lists were read.
#[test]
fn test_phi9_the_thread_shows_real_records() {
    let code = app();
    let thread = function(&code, "renderThread");
    assert!(thread.starts_with(
        "functionrenderThread(){constlines=\
         attemptLines(alertsView===null?[]:alertsView.history,false)\
         .concat(attemptLines(alertsView===null?[]:alertsView.acknowledged,true))\
         .concat(offlineLines())"
    ));
    for needle in [
        ".sort(function(a,b){returnb.at-a.at;});",
        "returnthreadOpen||index<THREAD_SHOWN||entry.waits;",
        "constempty=lines.length===0&&alertsView!==null&&offlineView!==null?\
         \"Nothingwasrecordedlately.\":\"\";",
    ] {
        assert!(thread.contains(needle), "renderThread: {needle}");
    }
    assert!(code.contains("\nconst THREAD_SHOWN = 5;\n"));
    assert!(function(&code, "attemptLines").contains("waits:!seen,"));
}

/// PHI10 (#921 section 15, defects 3, 5 and 6): the page asks once at load; a page that the browser
/// gives back asks again; a refusal of the address has its own sentence, and a person who never
/// signed in is not told that a session ended.
#[test]
fn test_phi10_one_load_and_a_text_for_each_refusal() {
    let code = app();
    assert!(code.trim_end().ends_with("\nresume();"), "asked at load");
    assert_eq!(code.matches("\nresume();").count(), 1, "once");
    let shown = {
        let at = code
            .find("\nwindow.addEventListener(\"pageshow\", function (event) {")
            .expect("pageshow");
        no_whitespace(&code[at..at + code[at..].find("\n});").expect("closed")])
    };
    assert!(
        shown.ends_with("if(event.persisted){resume();}"),
        "a first load is not a return: {shown}"
    );
    let reasons = {
        let at = code
            .find("\nconst PASSKEY_REASONS = {")
            .expect("the shared refusals");
        &code[at..at + code[at..].find("\n};").expect("closed")]
    };
    for result in [
        "passkey_rejected",
        "login_required",
        "rate_limited",
        "unavailable",
        "forbidden",
        "misdirected_request",
    ] {
        assert!(reasons.contains(&format!("\n  {result}: ")), "{result}");
    }
    assert!(function(&code, "sessionEnded").contains(
        "showLogin(access.session===true||access.mode===\"funnel\"?SESSION_ENDED_TEXT:NEEDS_SESSION_TEXT);"
    ));
    assert!(function(&code, "locateFailed").contains("locate_tailnet_only:LOCATE_TAILNET_TEXT,"));
    // The alarm is asked again when the attempts changed, not at each copy of the same answer.
    assert!(function(&code, "renderAlerts").contains(
        "if(alertsView!==null&&view.state===\"active\"&&answering&&\
         JSON.stringify(view)!==JSON.stringify(alertsView)){fetchIntruder();}"
    ));
}

/// PHI10: the browser bench compares the page with the fixed texts of `app.js`: each one it names
/// exists, or its test could never pass.
#[test]
fn test_phi10_the_browser_bench_reads_texts_that_exist() {
    let code = read(APP_JS);
    let mut seen = 0usize;
    for entry in std::fs::read_dir(workspace_root().join("tests/browser/specs")).expect("specs") {
        let path = entry.expect("spec").path();
        let spec = std::fs::read_to_string(&path).expect("spec text");
        for (at, call) in spec.match_indices("appText(\"") {
            let from = at + call.len();
            let name = &spec[from..from + spec[from..].find('"').expect("closed name")];
            assert!(
                code.contains(&format!("\nconst {name} =")),
                "{}: app.js has no {name}",
                path.display()
            );
            seen += 1;
        }
    }
    assert!(seen > 5, "the bench names texts: {seen}");
}

/// PHI11: the documents tell the page that exists: one decision that says what does not move, the
/// spec with its two annexes, the tokens of the phone in the motion chapter, the page of the
/// companion without a word of the old screens, a prototype that asks the network for nothing.
#[test]
fn test_phi11_the_documents_follow_the_page() {
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .lines()
        .find(|line| line.contains("**[2026-12-25] New Interface of the Phone Page"))
        .expect("the decision is one line of AI/DECISIONS.md");
    for needle in [
        "Content Security Policy is the same byte for byte",
        "opens no Internet socket",
        "nothing is optimistic",
        "no request leaves before its button",
        "anybody else gets the answer of before",
        "AbortController",
        "260,000 bytes",
    ] {
        assert!(adr.contains(needle), "the decision says: {needle}");
    }
    let spec = read("AI/architect_spec_phone_interface.md");
    for heading in ["## 2. What must not change", "# Annex A", "# Annex B"] {
        assert!(spec.contains(heading), "{heading}");
    }

    // The tokens of the phone are written once, with the value of the style sheet.
    let motion = read("Docs/UI_MOTION.md");
    let chapter = motion
        .split("\n## ")
        .find(|part| part.starts_with("14. The phone page"))
        .expect("the motion chapter of the phone");
    let css = read("crates/remote/assets/style.css");
    for token in [
        "--t-choice",
        "--t-line",
        "--t-padlock",
        "--t-waiting",
        "--ease-phone",
    ] {
        let start = format!("  {token}: ");
        let value = css
            .lines()
            .find_map(|line| line.strip_prefix(start.as_str()))
            .unwrap_or_else(|| panic!("{token} is a token"))
            .trim_end_matches(';');
        let row = format!("| `{token}` | `{value}` |");
        assert!(chapter.contains(&row), "Docs/UI_MOTION.md 14.4: {row}");
    }

    let guide = read("Docs/REMOTE_COMPANION.md");
    for old in [
        "reveal.js",
        "Unlock now",
        "Start camera view",
        "Skip tour",
        "Enable notifications",
        "*Acknowledge*",
    ] {
        assert!(!guide.contains(old), "the guide still says {old:?}");
    }
    let html = read(INDEX);
    for word in [
        "Unlock the PC",
        "Start the view",
        "Discover soos",
        "Turn on notifications",
    ] {
        assert!(
            html.contains(word) && guide.contains(word),
            "{word:?} is on the page and in its guide"
        );
    }

    let prototype = read("Docs/prototypes/phone_app_prototype.html");
    for request in [
        "http://",
        "https://",
        "fetch(",
        "XMLHttpRequest",
        "<link",
        "@import",
    ] {
        assert!(!prototype.contains(request), "the prototype has {request}");
    }

    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for id in 1..=12 {
        assert!(
            matrix.contains(&format!("| PHI{id} |")),
            "matrix row PHI{id}"
        );
    }
    assert!(workspace_root()
        .join("AI/walkthroughs/482_phone_interface.md")
        .is_file());
}
