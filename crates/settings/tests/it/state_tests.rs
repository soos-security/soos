//! What a row shows, from everything together (DUI53).

use soos_settings::{
    entries, entry, read_daemon, read_lights, read_remote, Account, Blocks, Condition, Entry, Fact,
    Known, State, Value, SECTIONS,
};

/// A PC where nobody changed anything, and nothing is known of it but its files.
fn fresh() -> Known {
    let account = Account {
        uid: 1000,
        name: "alice",
    };
    let mut known = Known::default();
    known.values.extend(read_daemon("", &account));
    known.values.extend(read_remote("rp_id = \"pc\""));
    known.values.extend(read_lights(""));
    known
}

/// Turns a row on or off, whatever its control.
fn turn(known: &mut Known, name: &'static str, on: bool) {
    if name == "arrival" {
        for part in [
            "flag.presence.disable",
            "presence.enabled",
            "account.arrival",
        ] {
            known.values.insert(part, Value::Switch(on));
        }
        return;
    }
    let row = entry(name).unwrap();
    let value = match row.choices() {
        [never, .., last] if never.title == "Never" => if on { last } else { never }.value.clone(),
        _ => Value::Switch(on),
    };
    known.values.insert(name, value);
}

/// Makes a condition so, or not so.
fn make(known: &mut Known, condition: Condition, so: bool) {
    match condition {
        Condition::On(name) => turn(known, name, so),
        Condition::Off(name) => turn(known, name, !so),
        Condition::OneOf(name, words) => {
            let other = entry(name)
                .unwrap()
                .choices()
                .iter()
                .find(|choice| !matches!(choice.value, Value::Word(w) if words.contains(&w)));
            let value = match other {
                _ if so => Value::Word(words[0]),
                Some(other) => other.value.clone(),
                None => Value::Text("/dev/v4l/by-id/usb-camera".to_owned()),
            };
            known.values.insert(name, value);
        }
        Condition::OffOr(name, fact) => {
            turn(known, name, !so);
            known.facts.insert(fact, so);
        }
        Condition::Fact(fact) => {
            known.facts.insert(fact, so);
        }
    }
}

/// Forgets what a condition is about.
fn forget(known: &mut Known, condition: Condition) {
    match condition {
        Condition::On("arrival") => {
            turn(known, "arrival", true);
            known.values.remove("account.arrival");
        }
        Condition::On(name) | Condition::Off(name) | Condition::OneOf(name, _) => {
            known.values.remove(name);
        }
        Condition::OffOr(name, fact) => {
            turn(known, name, true);
            known.facts.remove(&fact);
        }
        Condition::Fact(fact) => {
            known.facts.remove(&fact);
        }
    }
}

/// A PC where every need of `row` is met.
fn ready(row: &Entry) -> Known {
    let mut known = fresh();
    for need in row.needs {
        make(&mut known, need.on, true);
    }
    known
}

/// DUI53: each need, one by one. While it is not met, a row that is on says why it does not
/// work, and a row that is off says what it needs; while it is not known, nothing is said.
#[test]
fn test_dui53_each_need_is_said_when_it_is_missing_and_only_then() {
    let mut needs = 0;
    for row in entries() {
        for need in row.needs {
            needs += 1;
            let mut known = ready(row);
            if row.off().is_some() {
                turn(&mut known, row.name, true);
                let on = known.value(row.name).unwrap();
                assert_eq!(known.state(row), State::Is(on.clone()), "{}", row.name);
                make(&mut known, need.on, false);
                assert_eq!(
                    known.state(row),
                    State::Paused {
                        value: on.clone(),
                        why: need.paused,
                        command: need.command,
                    },
                    "{}",
                    row.name
                );
                forget(&mut known, need.on);
                assert_eq!(known.met(need), None);
                assert_eq!(known.state(row), State::Is(on), "{}", row.name);
            }

            let mut known = ready(row);
            if row.off().is_some() {
                turn(&mut known, row.name, false);
            }
            let value = known.value(row.name);
            assert!(!matches!(known.state(row), State::Closed { .. }));
            make(&mut known, need.on, false);
            let state = known.state(row);
            if need.blocks == Blocks::Row {
                assert_eq!(
                    state,
                    State::Closed {
                        value,
                        why: need.missing,
                        command: need.command,
                    },
                    "{}",
                    row.name
                );
            } else {
                assert!(!matches!(state, State::Closed { .. }), "{}", row.name);
            }
        }
    }
    assert!(needs > 150, "{needs} needs");
}

/// DUI53: turning a row off is never kept from the person; turning it on is, as long as what it
/// needs is known to be missing.
#[test]
fn test_dui53_a_row_can_always_be_turned_off() {
    for row in entries() {
        let Some(off) = row.off() else { continue };
        let mut known = fresh();
        for need in row.needs {
            make(&mut known, need.on, false);
        }
        assert!(known.blocked(row, &off).is_none(), "{}", row.name);
        let on = Value::Switch(true);
        if off == Value::Switch(false) && row.needs.iter().any(|n| n.blocks == Blocks::Row) {
            assert!(known.blocked(row, &on).is_some(), "{}", row.name);
        }
    }
}

