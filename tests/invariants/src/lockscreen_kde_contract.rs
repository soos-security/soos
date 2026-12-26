//! KDE Plasma 6 lock-screen adapter contract (GitHub #352 item 5; ADR 2026-12-18 "KDE Plasma 6
//! Lock-Screen Adapter as a Wallpaper Plugin"; matrix LKK1–LKK9; the installer rows LKK10–LKK12
//! live in `lockscreen_installer_contract.rs`).
//!
//! CI has no Plasma, so the `Plasma/Wallpaper` package under
//! `packaging/kde/org.soos.lockscreen/` is checked statically, plus the QML probe of
//! `scripts/kde_lockscreen_qml_check.sh` and a `node` run of the output reader when the tools
//! exist:
//!
//! - `metadata.json`: package structure, id, API version; exactly the five package files;
//! - crash guard: `main.qml` imports only `QtQuick` and `org.kde.plasma.plasmoid` and loads the
//!   card through a `Loader` (the greeter does not check the wallpaper component);
//! - no unlock path, no input handler, the card subtree disabled;
//! - one Plasma5Support `executable` source with two fixed absolute commands (the state, at most
//!   one run at a time, and the design of GitHub #1008, read once), a watchdog and a stale-view
//!   reset; no other process, network or file API;
//! - the closed output vocabulary of `soos-lockstatus --once --format text` and only four
//!   shown states (the double-blink prompt is its own state, owner decision 2026-12-19);
//! - the `/etc/soos/lockwidget.disable` kill switch and reduced motion;
//! - no logging at all, `stderr` never read;
//! - the card draws nothing but the notice itself: the designs are the shared module, whose
//!   palette, motion and shapes are pinned by `lock_designs_contract.rs`; documentation and ADR;
//! - a change set touching the package leaves PAM, the daemon, the protocol and the state channel
//!   of the bridge alone.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::print_stderr,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing; \
              skipped optional checks (no node, no Qt 6 tools, shallow clone) say so on stderr"
)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const PKG_DIR: &str = "packaging/kde/org.soos.lockscreen";
const PKG_FILES: [&str; 5] = [
    "metadata.json",
    "contents/ui/main.qml",
    "contents/ui/SoosCard.qml",
    "contents/ui/SoosFeed.qml",
    "contents/ui/once.js",
];
const SOURCES: [&str; 4] = [
    "contents/ui/main.qml",
    "contents/ui/SoosCard.qml",
    "contents/ui/SoosFeed.qml",
    "contents/ui/once.js",
];

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

fn pkg(file: &str) -> String {
    read(&format!("{PKG_DIR}/{file}"))
}

