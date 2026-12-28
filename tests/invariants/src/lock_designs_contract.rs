//! The lock-screen designs outside GNOME: the shared QML module, the numbers of the
//! swaylock-plugin widget and the hyprlock picture (GitHub #1008; ADR 2026-12-26 "The Three
//! Lock-Screen Designs on Every Supported Locker"; spec
//! `AI/architect_spec_lock_designs_everywhere.md`; rows LDE2-LDE8, LDE10 and LDE11). The GNOME
//! extension is the source of every number.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::print_stderr,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing; \
              the skipped optional checks (no node, no qml) say so on stderr"
)]

use std::collections::BTreeSet;
use std::fs;
use std::process::Command;

use crate::lock_eyes_contract::code_only;
use crate::lockscreen_gnome_contract::{compact, ext, read, workspace_root};

const MODULE: &str = "packaging/quickshell/SoosLockDesigns";
const QML: [&str; 5] = [
    "SoosDesigns.qml",
    "Curtain.qml",
    "Banner.qml",
    "Eyes.qml",
    "DesignsFeed.qml",
];
const FILES: [&str; 6] = [
    "SoosDesigns.qml",
    "Curtain.qml",
    "Banner.qml",
    "Eyes.qml",
    "DesignsFeed.qml",
    "designs.js",
];
const SHAPES: &str = "crates/lock-widget/src/shapes.rs";
const SCENE: &str = "crates/lock-widget/src/scene.rs";
const RENDER: &str = "crates/lock-widget/src/render.rs";

/// A file of the module without its comments.
fn code(name: &str) -> String {
    code_only(&read(&format!("{MODULE}/{name}")))
}

/// The value of `const NAME = value;` of the extension.
fn js(name: &str) -> String {
    let code = ext("extension.js");
    let start = code
        .find(&format!("\nconst {name} = "))
        .unwrap_or_else(|| panic!("{name}"));
    let rest = &code[start + name.len() + 10..];
    rest[..rest.find(';').unwrap()].trim().to_string()
}

/// The value of `readonly property <type> name: value` of a QML file.
fn qml(file: &str, name: &str) -> String {
    let code = code(file);
    let line = code
        .lines()
        .find(|l| {
            l.trim_start().starts_with("readonly property ") && l.contains(&format!(" {name}: "))
        })
        .unwrap_or_else(|| panic!("{file} {name}"));
    line.split_once(": ").unwrap().1.trim().to_string()
}

/// The value of `const NAME: type = value;` of a Rust file.
fn rust(file: &str, name: &str) -> String {
    let src = read(file);
    let line = src
        .lines()
        .find(|l| {
            l.trim_start_matches("pub ")
                .starts_with(&format!("const {name}: "))
        })
        .unwrap_or_else(|| panic!("{file} {name}"));
    let value = line.split_once(" = ").unwrap().1;
    value.trim_end_matches(';').trim_matches('"').to_string()
}

/// Numbers compared as numbers: `10`, `10.0` and `[0.34, 0.2]` in any writing.
fn numbers(text: &str) -> Vec<f64> {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .filter_map(|n| n.parse().ok())
        .collect()
}

/// `pub const NAME: Color32 = Color32::from_rgb(0x.., 0x.., 0x..);` as `RRGGBB`.
fn theme(name: &str) -> String {
    let src = read("crates/gui/src/theme.rs");
    let prefix = format!("pub const {name}: Color32 = Color32::from_rgb(");
    let line = src.lines().find(|l| l.starts_with(&prefix)).expect("color");
    line[prefix.len()..line.find(')').unwrap()]
        .replace("0x", "")
        .replace([',', ' '], "")
        .to_ascii_uppercase()
}

/// Every drawing the extension names once: the island and the wordmark.
fn drawings() -> (String, String) {
    let shapes = read(SHAPES);
    let path = |name: &str| {
        let at = shapes
            .find(&format!("pub const {name}: &str"))
            .expect("path");
        shapes[at..].split('"').nth(1).unwrap().to_string()
    };
    (path("ISLAND_PATH"), path("WORDMARK_PATH"))
}

