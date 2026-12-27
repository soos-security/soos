//! Static contracts of the opt-in lock-screen eyes companion, PR A (GitHub #840, architect spec
//! `AI/architect_spec_lock_eyes.md` §2, §3.3, §5.2, §5.7, §8, §9.3, §9.4, owner rulings R1–R3;
//! plan-evaluator report findings 2 and 4; matrix LEY0, LEY15, LEY16):
//!
//! - the QML module `packaging/quickshell/SoosLockEyes/` never takes focus or keys, has exactly
//!   the two input items of §5.7, never opens a network, sound, file write or dynamic code path,
//!   runs only the fixed `soos-lockstatus` argv, imports its core relatively, has no `qmldir` and
//!   no `Loader`;
//! - the documented plugging (`Docs/LOCKSCREEN_WIDGET.md` §14) uses two `Loader`s with constant
//!   `file:` URLs gated on `SOOS_LOCK_EYES` (and `soosEyes > 0` plus the main monitor for the
//!   eyes), never a static import, and passes the feed with a `Binding`, not `onLoaded`;
//! - the densities and the feed bound are pinned between Rust and the JS core;
//! - the module is packaged wherever `hyprlock-soos.conf` is, removed by `uninstall.sh`;
//! - CI runs the Node suite through `scripts/lock_eyes_tests.sh` (shell glob, non-empty
//!   guard, Node >= 20) in its own `lock-eyes` job, `./save.sh` runs it and the offscreen QML probe;
//! - the new crate is registered, forbids unsafe code, has its exact dependency set and its
//!   docs; the owner rulings hold (no phone toggle, no NixOS option, main monitor only, no
//!   sunglasses egg).
//!
//! Group filter while iterating: `cargo test -p soos-invariants lock_eyes`.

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
const FEED_QML: &str = "packaging/quickshell/SoosLockEyes/LockEyesFeed.qml";
const EYES_QML: &str = "packaging/quickshell/SoosLockEyes/LockEyesEyes.qml";
const CONSTANTS_MJS: &str = "packaging/quickshell/SoosLockEyes/core/constants.mjs";
const WIDGET_DOC: &str = "Docs/LOCKSCREEN_WIDGET.md";
const CRATE_DIR: &str = "crates/lock-eyes";
const CRATE_DOC: &str = "Docs/LOCK_EYES_CRATE.md";
const NODE_SCRIPT: &str = "scripts/lock_eyes_tests.sh";
const QML_PROBE: &str = "scripts/lock_eyes_qml_check.sh";
/// The fixed argv of `LockEyesFeed.qml` after the program path (§4.1).
const FEED_FLAGS: [&str; 4] = ["--watch", "--remote-view", "--alarm", "--eyes"];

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

/// QML or JS text without `//` line comments and `/* */` block comments (a `//` inside a
/// string literal, such as a `file:///` URL, is kept).
pub(crate) fn code_only(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes: Vec<char> = text.chars().collect();
    let mut i = 0;
    let mut quote: Option<char> = None;
    while i < bytes.len() {
        let c = bytes[i];
        let next = bytes.get(i + 1).copied();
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
            while i < bytes.len() && bytes[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && next == Some('*') {
            i += 2;
            while i < bytes.len() && !(bytes[i] == '*' && bytes.get(i + 1) == Some(&'/')) {
                if bytes[i] == '\n' {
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

/// Every `.qml` file of the module, as (relative path, code without comments).
fn module_qml() -> Vec<(String, String)> {
    let dir = workspace_root().join(MODULE_DIR);
    let mut files: Vec<(String, String)> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("read {MODULE_DIR}: {e}"))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "qml"))
        .map(|p| {
            let rel = p
                .strip_prefix(workspace_root())
                .unwrap()
                .to_string_lossy()
                .into_owned();
            (rel, code_only(&fs::read_to_string(&p).unwrap()))
        })
        .collect();
    files.sort();
    let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [EYES_QML, FEED_QML],
        "PR A ships exactly LockEyesEyes.qml and LockEyesFeed.qml"
    );
    files
}

/// The blocks `Name { ... }` of a QML text (the text between the braces), for a type name.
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
        let trimmed = rest.trim_start();
        if !trimmed.starts_with('{') {
            continue;
        }
        let open = from + (rest.len() - trimmed.len());
        let mut depth = 0usize;
        for (i, c) in code[open..].char_indices() {
            if c == '{' {
                depth += 1;
            } else if c == '}' {
                depth -= 1;
                if depth == 0 {
                    out.push(&code[open + 1..open + i]);
                    break;
                }
            }
        }
    }
    out
}

