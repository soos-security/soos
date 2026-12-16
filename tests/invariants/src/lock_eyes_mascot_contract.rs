//! Static contracts of the lock-screen mascot, PRs B0 and B1a (GitHub #840, architect spec
//! `AI/architect_spec_lock_eyes_mascot.md` revision 3 §0.3, §2.1, §3.1–§3.6, §7.4, §11.2,
//! §11.3; plan-evaluator report of 2026-12-14 at `5e0f2fad`, findings N4 and N5; matrix LEY28,
//! LEY29, LEY32):
//!
//! - B0: the trimmed reference mockups in `AI/reference/` carry the "not shipped" header and no
//!   sunglasses egg, Konami listener, `G` key toggle, external font, "lens" or non-Classic
//!   padlock candidate;
//! - the pointer fail-safe of `LockEyesEyes.qml`: `onPressed` starts with
//!   `mouse.accepted = false` and decides with `Core.stageAccepts` inside `try`, the other
//!   handlers are guarded, the `MouseArea` is disabled once faulted, `fault()` drops the stage
//!   and `rebuild()` recreates it; no click handler, grab or cursor change;
//! - the locker hooks never throw: each hook body is one `try` block, every documented locker
//!   call is guarded, and `keystroke()` restarts its own one-shot backstop `Timer` (N5);
//! - the probe entry point `debugFall()` is gated on `probe === true` and only enqueues
//!   synthesized pointer events; the mascot offscreen probe script and its `./save.sh` call;
//! - the new core modules of B1a exist; Docs §14 documents the optional `keepOut` `Binding`.
//!
//! PR A's `lock_eyes_contract` stays as it is; its helpers are private, so the few needed here
//! are repeated. Group filter while iterating: `cargo test -p soos-invariants lock_eyes_mascot`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use std::fs;
use std::path::{Path, PathBuf};

const MODULE_DIR: &str = "packaging/quickshell/SoosLockEyes";
const EYES_QML: &str = "packaging/quickshell/SoosLockEyes/LockEyesEyes.qml";
const WIDGET_DOC: &str = "Docs/LOCKSCREEN_WIDGET.md";
const MOCKUP_V27: &str = "AI/reference/lock_eyes_mascot_v27.html";
const MOCKUP_FORMS: &str = "AI/reference/mascot_forms_v14.html";
const MASCOT_PROBE: &str = "scripts/lock_eyes_mascot_qml_check.sh";
const HOOKS: [&str; 3] = ["passwordRejected", "unlocking", "keystroke"];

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

fn exists(rel: &str) -> bool {
    workspace_root().join(rel).exists()
}

/// QML or JS text without `//` and `/* */` comments (string literals kept).
fn code_only(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut quote: Option<char> = None;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if let Some(q) = quote {
            out.push(c);
            if c == '\\' {
                if let Some(n) = next {
                    out.push(n);
                    i += 1;
                }
            } else if c == q || c == '\n' {
                quote = None;
            }
            i += 1;
            continue;
        }
        if c == '"' || c == '\'' || c == '`' {
            quote = Some(c);
            out.push(c);
            i += 1;
            continue;
        }
        if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && next == Some('*') {
            i += 2;
            while i < chars.len() && !(chars[i] == '*' && chars.get(i + 1) == Some(&'/')) {
                if chars[i] == '\n' {
                    out.push('\n');
                }
                i += 1;
            }
            i += 2;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// The text between the `{` at or after byte `from` and its matching `}`.
fn brace_body(code: &str, from: usize) -> Option<&str> {
    let open = from + code[from..].find('{')?;
    let mut depth = 0usize;
    for (i, c) in code[open..].char_indices() {
        if c == '{' {
            depth += 1;
        } else if c == '}' {
            depth -= 1;
            if depth == 0 {
                return Some(&code[open + 1..open + i]);
            }
        }
    }
    None
}

/// The blocks `Name { ... }` of a QML text, for a type name.
fn blocks<'a>(code: &'a str, name: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = code[from..].find(name) {
        let start = from + at;
        from = start + name.len();
        let before = code[..start].chars().last();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
            continue;
        }
        let rest = &code[from..];
        if !rest.trim_start().starts_with('{') {
            continue;
        }
        if let Some(body) = brace_body(code, from) {
            out.push(body);
        }
    }
    out
}

