//! The state of every row of the Settings page (GitHub #920): what was read on this PC, and what
//! the app can do with a row today.
//!
//! [`Reader`] calls [`read`] on a thread of its own, never on the interface thread. It reads only what every
//! account can read, runs `systemctl show` for the units of the person, and writes nothing. What
//! it does not find stays unknown.

use std::io::Read;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;

use soos_camera_v4l::daemon_config::{read_daemon_config_text, DaemonConfigError};
use soos_enrollment_cli::{enrollment_thresholds_from_read, EnrollmentThresholds};
use soos_lock_eyes::design::Design;
use soos_lock_eyes::{Density, LockEyes};
use soos_settings::{
    entry, read_daemon, read_lights, read_remote, savable, Account, Command, Condition, Control,
    Entry, Fact, Kind, Known, Range, State, Store, Value, Values, ARRIVAL_FLAG,
};

use crate::feature_control::{
    parse_unit_show, read_user_text, show_command, FeatureAction, FeaturePaths, ProgramRunner,
    SystemFlag, SystemProgramRunner, LIGHTS_UNIT, MAX_UNIT_SHOW_BYTES, USER_SYSTEMCTL_TIMEOUT,
};
use crate::intruder_switch::{
    probe_intruder_in, probe_intruder_threshold, validated_runtime_dir, wall_clock_unix_ms,
    IntruderSnapshot, ThresholdInfo, ThresholdOrigin,
};
use crate::lock_eyes_switch::{file_refused, probe_design, probe_lock_eyes, quickshell_on_path};
use crate::onboarding::{
    toggle_route, Feature, FeatureSnapshot, RemoteConfigState, ToggleRoute, UnitState,
};
use crate::own_settings::Asked;
use crate::phones::{Device, Phone, PhoneChange, Place};
use crate::privileged::Notify;

/// Why the files of the person are not changed by an app that runs as root.
pub const AS_ROOT: &str = "Open soos as your own user to change this.";

const NOT_HERE: &str = "This cannot be changed here.";
const NOT_THIS_TEXT: &str =
    "A lock screen cannot show this text. Use letters, digits and common signs, without <, > or &.";
/// What a row says while its change is on its way.
pub const SAVING: &str = "Saving...";
pub const TURNING_ON: &str = "Turning on...";
pub const TURNING_OFF: &str = "Turning off...";

/// Rows that need a command or a list of a later step: they are not on the page yet.
const LATER: [&str; 3] = ["keys.one", "thresholds.recommended", "about.report"];

/// The rows of the features of [`Feature`].
const FEATURE_ROWS: [(&str, Feature); 4] = [
    ("flag.disabled", Feature::FaceUnlock),
    ("arrival", Feature::PresenceUnlock),
    ("unit.soos-remote", Feature::PhoneCompanion),
    ("rule.network-lock", Feature::WifiLock),
];
const ALARM: &str = "alarm.armed";
const FUNNEL: &str = "remote.allow_funnel";
const EYES: &str = "lock-eyes.enabled";
const DENSITY: &str = "lock-eyes.density";
const LIGHTS: &str = "unit.soos-lights";
const LOST_MODE: &str = "latch.lost-mode";
const DESIGN: &str = "lock-screen.design";

/// Everything that was read at one moment.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// The features, as the tour shows them.
    pub features: FeatureSnapshot,
    /// The values and the facts of the page.
    pub known: Known,
    /// The intruder alarm; `None` without a phone companion.
    pub alarm: Option<IntruderSnapshot>,
    /// How many wrong passwords ring it, and who said so.
    pub threshold: Option<ThresholdInfo>,
    /// The animated eyes of the lock screen.
    pub eyes: LockEyes,
    /// The file of the design of the lock screen is there and was refused.
    pub design_refused: bool,
    /// The linked phones, while the companion runs; `None` when the list was not read.
    pub phones: Option<Vec<Phone>>,
    /// The devices that receive the alerts, in the same way.
    pub devices: Option<Vec<Device>>,
    /// `daemon.toml` is there, and only an administrator can read it.
    pub protected: bool,
    /// The thresholds that `daemon.toml` gives now; `None` when the service refuses the file.
    pub thresholds: Option<EnrollmentThresholds>,
}

/// Reads everything on a thread of its own, one reading at a time.
pub struct Reader {
    /// Where to read; `None` for a window that shows no settings of this PC.
    paths: Option<FeaturePaths>,
    notify: Notify,
    running: Option<Receiver<Reading>>,
    /// The features found since the running reading began.
    next: Option<FeatureSnapshot>,
}

impl Reader {
    /// A reader that calls `notify` when a reading is there.
    #[must_use]
    pub fn new(paths: Option<FeaturePaths>, notify: Notify) -> Self {
        Self {
            paths,
            notify,
            running: None,
            next: None,
        }
    }

    /// Starts a reading with the features just found, or keeps them for when the present one ends.
    pub fn read(&mut self, features: FeatureSnapshot) {
        self.next = self.paths.is_some().then_some(features);
        self.start();
    }