/// LDE2: `QtQuick` only (plus the eyes core and, for the feed, Quickshell), no input, no network,
/// no write, no dynamic code, no log line; the subtree of the host is disabled.
#[test]
fn test_lde2_the_module_only_draws() {
    let mut files: Vec<String> = fs::read_dir(workspace_root().join(MODULE))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    let mut expected: Vec<String> = FILES.iter().map(|f| (*f).to_string()).collect();
    expected.sort();
    assert_eq!(files, expected, "exactly the six files the packages list");
    for name in QML {
        let code = code(name);
        let imports: BTreeSet<&str> = code
            .lines()
            .filter_map(|l| l.trim().strip_prefix("import "))
            .collect();
        let expected: &[&str] = match name {
            "Eyes.qml" => &["QtQuick", "\"../SoosLockEyes/core/index.mjs\" as Core"],
            "DesignsFeed.qml" => &[
                "QtQuick",
                "Quickshell",
                "Quickshell.Io",
                "\"designs.js\" as Designs",
            ],
            _ => &["QtQuick"],
        };
        assert_eq!(imports, expected.iter().copied().collect(), "{name}");
        for banned in [
            "MouseArea",
            "TapHandler",
            "HoverHandler",
            "Keys.",
            "Shortcut",
            "TextInput",
            "TextField",
            "forceActiveFocus",
            "focus: true",
            "XMLHttpRequest",
            "WebSocket",
            "http",
            "Qt.openUrlExternally",
            "createQmlObject",
            "eval(",
            "Function(",
            "console.",
            "writeAdapter",
            "saveToFile",
        ] {
            assert!(!code.contains(banned), "{name}: {banned}");
        }
    }
    let host = code("SoosDesigns.qml");
    let first = &host[..host.find("readonly property int pendingMs").unwrap()];
    assert!(
        first.contains("\n    enabled: false\n"),
        "no input reaches it"
    );
    assert_eq!(code("DesignsFeed.qml").matches("Process {").count(), 2);
    let feed = compact(&code("DesignsFeed.qml"));
    for fixed in [
        "command:[feed.lockstatusPath,\"--watch\",\"--remote-view\"]",
        "command:[feed.lockstatusPath,\"--design\"]",
        "lockstatusPath:\"soos-lockstatus\"",
    ] {
        assert!(feed.contains(fixed), "{fixed}");
    }
}

