//! Contract tests of `soos-admin key list | revoke | enroll-stick` (GitHub #817; ADR 2026-12-12
//! "Physical Security Key Unlock (FIDO2) and Lock on Removal"; matrix HWK12, HWS7): root only,
//! revocation is permanent, and nothing printed carries a credential id, a public key, a counter
//! or a pad.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite uses direct assertions and unwrap"
)]

use std::process::Command;

use soos_admin_cli::hwkey::{
    check_enroll, choose_device, enroll_with, format_json, format_table, list, parse_enroll_names,
    purge, require_root, require_terminal, revoke, KeyCommandError, DEFAULT_HWKEY_DIR,
};
use soos_hwkey::{
    CredentialId, CredentialRecord, CredentialStore, KeyId, Label, PadSecret, PublicKey,
    StoreError, UserName,
};
use soos_hwkey_adapter::{
    AuthenticatorError, CredentialStoreFile, EnrollError, MockAuthenticator, Pin, StoreFileError,
    Touch,
};

const CREDENTIAL: [u8; 24] = [0x6b; 24];

fn enrol(dir: &std::path::Path) -> (String, MockAuthenticator) {
    let mock = MockAuthenticator::new(0x21, &CREDENTIAL, "1234");
    let kid = KeyId::from_bytes([0x3c; 16]).unwrap();
    CredentialStoreFile::new(dir)
        .update(|s| {
            s.enroll(CredentialRecord::fido2(
                kid,
                UserName::parse("alice").unwrap(),
                Label::parse("yubikey").unwrap(),
                CredentialId::new(mock.credential_id()).unwrap(),
                PublicKey::from_sec1(&mock.public_key()).unwrap(),
                7,
            ))
        })
        .unwrap();
    (kid.to_hex(), mock)
}

#[test]
fn test_hwk12_list_and_revoke() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("hwkey");
    assert!(list(&dir).unwrap().is_empty());
    assert_eq!(format_table(&[]), "No physical key enrolled.\n");
    let (kid, _) = enrol(&dir);
    let rows = list(&dir).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].key_id, kid);
    assert_eq!(
        (rows[0].user.as_str(), rows[0].label.as_str()),
        ("alice", "yubikey")
    );
    assert_eq!((rows[0].kind, rows[0].status), ("fido2", "active"));
    let revoked = revoke(&dir, &kid).unwrap();
    assert_eq!(revoked.status, "revoked");
    assert_eq!(list(&dir).unwrap()[0].status, "revoked");
    assert_eq!(
        revoke(&dir, &kid).unwrap_err(),
        KeyCommandError::Store(StoreFileError::Store(StoreError::AlreadyRevoked))
    );
    assert_eq!(
        revoke(&dir, &"7".repeat(32)).unwrap_err(),
        KeyCommandError::Store(StoreFileError::Store(StoreError::NotFound))
    );
    assert_eq!(
        revoke(&dir, "not-a-key").unwrap_err(),
        KeyCommandError::InvalidKeyId
    );
}

#[test]
fn test_hwk12_output_carries_no_credential_material() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("hwkey");
    let (_, mock) = enrol(&dir);
    let rows = list(&dir).unwrap();
    let printed = format!("{}{}{rows:?}", format_table(&rows), format_json(&rows));
    assert!(!printed.contains("6b6b"), "credential id leaked: {printed}");
    let point: String = mock.public_key()[1..9]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert!(!printed.contains(&point), "public key leaked: {printed}");
    assert!(
        !printed.contains(" 7\n") && !printed.contains("\"7\""),
        "counter leaked: {printed}"
    );
}

