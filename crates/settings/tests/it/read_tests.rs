//! Reading the three files (DUI52).

use soos_settings::{
    entries, entry, read_daemon, read_lights, read_remote, Account, Known, Store, Value, Values,
};

const ME: Account<'_> = Account {
    uid: 1000,
    name: "alice",
};

fn daemon(text: &str) -> Values {
    read_daemon(text, &ME)
}

/// The value of `name` in words, from the text of `daemon.toml`.
fn shown(text: &str, name: &str) -> String {
    let values = daemon(text);
    let known = Known {
        values: values.clone(),
        ..Known::default()
    };
    known.shown(entry(name).unwrap(), &values[name])
}

/// DUI52: a key that is not in the text has the default of its owner, in the three files.
#[test]
fn test_dui52_a_missing_key_has_its_default() {
    for (store, values) in [
        (Store::Daemon, daemon("")),
        (Store::Remote, read_remote("")),
        (Store::Lights, read_lights("")),
    ] {
        let rows: Vec<_> = entries().filter(|row| row.store == store).collect();
        assert!(!rows.is_empty());
        for row in rows {
            assert_eq!(values.get(row.name), row.default, "{}", row.name);
        }
    }
    let values = daemon("");
    assert_eq!(values["presence.enabled"], Value::Switch(true));
    assert_eq!(values["preview.remote_view"], Value::Switch(false));
    assert_eq!(
        values["pipeline.rate_limit.window_duration_secs"],
        Value::Number(60)
    );
    assert_eq!(read_remote("")["remote.rp_id"], Value::Switch(false));
}

/// DUI52: every row of a file is read from its own key.
#[test]
fn test_dui52_every_key_is_read() {
    let mut read = 0;
    for row in entries() {
        // The two rows of one account have their own test.
        let Some(default) = row.default else { continue };
        let choices = row.choices().iter().map(|choice| choice.value.clone());
        let numbers = row
            .range()
            .into_iter()
            .flat_map(|range| [Value::Number(range.least), Value::Number(range.most)]);
        let switches = [Value::Switch(true), Value::Switch(false)];
        for value in switches.into_iter().chain(choices).chain(numbers) {
            let Some(written) = row.written(&value) else {
                continue;
            };
            let text = match row.key().rsplit_once('.') {
                Some((table, key)) => format!("[{table}]\n{key} = {written}\n"),
                None => format!("{} = {written}\n", row.key()),
            };
            let values = match row.store {
                Store::Daemon => daemon(&text),
                Store::Remote => read_remote(&text),
                Store::Lights => read_lights(&text),
                _ => continue,
            };
            assert_eq!(values[row.name], value, "{text}");
            read += usize::from(value != *default);
        }
    }
    assert!(read > 60, "{read} values read back");
}

