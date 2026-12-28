//! The list of the linked phones and what takes an access away (matrix DUI129 to DUI132;
//! `AI/architect_spec_desktop_interface.md` section 10).

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::panic_in_result_fn,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions and exact values"
)]

use std::sync::Mutex;
use std::time::Duration;

use eframe::egui::{pos2, vec2, Event, Key, Pos2, Rect};
use soos_gui::feature_control::{
    probe_snapshot, FeatureAction, FeatureExecutor, FeatureOutcome, FeaturePaths, ProgramOutput,
    ProgramRunner, SystemFeatureExecutor,
};
use soos_gui::interface::grid::Grid;
use soos_gui::interface::phone::{self, State, View};
use soos_gui::interface::Ask;
use soos_gui::local_time::Zone;
use soos_gui::motion::MotionPrefs;
use soos_gui::phone_link::{Picture, Step};
use soos_gui::phones::{change, devices, linked, PhoneChange, Place};
use soos_gui::settings_state::{read, Reading, AS_ROOT};
use soos_settings::{Fact, Value};

use crate::common::companion::{phones, InMemory, Says};
use crate::common::page_bench::{Bench, DESIGN};
use crate::common::reading::reading;

const TWO: [(&str, u64, &str); 2] = [
    ("3f9a61c2", 1_700_000_000, "device-bound"),
    ("0badcafe", 1_700_086_400, "synced"),
];

/// DUI129: every phone and every device is read, and a list that is not understood whole is not a
/// shorter list.
#[test]
fn test_dui129_the_lists_are_read_whole_or_not_at_all() {
    let read = phones(&[
        TWO[0],
        TWO[1],
        ("00000003", 5, "sync-capable, not backed up"),
    ]);
    let said: Vec<_> = read
        .iter()
        .map(|phone| (phone.print.to_string(), phone.since, phone.place))
        .collect();
    assert_eq!(
        said,
        [
            ("3f9a61c2".to_owned(), 1_700_000_000, Place::OnePhone),
            ("0badcafe".to_owned(), 1_700_086_400, Place::Synced),
            ("00000003".to_owned(), 5, Place::MaySync),
        ]
    );
    assert_eq!(phones(&[]), []);
    let missing = "Configuration: /c\nPasskey store not found at /p.\n";
    assert_eq!(linked(&Says(missing)), Some(Vec::new()));
    for wrong in [
        "",
        "1  kind=x  created_unix_s=1  synced  fingerprint=00000001\n",
        "Configuration: /c\n1  kind=x  created_unix_s=1  synced  fingerprint=0000001\n",
        "Configuration: /c\n1  kind=x  created_unix_s=1  synced  fingerprint=0000000G\n",
        "Configuration: /c\n1  kind=x  created_unix_s=1  elsewhere  fingerprint=00000001\n",
        "Configuration: /c\n1  kind=x  created_unix_s=-1  synced  fingerprint=00000001\n",
        "Configuration: /c\n1  kind=x  created_unix_s=1  synced  fingerprint=00000001  more\n",
        "Configuration: /c\n1  kind=x  created_unix_s=1  synced  fingerprint=00000001\n\
         x  kind=x  created_unix_s=1  synced  fingerprint=00000002\n",
    ] {
        assert_eq!(linked(&Says(wrong)), None, "{wrong:?}");
    }

    let two = devices(&Says(
        "1  push.example  created 7\n2  a.b:8443  created 9\n",
    ))
    .unwrap();
    assert_eq!((two[0].host.as_str(), two[0].since), ("push.example", 7));
    assert_eq!((two[1].host.as_str(), two[1].since), ("a.b:8443", 9));
    assert_eq!(devices(&Says("No push subscription.\n")), Some(Vec::new()));
    for wrong in [
        "",
        "1  push.example  created x\n",
        "1    created 7\n",
        "1  push\u{202e}example  created 7\n",
        "1  push.example  created 7\nerror\n",
    ] {
        assert_eq!(devices(&Says(wrong)), None, "{wrong:?}");
    }
    let mute = InMemory::default();
    mute.0.lock().unwrap().mute = true;
    assert_eq!((linked(&mute), devices(&mute)), (None, None));
}