    fn start(&mut self) {
        let (None, Some(paths)) = (&self.running, &self.paths) else {
            return;
        };
        let Some(features) = self.next.take() else {
            return;
        };
        let (paths, notify) = (paths.clone(), Arc::clone(&self.notify));
        let (tx, rx): (Sender<Reading>, _) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("soos-gui-settings".to_owned())
            .spawn(move || {
                let reading = read(&paths, Path::new("/"), features, &SystemProgramRunner);
                let _ = tx.send(reading);
                notify();
            });
        match started {
            Ok(_) => self.running = Some(rx),
            Err(e) => tracing::warn!("the settings were not read: {e}"),
        }
    }

    /// Whether a reading runs, or waits for the present one.
    #[must_use]
    pub fn is_reading(&self) -> bool {
        self.running.is_some() || self.next.is_some()
    }

    /// The last reading, when a new one is there. Does not block.
    pub fn poll(&mut self) -> Option<Reading> {
        let found = match self.running.as_ref()?.try_recv() {
            Ok(reading) => Some(reading),
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                tracing::error!("the reading of the settings stopped unexpectedly");
                None
            }
        };
        self.running = None;
        self.start();
        found
    }
}

/// Reads everything. `system` is the root of the file system, another folder in a test.
#[must_use]
pub fn read(
    paths: &FeaturePaths,
    system: &Path,
    features: FeatureSnapshot,
    runner: &dyn ProgramRunner,
) -> Reading {
    let mut known = Known::default();
    let mut protected = false;
    let name = account_name(paths.uid);
    let account = Account {
        uid: paths.uid,
        name: &name,
    };
    let daemon = read_daemon_config_text(&paths.daemon_config);
    let thresholds = enrollment_thresholds_from_read(&paths.daemon_config, &daemon).ok();
    match daemon {
        Ok(text) => known.values.append(&mut read_daemon(&text, &account)),
        Err(DaemonConfigError::NotFound) => known.values.append(&mut read_daemon("", &account)),
        Err(DaemonConfigError::Unreadable(std::io::ErrorKind::PermissionDenied)) => {
            protected = true;
        }
        Err(_) => {}
    }
    let mut put = |name: &'static str, on: Option<bool>| {
        if let Some(on) = on {
            known.values.insert(name, Value::Switch(on));
        }
    };
    put("flag.disabled", features.global_disabled.map(|off| !off));
    put(ARRIVAL_FLAG, features.presence_disabled.map(|off| !off));
    put("rule.network-lock", features.network_lock_installed);
    for (name, file) in [
        ("flag.gdm.disable", "gdm.disable"),
        ("flag.lockwidget.disable", "lockwidget.disable"),
    ] {
        put(name, there(&paths.etc_dir.join(file)).map(|off| !off));
    }
    put("unit.soos-remote", unit_on(features.remote_unit));
    put(LOST_MODE, lost_mode(system));
    let alarm = read_alarm(paths);
    put(ALARM, alarm.map(|alarm| alarm.armed.unwrap_or(false)));
    let eyes = probe_lock_eyes(paths);
    put(EYES, Some(matches!(eyes, LockEyes::On(_))));
    if let LockEyes::On(density) = eyes {
        let dots = Value::Number(i64::from(density_dots(density)));
        known.values.insert(DENSITY, dots);
    }
    let (design, design_refused) = probe_design(paths);
    known.values.insert(DESIGN, Value::Word(design.word()));

    let own_files = paths
        .remote_config
        .as_deref()
        .filter(|_| !paths.running_as_root);
    if let Some(remote) = own_files {
        // While `soos-remote` may still run with the previous file, nothing is said of its keys
        // (GitHub #549).
        if matches!(features.remote_config, RemoteConfigState::Keys(_)) {
            if let Ok(Some(text)) = read_user_text(remote) {
                known.values.append(&mut read_remote(&text));
            }
        }
        known.values.append(&mut lights_of(remote, runner));
    }
    let threshold = paths
        .remote_config
        .as_deref()
        .and_then(|remote| probe_intruder_threshold(remote, paths.uid));
    if let Some(info) = threshold {
        let rings_after = Value::Number(i64::from(info.effective));
        known.values.insert("alarm.threshold", rings_after);
    }

    let (phones, devices) = match features.remote_unit {
        UnitState::Active => crate::phones::read(paths, runner),
        _ => (None, None),
    };
    let companion = features.remote_unit;
    let mut fact = |fact: Fact, so: Option<bool>| {
        if let Some(so) = so {
            known.facts.insert(fact, so);
        }
    };
    let asked = companion != UnitState::Unknown;
    fact(
        Fact::CompanionInstalled,
        asked.then_some(companion != UnitState::NotInstalled),
    );
    fact(
        Fact::CompanionAllowed,
        asked.then_some(companion != UnitState::Masked),
    );
    fact(
        Fact::Quickshell,
        Some(quickshell_on_path(std::env::var_os("PATH").as_deref())),
    );
    fact(
        Fact::NetworkManager,
        there(&system.join("run/NetworkManager")),
    );
    fact(
        Fact::PhoneLinked,
        phones.as_ref().map(|all| !all.is_empty()),
    );
    let stays = |phone: &Phone| phone.place == Place::OnePhone;
    fact(
        Fact::PasskeyStaysOnPhone,
        phones.as_ref().map(|all| all.iter().any(stays)),
    );
    fact(Fact::KeyLoginLine, asks_for_key(system));
    let gdm = uses_gdm(system);
    fact(Fact::GdmUsed, Some(gdm));
    if gdm {
        fact(Fact::GdmCallsSoos, calls_soos(system, "gdm-password", 0));
    }
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if !desktop.is_empty() {
        let card = ["GNOME", "KDE"].iter().any(|name| desktop.contains(name));
        fact(Fact::CardOnLockScreen, Some(card));
    }
    Reading {
        features,
        known,
        alarm,
        threshold,
        eyes,
        design_refused,
        phones,
        devices,
        protected,
        thresholds,
    }
}