/// DUI52: what the page does not offer is kept and shown as it is, never rounded, and the page
/// never writes it.
#[test]
fn test_dui52_a_value_that_is_not_offered_stays_as_it_is() {
    for (text, name, value, words) in [
        (
            "[pipeline.thresholds]\nmatch_threshold = 0.505",
            "pipeline.thresholds.match_threshold",
            Value::Other("0.505".to_owned()),
            "0.505",
        ),
        (
            "[pipeline.thresholds]\npad_threshold = 0.3",
            "pipeline.thresholds.pad_threshold",
            Value::Number(30),
            "0.30",
        ),
        (
            "[pipeline.thresholds]\npad_threshold = 1",
            "pipeline.thresholds.pad_threshold",
            Value::Number(100),
            "1.00",
        ),
        (
            "[presence]\nmin_face_ratio = 0.07",
            "presence.min_face_ratio",
            Value::Number(7),
            "0.07",
        ),
        (
            "[presence]\nscan_interval_ms = 1500",
            "presence.scan_interval_ms",
            Value::Number(1500),
            "1.5 s",
        ),
        (
            "[presence]\nattention_dwell_ms = 1234",
            "presence.attention_dwell_ms",
            Value::Number(1234),
            "1.234 s",
        ),
        (
            "[lost_mode]\nauto_arm_after_hours = 48",
            "lost_mode.auto_arm_after_hours",
            Value::Number(48),
            "After 48 hours",
        ),
        (
            "[pipeline]\nidle_timeout_secs = 0",
            "pipeline.idle_timeout_secs",
            Value::Number(0),
            "Never. The camera and its light stay on.",
        ),
        (
            "[pipeline]\nidle_timeout_secs = 3600",
            "pipeline.idle_timeout_secs",
            Value::Number(3600),
            "3600 s",
        ),
        (
            "log_level = \"soos_daemon=debug\"",
            "log_level",
            Value::Other("soos_daemon=debug".to_owned()),
            "soos_daemon=debug",
        ),
        (
            "[pipeline]\ncamera_device = \"/dev/video2\"",
            "pipeline.camera_device",
            Value::Text("/dev/video2".to_owned()),
            "/dev/video2",
        ),
        (
            "[pipeline.rate_limit]\nmax_attempts = 41",
            "pipeline.rate_limit.max_attempts",
            Value::Number(41),
            "41",
        ),
    ] {
        assert_eq!(daemon(text)[name], value, "{text}");
        assert_eq!(shown(text, name), words, "{text}");
        let row = entry(name).unwrap();
        if words != "1.00" {
            assert!(!row.accepts(&value), "{text}");
            assert_eq!(row.written(&value), None, "{text}");
        }
    }
    let values = read_remote("device_bound_actions = [\"unlock\", \"unlock\"]");
    assert_eq!(
        values["remote.device_bound_actions"],
        Value::Other("[\"unlock\", \"unlock\"]".to_owned())
    );
}

/// DUI52: the numbers of a row are shown with their unit.
#[test]
fn test_dui52_a_number_is_shown_with_its_unit() {
    for (name, number, words) in [
        ("presence.attention_dwell_ms", 300, "0.3 s"),
        ("presence.attention_dwell_ms", 3000, "3 s"),
        ("presence.scan_interval_ms", 60_000, "60 s"),
        ("presence.attention_max_yaw_deg", 20, "20 °"),
        ("dispatcher.connection_timeout_ms", 2500, "2500 ms"),
        ("pipeline.evidence.retention_days", 1, "1 day"),
        ("pipeline.evidence.retention_days", 7, "7 days"),
        ("pipeline.thresholds.match_threshold", 5, "0.05"),
        ("pipeline.thresholds.match_threshold", 100, "1.00"),
        ("presence.min_face_ratio", 10, "Normal"),
        ("lost_mode.auto_arm_after_hours", 24, "After 1 day"),
        ("lost_mode.auto_arm_after_hours", 1, "After 1 hour"),
    ] {
        let row = entry(name).unwrap();
        assert_eq!(
            Known::default().shown(row, &Value::Number(number)),
            words,
            "{name}"
        );
    }
}

/// DUI52: a word is compared as its owner compares it.
#[test]
fn test_dui52_a_word_is_read_as_its_owner_reads_it() {
    let word = |text: &str, name: &str| daemon(text)[name].clone();
    assert_eq!(
        word("[auth]\nelevation = \"Allow\"", "auth.elevation"),
        Value::Switch(true)
    );
    assert_eq!(
        word("[proximity]\ngate = \"PRESENCE_ONLY\"", "proximity.gate"),
        Value::Word("presence_only")
    );
    for (text, value) in [
        ("prefer_ir", "prefer_ir"),
        (" IR ", "prefer_ir"),
        ("Rgb", "prefer_rgb"),
        ("any", "any"),
    ] {
        let text = format!("[pipeline]\nsensor_preference = \"{text}\"");
        assert_eq!(
            word(&text, "pipeline.sensor_preference"),
            Value::Word(value)
        );
    }
    for automatic in [
        "",
        " ",
        "auto",
        " AUTO",
        "default",
        "/dev/v4l/by-id/default-camera",
    ] {
        let text = format!("[pipeline]\ncamera_device = \"{automatic}\"");
        assert_eq!(word(&text, "pipeline.camera_device"), Value::Word("auto"));
    }
    // These owners refuse other letters, so the page does not call them on.
    for (text, name) in [
        ("[presence]\nabsence_lock = \"On\"", "presence.absence_lock"),
        ("[hwkey]\nmode = \"Off\"", "hwkey.mode"),
    ] {
        assert!(matches!(word(text, name), Value::Other(_)), "{text}");
    }
}

