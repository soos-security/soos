//! Contract (GitHub #920.6, matrix DUI158 to DUI160): the settings of the PC wait for one Save. What
//! waits is shown as not saved, the question says every change, and the administrator command gets the
//! list on its standard input.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::panic_in_result_fn,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use soos_gui::draft::{lost_mode_command, save_command, Draft};
use soos_gui::feature_control::{
    FeatureAction, FeatureExecutor, FeatureOutcome, FeaturePaths, ProgramOutput, ProgramRunner,
    SystemFeatureExecutor, SystemProgramRunner,
};
use soos_gui::own_settings::{Asked, CHANGED};
use soos_gui::privileged::{NOT_ALLOWED, PASSWORD_NOT_GIVEN, PKEXEC_PROGRAM, SOOS_ADMIN_PROGRAM};
use soos_gui::settings_state::{done, Acts, Reading, Says, Turn};
use soos_settings::{decode, entry, Answer, Entry, Fact, Value};

use crate::common::reading::reading;

fn row(name: &str) -> &'static Entry {
    entry(name).unwrap()
}

const ON: Value = Value::Switch(true);
const OFF: Value = Value::Switch(false);
const MANY: Value = Value::Number(60);

/// Asks for a change the way the page does.
fn want(reading: &Reading, draft: &mut Draft, name: &str, to: Value) -> Turn {
    let turn = reading.planned(draft).save(row(name), to);
    if let Turn::Draft(to) = &turn {
        draft.want(&reading.known, row(name), to.clone());
    }
    turn
}

/// DUI158: a draft holds what differs from this PC and nothing else, whatever the order.
#[test]
fn test_dui158_a_draft_holds_the_differences() {
    let reading = reading("", "");
    let mut draft = Draft::default();
    want(&reading, &mut draft, "arrival", OFF);
    want(&reading, &mut draft, "flag.gdm.disable", OFF);
    assert!(draft.holds("flag.gdm.disable") && !draft.is_empty());
    let page = reading.planned(&draft);
    assert_eq!(page.known.on("flag.gdm.disable"), Some(false));
    assert_eq!(reading.known.on("flag.gdm.disable"), Some(true));

    want(&reading, &mut draft, "flag.gdm.disable", ON);
    assert!(!draft.holds("flag.gdm.disable"), "it is as before again");
    let changes = draft.changes(&reading.known);
    let arrival = Asked {
        name: "arrival",
        from: reading.known.value("arrival"),
        to: OFF,
    };
    assert_eq!(changes, std::slice::from_ref(&arrival));

    draft.forget(&Asked {
        to: ON,
        ..arrival.clone()
    });
    assert!(!draft.is_empty(), "another value was saved");
    draft.forget(&arrival);
    assert!(draft.is_empty());
}

/// DUI158: what cannot stay on goes with the change, in the same draft, and what the page does not
/// offer never enters.
#[test]
fn test_dui158_what_goes_with_a_change_and_what_is_refused() {
    let file = "[presence]\nabsence_lock = \"on\"\nsonar_enabled = true\n";
    let read = reading(file, "");
    let mut draft = Draft::default();
    let lock = row("presence.absence_lock");
    want(&read, &mut draft, lock.name, OFF);
    assert!(draft.holds(lock.name) && draft.holds("presence.sonar_enabled"));

    // What needs what goes off leaves the draft: it would be saved nowhere.
    let read_only_lock = reading("[presence]\nabsence_lock = \"on\"\n", "");
    let mut draft = Draft::default();
    let wait = "presence.absence_lock_delay_s";
    want(&read_only_lock, &mut draft, wait, Value::Number(20));
    assert!(draft.holds(wait));
    want(&read_only_lock, &mut draft, lock.name, OFF);
    assert!(draft.holds(lock.name) && !draft.holds(wait));

    let mut draft = Draft::default();
    for (name, to) in [
        // It must be measured first.
        ("presence.sonar_enabled", ON),
        // No login file asks for the key.
        ("hwkey.mode", Value::Word("key_only")),
        ("pipeline.rate_limit.max_attempts", Value::Number(9_999)),
        (
            "lost_mode.lock_screen_contact",
            Value::Text("<b>".to_owned()),
        ),
        ("remote.allow_unlock", ON),
        ("flag.lockwidget.disable", OFF),
        ("latch.lost-mode", ON),
    ] {
        let turn = want(&read, &mut draft, name, to);
        assert!(matches!(turn, Turn::No(_)), "{name}: {turn:?}");
    }
    assert!(draft.is_empty());

    let mut root = read;
    root.features.running_as_root = true;
    assert!(matches!(root.save(row("arrival"), OFF), Turn::No(_)));
}