/// LDE3: the numbers of the QML module and of the widget are those of the extension.
#[test]
fn test_lde3_the_numbers_are_those_of_the_extension() {
    for (theirs, file, ours) in [
        ("T_MEDIUM_MS", "Curtain.qml", "mediumMs"),
        ("T_PENDING_MS", "Curtain.qml", "pendingMs"),
        ("BANDS", "Curtain.qml", "bandCount"),
        ("LIGHT_REST", "Curtain.qml", "lightRest"),
        ("LIGHT_RISE", "Curtain.qml", "lightRise"),
        ("LIGHT_BLINK", "Curtain.qml", "lightBlink"),
        ("LIGHT_SHUT", "Curtain.qml", "lightShut"),
        ("LIGHT_LEAVE", "Curtain.qml", "lightLeave"),
        ("T_SHORT_MS", "Banner.qml", "shortMs"),
        ("T_MEDIUM_MS", "Banner.qml", "mediumMs"),
        ("T_PENDING_MS", "Banner.qml", "pendingMs"),
        ("SLIDE_PX", "Banner.qml", "slidePx"),
        ("LINE_WIDTH", "Banner.qml", "lineWidth"),
        ("LINE_SCAN", "Banner.qml", "lineScan"),
        ("LINE_BLINK", "Banner.qml", "lineBlink"),
        ("T_PENDING_MS", "SoosDesigns.qml", "pendingMs"),
    ] {
        assert_eq!(
            numbers(&js(theirs)),
            numbers(&qml(file, ours)),
            "{file} {ours}"
        );
    }
    for (theirs, file, ours) in [
        ("BANDS", RENDER, "BANDS"),
        ("DRAWN_HEIGHT", RENDER, "DRAWN_HEIGHT"),
        ("LINE_WIDTH", RENDER, "LINE_WIDTH"),
        ("LINE_SCAN", RENDER, "LINE_SCAN"),
        ("LINE_BLINK", RENDER, "LINE_BLINK"),
        ("LIGHT_RISE", SCENE, "LIGHT_RISE"),
        ("LIGHT_BLINK", SCENE, "LIGHT_BLINK"),
        ("LIGHT_SHUT", SCENE, "LIGHT_SHUT"),
        ("LIGHT_REST", SCENE, "LIGHT_REST"),
        ("BANNER_WIDTH", SHAPES, "ISLAND_WIDTH"),
        ("BANNER_HEIGHT", SHAPES, "ISLAND_HEIGHT"),
        ("WORDMARK_WIDTH", SHAPES, "WORDMARK_WIDTH"),
        (
            "DRAWN_WIDTH",
            "crates/lock-widget/src/layout.rs",
            "DRAWN_WIDTH",
        ),
    ] {
        assert_eq!(
            numbers(&js(theirs)),
            numbers(&rust(file, ours)),
            "{file} {ours}"
        );
    }
    let line = numbers(&rust("crates/lock-widget/src/layout.rs", "LINE"));
    let expected: Vec<f64> = ["LINE_X", "LINE_Y", "LINE_WIDTH", "LINE_HEIGHT"]
        .iter()
        .flat_map(|n| numbers(&js(n)))
        .collect();
    assert_eq!(line, expected);
    // The gradients and the red of a refusal.
    let curtain = compact(&code("Curtain.qml"));
    let render = compact(&read(RENDER));
    for number in ["1.03", "992", "105.6", "448", "86.4", "0.39", "0.24"] {
        assert!(curtain.contains(number), "Curtain.qml {number}");
        assert!(render.contains(number), "render.rs {number}");
    }
}

/// LDE3: the colours are those of the theme, nothing else, and both drawings are the same paths
/// everywhere.
#[test]
fn test_lde3_colours_and_drawings_have_one_source() {
    let allowed: BTreeSet<String> = [
        "BLUE",
        "PALE",
        "PINK",
        "INK",
        "WARN_BORDER",
        "DANGER_TEXT",
        "SUCCESS",
    ]
    .iter()
    .map(|n| theme(n))
    .collect();
    for name in QML {
        let code = code(name);
        for hex in code.split("\"#").skip(1) {
            let hex = &hex[..hex.find('"').unwrap()];
            // `#AARRGGBB` is a veil of the colour.
            let color = &hex[hex.len() - 6..];
            assert!(allowed.contains(color), "{name}: #{hex}");
        }
    }
    let (island, wordmark) = drawings();
    assert!(read("crates/remote/assets/index.html").contains(&wordmark));
    let banner = read(&format!("{MODULE}/Banner.qml"));
    let picture = read("packaging/lockscreen/soos-banner.svg");
    for path in [&island, &wordmark] {
        assert!(path.len() > 60);
        assert!(banner.contains(&format!("\"{path}\"")), "Banner.qml");
        assert!(
            picture.contains(&format!("d=\"{path}\"")),
            "soos-banner.svg"
        );
    }
}

/// LDE4: the notice is there whatever the design, `off` included, and nothing ever moves it.
#[test]
fn test_lde4_no_design_hides_the_notice_of_a_remote_view() {
    let host = code("SoosDesigns.qml");
    let at = host.find("id: notice").expect("the notice");
    let notice = &host[at..];
    let visible = notice
        .lines()
        .find(|l| l.trim_start().starts_with("visible: "))
        .unwrap();
    assert!(visible.contains("host.remoteView"));
    for word in [
        "design", "picked", "hidden", "topTaken", "Broken", "reduced",
    ] {
        assert!(!visible.contains(word), "{visible}");
    }
    for word in ["Animation", "Behavior", "opacity"] {
        assert!(!notice.contains(word), "it never moves: {word}");
    }
    assert!(notice.contains("text: \"Remote camera view\""));
    // Only the banner may hold it, and only while it says it itself.
    for (name, holds) in [
        ("Curtain.qml", "holdsNotice: false"),
        ("Eyes.qml", "holdsNotice: false"),
        ("Banner.qml", "holdsNotice: inside"),
    ] {
        assert!(code(name).contains(holds), "{name}");
    }
    assert_eq!(
        qml("Banner.qml", "inside"),
        "remoteView && shown === \"idle\" && !leaving"
    );
}