/// DUI52: what cannot be read is unknown, never a default.
#[test]
fn test_dui52_what_cannot_be_read_is_unknown() {
    for broken in ["[presence", "= 1", "a = 1\na = 2", "\u{0}"] {
        assert_eq!(daemon(broken), Values::new(), "{broken}");
        assert_eq!(read_remote(broken), Values::new());
        assert_eq!(read_lights(broken), Values::new());
    }
    // A value of another type: this row only.
    let values = daemon("[presence]\nscan_interval_ms = \"fast\"\nattention = 3");
    assert_eq!(values.get("presence.scan_interval_ms"), None);
    assert_eq!(values.get("presence.attention"), None);
    assert_eq!(values["presence.attention_dwell_ms"], Value::Number(1000));
    assert_eq!(daemon("log_level = 3").get("log_level"), None);
    assert_eq!(
        read_remote("allow_unlock = \"yes\"").get("remote.allow_unlock"),
        None
    );
    // Something else where a table is expected: every row of it.
    let values = daemon("presence = true\n[pipeline]\nthresholds = 1");
    for name in [
        "presence.enabled",
        "presence.absence_lock",
        "pipeline.thresholds.match_threshold",
    ] {
        assert_eq!(values.get(name), None, "{name}");
    }
    assert!(values.contains_key("pipeline.idle_timeout_secs"));
    // The sum of two numbers is unknown while one of them is.
    let values = daemon("[pipeline.face_backoff]\nfree_vetoes = \"many\"");
    assert_eq!(
        values.get("pipeline.face_backoff.password_required_vetoes"),
        None
    );
}

/// DUI52: the camera view and the tap are those of the account that looks at the page.
#[test]
fn test_dui52_two_rows_are_those_of_one_account() {
    let view = |text: &str| daemon(text).get("preview.allowed_uids").cloned();
    let on = Some(Value::Switch(true));
    let off = Some(Value::Switch(false));
    assert_eq!(view("[preview]\nenabled = true\nallowed_uids = [1000]"), on);
    assert_eq!(
        view("[preview]\nenabled = true\nallowed_uids = [1001, 1000]"),
        on
    );
    assert_eq!(
        view("[preview]\nenabled = true\nallowed_uids = [1001]"),
        off
    );
    assert_eq!(view("[preview]\nallowed_uids = [1000]"), off);
    assert_eq!(view("[preview]\nenabled = true"), off);
    assert_eq!(view("[preview]\nenabled = 1\nallowed_uids = [1000]"), None);
    assert_eq!(
        view("[preview]\nenabled = true\nallowed_uids = [\"1000\"]"),
        None
    );

    let tap = |text: &str| daemon(text).get("proximity.tap_unlock").cloned();
    assert_eq!(
        tap("[proximity]\ntap_unlock = true\ntap_unlock_user = \"alice\""),
        on
    );
    assert_eq!(tap("[proximity]\ntap_unlock_user = \"alice\""), off);
    // The service refuses every tap without an account.
    assert_eq!(tap("[proximity]\ntap_unlock = true"), off);
    assert_eq!(
        tap("[proximity]\ntap_unlock = true\ntap_unlock_user = \"bob\""),
        Some(Value::Other("On for bob".to_owned()))
    );
    assert_eq!(tap("[proximity]\ntap_unlock = \"true\""), None);
    assert_eq!(
        tap("[proximity]\ntap_unlock = true\ntap_unlock_user = 1000"),
        None
    );
}

/// DUI52: the address of the phone page is only said to be there; its text stays in the file.
#[test]
fn test_dui52_the_address_of_the_phone_page_is_never_given() {
    let values = read_remote("rp_id = \"pc.example.ts.net\"\nallowed_logins = [\"me@example\"]");
    assert_eq!(values["remote.rp_id"], Value::Switch(true));
    let all = format!("{values:?}");
    assert!(!all.contains("example"), "{all}");
}