#[test]
fn test_hwk12_root_only() {
    assert_eq!(require_root(0), Ok(()));
    assert_eq!(require_root(1000), Err(KeyCommandError::NotRoot));
    assert_eq!(DEFAULT_HWKEY_DIR, "/var/lib/soos/hwkey");
    if nix::unistd::geteuid().is_root() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    for args in [
        vec!["key", "list", "--dir"],
        vec!["key", "revoke", "3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c", "--dir"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_soos-admin"))
            .args(&args)
            .arg(tmp.path())
            .output()
            .unwrap();
        assert!(!output.status.success(), "{args:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("needs root"), "{stderr}");
    }
    assert_eq!(
        std::fs::read_dir(tmp.path()).unwrap().count(),
        0,
        "nothing written"
    );
}

/// Review MINOR-7 of #817: a revoked plain stick whose copy was detected shows both states.
#[test]
fn test_hwk12_list_shows_revoked_and_compromised_together() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("hwkey");
    let alice = UserName::parse("alice").unwrap();
    let kid = KeyId::from_bytes([0x5c; 16]).unwrap();
    let (record, pad0) = CredentialRecord::plain_stick(
        kid,
        alice.clone(),
        Label::parse("usb").unwrap(),
        &PadSecret::from_bytes([1; 32]).unwrap(),
    );
    let mut memory = CredentialStore::new();
    memory.enroll(record).unwrap();
    let (_, pad1) = memory
        .verify_stick(&alice, &pad0, PadSecret::from_bytes([2; 32]).unwrap())
        .unwrap();
    memory.confirm_stick_written(&kid).unwrap();
    memory
        .verify_stick(&alice, &pad1, PadSecret::from_bytes([3; 32]).unwrap())
        .unwrap();
    memory.confirm_stick_written(&kid).unwrap();
    // The retired pad comes back: a copy.
    assert!(memory
        .verify_stick(&alice, &pad1, PadSecret::from_bytes([4; 32]).unwrap())
        .is_err());
    let snapshot = memory.clone();
    CredentialStoreFile::new(&dir)
        .update(move |s| {
            *s = snapshot;
            Ok(())
        })
        .unwrap();
    let rows = list(&dir).unwrap();
    assert_eq!((rows[0].status, rows[0].compromised), ("active", true));
    assert!(format_table(&rows).contains("active, compromised"));
    revoke(&dir, &kid.to_hex()).unwrap();
    let rows = list(&dir).unwrap();
    assert_eq!((rows[0].status, rows[0].compromised), ("revoked", true));
    assert_eq!(rows[0].status_text(), "revoked, compromised");
    assert!(format_table(&rows).contains("revoked, compromised"));
    let json = format_json(&rows);
    assert!(json.contains("\"status\":\"revoked\"") && json.contains("\"compromised\":true"));
}

/// Review MINOR-5 of #817: `key purge` removes revoked records and keeps the others.
#[test]
fn test_hwk12_purge_removes_revoked_records() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("hwkey");
    assert_eq!(purge(&dir).unwrap(), 0);
    let (kid, _) = enrol(&dir);
    assert_eq!(purge(&dir).unwrap(), 0);
    assert_eq!(list(&dir).unwrap().len(), 1);
    revoke(&dir, &kid).unwrap();
    assert_eq!(purge(&dir).unwrap(), 1);
    assert!(list(&dir).unwrap().is_empty());
}

const PIN: &str = "482913";

fn names() -> (UserName, Label) {
    parse_enroll_names("alice", "yubikey").unwrap()
}

fn soon() -> std::time::Instant {
    let now = std::time::Instant::now();
    now.checked_add(std::time::Duration::from_secs(5)).unwrap()
}

/// HWK21: `key enroll` stores the key and prints no credential material; every refusal
/// stores nothing.
#[test]
fn test_hwk21_enroll_success_prints_no_credential_material() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("hwkey");
    let (user, label) = names();
    check_enroll(&dir, &user, &label).unwrap();
    let mut mock = MockAuthenticator::new(0x2c, &[0x6d; 32], PIN);
    let mut prompted = false;
    let row = enroll_with(
        &dir,
        &user,
        &label,
        &mut mock,
        &Pin::new(PIN.into()).unwrap(),
        soon(),
        || prompted = true,
    )
    .unwrap();
    assert!(prompted);
    assert_eq!(
        (row.user.as_str(), row.label.as_str()),
        ("alice", "yubikey")
    );
    assert_eq!(
        (row.kind, row.status, row.compromised),
        ("fido2", "active", false)
    );
    let rows = list(&dir).unwrap();
    assert_eq!(rows, vec![row.clone()]);
    let printed = format!("{}{}{row:?}", format_table(&rows), format_json(&rows));
    assert!(!printed.contains("6d6d"), "credential id leaked: {printed}");
    let point: String = mock.public_key()[1..9]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert!(!printed.contains(&point), "public key leaked: {printed}");
    assert!(!printed.contains(PIN));
    // The label is now taken.
    assert_eq!(
        check_enroll(&dir, &user, &label).unwrap_err(),
        KeyCommandError::Store(StoreFileError::Store(StoreError::DuplicateLabel))
    );
}

