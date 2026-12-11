//! Opt-in removal of the per-user remote companion by `scripts/uninstall.sh` (GitHub #557
//! `INST-02`, owner decision 2026-12-10 Q1 b, Q2 a, Q3 a, Q4 a, Q5 a; ADR 2026-12-11
//! "Uninstaller Removes the Remote Companion on Request"; rows UCR1-UCR6):
//!
//! - `--remove-companion` runs `scripts/install_remote.sh --uninstall` as each user that has
//!   the companion, through `runuser`, with a cleared environment; root never drives a user
//!   manager itself and never runs Tailscale;
//! - the companion stores are deleted only by `--purge-data --remove-companion` together
//!   (`install_remote.sh --uninstall --purge`, run as the user);
//! - a staged root (`--destdir`) or a failed removal keeps the "companion still installed"
//!   report and exit 2.
//!
//! Every behavioural case runs in a scratch directory with stub `runuser` and `systemctl`;
//! nothing reaches the host's user manager.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use crate::remote_companion_contract::{read, workspace_root};

const UNINSTALL: &str = "scripts/uninstall.sh";
const INSTALL_REMOTE: &str = "scripts/install_remote.sh";
const ADR_TITLE: &str = "[2026-12-11] Uninstaller Removes the Remote Companion on Request";
const WALKTHROUGH: &str = "AI/walkthroughs/325_uninstall_remove_companion.md";
const EXIT_COMPANION_REMAINS: i32 = 2;
const PASSWD: &str =
    "root:x:0:0:root:/root:/bin/bash\nalice:x:1000:1000:Alice:/home/alice:/bin/bash\n";

/// The companion files `install_remote.sh --uninstall` removes (relative to the home).
const MARKERS: [&str; 4] = [
    ".config/systemd/user/soos-remote.service",
    ".local/bin/soos-remote",
    ".config/systemd/user/soos-push-sender.service",
    ".local/bin/soos-push-sender",
];

/// The companion stores (relative to `~/.config/soos`) that only a purge deletes.
const STORES: [&str; 8] = [
    "remote.toml",
    "remote.toml.bak-20261211",
    "remote-passkeys.json",
    "remote-passkeys-seen.json",
    "remote-push.json",
    "remote-alerts.json",
    "remote-network.json",
    "remote-passkeys.json.tmp",
];

