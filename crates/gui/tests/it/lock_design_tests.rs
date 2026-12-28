//! The design of the GNOME lock screen in Settings, Lock screen (GitHub #924 part 3; matrix LKD13):
//! the row shows the choice of the person and changes it at once, through the owner-checked file of
//! `soos-lock-eyes`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite utilizes direct assertions and unwrap"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use soos_gui::feature_control::{
    probe_snapshot, FeatureAction, FeatureExecutor, FeatureOutcome, FeaturePaths, ProgramOutput,
    ProgramRunner, SystemFeatureExecutor,
};
use soos_gui::lock_eyes_switch::{probe_design, set_lock_design, DESIGN_NOT_SAVED};
use soos_gui::settings_state::{done, read, Acts, Says, Turn, AS_ROOT};
use soos_lock_eyes::design::Design;
use soos_settings::{Entry, Fact, Value};

use crate::common::reading::reading;

fn row() -> &'static Entry {
    soos_settings::entry("lock-screen.design").unwrap()
}

fn paths(soos: &Path, running_as_root: bool) -> FeaturePaths {
    FeaturePaths {
        etc_dir: soos.join("etc"),
        network_lock_rule: soos.join("rule"),
        network_lock_rfkill: soos.join("rfkill"),
        daemon_config: soos.join("daemon.toml"),
        remote_config: Some(soos.join("remote.toml")),
        running_as_root,
        uid: nix::unistd::getuid().as_raw(),
    }
}

/// LKD13: the choices of the row are the words of the file, in the same order.
#[test]
fn test_lkd13_the_row_offers_every_design() {
    let words: Vec<Value> = Design::ALL.iter().map(|d| Value::Word(d.word())).collect();
    let offered: Vec<Value> = row().choices().iter().map(|c| c.value.clone()).collect();
    assert_eq!(offered, words);
    assert_eq!(
        row().default,
        Some(&Value::Word(Design::default().word())),
        "the page and the extension have the same default"
    );
}

/// LKD13: the row shows the design in use, and a choice is one action.
#[test]
fn test_lkd13_the_row_shows_and_changes_the_design() {
    let mut pc = reading("", "");
    for (index, design) in Design::ALL.into_iter().enumerate() {
        pc.known
            .values
            .insert(row().name, Value::Word(design.word()));
        let shown = pc.row(row());
        assert_eq!(shown.says, Says::Nothing);
        assert_eq!(
            shown.acts,
            Acts::Choice {
                chosen: Some(index)
            }
        );
        let action = FeatureAction::SetLockDesign(design);
        assert_eq!(pc.choose(row(), index), Turn::Do(action.clone()));
        assert!(!action.is_privileged());
        let title = row().choices().get(index).unwrap().title;
        assert_eq!(done(action), format!("Lock screen design is {title}"));
    }
    // With a file that was refused no choice is marked, so that every one can be clicked.
    pc.design_refused = true;
    let refused = row().note("not valid").unwrap().to_owned();
    assert_eq!(pc.row(row()).says, Says::Note(refused));
    assert_eq!(pc.row(row()).acts, Acts::Choice { chosen: None });
}

/// Every unit is unknown: this suite reads files only.
struct NoUnits;

impl ProgramRunner for NoUnits {
    fn run(
        &self,
        _: &str,
        _: &[String],
        _: Option<Duration>,
        _: usize,
    ) -> Result<ProgramOutput, String> {
        Err("not here".to_owned())
    }
}

/// LKD13: from the click to the page: the worker of the app writes the file, and the next reading of
/// the page has it.
#[test]
fn test_lkd13_the_worker_writes_what_the_page_reads() {
    if nix::unistd::getuid().is_root() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    fs::set_permissions(home.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let soos = home.path().join("soos");
    let paths = paths(&soos, false);
    let page = || {
        let features = probe_snapshot(&paths, &NoUnits);
        let read = read(&paths, home.path(), features, &NoUnits);
        (read.known.value(row().name), read.design_refused)
    };
    assert_eq!(page(), (Some(Value::Word("banner")), false));
    let executor = SystemFeatureExecutor::new(paths.clone(), Arc::new(NoUnits));
    for design in Design::ALL {
        match executor.execute(FeatureAction::SetLockDesign(design)) {
            FeatureOutcome::Applied { result, .. } => assert_eq!(result, Ok(())),
            other => panic!("unexpected outcome {other:?}"),
        }
        assert_eq!(page(), (Some(Value::Word(design.word())), false));
    }
    fs::write(soos.join("lock-screen.toml"), "design = \"none\"\n").unwrap();
    assert_eq!(page(), (Some(Value::Word("banner")), true));
}

/// LKD13: the choice is open on every desktop, also while Scan status is off, which stops GNOME and KDE
/// only; an app that runs as root offers nothing.
#[test]
fn test_lkd13_the_choice_is_open_on_every_desktop() {
    let mut pc = reading("", "");
    pc.known.facts.insert(Fact::CardOnLockScreen, false);
    let chosen = pc.row(row()).acts;
    assert!(matches!(chosen, Acts::Choice { chosen: Some(_) }));

    let mut pc = reading("", "");
    let on = Value::Switch(false);
    pc.known.values.insert("flag.lockwidget.disable", on);
    assert_eq!(pc.row(row()).acts, chosen);

    let mut pc = reading("", "");
    pc.features.running_as_root = true;
    assert_eq!(pc.row(row()).acts, Acts::Nothing);
    assert_eq!(pc.choose(row(), 0), Turn::No(AS_ROOT));
}

/// LKD13: the choice goes to `lock-screen.toml` beside `remote.toml`, 0600, and is read back; a
/// file that was refused is written again; an app without a configuration folder says it failed.
#[test]
fn test_lkd13_the_choice_is_kept_in_the_file_of_the_person() {
    if nix::unistd::getuid().is_root() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    fs::set_permissions(home.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let soos = home.path().join("soos");
    let file = soos.join("lock-screen.toml");
    assert_eq!(probe_design(&paths(&soos, false)), (Design::Banner, false));
    for design in Design::ALL {
        assert_eq!(set_lock_design(&paths(&soos, false), design), Ok(()));
        assert_eq!(probe_design(&paths(&soos, false)), (design, false));
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    fs::write(&file, "design = 3\n").unwrap();
    assert_eq!(probe_design(&paths(&soos, false)), (Design::Banner, true));
    assert_eq!(set_lock_design(&paths(&soos, false), Design::Eyes), Ok(()));
    assert_eq!(probe_design(&paths(&soos, false)), (Design::Eyes, false));

    let nowhere = FeaturePaths {
        remote_config: None,
        ..paths(&soos, false)
    };
    assert_eq!(
        set_lock_design(&nowhere, Design::Off),
        Err(DESIGN_NOT_SAVED)
    );
    assert_eq!(
        set_lock_design(&paths(&soos, true), Design::Off),
        Err(AS_ROOT)
    );
    assert_eq!(probe_design(&paths(&soos, false)), (Design::Eyes, false));
}
