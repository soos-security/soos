//! Tool resolution and bounded spawn (spec section 9.1, matrix RNG4, invariant RNG-S5).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::fs;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use soos_ring::tools::{
    accept_candidate, candidates, resolve_from, run_tool, Tool, ToolClass, ToolSpec,
    MAX_ENUM_OUTPUT_BYTES, MAX_TOOL_LINE_BYTES, MAX_TOOL_OUTPUT_BYTES, START_DEADLINE_MS,
    TOOL_DEADLINE_MS,
};
use soos_ring::{AudioError, SinkId};

/// Writing then executing a script races with a concurrent `fork` of another test (ETXTBSY):
/// every script test holds this lock from the write to the end of the run.
static SPAWN_LOCK: Mutex<()> = Mutex::new(());

fn my_uid(dir: &Path) -> u32 {
    fs::metadata(dir).unwrap().uid()
}

fn make_file(dir: &Path, name: &str, mode: u32, body: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, body).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    path
}

#[test]
fn test_rng_tool_constants() {
    assert_eq!(START_DEADLINE_MS, 3000);
    assert_eq!(TOOL_DEADLINE_MS, 1500);
    assert_eq!(MAX_TOOL_OUTPUT_BYTES, 16_384);
    assert_eq!(MAX_ENUM_OUTPUT_BYTES, 1_048_576);
    assert_eq!(MAX_TOOL_LINE_BYTES, 1_024);
}

#[test]
fn test_rng_candidate_lists_are_the_fixed_absolute_paths() {
    let expected: [(Tool, &str); 5] = [
        (Tool::Wpctl, "wpctl"),
        (Tool::PwCat, "pw-cat"),
        (Tool::PwDump, "pw-dump"),
        (Tool::Pactl, "pactl"),
        (Tool::Pacat, "pacat"),
    ];
    for (tool, name) in expected {
        let want = vec![
            format!("/usr/bin/{name}"),
            format!("/run/current-system/sw/bin/{name}"),
            format!("/usr/local/bin/{name}"),
        ];
        let got: Vec<String> = candidates(tool).iter().map(|s| (*s).to_string()).collect();
        assert_eq!(got, want, "candidate list of {name}");
        assert!(got.iter().all(|p| p.starts_with('/')));
    }
}

#[test]
fn test_rng_resolver_rejects_relative_writable_foreign_owned_and_missing() {
    let dir = tempfile::tempdir().unwrap();
    let uid = my_uid(dir.path());
    let good = make_file(dir.path(), "good", 0o755, "#!/bin/sh\n");

    assert!(
        accept_candidate(&good, uid),
        "a root-owned (here: uid-owned) 0755 file is accepted"
    );
    // Foreign owner: the required uid differs from the file owner.
    assert!(!accept_candidate(&good, uid.wrapping_add(1)));
    // Relative paths.
    assert!(!accept_candidate(Path::new("good"), uid));
    assert!(!accept_candidate(Path::new("./good"), uid));
    // Missing.
    assert!(!accept_candidate(&dir.path().join("missing"), uid));
    // Not executable.
    let noexec = make_file(dir.path(), "noexec", 0o644, "x");
    assert!(!accept_candidate(&noexec, uid));
    // Group or other writable.
    let gw = make_file(dir.path(), "gw", 0o775, "x");
    fs::set_permissions(&gw, fs::Permissions::from_mode(0o775)).unwrap();
    assert!(!accept_candidate(&gw, uid), "group-writable");
    let ow = make_file(dir.path(), "ow", 0o757, "x");
    fs::set_permissions(&ow, fs::Permissions::from_mode(0o757)).unwrap();
    assert!(!accept_candidate(&ow, uid), "other-writable");
    // A directory is not a tool.
    let sub = dir.path().join("sub");
    fs::create_dir(&sub).unwrap();
    fs::set_permissions(&sub, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!accept_candidate(&sub, uid));
}

#[test]
fn test_rng_resolver_follows_symlinks_like_nixos() {
    let dir = tempfile::tempdir().unwrap();
    let uid = my_uid(dir.path());
    let real = make_file(dir.path(), "real", 0o755, "#!/bin/sh\n");
    let link = dir.path().join("link");
    symlink(&real, &link).unwrap();
    assert!(
        accept_candidate(&link, uid),
        "a symlink to a good file resolves"
    );
    let bad = make_file(dir.path(), "bad", 0o777, "x");
    fs::set_permissions(&bad, fs::Permissions::from_mode(0o777)).unwrap();
    let badlink = dir.path().join("badlink");
    symlink(&bad, &badlink).unwrap();
    assert!(
        !accept_candidate(&badlink, uid),
        "a symlink to a writable file is refused"
    );
    let dangling = dir.path().join("dangling");
    symlink(dir.path().join("nowhere"), &dangling).unwrap();
    assert!(!accept_candidate(&dangling, uid));
}