fn account_name(uid: u32) -> String {
    nix::unistd::User::from_uid(nix::unistd::Uid::from_raw(uid))
        .ok()
        .flatten()
        .map(|user| user.name)
        .unwrap_or_default()
}

/// Whether there is something at `path`; `None` when that cannot be seen.
fn there(path: &Path) -> Option<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Some(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(false),
        Err(_) => None,
    }
}

/// Whether lost mode is on, from its two latch files. Outside the group of the service nobody can
/// look, and it stays unknown.
fn lost_mode(system: &Path) -> Option<bool> {
    let latches = ["var/lib/soos/latch/lost-mode", "run/soos/lost-mode"];
    match latches.map(|latch| there(&system.join(latch))) {
        [Some(false), Some(false)] => Some(false),
        [a, b] => (a == Some(true) || b == Some(true)).then_some(true),
    }
}

fn unit_on(unit: UnitState) -> Option<bool> {
    match unit {
        UnitState::Unknown => None,
        UnitState::Active => Some(true),
        UnitState::NotInstalled | UnitState::Inactive | UnitState::Masked => Some(false),
    }
}

/// The alarm. The signal that it went off needs a folder of the person and the clock.
fn read_alarm(paths: &FeaturePaths) -> Option<IntruderSnapshot> {
    let now = wall_clock_unix_ms();
    let runtime = now.and_then(|_| validated_runtime_dir(paths.running_as_root, paths.uid));
    let remote = paths.remote_config.as_deref()?;
    probe_intruder_in(remote, paths.uid, runtime.as_deref(), now.unwrap_or(0))
}

fn density_dots(density: Density) -> u16 {
    LockEyes::On(density).wire_value()
}

/// The lights of the alarm: their service, and `lights.toml` beside `remote.toml`.
fn lights_of(remote: &Path, runner: &dyn ProgramRunner) -> Values {
    let (program, args) = show_command(LIGHTS_UNIT);
    let shown = runner.run(
        program,
        &args,
        Some(USER_SYSTEMCTL_TIMEOUT),
        MAX_UNIT_SHOW_BYTES,
    );
    let unit = match shown {
        Ok(out) if out.success => parse_unit_show(&String::from_utf8_lossy(&out.stdout)),
        _ => UnitState::Unknown,
    };
    let text = match read_user_text(&remote.with_file_name("lights.toml")) {
        Ok(text) => Some(text.unwrap_or_default()),
        Err(_) => None,
    };
    let mut values = text.map(|text| read_lights(&text)).unwrap_or_default();
    if let Some(on) = unit_on(unit) {
        values.insert(LIGHTS, Value::Switch(on));
    }
    values
}

/// Whether the login screen of this PC is the one of GNOME.
fn uses_gdm(system: &Path) -> bool {
    std::fs::read_link(system.join("etc/systemd/system/display-manager.service"))
        .is_ok_and(|unit| unit.to_string_lossy().contains("gdm"))
}

/// Whether a login file asks for the PIN of the security key; `None` when they cannot all be read.
fn asks_for_key(system: &Path) -> Option<bool> {
    const MOST_FILES: usize = 512;
    let mut unread = false;
    for file in std::fs::read_dir(system.join("etc/pam.d"))
        .ok()?
        .take(MOST_FILES)
    {
        match file.ok().and_then(|file| login_file(&file.path())) {
            Some(text) if text.lines().any(is_key_line) => return Some(true),
            Some(_) => {}
            None => unread = true,
        }
    }
    (!unread).then_some(false)
}

fn is_key_line(line: &str) -> bool {
    let mut words = line.split_whitespace();
    matches!(words.next(), Some("auth" | "-auth"))
        && line.contains("pam_soos.so")
        && words.any(|word| word == "key_pin")
}

/// The text of a login file, when it is a small one.
fn login_file(path: &Path) -> Option<String> {
    const MOST_BYTES: u64 = 65_536;
    let mut text = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(MOST_BYTES.saturating_add(1))
        .read_to_string(&mut text)
        .ok()?;
    (text.len() as u64 <= MOST_BYTES).then_some(text)
}

/// Whether the login file `service` calls soos, itself or through a file that it includes; `None`
/// when one of them cannot be read.
fn calls_soos(system: &Path, service: &str, depth: u8) -> Option<bool> {
    if depth > 4 || service.contains('/') {
        return None;
    }
    let folders = ["etc/pam.d", "usr/lib/pam.d"].map(|folder| system.join(folder).join(service));
    let file = folders.iter().find(|file| file.exists())?;
    let text = login_file(file)?;
    let mut unread = false;
    for line in text
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
    {
        let words: Vec<&str> = line.split_whitespace().collect();
        let included = match words.as_slice() {
            ["@include", file, ..] | ["auth", "include" | "substack", file, ..] => *file,
            ["auth" | "-auth", ..] if line.contains("pam_soos.so") => return Some(true),
            _ => continue,
        };
        match calls_soos(system, included, depth.saturating_add(1)) {
            Some(true) => return Some(true),
            Some(false) => {}
            None => unread = true,
        }
    }
    (!unread).then_some(false)
}

