//! What the Settings page knows and offers (matrix DUI60 to DUI63): what was read is said, what was
//! not is unknown, nothing is offered that the app does not do.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::panic_in_result_fn,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::Path;
use std::time::Duration;

use soos_gui::feature_control::{
    probe_snapshot, FeatureAction, FeaturePaths, ProgramOutput, ProgramRunner, SystemFlag,
};
use soos_gui::onboarding::{RemoteConfigState, UnitState};
use soos_gui::own_settings::Asked;
use soos_gui::preferences::{preferences_path, Preferences, PreferencesStore};
use soos_gui::settings_state::{on_page, read, Acts, Reading, Row, Says, Turn, AS_ROOT};
use soos_settings::{entries, entry, Control, Entry, Fact, Kind, State, Store, Value};

/// Units of the person, by what `systemctl show` answers.
struct Units {
    remote: &'static str,
    lights: &'static str,
}

const RUNS: &str = "LoadState=loaded\nActiveState=active\n";
const STOPPED: &str = "LoadState=loaded\nActiveState=inactive\n";
const ABSENT: &str = "LoadState=not-found\nActiveState=inactive\n";

impl ProgramRunner for Units {
    fn run(
        &self,
        program: &str,
        args: &[String],
        deadline: Option<Duration>,
        _max_stdout: usize,
    ) -> Result<ProgramOutput, String> {
        assert!(deadline.is_some(), "a reading always ends");
        if program.ends_with("/.local/bin/soos-remote") {
            // This companion does not answer.
            assert_eq!(self.remote, RUNS);
            assert_eq!(args.last().unwrap(), "list");
            return Err("no answer".to_owned());
        }
        assert_eq!(program, "/usr/bin/systemctl");
        assert!(args.starts_with(&["--user".to_owned(), "show".to_owned()]));
        let text = match args.last().unwrap().as_str() {
            "soos-remote.service" => self.remote,
            "soos-lights.service" => self.lights,
            other => panic!("{other} is not read"),
        };
        Ok(ProgramOutput {
            success: true,
            code: Some(0),
            stdout: text.as_bytes().to_vec(),
        })
    }
}

/// A PC in a folder.
struct Pc {
    dir: tempfile::TempDir,
    paths: FeaturePaths,
    units: Units,
}

impl Pc {
    /// Everything installed, nothing changed.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for folder in ["etc/soos", "home/soos", "run/NetworkManager", "etc/pam.d"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        let paths = FeaturePaths {
            etc_dir: root.join("etc/soos"),
            network_lock_rule: root.join("network.rules"),
            network_lock_rfkill: root.join("rfkill.rules"),
            daemon_config: root.join("etc/soos/daemon.toml"),
            remote_config: Some(root.join("home/soos/remote.toml")),
            running_as_root: false,
            uid: nix::unistd::getuid().as_raw(),
        };
        let pc = Self {
            dir,
            paths,
            units: Units {
                remote: RUNS,
                lights: STOPPED,
            },
        };
        pc.write("home/soos/remote.toml", "rp_id = \"pc.example\"\n");
        pc
    }

    fn write(&self, file: &str, text: &str) {
        std::fs::write(self.dir.path().join(file), text).unwrap();
    }

    fn read(&self) -> Reading {
        let features = probe_snapshot(&self.paths, &self.units);
        let mut reading = read(&self.paths, self.dir.path(), features, &self.units);
        reading.known.facts.insert(Fact::ServiceRuns, true);
        reading
    }
}

fn row(name: &str) -> &'static Entry {
    entry(name).unwrap()
}

fn switch(on: bool) -> Acts {
    Acts::Switch { on, open: true }
}

