//! SCL7: the forwarding contract on the real `soos-cli` binary. A copy of the binary is placed
//! in a scratch directory next to fake `soos-admin` and `soos-enroll` programs, and a decoy of
//! each sits first on `PATH`: the copy must run its sibling (never the decoy), with the
//! arguments unchanged, and leave with the sibling's exit code; without a sibling it fails with
//! 127 and never falls back to `PATH`.
//!
//! The tests share one lock: a file written by one test while another forks could be inherited
//! open and make the exec fail with "text file busy".

use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());

const ADMIN_EXIT: i32 = 37;

struct Scene {
    _dir: tempfile::TempDir,
    cli: PathBuf,
    bin: PathBuf,
    decoys: PathBuf,
}

fn write_program(path: &Path, body: &str) {
    let mut file = fs::File::create(path).expect("create program");
    file.write_all(body.as_bytes()).expect("write program");
    file.sync_all().expect("sync program");
    drop(file);
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod program");
}

/// A fake program: prints its name and every argument on its own line (`%s\n`, so an empty
/// argument is an empty line), then exits with `code`.
fn fake(name: &str, code: i32) -> String {
    format!("#!/bin/sh\nprintf '%s\\n' 'ran:{name}'\nfor a in \"$@\"; do printf '[%s]\\n' \"$a\"; done\nexit {code}\n")
}

fn scene(with_siblings: bool) -> Scene {
    // In the target directory, so the binary can be hard-linked (same file system); a hard link
    // keeps `/proc/self/exe` on the scratch path.
    let dir = tempfile::Builder::new()
        .prefix("soos-cli-fwd")
        .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
        .expect("scratch dir");
    let bin = dir.path().join("bin");
    let decoys = dir.path().join("decoys");
    fs::create_dir_all(&bin).expect("bin");
    fs::create_dir_all(&decoys).expect("decoys");
    let cli = bin.join("soos-cli");
    let built = Path::new(env!("CARGO_BIN_EXE_soos-cli"));
    if fs::hard_link(built, &cli).is_err() {
        fs::copy(built, &cli).expect("copy soos-cli");
    }
    if with_siblings {
        write_program(&bin.join("soos-admin"), &fake("sibling-admin", ADMIN_EXIT));
        write_program(&bin.join("soos-enroll"), &fake("sibling-enroll", 0));
    }
    write_program(&decoys.join("soos-admin"), &fake("decoy-admin", 99));
    write_program(&decoys.join("soos-enroll"), &fake("decoy-enroll", 99));
    Scene {
        _dir: dir,
        cli,
        bin,
        decoys,
    }
}

fn run(scene: &Scene, args: &[OsString]) -> Output {
    let path = format!("{}:/usr/bin:/bin", scene.decoys.display());
    Command::new(&scene.cli)
        .args(args)
        .env("PATH", path)
        .stdin(Stdio::null())
        .output()
        .expect("run soos-cli")
}

fn os(items: &[&str]) -> Vec<OsString> {
    items.iter().map(OsString::from).collect()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn test_scl7_admin_runs_the_sibling_with_argv_unchanged_and_its_exit_code() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let scene = scene(true);
    let out = run(
        &scene,
        &os(&[
            "admin", "status", "--format", "json", "a b", "", "--", "-h", "*",
        ]),
    );
    assert_eq!(out.status.code(), Some(ADMIN_EXIT), "{}", stderr(&out));
    assert_eq!(
        stdout(&out),
        "ran:sibling-admin\n[status]\n[--format]\n[json]\n[a b]\n[]\n[--]\n[-h]\n[*]\n"
    );
    assert!(!stdout(&out).contains("decoy"));
}

#[test]
fn test_scl7_non_utf8_argument_passes_through_byte_for_byte() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let scene = scene(true);
    let mut args = os(&["enroll"]);
    args.push(OsString::from_vec(vec![b'x', 0xff, b'y']));
    let out = run(&scene, &args);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(out.stdout, b"ran:sibling-enroll\n[x\xffy]\n".to_vec());
}

#[test]
fn test_scl7_bare_subcommand_runs_the_sibling_without_arguments() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let scene = scene(true);
    let out = run(&scene, &os(&["enroll"]));
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(stdout(&out), "ran:sibling-enroll\n");
}