/// The body of `function name(` in a QML text.
fn function_body<'a>(code: &'a str, name: &str) -> &'a str {
    let at = code
        .find(&format!("function {name}("))
        .unwrap_or_else(|| panic!("LockEyesEyes.qml has function {name}()"));
    brace_body(code, at).expect("a function body")
}

/// The body of the handler `name:` inside a block.
fn handler<'a>(block: &'a str, name: &str) -> Option<&'a str> {
    let at = block.find(&format!("{name}:"))?;
    brace_body(block, at)
}

/// The value of `key:` inside a QML block (to the end of the line or the next `;`).
fn property<'a>(block: &'a str, key: &str) -> Option<&'a str> {
    block.split(['\n', ';']).find_map(|l| {
        let t = l.trim();
        t.strip_prefix(key)
            .and_then(|r| r.trim_start().strip_prefix(':'))
            .map(str::trim)
    })
}

/// Whether `body` is exactly one `try { … } catch (…) { … }` statement.
fn is_single_try(body: &str) -> bool {
    let t = body.trim();
    let Some(rest) = t.strip_prefix("try") else {
        return false;
    };
    let Some(try_body) = brace_body(rest, 0) else {
        return false;
    };
    let open = rest.find('{').unwrap();
    let after_try = rest[open + 1 + try_body.len() + 1..].trim_start();
    let Some(after_catch_kw) = after_try.strip_prefix("catch") else {
        return false;
    };
    let Some(catch_body) = brace_body(after_catch_kw, 0) else {
        return false;
    };
    let copen = after_catch_kw.find('{').unwrap();
    let head = after_catch_kw[..copen].trim();
    if !(head.starts_with('(') && head.ends_with(')')) {
        return false;
    }
    after_catch_kw[copen + 1 + catch_body.len() + 1..]
        .trim()
        .is_empty()
}

fn eyes() -> String {
    code_only(&read(EYES_QML))
}

fn the_mouse_area(code: &str) -> &str {
    let areas = blocks(code, "MouseArea");
    assert_eq!(areas.len(), 1, "still exactly one MouseArea (§3.1)");
    areas[0]
}

/// The `§14` section of `Docs/LOCKSCREEN_WIDGET.md`.
fn section_14() -> String {
    let doc = read(WIDGET_DOC);
    let start = doc
        .find("\n## 14.")
        .expect("Docs/LOCKSCREEN_WIDGET.md has a section 14");
    let rest = &doc[start + 1..];
    let end = rest[3..].find("\n## ").map_or(rest.len(), |i| i + 3);
    rest[..end].to_owned()
}

// ---------------------------------------------------------------------------------------------
// B0: the trimmed reference mockups (§0.3).
// ---------------------------------------------------------------------------------------------