/// DUI53: the two modes that require the key stay closed until everything they need is known to
/// be there; the two others do not.
#[test]
fn test_dui53_a_mode_that_requires_the_key_waits_for_all_it_needs() {
    let row = entry("hwkey.mode").unwrap();
    let mut known = fresh();
    known.values.insert("flag.disabled", Value::Switch(true));
    for mode in ["key_and_face", "key_only"] {
        assert_eq!(
            known.blocked(row, &Value::Word(mode)).map(|n| n.missing),
            Some("Needs a registered key"),
            "not known counts as missing"
        );
    }
    for mode in ["off", "fallback"] {
        assert!(known.blocked(row, &Value::Word(mode)).is_none());
    }
    for (fact, next) in [
        (
            Fact::KeyRegistered,
            Some("Needs the file 50-soos-hwkey-fido2.conf"),
        ),
        (Fact::KeyAccess, Some("Needs a line in the login files")),
        (Fact::KeyLoginLine, None),
    ] {
        known.facts.insert(fact, true);
        let need = known.blocked(row, &Value::Word("key_and_face"));
        assert_eq!(need.map(|n| n.missing), next);
    }
    known.values.insert("flag.disabled", Value::Switch(false));
    let need = known.blocked(row, &Value::Word("key_only"));
    assert_eq!(need.map(|n| n.missing), Some("Needs Face unlock"));
}

/// DUI53: the words of the design, for the needs that it names.
#[test]
fn test_dui53_the_words_of_a_missing_need_are_those_of_the_design() {
    let why = |name: &'static str, on: bool, missing: Condition| {
        let row = entry(name).unwrap();
        let mut known = ready(row);
        turn(&mut known, name, on);
        make(&mut known, missing, false);
        match known.state(row) {
            State::Paused { why, .. } if on => why,
            State::Closed { why, .. } if !on => why,
            other => panic!("{name}: {other:?}"),
        }
    };
    for (name, on, missing, words) in [
        (
            "presence.absence_lock",
            true,
            Condition::On("arrival"),
            "Paused: Unlock when I arrive is off",
        ),
        (
            "presence.sonar_enabled",
            true,
            Condition::Fact(Fact::SonarReady),
            "Paused: not calibrated",
        ),
        (
            "presence.presence_intent",
            false,
            Condition::Fact(Fact::EyeModel),
            "Needs the eye model",
        ),
        (
            "flag.gdm.disable",
            true,
            Condition::Fact(Fact::GdmCallsSoos),
            "On, not set up",
        ),
        (
            "hwkey.lock_on_removal",
            true,
            Condition::Fact(Fact::KeyArmed),
            "On, not active",
        ),
        (
            "remote.allow_unlock",
            false,
            Condition::On("remote.rp_id"),
            "Run the soos setup again to set up the phone page.",
        ),
        (
            "proximity.gate",
            true,
            Condition::Fact(Fact::BluetoothWorks),
            "Ignored now: Bluetooth is off. Your face unlocks without the phone.",
        ),
        (
            "remote.password_alerts",
            true,
            Condition::Fact(Fact::JournalReadable),
            "This account cannot read the system journal. Add it to the group systemd-journal, \
             then sign out and back in.",
        ),
        (
            "remote.password_alerts",
            true,
            Condition::Fact(Fact::LockScreenWatched),
            "Your lock screen is not watched",
        ),
        (
            "alarm.armed",
            true,
            Condition::On("flag.disabled"),
            "Armed, but soos is turned off on this PC",
        ),
        (
            "alarm.armed",
            false,
            Condition::Fact(Fact::AlarmOnLockScreen),
            "Not available on the GNOME lock screen yet.",
        ),
        (
            "unit.soos-lights",
            false,
            Condition::On("alarm.armed"),
            "Needs the intruder alarm",
        ),
        (
            "flag.lockwidget.disable",
            true,
            Condition::Fact(Fact::CardOnLockScreen),
            "Only for GNOME and KDE",
        ),
        (
            "lock-eyes.enabled",
            true,
            Condition::Fact(Fact::Quickshell),
            "quickshell was not found. The eyes show only on a quickshell lock screen.",
        ),
    ] {
        assert_eq!(why(name, on, missing), words);
    }
}