/// DUI60: every value comes from the file or the unit that holds it, and a file that is not there
/// gives the defaults of its owner.
#[test]
fn test_dui60_the_values_are_those_of_the_files() {
    let pc = Pc::new();
    let known = pc.read().known;
    assert_eq!(known.on("flag.disabled"), Some(true));
    assert_eq!(known.on("rule.network-lock"), Some(false));
    assert_eq!(known.on("remote.allow_lock"), Some(true));
    assert_eq!(known.on("unit.soos-remote"), Some(true));
    assert_eq!(known.on("unit.soos-lights"), Some(false));
    assert_eq!(
        known.value("pipeline.thresholds.match_threshold"),
        Some(Value::Number(50))
    );
    // Only an administrator can read the choice of an account.
    assert_eq!(known.value("arrival"), None);

    pc.write(
        "etc/soos/daemon.toml",
        "[presence]\nscan_interval_ms = 5000\n",
    );
    pc.write("etc/soos/disabled", "");
    pc.write("etc/soos/lockwidget.disable", "");
    pc.write("home/soos/remote.toml", "rp_id = \"x\"\nring = true\n");
    pc.write(
        "home/soos/lights.toml",
        "[keyboard_backlight]\nmode = \"off\"\n",
    );
    pc.write(
        "home/soos/lock-eyes.toml",
        "enabled = true\ndensity = 160\n",
    );
    let lock_eyes = pc.dir.path().join("home/soos/lock-eyes.toml");
    std::fs::set_permissions(lock_eyes, PermissionsExt::from_mode(0o600)).unwrap();
    let known = pc.read().known;
    assert_eq!(
        known.value("presence.scan_interval_ms"),
        Some(Value::Number(5000))
    );
    assert_eq!(known.on("flag.disabled"), Some(false));
    assert_eq!(known.on("flag.lockwidget.disable"), Some(false));
    assert_eq!(known.on("remote.ring"), Some(true));
    assert_eq!(
        known.value("lights.keyboard_backlight.mode"),
        Some(Value::Word("off"))
    );
    assert_eq!(known.on("lock-eyes.enabled"), Some(true));
    assert_eq!(known.value("lock-eyes.density"), Some(Value::Number(160)));
}

/// DUI60: a file that cannot be read or understood gives no value, and its rows say so.
#[test]
fn test_dui60_what_cannot_be_read_is_not_a_default() {
    let threshold = row("pipeline.thresholds.match_threshold");
    let pc = Pc::new();
    pc.write("etc/soos/daemon.toml", "this is not TOML =");
    assert_eq!(
        pc.read().row(threshold).says,
        Says::Note("Unknown".to_owned())
    );

    pc.write("etc/soos/daemon.toml", "");
    std::fs::set_permissions(&pc.paths.daemon_config, PermissionsExt::from_mode(0o000)).unwrap();
    if std::fs::read(&pc.paths.daemon_config).is_err() {
        let reading = pc.read();
        assert!(reading.protected);
        assert_eq!(
            reading.row(threshold).says,
            Says::Note("Protected".to_owned())
        );
    }

    pc.write("home/soos/remote.toml", "= broken");
    let ring = pc.read().row(row("remote.ring"));
    assert_eq!(ring.says, Says::Note("Unknown".to_owned()));
}

/// DUI60 (GitHub #549): while the companion may still run with the previous file, no key of it is
/// said to be on or off.
#[test]
fn test_dui60_a_restart_that_is_not_confirmed_leaves_the_keys_unknown() {
    let pc = Pc::new();
    pc.write(
        "home/soos/remote.toml",
        "rp_id = \"x\"\nallow_unlock = true\n",
    );
    let mut features = probe_snapshot(&pc.paths, &pc.units);
    let RemoteConfigState::Keys(keys) = features.remote_config else {
        panic!("the keys were read");
    };
    features.remote_config = RemoteConfigState::Unconfirmed(keys);
    let reading = read(&pc.paths, pc.dir.path(), features, &pc.units);
    let unlock = reading.row(row("remote.allow_unlock"));
    assert_eq!(unlock.says, Says::Note("Unknown".to_owned()));
    // The way out stays: turning it off again tries the restart again.
    assert_eq!(
        unlock.acts,
        Acts::Buttons {
            off: true,
            on: false
        }
    );
}

