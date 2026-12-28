//! Contract (GitHub #920.6, matrix DUI142 to DUI145): the app writes the settings of the person
//! itself. The new file is checked before it takes the place of the old one, and a companion that
//! does not survive a change gets its previous file back, unless the change only closed something.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::panic_in_result_fn,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use soos_gui::feature_control::{
    FeatureAction, FeatureExecutor, FeatureOutcome, FeaturePaths, ProgramOutput, ProgramRunner,
    RestartCheck, SystemFeatureExecutor,
};
use soos_gui::own_settings::{Asked, Waiting, BETWEEN, CHANGED, NOT_ACCEPTED, NOT_CHECKED, REST};
use soos_gui::settings_state::AS_ROOT;
use soos_settings::Value;

/// The programs of a PC: `soos-remote check-config` and the units of the person.
struct Pc {
    config: PathBuf,
    /// What `check-config` prints, and its exit code.
    answer: Mutex<(&'static str, i32)>,
    running: Mutex<bool>,
    /// The companion stops when its file holds these words.
    dies_with: Mutex<Option<&'static str>>,
    /// The state of the unit cannot be read.
    silent: Mutex<bool>,
    /// Done while the file is checked.
    meanwhile: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// Every call, the reads of a state left out.
    calls: Mutex<Vec<String>>,
    /// The file that was checked.
    checked: Mutex<Vec<String>>,
}

impl Pc {
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    fn start(&self) {
        let text = fs::read_to_string(&self.config).unwrap();
        let dies = self.dies_with.lock().unwrap();
        *self.running.lock().unwrap() = !dies.is_some_and(|words| text.contains(words));
    }
}

impl ProgramRunner for Pc {
    fn run(
        &self,
        program: &str,
        args: &[String],
        deadline: Option<Duration>,
        _max: usize,
    ) -> Result<ProgramOutput, String> {
        assert!(deadline.is_some(), "nothing may wait for ever");
        let line = args.join(" ");
        let said = |text: &str, code| {
            Ok(ProgramOutput {
                success: code == 0,
                code: Some(code),
                stdout: text.as_bytes().to_vec(),
            })
        };
        if program.ends_with("/.local/bin/soos-remote") {
            let candidate = args[1].clone();
            assert_eq!([&*args[0], &*args[2]], ["--config", "check-config"]);
            let mode = fs::symlink_metadata(&candidate).unwrap().permissions();
            assert_eq!(mode.mode() & 0o777, 0o600);
            self.checked
                .lock()
                .unwrap()
                .push(fs::read_to_string(&candidate).unwrap());
            self.calls.lock().unwrap().push("check".to_owned());
            if let Some(does) = self.meanwhile.lock().unwrap().take() {
                does();
            }
            let (text, code) = *self.answer.lock().unwrap();
            return said(text, code);
        }
        assert!(program.ends_with("systemctl"), "{program}");
        if line.contains(" show ") {
            if *self.silent.lock().unwrap() {
                return Err("no answer".to_owned());
            }
            let state = match *self.running.lock().unwrap() {
                true => "ActiveState=active\nSubState=running\n",
                false => "ActiveState=failed\nSubState=failed\n",
            };
            return said(state, 0);
        }
        self.calls.lock().unwrap().push(line.clone());
        let was = *self.running.lock().unwrap();
        if line.ends_with("soos-remote.service") && (was || !line.contains("try-restart")) {
            self.start();
        }
        said("", 0)
    }
}

const ACCEPTED: (&str, i32) = ("soos-remote-config: accepted\n", 0);
const REFUSED: (&str, i32) = ("soos-remote-config: refused\n", 78);
const RESTART: &str = "--user try-restart soos-remote.service";
const START_AGAIN: &str = "--user restart soos-remote.service";
const TEXT: &str = "# mine\nallow_unlock = true\npassword_alerts = true\n\n[android]\na = 1\n";

struct Home {
    _dir: tempfile::TempDir,
    pc: Arc<Pc>,
    paths: FeaturePaths,
    app: SystemFeatureExecutor,
}

fn home(text: &str) -> Home {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("soos");
    fs::create_dir(&folder).unwrap();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
    let config = folder.join("remote.toml");
    fs::write(&config, text).unwrap();
    fs::set_permissions(&config, fs::Permissions::from_mode(0o600)).unwrap();
    let paths = FeaturePaths {
        etc_dir: dir.path().join("etc"),
        network_lock_rule: dir.path().join("rule"),
        network_lock_rfkill: dir.path().join("rfkill"),
        daemon_config: dir.path().join("daemon.toml"),
        remote_config: Some(config.clone()),
        running_as_root: false,
        uid: nix::unistd::getuid().as_raw(),
    };
    let pc = Arc::new(Pc {
        config,
        answer: Mutex::new(ACCEPTED),
        running: Mutex::new(true),
        dies_with: Mutex::new(None),
        silent: Mutex::new(false),
        meanwhile: Mutex::new(None),
        calls: Mutex::default(),
        checked: Mutex::default(),
    });
    Home {
        _dir: dir,
        app: executor(&paths, &pc),
        pc,
        paths,
    }
}

fn executor(paths: &FeaturePaths, pc: &Arc<Pc>) -> SystemFeatureExecutor {
    let check = RestartCheck {
        polls: 2,
        interval: Duration::ZERO,
        call_timeout: Duration::from_millis(400),
    };
    SystemFeatureExecutor::new(paths.clone(), Arc::clone(pc) as Arc<dyn ProgramRunner>)
        .with_restart_check(check)
}

impl Home {
    fn save(&self, asked: &[Asked]) -> Result<(), String> {
        match self.app.execute(FeatureAction::SaveOwn(asked.to_vec())) {
            FeatureOutcome::Applied { result, .. } => result,
            other => panic!("{other:?}"),
        }
    }

