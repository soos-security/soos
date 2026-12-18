//! Contract of the `soos-gui` lock-screen eyes switch (GitHub #840, architect spec
//! `AI/architect_spec_lock_eyes.md` §3.3, §3.4 and §9.1; matrix LEY5): the GUI reads
//! `lock-eyes.toml` next to `remote.toml` through the bounded owner-checked reader, writes it
//! through `soos_lock_eyes::set_enabled` (the density read under the lock), runs no program,
//! refuses as root with a fixed text, and shows only fixed English strings (no path, no OS
//! error text). Owner ruling R1: the switch and the file are the only toggles.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use soos_gui::feature_control::{
    FeatureAction, FeatureExecutor, FeatureOutcome, FeaturePaths, ProgramOutput, ProgramRunner,
    SystemFeatureExecutor,
};
use soos_gui::lock_eyes_switch::{
    lock_eyes_path, probe_lock_eyes, row_detail, set_lock_eyes, switch_on, INVALID_DETAIL,
    ROOT_REFUSAL, ROW_TITLE, SUBTITLE, WRITE_FAILED,
};
use soos_lock_eyes::{Density, LockEyes, OffReason};

const FILE: &str = "lock-eyes.toml";

fn uid() -> u32 {
    fs::metadata("/proc/self").map(|m| m.uid()).unwrap()
}

/// A program runner that records every call (none is expected).
#[derive(Default)]
struct NoPrograms(Mutex<Vec<String>>);

impl ProgramRunner for NoPrograms {
    fn run(
        &self,
        program: &str,
        _args: &[String],
        _deadline: Option<Duration>,
        _max_stdout: usize,
    ) -> Result<ProgramOutput, String> {
        self.0.lock().unwrap().push(program.to_string());
        Err("no program may run".to_string())
    }
}

/// A private `$XDG_CONFIG_HOME` (0700) with its `soos` directory (0700); `remote.toml` is not
/// created (the switch does not need it).
fn config() -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    fs::set_permissions(d.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let soos = d.path().join("soos");
    fs::create_dir(&soos).unwrap();
    fs::set_permissions(&soos, fs::Permissions::from_mode(0o700)).unwrap();
    (d, soos)
}

fn paths(soos: &Path, running_as_root: bool) -> FeaturePaths {
    FeaturePaths {
        etc_dir: soos.join("etc"),
        network_lock_rule: soos.join("rule"),
        network_lock_rfkill: soos.join("rfkill"),
        daemon_config: soos.join("daemon.toml"),
        remote_config: Some(soos.join("remote.toml")),
        running_as_root,
        uid: uid(),
    }
}