/// The `§14` section of `Docs/LOCKSCREEN_WIDGET.md` (from `## 14.` to the next `## `).
fn section_14() -> String {
    let doc = read(WIDGET_DOC);
    let start = doc
        .find("\n## 14.")
        .expect("Docs/LOCKSCREEN_WIDGET.md has a section 14 (lock-screen eyes)");
    let rest = &doc[start + 1..];
    let end = rest[3..].find("\n## ").map_or(rest.len(), |i| i + 3);
    rest[..end].to_owned()
}

/// The fenced ```qml blocks of a markdown text, joined.
fn qml_fences(text: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with("```") {
            inside = !inside && t.trim_start_matches('`').trim() == "qml";
            continue;
        }
        if inside {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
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

// ---------------------------------------------------------------------------------------------
// LEY15: QML safety.
// ---------------------------------------------------------------------------------------------

/// LEY15 (§5.7): no item of the module takes the keyboard focus or keys.
#[test]
fn test_ley15_qml_never_takes_focus_or_keys() {
    for (name, code) in module_qml() {
        for token in [
            "focus: true",
            "focus:true",
            "activeFocusOnTab: true",
            "activeFocusOnTab:true",
            "forceActiveFocus",
            "Keys.",
            "TextInput",
            "TextField",
            "TextEdit",
            "Shortcut",
            "FocusScope",
        ] {
            assert!(!code.contains(token), "{name} uses `{token}`");
        }
    }
}

/// LEY15 (§5.7, §5.2 item 3): the only input items are one passive `HoverHandler` and one
/// left-button `MouseArea` that never steals; the band is a cooperative `Canvas` on an image.
#[test]
fn test_ley15_qml_input_items_are_bounded() {
    let all: String = module_qml().into_iter().map(|(_, c)| c).collect();
    let feed = code_only(&read(FEED_QML));
    for token in [
        "MouseArea",
        "HoverHandler",
        "TapHandler",
        "DragHandler",
        "Canvas",
    ] {
        assert!(!feed.contains(token), "LockEyesFeed.qml has no `{token}`");
    }
    for token in [
        "TapHandler",
        "DragHandler",
        "PointHandler",
        "WheelHandler",
        "PinchHandler",
        "MultiPointTouchArea",
        "Flickable",
    ] {
        assert!(!all.contains(token), "the module uses `{token}`");
    }
    let eyes = code_only(&read(EYES_QML));
    let areas = blocks(&eyes, "MouseArea");
    assert_eq!(areas.len(), 1, "exactly one MouseArea (PR A)");
    let area = areas[0];
    assert_eq!(property(area, "acceptedButtons"), Some("Qt.LeftButton"));
    assert_eq!(property(area, "preventStealing"), Some("false"));
    assert_eq!(property(area, "hoverEnabled"), Some("false"));
    let hovers = blocks(&eyes, "HoverHandler");
    assert_eq!(hovers.len(), 1, "exactly one HoverHandler");
    assert_eq!(
        property(hovers[0], "acceptedButtons"),
        Some("Qt.NoButton"),
        "the HoverHandler is passive"
    );
    let canvases = blocks(&eyes, "Canvas");
    assert_eq!(canvases.len(), 1, "exactly one Canvas");
    assert_eq!(
        property(canvases[0], "renderStrategy"),
        Some("Canvas.Cooperative")
    );
    assert_eq!(property(canvases[0], "renderTarget"), Some("Canvas.Image"));
    assert!(
        canvases[0].contains("paintBand") && canvases[0].contains("catch"),
        "onPaint calls Core.paintBand inside try/catch"
    );
    assert!(
        eyes.contains("SOOS_REDUCE_MOTION") && eyes.contains("\"1\""),
        "reduced motion comes from SOOS_REDUCE_MOTION === \"1\""
    );
}

/// LEY15 (§8, C4, owner rule): no network, sound, file write, process other than the feed's,
/// external URL, dynamic component or nested `Loader` anywhere in the module.
#[test]
fn test_ley15_qml_no_network_sound_write_or_dynamic_code() {
    for (name, code) in module_qml() {
        for token in [
            "XMLHttpRequest",
            "WebSocket",
            "Socket",
            "openUrlExternally",
            "setText(",
            "FileView",
            "Qt.createQmlObject",
            "Qt.createComponent",
            "incubateObject",
            "Loader",
            "QtMultimedia",
            "SoundEffect",
            "MediaPlayer",
            "Audio",
            "Speech",
            "execDetached",
            "eval(",
            "Function(",
            "Qt.include",
            "import(",
            "Quickshell.Io.Socket",
            "DBus",
        ] {
            assert!(!code.contains(token), "{name} uses `{token}`");
        }
    }
    let eyes = code_only(&read(EYES_QML));
    assert!(!eyes.contains("Process"), "only the feed runs a process");
}

/// LEY15 (§4.1, §8): the only process is `LockEyesFeed.qml`'s, with the fixed argv after a
/// program path property; no shell.
#[test]
fn test_ley15_qml_process_argv_is_fixed() {
    let feed = code_only(&read(FEED_QML));
    assert_eq!(blocks(&feed, "Process").len(), 1, "exactly one Process");
    let commands: Vec<usize> = feed.match_indices("command:").map(|(i, _)| i).collect();
    assert_eq!(commands.len(), 1, "exactly one `command:`");
    let rest = &feed[commands[0] + "command:".len()..];
    let open = rest.find('[').expect("a literal list");
    assert!(
        rest[..open].trim().is_empty(),
        "`command:` is a literal list"
    );
    let close = rest[open..].find(']').unwrap() + open;
    let items: Vec<String> = rest[open + 1..close]
        .split(',')
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    assert_eq!(items.len(), 1 + FEED_FLAGS.len(), "{items:?}");
    assert!(
        items[0]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_'),
        "the program is a path property, never a shell string: {items:?}"
    );
    let flags: Vec<&str> = items[1..].iter().map(|s| s.trim_matches('"')).collect();
    assert_eq!(flags, FEED_FLAGS);
    for token in ["\"sh\"", "\"bash\"", "\"-c\"", "/bin/sh", "environment:"] {
        assert!(!feed.contains(token), "LockEyesFeed.qml uses `{token}`");
    }
    assert!(feed.contains("SplitParser"), "stdout is read line by line");
    assert!(
        feed.contains("parseFeedLine"),
        "every line goes through Core.parseFeedLine"
    );
}

/// LEY15 (§5.2, F4): the core is imported relatively as `core/index.mjs`; no `qmldir`, no
/// absolute or module import, no `.js` import.
#[test]
fn test_ley15_qml_imports_core_relatively() {
    assert!(
        !exists(&format!("{MODULE_DIR}/qmldir")),
        "no qmldir: the locker never imports the module"
    );
    for (name, code) in module_qml() {
        for line in code.lines() {
            let t = line.trim();
            if !t.starts_with("import ") || !t.contains('"') {
                continue;
            }
            assert!(
                t.starts_with("import \"core/index.mjs\" as "),
                "{name}: the only string import is \"core/index.mjs\": {t}"
            );
        }
        assert!(
            !code.contains("SoosLockEyes\""),
            "{name} imports the module"
        );
    }
    let eyes = code_only(&read(EYES_QML));
    assert!(eyes.contains("import \"core/index.mjs\" as "));
}

/// LEY0, LEY15 (§5.2, evaluator findings 2 and 4): the documented plugging is two `Loader`s
/// with constant `file:` URLs, gated on `SOOS_LOCK_EYES` (part B also on `soosEyes > 0` and the
/// main monitor, owner ruling R2), never a static import; the feed reaches the eyes through a
/// `Binding`, not `onLoaded`; the feed is never copied into the locker.
#[test]
fn test_ley15_plugging_snippet_uses_loaders() {
    let section = section_14();
    let qml = code_only(&qml_fences(&section));
    assert!(!qml.trim().is_empty(), "§14 has a ```qml plugging snippet");
    for line in qml.lines() {
        let t = line.trim();
        assert!(
            !(t.starts_with("import") && t.contains("SoosLockEyes")),
            "no static import of the module: {t}"
        );
    }
    let loaders = blocks(&qml, "Loader");
    assert_eq!(loaders.len(), 2, "exactly two Loaders in PR A");
    let mut targets = Vec::new();
    for loader in &loaders {
        let source = property(loader, "source").expect("each Loader has a source");
        assert!(
            source.starts_with("\"file:///")
                && source.ends_with(".qml\"")
                && source.matches('"').count() == 2
                && !source.contains('+'),
            "a constant file: URL, got {source}"
        );
        assert!(
            source.contains("/share/soos/quickshell/SoosLockEyes/"),
            "the installed module path, got {source}"
        );
        let active = property(loader, "active").expect("each Loader is gated by `active`");
        assert!(
            active.contains("soosEyesAllowed") || active.contains("SOOS_LOCK_EYES"),
            "gated on SOOS_LOCK_EYES: {active}"
        );
        targets.push((source.to_owned(), active.to_owned(), *loader));
    }
    assert!(
        qml.contains("Quickshell.env(\"SOOS_LOCK_EYES\") !== \"0\""),
        "the gate reads SOOS_LOCK_EYES"
    );
    let feed = targets
        .iter()
        .find(|(s, _, _)| s.ends_with("/LockEyesFeed.qml\""))
        .expect("part A loads LockEyesFeed.qml");
    let eyes = targets
        .iter()
        .find(|(s, _, _)| s.ends_with("/LockEyesEyes.qml\""))
        .expect("part B loads LockEyesEyes.qml");
    assert!(
        !feed.1.contains("soosEyes >"),
        "the feed runs to learn the setting"
    );
    assert!(
        eyes.1.contains("soosEyes > 0"),
        "part B is gated on the eyes setting: {}",
        eyes.1
    );
    assert!(
        eyes.1.contains("Quickshell.screens[0]"),
        "owner ruling R2: the main monitor only: {}",
        eyes.1
    );
    assert!(
        !eyes.2.contains("onLoaded"),
        "the feed is passed with a Binding, not onLoaded (evaluator finding 4)"
    );
    let bindings = blocks(&qml, "Binding");
    assert!(
        bindings.iter().any(|b| {
            property(b, "property") == Some("\"feed\"")
                && property(b, "target").is_some_and(|t| t.contains("soosEyesLoader.item"))
                && property(b, "value").is_some_and(|v| v.contains("soosEyesFeedLoader.item"))
        }),
        "a Binding sets the eyes' feed from the feed Loader"
    );
    assert!(
        !section.contains("copied into") && !section.contains("copy LockEyesFeed"),
        "the feed is loaded by the Loader only, never copied into the locker (evaluator finding 2)"
    );
    for (name, code) in module_qml() {
        assert!(
            !code.contains("Loader"),
            "{name}: no Loader inside the module"
        );
    }
}

/// Owner rulings R1–R3 (2026-12-14): the GUI switch and the file are the only toggles (no
/// NixOS option, no phone toggle), and no sunglasses egg exists anywhere.
#[test]
fn test_ley15_owner_rulings_hold() {
    let module = read("nix/module.nix").to_lowercase();
    for token in ["lockeyes", "lock-eyes", "lock_eyes"] {
        assert!(!module.contains(token), "R1: no NixOS option ({token})");
    }
    let mut remote = Vec::new();
    collect(&workspace_root().join("crates/remote/src"), &mut remote);
    collect(&workspace_root().join("crates/remote/web"), &mut remote);
    for path in remote {
        let text = fs::read_to_string(&path).unwrap_or_default().to_lowercase();
        for token in ["lock-eyes", "lock_eyes", "lockeyes"] {
            assert!(
                !text.contains(token),
                "R1: no phone toggle ({} names {token})",
                path.display()
            );
        }
    }
    let mut module_files = Vec::new();
    collect(&workspace_root().join(MODULE_DIR), &mut module_files);
    assert!(!module_files.is_empty());
    for path in module_files {
        let text = fs::read_to_string(&path).unwrap_or_default().to_lowercase();
        for token in ["shades", "sunglass", "konami"] {
            assert!(
                !text.contains(token),
                "R3: no sunglasses egg ({} names {token})",
                path.display()
            );
        }
    }
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else {
            out.push(path);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// LEY16: pins, packaging, CI, crate.
// ---------------------------------------------------------------------------------------------

/// LEY16 (§3.2, §4.1, §5.1): `DENSITIES` and `MAX_FEED_LINE` of `core/constants.mjs` equal
/// `soos_lock_eyes::DENSITIES` and `soos_lockstatus::MAX_EYES_JSON_LINE_BYTES` (read from the
/// sources: the invariants crate has no dependency).
#[test]
fn test_ley16_densities_pinned() {
    let compact = |s: &str| -> String { s.chars().filter(|c| !c.is_whitespace()).collect() };
    let js = compact(&code_only(&read(CONSTANTS_MJS)));
    let rust = compact(&read(&format!("{CRATE_DIR}/src/lib.rs")));
    let lockstatus = compact(&read("crates/lockstatus/src/lib.rs"));
    assert!(
        rust.contains("pubconstDENSITIES:[u16;3]=[124,160,200];"),
        "soos_lock_eyes::DENSITIES = [124, 160, 200]"
    );
    assert!(rust.contains("pubconstDEFAULT_DENSITY:u16=124;"));
    assert!(
        js.contains("exportconstDENSITIES=Object.freeze([124,160,200]);")
            || js.contains("exportconstDENSITIES=[124,160,200];"),
        "core/constants.mjs DENSITIES = [124, 160, 200]"
    );
    assert!(js.contains("exportconstDEFAULT_DENSITY=124;"));
    assert!(lockstatus.contains("pubconstMAX_EYES_JSON_LINE_BYTES:usize=160;"));
    assert!(js.contains("exportconstMAX_FEED_LINE=160;"));
}

/// LEY16 (§2): the module directory is installed wherever `hyprlock-soos.conf` is (install.sh,
/// which the Debian rules run, nix, Arch, RPM) under `share/soos/quickshell/SoosLockEyes/`, and
/// removed by uninstall.sh.
#[test]
fn test_ley16_packaged_everywhere() {
    let core: Vec<String> = fs::read_dir(workspace_root().join(MODULE_DIR).join("core"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".mjs"))
        .collect();
    assert!(core.len() >= 11, "the core modules: {core:?}");
    for rel in [
        "scripts/install.sh",
        "nix/package.nix",
        "packaging/arch/PKGBUILD",
        "packaging/rpm/soos.spec",
    ] {
        let text = read(rel);
        assert!(
            text.contains("hyprlock-soos.conf"),
            "{rel} still ships hyprlock-soos.conf"
        );
        assert!(
            text.contains("soos/quickshell/SoosLockEyes"),
            "{rel} installs into share/soos/quickshell/SoosLockEyes"
        );
        for qml in ["LockEyesFeed.qml", "LockEyesEyes.qml"] {
            assert!(text.contains(qml), "{rel} installs {qml}");
        }
        let globbed = text.contains("core/*.mjs");
        for name in &core {
            assert!(
                globbed || text.contains(name.as_str()),
                "{rel} installs core/{name}"
            );
        }
    }
    let spec = read("packaging/rpm/soos.spec");
    assert!(
        spec.contains("%{_datadir}/soos/quickshell/SoosLockEyes"),
        "the RPM %files list owns the module directory"
    );
    assert!(
        read("packaging/debian/rules").contains("scripts/install.sh"),
        "the Debian package installs through scripts/install.sh"
    );
    let uninstall = read("scripts/uninstall.sh");
    assert!(
        uninstall.contains("quickshell/SoosLockEyes"),
        "uninstall.sh removes the module"
    );
}

/// LEY16 (§9.4, evaluator revision-1 finding 3): `scripts/lock_eyes_tests.sh` checks Node >= 20,
/// expands `tests/lock-eyes/*.test.mjs` with `nullglob`, refuses an empty list and runs
/// `node --test "${files[@]}"` (never a directory argument); the CI `lock-eyes` job (split out
/// of Lint by the CI wall-time amendment "Partitioned Test Phase", CIW7, which also keeps it a
/// CI Success dependency) runs it without `setup-node` or npm, within a 10 minute budget.
#[test]
fn test_ley16_ci_runs_node_suite() {
    let script = read(NODE_SCRIPT);
    assert!(script.starts_with("#!/usr/bin/env bash") || script.starts_with("#!/bin/bash"));
    assert!(script.contains("set -euo pipefail"));
    assert!(script.contains("shopt -s nullglob"));
    assert!(script.contains("tests/lock-eyes/*.test.mjs"));
    assert!(
        script.contains("${#files[@]}") && script.contains("exit 1"),
        "an empty list fails"
    );
    assert!(script.contains("node --test \"${files[@]}\""));
    assert!(
        !script.contains("node --test tests/lock-eyes\n")
            && !script.contains("node --test tests/lock-eyes/\n")
            && !script.contains("node --test \"tests/lock-eyes\""),
        "never a directory argument (fails on Node >= 22)"
    );
    assert!(
        script.contains("node --version") && script.contains("20"),
        "Node >= 20 floor"
    );
    for token in ["npm ", "npx ", "curl ", "wget "] {
        assert!(!script.contains(token), "nothing is downloaded ({token})");
    }

    let ci = read(".github/workflows/ci.yml");
    let lines: Vec<&str> = ci.lines().collect();
    let start = lines
        .iter()
        .position(|l| *l == "  lock-eyes:")
        .expect("the lock-eyes job");
    let end = lines[start + 1..]
        .iter()
        .position(|l| {
            l.starts_with("  ")
                && !l.starts_with("   ")
                && !l.trim_start().starts_with('#')
                && l.trim_end().ends_with(':')
        })
        .map_or(lines.len(), |i| start + 1 + i);
    let job = lines[start..end].join("\n");
    assert!(
        job.contains("scripts/lock_eyes_tests.sh"),
        "the lock-eyes job runs the Node suite"
    );
    assert!(
        job.contains("timeout-minutes: 10"),
        "the lock-eyes job keeps the 10 minute budget"
    );
    assert!(!ci.contains("setup-node"), "no setup-node");
    assert!(!job.contains("npm "), "no npm in the lock-eyes job");
}

/// LEY16, LEY0 (§2, §9.4): `./save.sh` runs the Node suite when `node` exists and the offscreen
/// QML probe when `quickshell` exists (a warning otherwise, like cargo-deny).
#[test]
fn test_ley16_save_runs_lock_eyes_checks() {
    let save = read("save.sh");
    assert!(save.contains("scripts/lock_eyes_tests.sh"));
    assert!(save.contains("scripts/lock_eyes_qml_check.sh"));
    assert!(save.contains("command -v node"));
    assert!(save.contains("command -v quickshell"));
}

/// LEY0 (§9.4): the offscreen probe loads `LockEyesEyes.qml` through a `Loader` with a fake feed,
/// never against the live session (`QT_QPA_PLATFORM=offscreen`), for at most 10 s, and passes
/// only on the fixed ready line; without quickshell it warns and exits 0.
#[test]
fn test_ley0_qml_probe_script() {
    let probe = read(QML_PROBE);
    assert!(probe.contains("set -euo pipefail"));
    assert!(probe.contains("QT_QPA_PLATFORM=offscreen"));
    assert!(probe.contains("soos-lock-eyes-probe: ready"));
    assert!(probe.contains("Loader"));
    assert!(probe.contains("LockEyesEyes.qml"));
    assert!(probe.contains("timeout") && probe.contains("10"));
    assert!(probe.contains("command -v quickshell"));
    assert!(
        probe.contains("mktemp"),
        "the probe shell.qml lives in a temporary directory"
    );
    for token in ["WAYLAND_DISPLAY=", "loginctl", "hyprctl", "swaymsg"] {
        assert!(
            !probe.contains(token),
            "the probe never touches the live session ({token})"
        );
    }
}

/// LEY16 (AGENTS.md "Crate Granularity"): the crate is a workspace member with workspace lints,
/// `#![forbid(unsafe_code)]`, listed in `test_business_crates_forbid_unsafe_code`, with exactly
/// its dependencies (no Tokio, no logging), its docs page and its workspace-tree entries; the
/// widget doc has §14.
#[test]
fn test_ley16_crate_registered_and_documented() {
    let root = read("Cargo.toml");
    assert!(root.contains("\"crates/lock-eyes\""), "workspace member");
    assert!(root.contains("soos-lock-eyes = { path = \"crates/lock-eyes\""));
    let lib = read(&format!("{CRATE_DIR}/src/lib.rs"));
    assert!(lib.contains("#![forbid(unsafe_code)]"));
    let manifest = read(&format!("{CRATE_DIR}/Cargo.toml"));
    assert!(manifest.contains("[lints]\nworkspace = true"));
    let deps: Vec<String> = manifest
        .lines()
        .skip_while(|l| l.trim() != "[dependencies]")
        .skip(1)
        .take_while(|l| !l.trim_start().starts_with('['))
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.split([' ', '=']).next().unwrap().to_owned())
        .collect();
    let mut sorted = deps.clone();
    sorted.sort();
    assert_eq!(
        sorted,
        ["nix", "serde", "soos-companion-state", "thiserror", "toml"],
        "the dependency set of §3.2"
    );
    let invariants = read("tests/invariants/src/lib.rs");
    let list_start = invariants
        .find("fn test_business_crates_forbid_unsafe_code")
        .unwrap();
    let list = &invariants[list_start..];
    let list = &list[..list.find("];").unwrap()];
    assert!(
        list.contains("\"lock-eyes\""),
        "listed in test_business_crates_forbid_unsafe_code"
    );
    assert!(exists(CRATE_DOC), "{CRATE_DOC}");
    for tree in ["AGENTS.md", "AI/ARCHITECTURE.md"] {
        assert!(
            read(tree).contains("lock-eyes/"),
            "{tree} lists crates/lock-eyes"
        );
    }
    assert!(section_14().contains("SOOS_LOCK_EYES"));
    for crate_manifest in [
        "crates/lockstatus/Cargo.toml",
        "crates/gui-onboarding/Cargo.toml",
    ] {
        assert!(
            read(crate_manifest).contains("soos-lock-eyes = { workspace = true }"),
            "{crate_manifest} depends on soos-lock-eyes"
        );
    }
}
