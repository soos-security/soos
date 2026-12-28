//! What goes with a change (DUI54), the rules about two values (DUI55), and what lowers a
//! protection (DUI56).

use std::collections::BTreeSet;

use soos_settings::{
    entries, entry, read_daemon, read_remote, Account, Change, Entry, Fact, Known, Value, Weaker,
};

const ME: Account<'_> = Account {
    uid: 1000,
    name: "alice",
};

/// A PC with these lines in `daemon.toml` and in `remote.toml`.
fn pc(daemon: &str, remote: &str) -> Known {
    let mut known = Known::default();
    known.values.extend(read_daemon(daemon, &ME));
    known.values.extend(read_remote(remote));
    known
}

fn row(name: &str) -> &'static Entry {
    entry(name).unwrap()
}

/// Everything written off with `name`, by name.
fn off_with(known: &Known, name: &str, to: &Value) -> Vec<&'static str> {
    known
        .follows(row(name), to)
        .into_iter()
        .map(|change| {
            assert_eq!(Some(&change.to), row(change.name).off().as_ref());
            change.name
        })
        .collect()
}

/// DUI54: each line of "What goes off together", from a PC where all of it is on.
#[test]
fn test_dui54_what_cannot_stay_on_alone_goes_off_in_the_same_change() {
    let known = pc(
        "[presence]\nabsence_lock = \"on\"\nsonar_enabled = true\n\
         [hwkey]\nmode = \"key_and_face\"\nplain_stick = true\n\
         [preview]\nenabled = true\nremote_view = true\nallowed_uids = [1000]\n\
         [dispatcher]\nconnection_timeout_ms = 5000",
        "password_alerts = true\npush_notifications = true\noffline_alerts = true\n\
         ring = true\nintruder_alarm = true\ncamera_view = true\ncamera_view_funnel = true\n\
         allow_funnel = true\nlocate = \"on_request\"\nlocate_funnel = true",
    );
    let off = Value::Switch(false);
    let lines: [(&str, Value, &[&str]); 11] = [
        (
            "presence.absence_lock",
            off.clone(),
            &["presence.sonar_enabled"],
        ),
        ("hwkey.mode", Value::Word("off"), &["hwkey.plain_stick"]),
        (
            "hwkey.mode",
            Value::Word("fallback"),
            &["hwkey.plain_stick"],
        ),
        (
            "hwkey.mode",
            Value::Word("key_only"),
            &["hwkey.plain_stick"],
        ),
        ("hwkey.mode", Value::Word("key_and_face"), &[]),
        (
            "remote.password_alerts",
            off.clone(),
            &[
                "remote.push_notifications",
                "remote.offline_alerts",
                "remote.intruder_alarm",
            ],
        ),
        (
            "remote.push_notifications",
            off.clone(),
            &["remote.offline_alerts"],
        ),
        ("remote.ring", off.clone(), &["remote.intruder_alarm"]),
        (
            "remote.camera_view",
            off.clone(),
            &["remote.camera_view_funnel", "preview.remote_view"],
        ),
        (
            "remote.allow_funnel",
            off.clone(),
            &["remote.camera_view_funnel", "remote.locate_funnel"],
        ),
        ("remote.locate", off, &["remote.locate_funnel"]),
    ];
    let mut parents = BTreeSet::new();
    for (name, to, children) in &lines {
        assert_eq!(off_with(&known, name, to), *children, "{name}");
        parents.insert(*name);
    }
    let with_children: BTreeSet<_> = entries()
        .filter(|row| !row.also_off.is_empty())
        .map(|row| row.name)
        .collect();
    assert_eq!(parents, with_children, "every line has its test");
}

/// DUI54: a child that is off already is not written again, one that is not known is, and
/// turning the parent on turns nothing on.
#[test]
fn test_dui54_a_parent_never_turns_a_child_on() {
    let known = pc("", "");
    for parent in entries().filter(|row| !row.also_off.is_empty()) {
        let off = parent.off().unwrap();
        assert_eq!(known.follows(parent, &off), [], "{}", parent.name);
        assert_eq!(
            off_with(&Known::default(), parent.name, &off),
            parent.also_off,
            "not known"
        );
        let on = Value::Switch(true);
        if parent.accepts(&on) {
            assert_eq!(known.follows(parent, &on), [], "{}", parent.name);
        }
    }
}