/// DUI130: the phone that leaves is the one that was asked for, whatever its number has become, and
/// success is only said of a phone that is no longer in the list.
#[test]
fn test_dui130_only_the_phone_that_was_asked_for_leaves() {
    let second = phones(&TWO)[1].print;
    let companion = InMemory::default();
    {
        let mut lists = companion.0.lock().unwrap();
        lists.passkeys = TWO.to_vec();
        lists.devices = vec![("push.example", 7), ("push.example", 9)];
    }
    // Another phone left meanwhile: the second one is now the first.
    companion.0.lock().unwrap().passkeys.remove(0);
    assert_eq!(change(&companion, PhoneChange::Unlink(second)), Ok(()));
    assert_eq!(change(&companion, PhoneChange::Forget(9)), Ok(()));
    {
        let lists = companion.0.lock().unwrap();
        assert_eq!(lists.changes, ["passkeys remove 1", "push remove 2"]);
        assert!(lists.passkeys.is_empty());
        assert_eq!(lists.devices, [("push.example", 7)]);
    }
    // Gone already: nothing is removed in its place.
    companion.0.lock().unwrap().passkeys = vec![TWO[0]];
    assert_eq!(change(&companion, PhoneChange::Unlink(second)), Ok(()));
    assert_eq!(companion.0.lock().unwrap().passkeys, [TWO[0]]);
    assert_eq!(change(&companion, PhoneChange::SignOut), Ok(()));
    let asked = companion.0.lock().unwrap().changes.clone();
    assert_eq!(asked[2..], ["sessions revoke-all"]);
}

/// DUI130: what cannot be told apart is not removed, and what is still there is not called removed.
#[test]
fn test_dui130_a_removal_that_failed_is_said() {
    let first = phones(&TWO)[0].print;
    let companion = InMemory::default();
    companion.0.lock().unwrap().passkeys = vec![TWO[0], (TWO[0].0, 9, "synced")];
    companion.0.lock().unwrap().devices = vec![("a", 7), ("b", 7)];
    assert!(change(&companion, PhoneChange::Unlink(first)).is_err());
    assert!(change(&companion, PhoneChange::Forget(7)).is_err());
    assert!(companion.0.lock().unwrap().changes.is_empty());

    // Its registration was renewed: the device is still there, under another date.
    companion.0.lock().unwrap().devices = vec![("a", 8)];
    let changed = Err("The list has changed. Nothing was removed.");
    assert_eq!(change(&companion, PhoneChange::Forget(7)), changed);
    assert!(companion.0.lock().unwrap().changes.is_empty());

    companion.0.lock().unwrap().passkeys = vec![TWO[0]];
    companion.0.lock().unwrap().stubborn = true;
    assert!(change(&companion, PhoneChange::Unlink(first)).is_err());
    // It answers no more after the removal: whether it worked is not known, and that is said.
    companion.0.lock().unwrap().tired = true;
    let not_known = Err("The phone companion did not answer. Look at the list again.");
    assert_eq!(change(&companion, PhoneChange::Unlink(first)), not_known);
    companion.0.lock().unwrap().mute = true;
    for asked in [
        PhoneChange::Unlink(first),
        PhoneChange::Forget(7),
        PhoneChange::SignOut,
    ] {
        assert!(change(&companion, asked).is_err());
    }
}

/// The programs of a PC: the companion runs, its lists come from memory.
struct Pc {
    companion: InMemory,
    active: bool,
    ran: Mutex<Vec<String>>,
}

impl ProgramRunner for Pc {
    fn run(
        &self,
        program: &str,
        args: &[String],
        within: Option<Duration>,
        most: usize,
    ) -> Result<ProgramOutput, String> {
        self.ran.lock().unwrap().push(program.to_owned());
        let stdout = if program.ends_with("systemctl") {
            let state = if self.active { "active" } else { "inactive" };
            format!("LoadState=loaded\nActiveState={state}\nUnitFileState=enabled\n").into_bytes()
        } else {
            assert!(within.is_some() && most <= 16 * 1024);
            assert_eq!(args[0], "--config");
            let args: Vec<&str> = args[2..].iter().map(String::as_str).collect();
            let said =
                soos_gui::phone_link::Companion::run(&self.companion, &args).ok_or("no answer")?;
            said.to_vec()
        };
        Ok(ProgramOutput {
            success: true,
            code: Some(0),
            stdout,
        })
    }
}