#[test]
fn test_rng_resolver_first_accepted_candidate_wins() {
    let dir = tempfile::tempdir().unwrap();
    let uid = my_uid(dir.path());
    let missing = dir.path().join("missing");
    let writable = make_file(dir.path(), "writable", 0o777, "x");
    fs::set_permissions(&writable, fs::Permissions::from_mode(0o777)).unwrap();
    let first = make_file(dir.path(), "first", 0o755, "x");
    let second = make_file(dir.path(), "second", 0o755, "x");
    let list = vec![
        missing,
        PathBuf::from("relative"),
        writable,
        first.clone(),
        second,
    ];
    assert_eq!(resolve_from(&list, uid), Some(first));
    assert_eq!(resolve_from(&[], uid), None);
    assert_eq!(resolve_from(&[dir.path().join("missing")], uid), None);
}

#[test]
fn test_rng_sink_id_rejects_leading_dash_and_bad_charset() {
    let long_ok = "a".repeat(128);
    for good in [
        "alsa_output.pci-0000_80_1f.3.analog-stereo",
        "bluez_output.AA:BB:CC.1",
        "a",
        "x-y",
        long_ok.as_str(),
    ] {
        assert!(SinkId::new(good).is_ok(), "{good} must be accepted");
        assert_eq!(SinkId::new(good).unwrap().as_str(), good);
    }
    let too_long = "a".repeat(129);
    for bad in [
        "",
        too_long.as_str(),
        "-x",
        "--target",
        "a b",
        "a;b",
        "a/b",
        "a\nb",
        "a\0b",
        "caf\u{e9}",
        "$(x)",
        "a'b",
        "a\"b",
        "a\\b",
        "a|b",
        "a&b",
        "a`b",
        "a*b",
    ] {
        assert!(SinkId::new(bad).is_err(), "{bad:?} must be refused");
    }
}

fn spec(path: PathBuf, class: ToolClass, runtime_dir: &Path, deadline: Duration) -> ToolSpec {
    ToolSpec {
        path,
        args: Vec::new(),
        runtime_dir: runtime_dir.to_path_buf(),
        class,
        deadline,
    }
}

#[test]
fn test_rng_spawn_clears_environment_and_sets_only_runtime_dir() {
    let _guard = SPAWN_LOCK.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let script = make_file(
        dir.path(),
        "env.sh",
        0o755,
        "#!/bin/sh\nexec /usr/bin/env\n",
    );
    let runtime = dir.path().join("run");
    fs::create_dir(&runtime).unwrap();
    // The parent environment must not leak into the child.
    std::env::set_var("SOOS_RING_TEST_LEAK", "1");
    let out = run_tool(&spec(
        script,
        ToolClass::Query {
            max_bytes: MAX_TOOL_OUTPUT_BYTES,
        },
        &runtime,
        Duration::from_secs(10),
    ))
    .unwrap();
    let text = String::from_utf8(out).unwrap();
    let vars: Vec<(&str, &str)> = text.lines().filter_map(|l| l.split_once('=')).collect();
    assert!(
        vars.contains(&("XDG_RUNTIME_DIR", runtime.to_str().unwrap())),
        "XDG_RUNTIME_DIR must be set: {text}"
    );
    for (name, value) in &vars {
        match *name {
            "XDG_RUNTIME_DIR" => {}
            // A POSIX shell may add these three itself before the exec.
            "PWD" => assert_eq!(*value, "/", "cwd must be /"),
            "SHLVL" | "_" | "OLDPWD" => {}
            other => panic!("unexpected variable {other} leaked into the tool: {text}"),
        }
    }
}

#[test]
fn test_rng_spawn_runs_in_root_directory() {
    let _guard = SPAWN_LOCK.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let script = make_file(dir.path(), "pwd.sh", 0o755, "#!/bin/sh\nPWD=\npwd -P\n");
    let out = run_tool(&spec(
        script,
        ToolClass::Query { max_bytes: 1024 },
        dir.path(),
        Duration::from_secs(10),
    ))
    .unwrap();
    assert_eq!(String::from_utf8(out).unwrap().trim(), "/");
}

#[test]
fn test_rng_spawn_setter_class_discards_all_streams() {
    let _guard = SPAWN_LOCK.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    // 2000 lines on stdout and stderr: a piped stream would fill and block the child.
    let body = "#!/bin/sh\ni=0\nwhile [ $i -lt 2000 ]; do echo 0123456789012345678901234567890123456789; echo err >&2; i=$((i+1)); done\n";
    let script = make_file(dir.path(), "noisy.sh", 0o755, body);
    let out = run_tool(&spec(
        script,
        ToolClass::Setter,
        dir.path(),
        Duration::from_secs(10),
    ))
    .unwrap();
    assert!(out.is_empty(), "a setter returns no output");
}

