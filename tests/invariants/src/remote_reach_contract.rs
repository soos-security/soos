//! Static contracts of what a remote passkey reaches (security review 2026-11-10, batch 4,
//! GitHub #481; architect spec `AI/architect_spec_remote_passkey_reach.md` §2, §6, §8; matrix
//! RPR9):
//!
//! - #517 `DPRSB-01`: every documented `swayidle` unlock hook signals the locker by its exact
//!   name (`pkill -x`), never the `swaylock-presence` wrapper; every documented
//!   `SetLockedHint` wrapper is single-instance (`flock -n`), clears the hint from an `EXIT`
//!   trap and never `exec`s the locker (caveat `G302-04`), and leaves the hint alone when a
//!   locker of the same user already runs (`pgrep -x -u`, #539, matrix RLH1);
//! - #591 `RCAM-01`: the camera "Awareness" paragraph says that presence scans also light the
//!   LED, and (owner decision Q4 of 2026-12-10, matrix RCAT3) `camera view started` and
//!   `camera view ended` are attributed with `path` and `credential` in code and in the docs;
//! - #637 `XDOC-02` and #595 `RCAMC-01`: the service binary wires the kill-switch path and the
//!   configured gates into the server.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use std::fs;

use crate::remote_companion_contract::{read, strip_comments, workspace_root};

/// Every Markdown file of `Docs/` and `tests/physical/` (repository-relative path, content).
fn documented_markdown() -> Vec<(String, String)> {
    let root = workspace_root();
    let mut out = Vec::new();
    for dir in ["Docs", "tests/physical"] {
        let mut entries: Vec<_> = fs::read_dir(root.join(dir))
            .unwrap_or_else(|e| panic!("{dir}: {e}"))
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "md"))
            .collect();
        entries.sort();
        for path in entries {
            let rel = path
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            out.push((rel.clone(), read(&rel)));
        }
    }
    assert!(out.len() > 5, "the documentation set was found");
    out
}

/// Fenced code blocks of a Markdown text.
fn fenced_blocks(text: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut current: Option<String> = None;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            match current.take() {
                Some(block) => blocks.push(block),
                None => current = Some(String::new()),
            }
            continue;
        }
        if let Some(block) = current.as_mut() {
            block.push_str(line);
            block.push('\n');
        }
    }
    blocks
}

/// #517: a `pkill -USR1` aimed at a wlroots locker matches its exact process name, so it can
/// never kill the `swaylock-presence` wrapper (whose 15-character name contains `swaylock`).
#[test]
fn test_wlroots_unlock_hooks_match_the_locker_exactly() {
    let mut hooks = 0;
    for (rel, text) in documented_markdown() {
        for (n, line) in text.lines().enumerate() {
            if !(line.contains("pkill") && line.contains("USR1")) {
                continue;
            }
            if !(line.contains("swaylock") || line.contains("hyprlock")) {
                continue;
            }
            hooks += 1;
            let words: Vec<&str> = line
                .split(|c: char| c.is_whitespace() || c == '\'' || c == '`')
                .collect();
            assert!(
                words.contains(&"-x") || words.contains(&"--exact"),
                "{rel}:{}: a pkill unlock hook must match the locker exactly (`pkill -x`): {line}",
                n + 1
            );
        }
    }
    assert!(hooks >= 3, "the documented hooks were found ({hooks})");
}

/// #517 and G302-04: every documented `SetLockedHint` wrapper takes a non-blocking
/// single-instance lock, clears the hint from an `EXIT` trap, traps the ending signals and
/// keeps the shell alive around the locker (no `exec` of the locker).
#[test]
fn test_locked_hint_wrapper_recipes_are_single_instance_and_trap_exit() {
    let mut wrappers = 0;
    for (rel, text) in documented_markdown() {
        for block in fenced_blocks(&text) {
            let sets_hint = block.contains("SetLockedHint");
            let is_wrapper = sets_hint
                && (block.contains("swaylock\n")
                    || block.contains("hyprlock\n")
                    || block.contains("swaylock-plugin"));
            if !is_wrapper || !block.starts_with("#!") {
                continue;
            }
            wrappers += 1;
            assert!(
                block.contains("flock -n"),
                "{rel}: the wrapper must be single-instance (`flock -n`):\n{block}"
            );
            assert!(
                block
                    .lines()
                    .any(|l| l.trim_start().starts_with("trap ") && l.contains("EXIT")),
                "{rel}: the wrapper must clear the hint from an EXIT trap:\n{block}"
            );
            assert!(
                block.lines().any(|l| {
                    let l = l.trim_start();
                    l.starts_with("trap ") && l.contains("USR1") && l.contains("TERM")
                }),
                "{rel}: the wrapper must trap USR1 and TERM so the EXIT trap runs:\n{block}"
            );
            assert!(
                !block.contains("exec swaylock") && !block.contains("exec hyprlock"),
                "{rel}: `exec` of the locker drops the cleanup:\n{block}"
            );
        }
    }
    assert!(wrappers >= 1, "the documented wrapper was found");
}