/// DUI131: the settings read the lists with the program of the account, only while the companion
/// runs, and the worker of the app removes through it. As root nothing is run.
#[test]
fn test_dui131_the_settings_read_the_lists_and_the_worker_changes_them() {
    let home = tempfile::tempdir().unwrap();
    let paths = |root: bool| FeaturePaths {
        etc_dir: home.path().join("etc"),
        network_lock_rule: home.path().join("rule"),
        network_lock_rfkill: home.path().join("rfkill"),
        daemon_config: home.path().join("daemon.toml"),
        remote_config: Some(home.path().join("remote.toml")),
        running_as_root: root,
        uid: nix::unistd::getuid().as_raw(),
    };
    let pc = |active| {
        let companion = InMemory::default();
        companion.0.lock().unwrap().passkeys = TWO.to_vec();
        std::sync::Arc::new(Pc {
            companion,
            active,
            ran: Mutex::default(),
        })
    };
    let look = |pc: &Pc, root| {
        let features = probe_snapshot(&paths(root), pc);
        read(&paths(root), home.path(), features, pc)
    };
    let on = pc(true);
    let found = look(&on, false);
    assert_eq!(found.phones, Some(phones(&TWO)));
    assert_eq!(found.devices, Some(Vec::new()));
    assert_eq!(found.known.facts.get(&Fact::PhoneLinked), Some(&true));

    let unlink = FeatureAction::Phone(PhoneChange::Unlink(phones(&TWO)[0].print));
    let executor = SystemFeatureExecutor::new(paths(false), on.clone());
    match executor.execute(unlink.clone()) {
        FeatureOutcome::Applied { result, .. } => assert_eq!(result, Ok(())),
        other => panic!("unexpected outcome {other:?}"),
    }
    assert_eq!(look(&on, false).phones, Some(phones(&TWO[1..])));

    for (active, root) in [(false, false), (true, true)] {
        let pc = pc(active);
        let found = look(&pc, root);
        assert_eq!((found.phones, found.devices), (None, None));
        assert_eq!(found.known.facts.get(&Fact::PhoneLinked), None);
        let ran = pc.ran.lock().unwrap().clone();
        assert!(!ran.iter().any(|program| program.ends_with("soos-remote")));
    }
    let as_root = SystemFeatureExecutor::new(paths(true), pc(true));
    match as_root.execute(unlink) {
        FeatureOutcome::Applied { result, .. } => assert_eq!(result, Err(AS_ROOT.to_owned())),
        other => panic!("unexpected outcome {other:?}"),
    }
}

/// The drawn phone alone, on a window without a page.
struct Corner {
    bench: Bench,
    state: State,
    reading: Option<Reading>,
    code: Option<(Step, Duration)>,
    busy: bool,
    free: bool,
}

const REMOTE: &str = "rp_id = \"x\"\nallow_unlock = true\npassword_alerts = true\n";

impl Corner {
    fn with(passkeys: &[(&'static str, u64, &'static str)], prefs: MotionPrefs) -> Self {
        let mut read = reading("", REMOTE);
        read.phones = Some(phones(passkeys));
        read.devices = Some(Vec::new());
        let linked = !passkeys.is_empty();
        read.known.facts.insert(Fact::PhoneLinked, linked);
        let mut corner = Self {
            bench: Bench::new(DESIGN, prefs),
            state: State::default(),
            reading: Some(read),
            code: None,
            busy: false,
            free: true,
        };
        corner.frames(2);
        corner
    }

    fn draw(&mut self) -> Option<Ask> {
        let zone = Zone::default();
        let view = View {
            reading: self.reading.as_ref(),
            zone: &zone,
            code: self.code.as_ref().map(|(step, left)| (step, *left)),
            busy: self.busy,
            free: self.free,
            corner: at(Rect::from_min_size(Pos2::ZERO, DESIGN.into())),
        };
        let state = &mut self.state;
        self.bench
            .show(|page| phone::show(page.ui.ctx(), page.grid.unit, &view, state))
    }

    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            assert_eq!(self.draw(), None);
        }
    }

    /// Puts the pointer at `at`, long enough for the phone to rise.
    fn point(&mut self, at: Pos2) {
        self.bench.events.push(Event::PointerMoved(at));
        self.frames(60);
    }

    fn press(&mut self, at: Pos2) -> Option<Ask> {
        let mut asked = None;
        for event in Bench::press(at) {
            self.bench.events.push(event);
            asked = self.draw().or(asked);
        }
        asked
    }

    fn click(&mut self, text: &str) -> Option<Ask> {
        let at = self.bench.place(text).center();
        self.press(at)
    }

    fn key(&mut self, key: Key) -> Option<Ask> {
        let mut asked = None;
        for pressed in [true, false] {
            self.bench.events.push(Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            });
            asked = self.draw().or(asked);
        }
        asked
    }

    fn raise(&mut self) {
        self.point(edge());
        assert!(self.state.raised(), "it did not rise");
    }
}

fn at(window: Rect) -> Pos2 {
    pos2(Grid::new(window, 0.0).body.max.x, window.max.y)
}

