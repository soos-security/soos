//! The three GNOME lock-screen designs and their setting (GitHub #924; ADR 2026-12-26 "Three
//! Lock-Screen Designs on GNOME"; spec `AI/architect_spec_gnome_lock_designs.md`; rows LKD1,
//! LKD3-LKD10 and LKD14). Static checks, as CI has no gnome-shell; the parser and the reader of the setting
//! run under `node` when it is installed. LKD11 is `scripts/gnome_lockscreen_check.sh`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::print_stderr,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing; \
              the skipped optional check (no node) says so on stderr"
)]

use std::fs;
use std::process::Command;

use crate::lockscreen_gnome_contract::{compact, ext, js_code, method_body, read};

const DESIGNS: [&str; 3] = ["CurtainDesign", "BannerDesign", "EyesDesign"];

/// Body of a top-level `class <name> {` or `function <name>(` up to its closing `}` line.
fn block(code: &str, opening: &str) -> String {
    let start = code
        .find(&format!("\n{opening}"))
        .unwrap_or_else(|| panic!("{opening} missing"));
    let body = &code[start + 1..];
    body[..body.find("\n}\n").expect("block end") + 2].to_string()
}

fn design(code: &str, name: &str) -> String {
    block(code, &format!("class {name} {{"))
}

/// Runs `script` under node and returns its output, or `None` when node is missing.
fn node(tag: &str, script: &str) -> Option<String> {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("node not installed: {tag} skipped");
        return None;
    }
    let dir = std::env::temp_dir().join(format!("soos_{tag}_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("check.mjs");
    fs::write(&file, script).unwrap();
    let out = Command::new("node").arg(&file).output().unwrap();
    let _ = fs::remove_dir_all(&dir);
    assert!(
        out.status.success(),
        "node: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn constant(code: &str, name: &str) -> String {
    let start = code
        .find(&format!("const {name} = "))
        .unwrap_or_else(|| panic!("{name}"));
    code[start..start + code[start..].find(";\n").unwrap() + 1].to_string()
}

/// LKD1: the extension answers the shared list of cases exactly as `parse_design` does.
#[test]
fn test_lkd1_extension_parses_the_setting_like_the_crate() {
    let code = js_code();
    assert!(code.contains("const DESIGNS = ['curtain', 'banner', 'eyes', 'off'];"));
    assert!(code.contains("const DEFAULT_DESIGN = 'banner';"));
    assert!(code.contains("const MAX_SETTING_BYTES = 512;"));
    let cases = read("crates/lock-eyes/tests/it/design_cases.txt");
    let script = format!(
        "{}\n{}\nconst cases = {:?};\nconst wrong = [];\nlet n = 0;\n\
         for (const line of cases.split('\\n')) {{\n\
           if (line === '' || line.startsWith('#')) continue;\n\
           const tab = line.indexOf('\\t');\n\
           const text = line.slice(tab + 1).replaceAll('\\\\n', '\\n')\n\
             .replaceAll('\\\\r', '\\r').replaceAll('\\\\t', '\\t');\n\
           if ((parseDesign(text) ?? '-') !== line.slice(0, tab)) wrong.push(line);\n\
           n++;\n\
         }}\nconsole.log(JSON.stringify([n > 25, wrong]));",
        constant(&code, "DESIGNS"),
        block(&code, "function parseDesign("),
        cases,
    );
    if let Some(out) = node("lkd1", &script) {
        assert_eq!(out, "[true,[]]");
    }
}

/// LKD3: the reader refuses what the crate refuses, never logs a path, and falls back to Banner.
/// Its body runs under node against a small stand-in of Gio.
#[test]
fn test_lkd3_setting_reader_refuses_untrusted_files() {
    let code = js_code();
    let reader = block(&code, "function readDesign(");
    for needle in [
        "Gio.FileQueryInfoFlags.NOFOLLOW_SYMLINKS",
        "Gio.FileType.REGULAR",
        "0o022",
        "read_bytes(MAX_SETTING_BYTES + 1, null)",
    ] {
        assert!(reader.contains(needle), "{needle}");
    }
    assert!(!reader.contains("console"), "nothing is logged");
    assert!(
        reader.find("query_info(").unwrap() < reader.find(".read(null)").unwrap(),
        "checked before it is opened"
    );
    let script = format!(
        "{}\n{}\n{}\n{}\n{}\n{}\n{}\n{READER_STAND_IN}",
        constant(&code, "DESIGNS"),
        constant(&code, "DEFAULT_DESIGN"),
        constant(&code, "MAX_SETTING_BYTES"),
        constant(&code, "SETTING_DIR_NAME"),
        constant(&code, "SETTING_FILE_NAME"),
        block(&code, "function parseDesign("),
        reader,
    );
    if let Some(out) = node("lkd3", &script) {
        assert_eq!(
            out,
            "{\"trusted\":\"eyes\",\"path\":\"/home/a/.config/soos/lock-screen.toml\",\
             \"missing\":\"banner\",\"link\":\"banner\",\"owner\":\"banner\",\
             \"group\":\"banner\",\"others\":\"banner\",\"large\":\"banner\",\
             \"grown\":\"banner\",\"utf8\":\"banner\",\"invalid\":\"banner\"}"
        );
    }
}

/// Files as Gio describes them: type (1 regular, 3 link), owner, mode, size and bytes.
const READER_STAND_IN: &str = r#"
const text = 'design = "eyes"\n';
let file = null, asked = '';
const GLib = {get_user_config_dir: () => '/home/a/.config', build_filenamev: p => p.join('/')};
const Gio = {
  FileType: {REGULAR: 1}, FileQueryInfoFlags: {NOFOLLOW_SYMLINKS: 1},
  Credentials: {new: () => ({get_unix_user: () => 1000})},
  File: {new_for_path: path => ({
    query_info: () => {
      asked = path;
      if (file === null) throw new Error('missing');
      return {get_file_type: () => file.type ?? 1, get_size: () => file.size ?? file.bytes.length,
        get_attribute_uint32: name => name === 'unix::uid' ? file.uid ?? 1000 : file.mode ?? 0o100600};
    },
    read: () => ({close: () => true,
      read_bytes: most => ({toArray: () => file.bytes.slice(0, most)})}),
  })},
};
const bytes = new TextEncoder().encode(text);
const ask = value => { file = value; return readDesign(); };
console.log(JSON.stringify({
  trusted: ask({bytes}), path: asked, missing: ask(null), link: ask({bytes, type: 3}),
  owner: ask({bytes, uid: 1001}), group: ask({bytes, mode: 0o100620}),
  others: ask({bytes, mode: 0o100602}), large: ask({bytes, size: 513}),
  grown: ask({bytes: new TextEncoder().encode(text.padEnd(600, '\n')), size: 20}),
  utf8: ask({bytes: Uint8Array.of(0xff)}), invalid: ask({bytes: new TextEncoder().encode('x')}),
}));
"#;

/// LKD4: the word of the setting picks the class, `off` picks none, and the bridge runs anyway.
#[test]
fn test_lkd4_each_design_has_the_same_shape() {
    let code = js_code();
    for name in DESIGNS {
        let body = design(&code, name);
        for method in ["constructor(", "show(", "beat(", "leave(", "destroy("] {
            assert!(body.contains(&format!("\n    {method}")), "{name} {method}");
        }
    }
    let build = method_body(&code, "_buildDesign");
    assert!(build.contains("case 'curtain':") && build.contains("case 'eyes':"));
    assert!(build.contains("case 'off':"));
    let sync = method_body(&code, "_sync");
    let built = sync
        .find("this._buildFrame(")
        .expect("the frame is always built");
    assert!(built < sync.find("this._startBridge()").unwrap());
    assert!(
        !method_body(&code, "_startBridge").contains("_design"),
        "the bridge does not depend on the design"
    );
}

/// LKD5: the notice belongs to the frame, whatever the design, and only the banner may say it.
#[test]
fn test_lkd5_remote_view_notice_in_every_case() {
    let code = js_code();
    for name in ["CurtainDesign", "EyesDesign"] {
        let show = design(&code, name);
        assert!(!show.contains("REMOTE_VIEW_LABEL"), "{name}");
    }
    let apply = method_body(&code, "_applyView");
    assert!(apply.contains("let inside = false;"));
    assert!(apply.contains("inside = this._design.show(shown, remote) === true;"));
    let banner = design(&code, "BannerDesign");
    assert!(banner.contains("return remote && shown === 'idle';"));
    for name in ["CurtainDesign", "EyesDesign"] {
        assert!(design(&code, name).contains("return false;"), "{name}");
    }
    // The notice never moves in the banner either: it is put in place before any transition.
    let from = banner.find("\n    _say(").unwrap();
    let say = &banner[from..from + banner[from..].find("\n    }\n").unwrap()];
    assert!(say.contains("const still = warn || this._warn;"));
    let from = say.find("if (still) {").expect("a still path");
    let still = &say[from..from + say[from..].find("return;").unwrap()];
    assert!(!still.contains(".ease("));
    assert!(still.contains("this._label.translation_y = 0;"));
    assert!(!say[..from].contains(".ease("), "nothing moves before it");
    // A design that fails takes neither the notice nor the bridge with it.
    let attempt = method_body(&code, "_tryDesign");
    assert!(attempt.contains("this._tryDesign(DEFAULT_DESIGN)") && attempt.contains("catch"));
    let sync = method_body(&code, "_sync");
    assert!(sync.contains("this._tryDesign(readDesign())"));
    assert!(!sync.contains("this._buildDesign("));
    // The banner that takes over has set the notice itself; without it, it is set here.
    assert!(
        compact(&apply).contains("this._tryDesign(DEFAULT_DESIGN);if(this._design!==null)return;")
    );
    let shown = apply.find("this._remoteLabel.visible = ").unwrap();
    assert!(apply.find("this._dropDesign()").unwrap() < shown);
}

/// LKD6: the island is sized once and nothing resizes, scales or moves it while locked.
#[test]
fn test_lkd6_the_island_never_changes_size() {
    let code = js_code();
    let banner = design(&code, "BannerDesign");
    assert_eq!(
        banner.matches("this._island = new St.DrawingArea(").count(),
        1
    );
    for forbidden in [
        "this._island.set_size",
        "this._island.width",
        "this._island.height",
        "this._island.set_width",
        "this._island.set_height",
        "this._island.scale",
        "this._island.set_scale",
        "this._island.ease",
        "this._island.translation",
    ] {
        assert!(!banner.contains(forbidden), "{forbidden}");
    }
    // The whole banner moves in the exit only.
    let before_leave = &banner[..banner.find("\n    leave(").unwrap()];
    assert!(!before_leave.contains("this.actor.ease("));
    assert!(!before_leave.contains("this.actor.translation"));
}

/// LKD7: the curtain goes between the background and the content of the dialog, or not at all.
#[test]
fn test_lkd7_the_curtain_stays_behind_the_prompt() {
    let code = js_code();
    let find = block(&code, "function findDialogBackground(");
    assert!(find.contains("'lockDialogGroup'"));
    assert!(find.contains("get_n_children() < 2"));
    assert!(find.contains("return null;"));
    let curtain = design(&code, "CurtainDesign");
    assert!(curtain.contains("insert_child_above("));
    let before_leave = &curtain[..curtain.find("\n    leave(").unwrap()];
    for above in ["screenShieldGroup", "uiGroup", "set_child_above_sibling"] {
        assert!(!before_leave.contains(above), "{above} before the exit");
    }
    // Built again when a monitor came or went, and nothing is left when it cannot be built.
    // While there is no monitor at all, the design waits as it is.
    assert!(method_body(&code, "_applyView").contains(
        "if (Main.layoutManager.primaryMonitor && this._monitors !== monitorLayout()) {"
    ));
    let constructor = &curtain[..curtain.find("\n    _makeCurtain(").unwrap()];
    assert!(constructor.contains("this.destroy();") && constructor.contains("throw error;"));
    let build = method_body(&code, "_buildDesign");
    assert!(build.contains("findDialogBackground()"));
    assert!(
        build.contains("new BannerDesign("),
        "Banner is the fallback"
    );
}

/// LKD8: the eyes core comes from two fixed directories, after an ownership check.
#[test]
fn test_lkd8_the_eyes_core_is_trusted_or_not_loaded() {
    let code = js_code();
    assert!(compact(&code).contains(
        "constEYES_CORE_DIRS=['/usr/share/soos/quickshell/SoosLockEyes/core',\
         '/usr/local/share/soos/quickshell/SoosLockEyes/core'];"
    ));
    assert_eq!(
        code.matches("import(").count(),
        2,
        "the eyes core and, since LKD14, this file itself after an update"
    );
    assert_eq!(
        method_body(&code, "_loadEyes").matches("import(").count(),
        1
    );
    let find = block(&code, "function findEyesCore(");
    assert!(find.contains("of EYES_CORE_DIRS"));
    assert_eq!(
        find.matches("isRootOwned(").count(),
        2,
        "directory and file"
    );
    let owned = block(&code, "function isRootOwned(");
    assert!(owned.contains("'unix::uid'") && owned.contains("=== 0"));
    assert!(owned.contains("0o022") && owned.contains("NOFOLLOW_SYMLINKS"));
    let load = method_body(&code, "_loadEyes");
    assert!(load.contains("findEyesCore()"));
    // An import that ends after another build of the design is dropped. The mark is an object, so
    // it is unique across the times that the shell enables the extension again.
    assert_eq!(load.matches("this._build !== build").count(), 1);
    assert_eq!(load.matches("this._build === build").count(), 1);
    assert!(method_body(&code, "_tryDesign").contains("this._build = {};"));
    assert!(
        code.matches("this._useBanner()").count() >= 3,
        "missing, broken, faulted"
    );
}

/// LKD14: after an update of soos, the next lock shows the new version without a new login. Only the
/// file that the shell itself loads at login is read again, under the ownership rule of LKD8.
#[test]
fn test_lkd14_an_update_is_taken_over_without_a_new_login() {
    let code = js_code();
    assert!(code.contains("const OWN_PATH = GLib.filename_from_uri(import.meta.url)[0];"));
    let stamp = block(&code, "function stampOf(");
    assert_eq!(
        stamp.matches("isRootOwned(").count(),
        2,
        "directory and file"
    );
    assert!(stamp.contains("'unix::inode,time::changed,time::changed-usec'"));
    let look = method_body(&code, "_lookForNewer");
    assert!(look.contains("stampOf(OWN_PATH)"));
    assert!(look.contains("stamp === null || stamp === lastStamp"));
    // One try for each file, before the import: a broken file is not tried at every lock.
    assert!(look.find("lastStamp = stamp;").unwrap() < look.find("import(").unwrap());
    assert_eq!(look.matches("import(").count(), 1);
    assert!(look.contains("nextPath = `/proc/self/root${nextPath}`;"));
    assert_eq!(
        code.matches("nextPath =").count(),
        2,
        "OWN_PATH, then the line above"
    );
    // The lock is complete before the look: the notice of the remote view does not wait for an update.
    let sync = method_body(&code, "_sync");
    assert!(
        sync.find("this._startBridge();").unwrap() < sync.find("this._lookForNewer();").unwrap()
    );
    assert_eq!(code.matches("this._lookForNewer()").count(), 1);
    // Only the last import counts, and none while the shell has the extension off or the session is
    // unlocked: a version could then not show that it starts.
    assert!(look.contains("if (path !== nextPath || this._next)"));
    let off = look
        .find("if (!this._settings || !Main.sessionMode.isLocked) {")
        .unwrap();
    assert!(off < look.find("this._handOver(module.default, stamp);").unwrap());
    // The old copy is gone before the new one starts, and the shell's own calls reach the new one.
    let hand = method_body(&code, "_handOver");
    let new = hand.find("new Newer(this.metadata)").unwrap();
    let off = hand.find("this.disable();").unwrap();
    let on = hand
        .find("if (next.takeOver(view, stamp) !== true)")
        .unwrap();
    assert!(new < off && off < on);
    // A version that does not start gives the lock back, with the notice it showed.
    let back = &hand[hand.find("} catch (error) {").unwrap()..];
    let dropped = back.find("this._next = null;").unwrap();
    let again = back.find("this.enable();").unwrap();
    assert!(dropped < again && again < back.find("this._applyView(view);").unwrap());
    let take = method_body(&code, "takeOver");
    assert!(take.contains("this._applyView(view);"));
    assert!(take.contains("(this._frame !== null || !wanted)"));
    // The style sheet of the shell's own address, tried first, and never a reason to go back.
    assert!(hand.find("this._reloadStyle();").unwrap() > hand.find("throw error;").unwrap());
    let style = method_body(&code, "_reloadStyle");
    assert!(style.contains("this.dir.get_child('stylesheet.css')"));
    assert!(style.contains("theme.load_stylesheet(trial);"));
    assert!(!style.contains("OWN_PATH"));
    // The eyes come with the version that shows them.
    assert!(method_body(&code, "_loadEyes")
        .contains("import(GLib.filename_to_uri(`${OWN_ROOT}${entry}`, null))"));
    assert!(method_body(&code, "enable").contains("this._next.enable();"));
    assert!(method_body(&code, "disable").contains("this._next.disable();"));
}

/// LKD9: the exit needs an unlocked session, has a timer, and a new lock ends it first.
#[test]
fn test_lkd9_the_exit_is_bounded_and_only_after_the_unlock() {
    let code = js_code();
    assert!(code.contains("const LEAVE_MAX_MS = 1200;"));
    let sync = method_body(&code, "_sync");
    let ended = sync
        .find("this._endLeave()")
        .expect("a new lock ends the exit");
    assert!(ended < sync.find("this._buildFrame(").unwrap());
    let leave = method_body(&code, "_leave");
    let guard = leave.find("Main.sessionMode.isLocked").expect("guard");
    assert!(guard < leave.find(".leave(").unwrap());
    let timer = leave.find("LEAVE_MAX_MS").expect("timer");
    assert!(
        timer < leave.find(".leave(").unwrap(),
        "armed before the movement"
    );
    assert!(leave.contains("this._stopBridge()"));
    assert!(method_body(&code, "disable").contains("this._endLeave()"));
    assert_eq!(
        code.matches(".leave(").count(),
        1,
        "one place starts an exit"
    );
}

/// LKD15: at the unlock GNOME turns the other extensions on and draws nothing meanwhile. The exit has its
/// own clock, on which a frame counts for a few milliseconds only, so that it waits instead of being
/// over unseen; no design moves its actors on the clock of the shell.
#[test]
fn test_lkd15_the_exit_waits_while_the_shell_stands_still() {
    let code = js_code();
    assert!(code.contains("const LEAVE_STEP_MS = 50;"));
    let leave = method_body(&code, "_leave");
    assert!(leave.contains("new Clutter.Timeline(") && leave.contains("'new-frame'"));
    assert!(leave.contains("Math.min(") && leave.contains("LEAVE_STEP_MS"));
    // The limit counts the turns of the main loop: a long one is one turn.
    assert!(leave.contains("LEAVE_MAX_MS / LEAVE_TICK_MS"));
    for (name, moved) in [
        ("BannerDesign", "this.actor"),
        ("CurtainDesign", "band"),
        ("EyesDesign", "this.actor"),
    ] {
        let class = design(&code, name);
        let exit = method_body(&class, "leave");
        assert!(exit.contains(&format!("{moved}.translation_y =")), "{name}");
        assert!(!exit.contains(".ease("), "{name}");
    }
    let end = method_body(&code, "_removeSources");
    assert!(
        end.contains("this._exit?.stop()"),
        "nothing moves after the end"
    );
    // An exit that ends in its first step starts no clock: nothing would stop it.
    let (first, clock) = leave.split_once("move();").unwrap();
    assert!(first.contains("const move = ") && clock.contains("new Clutter.Timeline("));
    assert!(clock
        .trim_start()
        .starts_with("if (this._leaveId === 0)\n            return;"));
    // A full-screen window goes through the compositor during the exit, and only then.
    assert!(leave.contains("this._compose(true)") && end.contains("this._compose(false)"));
    // Reduced motion, turned on during the exit, ends it.
    assert!(method_body(&code, "_onAnimationsChanged").contains("this._endLeave()"));
}

/// LKD10: with reduced motion there is no beat and no exit; the beat stops by itself.
#[test]
fn test_lkd10_reduced_motion_and_bounded_loops() {
    let code = js_code();
    assert!(method_body(&code, "_leave").contains("this._reducedMotion()"));
    assert!(method_body(&code, "_startBeat").contains("this._reducedMotion()"));
    let tick = method_body(&code, "_onBeat");
    assert!(tick.contains("PENDING_LOOP_MAX_MS") && tick.contains("isPending("));
    assert!(tick.contains("GLib.SOURCE_REMOVE"));
    assert!(!code.contains("repeatCount: -1"), "no endless transition");
    assert_eq!(
        code.matches(".beat(").count(),
        1,
        "one timer drives every design"
    );
    // Only the eyes, paced by their core, ask for another frame on their own.
    let eyes = design(&code, "EyesDesign");
    assert_eq!(
        code.matches("queue_repaint()").count(),
        eyes.matches("queue_repaint()").count()
    );
    assert!(eyes.contains("frameInterval(") && eyes.contains("reportFrameCost("));
}

/// The decision, the documentation and the records exist, and the check script is safe to run.
#[test]
fn test_lkd_documents_records_and_check_script() {
    let doc = read("Docs/LOCKSCREEN_WIDGET.md");
    for needle in [
        "~/.config/soos/lock-screen.toml",
        "design = \"curtain\"",
        "The notice of a remote camera view always stays",
    ] {
        assert!(doc.contains(needle), "{needle}");
    }
    assert!(read("Docs/LOCK_EYES_CRATE.md").contains("lock-screen.toml"));
    assert!(read("AI/DECISIONS.md").contains("Three Lock-Screen Designs on GNOME"));
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for row in 1..=12 {
        assert!(
            matrix.contains(&format!("| LKD{row} |")),
            "matrix row LKD{row}"
        );
    }
    let script = read("scripts/gnome_lockscreen_check.sh");
    for needle in [
        "bwrap",
        "--unshare-net",
        "--tmpfs /run",
        "--clearenv",
        "--headless",
    ] {
        assert!(
            script.contains(needle),
            "the check stays isolated: {needle}"
        );
    }
    assert!(!ext("extension.js").contains("BENCH"), "no test hook ships");
}