/// A source without `/* */` block comments and `//` line comments (no string literal in the
/// package holds a comment opener, which `test_lkk2_*` pins).
fn code(file: &str) -> String {
    let src = pkg(file);
    let mut out = String::with_capacity(src.len());
    let mut rest = src.as_str();
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after.find("*/").expect("closed block comment");
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out.lines()
        .map(|l| match l.find("//") {
            Some(i) if !l[..i].contains('"') => &l[..i],
            _ => l,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn all_code() -> String {
    SOURCES
        .iter()
        .map(|f| code(f))
        .collect::<Vec<_>>()
        .join("\n")
}

fn compact(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

fn files_below(dir: &Path, base: &Path, out: &mut BTreeSet<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files_below(&path, base, out);
        } else {
            out.insert(path.strip_prefix(base).unwrap().display().to_string());
        }
    }
}

fn node_available() -> bool {
    Command::new("node")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[test]
fn test_lkk1_metadata_and_exact_file_set() {
    let meta = compact(&pkg("metadata.json"));
    assert!(meta.starts_with('{') && meta.ends_with('}'), "{meta}");
    for needle in [
        "\"KPackageStructure\":\"Plasma/Wallpaper\"",
        "\"Id\":\"org.soos.lockscreen\"",
        "\"Name\":\"sooslockscreen\"",
        "\"X-Plasma-API-Minimum-Version\":\"6.0\"",
        "\"License\":\"AGPL-3.0-or-later\"",
    ] {
        assert!(meta.contains(needle), "metadata.json {needle}: {meta}");
    }
    let root = workspace_root().join(PKG_DIR);
    let mut found = BTreeSet::new();
    files_below(&root, &root, &mut found);
    let expected: BTreeSet<String> = PKG_FILES.iter().map(|s| (*s).to_string()).collect();
    assert_eq!(found, expected, "exactly the five package files");
}

#[test]
fn test_lkk2_main_qml_is_a_crash_guard() {
    let main = code("contents/ui/main.qml");
    let imports: Vec<&str> = main
        .lines()
        .filter(|l| l.trim_start().starts_with("import "))
        .map(str::trim)
        .collect();
    assert_eq!(
        imports,
        ["import QtQuick", "import org.kde.plasma.plasmoid"],
        "main.qml imports only what every Plasma wallpaper needs"
    );
    assert!(
        main.contains("\nWallpaperItem {"),
        "root is a WallpaperItem"
    );
    assert!(main.contains("source: Qt.resolvedUrl(\"SoosCard.qml\")"));
    assert_eq!(main.matches("Loader {").count(), 1);
    assert!(
        !main.contains("SoosFeed") && !main.contains("Once."),
        "the feed is only reached through the Loader"
    );
    // The documented reason stays next to the guard.
    assert!(pkg("contents/ui/main.qml").contains("Crash guard"));
    // String literals never hold a comment opener (keeps `code` exact).
    for file in SOURCES {
        for line in pkg(file).lines() {
            if let Some(q) = line.find('"') {
                let literal = &line[q..];
                assert!(
                    !literal.contains("\"//") && !literal.contains("/*\""),
                    "{file}: {line}"
                );
            }
        }
    }
    assert!(pkg("contents/ui/once.js").starts_with(".pragma library\n"));
}

#[test]
fn test_lkk3_no_unlock_path_and_no_input() {
    let all = all_code();
    for forbidden in [
        "MouseArea",
        "TapHandler",
        "DragHandler",
        "HoverHandler",
        "WheelHandler",
        "PointHandler",
        "PinchHandler",
        "MultiPointTouchArea",
        "Flickable",
        "TextInput",
        "TextField",
        "TextEdit",
        "Keys.",
        "focus: true",
        "forceActiveFocus",
        "activeFocusOnTab",
        "authenticator",
        "Authenticator",
        "kscreenlocker",
        "tryUnlock",
        "unlocked",
        "UnlockSession",
        "startAuthenticating",
        "respond(",
        "Qt.quit",
        "Qt.exit",
        "Qt.openUrlExternally",
        "Qt.createQmlObject",
        "Qt.createComponent",
        "XMLHttpRequest",
        "eval(",
        "Function(",
        "DBus",
        "dbus",
        "WebSocket",
        "Socket",
        "http",
    ] {
        assert!(
            !all.contains(forbidden),
            "the package must not use {forbidden}"
        );
    }
    let card = code("contents/ui/SoosCard.qml");
    assert!(
        card.contains("\nItem {\n    id: card\n\n    enabled: false\n"),
        "the whole card subtree is disabled"
    );
}

#[test]
fn test_lkk4_one_executable_source_with_a_fixed_command() {
    let all = all_code();
    let feed = code("contents/ui/SoosFeed.qml");
    let once = code("contents/ui/once.js");
    assert_eq!(all.matches("DataSource {").count(), 1, "one data source");
    assert_eq!(
        all.matches("engine:").count(),
        1,
        "one engine binding, the executable engine"
    );
    assert!(feed.contains("engine: \"executable\""));
    assert!(feed.contains("import org.kde.plasma.plasma5support as P5Support"));
    // The only commands: absolute, root-owned locations, no shell metacharacter, so KProcess
    // runs them without a shell.
    let commands: Vec<&str> = once
        .lines()
        .filter(|l| l.contains("soos-lockstatus"))
        .collect();
    assert_eq!(
        commands,
        [
            "var SYSTEM_COMMAND = \"/usr/bin/soos-lockstatus --once --format text\";",
            "var LOCAL_COMMAND = \"/usr/local/bin/soos-lockstatus --once --format text\";",
            "var SYSTEM_DESIGN_COMMAND = \"/usr/bin/soos-lockstatus --design\";",
            "var LOCAL_DESIGN_COMMAND = \"/usr/local/bin/soos-lockstatus --design\";",
        ]
    );
    for command in [
        "/usr/bin/soos-lockstatus --once --format text",
        "/usr/local/bin/soos-lockstatus --once --format text",
        "/usr/bin/soos-lockstatus --design",
        "/usr/local/bin/soos-lockstatus --design",
    ] {
        assert!(
            !command
                .chars()
                .any(|c| "|&;<>()$`\\\"'*?[]#~=%{}\n".contains(c)),
            "{command}"
        );
    }
    assert!(once.contains("var LOCAL_PACKAGE_PREFIX = \"file:///usr/local/share/\";"));
    assert!(
        feed.contains("readonly property string command: Once.commandFor(Qt.resolvedUrl(\".\"))")
    );
    assert!(feed.contains(
        "readonly property string designCommand: Once.designCommandFor(Qt.resolvedUrl(\".\"))"
    ));
    // Every connect uses a fixed command; a run starts only when none of it is connected.
    assert_eq!(feed.matches(".connectSource(").count(), 2);
    assert!(feed.contains("bridge.connectSource(command);"));
    assert!(feed.contains(
        "if (bridge.connectedSources.indexOf(designCommand) < 0)\n                bridge.connectSource(designCommand);"
    ));
    let tick = &feed[feed.find("function tick()").expect("tick")..];
    let tick = &tick[..tick.find("\n    }\n").expect("tick end")];
    assert!(tick.contains("if (bridge.connectedSources.indexOf(command) >= 0) {"));
    // The setting is read until it is known, once; no answer in time is the banner.
    assert!(tick.contains("if (design === \"\") {"));
    assert!(tick.contains("if (designTicks > watchdogTicks) {"));
    assert!(tick.contains("design = Once.DEFAULT_DESIGN;"));
    assert!(feed.contains("if (feed.running && feed.design === \"\")"));
    assert!(tick.contains("if (pendingTicks <= watchdogTicks)"));
    assert!(tick.contains("if (idleTicks > staleTicks)"));
    assert!(feed.contains("readonly property int pollIntervalMs: 500"));
    assert!(feed.contains("readonly property int watchdogTicks: 6"));
    assert!(feed.contains("readonly property int staleTicks: 6"));
    assert!(feed.contains("running: feed.running"));
    // Stopping disconnects every source and draws Idle.
    let stop = &feed[feed.find("function stopAll()").expect("stopAll")..];
    let stop = &stop[..stop.find("\n    }\n").expect("stopAll end")];
    assert!(stop.contains("bridge.disconnectSource(sources[i]);"));
    assert!(stop.contains("applyView(Once.idleView());"));
    // The only other module is the read-only folder model of the kill switch.
    let imports: BTreeSet<String> = SOURCES
        .iter()
        .flat_map(|f| {
            pkg(f)
                .lines()
                .filter(|l| l.starts_with("import "))
                .map(|l| l.split_whitespace().nth(1).unwrap().to_string())
                .collect::<Vec<_>>()
        })
        .collect();
    let allowed: BTreeSet<String> = [
        "QtQuick",
        "Qt.labs.folderlistmodel",
        "org.kde.plasma.plasmoid",
        "org.kde.plasma.plasma5support",
        "org.kde.kirigami",
        "\"once.js\"",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect();
    assert_eq!(imports, allowed, "imported modules");
}

#[test]
fn test_lkk5_closed_vocabulary_and_three_states() {
    let once = code("contents/ui/once.js");
    // Owner decision 2026-12-19 (GitHub #680): the intent prompt is its own state, never
    // drawn as Scanning.
    assert!(once.contains(
        "var STATE_NAMES = [\"idle\", \"scanning\", \"not_recognized\", \"awaiting_intent\"];"
    ));
    assert!(once.contains("var MAX_OUTPUT_CHARS = 64;"));
    assert!(once.contains("var REMOTE_VIEW_TEXT = \"Remote camera view\";"));
    assert!(once.contains("var REMOTE_VIEW_SEPARATOR = \"  \";"));
    let scan = &once[once.find("function scanState(").expect("scanState")..];
    let scan = &scan[..scan.find("\n}\n").expect("scanState end")];
    let cases: Vec<&str> = scan
        .lines()
        .filter_map(|l| l.trim().strip_prefix("case "))
        .collect();
    assert_eq!(
        cases,
        [
            "\"\":",
            "\"Scanning\":",
            "\"Blink twice to unlock\":",
            "\"Not recognized\":"
        ]
    );
    assert!(scan.contains("default:\n        return null;"));
    // The words mirror the bridge's text format.
    let format = read("crates/lockstatus/src/format.rs");
    for line in [
        "pub const SCANNING_TEXT: &str = \"Scanning\";",
        "pub const NOT_RECOGNIZED_TEXT: &str = \"Not recognized\";",
        "pub const AWAITING_INTENT_TEXT: &str = \"Blink twice to unlock\";",
        "pub const IDLE_TEXT: &str = \"\";",
        "pub const REMOTE_VIEW_TEXT: &str = \"Remote camera view\";",
        "pub const REMOTE_VIEW_SEPARATOR: &str = \"  \";",
    ] {
        assert!(format.contains(line), "format.rs {line}");
    }
    // The prompt maps to its own state; the words on the screen are those of the shared designs
    // (`lock_designs_contract.rs`).
    assert!(scan.contains("case \"Blink twice to unlock\":\n        return \"awaiting_intent\";"));
    assert!(once.contains("var DESIGN_NAMES = [\"curtain\", \"banner\", \"eyes\", \"off\"];"));
    assert!(once.contains("var DEFAULT_DESIGN = \"banner\";"));
    let feed = code("contents/ui/SoosFeed.qml");
    assert!(feed.contains("Once.STATE_NAMES.indexOf(view.state) >= 0 ? view.state : \"idle\""));
}

/// LKK5: the reader run under `node` (skipped without `node`).
#[test]
fn test_lkk5_reader_behaviour_with_node_when_available() {
    if !node_available() {
        eprintln!("node not installed: reader behaviour check skipped");
        return;
    }
    let source = pkg("contents/ui/once.js");
    let body = source
        .strip_prefix(".pragma library\n")
        .expect("pragma first");
    let script = format!(
        "{body}\nconst outputs = [\n  '', 'Scanning', 'Not recognized', 'Blink twice to unlock',\n  \
         'Remote camera view', 'Scanning  Remote camera view', 'Not recognized  Remote camera view',\n  \
         '  Remote camera view', 'Scanning ', 'scanning', 'Recognized', 'Scanning  Remote camera viewX',\n  \
         'x'.repeat(65), null, 42, 'Blink twice to unlock  Remote camera view',\n];\n\
         const runs = [\n  {{'exit code': 0, 'exit status': 0, stdout: 'Scanning'}},\n  \
         {{'exit code': 1, 'exit status': 0, stdout: 'Scanning'}},\n  \
         {{'exit code': 0, 'exit status': 1, stdout: 'Scanning'}},\n  \
         {{'exit status': 0, stdout: 'Scanning'}},\n  null,\n];\n\
         console.log(JSON.stringify({{parse: outputs.map(parse), runs: runs.map(fromExecutable),\n  \
         commands: [commandFor('file:///usr/share/plasma/wallpapers/org.soos.lockscreen/contents/ui/'),\n  \
         commandFor('file:///usr/local/share/plasma/wallpapers/org.soos.lockscreen/contents/ui/'),\n  \
         commandFor('file:///home/u/.local/share/plasma/wallpapers/org.soos.lockscreen/contents/ui/'),\n  \
         designCommandFor('file:///usr/share/plasma/wallpapers/org.soos.lockscreen/contents/ui/'),\n  \
         designCommandFor('file:///usr/local/share/plasma/wallpapers/org.soos.lockscreen/contents/ui/')],\n  \
         designs: ['curtain', 'banner', 'eyes', 'off', 'stars', '', 'off\\n'].map(w => designFrom({{'exit code': 0, 'exit status': 0, stdout: w}}))\n  \
         .concat([designFrom({{'exit code': 2, 'exit status': 0, stdout: 'off'}}), designFrom(null)])}}));\n"
    );
    let dir = std::env::temp_dir().join(format!("soos_lkk5_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("once.mjs");
    fs::write(&file, script).unwrap();
    let out = Command::new("node").arg(&file).output().unwrap();
    let _ = fs::remove_dir_all(&dir);
    assert!(
        out.status.success(),
        "node: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let idle = "{\"state\":\"idle\",\"remoteView\":false}";
    let scanning = "{\"state\":\"scanning\",\"remoteView\":false}";
    let prompt = "{\"state\":\"awaiting_intent\",\"remoteView\":false}";
    let expected = format!(
        "{{\"parse\":[{idle},{scanning},{{\"state\":\"not_recognized\",\"remoteView\":false}},{prompt},\
         {{\"state\":\"idle\",\"remoteView\":true}},{{\"state\":\"scanning\",\"remoteView\":true}},\
         {{\"state\":\"not_recognized\",\"remoteView\":true}},{idle},{idle},{idle},{idle},{idle},{idle},{idle},{idle},\
         {{\"state\":\"awaiting_intent\",\"remoteView\":true}}],\
         \"runs\":[{scanning},{idle},{idle},{idle},{idle}],\
         \"commands\":[\"/usr/bin/soos-lockstatus --once --format text\",\
         \"/usr/local/bin/soos-lockstatus --once --format text\",\
         \"/usr/bin/soos-lockstatus --once --format text\",\
         \"/usr/bin/soos-lockstatus --design\",\"/usr/local/bin/soos-lockstatus --design\"],\
         \"designs\":[\"curtain\",\"banner\",\"eyes\",\"off\",\"banner\",\"banner\",\"banner\",\"banner\",\"banner\"]}}"
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), expected);
}

#[test]
fn test_lkk6_kill_switch_and_reduced_motion() {
    let feed = code("contents/ui/SoosFeed.qml");
    assert!(feed.contains("folder: \"file:///etc/soos\""));
    assert!(feed.contains("nameFilters: [\"lockwidget.disable\"]"));
    assert!(feed.contains(
        "readonly property bool switchedOff: killSwitch.status !== FolderListModel.Ready || killSwitch.count > 0"
    ));
    assert!(feed.contains("readonly property bool running: active && !switchedOff"));
    // The same file as the GNOME extension and setup.sh.
    assert!(
        read("packaging/gnome-shell/soos-lockscreen@soos/extension.js")
            .contains("const KILL_SWITCH_PATH = '/etc/soos/lockwidget.disable';")
    );
    assert!(read("scripts/setup.sh")
        .contains("readonly LOCK_WIDGET_READ_FLAG=\"/etc/soos/lockwidget.disable\""));
    let card = code("contents/ui/SoosCard.qml");
    assert!(card.contains("readonly property bool reducedMotion: Kirigami.Units.longDuration <= 1"));
    // The shared module moves nothing with `reduced` (`lock_designs_contract.rs`), and the kill
    // switch leaves the background alone.
    assert!(card.contains("item.reduced = Qt.binding(() => card.reducedMotion);"));
    assert!(
        card.contains("item.design = Qt.binding(() => feed.switchedOff ? \"off\" : feed.design);")
    );
}

#[test]
fn test_lkk7_no_logging_and_stderr_never_read() {
    for file in SOURCES {
        let text = code(file);
        for forbidden in ["console.", "print(", "Qt.callLater", "stderr"] {
            assert!(!text.contains(forbidden), "{file} must not use {forbidden}");
        }
    }
    let once = code("contents/ui/once.js");
    let from = &once[once.find("function printed(").expect("printed")..];
    assert!(
        once.contains("return parse(printed(data));") && once.contains("var word = printed(data);")
    );
    let keys: BTreeSet<&str> = from
        .match_indices("data[\"")
        .map(|(i, _)| {
            let rest = &from[i + 6..];
            &rest[..rest.find('"').unwrap()]
        })
        .collect();
    let allowed: BTreeSet<&str> = ["exit code", "exit status", "stdout"].into_iter().collect();
    assert_eq!(keys, allowed, "executable data keys read");
}

/// LKK8: the QML check script (qmllint syntax pass and offscreen probe; it skips itself without
/// Qt 6 tools) passes, and the palette, motion, star and layout mirror their sources.
#[test]
fn test_lkk8_qml_check_script_passes() {
    let out = Command::new("bash")
        .arg(workspace_root().join("scripts/kde_lockscreen_qml_check.sh"))
        .output()
        .expect("run kde_lockscreen_qml_check.sh");
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// LKK8: the card draws the shared designs and, by itself, only the notice of a remote view.
#[test]
fn test_lkk8_card_loads_the_shared_designs() {
    let card = code("contents/ui/SoosCard.qml");
    assert!(card.contains(
        "source: Qt.resolvedUrl(\"../../../../../soos/quickshell/SoosLockDesigns/SoosDesigns.qml\")"
    ));
    for binding in [
        "item.ground = true;",
        "item.remoteView = Qt.binding(() => feed.remoteView);",
        "item.shown = Qt.binding(() => feed.scanState);",
    ] {
        assert!(card.contains(binding), "{binding}");
    }
    // Without the module the notice still shows, motionless.
    let remote = &card[card.find("id: remoteLine").expect("remote line")..];
    assert!(remote.contains("visible: feed.remoteView === true && designs.status !== Loader.Ready"));
    assert!(remote.contains("text: \"Remote camera view\""));
    assert!(!remote.contains("Behavior") && !remote.contains("Animation"));
    // The background and the notice are the only colours left in the package.
    let theme = read("crates/gui/src/theme.rs");
    assert!(theme.contains("pub const BLUE: Color32 = Color32::from_rgb(0x00, 0x47, 0xBB);"));
    assert!(theme.contains("pub const WARN_BORDER: Color32 = Color32::from_rgb(0xF5, 0xB5, 0x47);"));
    let all = all_code();
    let colours: BTreeSet<&str> = all
        .match_indices("\"#")
        .map(|(i, _)| &all[i + 1..i + 8])
        .collect();
    assert_eq!(colours, BTreeSet::from(["#0047BB", "#F5B547"]));
}

#[test]
fn test_lkk8_documentation_and_adr_are_present() {
    let doc = read("Docs/LOCKSCREEN_WIDGET.md");
    for needle in [
        "## 15. KDE Plasma 6 (lock screen wallpaper `org.soos.lockscreen`)",
        "/usr/share/plasma/wallpapers/org.soos.lockscreen",
        "kwriteconfig6 --file kscreenlockerrc --group Greeter --key WallpaperPlugin org.soos.lockscreen",
        "| KDE Plasma 6 | lock screen wallpaper `org.soos.lockscreen`",
        "scripts/kde_lockscreen_qml_check.sh",
    ] {
        assert!(doc.contains(needle), "LOCKSCREEN_WIDGET.md must mention {needle}");
    }
    assert!(!doc.contains("| KDE Plasma | later PR"));
    let decisions = read("AI/DECISIONS.md");
    assert!(decisions.contains("KDE Plasma 6 Lock-Screen Adapter as a Wallpaper Plugin"));
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for row in 1..=14 {
        assert!(
            matrix.contains(&format!("| LKK{row} |")),
            "matrix row LKK{row}"
        );
    }
    assert!(workspace_root()
        .join("AI/walkthroughs/442_lockscreen_kde_adapter.md")
        .is_file());
}

#[test]
fn test_lkk9_package_change_set_leaves_pam_daemon_protocol_and_bridge_alone() {
    let root = workspace_root();
    let git = |args: &[&str]| -> Option<String> {
        let out = Command::new("git")
            .args(args)
            .current_dir(&root)
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    if git(&["rev-parse", "--is-shallow-repository"]).as_deref() != Some("false") {
        eprintln!("shallow or no git checkout: change-set check skipped");
        return;
    }
    let Some(base) = git(&["merge-base", "HEAD", "origin/main"]) else {
        eprintln!("no origin/main: change-set check skipped");
        return;
    };
    let changed = git(&["diff", "--name-only", &base]).unwrap_or_default();
    let untracked = git(&["ls-files", "--others", "--exclude-standard"]).unwrap_or_default();
    let files: Vec<&str> = changed.lines().chain(untracked.lines()).collect();
    if !files.iter().any(|f| f.starts_with("packaging/kde/")) {
        return;
    }
    for file in files {
        for guarded in [
            "crates/pam/",
            "crates/daemon/",
            "crates/protocol/",
            "crates/lockstatus/",
        ] {
            // The mode `--design` (GitHub #1008): its command line, its tests, and the comments of
            // the motion tokens. Everything else of the bridge stays guarded.
            let design_mode = [
                "crates/lockstatus/src/args.rs",
                "crates/lockstatus/src/main.rs",
                "crates/lockstatus/src/motion.rs",
                "crates/lockstatus/tests/lockstatus_design_tests.rs",
            ]
            .contains(&file);
            assert!(
                !file.starts_with(guarded) || design_mode,
                "a KDE lock screen change set must not touch {file}"
            );
        }
    }
}