/// The middle of what the phone shows at rest.
fn edge() -> Pos2 {
    at(Rect::from_min_size(Pos2::ZERO, DESIGN.into())) - vec2(90.0, 20.0)
}

/// DUI132: the phone shows its edge only, rises when the pointer stays on it, and leaves with it.
#[test]
fn test_dui132_the_phone_rises_under_the_pointer_only() {
    let mut corner = Corner::with(&TWO[..1], MotionPrefs::FULL);
    corner.frames(60);
    assert!(corner.bench.says("Phone linked"));
    assert!(!corner.bench.says("Unlock"), "{}", corner.bench.said());
    corner.bench.picture("dui132-rest");

    // It only crosses the phone.
    corner.bench.events.push(Event::PointerMoved(edge()));
    for _ in 0..3 {
        corner.frames(1);
        assert!(!corner.state.raised());
    }
    corner
        .bench
        .events
        .push(Event::PointerMoved(pos2(9.0, 9.0)));
    corner.frames(30);
    assert!(!corner.state.raised());

    corner.raise();
    assert!(
        corner.bench.says("since 14 Nov 2023"),
        "{}",
        corner.bench.said()
    );
    corner.bench.picture("dui132-linked");
    let window = Rect::from_min_size(Pos2::ZERO, DESIGN.into());
    for (text, place) in corner.bench.words() {
        assert!(window.contains_rect(place), "{text} is cut");
    }
    // Nothing answers on a phone that leaves.
    corner.key(Key::Escape);
    corner.frames(3);
    assert!(!corner.state.raised() && corner.bench.says("Settings"));
    assert_eq!(corner.click("Settings"), None);
    corner.point(pos2(9.0, 9.0));
    corner.frames(60);
    assert!(!corner.bench.says("Unlock"));
}

/// DUI132: a click or the keyboard keeps it there; Escape and a click elsewhere put it away. At rest
/// the keyboard reaches its edge and nothing else of it.
#[test]
fn test_dui132_by_the_keyboard() {
    let mut corner = Corner::with(&TWO[..1], MotionPrefs::REDUCED);
    assert_eq!(corner.key(Key::Tab), None);
    assert!(corner.bench.names.iter().any(|name| name == "Linked phone"));
    assert!(!corner.bench.names.iter().any(|name| name == "Unlink"));
    assert_eq!(corner.key(Key::Enter), None);
    corner.frames(3);
    assert!(corner.bench.says("Unlink"));
    assert!(corner
        .bench
        .names
        .iter()
        .any(|name| name == "Put the phone away"));
    assert_eq!(corner.key(Key::Escape), None);
    corner.frames(3);
    assert!(!corner.bench.says("Unlink"));

    corner.press(edge());
    corner.point(pos2(9.0, 9.0));
    assert!(corner.bench.says("Unlink"), "it stays after a click");
    corner.press(pos2(9.0, 9.0));
    corner.frames(3);
    assert!(!corner.bench.says("Unlink"));
}

/// DUI132: its switches say what was read and ask for the change; Unlink asks first; nothing answers
/// under a dialog or during a change.
#[test]
fn test_dui132_what_the_linked_phone_may_do() {
    let mut corner = Corner::with(&TWO[..1], MotionPrefs::REDUCED);
    let print = phones(&TWO)[0].print;
    corner.raise();
    let switch = |corner: &Corner, text: &str| {
        let row = corner.bench.place(text).center().y;
        pos2(corner.bench.place("Settings").center().x + 12.0, row)
    };
    for (text, name, on) in [
        ("Unlock", "remote.allow_unlock", true),
        ("Alerts", "remote.push_notifications", false),
        ("Live camera", "remote.camera_view", false),
        ("From anywhere", "remote.allow_funnel", false),
    ] {
        let at = switch(&corner, text);
        assert_eq!(corner.press(at), Some(Ask::Turn(name, !on)), "{text}");
    }
    assert_eq!(corner.click("Unlink"), Some(Ask::UnlinkQuestion(print)));

    corner.busy = true;
    corner.draw();
    let at = switch(&corner, "Unlock");
    assert_eq!(corner.press(at), None);
    assert_eq!(corner.click("Unlink"), None);
    corner.busy = false;
    corner.free = false;
    corner.draw();
    assert_eq!(corner.click("Unlink"), None);
    corner.free = true;
    corner.frames(2);
    corner.raise();
    assert_eq!(corner.click("Settings"), Some(Ask::PhoneSettings));
    corner.frames(2);
    assert!(!corner.bench.says("Unlink"), "it is put away");

    // On, but it cannot work: it is not shown as if it did.
    assert!(!corner.bench.says("Paused"));
    let known = &mut corner.reading.as_mut().unwrap().known;
    known
        .values
        .insert("hwkey.mode", Value::Word("key_and_face"));
    corner.raise();
    corner.bench.picture("dui132-paused");
    assert!(corner.bench.says("Paused"), "{}", corner.bench.said());

    // With several phones, the list of the settings tells which one to unlink.
    let mut corner = Corner::with(&TWO, MotionPrefs::REDUCED);
    corner.raise();
    assert!(corner.bench.says("2 phones linked"));
    assert!(!corner.bench.says("Unlink"));
    corner.bench.picture("dui132-two");
}