/// LEY32 (§0.3, owner ruling R3, §10 traps): the two reference mockups exist, carry the header,
/// and are trimmed: no sunglasses egg, Konami listener, `G` key toggle, external font, "lens"
/// or non-Classic padlock candidate.
#[test]
fn test_ley32_reference_mockups_trimmed() {
    for rel in [MOCKUP_V27, MOCKUP_FORMS] {
        assert!(exists(rel), "{rel} exists (PR B0)");
        let text = read(rel);
        assert!(
            text.contains("Reference mockup for GitHub #840")
                && text.contains("not shipped")
                && text.contains("the spec wins on conflict"),
            "{rel} carries the \"not shipped\" header"
        );
        let lower = text.to_lowercase();
        for token in [
            "konami",
            "sunglass",
            "shades",
            "fonts.googleapis",
            "fonts.gstatic",
        ] {
            assert!(!lower.contains(token), "{rel} still contains `{token}`");
        }
        let words: Vec<&str> = lower.split(|c: char| !c.is_ascii_alphanumeric()).collect();
        assert!(!words.contains(&"lens"), "{rel} says \"lens\" (§10 trap)");
        for pat in [
            "window.addEventListener(\"keydown\"",
            "k === \"g\"",
            "key === \"g\"",
            "key === 'g'",
            "key == \"g\"",
            "key === \"G\"",
            "key === 'G'",
            "code === \"KeyG\"",
            "code === 'KeyG'",
        ] {
            assert!(!text.contains(pat), "{rel} keeps the G key toggle ({pat})");
        }
        assert!(
            text.len() < 400_000,
            "{rel} is a trimmed copy ({} bytes)",
            text.len()
        );
    }
    let forms = read(MOCKUP_FORMS);
    assert!(
        forms.contains("Classic"),
        "the form study keeps the Classic padlock"
    );
    for id in ["\"tall\"", "\"chunky\"", "\"slim\""] {
        assert!(
            !forms.contains(&format!("id: {id}")),
            "the non-Classic candidate {id} is removed"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// B1a: QML input and fail-safe (§3.1, §3.2, finding 4).
// ---------------------------------------------------------------------------------------------

/// LEY32 (§3.2, finding 4): `onPressed` starts with `mouse.accepted = false`, then decides with
/// `Core.stageAccepts` inside `try` whose `catch` refuses the press and faults; the other
/// handlers are `try` blocks; `enabled` is bound to `!root.faulted` and a live stage; `fault()`
/// drops the stage and `rebuild()` recreates it.
#[test]
fn test_ley32_mascot_pointer_failsafe() {
    let code = eyes();
    let area = the_mouse_area(&code);
    let pressed = handler(area, "onPressed").expect("the MouseArea has onPressed");
    assert!(
        pressed.trim_start().starts_with("mouse.accepted = false"),
        "the first statement of onPressed is `mouse.accepted = false`"
    );
    let try_at = pressed.find("try").expect("onPressed has a try block");
    let accepts_at = pressed
        .find("Core.stageAccepts(")
        .expect("onPressed calls Core.stageAccepts");
    let catch_at = pressed.find("catch").expect("onPressed has a catch");
    assert!(
        try_at < accepts_at && accepts_at < catch_at,
        "Core.stageAccepts runs inside the try"
    );
    let catch_body = brace_body(pressed, catch_at).expect("a catch body");
    assert!(
        catch_body.contains("mouse.accepted = false") && catch_body.contains("root.fault()"),
        "a throw refuses the press and faults"
    );
    assert!(
        pressed.matches("mouse.accepted").count() >= 3,
        "the acceptance is set from the stage's decision"
    );
    for name in ["onPositionChanged", "onReleased", "onCanceled"] {
        let body = handler(area, name).unwrap_or_else(|| panic!("the MouseArea has {name}"));
        assert!(
            body.contains("try") && body.contains("catch") && body.contains("root.fault()"),
            "{name} is a guarded handler whose throw faults"
        );
    }
    let enabled = property(area, "enabled").expect("the MouseArea has an enabled binding");
    assert!(enabled.contains("!root.faulted"), "enabled: {enabled}");
    assert!(
        enabled.contains("root.stage"),
        "enabled needs a live stage: {enabled}"
    );
    assert!(
        function_body(&code, "fault").contains("root.stage = null"),
        "fault() drops the stage"
    );
    let rebuild = function_body(&code, "rebuild");
    assert!(
        rebuild.contains("root.stage = null") && rebuild.contains("Core.createStage("),
        "rebuild() drops and recreates the stage in notch mode"
    );
}

/// LEY29, LEY32 (§3.1, F3): the input items are unchanged; the `MouseArea` has only the four
/// queue handlers, no click, double-click, press-and-hold or wheel handler; nothing grabs the
/// mouse or changes the cursor.
#[test]
fn test_ley32_mascot_qml_items_unchanged() {
    let code = eyes();
    let area = the_mouse_area(&code);
    assert_eq!(blocks(&code, "HoverHandler").len(), 1);
    assert_eq!(blocks(&code, "Canvas").len(), 1);
    for name in ["onPressed", "onPositionChanged", "onReleased", "onCanceled"] {
        assert!(handler(area, name).is_some(), "the MouseArea has {name}");
    }
    for (name, text) in [("module", code.as_str()), ("MouseArea", area)] {
        for token in [
            "onClicked",
            "onDoubleClicked",
            "onPressAndHold",
            "onWheel",
            "grabMouse",
            "cursorShape",
            "QCursor",
            "propagateComposedEvents: true",
        ] {
            assert!(!text.contains(token), "{name} uses `{token}`");
        }
    }
}

/// LEY32 (§2.1, §1 B1a): the new core modules of PR B1a exist.
#[test]
fn test_ley32_mascot_core_files_present() {
    for name in [
        "stage.mjs",
        "gesture.mjs",
        "shape.mjs",
        "padlock.mjs",
        "walker.mjs",
        "brain.mjs",
        "pointer.mjs",
        "stagepaint.mjs",
    ] {
        assert!(
            exists(&format!("{MODULE_DIR}/core/{name}")),
            "core/{name} exists (PR B1a)"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// B1a: hooks never throw (§3.6, finding 1) and the keystroke backstop (§7.4, finding N5).
// ---------------------------------------------------------------------------------------------

/// LEY32, LEY55 (§3.6): each hook of `LockEyesEyes.qml` takes no argument and its body is one
/// `try { … } catch (e) { … }` block; `keystroke()` runs `step(0)`.
#[test]
fn test_ley55_hooks_never_throw() {
    let code = eyes();
    for hook in HOOKS {
        assert!(
            code.contains(&format!("function {hook}()")),
            "{hook}() takes no argument"
        );
        let body = function_body(&code, hook);
        assert!(
            is_single_try(body),
            "the body of {hook}() is a single try/catch block: {body}"
        );
    }
    assert!(
        function_body(&code, "keystroke").contains("step(0)"),
        "keystroke() runs step(0)"
    );
}

/// The single-`try` checker accepts exactly one guarded statement block.
#[test]
fn test_ley55_single_try_checker() {
    assert!(is_single_try(" try { a(); b(); } catch (e) {} "));
    assert!(is_single_try("try { if (x) { y(); } } catch (e) { z(); }"));
    assert!(!is_single_try("a(); try { b(); } catch (e) {}"));
    assert!(!is_single_try("try { b(); } catch (e) {} c();"));
    assert!(!is_single_try("try { b(); } finally {}"));
    assert!(!is_single_try("root.nudge();"));
}

/// LEY32, LEY55 (§3.6, superseding PR A constraint 25): every locker-side hook call documented in
/// Docs §14 and in the lock-eyes walkthroughs is the guarded one-liner
/// `try { if (…item) …item.hook(); } catch (e) {}`.
#[test]
fn test_ley55_locker_hook_calls_guarded() {
    let mut sources = vec![(WIDGET_DOC.to_owned(), section_14())];
    let dir = workspace_root().join("AI/walkthroughs");
    for entry in fs::read_dir(&dir).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.contains("lock_eyes") && name.ends_with(".md") {
            sources.push((
                format!("AI/walkthroughs/{name}"),
                fs::read_to_string(entry.path()).unwrap(),
            ));
        }
    }
    let mut calls = 0;
    for (name, text) in &sources {
        for line in text.lines() {
            for hook in HOOKS {
                let call = format!("item.{hook}(");
                if !line.contains(&call) {
                    continue;
                }
                calls += 1;
                let at = line.find(&call).unwrap();
                let before = &line[..at];
                let after = &line[at..];
                assert!(
                    before.contains("try {") && before.contains("if ("),
                    "{name}: unguarded hook call: {line}"
                );
                assert!(
                    after.contains("catch (e)"),
                    "{name}: the hook call has no catch on its line: {line}"
                );
            }
        }
    }
    assert!(calls >= 1, "Docs §14 shows the guarded hook call");
}

/// LEY55 (§7.4, plan-evaluator finding N5): the post-keystroke backstop has its own one-shot
/// `Timer` (1 s, `repeat: false`) restarted by `keystroke()`; it reads `Core.stageMode` and
/// faults, so it runs even when the frame timer is stopped and never depends on a core step.
#[test]
fn test_ley55_keystroke_backstop_has_own_timer() {
    let code = eyes();
    let timers: Vec<&str> = blocks(&code, "Timer")
        .into_iter()
        .filter(|t| {
            property(t, "repeat") == Some("false")
                && property(t, "interval") == Some("1000")
                && t.contains("Core.stageMode(")
                && t.contains("root.fault()")
        })
        .collect();
    assert_eq!(timers.len(), 1, "exactly one one-shot backstop Timer");
    let id = property(timers[0], "id").expect("the backstop Timer has an id");
    assert!(
        !timers[0].contains("Core.stageTick(") && !timers[0].contains("root.step("),
        "the backstop never runs a core step"
    );
    assert!(
        function_body(&code, "keystroke").contains(&format!("{id}.restart()")),
        "keystroke() restarts the backstop Timer `{id}`"
    );
}

// ---------------------------------------------------------------------------------------------
// B1a: probe entry point and probe script (§11.3, finding 12).
// ---------------------------------------------------------------------------------------------

/// LEY32, LEY55 (§11.3, finding 12): `debugFall()` returns at once unless `probe === true`
/// (default false), only enqueues synthesized pointer events, and no Docs §14 fence sets `probe`.
#[test]
fn test_ley55_probe_entry_points_gated() {
    let code = eyes();
    assert!(
        code.contains("property bool probe: false"),
        "a probe-only property, false by default"
    );
    for name in ["debugFall", "debugGiant"] {
        if name == "debugGiant" && !code.contains("function debugGiant(") {
            continue;
        }
        let body = function_body(&code, name).trim_start().to_owned();
        assert!(
            body.starts_with("if (root.probe !== true)") || body.starts_with("if (!root.probe)"),
            "{name}() is gated on probe first: {body}"
        );
        let gate_end = body.find(')').unwrap();
        assert!(
            body[gate_end + 1..].trim_start().starts_with("return"),
            "{name}() returns at once without the probe"
        );
        assert!(
            body.contains("Core.pushPointerEvent("),
            "{name}() enqueues synthesized pointer events"
        );
        for token in [
            "takeFallRequest",
            "fallRequested",
            "enterGiant",
            "Core.stageTick(",
            "Core.tick(",
            "pendingPokes",
        ] {
            assert!(
                !body.contains(token),
                "{name}() bypasses the queue ({token})"
            );
        }
    }
    assert!(
        code.contains("function debugFall("),
        "debugFall() exists (B1a)"
    );
    let section = section_14();
    assert!(
        !section.contains("probe:") && !section.contains("\"probe\""),
        "no Docs §14 snippet sets the probe property"
    );
}

/// LEY0, LEY32 (§11.3): the mascot offscreen probe runs under PR A's isolation rules, drives the
/// fall through `debugFall()` with `probe: true`, and `./save.sh` runs it when quickshell exists.
#[test]
fn test_ley32_mascot_probe_script() {
    assert!(exists(MASCOT_PROBE), "{MASCOT_PROBE} exists");
    let probe = read(MASCOT_PROBE);
    for token in [
        "set -euo pipefail",
        "QT_QPA_PLATFORM=offscreen",
        "command -v quickshell",
        "mktemp",
        "timeout 10",
        "-u WAYLAND_DISPLAY",
        "LockEyesEyes.qml",
        "Loader",
        "debugFall()",
        "probe",
        "stagePaints",
        "faulted",
        "soos-lock-eyes-mascot-probe: ready",
    ] {
        assert!(probe.contains(token), "the mascot probe uses `{token}`");
    }
    for token in [
        "WAYLAND_DISPLAY=",
        "loginctl",
        "hyprctl",
        "swaymsg",
        "Process",
        "paplay",
        "pw-play",
    ] {
        assert!(
            !probe.contains(token),
            "the mascot probe never touches the session or sound ({token})"
        );
    }
    let save = read("save.sh");
    assert!(
        save.contains("scripts/lock_eyes_mascot_qml_check.sh"),
        "./save.sh runs the mascot probe"
    );
    let eyes = eyes();
    assert!(
        eyes.contains("property int stagePaints"),
        "LockEyesEyes.qml counts its stage paints"
    );
}

// ---------------------------------------------------------------------------------------------
// B1a: the keep-out Binding of Docs §14 (§3.4, §3.5).
// ---------------------------------------------------------------------------------------------

/// LEY28 (§3.4, §3.5, §10 traps): Docs §14 documents the optional `keepOut` `Binding` (at most 4
/// rectangles in surface coordinates, `kind` "field" or "clock", the central default), in a
/// fence with no `Loader`.
#[test]
fn test_ley28_snippet_documents_keep_out() {
    let section = section_14();
    let mut fences = Vec::new();
    let mut inside = false;
    let mut current = String::new();
    for line in section.lines() {
        let t = line.trim_start();
        if t.starts_with("```") {
            if inside {
                fences.push(std::mem::take(&mut current));
            }
            inside = !inside && t.trim_start_matches('`').trim() == "qml";
            continue;
        }
        if inside {
            current.push_str(line);
            current.push('\n');
        }
    }
    let keep_out = fences
        .iter()
        .find(|f| f.contains("\"keepOut\""))
        .expect("a ```qml fence binds keepOut");
    assert!(
        !keep_out.contains("Loader {"),
        "the keepOut fence adds no Loader"
    );
    let binding = blocks(keep_out, "Binding")
        .into_iter()
        .find(|b| property(b, "property") == Some("\"keepOut\""))
        .expect("a Binding sets keepOut");
    assert!(
        property(binding, "target").is_some_and(|t| t.contains("soosEyesLoader.item")),
        "on the eyes item"
    );
    assert!(
        property(binding, "when").is_some_and(|t| t.contains("soosEyesLoader.item !== null")),
        "only once loaded"
    );
    for token in ["at most 4", "kind", "\"field\"", "\"clock\"", "50 %"] {
        assert!(section.contains(token), "Docs §14 explains `{token}`");
    }
}

/// LEY32 (uninstall): `scripts/uninstall.sh` removes the module's core files one by one (never a
/// recursive removal), so its list must name exactly the files of
/// `packaging/quickshell/SoosLockEyes/core/`; a new core file missing from it left
/// `share/soos` behind after an uninstall (LKI4 on PR #846).
#[test]
fn test_ley32_uninstall_lists_every_core_file() {
    let script = read("scripts/uninstall.sh");
    let line = script
        .lines()
        .find(|l| l.starts_with("LOCK_EYES_CORE_FILES=("))
        .unwrap_or_else(|| panic!("LOCK_EYES_CORE_FILES missing from scripts/uninstall.sh"));
    let inner = line
        .trim_start_matches("LOCK_EYES_CORE_FILES=(")
        .trim_end_matches(')');
    let mut listed: Vec<String> = inner.split_whitespace().map(str::to_owned).collect();
    listed.sort();
    let dir = workspace_root().join("packaging/quickshell/SoosLockEyes/core");
    let mut present: Vec<String> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".mjs"))
        .collect();
    present.sort();
    assert_eq!(
        listed, present,
        "uninstall.sh LOCK_EYES_CORE_FILES == core/*.mjs"
    );
}