#[test]
fn test_scl7_missing_sibling_is_127_and_never_a_path_lookup() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let scene = scene(false);
    for (sub, program) in [("admin", "soos-admin"), ("enroll", "soos-enroll")] {
        let out = run(&scene, &os(&[sub, "status"]));
        assert_eq!(out.status.code(), Some(127), "{sub}");
        assert!(!stdout(&out).contains("decoy"), "{sub}: no PATH fallback");
        let expected = scene.bin.join(program);
        assert!(
            stderr(&out).contains(&expected.display().to_string()),
            "{sub}: the error names the absolute sibling path: {}",
            stderr(&out)
        );
    }
}

#[test]
fn test_scl7_sibling_that_cannot_run_is_126() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let scene = scene(true);
    fs::set_permissions(
        scene.bin.join("soos-admin"),
        fs::Permissions::from_mode(0o644),
    )
    .expect("chmod");
    let out = run(&scene, &os(&["admin", "status"]));
    assert_eq!(out.status.code(), Some(126));
    assert!(!stdout(&out).contains("decoy"));
}

#[test]
fn test_scl8_without_terminal_and_arguments_prints_usage_and_exits_2() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let scene = scene(true);
    let out = run(&scene, &[]);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("Usage: soos-cli"), "{}", stderr(&out));
    assert!(stdout(&out).is_empty());
}

#[test]
fn test_scl8_help_version_and_unknown_subcommand() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let scene = scene(true);
    let help = run(&scene, &os(&["--help"]));
    assert_eq!(help.status.code(), Some(0));
    assert!(stdout(&help).contains("Usage: soos-cli"));
    let version = run(&scene, &os(&["--version"]));
    assert_eq!(version.status.code(), Some(0));
    assert_eq!(
        stdout(&version),
        format!("soos-cli {}\n", env!("CARGO_PKG_VERSION"))
    );
    let unknown = run(&scene, &os(&["status"]));
    assert_eq!(unknown.status.code(), Some(2));
    assert!(stderr(&unknown).contains("Usage: soos-cli"));
    assert!(!stdout(&unknown).contains("ran:"));
}

/// SCF4 (GitHub #832 PR 3): `setup`, `lights` and `lockstatus` on the real binary: the sibling
/// runs (never a decoy first on `PATH`) with argv unchanged and its exit code; a missing one is
/// 127 with the absolute path and the fixed hint, never a fallback.
#[test]
fn test_scf4_new_subcommands_run_their_siblings_on_the_pr2_rule() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let scene = scene(true);
    for (sub, program, code) in [
        ("setup", "soos-setup", 3),
        ("lights", "soos-lights", 78),
        ("lockstatus", "soos-lockstatus", 0),
    ] {
        write_program(
            &scene.bin.join(program),
            &fake(&format!("sibling-{sub}"), code),
        );
        write_program(
            &scene.decoys.join(program),
            &fake(&format!("decoy-{sub}"), 99),
        );
    }
    for (sub, code) in [("setup", 3), ("lights", 78), ("lockstatus", 0)] {
        let out = run(&scene, &os(&[sub, "--once", "a b", "", "--"]));
        assert_eq!(out.status.code(), Some(code), "{sub}: {}", stderr(&out));
        assert_eq!(
            stdout(&out),
            format!("ran:sibling-{sub}\n[--once]\n[a b]\n[]\n[--]\n"),
            "{sub}"
        );
    }
}

#[test]
fn test_scf4_missing_new_sibling_is_127_with_a_hint_and_no_fallback() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let scene = scene(true);
    for (sub, program, hint) in [
        ("setup", "soos-setup", "source checkout"),
        ("lights", "soos-lights", "optional"),
        ("lockstatus", "soos-lockstatus", "optional"),
    ] {
        write_program(
            &scene.decoys.join(program),
            &fake(&format!("decoy-{sub}"), 99),
        );
        let out = run(&scene, &os(&[sub, "--once"]));
        assert_eq!(out.status.code(), Some(127), "{sub}");
        assert!(!stdout(&out).contains("decoy"), "{sub}: no PATH fallback");
        let err = stderr(&out);
        assert!(
            err.contains(&scene.bin.join(program).display().to_string()),
            "{sub}: {err}"
        );
        assert!(err.contains(hint), "{sub}: {err}");
    }
}
