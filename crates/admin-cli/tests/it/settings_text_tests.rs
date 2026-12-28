//! The new text of `daemon.toml`, marked blocks included (GitHub #920.6, DUI153).

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use soos_admin_cli::absence_lock_config::{render_absence_lock, AbsenceLockRequest};
use soos_admin_cli::key_unlock_config::{render_key_unlock, KeyUnlockRequest};
use soos_admin_cli::settings_text::new_text;
use soos_admin_cli::sonar_config::{render_sonar, SonarRequest};
use soos_hwkey::KeyMode;
use soos_settings::{read_daemon, Account, Change, Value};

const ME: Account<'_> = Account {
    uid: 1000,
    name: "alice",
};
const ON: Value = Value::Switch(true);
const OFF: Value = Value::Switch(false);

fn to(name: &'static str, to: Value) -> Change {
    Change { name, to }
}

fn absence_on(text: &str) -> String {
    let request = AbsenceLockRequest::On { delay_s: None };
    render_absence_lock(text, request).unwrap().unwrap()
}

fn sonar_on(text: &str) -> String {
    let request = SonarRequest::On {
        max_unconfirmed_s: Some(120),
    };
    render_sonar(text, request).unwrap().unwrap()
}

/// DUI153: with nothing written by hand, the keys of a command are written as the command writes
/// them, so the command and the setup still know them.
#[test]
fn test_dui153_the_blocks_are_those_of_the_commands() {
    for before in ["", "[presence]\nscan_interval_ms = 3000\n"] {
        let saved = new_text(before, &[to("presence.absence_lock", ON)], &ME).unwrap();
        assert_eq!(saved, absence_on(before));
        let again = new_text(&saved, &[to("presence.absence_lock", OFF)], &ME).unwrap();
        assert_eq!(again, before);
    }
    let key = |mode, stick| KeyUnlockRequest {
        mode,
        plain_stick: Some(stick),
    };
    let both = [
        to("hwkey.mode", Value::Word("key_and_face")),
        to("hwkey.plain_stick", ON),
    ];
    let saved = new_text("", &both, &ME).unwrap();
    let wanted = render_key_unlock("", key(KeyMode::KeyAndFace, true));
    assert_eq!(Some(saved), wanted.unwrap());
}

/// DUI153: a number of a block changes inside it, and the sonar stays with its own.
#[test]
fn test_dui153_the_delay_changes_in_its_block() {
    let before = sonar_on(&absence_on("[presence]\nscan_interval_ms = 3000\n"));
    let change = to("presence.absence_lock_delay_s", Value::Number(20));
    let after = new_text(&before, &[change], &ME).unwrap();
    let delay = AbsenceLockRequest::On { delay_s: Some(20) };
    let wanted = render_absence_lock("[presence]\nscan_interval_ms = 3000\n", delay);
    assert_eq!(after, sonar_on(&wanted.unwrap().unwrap()));

    // Turned off, both go, and the number of the lock goes with its block.
    let off = [
        to("presence.absence_lock", OFF),
        to("presence.sonar_enabled", OFF),
    ];
    let after = new_text(&after, &off, &ME).unwrap();
    assert_eq!(after, "[presence]\nscan_interval_ms = 3000\n");
}

/// DUI153: a free key of a table whose header is in a block lands under a header of its own, never
/// inside the block nor behind it.
#[test]
fn test_dui153_a_free_key_never_lands_in_a_block() {
    let before = absence_on("log_level = \"info\"\n");
    let change = to("presence.scan_interval_ms", Value::Number(5000));
    let after = new_text(&before, &[change], &ME).unwrap();
    assert_eq!(
        after,
        "log_level = \"info\"\n\n[presence]\n# BEGIN soos-admin presence.absence_lock\n\
         absence_lock = \"on\"\n# END soos-admin presence.absence_lock\nscan_interval_ms = 5000\n"
    );
    // The command then takes out its own lines and nothing else.
    let off = render_absence_lock(&after, AbsenceLockRequest::Off);
    let left = off.unwrap().unwrap();
    assert_eq!(
        left,
        "log_level = \"info\"\n\n[presence]\nscan_interval_ms = 5000\n"
    );

    let removal = new_text("", &[to("hwkey.lock_on_removal", ON)], &ME).unwrap();
    let mode = to("hwkey.mode", Value::Word("key_only"));
    let after = new_text(&removal, &[mode], &ME).unwrap();
    let values = read_daemon(&after, &ME);
    assert_eq!(values.get("hwkey.lock_on_removal"), Some(&ON));
    let never = new_text(&after, &[to("hwkey.mode", Value::Word("off"))], &ME).unwrap();
    assert_eq!(never, removal);
}

/// DUI153: a key that a person wrote inside or right behind a block would be lost or change
/// table with it. Nothing is written, and the words say why.
#[test]
fn test_dui153_a_line_of_the_person_is_never_lost() {
    let block = absence_on("");
    let inside = block.replace(
        "absence_lock = \"on\"\n",
        "absence_lock = \"on\"\nattention = \"head\"\n",
    );
    let behind = format!("[pipeline]\nidle_timeout_secs = 20\n{block}scan_interval_ms = 3000\n");
    for text in [inside, behind] {
        assert!(read_daemon(&text, &ME).len() > 30, "it is a valid file");
        let change = to("presence.absence_lock", OFF);
        let why = new_text(&text, &[change], &ME).unwrap_err();
        assert!(why.contains("a line of yours"), "{why}");
        // Another table is none of its business.
        let other = to("pipeline.rate_limit.max_attempts", Value::Number(50));
        new_text(&text, &[other], &ME).unwrap();
    }
    let broken = block.replace("# END soos-admin presence.absence_lock\n", "");
    let change = to("presence.absence_lock", OFF);
    let why = new_text(&broken, &[change], &ME).unwrap_err();
    assert!(why.contains("changed by hand"), "{why}");
}

/// DUI153: keys that a person wrote by hand stay by hand: changed in place, no block beside them.
#[test]
fn test_dui153_what_is_written_by_hand_stays_so() {
    let before = "[presence]\nabsence_lock = \"on\" # mine\nabsence_lock_delay_s = 30\n";
    let change = to("presence.absence_lock", OFF);
    let after = new_text(before, &[change], &ME).unwrap();
    assert_eq!(after, before.replace("\"on\"", "\"off\""));
}

/// DUI153: a change that leaves two settings against each other is refused here already.
#[test]
fn test_dui153_the_sonar_does_not_stay_without_the_lock() {
    let before = sonar_on(&absence_on("[presence]\nenabled = true\n"));
    let change = to("presence.absence_lock", OFF);
    new_text(&before, &[change], &ME).unwrap_err();
}

/// DUI153: a number that goes with a block that is taken out is refused, not dropped in silence.
#[test]
fn test_dui153_a_number_without_its_block_is_refused() {
    let before = absence_on("[presence]\nenabled = true\n");
    let off = to("presence.absence_lock", OFF);
    let wait = to("presence.absence_lock_delay_s", Value::Number(20));
    let why = new_text(&before, &[wait, off.clone()], &ME).unwrap_err();
    assert!(why.contains("turned off"), "{why}");
    new_text(&before, &[off], &ME).unwrap();
}