#[test]
fn test_hwk21_enroll_refusals_store_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("hwkey");
    let (user, label) = names();
    let pin = Pin::new(PIN.into()).unwrap();
    let mut wrong = MockAuthenticator::new(0x2d, &[0x6e; 32], "999999");
    assert_eq!(
        enroll_with(&dir, &user, &label, &mut wrong, &pin, soon(), || {}).unwrap_err(),
        KeyCommandError::Enroll(EnrollError::Authenticator(AuthenticatorError::PinInvalid))
    );
    let mut untouched = MockAuthenticator::new(0x2e, &[0x6f; 32], PIN);
    untouched.set_touch(Touch::Never);
    assert_eq!(
        enroll_with(&dir, &user, &label, &mut untouched, &pin, soon(), || {}).unwrap_err(),
        KeyCommandError::Enroll(EnrollError::Authenticator(
            AuthenticatorError::UserActionTimeout
        ))
    );
    assert!(list(&dir).unwrap().is_empty());
    assert_eq!(
        parse_enroll_names("bad name", "yubikey").unwrap_err(),
        KeyCommandError::InvalidUser
    );
    assert_eq!(
        parse_enroll_names("alice", "has space").unwrap_err(),
        KeyCommandError::InvalidLabel
    );
    assert_eq!(require_terminal(false), Err(KeyCommandError::NotATerminal));
    assert_eq!(require_terminal(true), Ok(()));
    // Device choice through a sysfs-shaped tree.
    let class = tmp.path().join("class");
    assert_eq!(
        choose_device(&class, None).unwrap_err(),
        KeyCommandError::NoKey
    );
    let fido = [0x06, 0xd0, 0xf1, 0x09, 0x01, 0xa1, 0x01, 0xc0];
    for node in ["hidraw3", "hidraw5"] {
        let d = class.join(node).join("device");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("report_descriptor"), fido).unwrap();
    }
    assert_eq!(
        choose_device(&class, None).unwrap_err(),
        KeyCommandError::SeveralKeys
    );
    assert_eq!(
        choose_device(&class, Some("hidraw5")).unwrap().node(),
        "hidraw5"
    );
    assert_eq!(
        choose_device(&class, Some("hidraw9")).unwrap_err(),
        KeyCommandError::NoSuchDevice
    );
}

