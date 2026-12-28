//! The list of changes given to `soos-admin`, and the edit of `daemon.toml` (DUI150, DUI151).

use soos_settings::{
    decode, edit_daemon, encode, entries, entry, read_daemon, savable, Account, Answer, Asked,
    Change, EditError, Known, Store, Value, MOST_BYTES,
};

const ME: Account<'_> = Account {
    uid: 1000,
    name: "alice",
};

const DAEMON: &str = "# mine\n\
    log_level = \"info\"\n\
    \n\
    [presence]\n\
    scan_interval_ms = 3000  # slower\n\
    new_key = 1\n\
    \n\
    [preview]\n\
    enabled = true\n\
    allowed_uids = [1001] # bob\n\
    \n\
    [pipeline.rate_limit]\n\
    max_attempts = 50\n";

/// Every value that "Save" writes, row by row.
fn all() -> Vec<(&'static str, Value)> {
    let mut all = Vec::new();
    for row in entries().chain(entry("preview.remote_view")) {
        let mut values: Vec<Value> = row.choices().iter().map(|c| c.value.clone()).collect();
        if let Some(range) = row.range() {
            values.extend((range.least..=range.most).map(Value::Number));
        }
        values.extend(row.default.cloned());
        values.extend([Value::Switch(true), Value::Switch(false)]);
        values.push(Value::Text("alice@example.com, \"0123\" \\".to_owned()));
        values.dedup();
        values.retain(|value| savable(row, value));
        all.extend(values.into_iter().map(|value| (row.name, value)));
    }
    all
}

fn to(name: &'static str, to: Value) -> Change {
    Change { name, to }
}

/// DUI150: what the app writes is what the command reads, for every change of the page.
#[test]
fn test_dui150_the_list_comes_back_as_it_was() {
    let mut names = Vec::new();
    for (name, value) in all() {
        names.push(name);
        for from in [None, Some(value.clone()), Some(Value::Other("7.5".into()))] {
            let one = Asked {
                name,
                from,
                to: value.clone(),
            };
            assert_eq!(
                decode(&encode(std::slice::from_ref(&one))),
                Some(vec![one]),
                "{name}"
            );
        }
    }
    names.dedup();
    assert!(names.len() >= 38, "{names:?}");
    for left_out in [
        "flag.lockwidget.disable",
        "latch.lost-mode",
        "keys.list",
        "thresholds.recommended",
        "keys.seal",
    ] {
        assert!(!names.contains(&left_out), "{left_out}");
    }
}

/// DUI150: anything that is not on the closed list refuses the whole.
#[test]
fn test_dui150_what_is_refused() {
    let good = "[[change]]\nname = \"log_level\"\nfrom = \"info\"\nto = \"warn\"\n";
    assert_eq!(decode(good).map(|all| all.len()), Some(1));
    let one = |name: &str, to: &str| format!("[[change]]\nname = \"{name}\"\nto = {to}\n");
    let many = one("log_level", "\"warn\"").repeat(65);
    let long = format!("{good}#{}", "x".repeat(MOST_BYTES));
    for bad in [
        "".to_owned(),
        "change = []".to_owned(),
        "change = 1".to_owned(),
        good.repeat(2),
        format!("uid = 0\n{good}"),
        format!("{good}path = \"/etc/passwd\"\n"),
        one("log_level", "\"debug\""),
        one("log_level", "true"),
        one("pipeline.rate_limit.max_attempts", "7"),
        one("pipeline.rate_limit.max_attempts", "1000"),
        one("pipeline.camera_device", "\"/dev/v4l/by-id/usb-cam\""),
        one("presence.sonar_enabled", "true"),
        one("presence.enabled", "false"),
        one("flag.presence.disable", "true"),
        one("peer_limits.reserved_root_connections", "0"),
        one("remote.allow_unlock", "true"),
        one("latch.lost-mode", "false"),
        one("lost_mode.lock_screen_contact", "\"a\\nb\""),
        one("dispatcher.socket_path", "\"/tmp/x\""),
        many,
        long,
    ] {
        assert_eq!(decode(&bad), None, "{bad:.80}");
    }
}

/// DUI151: every change of `daemon.toml` can be written, in an empty file and in a full one, and
/// nothing else is read differently afterwards.
#[test]
fn test_dui151_every_value_is_written_and_nothing_else_moves() {
    let daemon = |name: &str| entry(name).map(|row| row.store) == Some(Store::Daemon);
    let mut rows = 0;
    for (name, value) in all().into_iter().filter(|(name, _)| daemon(name)) {
        rows += 1;
        for before in ["", DAEMON] {
            let after = edit_daemon(before, &[to(name, value.clone())], &ME).unwrap();
            let mut wanted = read_daemon(before, &ME);
            wanted.insert(name, value.clone());
            assert_eq!(read_daemon(&after, &ME), wanted, "{name} {value:?}");
            assert!(before.is_empty() || after.contains("new_key = 1\n"));
        }
    }
    assert!(rows > 300, "{rows}");
}

/// DUI151: comments and order stay; a key at the top stays above the tables.
#[test]
fn test_dui151_the_rest_keeps_every_byte() {
    let changes = [
        to("log_level", Value::Word("warn")),
        to("presence.scan_interval_ms", Value::Number(1000)),
        to("pipeline.thresholds.match_threshold", Value::Number(55)),
    ];
    let after = edit_daemon(DAEMON, &changes, &ME).unwrap();
    let wanted = DAEMON
        .replace("\"info\"", "\"warn\"")
        .replace("3000  #", "1000  #");
    assert!(after.starts_with(&wanted), "{after}");
    let new = after.strip_prefix(&wanted).unwrap().trim();
    assert_eq!(new, "[pipeline.thresholds]\nmatch_threshold = 0.55");

    let after = edit_daemon("[presence]\n", &[to("log_level", Value::Word("warn"))], &ME);
    assert_eq!(after.unwrap(), "log_level = \"warn\"\n[presence]\n");
}