/// DUI54: a child that has children itself takes them along, and each of them has a title, so
/// that the page can say "Also turned off".
#[test]
fn test_dui54_the_children_of_a_child_are_in_the_list() {
    for parent in entries() {
        for name in parent.also_off {
            let child = row(name);
            assert!(!child.title.is_empty(), "{name}");
            assert!(child.off().is_some(), "{name}");
            for grandchild in child.also_off {
                assert!(parent.also_off.contains(grandchild), "{}", parent.name);
            }
        }
    }
}

/// DUI54: turning off what the lock by the camera needs asks first, while that lock is on.
#[test]
fn test_dui54_turning_off_what_the_camera_lock_needs_asks_first() {
    let off = Value::Switch(false);
    let mut known = pc("[presence]\nabsence_lock = \"on\"", "");
    for name in ["flag.disabled", "arrival"] {
        for part in ["flag.disabled", "flag.presence.disable", "account.arrival"] {
            known.values.insert(part, Value::Switch(true));
        }
        let asked: Vec<_> = known
            .questions(row(name), &off)
            .iter()
            .map(|q| q.text)
            .collect();
        assert_eq!(
            asked,
            ["This also stops locking this PC when you leave the camera."]
        );
        let mut without = known.clone();
        without
            .values
            .insert("presence.absence_lock", Value::Switch(false));
        assert!(without.questions(row(name), &off).is_empty(), "{name}");
    }
}

/// DUI54: the phone loses the camera with the view of the account.
#[test]
fn test_dui54_turning_off_the_view_of_the_account_asks_while_the_phone_uses_it() {
    let daemon = "[preview]\nenabled = true\nallowed_uids = [1000]";
    let view = row("preview.allowed_uids");
    let asked = |known: &Known| {
        let questions = known.questions(view, &Value::Switch(false));
        questions.iter().map(|q| q.text).collect::<Vec<_>>()
    };
    assert_eq!(
        asked(&pc(daemon, "camera_view = true")),
        ["Your phone will not see the camera any more."]
    );
    assert!(asked(&pc(daemon, "")).is_empty());
}

/// DUI54: lost mode would turn itself on when soos sees no password any more, so the app offers
/// to stop its delay.
#[test]
fn test_dui54_lost_mode_is_offered_never_when_soos_stops_seeing_passwords() {
    let known = pc("[lost_mode]\nauto_arm_after_hours = 72", "");
    let off = Value::Switch(false);
    for name in ["flag.disabled", "flag.gdm.disable"] {
        let offers = known.offers(row(name), &off);
        assert_eq!(offers.len(), 1, "{name}");
        assert_eq!(
            offers[0].say,
            "soos will no longer see your passwords and would turn lost mode on by itself. Set \
             this to Never?"
        );
        assert_eq!(
            offers[0].change,
            Some(Change {
                name: "lost_mode.auto_arm_after_hours",
                to: Value::Number(0),
            })
        );
        assert!(known.offers(row(name), &Value::Switch(true)).is_empty());
        assert!(pc("", "").offers(row(name), &off).is_empty());
    }
}

