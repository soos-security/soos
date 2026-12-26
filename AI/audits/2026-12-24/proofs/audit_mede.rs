//! Audit 2026-12-24, verifier V-med-E-full: unit-level proof tests for F-007 and F-008.
//!
//! Every test PASSES when the defective behaviour described by the finding is present, and
//! FAILS when the code refuses or keeps the configuration as its documentation promises.
//! Nothing here talks to the system: pure functions and a temporary directory only.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::print_stdout,
    reason = "audit proof test: direct assertions and printed evidence"
)]

use soos_admin_cli::absence_lock_config::{render_absence_lock, AbsenceLockRequest};
use soos_admin_cli::args::GdmAction;
use soos_admin_cli::gdm::{configure_gdm, GDM_PAM_LINE};
use soos_admin_cli::key_unlock_config::{parse_key_unlock, render_key_unlock, KeyUnlockRequest};
use soos_admin_cli::pam_check::check_pam_services;
use soos_admin_cli::sonar_config::{render_sonar, SonarRequest};
use soos_hwkey::KeyMode;
use std::fs;
use tempfile::tempdir;

fn table(text: &str) -> toml::Table {
    text.parse().expect("the text must be valid TOML")
}

/// The value of `[<section>] <key>` in `root`, if any.
fn in_table<'a>(root: &'a toml::Table, section: &str, key: &str) -> Option<&'a toml::Value> {
    root.get(section)
        .and_then(toml::Value::as_table)
        .and_then(|t| t.get(key))
}

// ---------------------------------------------------------------------------------------------
// F-008: absence-lock
// ---------------------------------------------------------------------------------------------

/// A key written by hand right after the END marker of a block that owns the `[presence]`
/// header is moved to the root table by an identical `absence-lock on`.
#[test]
fn f008_a_absence_lock_identical_on_moves_a_hand_key_out_of_presence() {
    let on = AbsenceLockRequest::On { delay_s: None };
    let first = render_absence_lock("", on)
        .unwrap()
        .expect("the first `on` writes the block");
    println!("F-008 A: file after the first `absence-lock on`:\n{first}");
    let edited = format!("{first}presence_intent = \"double_blink\"\n");
    let before = table(&edited);
    assert_eq!(
        in_table(&before, "presence", "presence_intent").and_then(toml::Value::as_str),
        Some("double_blink"),
        "before: the hand key is a [presence] key"
    );

    let out = render_absence_lock(&edited, on);
    println!("F-008 A: result of the identical second `on`: {out:#?}");
    let text = out
        .expect("DEFECT: the command does not refuse")
        .expect("DEFECT: the command rewrites the file for an identical request");
    let after = table(&text);
    assert!(
        in_table(&after, "presence", "presence_intent").is_none(),
        "DEFECT: the hand key is no longer under [presence]"
    );
    assert_eq!(
        after.get("presence_intent").and_then(toml::Value::as_str),
        Some("double_blink"),
        "DEFECT: the hand key is now a root-level key (ignored by soos-daemon with a warning)"
    );
}

/// `enabled = false` written by hand after the END marker becomes a root-level key on `off`.
#[test]
fn f008_b_absence_lock_off_moves_enabled_false_to_the_root_table() {
    let first = render_absence_lock("", AbsenceLockRequest::On { delay_s: None })
        .unwrap()
        .expect("the first `on` writes the block");
    let edited = format!("{first}enabled = false\n");
    assert_eq!(
        in_table(&table(&edited), "presence", "enabled").and_then(toml::Value::as_bool),
        Some(false)
    );
    let out = render_absence_lock(&edited, AbsenceLockRequest::Off);
    println!("F-008 B: result of `off`: {out:#?}");
    let text = out
        .expect("DEFECT: no refusal")
        .expect("DEFECT: the file is rewritten");
    let after = table(&text);
    assert!(after.get("presence").is_none(), "DEFECT: no [presence] left");
    assert_eq!(
        after.get("enabled").and_then(toml::Value::as_bool),
        Some(false),
        "DEFECT: `enabled = false` is now a root-level key"
    );
}