/// LDE5: four beats at most, none with reduced motion, and no endless animation.
#[test]
fn test_lde5_the_beats_are_bounded() {
    assert_eq!(qml("SoosDesigns.qml", "pendingBeats"), "4");
    let beats = numbers(&js("PENDING_LOOP_MAX_MS"))[0] / numbers(&js("T_PENDING_MS"))[0];
    assert!((beats - 4.0).abs() < f64::EPSILON);
    let host = compact(&code("SoosDesigns.qml"));
    assert!(host.contains("if(pending&&!reduced)beat.restart();elsebeat.stop();"));
    assert!(host.contains("if(host.beats>=host.pendingBeats||part.item===null){stop();return;}"));
    for name in QML {
        let code = code(name);
        assert!(!code.contains("Animation.Infinite"), "{name}");
        for l in code.lines().filter(|l| l.contains("loops:")) {
            assert_eq!(l.trim(), "loops: 2", "{name}");
        }
    }
}

/// LDE4 and LDE5: the words on the screen are the closed set of the bridge, in every design, and
/// nothing moves with reduced motion.
#[test]
fn test_lde5_the_words_are_closed_and_reduced_motion_is_still() {
    let format = read("crates/lockstatus/src/format.rs");
    let text = |name: &str| {
        let at = format
            .find(&format!("pub const {name}: &str = "))
            .expect(name);
        format[at..].split('"').nth(1).unwrap().to_string()
    };
    let words = format!(
        "({{idle: \"\", scanning: \"{}\", not_recognized: \"{}\", awaiting_intent: \"{}\"}})",
        text("SCANNING_TEXT"),
        text("NOT_RECOGNIZED_TEXT"),
        text("AWAITING_INTENT_TEXT"),
    );
    for (name, shown) in [
        ("Curtain.qml", &["curtain.words[curtain.shown] || \"\""][..]),
        (
            "Banner.qml",
            &[
                "leaving ? \"\" : inside ? \"Remote camera view\" : words[shown] || \"\"",
                "\"\"",
            ],
        ),
        ("Eyes.qml", &["eyes.words[eyes.shown] || \"\""]),
    ] {
        assert_eq!(qml(name, "words"), words, "{name}");
        let code = code(name);
        let texts: Vec<&str> = code
            .lines()
            .map(str::trim)
            .filter_map(|l| {
                l.strip_prefix("text: ")
                    .or_else(|| l.strip_prefix("readonly property string word: "))
            })
            .collect();
        assert_eq!(texts, shown, "{name} says nothing else");
    }

    // The host starts no beat and no exit with `reduced` (test above); what is left to a design is
    // the change of state.
    let host = compact(&code("SoosDesigns.qml"));
    assert!(host.contains("if(reduced||part.item===null)return0;"));
    let curtain = compact(&code("Curtain.qml"));
    assert!(curtain.contains("duration:curtain.reduced?0:curtain.mediumMs"));
    assert!(curtain.contains("Behavioronshare{enabled:!curtain.reduced"));
    assert_eq!(curtain.matches("Behavioron").count(), 1);
    for start in ["wave()", "dip()", "rise()"] {
        assert_eq!(
            curtain.matches(&format!(".{start}")).count(),
            1,
            "only a beat or the exit moves a band"
        );
    }
    let banner = compact(&code("Banner.qml"));
    assert!(banner.contains("if(reduced||inside||label.warn){putWord();"));
    assert!(!banner.contains("Behavioron"));
    let eyes = compact(&code("Eyes.qml"));
    assert!(eyes.contains("reduced:reduced"), "the core knows");

    // Every change starts from what is on the screen, and the last one wins.
    assert!(
        curtain.contains("propertyreallevel:0"),
        "level is no binding"
    );
    assert!(
        !curtain.contains("from:"),
        "no animation of the light has a start of its own"
    );
    assert!(
        banner.contains("if(word===asked&&inside===askedWarn)return;asked=word;askedWarn=inside;")
    );
}