// ---------------------------------------------------------------------------------------------
// Rows
// ---------------------------------------------------------------------------------------------

/// What a row says at its right end, before its control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Says {
    /// Nothing: the control says it.
    Nothing,
    /// A value, in words.
    Value(String),
    /// Something that keeps the row from working, or that is not known.
    Note(String),
}

/// What the person can act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Acts {
    /// Nothing.
    Nothing,
    /// A switch in the state that was read. One that is not `open` cannot be used yet.
    Switch {
        /// The state that was read.
        on: bool,
        /// Whether it can be used.
        open: bool,
    },
    /// One of the choices of the row, by its place; each one is possible.
    Choice {
        /// The one in use.
        chosen: Option<usize>,
    },
    /// A number of the row, by steps.
    Number {
        /// The one in use, when the file holds a number.
        at: Option<i64>,
        /// The numbers that can be taken.
        range: Range,
        /// Along a line, not one step at a time.
        slider: bool,
    },
    /// A text of at most this many characters.
    Text {
        /// The most characters.
        most: usize,
        /// What the empty field says.
        hint: &'static str,
    },
    /// The state is not known: a button for each change that is possible.
    Buttons {
        /// "Turn off".
        off: bool,
        /// "Turn on".
        on: bool,
    },
}

/// One row, ready to be drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// What it says.
    pub says: Says,
    /// What it offers.
    pub acts: Acts,
    /// It has commands to show, see [`Reading::sheet`].
    pub commands: bool,
}

/// Commands to copy, with what they do. The app never runs them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    /// Title.
    pub title: &'static str,
    /// What it means.
    pub text: String,
    /// What to do, then the lines to copy, which can be empty.
    pub steps: Vec<(String, String)>,
    /// The row that the app itself turns on once these commands have run.
    pub then: Option<&'static str>,
}

/// What happens when the person turns a row on or off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Turn {
    /// The app does it.
    Do(FeatureAction),
    /// The app writes this value in the file of the person, see [`Reading::asked`].
    Own(Value),
    /// The value waits for Save with the others, see [`crate::draft`].
    Draft(Value),
    /// The person does it, with these commands.
    Show(Sheet),
    /// It is not possible, and why.
    No(&'static str),
}

/// Whether the row is on the page in this version, on this PC.
#[must_use]
pub fn on_page(known: &Known, entry: &Entry) -> bool {
    // Without a phone, the row that says so has the button, and nobody is signed in.
    let first = ["phones.link", "phones.sign_out"].contains(&entry.name)
        && known.facts.get(&Fact::PhoneLinked) == Some(&false);
    !first && !LATER.contains(&entry.name) && known.has_row(entry)
}

/// What to say once `action` has succeeded.
#[must_use]
pub fn done(action: FeatureAction) -> String {
    let row = |name: &str, on: bool| {
        let title = entry(name).map_or("", |entry| entry.title);
        format!("{title} is {}", if on { "on" } else { "off" })
    };
    let of = |feature: Feature, on: bool| {
        FEATURE_ROWS
            .iter()
            .find(|(_, other)| *other == feature)
            .map_or_else(String::new, |(name, _)| row(name, on))
    };
    match action {
        FeatureAction::Refresh => String::new(),
        FeatureAction::SetSystemFlag { flag, present } => match (flag, present) {
            (SystemFlag::Global, off) => of(Feature::FaceUnlock, !off),
            (SystemFlag::Presence, true) => of(Feature::PresenceUnlock, false),
            // The account chooses too, and only an administrator can read what it chose.
            (SystemFlag::Presence, false) => {
                "Unlock when I arrive is allowed on this PC".to_owned()
            }
        },
        FeatureAction::SetCompanion { enabled } => of(Feature::PhoneCompanion, enabled),
        FeatureAction::SaveOwn(asked) => match asked.as_slice() {
            [change] => match change.to {
                Value::Switch(on) => row(change.name, on),
                _ => said(change, " is "),
            },
            changes => {
                let all: Vec<String> = changes.iter().map(|change| said(change, ": ")).collect();
                format!("Saved. {}", all.join(", "))
            }
        },
        FeatureAction::SaveSystem(asked) => crate::draft::saved(&asked),
        FeatureAction::SetLostMode(on) => row(LOST_MODE, on),
        FeatureAction::SetLights(on) => row(LIGHTS, on),
        FeatureAction::SetEyesDensity(density) => {
            let to = Value::Number(i64::from(density.get()));
            said(
                &Asked {
                    name: DENSITY,
                    from: None,
                    to,
                },
                " is ",
            )
        }
        FeatureAction::SetNetworkLock { installed } => of(Feature::WifiLock, installed),
        FeatureAction::SetIntruderAlarm(true) => "Alarm armed".to_owned(),
        FeatureAction::SetIntruderAlarm(false) => "Alarm disarmed".to_owned(),
        FeatureAction::SetLockEyes(on) => row(EYES, on),
        FeatureAction::SetLockDesign(design) => entry(DESIGN).map_or_else(String::new, |entry| {
            let value = Value::Word(design.word());
            let chosen = entry.choices().iter().find(|choice| choice.value == value);
            format!(
                "{} is {}",
                entry.title,
                chosen.map_or("", |choice| choice.title)
            )
        }),
        FeatureAction::Phone(PhoneChange::Unlink(_)) => "Phone unlinked".to_owned(),
        FeatureAction::Phone(PhoneChange::Forget(_)) => "Notification device removed".to_owned(),
        FeatureAction::Phone(PhoneChange::SignOut) => "Every phone is signed out".to_owned(),
    }
}