    fn text(&self) -> String {
        fs::read_to_string(&self.pc.config).unwrap()
    }

    /// The files of the folder, the lock files left out.
    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.pc.config.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| !name.ends_with(".lock"))
            .collect();
        names.sort();
        names
    }
}

fn ask(name: &'static str, from: bool, to: bool) -> Asked {
    Asked {
        name,
        from: Some(Value::Switch(from)),
        to: Value::Switch(to),
    }
}

fn ring() -> Asked {
    ask("remote.ring", false, true)
}

fn lights_off() -> Asked {
    Asked {
        name: "lights.keyboard_backlight.mode",
        from: Some(Value::Word("auto")),
        to: Value::Word("off"),
    }
}

/// DUI142: the file is checked before it takes the place of the old one, then the companion
/// restarts once; nothing else stays in the folder.
#[test]
fn test_dui142_a_change_is_checked_then_written_then_the_companion_restarts() {
    let home = home(TEXT);
    let new = TEXT.replace(
        "password_alerts = true\n",
        "password_alerts = true\nring = true\n",
    );
    home.save(&[ring()]).unwrap();
    assert_eq!(home.text(), new);
    assert_eq!(*home.pc.checked.lock().unwrap(), [new]);
    assert_eq!(home.pc.calls(), ["check", RESTART]);
    assert_eq!(home.files(), ["remote.toml"]);
    let mode = fs::metadata(&home.pc.config).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

/// DUI142: a file that the companion refuses, or that an older one cannot check, changes nothing.
#[test]
fn test_dui142_without_a_yes_nothing_changes() {
    for (answer, why) in [
        (REFUSED, NOT_ACCEPTED),
        (("", 78), NOT_CHECKED),
        (("", 0), NOT_CHECKED),
        (("soos-remote-config: accepted\n", 1), NOT_CHECKED),
        (("Usage: soos-remote-config: accepted\n", 0), NOT_CHECKED),
    ] {
        let home = home(TEXT);
        *home.pc.answer.lock().unwrap() = answer;
        assert_eq!(home.save(&[ring()]), Err(why.to_owned()), "{answer:?}");
        assert_eq!(home.text(), TEXT);
        assert_eq!(home.pc.calls(), ["check"], "no restart");
        assert_eq!(home.files(), ["remote.toml"]);
    }
}

/// DUI142: when the file no longer holds what the page showed, or changes while it is checked,
/// nothing of the batch is written.
#[test]
fn test_dui142_a_file_that_moved_is_left_alone() {
    let home_a = home(TEXT);
    let stale = ask("remote.allow_unlock", false, true);
    assert_eq!(home_a.save(&[ring(), stale]), Err(CHANGED.to_owned()));
    assert_eq!(home_a.text(), TEXT);
    assert!(home_a.pc.calls().is_empty());

    let home_b = home(TEXT);
    let config = home_b.pc.config.clone();
    let other = format!("poll_interval_ms = 500\n{TEXT}");
    let text = other.clone();
    *home_b.pc.meanwhile.lock().unwrap() = Some(Box::new(move || {
        fs::write(&config, text).unwrap();
    }));
    assert_eq!(home_b.save(&[ring()]), Err(CHANGED.to_owned()));
    assert_eq!(home_b.text(), other);
    assert_eq!(home_b.files(), ["remote.toml"]);
    assert_eq!(home_b.pc.calls(), ["check"]);
}

/// DUI143: root, a link, a file or a folder that others can write, a text that is not TOML: no
/// program runs and nothing is written.
#[test]
fn test_dui143_what_is_never_written() {
    let mut root = home(TEXT);
    root.paths.running_as_root = true;
    root.app = executor(&root.paths, &root.pc);
    for change in [ring(), lights_off()] {
        // The exact words: the start of `soos-remote` refuses root too, the lights do not.
        assert_eq!(root.save(&[change]), Err(AS_ROOT.to_owned()));
    }
    assert!(root.pc.calls().is_empty());
    assert_eq!(root.text(), TEXT);
    assert_eq!(root.files(), ["remote.toml"]);

    let link = home(TEXT);
    let target = link.pc.config.with_file_name("real.toml");
    fs::rename(&link.pc.config, &target).unwrap();
    symlink(&target, &link.pc.config).unwrap();
    link.save(&[ring()]).unwrap_err();
    assert_eq!(fs::read_to_string(&target).unwrap(), TEXT);

    for (what, mode) in [("remote.toml", 0o620), ("", 0o770)] {
        let home = home(TEXT);
        let folder = home.pc.config.parent().unwrap();
        let place = if what.is_empty() {
            folder.to_owned()
        } else {
            folder.join(what)
        };
        fs::set_permissions(place, fs::Permissions::from_mode(mode)).unwrap();
        home.save(&[ring()]).unwrap_err();
        assert_eq!(home.text(), TEXT, "{what}");
        assert!(home.pc.calls().is_empty(), "{what}");
    }

    for text in ["ring = ", "ring = \"yes\"\n"] {
        let home = home(text);
        home.save(&[Asked {
            from: None,
            ..ring()
        }])
        .unwrap_err();
        assert_eq!(home.text(), text);
        assert!(home.pc.calls().is_empty());
    }
}

/// DUI143: a file that is only too large is not said to be someone else's.
#[test]
fn test_dui143_the_reason_is_the_right_one() {
    let home = home(TEXT);
    fs::write(&home.pc.config, "#".repeat(17_000)).unwrap();
    let why = home.save(&[ring()]).unwrap_err();
    assert!(why.contains("too large"), "{why}");
    assert!(home.pc.calls().is_empty());
}

/// DUI143: a link at the place of the candidate file is replaced, never followed.
#[test]
fn test_dui143_the_candidate_is_never_a_link() {
    let home = home(TEXT);
    let victim = home.pc.config.with_file_name("victim");
    fs::write(&victim, "mine").unwrap();
    symlink(
        &victim,
        home.pc.config.with_file_name("remote.toml.bak-app"),
    )
    .unwrap();
    let _ = home.save(&[ring()]);
    assert_eq!(fs::read_to_string(&victim).unwrap(), "mine");
}

/// DUI143: a refusal never repeats what the file holds.
#[test]
fn test_dui143_a_message_never_repeats_the_file() {
    let secret = "owner@example.com";
    for text in [
        format!("allowed_logins = [\"{secret}\"\n"),
        format!("allowed_logins = [\"{secret}\"]\nring = \"{secret}\"\n"),
    ] {
        let said = home(&text)
            .save(&[Asked {
                from: None,
                ..ring()
            }])
            .unwrap_err();
        assert!(!said.contains(secret), "{said}");
    }
}

/// DUI144: the companion stops after a change that opens something: its previous file is put
/// back, byte for byte, and it starts again.
#[test]
fn test_dui144_a_companion_that_stops_gets_its_file_back() {
    let home = home(TEXT);
    *home.pc.dies_with.lock().unwrap() = Some("ring = true");
    let said = home.save(&[ring()]).unwrap_err();
    assert!(said.contains("put back"), "{said}");
    assert_eq!(home.text(), TEXT);
    assert_eq!(home.pc.calls(), ["check", RESTART, START_AGAIN]);
    assert!(*home.pc.running.lock().unwrap());
    assert_eq!(home.files(), ["remote.toml"]);
}

/// DUI144: it stops after a change that only closes something: the new file stays, since the old
/// one would open it again.
#[test]
fn test_dui144_what_was_closed_stays_closed() {
    let home = home(TEXT);
    *home.pc.dies_with.lock().unwrap() = Some("allow_unlock = false");
    let said = home
        .save(&[ask("remote.allow_unlock", true, false)])
        .unwrap_err();
    assert!(said.starts_with("Saved, but"), "{said}");
    assert!(home.text().contains("allow_unlock = false"));
    assert_eq!(home.pc.calls(), ["check", RESTART]);

    // Together with something that opens, the previous file is put back.
    let home = self::home(TEXT);
    *home.pc.dies_with.lock().unwrap() = Some("allow_unlock = false");
    let opens = ask("remote.push_notifications", false, true);
    let said = home
        .save(&[ask("remote.allow_unlock", true, false), opens])
        .unwrap_err();
    assert!(said.contains("put back"), "{said}");
    assert_eq!(home.text(), TEXT);
}

/// DUI144: a file that another program wrote since is not overwritten by the previous one.
#[test]
fn test_dui144_another_file_is_not_put_back_over() {
    struct Writes(Arc<Pc>);
    impl ProgramRunner for Writes {
        fn run(
            &self,
            program: &str,
            args: &[String],
            deadline: Option<Duration>,
            max: usize,
        ) -> Result<ProgramOutput, String> {
            let out = self.0.run(program, args, deadline, max);
            if args.iter().any(|arg| arg == "try-restart") {
                fs::write(&self.0.config, "# theirs\n").unwrap();
            }
            out
        }
    }
    let home = home(TEXT);
    *home.pc.dies_with.lock().unwrap() = Some("ring = true");
    let check = RestartCheck {
        interval: Duration::ZERO,
        ..RestartCheck::DEFAULT
    };
    let runner = Arc::new(Writes(Arc::clone(&home.pc)));
    let app = SystemFeatureExecutor::new(home.paths.clone(), runner).with_restart_check(check);
    let outcome = app.execute(FeatureAction::SaveOwn(vec![ring()]));
    assert!(matches!(
        outcome,
        FeatureOutcome::Applied { result: Err(_), .. }
    ));
    assert_eq!(home.text(), "# theirs\n");
}

/// DUI144: a restart that cannot be confirmed is not a failure: the file stays.
#[test]
fn test_dui144_not_confirmed_is_not_stopped() {
    let home = home(TEXT);
    *home.pc.silent.lock().unwrap() = true;
    let said = home.save(&[ring()]).unwrap_err();
    assert!(said.contains("not confirmed"), "{said}");
    assert!(home.text().contains("ring = true"));
    assert_eq!(home.pc.calls(), ["check", RESTART]);
}

/// DUI144: a companion that did not run is not started.
#[test]
fn test_dui144_a_stopped_companion_stays_stopped() {
    let home = home(TEXT);
    *home.pc.running.lock().unwrap() = false;
    home.save(&[ring()]).unwrap();
    assert!(home.text().contains("ring = true"));
    assert!(!*home.pc.running.lock().unwrap());
    assert!(!home.pc.calls().contains(&START_AGAIN.to_owned()));
}

/// DUI142: the lights have their own file, which can be missing, and their own service.
#[test]
fn test_dui142_the_lights_have_their_own_file() {
    let home = home(TEXT);
    home.save(&[lights_off()]).unwrap();
    let lights = home.pc.config.with_file_name("lights.toml");
    assert_eq!(
        fs::read_to_string(lights).unwrap(),
        "[keyboard_backlight]\nmode = \"off\"\n"
    );
    assert_eq!(home.text(), TEXT);
    assert_eq!(home.pc.calls(), ["--user try-restart soos-lights.service"]);
}

/// DUI145: changes made close together are one write, a value that comes back is no change, and
/// two writes keep their distance.
#[test]
fn test_dui145_close_changes_are_written_together() {
    let start = Instant::now();
    let after = |ms| start + Duration::from_millis(ms);
    let rest = u64::try_from(REST.as_millis()).unwrap();
    let between = u64::try_from(BETWEEN.as_millis()).unwrap();
    assert!(between * 4 >= 10_000, "systemd allows 5 starts in 10 s");
    let fps = |from, to| Asked {
        name: "remote.camera_fps",
        from: Some(Value::Number(from)),
        to: Value::Number(to),
    };

    let mut waiting = Waiting::default();
    assert_eq!(waiting.due(start), None);
    waiting.ask([fps(5, 6)], start);
    waiting.ask([ring()], after(100));
    // The page still shows what was read: the first value stays the one to compare with.
    waiting.ask([fps(5, 7)], after(200));
    assert_eq!(
        waiting.on_its_way("remote.camera_fps"),
        Some(&Value::Number(7))
    );
    assert_eq!(
        waiting.take(after(200 + rest - 1)),
        None,
        "still being changed"
    );
    assert_eq!(waiting.due(after(200)), Some(REST));
    assert_eq!(
        waiting.take(after(200 + rest)),
        Some(vec![fps(5, 7), ring()])
    );
    // It shows until the page has read the file again.
    assert_eq!(
        waiting.on_its_way("remote.ring"),
        Some(&Value::Switch(true))
    );
    assert_eq!(waiting.take(after(300 + rest)), None, "one at a time");

    let done = 2_000;
    waiting.written(after(done));
    waiting.ask([ask("remote.allow_lock", true, false)], after(done));
    assert_eq!(waiting.take(after(done + between - 1)), None);
    waiting.read_again();
    assert_eq!(waiting.on_its_way("remote.ring"), None);
    assert_eq!(
        waiting.take(after(done + between - 1)),
        None,
        "far enough from the last one"
    );
    let last = [ask("remote.allow_lock", true, false)];
    assert_eq!(waiting.take(after(done + between)), Some(last.to_vec()));

    let mut waiting = Waiting::default();
    waiting.ask([fps(5, 6)], start);
    waiting.ask([fps(5, 5)], after(10));
    assert!(waiting.is_empty(), "back where it was");
}

/// DUI145: one file at a time.
#[test]
fn test_dui145_two_files_are_two_writes() {
    let start = Instant::now();
    let mode = Asked {
        name: "lights.keyboard_backlight.mode",
        from: None,
        to: Value::Word("on"),
    };
    let mut waiting = Waiting::default();
    waiting.ask([ring(), mode.clone()], start);
    assert_eq!(waiting.take(start + REST), Some(vec![ring()]));
    waiting.written(start + REST);
    waiting.read_again();
    assert_eq!(waiting.take(start + REST + BETWEEN), Some(vec![mode]));
}