/// A key written by hand between the markers is deleted by the next `on`.
#[test]
fn f008_c_absence_lock_on_deletes_a_hand_key_inside_the_block() {
    let first = render_absence_lock("", AbsenceLockRequest::On { delay_s: None })
        .unwrap()
        .expect("the first `on` writes the block");
    let edited = first.replace(
        "absence_lock = \"on\"\n",
        "absence_lock = \"on\"\nattention = \"head\"\n",
    );
    assert_ne!(edited, first);
    assert_eq!(
        in_table(&table(&edited), "presence", "attention").and_then(toml::Value::as_str),
        Some("head")
    );
    let out = render_absence_lock(&edited, AbsenceLockRequest::On { delay_s: Some(30) });
    println!("F-008 C: result of `on --delay-s 30`: {out:#?}");
    let text = out
        .expect("DEFECT: no refusal")
        .expect("DEFECT: the file is rewritten");
    assert!(
        !text.contains("attention"),
        "DEFECT: the hand key is gone from the file"
    );
}

// ---------------------------------------------------------------------------------------------
// F-008: key-unlock
// ---------------------------------------------------------------------------------------------

/// `lock_on_removal = true` written by hand after the END marker of a block that owns the
/// `[hwkey]` header is moved to the root table by an identical `key-unlock fallback`; the
/// reported state says the lock on removal is off.
#[test]
fn f008_d_key_unlock_moves_lock_on_removal_after_the_block_to_the_root_table() {
    let request = KeyUnlockRequest {
        mode: KeyMode::Fallback,
        plain_stick: None,
    };
    let first = render_key_unlock("", request)
        .unwrap()
        .expect("the first call writes the block");
    println!("F-008 D: file after the first `key-unlock fallback`:\n{first}");
    let edited = format!("{first}lock_on_removal = true\n");
    assert!(
        parse_key_unlock(&edited)
            .expect("the edited file loads")
            .lock_on_removal,
        "before: lock_on_removal is on"
    );
    let out = render_key_unlock(&edited, request);
    println!("F-008 D: result of the identical second call: {out:#?}");
    let text = out
        .expect("DEFECT: no refusal")
        .expect("DEFECT: the file is rewritten for an identical request");
    let state = parse_key_unlock(&text).expect("the new file loads in the mirror parser");
    assert!(
        !state.lock_on_removal,
        "DEFECT: lock_on_removal now reads as off"
    );
    let after = table(&text);
    assert!(in_table(&after, "hwkey", "lock_on_removal").is_none());
    assert_eq!(
        after.get("lock_on_removal").and_then(toml::Value::as_bool),
        Some(true),
        "DEFECT: the key is now a root-level key"
    );
}

/// The same key written between the markers is deleted.
#[test]
fn f008_e_key_unlock_deletes_lock_on_removal_inside_the_block() {
    let request = KeyUnlockRequest {
        mode: KeyMode::Fallback,
        plain_stick: None,
    };
    let first = render_key_unlock("", request)
        .unwrap()
        .expect("the first call writes the block");
    let edited = first.replace(
        "mode = \"fallback\"\n",
        "mode = \"fallback\"\nlock_on_removal = true\n",
    );
    assert_ne!(edited, first);
    assert!(parse_key_unlock(&edited).expect("loads").lock_on_removal);
    let out = render_key_unlock(&edited, request);
    println!("F-008 E: result of the identical second call: {out:#?}");
    let text = out
        .expect("DEFECT: no refusal")
        .expect("DEFECT: the file is rewritten");
    assert!(
        !text.contains("lock_on_removal"),
        "DEFECT: the hand key is gone"
    );
    assert!(!parse_key_unlock(&text).expect("loads").lock_on_removal);
}