/// The title of a row and its new value, in words.
fn said(change: &Asked, between: &str) -> String {
    entry(change.name).map_or_else(String::new, |entry| {
        let value = Known::default().shown(entry, &change.to);
        format!("{}{between}{value}", entry.title)
    })
}

fn feature(entry: &Entry) -> Option<Feature> {
    FEATURE_ROWS
        .iter()
        .find_map(|(name, feature)| (*name == entry.name).then_some(*feature))
}

/// Whether the app can turn the row on or off.
fn turns(entry: &Entry) -> bool {
    feature(entry).is_some()
        || [ALARM, EYES, LIGHTS, LOST_MODE].contains(&entry.name)
        || (writes(entry) && matches!(entry.control, Control::Switch))
}

/// The commands of a row that Save writes, when they do something else: a measure, a line to add.
fn further(entry: &Entry) -> impl Iterator<Item = &'static Command> {
    let by_save = DONE_BY_SAVE.contains(&entry.name);
    let commands = entry.commands.iter();
    commands.filter(move |command| command.turns.is_none() && !by_save)
}

/// Whether the app writes the row in a file of the person.
#[must_use]
pub fn writes(entry: &Entry) -> bool {
    entry.kind == Kind::Own && matches!(entry.store, Store::Remote | Store::Lights)
}

/// The number that stands for "Automatic", in a row whose usual value is not a number.
pub const AUTOMATIC: i64 = 0;

/// Whether "Automatic" is one of the values of a row of numbers.
#[must_use]
pub fn has_automatic(entry: &Entry) -> bool {
    matches!(entry.control, Control::Stepper(_)) && matches!(entry.default, Some(Value::Word(_)))
}

/// Rows whose only commands do what Save does.
const DONE_BY_SAVE: [&str; 3] = [
    "hwkey.mode",
    "presence.absence_lock_delay_s",
    "presence.sonar_max_unconfirmed_s",
];

impl Reading {
    /// Whether Save can write a row of the administrator. An app that runs as root has no account
    /// whose choices it could be asked for.
    fn saves(&self, entry: &Entry) -> bool {
        entry.kind == Kind::Administrator
            && !self.features.running_as_root
            && !matches!(entry.control, Control::None | Control::Shown(_))
    }

    /// Whether the app can turn the row to the other side.
    fn turns(&self, entry: &Entry) -> bool {
        if turns(entry) {
            return true;
        }
        let on = self.known.on(entry.name);
        let next = Value::Switch(on != Some(true));
        // The settings of the service are changed once they are known.
        on.is_some() && self.saves(entry) && savable(entry, &next)
    }

    /// The choices, the numbers or the text of a row that the app writes, with `value` marked.
    fn values(&self, entry: &Entry, value: &Value) -> Acts {
        let ours = writes(entry) || entry.name == DENSITY || self.saves(entry);
        if !ours || matches!(entry.control, Control::Switch) {
            return Acts::Nothing;
        }
        if let Control::Field { most, hint } = entry.control {
            return Acts::Text { most, hint };
        }
        match self.known.range(entry) {
            Some(range) if has_automatic(entry) => Acts::Number {
                at: match value {
                    Value::Number(number) => Some(*number),
                    _ => Some(AUTOMATIC),
                },
                range: Range {
                    least: AUTOMATIC,
                    ..range
                },
                slider: false,
            },
            Some(range) => Acts::Number {
                at: match value {
                    Value::Number(number) => Some(*number),
                    _ => None,
                },
                range,
                slider: matches!(entry.control, Control::Slider(_)),
            },
            None => match entry.choices().iter().position(|c| c.value == *value) {
                // Nothing else to choose.
                Some(_) if entry.choices().len() < 2 => Acts::Nothing,
                chosen => Acts::Choice { chosen },
            },
        }
    }

    /// Follows the state of the service, which `features` carries.
    pub fn observe(&mut self, features: FeatureSnapshot) {
        self.features = features;
        match features.daemon_running {
            Some(runs) => self.known.facts.insert(Fact::ServiceRuns, runs),
            None => self.known.facts.remove(&Fact::ServiceRuns),
        };
    }