/// LDE6: one step from a broken design to the banner, one from a broken banner to nothing.
#[test]
fn test_lde6_a_broken_design_is_the_banner_once() {
    let host = compact(&code("SoosDesigns.qml"));
    for rule in [
        "picked:designBroken?\"banner\":design",
        "if(picked===\"banner\")bannerBroken=true;elsedesignBroken=true;",
        "onSourceChanged:checking.restart()onStatusChanged:checking.restart()",
    ] {
        assert!(host.contains(rule), "{rule}");
    }
    assert!(!host.contains("designBroken=false;") && !host.contains("bannerBroken=false;"));
}

/// LDE7 and LDE8: with the eyes companion on, only the curtain is drawn; the feed answers the
/// banner when nothing answers.
#[test]
fn test_lde8_the_companion_and_the_silent_helper() {
    let host = compact(&code("SoosDesigns.qml"));
    assert!(
        host.contains("hidden:(picked!==\"curtain\"&&(topTaken||!primary))||bannerBroken"),
        "one thing at the top edge"
    );
    let feed = compact(&code("DesignsFeed.qml"));
    assert!(feed.contains("if(feed.design===\"\")feed.design=Designs.DEFAULT_DESIGN;"));
    assert!(feed.contains("feed.backoffMs=Math.min(feed.backoffMs*2,8000);"));
}

/// LDE8: the reader of the feed accepts the lines of the bridge and nothing else.
#[test]
fn test_lde8_the_reader_is_strict_with_node_when_available() {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("node not installed: designs.js not run");
        return;
    }
    let source = read(&format!("{MODULE}/designs.js")).replace(".pragma library", "");
    let script = format!(
        r#"{source}
const good = '{{"state":"scanning","sequence":4,"available":true,"remote_view":true}}';
const say = [];
say.push(JSON.stringify(parseLine(good)));
say.push(JSON.stringify(parseLine(good.replace('"available":true', '"available":false'))));
for (const bad of ['', 'x', 'null', '[]', '{{}}', good.replace('scanning', 'unlocked'),
        good.replace('true', '1'), good.replace('4', '"4"'), good.replace('}}', ',"uid":1}}'),
        good.replace('"sequence":4,', ''), good + ' '.repeat(256), 7, undefined])
    say.push(String(parseLine(bad)));
for (const word of ['curtain', 'banner', 'eyes', 'off', '', 'Curtain', 'off\n', undefined, 'constructor'])
    say.push(designFrom(word));
console.log(say.join(' '));
"#
    );
    let out = Command::new("node")
        .arg("-e")
        .arg(&script)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let expected = [
        r#"{"state":"scanning","remoteView":true}"#,
        r#"{"state":"idle","remoteView":true}"#,
        &["null"; 13].join(" "),
        "curtain banner eyes off banner banner banner banner banner",
    ]
    .join(" ");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), expected);
}