/// DUI158: the question says each change from what is so to what will be; what protects less comes
/// first and says it.
#[test]
fn test_dui158_the_question_says_every_change() {
    let read = reading("", "");
    let mut draft = Draft::default();
    want(&read, &mut draft, "pipeline.rate_limit.max_attempts", MANY);
    want(&read, &mut draft, "rule.network-lock", ON);
    // It can be written once the line above it is on, in the same draft.
    want(&read, &mut draft, "lost_mode.lock_screen_sign", ON);
    want(&read, &mut draft, "flag.disabled", OFF);
    want(
        &read,
        &mut draft,
        "lost_mode.lock_screen_contact",
        Value::Text("Call me".into()),
    );
    let changes = draft.changes(&read.known);
    let told: Vec<String> = changes.iter().map(|c| read.told(&draft, c)).collect();
    assert_eq!(told.len(), 5, "{told:?}");
    let less = told
        .iter()
        .filter(|t| t.starts_with("Protects less."))
        .count();
    assert!(
        told[..less].iter().all(|t| t.starts_with("Protects less.")),
        "{told:?}"
    );
    let says = |part: &str| told.iter().any(|text| text.contains(part));
    for part in [
        "Face unlock: from On to Off.",
        "Protect the Wi-Fi connection: from Off to On.",
        "from nothing to Call me.",
    ] {
        assert!(says(part), "{part}: {told:?}");
    }

    let unknown = Asked {
        name: "arrival",
        from: None,
        to: ON,
    };
    let words = read.told(&draft, &unknown);
    assert!(
        words.contains("soos does not know what it is now"),
        "{words}"
    );
    assert!(words.starts_with("Protects less."), "{words}");
}

/// DUI159: a row of the administrator shows its control on what will be saved, and what its command did
/// is not said a second time.
#[test]
fn test_dui159_the_rows_of_the_administrator() {
    let mut read = reading("[lost_mode]\nlock_screen_sign = true\n", "");
    let tries = read.row(row("pipeline.rate_limit.max_attempts"));
    assert!(matches!(tries.acts, Acts::Number { at: Some(_), .. }));
    assert!(!tries.commands);
    let contact = read.row(row("lost_mode.lock_screen_contact"));
    assert!(
        matches!(contact.acts, Acts::Text { most: 1.., .. }),
        "{contact:?}"
    );

    // The number that means "Automatic" is one step under the lowest one.
    let threads = row("pipeline.inference_intra_threads");
    let Acts::Number { at, range, .. } = read.row(threads).acts else {
        panic!("steps");
    };
    assert_eq!((at, range.least), (Some(0), 0));

    // A paused service would turn it on again.
    let lost = row("latch.lost-mode");
    read.known.values.insert(lost.name, ON);
    assert_eq!(
        read.turn(lost, false),
        Turn::Do(FeatureAction::SetLostMode(false))
    );
    read.known.facts.insert(Fact::ServiceRuns, false);
    assert!(matches!(read.turn(lost, false), Turn::No(_)));
    assert!(matches!(
        read.row(lost).acts,
        Acts::Switch { open: false, .. }
    ));
    assert!(matches!(read.row(lost).says, Says::Note(_)));

    // The half of the service is offered with the row that waits for it.
    let view = reading("", "rp_id = \"x\"\ncamera_view = true\n");
    let halves = view.missing_half(row("remote.camera_view"));
    assert!(halves.iter().any(|half| half.name == "preview.remote_view"));
    let alarm = view.missing_half(row("alarm.armed"));
    assert_eq!(
        alarm.first().map(|half| half.name),
        Some("remote.intruder_alarm")
    );
}

/// What `pkexec` was given, and what it answers.
struct Asks {
    given: Mutex<Vec<(String, Vec<String>, String)>>,
    answer: String,
    code: i32,
}

impl ProgramRunner for Asks {
    fn run(
        &self,
        program: &str,
        args: &[String],
        _: Option<Duration>,
        most: usize,
    ) -> Result<ProgramOutput, String> {
        self.run_with(program, args, "", most)
    }

    fn run_with(
        &self,
        program: &str,
        args: &[String],
        input: &str,
        _: usize,
    ) -> Result<ProgramOutput, String> {
        let call = (program.to_owned(), args.to_vec(), input.to_owned());
        self.given.lock().unwrap().push(call);
        Ok(ProgramOutput {
            success: self.code == 0,
            code: Some(self.code),
            stdout: self.answer.clone().into_bytes(),
        })
    }
}

