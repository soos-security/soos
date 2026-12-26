//! Finding a row (DUI57), and what is never offered.

use soos_settings::{entries, entry, search, Value, SECTIONS};

/// The names found, in the order of the page.
fn names(text: &str) -> Vec<&'static str> {
    search(text)
        .into_iter()
        .flat_map(|(_, found)| found)
        .map(|found| found.entry.name)
        .collect()
}

/// DUI57: every row is found by its title, by each of its words and by its sentence, and what
/// tells it from another result is always there.
#[test]
fn test_dui57_every_row_is_found_and_none_hides_another() {
    for row in entries() {
        for text in [row.title, row.sentence, row.words] {
            assert!(names(text).contains(&row.name), "{}: {text}", row.name);
        }
        for word in row.words.split_whitespace() {
            assert!(names(word).contains(&row.name), "{}: {word}", row.name);
        }
        for (section, found) in search(row.title) {
            let mut shown: Vec<_> = found.iter().map(|f| (f.entry.title, f.apart)).collect();
            shown.sort_unstable();
            let all = shown.len();
            shown.dedup();
            assert_eq!(shown.len(), all, "{}: {}", section.title, row.title);
        }
    }
}

/// DUI57: the two rows with one title are told apart by their group; the others need nothing.
#[test]
fn test_dui57_two_rows_with_one_title_say_their_group() {
    let found = search("wait before locking");
    assert_eq!(found.len(), 1, "one section");
    let apart: Vec<_> = found[0].1.iter().map(|found| found.apart).collect();
    assert_eq!(apart, [Some("Camera"), Some("What I carry")]);
    for (_, found) in search("camera") {
        for row in found
            .iter()
            .filter(|f| f.entry.title != "Wait before locking")
        {
            assert_eq!(row.apart, None, "{}", row.entry.title);
        }
    }
}

/// DUI57: every word counts, in any order, whole or begun, small or capital.
#[test]
fn test_dui57_all_the_words_of_the_text_count() {
    assert_eq!(names("DISTANCE camera recogn"), ["presence.min_face_ratio"]);
    assert_eq!(
        names("recogn  camera distance "),
        ["presence.min_face_ratio"]
    );
    assert!(names("wi-fi password").contains(&"rule.network-lock"));
    assert!(names("yubikey").contains(&"hwkey.mode"));
    assert!(names("stolen").contains(&"latch.lost-mode"));
    assert!(names("epilepsy").contains(&"lights.keyboard_backlight.pattern"));
    for nothing in ["", "   ", "zebra", "camera zebra"] {
        assert!(search(nothing).is_empty(), "{nothing}");
    }
}

/// DUI57: the results are grouped by section, in the order of the page.
#[test]
fn test_dui57_results_follow_the_page() {
    let place = |title: &str| SECTIONS.iter().position(|s| s.title == title);
    let found = search("camera");
    assert!(found.len() > 4);
    assert!(found
        .windows(2)
        .all(|pair| place(pair[0].0.title) < place(pair[1].0.title)));
    let order: Vec<_> = entries().map(|row| row.name).collect();
    let at = |name: &&str| order.iter().position(|other| other == name);
    assert!(names("camera").is_sorted_by_key(at));
}

/// What the page never offers ("Never offered" of the design).
const NEVER: [&str; 25] = [
    "socket_path",
    "socket_dir",
    "biometrics_dir",
    "models_dir",
    "use_mock_camera",
    "allow_virtual_camera",
    "enforce_active_session",
    "master_key_path",
    "attention_min_pitch_deg",
    "attention_max_pitch_deg",
    "lock_grace_ms",
    "max_cooldown_secs",
    "allowed_logins",
    "allowed_hosts",
    "rp_id",
    "credentials_path",
    "poll_interval_ms",
    "vapid_subject",
    "push_socket_path",
    "lock_screen_programs",
    "android",
    "ir_emitter",
    "tap_unlock_user",
    "window_duration_secs",
    "reserved_root_connections",
];

/// DUI57: no row holds one of the keys that are never offered, and the page writes none of them.
#[test]
fn test_dui57_what_is_never_offered_has_no_row() {
    for row in entries() {
        for key in NEVER {
            assert!(!row.name.contains(key), "{} has a row", row.name);
        }
    }
    for name in [
        "pipeline.face_backoff.max_cooldown_secs",
        "pipeline.rate_limit.window_duration_secs",
        "peer_limits.reserved_root_connections",
        "remote.rp_id",
    ] {
        let key = entry(name).unwrap();
        for value in [Value::Number(60), Value::Switch(true)] {
            assert_eq!(key.written(&value), None, "{name} is read, never written");
        }
    }
}

/// DUI57: the texts name such a key only where the person has to know it: what the setup writes
/// for the phone page, and the line that a lock screen needs.
#[test]
fn test_dui57_the_texts_do_not_name_what_is_never_offered() {
    for row in entries() {
        let mut texts = vec![row.title, row.sentence, row.words];
        texts.extend(row.more);
        texts.extend(row.notes.iter().map(|(_, words)| words));
        texts.extend(row.questions.iter().flat_map(|q| [q.title, q.text]));
        texts.extend(row.commands.iter().map(|command| command.say));
        for text in texts {
            for key in NEVER {
                let known = ["rp_id", "android", "tap_unlock_user"].contains(&key);
                assert!(known || !text.contains(key), "{}: {text}", row.name);
            }
        }
        // Two rows of the design that the program does not act on yet.
        for title in ["Infrared light", "Show a map"] {
            assert_ne!(row.title, title);
        }
    }
}