/// DUI55: face checks per minute and the time between two looks, both ways, with the rule of the
/// service: the looks of one minute, rounded up, plus five.
#[test]
fn test_dui55_a_short_look_needs_enough_face_checks() {
    let interval = row("presence.scan_interval_ms");
    let checks = row("pipeline.rate_limit.max_attempts");
    let known = pc("", "");
    let offers = known.offers(interval, &Value::Number(1000));
    assert_eq!(
        offers[0].say,
        "With a check every 1 s, allow at least 65 face checks per minute."
    );
    assert_eq!(
        offers[0].change,
        Some(Change {
            name: "pipeline.rate_limit.max_attempts",
            to: Value::Number(66),
        }),
        "the first number offered from 65"
    );
    assert!(known.offers(interval, &Value::Number(2000)).is_empty());

    let offers = known.offers(checks, &Value::Number(10));
    assert_eq!(
        offers[0].say,
        "With a check every 2 s, allow at least 35 face checks per minute."
    );
    assert_eq!(
        offers[0].change,
        Some(Change {
            name: "presence.scan_interval_ms",
            to: Value::Number(12_000),
        })
    );
    assert!(known.offers(checks, &Value::Number(36)).is_empty());

    // Whatever is offered is enough: no second offer follows.
    for seconds in 1..=60 {
        let to = Value::Number(seconds * 1000);
        for offer in known.offers(interval, &to) {
            let mut then = known.clone();
            then.values.insert(interval.name, to.clone());
            let change = offer.change.unwrap();
            assert!(row(change.name).accepts(&change.to));
            then.values.insert(change.name, change.to.clone());
            assert!(then.offers(interval, &to).is_empty(), "{seconds} s");
            assert!(then.offers(checks, &change.to).is_empty(), "{seconds} s");
        }
    }
    for number in (6..=120).step_by(2) {
        let to = Value::Number(number);
        for offer in known.offers(checks, &to) {
            let change = offer.change.unwrap();
            assert!(row(change.name).accepts(&change.to));
            let mut then = known.clone();
            then.values.insert(checks.name, to.clone());
            then.values.insert(change.name, change.to);
            assert!(then.offers(checks, &to).is_empty(), "{number}");
        }
    }
}

/// DUI55: the same rule when the service counts over another time than one minute.
#[test]
fn test_dui55_the_rule_follows_the_time_of_this_pc() {
    let known = pc("[pipeline.rate_limit]\nwindow_duration_secs = 300", "");
    let interval = row("presence.scan_interval_ms");
    let checks = row("pipeline.rate_limit.max_attempts");
    assert_eq!(known.title(checks), "Face checks in 300 seconds");
    let offers = known.offers(interval, &Value::Number(2000));
    assert_eq!(
        offers[0].say,
        "With a check every 2 s, allow at least 155 face checks in 300 seconds."
    );
    assert_eq!(offers[0].change, None, "more than the page offers");
    assert_eq!(pc("", "").title(checks), "Face checks per minute");
}

/// DUI55: "Refused photos before the password" shows the sum of two keys and writes the
/// difference; the other row changes and the sum stays.
#[test]
fn test_dui55_the_sum_of_refused_photos_stays_when_the_other_row_changes() {
    let free = row("pipeline.face_backoff.free_vetoes");
    let more = row("pipeline.face_backoff.password_required_vetoes");
    let known = pc("", "");
    assert_eq!(known.shown(more, &Value::Number(7)), "10");
    let follows = |known: &Known, to: i64| known.follows(free, &Value::Number(to));
    let writes = |to: i64| {
        vec![Change {
            name: more.name,
            to: Value::Number(to),
        }]
    };
    assert_eq!(follows(&known, 5), writes(5));
    assert_eq!(follows(&known, 0), writes(10));
    assert_eq!(follows(&known, 10), writes(1), "never below one");
    assert_eq!(follows(&known, 3), [], "nothing changes");
    let known = pc(
        "[pipeline.face_backoff]\nfree_vetoes = 10\npassword_required_vetoes = 15",
        "",
    );
    assert_eq!(follows(&known, 0), writes(20), "never above twenty");
    // A number that the page does not offer is never changed by another row.
    let known = pc(
        "[pipeline.face_backoff]\nfree_vetoes = 3\npassword_required_vetoes = 40",
        "",
    );
    assert_eq!(follows(&known, 5), []);
    assert_eq!(known.shown(more, &Value::Number(40)), "43");
}

/// DUI55: the key needs five seconds for a request, written with its mode; while a mode is on,
/// less is not offered.
#[test]
fn test_dui55_a_mode_of_the_key_brings_the_time_it_needs() {
    let mode = row("hwkey.mode");
    let timeout = row("dispatcher.connection_timeout_ms");
    let known = pc("", "");
    for word in ["fallback", "key_and_face", "key_only"] {
        assert_eq!(
            known.follows(mode, &Value::Word(word)),
            [Change {
                name: timeout.name,
                to: Value::Number(5000),
            }]
        );
        let enough = pc("[dispatcher]\nconnection_timeout_ms = 7000", "");
        assert_eq!(enough.follows(mode, &Value::Word(word)), []);
        let on = pc(&format!("[hwkey]\nmode = \"{word}\""), "");
        assert_eq!(on.range(timeout).unwrap().least, 5000);
    }
    assert_eq!(known.follows(mode, &Value::Word("off")), []);
    assert_eq!(known.range(timeout).unwrap().least, 500);
}