// ---------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("soos_ucr_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn write_exec(path: &Path, body: &str) {
    write(path, body);
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Absolute path of a tool on the test's `PATH`.
fn tool(name: &str) -> PathBuf {
    let path_var = std::env::var_os("PATH").expect("PATH");
    std::env::split_paths(&path_var)
        .map(|d| d.join(name))
        .find(|p| fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
        .unwrap_or_else(|| panic!("{name} on PATH"))
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn code(out: &Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

fn shell_code(src: &str) -> String {
    src.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The text from the first line starting with `start` to the next line starting with `end`
/// (exclusive).
fn between<'a>(src: &'a str, start: &str, end: &str, what: &str) -> &'a str {
    let from = src
        .find(&format!("\n{start}"))
        .map(|i| i + 1)
        .unwrap_or_else(|| panic!("{what}: anchor `{start}` missing"));
    let to = src[from..]
        .find(&format!("\n{end}"))
        .map(|i| from + i + 1)
        .unwrap_or_else(|| panic!("{what}: anchor `{end}` missing after `{start}`"));
    &src[from..to]
}

fn run_uninstall(stage: &Path, extra: &[&str]) -> Output {
    Command::new("bash")
        .arg(workspace_root().join(UNINSTALL))
        .arg("--destdir")
        .arg(stage)
        .arg("--skip-systemd")
        .args(extra)
        .env_remove("SUDO_USER")
        .stdin(Stdio::null())
        .output()
        .expect("run uninstall.sh")
}

fn populate_companion(home: &Path) {
    for marker in MARKERS {
        write(&home.join(marker), "companion\n");
    }
    for store in STORES {
        write(&home.join(".config/soos").join(store), "store\n");
    }
}

/// Result of running the real `remove_companion_as_user` function of `uninstall.sh`.
struct Removal {
    status: i32,
    output: String,
    runuser_log: String,
    systemctl_log: String,
}

/// Extracts `remove_companion_as_user` from `uninstall.sh` and runs it for `user`/`uid` on a
/// scratch home, with stub `runuser` (checks `-u <user> --`, then runs the command with the
/// stub directory first on the cleared `PATH`) and stub `systemctl` (logs only).
fn run_removal(
    tag: &str,
    user: &str,
    uid: &str,
    purge: bool,
    with_uninstaller: bool,
) -> (Removal, PathBuf) {
    let dir = scratch(tag);
    let home = dir.join("home/alice");
    let stubs = dir.join("stubs");
    let runuser_log = dir.join("runuser.log");
    let systemctl_log = dir.join("systemctl.log");
    write(&runuser_log, "");
    write(&systemctl_log, "");
    populate_companion(&home);
    write(
        &home.join(".config/soos/notes.txt"),
        "not a companion store\n",
    );
    let target = dir.join("elsewhere.json");
    write(&target, "kept\n");
    std::os::unix::fs::symlink(&target, home.join(".config/soos/remote-network.json.link"))
        .unwrap();
    let repo = dir.join("repo");
    if with_uninstaller {
        let dst = repo.join(INSTALL_REMOTE);
        fs::create_dir_all(dst.parent().unwrap()).unwrap();
        fs::copy(workspace_root().join(INSTALL_REMOTE), &dst).unwrap();
    }
    let bash = tool("bash");
    let shebang = format!("#!{}\n", bash.display());
    write_exec(
        &stubs.join("runuser"),
        &format!(
            "{shebang}[ \"$1\" = -u ] && [ \"$3\" = -- ] || exit 97\nprintf '%s\\n' \"$2\" >> {log}\nshift 3\nargs=()\nfor a in \"$@\"; do case \"$a\" in PATH=*) args+=(\"PATH={stubs}:${{a#PATH=}}\") ;; *) args+=(\"$a\") ;; esac; done\nexec \"${{args[@]}}\"\n",
            log = runuser_log.display(),
            stubs = stubs.display()
        ),
    );
    write_exec(
        &stubs.join("systemctl"),
        &format!(
            "{shebang}printf '%s\\n' \"$*\" >> {}\n",
            systemctl_log.display()
        ),
    );
    let script = read(UNINSTALL);
    let function = between(
        &script,
        "remove_companion_as_user() {",
        "}",
        "uninstall.sh remove_companion_as_user",
    );
    let harness = format!(
        "set -euo pipefail\ninfo() {{ echo \"INFO $*\"; }}\nsuccess() {{ echo \"OK $*\"; }}\nwarn() {{ echo \"WARN $*\"; }}\nerror() {{ echo \"ERROR $*\" >&2; }}\nPURGE_DATA={purge}\nCOMPANION_UNINSTALLER='{uninstaller}'\nBASH_BIN='{bash}'\n{function}}}\nset +e\nremove_companion_as_user '{user}' '{uid}' '{home}'\necho \"STATUS=$?\"\n",
        uninstaller = repo.join(INSTALL_REMOTE).display(),
        bash = bash.display(),
        home = home.display(),
    );
    let out = Command::new(&bash)
        .arg("-c")
        .arg(&harness)
        .env(
            "PATH",
            format!(
                "{}:{}",
                stubs.display(),
                std::env::var("PATH").expect("PATH")
            ),
        )
        .stdin(Stdio::null())
        .output()
        .expect("run remove_companion_as_user");
    let output = text(&out);
    let status = output
        .lines()
        .find_map(|l| l.strip_prefix("STATUS="))
        .unwrap_or_else(|| panic!("STATUS line: {output}"))
        .parse()
        .unwrap();
    let removal = Removal {
        status,
        output,
        runuser_log: fs::read_to_string(&runuser_log).unwrap(),
        systemctl_log: fs::read_to_string(&systemctl_log).unwrap(),
    };
    (removal, dir)
}

// ---------------------------------------------------------------------------------------
// UCR1 — the option is documented by the script
// ---------------------------------------------------------------------------------------

/// UCR1: `--help` and the header name `--remove-companion`, and an unknown option is still
/// refused.
#[test]
fn test_ucr1_help_documents_remove_companion() {
    let out = Command::new("bash")
        .arg(workspace_root().join(UNINSTALL))
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("uninstall.sh --help");
    assert_eq!(code(&out), 0, "{}", text(&out));
    let t = text(&out);
    assert!(t.contains("--remove-companion"), "{t}");
    assert!(t.contains("install_remote.sh --uninstall"), "{t}");
    let header = read(UNINSTALL);
    assert!(
        header
            .lines()
            .take(45)
            .any(|l| l.contains("--remove-companion")),
        "the header lists --remove-companion"
    );
}

// ---------------------------------------------------------------------------------------
// UCR2 — a staged root never runs the removal
// ---------------------------------------------------------------------------------------

/// UCR2: with `--destdir`, `--remove-companion` runs nothing as the user: the companion is
/// reported, its files are untouched, exit 2 and never "cleanly uninstalled". Without a
/// companion the option changes nothing (exit 0).
#[test]
fn test_ucr2_staged_root_reports_and_never_removes() {
    let stage = scratch("ucr2_stage");
    write(&stage.join("etc/passwd"), PASSWD);
    let home = stage.join("home/alice");
    populate_companion(&home);
    let out = run_uninstall(&stage, &["--purge-data", "--remove-companion"]);
    let t = text(&out);
    assert_eq!(code(&out), EXIT_COMPANION_REMAINS, "{t}");
    assert!(
        t.contains("live system"),
        "the staged-root refusal is explained: {t}"
    );
    assert!(!t.contains("cleanly uninstalled"), "{t}");
    for marker in MARKERS {
        assert!(home.join(marker).exists(), "{marker} untouched");
    }
    for store in STORES {
        assert!(
            home.join(".config/soos").join(store).exists(),
            "{store} untouched"
        );
    }

    let none = scratch("ucr2_none");
    write(&none.join("etc/passwd"), PASSWD);
    let out = run_uninstall(&none, &["--remove-companion"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    assert!(text(&out).contains("cleanly uninstalled"));
    for dir in [stage, none] {
        let _ = fs::remove_dir_all(&dir);
    }
}

// ---------------------------------------------------------------------------------------
// UCR3 — the removal is gated and runs as the user only
// ---------------------------------------------------------------------------------------

/// UCR3: `runuser` appears only in `remove_companion_as_user`, with a cleared environment
/// and `install_remote.sh --uninstall`; the function is called only under
/// `--remove-companion` on the live system; `--purge` is passed only under `--purge-data`.
#[test]
fn test_ucr3_removal_is_opt_in_and_runs_as_the_user() {
    let script = read(UNINSTALL);
    let code = shell_code(&script);
    assert!(code.contains("REMOVE_COMPANION=false"), "off by default");
    assert!(code.contains("--remove-companion)"), "parsed option");
    let function = between(
        &script,
        "remove_companion_as_user() {",
        "}",
        "remove_companion_as_user",
    );
    let runs: Vec<&str> = code
        .lines()
        .map(str::trim)
        .filter(|l| l.contains("runuser -u"))
        .collect();
    assert_eq!(runs.len(), 1, "exactly one runuser call: {runs:?}");
    let run = runs[0];
    assert!(
        function.contains(run),
        "the runuser call lives in the function"
    );
    for needle in [
        "runuser -u \"${user}\" -- env -i ",
        "HOME=\"${home}\"",
        "XDG_RUNTIME_DIR=\"/run/user/${uid}\"",
        "\"${COMPANION_UNINSTALLER}\" --uninstall",
    ] {
        assert!(run.contains(needle), "`{needle}` in: {run}");
    }
    assert!(
        function.contains("PURGE_DATA") && function.contains("--purge"),
        "the store purge follows --purge-data"
    );
    let calls: Vec<&str> = code
        .lines()
        .map(str::trim)
        .filter(|l| l.contains("remove_companion_as_user ") && !l.contains("() {"))
        .collect();
    assert!(!calls.is_empty(), "the function is called");
    for call in calls {
        assert!(
            call.contains("\"${REMOVE_COMPANION}\" = true") && call.contains("-z \"${DESTDIR}\""),
            "every call is gated by --remove-companion on the live system: {call}"
        );
    }
}

// ---------------------------------------------------------------------------------------
// UCR4 — the real function removes the companion, and the stores only with a purge
// ---------------------------------------------------------------------------------------

/// UCR4: run as the user (stub `runuser`), the removal deletes every companion file and
/// keeps the stores; with `--purge-data` it deletes the stores, keeps unrelated files and
/// removes a link without touching its target. Root (uid 0), an invalid name and a missing
/// `install_remote.sh` are refused without any `runuser` call.
#[test]
fn test_ucr4_function_removes_as_user_and_purges_only_on_request() {
    let (r, dir) = run_removal("ucr4_keep", "alice", "1000", false, true);
    assert_eq!(r.status, 0, "{}", r.output);
    assert_eq!(r.runuser_log.trim(), "alice", "{}", r.output);
    assert!(
        r.systemctl_log.contains("--user stop soos-remote.service"),
        "the user's own manager stops the unit: {}",
        r.systemctl_log
    );
    let home = dir.join("home/alice");
    for marker in MARKERS {
        assert!(!home.join(marker).exists(), "{marker} removed");
    }
    for store in STORES {
        assert!(
            home.join(".config/soos").join(store).exists(),
            "{store} kept without purge"
        );
    }
    let _ = fs::remove_dir_all(&dir);

    let (r, dir) = run_removal("ucr4_purge", "alice", "1000", true, true);
    assert_eq!(r.status, 0, "{}", r.output);
    let home = dir.join("home/alice");
    for store in STORES {
        assert!(
            !home.join(".config/soos").join(store).exists(),
            "{store} purged: {}",
            r.output
        );
    }
    assert!(
        home.join(".config/soos/notes.txt").exists(),
        "unrelated file kept"
    );
    assert!(
        !home.join(".config/soos/remote-network.json.link").exists(),
        "the link is removed"
    );
    assert!(
        dir.join("elsewhere.json").exists(),
        "a link target is never followed"
    );
    let _ = fs::remove_dir_all(&dir);

    for (tag, user, uid, with_uninstaller) in [
        ("ucr4_root", "root", "0", true),
        ("ucr4_name", "Al;ice", "1000", true),
        ("ucr4_uid", "alice", "1x", true),
        ("ucr4_missing", "alice", "1000", false),
    ] {
        let (r, dir) = run_removal(tag, user, uid, true, with_uninstaller);
        assert_ne!(r.status, 0, "{tag}: {}", r.output);
        assert!(r.runuser_log.is_empty(), "{tag}: runuser never called");
        for marker in MARKERS {
            assert!(
                dir.join("home/alice").join(marker).exists(),
                "{tag}: {marker} kept"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }
}

// ---------------------------------------------------------------------------------------
// UCR5 — install_remote.sh --uninstall --purge
// ---------------------------------------------------------------------------------------

fn run_install_remote(tag: &str, args: &[&str]) -> (Output, PathBuf) {
    let dir = scratch(tag);
    let home = dir.join("home");
    let stubs = dir.join("stubs");
    populate_companion(&home);
    let shebang = format!("#!{}\n", tool("bash").display());
    write_exec(&stubs.join("systemctl"), &format!("{shebang}exit 0\n"));
    let out = Command::new(tool("bash"))
        .arg(workspace_root().join(INSTALL_REMOTE))
        .args(args)
        .current_dir(&dir)
        .env_clear()
        .env(
            "PATH",
            format!(
                "{}:{}",
                stubs.display(),
                std::env::var("PATH").expect("PATH")
            ),
        )
        .env("HOME", &home)
        .env("XDG_RUNTIME_DIR", dir.join("run"))
        .stdin(Stdio::null())
        .output()
        .expect("run install_remote.sh");
    (out, dir)
}

/// UCR5: `install_remote.sh --uninstall --purge` deletes the stores in `~/.config/soos`;
/// `--uninstall` alone keeps them; `--purge` alone and an unknown second argument are
/// refused (exit 2) without removing anything.
#[test]
fn test_ucr5_install_remote_purge() {
    let (out, dir) = run_install_remote("ucr5_purge", &["--uninstall", "--purge"]);
    assert!(out.status.success(), "{}", text(&out));
    let t = text(&out);
    assert!(t.contains("tailscale serve reset"), "{t}");
    assert!(
        t.contains("credentials_path"),
        "custom store paths are named: {t}"
    );
    for store in STORES {
        assert!(
            !dir.join("home/.config/soos").join(store).exists(),
            "{store} purged"
        );
    }
    let _ = fs::remove_dir_all(&dir);

    let (out, dir) = run_install_remote("ucr5_keep", &["--uninstall"]);
    assert!(out.status.success(), "{}", text(&out));
    for store in STORES {
        assert!(
            dir.join("home/.config/soos").join(store).exists(),
            "{store} kept"
        );
    }
    let _ = fs::remove_dir_all(&dir);

    for (tag, args) in [
        ("ucr5_alone", &["--purge"][..]),
        ("ucr5_extra", &["--uninstall", "--bogus"][..]),
    ] {
        let (out, dir) = run_install_remote(tag, args);
        assert_eq!(code(&out), 2, "{tag}: {}", text(&out));
        for marker in MARKERS {
            assert!(
                dir.join("home").join(marker).exists(),
                "{tag}: {marker} kept"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }
}

// ---------------------------------------------------------------------------------------
// UCR6 — documentation, ADR and walkthrough
// ---------------------------------------------------------------------------------------

/// UCR6: the operator docs describe `--remove-companion`, the purge pairing and the
/// non-standard `XDG_CONFIG_HOME` residual; the ADR and walkthrough 325 exist.
#[test]
fn test_ucr6_docs_adr_and_walkthrough() {
    for (doc, needles) in [
        ("README.md", &["--remove-companion"][..]),
        (
            "Docs/PACKAGING_AND_PROVISIONING.md",
            &[
                "--remove-companion",
                "--purge-data --remove-companion",
                "XDG_CONFIG_HOME",
            ][..],
        ),
        (
            "Docs/DISTRIBUTION_DEPLOYMENT.md",
            &["--remove-companion", "runuser"][..],
        ),
    ] {
        let body = read(doc);
        for needle in needles {
            assert!(body.contains(needle), "{doc} must mention `{needle}`");
        }
    }
    assert!(read("AI/DECISIONS.md").contains(ADR_TITLE), "ADR present");
    assert!(
        workspace_root().join(WALKTHROUGH).is_file(),
        "{WALKTHROUGH} present"
    );
}