/// The code of the test, which is a false one.
fn picture() -> Picture {
    Picture::read(include_str!("../phone_code.txt").as_bytes()).unwrap()
}

/// DUI133: without a phone it offers the code, shows it with the time that is left, and says when it
/// is over.
#[test]
fn test_dui133_the_code_on_the_phone() {
    let mut corner = Corner::with(&[], MotionPrefs::REDUCED);
    assert!(corner.bench.says("Link a phone"));
    corner.raise();
    corner.bench.picture("dui133-none");
    assert_eq!(corner.click("Show the code"), Some(Ask::LinkOnPhone));
    corner.point(pos2(9.0, 9.0));
    assert!(corner.state.raised(), "the code stays without the pointer");

    corner.code = Some((Step::Preparing, Duration::from_secs(300)));
    corner.draw();
    assert!(corner.bench.says("Making the code..."));
    assert!(!corner.bench.says("Show the code"));
    corner.code = Some((Step::Code(picture()), Duration::from_secs(246)));
    corner.frames(2);
    assert!(
        corner.bench.says("Valid for 4:07 at most"),
        "{}",
        corner.bench.said()
    );
    corner.bench.picture("dui133-code");
    corner.code = Some((Step::Expired, Duration::ZERO));
    corner.draw();
    assert!(corner.bench.says("This code has expired."));
    corner.bench.picture("dui133-expired");
    assert_eq!(corner.click("New code"), Some(Ask::LinkOnPhone));
}

/// DUI133: a code whose modules are too small on the phone is for the dialog.
#[test]
fn test_dui133_a_small_code_is_for_the_dialog() {
    let mut bench = Bench::new(DESIGN, MotionPrefs::REDUCED);
    for (scale, fits) in [(1.0, false), (2.0, true)] {
        bench.scale = scale;
        for _ in 0..2 {
            let on_phone =
                bench.show(|page| phone::fits(page.ui.ctx(), page.grid.unit, &picture()));
            assert!(bench.time < 0.02 || on_phone == fits, "{scale}");
        }
    }
}

/// DUI132: what is not so, or not known, is said; before the first reading there is no phone.
#[test]
fn test_dui132_it_says_only_what_was_read() {
    let mut corner = Corner::with(&TWO, MotionPrefs::REDUCED);
    let told = |corner: &mut Corner, change: &dyn Fn(&mut Reading), words: &str| {
        let before = corner.reading.clone();
        change(corner.reading.as_mut().unwrap());
        corner.draw();
        assert_eq!(corner.bench.said(), "Your phone", "its edge at rest");
        corner.raise();
        assert!(corner.bench.says(words), "{}", corner.bench.said());
        assert!(!corner.bench.says("2 phones linked") && !corner.bench.says("Unlock"));
        corner.bench.picture(&format!("dui132-{}", words.len()));
        corner.reading = before;
        corner.state.put_away();
        corner.point(pos2(9.0, 9.0));
    };
    let off = |read: &mut Reading| {
        read.known
            .values
            .insert("unit.soos-remote", Value::Switch(false));
    };
    told(&mut corner, &off, "The phone companion is off");
    told(
        &mut corner,
        // The companion of root says nothing about the one of the person.
        &|read| {
            read.features.running_as_root = true;
            off(read);
        },
        AS_ROOT,
    );
    told(
        &mut corner,
        &|read| read.phones = None,
        "The linked phones are not known",
    );
    let no_page = |read: &mut Reading| {
        read.known
            .values
            .insert("remote.rp_id", Value::Switch(false));
    };
    told(
        &mut corner,
        &no_page,
        "Run the soos setup again to set up the phone page.",
    );

    corner.reading = None;
    corner.draw();
    assert!(corner.bench.said().is_empty(), "{}", corner.bench.said());
}