/// Runs `action` where the command prints `answer` and ends with `code`.
fn runs(action: FeatureAction, answer: &str, code: i32) -> (Result<(), String>, Arc<Asks>) {
    let dir = tempfile::tempdir().unwrap();
    let runner = Arc::new(Asks {
        given: Mutex::default(),
        answer: answer.to_owned(),
        code,
    });
    let paths = FeaturePaths {
        etc_dir: dir.path().to_path_buf(),
        network_lock_rule: dir.path().join("rule"),
        network_lock_rfkill: dir.path().join("rfkill"),
        daemon_config: dir.path().join("daemon.toml"),
        remote_config: None,
        running_as_root: false,
        uid: 1000,
    };
    let outcome = SystemFeatureExecutor::new(paths, runner.clone()).execute(action);
    let FeatureOutcome::Applied { result, .. } = outcome else {
        panic!("a change");
    };
    (result, runner)
}

fn tries() -> Asked {
    Asked {
        name: "pipeline.rate_limit.max_attempts",
        from: Some(MANY),
        to: Value::Number(20),
    }
}

fn no_face() -> Asked {
    Asked {
        name: "arrival",
        from: Some(OFF),
        to: ON,
    }
}

/// DUI160: one password for the whole list, which is on standard input and in no argument; the word of
/// a lower protection is there only when a change lowers one.
#[test]
fn test_dui160_the_list_goes_to_one_command() {
    let asked = vec![tries(), no_face()];
    let (result, runner) = runs(
        FeatureAction::SaveSystem(asked.clone()),
        "soos-settings: saved\n",
        0,
    );
    assert_eq!(result, Ok(()));
    let given = runner.given.lock().unwrap();
    let [(program, args, input)] = &given[..] else {
        panic!("one question: {given:?}");
    };
    assert_eq!(program, PKEXEC_PROGRAM);
    let command = [
        SOOS_ADMIN_PROGRAM,
        "settings",
        "apply",
        "--lower-protection",
    ];
    assert_eq!(args[..], command);
    assert_eq!(decode(input), Some(asked));

    let (_, args) = save_command(&[tries()]);
    assert_eq!(args[..], command[..3], "fewer tries protect more");
    let (_, runner) = runs(FeatureAction::SetLostMode(true), "", 0);
    let (_, args) = lost_mode_command(true);
    assert_eq!(args[..], [SOOS_ADMIN_PROGRAM, "lost-mode", "arm"]);
    assert_eq!(runner.given.lock().unwrap()[0].1, args);
    assert_eq!(lost_mode_command(false).1[2], "clear");
}

/// DUI160: every answer has its words. Only "saved" is a success, whatever the exit code, and no
/// answer at all is not one.
#[test]
fn test_dui160_every_answer_is_said() {
    let save = |answer: &str, code| runs(FeatureAction::SaveSystem(vec![tries()]), answer, code).0;
    let why = || "the reason".to_owned();
    for (answer, part) in [
        (Answer::Changed, CHANGED),
        (Answer::Lowers, CHANGED),
        (Answer::NoKey, "no registered security key"),
        (Answer::Busy, "Try again in a moment"),
        (Answer::Refused(why()), "does not accept this (the reason)"),
        (Answer::Failed(why()), "Nothing was saved: the reason"),
        (Answer::PutBack(why()), "as before"),
        (
            Answer::NotPutBack(why()),
            "not everything could be put back",
        ),
    ] {
        let said = save(&format!("{}\n", answer.line()), 0).unwrap_err();
        assert!(said.contains(part), "{answer:?}: {said}");
    }
    assert_eq!(save("soos-settings: saved-paused\n", 0), Ok(()));
    assert_eq!(save("", 126), Err(PASSWORD_NOT_GIVEN.to_owned()));
    assert_eq!(save("", 127), Err(NOT_ALLOWED.to_owned()));
    // An older soos-admin knows no such command.
    for (answer, code) in [("", 0), ("", 2), ("saved\n", 0)] {
        assert!(save(answer, code).unwrap_err().contains("Update soos"));
    }
    let one = done(FeatureAction::SaveSystem(vec![no_face()]));
    assert_eq!(one, "Unlock when I arrive is on");
    let two = done(FeatureAction::SaveSystem(vec![no_face(), tries()]));
    assert_eq!(two, "Saved, 2 changes");
}

/// DUI160: the real runner gives the input to the program and closes it, also when the program does not
/// read it.
#[test]
fn test_dui160_the_input_reaches_the_program() {
    let runner = SystemProgramRunner;
    let text = "a list\n".repeat(500);
    let ran = runner.run_with("/usr/bin/cat", &[], &text, 8_192).unwrap();
    assert!(ran.success);
    assert_eq!(ran.stdout, text.as_bytes());
    let ran = runner.run_with("/usr/bin/false", &[], &text, 16).unwrap();
    assert!(!ran.success);
}