/// LDE10: hyprlock shows the still picture once, never reloaded, and the state below it.
#[test]
fn test_lde10_hyprlock_shows_the_same_island() {
    let snippet: String = read("packaging/lockscreen/hyprlock-soos.conf")
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    let image = &snippet[snippet.find("image {").unwrap()..snippet.find("label {").unwrap()];
    for line in [
        "path = /usr/share/soos/lockscreen/soos-banner.png",
        "size = 94",
        "rounding = 0",
        "border_size = 0",
        "position = 0, 0",
        "halign = center",
        "valign = top",
    ] {
        assert!(image.contains(line), "{line}");
    }
    assert!(!image.contains("reload") && !image.contains("cmd["));
    let label = &snippet[snippet.find("label {").unwrap()..];
    // Under the island, with the format that always prints something: hyprlock keeps the last text
    // when a command prints nothing.
    assert!(label.contains("position = 0, -108") && label.contains("valign = top"));
    assert!(label.contains("--format label"));

    // The picture that ships was made from the drawing next to it, at twice the size: a change of
    // one without the other fails here. Remake it with any SVG renderer, then renew both sums.
    let png = fs::read(workspace_root().join("packaging/lockscreen/soos-banner.png")).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(png[16..24], [0, 0, 5, 226, 0, 0, 0, 188], "1506 x 188");
    assert_eq!(png[24..26], [8, 6], "8 bits, with transparency");
    let out = Command::new("sha256sum")
        .args(["soos-banner.svg", "soos-banner.png"])
        .current_dir(workspace_root().join("packaging/lockscreen"))
        .output()
        .unwrap();
    let sums = String::from_utf8(out.stdout).unwrap();
    let sums: Vec<&str> = sums.lines().map(|l| &l[..64]).collect();
    assert_eq!(
        sums,
        [
            "9d3d31eb5b19a49088a3573f561f09b4ef376c66dc826fb91d4cbb0f01aed884",
            "1d7bd93ffef1fb5ed8f27a59142f4493f48c1de4a5cff2553934fbb625e2d3e0"
        ]
    );
}

/// LDE11: every package and the installer ship the module and the picture; the uninstaller takes
/// them away.
#[test]
fn test_lde11_every_package_ships_the_designs() {
    for rel in [
        "scripts/install.sh",
        "nix/package.nix",
        "packaging/arch/PKGBUILD",
        "packaging/rpm/soos.spec",
        "scripts/uninstall.sh",
    ] {
        let text = read(rel);
        assert!(text.contains(&FILES.join(" ")), "{rel} lists the six files");
        assert!(text.contains("quickshell/SoosLockDesigns"), "{rel}");
        assert!(text.contains("soos-banner.png"), "{rel}");
    }
    let spec = read("packaging/rpm/soos.spec");
    for owned in [
        "\n%{_datadir}/soos/quickshell/SoosLockDesigns\n",
        "\n%{_datadir}/soos/lockscreen/soos-banner.png\n",
    ] {
        assert!(spec.contains(owned), "the RPM %files list owns {owned}");
    }
    let setup = read("scripts/setup.sh");
    assert!(setup.contains("LOCK_DESIGNS_SRC") && setup.contains("soos-banner.png"));
}

/// LDE6-LDE8, LDE12: the module runs offscreen in every design and state, falls back, and never
/// touches the live session.
#[test]
fn test_lde12_the_module_runs_offscreen_when_qml_is_installed() {
    let script = read("scripts/lock_designs_qml_check.sh");
    assert!(script.contains("QT_QPA_PLATFORM=offscreen") && script.contains("mktemp"));
    for banned in ["WAYLAND_DISPLAY=", "loginctl", "hyprctl", "swaymsg", "sudo"] {
        assert!(!script.contains(banned), "{banned}");
    }
    let out = Command::new("bash")
        .arg(workspace_root().join("scripts/lock_designs_qml_check.sh"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The records: the page of the lockers, the decision and the matrix rows.
#[test]
fn test_lde_documents_and_records() {
    let doc = read("Docs/LOCKSCREEN_WIDGET.md");
    let at = doc.find("\n## 17. ").expect("section 17");
    let section = &doc[at..];
    for needle in [
        "SoosDesigns.qml",
        "DesignsFeed.qml",
        "topTaken",
        "leave()",
        "soos-lockstatus --design",
        "lock-screen.toml",
    ] {
        assert!(section.contains(needle), "section 17: {needle}");
    }
    assert!(
        read("AI/DECISIONS.md").contains("The Three Lock-Screen Designs on Every Supported Locker")
    );
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for row in 1..=13 {
        assert!(
            matrix.contains(&format!("| LDE{row} |")),
            "matrix row LDE{row}"
        );
    }
}