/// DUI55: the first pause is never above the longest, and the requests are always more than those
/// kept for the administrator.
#[test]
fn test_dui55_a_range_agrees_with_the_keys_without_a_row() {
    let first = row("pipeline.face_backoff.base_cooldown_secs");
    let requests = row("dispatcher.max_concurrent_connections");
    let known = pc("", "");
    assert_eq!(known.range(first), first.range());
    assert_eq!(known.range(requests), requests.range());
    assert_eq!(known.sentence(first), first.sentence);

    let known = pc(
        "[pipeline.face_backoff]\nmax_cooldown_secs = 600\n\
         [peer_limits]\nreserved_root_connections = 6",
        "",
    );
    assert_eq!(known.range(first).unwrap().most, 600);
    assert_eq!(
        known.sentence(first),
        "Then longer each time, up to 10 minutes."
    );
    assert_eq!(known.range(requests).unwrap().least, 7);
    let known = pc("[pipeline.face_backoff]\nmax_cooldown_secs = 90", "");
    assert_eq!(known.sentence(first), "Then longer each time, up to 90 s.");
}

/// DUI56: the two values decide, never a mark: of two values of one row, at most one direction
/// lowers, a value never lowers from itself, and a row that protects nothing never does.
#[test]
fn test_dui56_the_two_values_say_whether_a_protection_is_lowered() {
    for row in entries() {
        let numbers = row.range().into_iter().flat_map(|range| {
            let step = usize::try_from(range.step).unwrap();
            (range.least..=range.most).step_by(step).map(Value::Number)
        });
        let offered: Vec<Value> = [Value::Switch(true), Value::Switch(false)]
            .into_iter()
            .chain(row.choices().iter().map(|choice| choice.value.clone()))
            .chain(numbers)
            .filter(|value| row.accepts(value))
            .collect();
        for from in &offered {
            assert!(!row.lowers(Some(from), from), "{}", row.name);
            for to in &offered {
                let (down, up) = (row.lowers(Some(from), to), row.lowers(Some(to), from));
                match row.weaker {
                    Weaker::Neither => assert!(!down && !up),
                    // Two words that protect against different things.
                    Weaker::Order(lines)
                        if lines.iter().any(|words| {
                            [from, to]
                                .iter()
                                .all(|v| matches!(v, Value::Word(w) if words.contains(w)))
                        }) =>
                    {
                        assert_eq!(down && up, from != to, "{}", row.name);
                    }
                    _ => assert_eq!(down != up, from != to, "{}", row.name),
                }
            }
        }
        // Not known: only the most protective value is sure not to lower anything.
        let sure = offered.iter().filter(|to| !row.lowers(None, to)).count();
        if row.weaker == Weaker::Neither {
            assert_eq!(sure, offered.len());
        } else if !offered.is_empty() {
            assert_eq!(sure, 1, "{}", row.name);
        }
    }
}