/// DUI61: the row of the GNOME login screen is there with GDM only, and says when its login file
/// does not call soos, itself or through a file that it includes.
#[test]
fn test_dui61_gnome() {
    let gdm = row("flag.gdm.disable");
    let pc = Pc::new();
    assert!(!on_page(&pc.read().known, gdm));
    let system = pc.dir.path().join("etc/systemd/system");
    std::fs::create_dir_all(&system).unwrap();
    symlink(
        "/usr/lib/systemd/system/gdm.service",
        system.join("display-manager.service"),
    )
    .unwrap();
    pc.write(
        "etc/pam.d/gdm-password",
        "# auth sufficient pam_soos.so\nauth required pam_env.so\n@include common-auth\n",
    );
    pc.write("etc/pam.d/common-auth", "auth required pam_unix.so\n");
    let reading = pc.read();
    assert!(on_page(&reading.known, gdm));
    assert_eq!(
        reading.row(gdm).says,
        Says::Note("On, not set up".to_owned())
    );
    assert!(reading.row(gdm).commands, "how to set it up");

    pc.write(
        "etc/pam.d/common-auth",
        "auth [success=1 default=ignore] pam_soos.so\n",
    );
    let set_up = pc.read();
    assert_eq!(set_up.known.facts.get(&Fact::GdmCallsSoos), Some(&true));
    // The switch says it (migrated, GitHub #920.6).
    assert_eq!(set_up.row(gdm).says, Says::Nothing);
    assert_eq!(set_up.row(gdm).acts, switch(true));

    // A file that includes itself never holds the reading.
    pc.write("etc/pam.d/common-auth", "auth include common-auth\n");
    assert_eq!(pc.read().known.facts.get(&Fact::GdmCallsSoos), None);
}

/// DUI62: each change that the app can make is the one that it made before, by the same way.
#[test]
fn test_dui62_a_switch_does_what_the_app_does_today() {
    let pc = Pc::new();
    pc.write(
        "home/soos/remote.toml",
        "rp_id = \"x\"\nallow_unlock = true\npassword_alerts = true\npush_notifications = true\n\
         ring = true\nintruder_alarm = true\n",
    );
    let reading = pc.read();
    let flag = |flag, present| FeatureAction::SetSystemFlag { flag, present };
    let does = [
        ("flag.disabled", false, flag(SystemFlag::Global, true)),
        ("flag.disabled", true, flag(SystemFlag::Global, false)),
        ("arrival", false, flag(SystemFlag::Presence, true)),
        (
            "rule.network-lock",
            true,
            FeatureAction::SetNetworkLock { installed: true },
        ),
        (
            "unit.soos-remote",
            false,
            FeatureAction::SetCompanion { enabled: false },
        ),
        ("unit.soos-lights", true, FeatureAction::SetLights(true)),
        ("alarm.armed", true, FeatureAction::SetIntruderAlarm(true)),
        ("lock-eyes.enabled", true, FeatureAction::SetLockEyes(true)),
    ];
    for (name, on, action) in does {
        assert_eq!(reading.turn(row(name), on), Turn::Do(action), "{name}");
    }
    for (name, on) in [
        ("flag.disabled", true),
        ("unit.soos-remote", true),
        ("remote.allow_unlock", true),
        ("rule.network-lock", false),
        ("alarm.armed", false),
        ("lock-eyes.enabled", false),
    ] {
        assert_eq!(reading.row(row(name)).acts, switch(on), "{name}");
    }
    // Every setting has its control (migrated, GitHub #920.6), but these: the threshold of the alarm
    // is chosen on the phone, a list of one camera is no choice, and the notice of the lock screen is
    // question E of the issue.
    let without = [
        "alarm.threshold",
        "pipeline.camera_device",
        "flag.lockwidget.disable",
    ];
    let page = entries().filter(|entry| entry.store != Store::Preferences);
    for entry in page {
        if matches!(reading.known.state(entry), State::Closed { .. }) {
            continue;
        }
        let has = reading.row(entry).acts != Acts::Nothing;
        let value = entry.default.is_some() || !matches!(entry.control, Control::None);
        let known = entry.name == "latch.lost-mode" || value;
        assert_eq!(
            has,
            known && !without.contains(&entry.name),
            "{}",
            entry.name
        );
    }
}