/// DUI53: "Unlock when I arrive" is on only when the PC, the service and the account agree, and
/// it is unknown until the account was read, unless something already turns it off.
#[test]
fn test_dui53_arrival_is_on_only_when_all_agree() {
    let mut known = fresh();
    assert_eq!(known.value("arrival"), None);
    known
        .values
        .insert("flag.presence.disable", Value::Switch(true));
    assert_eq!(known.on("arrival"), None, "the account was not read");
    known.values.insert("account.arrival", Value::Switch(true));
    assert_eq!(known.on("arrival"), Some(true));
    for part in [
        "flag.presence.disable",
        "presence.enabled",
        "account.arrival",
    ] {
        let mut known = known.clone();
        known.values.insert(part, Value::Switch(false));
        assert_eq!(known.on("arrival"), Some(false), "{part}");
        known.values.remove("account.arrival");
        if part != "account.arrival" {
            assert_eq!(known.on("arrival"), Some(false), "{part}");
        }
    }
}

/// DUI53: a row says Unknown when it was not read, and keeps its value when it is closed.
#[test]
fn test_dui53_a_row_that_was_not_read_is_unknown() {
    let row = entry("auth.elevation").unwrap();
    assert_eq!(Known::default().state(row), State::Unknown);
    let plain = entry("phones.link").unwrap();
    assert_eq!(Known::default().state(plain), State::Plain);

    let dwell = entry("presence.attention_dwell_ms").unwrap();
    let mut known = fresh();
    known
        .values
        .insert("presence.attention_dwell_ms", Value::Number(700));
    let State::Closed { value, why, .. } = known.state(dwell) else {
        panic!("closed while the attention is off");
    };
    assert_eq!(value, Some(Value::Number(700)));
    assert_eq!(why, "Needs I must look at the screen");
}

/// DUI53: a row that this PC has no use for is not on the page, and neither is one that may be.
#[test]
fn test_dui53_the_gnome_row_is_there_only_with_gdm() {
    let row = entry("flag.gdm.disable").unwrap();
    let mut known = fresh();
    assert!(!known.has_row(row));
    known.facts.insert(Fact::GdmUsed, true);
    assert!(known.has_row(row));
    assert!(known.has_row(entry("flag.disabled").unwrap()));
}

/// DUI53: the word beside each section, and none while it is not known.
#[test]
fn test_dui53_the_word_beside_a_section() {
    let word = |known: &Known, title: &str| {
        let section = SECTIONS.iter().find(|s| s.title == title).unwrap();
        known.section_state(section)
    };
    for section in &SECTIONS {
        assert_eq!(Known::default().section_state(section), None);
    }
    let mut known = fresh();
    assert_eq!(word(&known, "Security key"), Some("Off"));
    for (mode, words) in [
        ("fallback", "Backup"),
        ("key_and_face", "Key and face"),
        ("key_only", "Key only"),
    ] {
        known.values.insert("hwkey.mode", Value::Word(mode));
        assert_eq!(word(&known, "Security key"), Some(words));
    }
    known.values.insert("hwkey.mode", Value::Word("off"));

    turn(&mut known, "flag.disabled", true);
    assert_eq!(word(&known, "Unlocking"), Some("On"));
    known.facts.insert(Fact::ServiceRuns, false);
    assert_eq!(word(&known, "Unlocking"), Some("Off"), "nothing unlocks");
    known.facts.insert(Fact::ServiceRuns, true);
    turn(&mut known, "latch.lost-mode", true);
    assert_eq!(word(&known, "Unlocking"), Some("Lost mode is on"));
    turn(&mut known, "latch.lost-mode", false);
    turn(&mut known, "flag.disabled", false);
    assert_eq!(word(&known, "Unlocking"), Some("Off"));
    turn(&mut known, "flag.disabled", true);

    assert_eq!(word(&known, "Auto-lock"), Some("Off"));
    turn(&mut known, "arrival", true);
    turn(&mut known, "presence.absence_lock", true);
    assert_eq!(word(&known, "Auto-lock"), Some("On"));
    turn(&mut known, "arrival", false);
    assert_eq!(word(&known, "Auto-lock"), Some("Off"), "it is paused");

    turn(&mut known, "unit.soos-remote", false);
    assert_eq!(word(&known, "Phone"), Some("Off"));
    assert_eq!(word(&known, "Alerts and view"), Some("Off"));
    turn(&mut known, "unit.soos-remote", true);
    assert_eq!(word(&known, "Phone"), None, "the phones were not read");
    known.facts.insert(Fact::PhoneLinked, false);
    assert_eq!(word(&known, "Phone"), Some("Not linked"));
    known.facts.insert(Fact::PhoneLinked, true);
    assert_eq!(word(&known, "Phone"), Some("Linked"));
    turn(&mut known, "remote.password_alerts", true);
    assert_eq!(word(&known, "Alerts and view"), Some("On"));

    turn(&mut known, "alarm.armed", true);
    turn(&mut known, "remote.ring", true);
    assert_eq!(word(&known, "Protection"), None, "it cannot ring yet");
    turn(&mut known, "remote.intruder_alarm", true);
    assert_eq!(word(&known, "Protection"), Some("Armed"));
}