fn write(path: &Path, body: &str, mode: u32) {
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn on(value: u16) -> LockEyes {
    LockEyes::On(Density::new(value).unwrap_or_else(|| panic!("{value} is a density")))
}

fn apply(paths: FeaturePaths, enabled: bool) -> (Result<(), String>, Arc<NoPrograms>) {
    let runner = Arc::new(NoPrograms::default());
    let executor = SystemFeatureExecutor::new(paths, runner.clone());
    let action = FeatureAction::SetLockEyes(enabled);
    assert!(!action.is_privileged(), "no Polkit dialog for a user file");
    match executor.execute(action) {
        FeatureOutcome::Applied { action: a, result } => {
            assert_eq!(a, action);
            (result, runner)
        }
        other => panic!("unexpected outcome {other:?}"),
    }
}

/// LEY5: the setting file is `lock-eyes.toml` next to `remote.toml`; no configuration
/// directory is `NoConfigDir`.
#[test]
fn test_ley5_path_next_to_remote_toml() {
    let (_d, soos) = config();
    assert_eq!(lock_eyes_path(&paths(&soos, false)), Some(soos.join(FILE)));
    let mut none = paths(&soos, false);
    none.remote_config = None;
    assert_eq!(lock_eyes_path(&none), None);
    assert_eq!(
        probe_lock_eyes(&none),
        LockEyes::Off(OffReason::NoConfigDir)
    );
}

/// LEY5: no file is off; a valid file is on at its density; an invalid or insecure file is
/// off with the fixed detail line; the probe never writes.
#[test]
fn test_ley5_probe_off_on_invalid() {
    let (_d, soos) = config();
    let p = paths(&soos, false);
    let file = soos.join(FILE);
    assert_eq!(probe_lock_eyes(&p), LockEyes::Off(OffReason::NotConfigured));
    assert!(!file.exists(), "the probe never writes");
    assert!(!switch_on(probe_lock_eyes(&p)));
    assert_eq!(row_detail(probe_lock_eyes(&p)), None);

    write(&file, "enabled = true\ndensity = 160\n", 0o600);
    assert_eq!(probe_lock_eyes(&p), on(160));
    assert!(switch_on(on(160)));
    assert_eq!(row_detail(on(160)), None);

    write(&file, "enabled = false\ndensity = 160\n", 0o644);
    assert_eq!(probe_lock_eyes(&p), LockEyes::Off(OffReason::Disabled));
    assert_eq!(row_detail(LockEyes::Off(OffReason::Disabled)), None);

    write(&file, "enabled = maybe\n", 0o600);
    assert_eq!(probe_lock_eyes(&p), LockEyes::Off(OffReason::Invalid));
    assert!(!switch_on(LockEyes::Off(OffReason::Invalid)));
    assert_eq!(
        row_detail(LockEyes::Off(OffReason::Invalid)),
        Some(INVALID_DETAIL)
    );

    write(&file, "enabled = true\n", 0o620);
    assert_eq!(probe_lock_eyes(&p), LockEyes::Off(OffReason::Insecure));
    assert!(!switch_on(LockEyes::Off(OffReason::Insecure)));
    assert_eq!(
        row_detail(LockEyes::Off(OffReason::Insecure)),
        Some(INVALID_DETAIL)
    );
    assert_eq!(
        fs::read(&file).unwrap(),
        b"enabled = true\n",
        "the probe never rewrites"
    );
    for reason in [OffReason::NotConfigured, OffReason::NoConfigDir] {
        assert!(!switch_on(LockEyes::Off(reason)));
        assert_eq!(row_detail(LockEyes::Off(reason)), None, "{reason:?}");
    }
}

/// LEY5: turning on keeps a valid existing density (else 124); no program runs; the file is
/// 0600.
#[test]
fn test_ley5_set_on_keeps_density() {
    let (_d, soos) = config();
    let file = soos.join(FILE);
    write(&file, "enabled = false\ndensity = 200\n", 0o600);
    let (result, runner) = apply(paths(&soos, false), true);
    assert_eq!(result, Ok(()));
    assert!(runner.0.lock().unwrap().is_empty(), "no program runs");
    assert_eq!(probe_lock_eyes(&paths(&soos, false)), on(200));
    assert_eq!(fs::metadata(&file).unwrap().mode() & 0o777, 0o600);

    write(&file, "garbage = = \n", 0o600);
    let (result, _) = apply(paths(&soos, false), true);
    assert_eq!(result, Ok(()));
    assert_eq!(
        probe_lock_eyes(&paths(&soos, false)),
        on(124),
        "an invalid file is rewritten at 124"
    );

    fs::remove_file(&file).unwrap();
    assert_eq!(set_lock_eyes(&paths(&soos, false), true), Ok(()));
    assert_eq!(probe_lock_eyes(&paths(&soos, false)), on(124));
}

/// LEY5: turning off writes `enabled = false` and keeps the density.
#[test]
fn test_ley5_set_off_writes_false() {
    let (_d, soos) = config();
    let file = soos.join(FILE);
    write(&file, "enabled = true\ndensity = 160\n", 0o600);
    let (result, runner) = apply(paths(&soos, false), false);
    assert_eq!(result, Ok(()));
    assert!(runner.0.lock().unwrap().is_empty());
    assert_eq!(
        probe_lock_eyes(&paths(&soos, false)),
        LockEyes::Off(OffReason::Disabled)
    );
    assert_eq!(
        soos_lock_eyes::parse_setting(&fs::read(&file).unwrap())
            .unwrap()
            .density
            .get(),
        160,
        "the density is kept"
    );
    let (result, _) = apply(paths(&soos, false), true);
    assert_eq!(result, Ok(()));
    assert_eq!(probe_lock_eyes(&paths(&soos, false)), on(160));
}

/// LEY5: as root the change is refused with the fixed text and nothing is written.
#[test]
fn test_ley5_root_refusal_fixed_text() {
    assert_eq!(
        ROOT_REFUSAL,
        "Run soos-gui as your own user to change the lock-screen eyes."
    );
    let (_d, soos) = config();
    let file = soos.join(FILE);
    let (result, runner) = apply(paths(&soos, true), true);
    assert_eq!(result, Err(ROOT_REFUSAL.to_string()));
    assert!(runner.0.lock().unwrap().is_empty());
    assert!(!file.exists(), "nothing is written as root");
    write(&file, "enabled = false\n", 0o600);
    assert_eq!(set_lock_eyes(&paths(&soos, true), true), Err(ROOT_REFUSAL));
    assert_eq!(fs::read(&file).unwrap(), b"enabled = false\n");
}

/// LEY5: the row strings are fixed English text; a failed write (held lock, insecure
/// directory, no configuration directory) shows [`WRITE_FAILED`], never a path or an OS error.
#[test]
fn test_ley5_ui_strings_fixed() {
    assert_eq!(ROW_TITLE, "Lock-screen eyes");
    assert_eq!(
        SUBTITLE,
        "Animated eyes on the quickshell lock screen. Off by default."
    );
    assert_eq!(
        INVALID_DETAIL,
        "The settings file is invalid; turning the eyes on rewrites it."
    );
    assert!(!WRITE_FAILED.is_empty());
    for text in [
        ROW_TITLE,
        SUBTITLE,
        INVALID_DETAIL,
        ROOT_REFUSAL,
        WRITE_FAILED,
    ] {
        assert!(text.is_ascii() && !text.contains('/'), "{text:?}");
    }

    // A held lock: the density is read under the lock, so nothing is written.
    let (_d, soos) = config();
    let file = soos.join(FILE);
    write(&file, "enabled = false\ndensity = 200\n", 0o600);
    let held = hold_lock(&file);
    let (result, _) = apply(paths(&soos, false), true);
    assert_eq!(result, Err(WRITE_FAILED.to_string()));
    assert_eq!(
        fs::read(&file).unwrap(),
        b"enabled = false\ndensity = 200\n"
    );
    drop(held);

    // A group-writable configuration directory.
    let (_d2, soos2) = config();
    fs::set_permissions(&soos2, fs::Permissions::from_mode(0o770)).unwrap();
    let (result, _) = apply(paths(&soos2, false), true);
    assert_eq!(result, Err(WRITE_FAILED.to_string()));
    assert!(!soos2.join(FILE).exists());

    // No configuration directory.
    let mut none = paths(&soos2, false);
    none.remote_config = None;
    assert_eq!(set_lock_eyes(&none, true), Err(WRITE_FAILED));
}

/// Holds `<file>.lock` the way a second writer would (an exclusive `flock`, released on drop).
fn hold_lock(file: &Path) -> nix::fcntl::Flock<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut name = file.as_os_str().to_os_string();
    name.push(".lock");
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(PathBuf::from(name))
        .unwrap();
    nix::fcntl::Flock::lock(lock, nix::fcntl::FlockArg::LockExclusiveNonblock)
        .map_err(|(_, e)| e)
        .unwrap()
}