/// DUI146 (migrated from `test_dui62_what_opens_the_pc_to_the_phone_is_a_command`, GitHub #920.6):
/// the app writes a setting of the phone itself, both ways, and asks before the one that opens
/// this PC more. The public address first needs Tailscale, whose commands the person runs.
#[test]
fn test_dui146_the_phone_settings_are_written_by_the_app() {
    let pc = Pc::new();
    let text = "rp_id = \"x\"\npassword_alerts = true\nallow_lock = false\n";
    pc.write("home/soos/remote.toml", text);
    let reading = pc.read();
    let on = Value::Switch(true);
    for name in ["remote.allow_unlock", "remote.push_notifications"] {
        assert_eq!(
            reading.turn(row(name), true),
            Turn::Own(on.clone()),
            "{name}"
        );
        let asked = Asked {
            name: row(name).name,
            from: Some(Value::Switch(false)),
            to: on.clone(),
        };
        assert_eq!(reading.asked(row(name), &on), [asked]);
    }
    assert!(reading.question(row("remote.allow_unlock"), true).is_some());
    assert!(reading
        .question(row("remote.allow_unlock"), false)
        .is_none());

    let funnel = row("remote.allow_funnel");
    let Turn::Show(sheet) = reading.turn(funnel, true) else {
        panic!("Tailscale comes first");
    };
    assert_eq!(sheet.then, Some("remote.allow_funnel"));
    let lines: String = sheet.steps.iter().map(|(_, run)| run.as_str()).collect();
    assert!(lines.contains("tailscale"), "{lines}");
    assert!(!lines.contains("soos-remote.service"), "{lines}");
    assert!(!sheet.title.is_empty() && !sheet.text.is_empty());
}

/// DUI146: a value that the page does not offer, or whose need is not met, is not asked.
#[test]
fn test_dui146_what_is_not_offered_is_not_written() {
    let reading = Pc::new().read();
    for (name, to) in [
        // The alerts need the wrong passwords first.
        ("remote.push_notifications", Value::Switch(true)),
        ("remote.camera_fps", Value::Number(1_000)),
        ("remote.camera_fps", Value::Switch(true)),
        ("pipeline.rate_limit.max_attempts", Value::Number(4)),
        ("alarm.armed", Value::Switch(true)),
    ] {
        assert!(
            matches!(reading.own(row(name), to.clone()), Turn::No(_)),
            "{name} {to:?}"
        );
    }
}

/// DUI146: a number has its steps, a list its choices, and what is on its way shows the value that
/// was asked while a switch waits, closed.
#[test]
fn test_dui146_numbers_and_choices() {
    let pc = Pc::new();
    let text = "rp_id = \"x\"\nallow_unlock = true\ncamera_view = true\ncamera_fps = 7\n";
    pc.write("home/soos/remote.toml", text);
    pc.write("etc/soos/daemon.toml", "[preview]\nremote_view = true\n");
    let reading = pc.read();
    let fps = row("remote.camera_fps");
    let at = |row: &Row| match row.acts {
        Acts::Number { at, .. } => at,
        _ => panic!("{row:?}"),
    };
    assert_eq!(at(&reading.row(fps)), Some(7));
    let waits = reading.row_with(fps, &Value::Number(9));
    assert_eq!(at(&waits), Some(9));
    assert_eq!(waits.says, Says::Note("Saving...".to_owned()));

    let unlock = reading.row_with(row("remote.allow_unlock"), &Value::Switch(false));
    assert_eq!(unlock.says, Says::Note("Turning off...".to_owned()));
    let closed = Acts::Switch {
        on: true,
        open: false,
    };
    assert_eq!(unlock.acts, closed);

    let width = row("remote.camera_width");
    let to = width.choices().first().unwrap().value.clone();
    assert_eq!(reading.choose(width, 0), Turn::Own(to));
    assert!(matches!(reading.choose(width, 99), Turn::No(_)));
}

/// DUI62: the position over the Internet cannot stay without the public address: `soos-remote`
/// would refuse the file. Both go off in the same write.
#[test]
fn test_dui62_the_position_over_the_internet_goes_with_it() {
    let pc = Pc::new();
    let keys = "rp_id = \"x\"\nlocate = \"on_request\"\nallow_funnel = true\n";
    let anywhere = row("remote.allow_funnel");
    let off = Value::Switch(false);
    for (more, wanted) in [
        ("", vec!["remote.allow_funnel"]),
        (
            "locate_funnel = true\n",
            vec!["remote.allow_funnel", "remote.locate_funnel"],
        ),
    ] {
        pc.write("home/soos/remote.toml", &format!("{keys}{more}"));
        let reading = pc.read();
        assert_eq!(reading.turn(anywhere, false), Turn::Own(off.clone()));
        let asked = reading.asked(anywhere, &off);
        let names: Vec<&str> = asked.iter().map(|change| change.name).collect();
        assert_eq!(names, wanted);
        assert!(asked.iter().all(|change| change.to == off));
    }
}