#[test]
fn test_hwk21_enroll_and_purge_are_root_only() {
    if nix::unistd::geteuid().is_root() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    for args in [
        vec![
            "key", "enroll", "--user", "alice", "--label", "yubikey", "--dir",
        ],
        vec!["key", "purge", "--dir"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_soos-admin"))
            .args(&args)
            .arg(tmp.path())
            .output()
            .unwrap();
        assert!(!output.status.success(), "{args:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("needs root"), "{stderr}");
    }
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
}

/// HWK27: the PIN line is read one byte at a time into a fixed buffer (review MINOR-3 of #817
/// PR 2): `\n` and `\r\n` end it, an end of input or an overlong line is refused.
#[test]
fn test_hwk27_pin_line_reader_is_bounded() {
    use soos_admin_cli::hwkey::{read_pin_line, MAX_PIN_LINE};
    fn feed(input: &[u8]) -> Result<Vec<u8>, soos_admin_cli::hwkey::KeyCommandError> {
        let mut at = 0usize;
        let mut buf = [0u8; MAX_PIN_LINE];
        let len = read_pin_line(
            |slot| {
                let Some(byte) = input.get(at) else {
                    return Ok(0);
                };
                slot[0] = *byte;
                at += 1;
                Ok(1)
            },
            &mut buf,
        )?;
        Ok(buf[..len].to_vec())
    }
    assert_eq!(feed(b"1234\n").unwrap(), b"1234");
    assert_eq!(feed(b"1234\r\n").unwrap(), b"1234");
    assert_eq!(feed(b"\n").unwrap(), b"");
    assert!(feed(b"1234").is_err(), "no line end");
    assert!(feed(&[b'7'; MAX_PIN_LINE]).is_err(), "overlong");
    let mut long = vec![b'7'; MAX_PIN_LINE - 1];
    long.push(b'\n');
    assert_eq!(feed(&long).unwrap().len(), MAX_PIN_LINE - 1);
}

/// HWK36 (review MINOR-5): `soos-admin status` names the key mode and flags a
/// `connection_timeout_ms` too short for the key search and the touch.
#[test]
fn test_hwk36_status_flags_a_key_mode_with_a_short_timeout() {
    use soos_admin_cli::hwkey::key_unlock_summary_of;
    assert_eq!(key_unlock_summary_of(""), "off");
    assert_eq!(key_unlock_summary_of("[hwkey]\nmode = \"off\"\n"), "off");
    let short = key_unlock_summary_of("[hwkey]\nmode = \"key_only\"\n");
    assert!(short.starts_with("key_only"), "{short}");
    assert!(short.contains("too short"), "{short}");
    assert!(short.contains("5000"), "{short}");
    let fine = key_unlock_summary_of(
        "[dispatcher]\nconnection_timeout_ms = 5000\n[hwkey]\nmode = \"fallback\"\n",
    );
    assert_eq!(fine, "fallback");
    for broken in [
        "[hwkey]\nmode = \"on\"\n",
        "[hwkey]\nmode = 1\n",
        "not toml [",
        "[dispatcher]\nconnection_timeout_ms = \"x\"\n[hwkey]\nmode = \"key_only\"\n",
    ] {
        assert!(
            key_unlock_summary_of(broken).starts_with("unknown"),
            "{broken}"
        );
    }
}

/// HWS7 (GitHub #817 PR 4): `key enroll-stick` needs root and the acknowledged copy risk, and
/// stores a bound stick whose pad is written on the stick, never printed.
#[test]
fn test_hws7_enroll_stick_needs_the_copy_risk_acknowledged() {
    use soos_admin_cli::hwkey::{enroll_stick_with, parse_stick_enroll, STICK_COPY_WARNING};
    use std::os::unix::fs::{symlink, MetadataExt};

    for needle in [
        "copy",
        "dd",
        "face",
        "never on its own",
        "FIDO2",
        "no touch and no PIN",
        "adds nothing to the face",
    ] {
        assert!(STICK_COPY_WARNING.contains(needle), "{needle}");
    }
    assert_eq!(
        parse_stick_enroll("alice", "usb", "ABCD-1234", false).unwrap_err(),
        KeyCommandError::CopyRiskNotAccepted
    );
    assert_eq!(
        parse_stick_enroll("alice", "usb", "../sda1", true).unwrap_err(),
        KeyCommandError::InvalidVolume
    );
    let (user, label, volume) = parse_stick_enroll("alice", "usb", "ABCD-1234", true).unwrap();

    // A fake by-uuid link, sysfs `dev` and mountinfo pointing at a real directory.
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mount = root.join("stick");
    std::fs::create_dir_all(&mount).unwrap();
    std::fs::create_dir_all(root.join("by-uuid")).unwrap();
    symlink("../../fake1", root.join("by-uuid/ABCD-1234")).unwrap();
    let dev = std::fs::metadata(&mount).unwrap().dev();
    let (major, minor) = (nix::sys::stat::major(dev), nix::sys::stat::minor(dev));
    std::fs::create_dir_all(root.join("block/fake1")).unwrap();
    std::fs::write(root.join("block/fake1/dev"), format!("{major}:{minor}\n")).unwrap();
    std::fs::write(
        root.join("mountinfo"),
        format!(
            "36 25 {major}:{minor} / {} rw - vfat /dev/fake1 rw\n",
            mount.display()
        ),
    )
    .unwrap();
    let locator = soos_hwkey_adapter::StickLocator::new(
        root.join("by-uuid"),
        root.join("block"),
        root.join("mountinfo"),
    );
    let dir = root.join("hwkey");
    let kid = KeyId::from_bytes([0x5d; 16]).unwrap();
    let row = enroll_stick_with(
        &dir,
        &locator,
        (&user, &label, &volume),
        kid,
        PadSecret::from_bytes([0x77; 32]).unwrap(),
    )
    .unwrap();
    assert_eq!((row.kind, row.status), ("stick", "active"));
    assert_eq!(row.key_id, kid.to_hex());
    assert!(mount
        .join(soos_hwkey_adapter::stick::PAD_FILE_NAME)
        .is_file());
    let rows = [row];
    let printed = format!("{}{}{rows:?}", format_table(&rows), format_json(&rows));
    assert!(!printed.contains("7777"), "pad leaked: {printed}");

    if nix::unistd::geteuid().is_root() {
        return;
    }
    let output = Command::new(env!("CARGO_BIN_EXE_soos-admin"))
        .args([
            "key",
            "enroll-stick",
            "--user",
            "alice",
            "--label",
            "usb",
            "--uuid",
            "ABCD-1234",
            "--accept-copy-risk",
            "--dir",
        ])
        .arg(tmp.path().join("other"))
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("needs root"));
}

/// HWP4 (GitHub #817 PR 5): `soos-admin status` shows the lock-on-removal state from the
/// daemon's status file, enums only; no file is "off", `unknown` is shown as such and never
/// as a lock, anything else is "unknown (invalid ...)"; a link is never followed.
#[test]
fn test_hwp4_status_shows_the_removal_state() {
    use soos_admin_cli::hwkey::{removal_summary, removal_summary_of, HWKEY_STATUS_FILE};
    assert!(removal_summary_of(None).starts_with("off"));
    for (state, needle) in [
        ("disarmed", "disarmed"),
        ("present", "key present"),
        ("absent", "key removed"),
        ("unknown", "never locks"),
    ] {
        let text = removal_summary_of(Some(format!("lock_on_removal={state}\n").as_bytes()));
        assert!(text.starts_with("on, "), "{text}");
        assert!(text.contains(needle), "{text}");
    }
    for broken in [
        &b""[..],
        b"lock_on_removal=present",
        b"lock_on_removal=armed\n",
        b"proximity=near\n",
    ] {
        assert!(removal_summary_of(Some(broken)).starts_with("unknown (invalid"));
    }
    let tmp = tempfile::tempdir().unwrap();
    assert!(removal_summary(tmp.path()).starts_with("off"));
    std::fs::write(
        tmp.path().join(HWKEY_STATUS_FILE),
        "lock_on_removal=unknown\n",
    )
    .unwrap();
    assert!(removal_summary(tmp.path()).contains("never locks"));
    std::fs::write(tmp.path().join(HWKEY_STATUS_FILE), vec![b'x'; 4096]).unwrap();
    assert!(removal_summary(tmp.path()).starts_with("unknown (invalid"));
    let other = tempfile::tempdir().unwrap();
    std::fs::write(other.path().join("real"), "lock_on_removal=present\n").unwrap();
    std::os::unix::fs::symlink(
        other.path().join("real"),
        other.path().join(HWKEY_STATUS_FILE),
    )
    .unwrap();
    assert!(removal_summary(other.path()).starts_with("unknown (invalid"));
}

/// HWP3 (GitHub #817 PR 5): `key purge` also removes the rotation lock files of sticks that
/// are no longer in the store.
#[test]
fn test_hwp3_purge_removes_stale_stick_lock_files() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("hwkey");
    let (kid, _) = enrol(&dir);
    let store = soos_hwkey_adapter::CredentialStoreFile::new(&dir);
    let gone = soos_hwkey::VolumeId::parse("GONE-0077").unwrap();
    drop(store.stick_lock(&gone).unwrap());
    let stale = dir.join(soos_hwkey_adapter::store_file::stick_lock_name(&gone));
    assert!(stale.exists());
    assert_eq!(purge(&dir).unwrap(), 0);
    assert!(!stale.exists());
    assert_eq!(list(&dir).unwrap().len(), 1);
    revoke(&dir, &kid).unwrap();
    assert_eq!(purge(&dir).unwrap(), 1);
}