/// DUI56: one line for each way of comparing, and the values that the page does not offer.
#[test]
fn test_dui56_examples() {
    let number = Value::Number;
    let other = |text: &str| Value::Other(text.to_owned());
    let word = Value::Word;
    for (name, from, to, lowers) in [
        (
            "auth.elevation",
            Value::Switch(false),
            Value::Switch(true),
            true,
        ),
        (
            "presence.absence_lock",
            Value::Switch(true),
            Value::Switch(false),
            true,
        ),
        (
            "pipeline.thresholds.match_threshold",
            number(50),
            number(49),
            true,
        ),
        (
            "pipeline.thresholds.match_threshold",
            number(50),
            number(51),
            false,
        ),
        // A value finer than the page: compared as it is.
        (
            "pipeline.thresholds.match_threshold",
            other("0.505"),
            number(50),
            true,
        ),
        (
            "pipeline.thresholds.match_threshold",
            other("0.505"),
            number(51),
            false,
        ),
        // Outside the page.
        (
            "pipeline.thresholds.pad_threshold",
            number(30),
            number(50),
            false,
        ),
        (
            "pipeline.rate_limit.max_attempts",
            number(200),
            number(120),
            false,
        ),
        (
            "pipeline.rate_limit.max_attempts",
            number(41),
            number(42),
            true,
        ),
        (
            "lost_mode.auto_arm_after_hours",
            number(24),
            number(0),
            true,
        ),
        (
            "lost_mode.auto_arm_after_hours",
            number(0),
            number(720),
            false,
        ),
        (
            "lost_mode.auto_arm_after_hours",
            number(48),
            number(72),
            true,
        ),
        ("hwkey.mode", word("key_and_face"), word("key_only"), true),
        ("hwkey.mode", word("off"), word("fallback"), true),
        ("hwkey.mode", word("off"), word("key_only"), false),
        (
            "remote.device_bound_actions",
            word("unlock"),
            word("camera"),
            true,
        ),
        (
            "remote.device_bound_actions",
            word("none"),
            word("unlock"),
            false,
        ),
        // A word that cannot be compared may hide anything.
        ("proximity.gate", other("always"), word("off"), true),
        (
            "proximity.gate",
            other("always"),
            word("face_and_presence"),
            false,
        ),
        ("pipeline.idle_timeout_secs", number(10), number(120), false),
    ] {
        assert_eq!(
            row(name).lowers(Some(&from), &to),
            lowers,
            "{name}: {from:?} to {to:?}"
        );
    }
}

/// DUI56: what the ticket names always asks before it is turned on, with an own question that
/// says who can then do what; turning it off, or leaving it on, asks nothing.
#[test]
fn test_dui56_what_opens_this_pc_to_others_asks_first() {
    let mut asked = Vec::new();
    for row in entries() {
        let on = Value::Switch(true);
        let off = Value::Switch(false);
        if !row.accepts(&on) {
            continue;
        }
        let mut known = Known::default();
        known.values.insert(row.name, off.clone());
        let questions = known.questions(row, &on);
        for question in &questions {
            assert!(question.title.len() > 10 && question.text.ends_with(['.', '?']));
        }
        if !questions.is_empty() {
            asked.push(row.name);
        }
        known.values.insert(row.name, on.clone());
        assert!(known.questions(row, &on).is_empty(), "{}", row.name);
        // A row that opens something asks again while its present value is not known.
        if !questions.is_empty() {
            assert!(!Known::default().questions(row, &on).is_empty());
        }
    }
    assert_eq!(
        asked,
        [
            "auth.elevation",
            "presence.sonar_enabled",
            "remote.allow_funnel",
            "remote.allow_lock_funnel",
            "remote.allow_unlock",
            "proximity.tap_unlock",
            "remote.push_notifications",
            "remote.camera_view",
            "remote.camera_view_unlocked",
            "remote.camera_view_funnel",
            "remote.locate_funnel",
            "hwkey.plain_stick",
            "alarm.armed",
            "latch.lost-mode",
            "preview.allowed_uids",
            "unit.soos-lights",
        ]
    );
    for row in entries().filter(|row| row.name.ends_with("_funnel")) {
        assert!(asked.contains(&row.name), "{}", row.name);
    }
}

/// DUI56: flashing light is said before the alarm and before the lights are turned on.
#[test]
fn test_dui56_flashing_light_is_said_first() {
    for name in ["alarm.armed", "unit.soos-lights"] {
        let questions = Known::default().questions(row(name), &Value::Switch(true));
        assert_eq!(
            questions[0].text,
            "When the alarm goes off, the lights and some lock screens flash red quickly. This \
             can be dangerous for people sensitive to flashing light."
        );
    }
}

/// DUI56: passkeys that never leave a phone: asked only when no linked phone has one.
#[test]
fn test_dui56_the_choice_that_no_linked_phone_can_meet_asks_first() {
    let row = row("remote.device_bound_actions");
    let mut known = pc("", "");
    let both = Value::Word("both");
    assert!(known.questions(row, &both).is_empty(), "not known");
    known.facts.insert(Fact::PasskeyStaysOnPhone, true);
    assert!(known.questions(row, &both).is_empty());
    known.facts.insert(Fact::PasskeyStaysOnPhone, false);
    let questions = known.questions(row, &both);
    assert_eq!(
        questions[0].text,
        "None of your linked phones would be accepted. Continue?"
    );
    assert!(known.questions(row, &Value::Word("none")).is_empty());
}