/// DUI151: the camera view and the tap are for this account only. An account in the list of a view
/// that is off does not get it back; one that has the view keeps it.
#[test]
fn test_dui151_the_other_accounts_stay_as_they_are() {
    let view = |before: &str, on: bool| {
        let change = to("preview.allowed_uids", Value::Switch(on));
        edit_daemon(before, &[change], &ME).unwrap()
    };
    let with = view(DAEMON, true);
    assert!(
        with.contains("allowed_uids = [1001, 1000] # bob\n"),
        "{with}"
    );
    assert_eq!(view(&with, false), DAEMON);

    let off = "[preview]\nenabled = false\nallowed_uids = [1001]\n";
    let on = view(off, true);
    assert_eq!(on, "[preview]\nenabled = true\nallowed_uids = [1000]\n");
    let last = view(&on, false);
    assert_eq!(last, "[preview]\nenabled = false\nallowed_uids = []\n");

    let tap = |before: &str, on| {
        let change = to("proximity.tap_unlock", Value::Switch(on));
        edit_daemon(before, &[change], &ME).unwrap()
    };
    let bob = "[proximity]\ntap_unlock = true\ntap_unlock_user = \"bob\"\n";
    assert_eq!(tap(bob, true), bob.replace("bob", "alice"));
    assert_eq!(tap(bob, false), bob.replace("true", "false"));
}

/// DUI151: "Automatic" of the processor threads takes the key away.
#[test]
fn test_dui151_automatic_is_a_missing_key() {
    let automatic = entry("pipeline.inference_intra_threads")
        .and_then(|row| row.default)
        .unwrap();
    let change = to("pipeline.inference_intra_threads", automatic.clone());
    let before = "[pipeline]\ninference_intra_threads = 4\nidle_timeout_secs = 20\n";
    let after = edit_daemon(before, std::slice::from_ref(&change), &ME).unwrap();
    assert_eq!(after, "[pipeline]\nidle_timeout_secs = 20\n");
    assert_eq!(edit_daemon("", &[change], &ME).unwrap(), "");
}

/// DUI151: what is not a change of this file, or a file that is not what it should be.
#[test]
fn test_dui151_what_is_refused() {
    let one = |name, value| [to(name, value)];
    let on = Value::Switch(true);
    for (text, change, why) in [
        (
            "[",
            one("log_level", Value::Word("warn")),
            EditError::NotReadable,
        ),
        (
            "presence = 1",
            one("presence.attention", on.clone()),
            EditError::NotReadable,
        ),
        ("", one("flag.disabled", on.clone()), EditError::NotOffered),
        ("", one("remote.ring", on.clone()), EditError::NotOffered),
        (
            "",
            one("presence.enabled", Value::Switch(false)),
            EditError::NotOffered,
        ),
        (
            "",
            one("presence.sonar_enabled", on.clone()),
            EditError::NotOffered,
        ),
        (
            "",
            one("log_level", Value::Word("debug")),
            EditError::NotOffered,
        ),
    ] {
        assert_eq!(edit_daemon(text, &change, &ME), Err(why), "{change:?}");
    }
    let enabled = one("presence.enabled", on);
    let text = "[presence]\nenabled = false\n";
    assert_eq!(
        edit_daemon(text, &enabled, &ME).unwrap(),
        "[presence]\nenabled = true\n"
    );
}

/// DUI152: a value on top of what was read counts as if it were saved.
#[test]
fn test_dui152_a_draft_is_read_like_the_real_thing() {
    let mut known = Known::default();
    known.values.extend(read_daemon("", &ME));
    let arrival = entry("arrival").unwrap();
    let look = entry("presence.attention").unwrap();
    known.put("flag.disabled", Value::Switch(true));
    known.put("arrival", Value::Switch(false));
    assert_eq!(known.on("arrival"), Some(false));
    assert!(known.blocked(look, &Value::Switch(true)).is_some());
    known.put("arrival", Value::Switch(true));
    assert_eq!(known.value(arrival.name), Some(Value::Switch(true)));
    assert!(known.blocked(look, &Value::Switch(true)).is_none());
}

/// DUI150: the answer of the command comes back as it was, on one line.
#[test]
fn test_dui150_the_answer_is_one_line() {
    let why = || "line 3: \"max\" is too large".to_owned();
    for answer in [
        Answer::Saved,
        Answer::SavedPaused,
        Answer::Changed,
        Answer::Lowers,
        Answer::NoKey,
        Answer::Busy,
        Answer::Refused(why()),
        Answer::Failed(why()),
        Answer::PutBack(why()),
        Answer::NotPutBack(why()),
    ] {
        assert_eq!(Answer::parse(&format!("{}\n", answer.line())), Some(answer));
    }
    let long = Answer::Failed(format!("a\nsoos-settings: saved{}", "x".repeat(900))).line();
    assert!(!long.contains('\n') && long.len() < 330, "{long}");
    assert!(!Answer::parse(&long).unwrap().is_saved());
    for other in ["", "saved", "soos-settings: ", "soos-settings: done"] {
        assert_eq!(Answer::parse(other), None);
    }
}