/// DUI62 (migrated, GitHub #920.6): a row that the service keeps off is turned on whole, by one
/// change that the administrator command makes everywhere.
#[test]
fn test_dui62_an_arrival_that_the_service_refuses() {
    let pc = Pc::new();
    pc.write("etc/soos/daemon.toml", "[presence]\nenabled = false\n");
    pc.write("etc/soos/presence.disable", "");
    let reading = pc.read();
    let arrival = row("arrival");
    assert_eq!(reading.row(arrival).acts, switch(false));
    let asked = Asked {
        name: "arrival",
        from: Some(Value::Switch(false)),
        to: Value::Switch(true),
    };
    let whole = FeatureAction::SaveSystem(vec![asked]);
    assert_eq!(reading.turn(arrival, true), Turn::Do(whole));
}

/// DUI62 (migrated, GitHub #920.6): the choice of an account is not known to the app, so both changes
/// are offered.
#[test]
fn test_dui62_an_unknown_arrival_can_be_turned_off_and_on() {
    let reading = Pc::new().read();
    assert_eq!(
        reading.row(row("arrival")),
        Row {
            says: Says::Note("Not known for your account".to_owned()),
            acts: Acts::Buttons {
                off: true,
                on: true
            },
            commands: false,
        }
    );
}

/// DUI62: what keeps a row from working is said, its value is kept, and turning it off still works.
#[test]
fn test_dui62_paused_and_closed_rows() {
    let pc = Pc::new();
    pc.write("etc/soos/disabled", "");
    pc.write(
        "home/soos/remote.toml",
        "rp_id = \"x\"\nallow_unlock = true\n",
    );
    let reading = pc.read();
    let unlock = reading.row(row("remote.allow_unlock"));
    assert_eq!(unlock.says, Says::Note("Paused: Face unlock is off".into()));
    assert_eq!(unlock.acts, switch(true));
    let push = reading.row(row("remote.push_notifications"));
    assert_eq!(push.says, Says::Note("Needs Show wrong passwords".into()));
    assert_eq!(
        push.acts,
        Acts::Switch {
            on: false,
            open: false
        }
    );
    // What cannot run now can still be changed (migrated, GitHub #920.6).
    let budget = reading.row(row("pipeline.rate_limit.max_attempts"));
    assert!(matches!(budget.acts, Acts::Number { at: Some(_), .. }));

    let mut pc = Pc::new();
    pc.units.remote = ABSENT;
    let reading = pc.read();
    assert_eq!(reading.features.remote_unit, UnitState::NotInstalled);
    let companion = reading.row(row("unit.soos-remote"));
    assert_eq!(companion.says, Says::Note("Not installed".to_owned()));
    assert!(companion.commands);
}

/// DUI62: an app that runs as root changes nothing of the person, and says it.
#[test]
fn test_dui62_as_root() {
    let mut pc = Pc::new();
    pc.paths.running_as_root = true;
    let reading = pc.read();
    for entry in entries().filter(|e| e.kind == Kind::Own && e.store != Store::Preferences) {
        let row = reading.row(entry);
        assert_eq!(row.says, Says::Note(AS_ROOT.to_owned()), "{}", entry.name);
        assert_eq!(row.acts, Acts::Nothing, "{}", entry.name);
        assert!(!row.commands, "{}", entry.name);
    }
    assert_eq!(reading.turn(row("alarm.armed"), true), Turn::No(AS_ROOT));
    assert_eq!(
        reading.turn(row("lock-eyes.enabled"), true),
        Turn::No(AS_ROOT)
    );
    assert_eq!(reading.row(row("flag.disabled")).acts, switch(true));
}

/// DUI62: a change that lowers a protection asks first, and one that does not is made at once.
#[test]
fn test_dui62_questions() {
    let pc = Pc::new();
    let reading = pc.read();
    let asks = |name: &str, on: bool| reading.question(row(name), on).map(|(title, _)| title);
    assert_eq!(asks("flag.disabled", false), None);
    assert_eq!(asks("flag.disabled", true), None);
    assert_eq!(
        asks("arrival", true),
        Some("This lowers the protection of this PC")
    );
    assert_eq!(asks("arrival", false), None);
    assert_eq!(asks("alarm.armed", true), Some("Arm the alarm?"));
    assert_eq!(asks("alarm.armed", false), None);
    pc.write("network.rules", "");
    assert_eq!(
        pc.read()
            .question(row("rule.network-lock"), false)
            .map(|(title, _)| title),
        Some("Turn off Protect the Wi-Fi connection?")
    );
    pc.write(
        "etc/soos/daemon.toml",
        "[presence]\nabsence_lock = \"on\"\n",
    );
    let (title, text) = pc.read().question(row("flag.disabled"), false).unwrap();
    assert_eq!(title, "Turn off Face unlock?");
    assert_eq!(
        text,
        "This also stops locking this PC when you leave the camera."
    );
}