/// With a `[proximity]` table above the block, the re-homed key lands in `[proximity]`, a table
/// where soos-daemon denies unknown fields (crates/daemon/src/config.rs:766).
#[test]
fn f008_f_key_unlock_moves_lock_on_removal_into_the_previous_table() {
    let request = KeyUnlockRequest {
        mode: KeyMode::Fallback,
        plain_stick: None,
    };
    let base = "[proximity]\ngate = \"off\"\n";
    let first = render_key_unlock(base, request)
        .unwrap()
        .expect("the first call writes the block");
    let edited = format!("{first}lock_on_removal = true\n");
    assert!(parse_key_unlock(&edited).expect("loads").lock_on_removal);
    let out = render_key_unlock(&edited, request);
    println!("F-008 F: result of the identical second call: {out:#?}");
    let text = out
        .expect("DEFECT: no refusal")
        .expect("DEFECT: the file is rewritten");
    let after = table(&text);
    assert_eq!(
        in_table(&after, "proximity", "lock_on_removal").and_then(toml::Value::as_bool),
        Some(true),
        "DEFECT: the key now belongs to [proximity]"
    );
    assert!(in_table(&after, "hwkey", "lock_on_removal").is_none());
}

// ---------------------------------------------------------------------------------------------
// F-008: sonar
// ---------------------------------------------------------------------------------------------

/// A key written by hand between the sonar markers is deleted by the next `sonar on`.
#[test]
fn f008_g_sonar_on_deletes_a_hand_key_inside_its_block() {
    let absence = render_absence_lock("", AbsenceLockRequest::On { delay_s: None })
        .unwrap()
        .expect("absence lock on");
    let with_sonar = render_sonar(
        &absence,
        SonarRequest::On {
            max_unconfirmed_s: None,
        },
    )
    .unwrap()
    .expect("sonar on");
    println!("F-008 G: file with both blocks:\n{with_sonar}");
    let edited = with_sonar.replace(
        "sonar_enabled = true\n",
        "sonar_enabled = true\nattention = \"head\"\n",
    );
    assert_ne!(edited, with_sonar);
    assert_eq!(
        in_table(&table(&edited), "presence", "attention").and_then(toml::Value::as_str),
        Some("head")
    );
    let out = render_sonar(
        &edited,
        SonarRequest::On {
            max_unconfirmed_s: Some(120),
        },
    );
    println!("F-008 G: result of `sonar on --max-unconfirmed-s 120`: {out:#?}");
    let text = out
        .expect("DEFECT: no refusal")
        .expect("DEFECT: the file is rewritten");
    assert!(
        !text.contains("attention"),
        "DEFECT: the hand key is gone"
    );
}

// ---------------------------------------------------------------------------------------------
// F-007: gdm enable and pam check, two credential modules with a factor between them
// ---------------------------------------------------------------------------------------------

/// A shared stack where local accounts end at `sufficient pam_unix.so` and directory accounts
/// run `required pam_duo.so` and then `sufficient pam_sss.so`.
const TWO_CREDENTIAL_PASSWORD_AUTH: &str = "\
auth        required      pam_env.so
auth        sufficient    pam_unix.so nullok
auth        required      pam_duo.so
auth        sufficient    pam_sss.so use_first_pass
auth        required      pam_deny.so
account     required      pam_unix.so
";

const GDM_PASSWORD_SUBSTACK: &str = "\
auth        substack      password-auth
auth        optional      pam_gnome_keyring.so
account     include       password-auth
";

const GDM_PASSWORD_INLINE: &str = "\
auth        requisite     pam_nologin.so
auth        sufficient    pam_unix.so nullok
auth        required      pam_duo.so
auth        sufficient    pam_sss.so use_first_pass
auth        required      pam_deny.so
";