/// Runs `key enroll` past the PIN on `mock`; returns its result and everything it printed.
fn enroll_output(
    dir: &std::path::Path,
    mock: &mut MockAuthenticator,
) -> (Result<(), KeyCommandError>, String) {
    let (user, label) = names();
    let mut out = Vec::new();
    let result = soos_admin_cli::hwkey::enroll_and_report(
        dir,
        &user,
        &label,
        mock,
        &Pin::new(PIN.into()).unwrap(),
        soon(),
        &mut out,
    );
    (result, String::from_utf8(out).unwrap())
}

/// HWK52 (GitHub #931): a key that cannot unlock is announced as such before the touch that
/// confirms its enrolment, and the result never reads as if unlocking worked; a key with PIN
/// protocol 2 prints what it printed before.
#[test]
fn test_hwk52_a_key_that_cannot_unlock_is_enrolled_only_with_the_warning() {
    for protocols in [vec![1], vec![]] {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("hwkey");
        let info = soos_hwkey_adapter::AuthenticatorInfo {
            client_pin: Some(true),
            cred_protect: true,
            pin_protocols: protocols,
            ..Default::default()
        };
        // Not touched: warned, nothing stored, no result line.
        let mut mock = MockAuthenticator::new(0x31, &[0x71; 32], PIN);
        mock.set_info(info.clone());
        mock.set_touch(Touch::Never);
        let (result, text) = enroll_output(&dir, &mut mock);
        assert!(result.is_err());
        assert!(text.contains("cannot unlock"), "{text}");
        assert!(!text.contains("enrolled"), "{text}");
        assert!(list(&dir).unwrap().is_empty());

        mock.set_touch(Touch::Given);
        let (result, text) = enroll_output(&dir, &mut mock);
        result.unwrap();
        let warning = text
            .find("WARNING: this key cannot unlock with soos")
            .unwrap();
        assert!(warning < text.find("Touch the security key now.").unwrap());
        assert!(text.contains("PIN protocol 2"), "{text}");
        assert!(!text.contains("[OK]"), "{text}");
        let last = text.lines().last().unwrap();
        assert!(last.contains("lock on removal only"), "{last}");
        assert!(last.contains("cannot unlock"), "{last}");
        assert!(!text.contains("7171") && !text.contains(PIN), "{text}");
        assert_eq!(list(&dir).unwrap().len(), 1);
    }

    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("hwkey");
    let mut mock = MockAuthenticator::new(0x32, &[0x72; 32], PIN);
    let (result, text) = enroll_output(&dir, &mut mock);
    result.unwrap();
    let id = &list(&dir).unwrap()[0].key_id;
    assert_eq!(
        text,
        format!("Touch the security key now.\n[OK] Key {id} (yubikey of alice) enrolled.\n")
    );

    // A key without a PIN is refused for that reason, without the other warning.
    let mut mock = MockAuthenticator::new(0x33, &[0x73; 32], PIN);
    mock.set_info(soos_hwkey_adapter::AuthenticatorInfo {
        client_pin: Some(false),
        cred_protect: true,
        ..Default::default()
    });
    let (result, text) = enroll_output(&tmp.path().join("other"), &mut mock);
    assert_eq!(
        result.unwrap_err(),
        KeyCommandError::Enroll(EnrollError::NoPinSet)
    );
    assert_eq!(text, "");
}