/// DUI146: a click that turns another protection off with its row asks, and names all that goes off.
#[test]
fn test_dui146_a_question_names_what_goes_off_too() {
    let pc = Pc::new();
    let text = "rp_id = \"x\"\npassword_alerts = true\npush_notifications = true\nring = true\n";
    pc.write("home/soos/remote.toml", text);
    let ring = |pc: &Pc| pc.read().question(row("remote.ring"), false);
    assert_eq!(ring(&pc), None, "nothing goes with it");
    pc.write(
        "home/soos/remote.toml",
        &format!("{text}intruder_alarm = true\n"),
    );
    let (_, words) = ring(&pc).unwrap();
    assert!(
        words.ends_with("This also turns off: Intruder alarm."),
        "{words}"
    );
    let (_, words) = pc
        .read()
        .question(row("remote.password_alerts"), false)
        .unwrap();
    assert!(
        words.contains("Notify my phone") && words.contains("Intruder alarm"),
        "{words}"
    );
}

/// DUI62: every row with commands shows at least one, and none holds something of this PC.
#[test]
fn test_dui62_sheets() {
    let pc = Pc::new();
    pc.write(
        "home/soos/remote.toml",
        "rp_id = \"secret-name.ts.net\"\nallow_unlock = true\n",
    );
    let reading = pc.read();
    let mut shown = 0;
    for entry in entries().filter(|entry| on_page(&reading.known, entry)) {
        if !reading.row(entry).commands {
            continue;
        }
        shown += 1;
        let sheet = reading.sheet(entry, None);
        assert!(!sheet.steps.is_empty(), "{}", entry.name);
        for (say, lines) in &sheet.steps {
            assert!(!say.is_empty(), "{}", entry.name);
            for private in ["secret-name", &pc.dir.path().to_string_lossy()] {
                assert!(!say.contains(private) && !lines.contains(private));
            }
        }
    }
    assert!(shown > 5, "{shown}");
}

/// DUI63: the preferences of the app are written in one move, read back, and never through a link
/// or in the folder of someone else.
#[test]
fn test_dui63_preferences() {
    assert_eq!(
        preferences_path(Some("/x".as_ref()), None).unwrap(),
        Path::new("/x/soos/gui-preferences.json")
    );
    assert_eq!(preferences_path(Some("x".as_ref()), None), None);
    let default = Preferences::default();
    assert_eq!(default.shown_at_start, [true, true, false, false]);
    assert!(default.opening_animation && default.reduce_motion.is_none());

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("soos/gui-preferences.json");
    let (store, found) = PreferencesStore::open(&path);
    assert_eq!(found, default);
    let chosen = Preferences {
        opening_animation: false,
        reduce_motion: Some(true),
        shown_at_start: [false, true, false, true],
    };
    store.keep(chosen);
    store.write().unwrap();
    assert_eq!(PreferencesStore::open(&path).1, chosen);
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    for broken in [
        "",
        "[]",
        "{\"opening_animation\": 3}",
        "{\"shown_at_start\": 1}",
    ] {
        assert_eq!(Preferences::parse(broken.as_bytes()), default, "{broken}");
    }
    std::fs::write(&path, " ".repeat(5000)).unwrap();
    assert_eq!(PreferencesStore::open(&path).1, default);

    let other = dir.path().join("other.json");
    std::fs::write(&other, chosen.text()).unwrap();
    std::fs::remove_file(&path).unwrap();
    symlink(&other, &path).unwrap();
    let (store, found) = PreferencesStore::open(&path);
    assert_eq!(found, default, "a link is not read");
    store.keep(default);
    assert!(store.write().is_err(), "nor written");
    assert_eq!(std::fs::read_to_string(&other).unwrap(), chosen.text());
}