/// Runs `gdm enable` then `pam check gdm-password`; returns (written file, findings, exit code).
fn enable_then_check(gdm_password: &str, stacks: &[(&str, &str)]) -> (String, usize, i32) {
    let dir = tempdir().unwrap();
    let pam_dir = dir.path().join("pam.d");
    fs::create_dir(&pam_dir).unwrap();
    let pam_file = pam_dir.join("gdm-password");
    fs::write(&pam_file, gdm_password).unwrap();
    for (name, content) in stacks {
        fs::write(pam_dir.join(name), content).unwrap();
    }
    let disable_file = dir.path().join("soos").join("gdm.disable");
    let result = configure_gdm(&GdmAction::Enable, &pam_file, &disable_file);
    println!(
        "F-007: gdm enable -> {:?}",
        result.as_ref().map(|_| "accepted").map_err(ToString::to_string)
    );
    assert!(
        result.is_ok(),
        "DEFECT expected: gdm enable accepts the layout"
    );
    let written = fs::read_to_string(&pam_file).unwrap();
    println!("F-007: gdm-password after enable:\n{written}");
    let report = check_pam_services(&pam_dir, &["gdm-password".to_string()]).unwrap();
    println!("F-007: {}", report.format_table());
    assert!(report.unanalysed.is_empty(), "the stack is analysed");
    (written, report.findings.len(), report.exit_code())
}

#[test]
fn f007_a_substack_layout_factor_between_two_credential_modules_is_not_seen() {
    let (written, findings, exit) = enable_then_check(
        GDM_PASSWORD_SUBSTACK,
        &[("password-auth", TWO_CREDENTIAL_PASSWORD_AUTH)],
    );
    let soos_at = written.find(GDM_PAM_LINE).expect("DEFECT: face rule written");
    let substack_at = written.find("substack").unwrap();
    assert!(
        soos_at < substack_at,
        "DEFECT: the [success=done] face rule sits before the substack that holds pam_duo.so"
    );
    assert_eq!(findings, 0, "DEFECT: pam check lists nothing");
    assert_eq!(exit, 0, "DEFECT: pam check exits 0 (clean)");
}

#[test]
fn f007_b_inline_layout_factor_between_two_credential_modules_is_not_seen() {
    let (written, findings, exit) = enable_then_check(GDM_PASSWORD_INLINE, &[]);
    let soos_at = written.find(GDM_PAM_LINE).expect("DEFECT: face rule written");
    let duo_at = written.find("pam_duo.so").unwrap();
    assert!(soos_at < duo_at, "DEFECT: the face rule ends the stack before pam_duo.so");
    assert_eq!(findings, 0, "DEFECT: pam check lists nothing");
    assert_eq!(exit, 0, "DEFECT: pam check exits 0 (clean)");
}

/// Control: the same factor is seen (refusal naming it) when the first credential module does
/// not end the frame, so the tests above isolate the "first credential module succeeds" model.
#[test]
fn f007_c_control_same_factor_is_refused_after_a_non_ending_credential_module() {
    let dir = tempdir().unwrap();
    let pam_dir = dir.path().join("pam.d");
    fs::create_dir(&pam_dir).unwrap();
    let pam_file = pam_dir.join("gdm-password");
    let gdm = "\
auth        requisite     pam_nologin.so
auth        [success=ok default=ignore]    pam_unix.so nullok
auth        required      pam_duo.so
auth        sufficient    pam_sss.so use_first_pass
auth        required      pam_deny.so
";
    fs::write(&pam_file, gdm).unwrap();
    let disable_file = dir.path().join("soos").join("gdm.disable");
    let err = configure_gdm(&GdmAction::Enable, &pam_file, &disable_file)
        .expect_err("control: the factor after a non-ending credential module is refused");
    println!("F-007 control refusal: {err}");
    assert!(err.to_string().contains("pam_duo.so"));
    assert_eq!(fs::read_to_string(&pam_file).unwrap(), gdm);
}