    /// What `entry` shows and offers now.
    #[must_use]
    pub fn row(&self, entry: &'static Entry) -> Row {
        let state = self.known.state(entry);
        let own = entry.kind == Kind::Own && entry.store != Store::Preferences;
        let as_root = own && self.features.running_as_root;
        let turns = self.turns(entry) && !as_root;
        let switch = |on: bool, open: bool| match turns {
            true => Acts::Switch { on, open },
            false => Acts::Nothing,
        };
        let note = |why: &str| Says::Note(why.to_owned());
        let shown = |value: &Value| Says::Value(self.known.shown(entry, value));
        let (says, acts) = match &state {
            _ if as_root => (note(AS_ROOT), Acts::Nothing),
            State::Unknown if self.listed(entry) => (Says::Nothing, Acts::Nothing),
            State::Unknown => (note(self.unknown(entry)), self.ways_out(entry, turns)),
            State::Is(value) => match value {
                Value::Switch(on) if turns => (self.detail(entry), switch(*on, true)),
                value if entry.name == DESIGN => (self.detail(entry), self.designs(entry, value)),
                value => match self.values(entry, value) {
                    Acts::Nothing => (shown(value), Acts::Nothing),
                    // A value that the page does not offer is said beside the ones that it does.
                    acts @ (Acts::Choice { chosen: None } | Acts::Number { at: None, .. }) => {
                        (shown(value), acts)
                    }
                    acts => (Says::Nothing, acts),
                },
            },
            State::Paused { value, why, .. } => match self.values(entry, value) {
                Acts::Nothing => (note(why), switch(entry.is_on(value) == Some(true), true)),
                acts => (note(why), acts),
            },
            State::Closed { why, .. } => (note(why), switch(false, false)),
            State::Plain => (Says::Nothing, Acts::Nothing),
        };
        let (says, acts) = match self.not_now(entry) {
            Some(why) => (note(why), switch(true, false)),
            None => (says, acts),
        };
        let needs_one = matches!(
            state,
            State::Paused {
                command: Some(_),
                ..
            } | State::Closed {
                command: Some(_),
                ..
            }
        );
        Row {
            says,
            acts,
            commands: !as_root
                && (needs_one
                    || (writes(entry) && self.not_sure(entry).is_some())
                    || (!matches!(state, State::Closed { .. })
                        && match self.saves(entry) && acts != Acts::Nothing {
                            true => further(entry).next().is_some(),
                            false => !turns && !entry.commands.is_empty(),
                        })),
        }
    }