#[test]
fn test_rng_spawn_nonzero_exit_is_an_error() {
    let _guard = SPAWN_LOCK.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let script = make_file(dir.path(), "fail.sh", 0o755, "#!/bin/sh\nexit 3\n");
    let r = run_tool(&spec(
        script,
        ToolClass::Query { max_bytes: 1024 },
        dir.path(),
        Duration::from_secs(10),
    ));
    assert_eq!(r, Err(AudioError::Exit(3)));
}

#[test]
fn test_rng_spawn_oversize_output_is_too_large() {
    let _guard = SPAWN_LOCK.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let body = "#!/bin/sh\ni=0\nwhile [ $i -lt 100 ]; do echo 01234567890123456789012345678901234567890123456789; i=$((i+1)); done\n";
    let script = make_file(dir.path(), "big.sh", 0o755, body);
    let r = run_tool(&spec(
        script.clone(),
        ToolClass::Query { max_bytes: 1000 },
        dir.path(),
        Duration::from_secs(10),
    ));
    assert_eq!(
        r,
        Err(AudioError::TooLarge),
        "5100 bytes against a 1000 byte bound"
    );
    // The same output fits a larger bound and is returned whole.
    let ok = run_tool(&spec(
        script,
        ToolClass::Query { max_bytes: 10_000 },
        dir.path(),
        Duration::from_secs(10),
    ))
    .unwrap();
    assert_eq!(ok.len(), 5100);
}

#[test]
fn test_rng_spawn_deadline_kills_and_reaps_the_child() {
    let _guard = SPAWN_LOCK.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let pidfile = dir.path().join("pid");
    let body = format!(
        "#!/bin/sh\necho $$ > {}\nwhile :; do :; done\n",
        pidfile.display()
    );
    let script = make_file(dir.path(), "hang.sh", 0o755, &body);
    let started = Instant::now();
    let r = run_tool(&spec(
        script,
        ToolClass::Query { max_bytes: 1024 },
        dir.path(),
        Duration::from_millis(300),
    ));
    assert_eq!(r, Err(AudioError::Timeout));
    // Generous real-time bound: it only has to prove the call did not wait for the child.
    assert!(started.elapsed() < Duration::from_secs(10));
    let pid: u32 = fs::read_to_string(&pidfile)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(
        !Path::new(&format!("/proc/{pid}")).exists(),
        "the child must be killed and reaped (no zombie left)"
    );
}

#[test]
fn test_rng_spawn_missing_binary_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let r = run_tool(&spec(
        dir.path().join("does-not-exist"),
        ToolClass::Query { max_bytes: 1024 },
        dir.path(),
        Duration::from_secs(5),
    ));
    assert!(r.is_err());
}

/// T-6 (constraint 11): a query tool whose backgrounded child keeps stdout open still returns by
/// the deadline (no blocking on EOF), and a tool that floods stderr does not block.
#[test]
fn test_rng_spawn_returns_when_a_descendant_holds_stdout_open() {
    let _guard = SPAWN_LOCK.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let flag = dir.path().join("keep-running");
    fs::write(&flag, b"x").unwrap();
    let body = format!(
        "#!/bin/sh\n( while [ -e {} ]; do :; done ) &\necho hi\nexit 0\n",
        flag.display()
    );
    let script = make_file(dir.path(), "grandchild.sh", 0o755, &body);
    let started = Instant::now();
    let r = run_tool(&spec(
        script,
        ToolClass::Query { max_bytes: 1024 },
        dir.path(),
        Duration::from_millis(500),
    ));
    let elapsed = started.elapsed();
    fs::remove_file(&flag).unwrap();
    assert!(
        elapsed < Duration::from_secs(8),
        "run_tool must not wait for the descendant to close stdout: {elapsed:?}"
    );
    assert!(
        matches!(&r, Ok(out) if out == b"hi\n") || r == Err(AudioError::Timeout),
        "bounded result, never a hang or another error: {r:?}"
    );
}

#[test]
fn test_rng_spawn_query_with_noisy_stderr_does_not_block() {
    let _guard = SPAWN_LOCK.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let body = "#!/bin/sh\ni=0\nwhile [ $i -lt 3000 ]; do echo 0123456789012345678901234567890123456789012345678901234567890123 >&2; i=$((i+1)); done\necho ok\n";
    let script = make_file(dir.path(), "stderr.sh", 0o755, body);
    let r = run_tool(&spec(
        script,
        ToolClass::Query { max_bytes: 1024 },
        dir.path(),
        Duration::from_secs(10),
    ));
    assert_eq!(
        r,
        Ok(b"ok\n".to_vec()),
        "192 KB on stderr must not fill a pipe"
    );
}