/// #539 `G302-04` (matrix RLH1): a documented `SetLockedHint` wrapper started while a locker
/// of the same user already holds the screen (the suspend lock `swaylock -f`, a locker started
/// by hand) leaves without touching the hint. After the single-instance lock and before it
/// sets the hint or installs the `EXIT` trap that clears it, it looks for a running locker of
/// this user by its exact process name (`pgrep -x -u`) and exits `0` when one is found.
/// Otherwise its own locker fails at once on the held session lock and the trap writes `false`
/// while the screen is still locked.
#[test]
fn test_locked_hint_wrapper_yields_to_a_running_locker() {
    let mut wrappers = 0;
    for (rel, text) in documented_markdown() {
        for block in fenced_blocks(&text) {
            let sets_hint = block.contains("SetLockedHint");
            let is_wrapper = sets_hint
                && (block.contains("swaylock\n")
                    || block.contains("hyprlock\n")
                    || block.contains("swaylock-plugin"));
            if !is_wrapper || !block.starts_with("#!") {
                continue;
            }
            wrappers += 1;
            let lines: Vec<&str> = block
                .lines()
                .map(str::trim_start)
                .filter(|l| !l.starts_with('#'))
                .collect();
            let position = |what: &str, pred: &dyn Fn(&str) -> bool| {
                lines
                    .iter()
                    .position(|l| pred(l))
                    .unwrap_or_else(|| panic!("{rel}: the wrapper has no {what}:\n{block}"))
            };
            let flock = position("`flock -n`", &|l| l.contains("flock -n"));
            let guard = position("running-locker guard (`pgrep -x -u ... && exit 0`)", &|l| {
                let words: Vec<&str> = l.split_whitespace().collect();
                words.first() == Some(&"pgrep")
                    && (words.contains(&"-x") || words.contains(&"--exact"))
                    && (words.contains(&"-u") || words.contains(&"--euid"))
                    && l.contains("&& exit 0")
            });
            let trap_exit = position("`EXIT` trap", &|l| {
                l.starts_with("trap ") && l.contains("EXIT")
            });
            let hint_true = position("`true` hint write", &|l| {
                l.starts_with("hint true") || l.contains("SetLockedHint b true")
            });
            assert!(
                flock < guard,
                "{rel}: the running-locker guard comes after the single-instance lock:\n{block}"
            );
            assert!(
                guard < trap_exit && guard < hint_true,
                "{rel}: the running-locker guard comes before the `EXIT` trap and the `true` \
                 hint write, so a yielding wrapper never touches the hint:\n{block}"
            );
        }
    }
    assert!(wrappers >= 1, "the documented wrapper was found");
}

/// #591: the camera "Awareness" paragraph does not present the LED as a sign of a remote view
/// without saying that presence scans light it too.
#[test]
fn test_camera_awareness_names_presence_scans() {
    let doc = read("Docs/REMOTE_COMPANION.md");
    let start = doc
        .find("**Awareness.**")
        .expect("the Awareness paragraph of section 2f");
    let paragraph: String = doc[start..].split("\n\n").next().unwrap().to_string();
    assert!(
        paragraph.contains("presence"),
        "the Awareness paragraph must say presence scans also light the LED:\n{paragraph}"
    );
    assert!(
        paragraph.contains("camera_view_unlocked"),
        "the Awareness paragraph must name the locked-session rule:\n{paragraph}"
    );
}

/// RCAT3 (#591, owner decision Q4): the `camera view started` and `camera view ended` audit
/// functions take the path class and the credential hash, every call site passes the view's
/// attribution, and the audit table of `Docs/REMOTE_COMPANION.md` lists both lines with the
/// `path` and `credential` fields.
#[test]
fn test_rcat_camera_view_lines_are_attributed() {
    // GitHub #671 (planned contract migration): the audit lines moved to `soos-companion-audit`.
    let audit = strip_comments(&read("crates/companion-audit/src/audit.rs"));
    for function in [
        "pub fn camera_view_started(path: PathClass, credential_hash: &[u8; 32])",
        "pub fn camera_view_ended(path: PathClass, credential_hash: &[u8; 32])",
    ] {
        assert!(
            audit.contains(function),
            "crates/companion-audit/src/audit.rs defines `{function}`"
        );
    }
    for rel in ["crates/remote/src/server.rs", "crates/remote/src/camera.rs"] {
        let code = strip_comments(&read(rel));
        for bare in ["audit::camera_view_started()", "audit::camera_view_ended()"] {
            assert!(
                !code.contains(bare),
                "{rel}: `{bare}` drops the attribution of the view"
            );
        }
    }
    let doc = read("Docs/REMOTE_COMPANION.md");
    for line in ["camera view started", "camera view ended"] {
        let row = doc
            .lines()
            .find(|l| l.trim_start().starts_with(&format!("| `{line}` |")))
            .unwrap_or_else(|| panic!("the audit table lists `{line}`"));
        assert!(
            row.contains("`path`") && row.contains("`credential`"),
            "the `{line}` row names the `path` and `credential` fields: {row}"
        );
    }
    assert!(
        !doc.contains("`camera view started` stays field-less"),
        "the docs no longer call `camera view started` field-less"
    );
}

/// #637 and #595: the service binary wires the kill switch and the configured gates.
#[test]
fn test_service_wires_kill_switch_and_gates() {
    let main = strip_comments(&read("crates/remote/src/main.rs"));
    assert!(
        main.contains(".with_kill_switch_path(PathBuf::from(KILL_SWITCH_PATH))"),
        "main.rs must wire the kill switch"
    );
    assert!(
        main.contains(".with_gates(gates)"),
        "main.rs must wire the configured gates"
    );
    let lib = read("crates/remote/src/lib.rs");
    assert!(
        lib.contains("pub const KILL_SWITCH_PATH: &str = \"/etc/soos/disabled\";"),
        "one kill-switch path, the same as PAM and the daemon"
    );
}