    /// Why lost mode cannot end now: the paused service would turn it on again by itself.
    fn not_now(&self, entry: &Entry) -> Option<&'static str> {
        let on = entry.name == LOST_MODE && self.known.on(LOST_MODE) == Some(true);
        let paused = self.known.facts.get(&Fact::ServiceRuns) == Some(&false);
        entry.note("the service is paused").filter(|_| on && paused)
    }

    /// The row while `to` is on its way to the file. A switch keeps the state that was read; a
    /// number and a choice show the one that was asked, and can still move.
    #[must_use]
    pub fn row_with(&self, entry: &'static Entry, to: &Value) -> Row {
        let says = |words: &str| Says::Note(words.to_owned());
        let (says, acts) = match to {
            Value::Switch(to) => {
                let on = self.known.on(entry.name).unwrap_or(false);
                let words = if *to { TURNING_ON } else { TURNING_OFF };
                (says(words), Acts::Switch { on, open: false })
            }
            to => (says(SAVING), self.values(entry, to)),
        };
        Row {
            says,
            acts,
            commands: false,
        }
    }

    /// A need that the app cannot look at, with the command that meets it.
    fn not_sure(&self, entry: &Entry) -> Option<&'static Command> {
        let on = self.known.on(entry.name) == Some(true);
        let mut needs = entry
            .needs
            .iter()
            .filter(|need| self.known.met(need).is_none());
        needs.find_map(|need| need.command).filter(|_| on)
    }

    /// Whether the row is a list that was read.
    fn listed(&self, entry: &Entry) -> bool {
        match entry.name {
            "phones.linked" => self.phones.is_some(),
            "phones.notifications" => self.devices.is_some(),
            _ => false,
        }
    }

    /// The designs of the lock screen, with `value` marked. A choice that is marked cannot be
    /// clicked: a refused file marks none.
    fn designs(&self, entry: &Entry, value: &Value) -> Acts {
        let mut choices = entry.choices().iter();
        let chosen = choices.position(|c| !self.design_refused && c.value == *value);
        Acts::Choice { chosen }
    }

    /// The words of a row whose value is not known.
    fn unknown(&self, entry: &Entry) -> &'static str {
        if let Some(words) = entry.note("not read") {
            words
        } else if self.protected && entry.store == Store::Daemon {
            "Protected"
        } else {
            "Unknown"
        }
    }

    /// What else a switch says.
    fn detail(&self, entry: &Entry) -> Says {
        let not_valid = match entry.name {
            ALARM => self.alarm.is_some_and(|alarm| alarm.armed.is_none()),
            EYES => file_refused(self.eyes),
            DESIGN => self.design_refused,
            _ => false,
        };
        let words = if not_valid {
            entry.note("not valid")
        } else if entry.name == "rule.network-lock"
            && self.features.network_lock_installed == Some(true)
            && self.features.network_lock_rfkill_installed == Some(true)
        {
            entry.note("airplane mode")
        } else {
            None
        };
        words.map_or(Says::Nothing, |words| Says::Note(words.to_owned()))
    }

    /// The buttons of a row whose state is not known: only the changes that the app can make, and
    /// that would change something.
    fn ways_out(&self, entry: &'static Entry, turns: bool) -> Acts {
        if !turns {
            return Acts::Nothing;
        }
        // A key that is not known can be closed; it is opened once it is known.
        let can = |on: bool| match self.turn(entry, on) {
            Turn::Do(_) => true,
            Turn::Own(_) => !on,
            Turn::Draft(_) | Turn::Show(_) | Turn::No(_) => false,
        };
        // As root there is no account to choose for: only the flag file, which is not there.
        let done = entry.name == "arrival"
            && self.features.running_as_root
            && self.known.on(ARRIVAL_FLAG) == Some(true);
        match (can(false), can(true) && !done) {
            (false, false) => Acts::Nothing,
            (off, on) => Acts::Buttons { off, on },
        }
    }

    /// What happens when the person turns `entry` on or off.
    #[must_use]
    pub fn turn(&self, entry: &'static Entry, on: bool) -> Turn {
        match entry.name {
            ALARM | EYES | LIGHTS if self.features.running_as_root => return Turn::No(AS_ROOT),
            ALARM => return Turn::Do(FeatureAction::SetIntruderAlarm(on)),
            EYES => return Turn::Do(FeatureAction::SetLockEyes(on)),
            LIGHTS => return Turn::Do(FeatureAction::SetLights(on)),
            LOST_MODE => {
                return match self.not_now(entry).filter(|_| !on) {
                    Some(why) => Turn::No(why),
                    None => Turn::Do(FeatureAction::SetLostMode(on)),
                }
            }
            // Tailscale opens the address first; another program, so the person runs it.
            FUNNEL if on && !self.features.running_as_root => {
                let mut sheet = self.sheet(entry, Some(true));
                sheet.then = Some(FUNNEL);
                return Turn::Show(sheet);
            }
            _ if writes(entry) => return self.own(entry, Value::Switch(on)),
            _ => {}
        }
        let to = Value::Switch(on);
        let Some(feature) = feature(entry) else {
            if self.saves(entry) && savable(entry, &to) {
                return self.save(entry, to);
            }
            return Turn::Show(self.sheet(entry, Some(on)));
        };
        // Its flag file alone does not turn an arrival on: the service and the account say yes too.
        let whole = self.saves(entry) && savable(entry, &to);
        match toggle_route(&self.features, feature, on) {
            ToggleRoute::Action(FeatureAction::SetSystemFlag {
                flag: SystemFlag::Presence,
                present: false,
            })
            | ToggleRoute::Command(_)
                if whole =>
            {
                Turn::Do(FeatureAction::SaveSystem(self.asked(entry, &to)))
            }
            ToggleRoute::Action(action) => Turn::Do(action),
            ToggleRoute::Own => self.own(entry, Value::Switch(on)),
            ToggleRoute::Command(_) => Turn::Show(self.sheet(entry, Some(on))),
            ToggleRoute::Unavailable(why) => Turn::No(why),
        }
    }

    /// What happens when `to` is asked for a row of a file of the person.
    #[must_use]
    pub fn own(&self, entry: &Entry, to: Value) -> Turn {
        if self.features.running_as_root {
            Turn::No(AS_ROOT)
        } else if writes(entry) && entry.accepts(&to) && self.known.blocked(entry, &to).is_none() {
            Turn::Own(to)
        } else {
            Turn::No(NOT_HERE)
        }
    }

    /// What happens when `to` is asked for a row of the administrator: it waits for Save.
    #[must_use]
    pub fn save(&self, entry: &Entry, to: Value) -> Turn {
        if !self.saves(entry) || !savable(entry, &to) {
            return Turn::No(match to {
                Value::Text(_) => NOT_THIS_TEXT,
                _ => NOT_HERE,
            });
        }
        match self.known.blocked(entry, &to) {
            Some(need) => Turn::No(need.missing),
            None => Turn::Draft(to),
        }
    }

    /// What `entry` waits for and the app can turn on itself: a key without a switch of its own on the
    /// page, or the half of the service.
    #[must_use]
    pub fn missing_half(&self, entry: &Entry) -> Vec<&'static Entry> {
        let on = Value::Switch(true);
        let ours = |row: &Entry| writes(row) || (self.saves(row) && savable(row, &on));
        entry
            .needs
            .iter()
            .filter(|need| need.command.is_some() && self.known.met(need) == Some(false))
            .filter_map(|need| match need.on {
                Condition::On(name) => soos_settings::entry(name),
                _ => None,
            })
            .filter(|row| !self.features.running_as_root && ours(row))
            .collect()
    }

    /// `to` for `entry` and what cannot stay on with it, in the same file: one write.
    #[must_use]
    pub fn asked(&self, entry: &Entry, to: &Value) -> Vec<Asked> {
        let change = |name: &'static str, to: Value| Asked {
            name,
            from: self.known.value(name),
            to,
        };
        let same_file =
            |name: &str| soos_settings::entry(name).map(|e| e.store) == Some(entry.store);
        let mut all = vec![change(entry.name, to.clone())];
        let follows = self.known.follows(entry, to).into_iter();
        all.extend(
            follows
                .filter(|other| same_file(other.name))
                .map(|other| change(other.name, other.to)),
        );
        all
    }

    /// What happens when the person picks the choice of `entry` at this place.
    #[must_use]
    pub fn choose(&self, entry: &Entry, index: usize) -> Turn {
        if self.features.running_as_root {
            return Turn::No(AS_ROOT);
        }
        let value = entry.choices().get(index).map(|choice| &choice.value);
        let action = match (entry.name, value) {
            (DESIGN, Some(Value::Word(word))) => {
                Design::from_word(word).map(FeatureAction::SetLockDesign)
            }
            (DENSITY, Some(Value::Number(dots))) => u16::try_from(*dots)
                .ok()
                .and_then(Density::new)
                .map(FeatureAction::SetEyesDensity),
            (_, Some(value)) => return self.own(entry, value.clone()),
            _ => None,
        };
        action.map_or(Turn::No(NOT_HERE), Turn::Do)
    }

    /// The question to ask before `entry` is turned on or off, when there is one: its title and
    /// what it means.
    #[must_use]
    pub fn question(&self, entry: &Entry, on: bool) -> Option<(&'static str, String)> {
        self.question_to(entry, &Value::Switch(on))
    }

    /// The same for any value.
    #[must_use]
    pub fn question_to(&self, entry: &Entry, to: &Value) -> Option<(&'static str, String)> {
        let own = self.known.questions(entry, to);
        let changes = entry.kind == Kind::Administrator || writes(entry);
        let lowers = |change: &Asked| {
            soos_settings::entry(change.name)
                .is_some_and(|entry| entry.lowers(change.from.as_ref(), &change.to))
        };
        let all = self.asked(entry, to);
        let (title, mut text) = if let Some(first) = own.first() {
            let texts: Vec<&str> = own.iter().map(|question| question.text).collect();
            (first.title, texts.join(" "))
        } else if changes && all.iter().any(lowers) {
            let state = self.known.shown(entry, to);
            let change = format!("{}: {state}. {}", entry.title, entry.sentence);
            ("This lowers the protection of this PC", change)
        } else {
            return None;
        };
        // What goes off in the same write.
        let with: Vec<&str> = all
            .iter()
            .skip(1)
            .filter(|change| change.to == Value::Switch(false))
            .filter_map(|change| Some(soos_settings::entry(change.name)?.title))
            .collect();
        if !with.is_empty() {
            text.push_str(&format!(" This also turns off: {}.", with.join(", ")));
        }
        Some((title, text))
    }

    /// The commands of `entry`: to turn it on, to turn it off, or those that the row shows.
    #[must_use]
    pub fn sheet(&self, entry: &'static Entry, on: Option<bool>) -> Sheet {
        let step = |command: &Command| (command.say.to_owned(), command.lines.join("\n"));
        if let (
            None,
            State::Paused {
                why,
                command: Some(command),
                ..
            }
            | State::Closed {
                why,
                command: Some(command),
                ..
            },
        ) = (on, self.known.state(entry))
        {
            return Sheet {
                title: entry.title,
                text: why.to_owned(),
                steps: vec![step(command)],
                then: None,
            };
        }
        let unseen = self
            .not_sure(entry)
            .filter(|_| on.is_none() && writes(entry));
        if let Some(command) = unseen {
            return Sheet {
                title: entry.title,
                text: "soos cannot see whether this is done. If it does not work:".to_owned(),
                steps: vec![step(command)],
                then: None,
            };
        }
        // The row itself shows the way to the other state, or all of them when it is not known.
        let next = on.or_else(|| self.known.on(entry.name).map(|on| !on));
        let wanted =
            |command: &&Command| command.turns.is_none() || next.is_none() || command.turns == next;
        let by_save = on.is_none() && further(entry).next().is_some() && self.saves(entry);
        let mut steps: Vec<(String, String)> = match by_save {
            true => further(entry).map(step).collect(),
            false => entry.commands.iter().filter(wanted).map(step).collect(),
        };
        // Allowed by the service first, then by the file of the person: soos-remote refuses a key
        // whose other half is missing.
        let written = if entry.name == "arrival" {
            soos_settings::entry("presence.enabled")
        } else {
            Some(entry)
        };
        let by_hand = written
            .filter(|entry| !writes(entry))
            .zip(on)
            .and_then(|(entry, on)| entry.by_hand(&Value::Switch(on)));
        if let Some(by_hand) = by_hand {
            steps.push((by_hand.say, by_hand.run.to_owned()));
        }
        if entry.name == "arrival" && self.features.presence_disabled == Some(true) {
            if let Some(also) = entry.note("the flag file is there") {
                steps.push((also.to_owned(), String::new()));
            }
        }
        let (title, text) = on
            .and_then(|on| self.question(entry, on))
            .unwrap_or_else(|| (entry.title, entry.sentence.to_owned()));
        Sheet {
            title,
            text,
            steps,
            then: None,
        }
    }

    /// Who said after how many wrong passwords the alarm rings.
    #[must_use]
    pub fn threshold_note(&self) -> Option<&'static str> {
        let info = self.threshold?;
        let case = if info.file_unreadable {
            "not valid"
        } else {
            match info.origin {
                ThresholdOrigin::Phone => "phone",
                ThresholdOrigin::RemoteToml => "file",
                ThresholdOrigin::Default => "default",
            }
        };
        entry("alarm.threshold")?.note(case)
    }
}
