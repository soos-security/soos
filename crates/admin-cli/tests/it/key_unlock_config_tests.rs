//! `soos-admin key-unlock <mode> [--plain-stick on|off]`: the only writer of `[hwkey] mode` and
//! `plain_stick` (GitHub #817 PR 5, ADR 2026-12-18 "Physical Security Key Sandbox Drop-ins and
//! Review Follow-ups", amendment of the second part; matrix HWU3). Everything runs against
//! temporary files: no root, no daemon, no key.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite uses assertions, unwrap and indexing"
)]

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;

use clap::Parser;
use soos_admin_cli::args::{Cli, Commands, OnOff};
use soos_admin_cli::key_unlock_config::{
    parse_key_unlock, parse_mode, render_key_unlock, write_key_unlock, KeyUnlockOutcome,
    KeyUnlockRequest, KeyUnlockState, DEFAULT_DAEMON_CONFIG, KEY_UNLOCK_BLOCK_BEGIN,
    KEY_UNLOCK_BLOCK_END,
};
use soos_hwkey::KeyMode;

fn req(mode: KeyMode, plain_stick: bool) -> KeyUnlockRequest {
    KeyUnlockRequest {
        mode,
        plain_stick: Some(plain_stick),
    }
}

fn keep(mode: KeyMode) -> KeyUnlockRequest {
    KeyUnlockRequest {
        mode,
        plain_stick: None,
    }
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("soos_key_unlock_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Every key of `text` except the two written ones.
fn without_written_keys(text: &str) -> toml::Table {
    let mut root: toml::Table = text.parse().unwrap();
    if let Some(toml::Value::Table(hwkey)) = root.get_mut("hwkey") {
        hwkey.remove("mode");
        hwkey.remove("plain_stick");
        if hwkey.is_empty() {
            root.remove("hwkey");
        }
    }
    root
}

/// HWU3: every mode of soos-daemon's own list is accepted and anything else is refused with
/// that list; the plain stick is refused outside `key_and_face` (the `soos-hwkey` rule).
#[test]
fn test_hwu3_modes_and_plain_stick_rule_come_from_soos_hwkey() {
    for mode in KeyMode::ALL {
        assert_eq!(parse_mode(mode.as_str()).unwrap(), mode);
    }
    for bad in ["", "KEY_ONLY", "key-only", "on", "fallback "] {
        let error = parse_mode(bad).unwrap_err().to_string();
        assert!(
            error.contains("off, key_only, key_and_face, fallback"),
            "{error}"
        );
    }
    for mode in [KeyMode::Off, KeyMode::KeyOnly, KeyMode::Fallback] {
        let error = render_key_unlock("", req(mode, true))
            .unwrap_err()
            .to_string();
        assert!(error.contains("key_and_face"), "{error}");
    }
    assert!(render_key_unlock("", req(KeyMode::KeyAndFace, true)).is_ok());
}

/// HWU3: a mode appends a managed `[hwkey]` block; an existing `[hwkey]` table gets the keys
/// right after its header, keeps `lock_on_removal` set by hand and every other key; only the
/// non-default keys are written.
#[test]
fn test_hwu3_writes_a_managed_block_with_only_non_default_keys() {
    let original = "[pipeline]\ncamera_device = \"/dev/video2\"\n";
    let text = render_key_unlock(original, req(KeyMode::KeyOnly, false))
        .unwrap()
        .expect("changed");
    assert!(text.starts_with(original), "{text}");
    assert!(text.contains(KEY_UNLOCK_BLOCK_BEGIN) && text.contains(KEY_UNLOCK_BLOCK_END));
    assert!(text.contains("[hwkey]\nmode = \"key_only\"\n"), "{text}");
    assert!(!text.contains("plain_stick"), "{text}");
    assert!(!text.contains("lock_on_removal"), "{text}");
    assert_eq!(without_written_keys(&text), without_written_keys(original));

    let mine =
        "# admin\n[hwkey]\nlock_on_removal = true\n\n[pipeline]\ncamera_device = \"/dev/video0\"\n";
    let text = render_key_unlock(mine, req(KeyMode::KeyAndFace, true))
        .unwrap()
        .expect("changed");
    let header = text.find("[hwkey]\n").unwrap();
    assert_eq!(
        text.find(KEY_UNLOCK_BLOCK_BEGIN).unwrap(),
        header + "[hwkey]\n".len(),
        "{text}"
    );
    assert_eq!(text.matches("[hwkey]").count(), 1, "{text}");
    assert_eq!(
        parse_key_unlock(&text),
        Some(KeyUnlockState {
            mode: KeyMode::KeyAndFace,
            plain_stick: true,
            lock_on_removal: true,
        })
    );
    assert_eq!(without_written_keys(&text), without_written_keys(mine));

    // Back to off: the block goes, the administrator's bytes come back.
    let off = render_key_unlock(&text, req(KeyMode::Off, false))
        .unwrap()
        .expect("changed");
    assert_eq!(off, mine);
    // Already off: nothing to write.
    assert_eq!(
        render_key_unlock(mine, req(KeyMode::Off, false)).unwrap(),
        None
    );
    assert_eq!(
        render_key_unlock("", req(KeyMode::Off, false)).unwrap(),
        None
    );
    // The same mode again: unchanged.
    assert_eq!(
        render_key_unlock(&text, req(KeyMode::KeyAndFace, true)).unwrap(),
        None
    );
    // Another mode replaces the block.
    let fallback = render_key_unlock(&text, req(KeyMode::Fallback, false))
        .unwrap()
        .expect("changed");
    assert_eq!(fallback.matches(KEY_UNLOCK_BLOCK_BEGIN).count(), 1);
    assert_eq!(parse_key_unlock(&fallback).unwrap().mode, KeyMode::Fallback);
    assert!(!fallback.contains("plain_stick"));
}

/// HWU3: without `--plain-stick` the current value is kept, and must suit the mode.
#[test]
fn test_hwu3_plain_stick_is_kept_when_not_given() {
    let on = render_key_unlock("", req(KeyMode::KeyAndFace, true))
        .unwrap()
        .expect("changed");
    assert_eq!(
        render_key_unlock(&on, keep(KeyMode::KeyAndFace)).unwrap(),
        None
    );
    let error = render_key_unlock(&on, keep(KeyMode::KeyOnly))
        .unwrap_err()
        .to_string();
    assert!(error.contains("--plain-stick off"), "{error}");
    let off = render_key_unlock(&on, req(KeyMode::KeyOnly, false))
        .unwrap()
        .expect("changed");
    assert_eq!(
        parse_key_unlock(&off),
        Some(KeyUnlockState {
            mode: KeyMode::KeyOnly,
            plain_stick: false,
            lock_on_removal: false,
        })
    );
    let kept_off = render_key_unlock("", keep(KeyMode::Fallback))
        .unwrap()
        .expect("changed");
    assert!(!kept_off.contains("plain_stick"), "{kept_off}");
    assert!(render_key_unlock("[hwkey\n", keep(KeyMode::KeyOnly)).is_err());
}

/// HWU3: keys set by hand outside the block are kept when they already say the same and
/// refused otherwise; broken markers, broken TOML and a non-plain `[hwkey]` are refused.
#[test]
fn test_hwu3_refuses_what_it_cannot_change_safely() {
    let by_hand = "[hwkey]\nmode = \"key_only\"\n";
    assert_eq!(
        render_key_unlock(by_hand, req(KeyMode::KeyOnly, false)).unwrap(),
        None
    );
    let error = render_key_unlock(by_hand, req(KeyMode::Fallback, false))
        .unwrap_err()
        .to_string();
    assert!(error.contains("outside the managed block"), "{error}");
    let error = render_key_unlock(by_hand, req(KeyMode::Off, false))
        .unwrap_err()
        .to_string();
    assert!(error.contains("outside the managed block"), "{error}");

    let unbalanced = format!("{KEY_UNLOCK_BLOCK_BEGIN}\n[hwkey]\nmode = \"key_only\"\n");
    assert!(render_key_unlock(&unbalanced, req(KeyMode::Off, false)).is_err());
    assert!(render_key_unlock("[hwkey\n", req(KeyMode::KeyOnly, false)).is_err());
    for odd in [
        "hwkey = { lock_on_removal = true }\n",
        "hwkey.lock_on_removal = true\n",
    ] {
        let error = render_key_unlock(odd, req(KeyMode::KeyOnly, false))
            .unwrap_err()
            .to_string();
        assert!(error.contains("plain `[hwkey]` header"), "{odd}: {error}");
    }
    assert!(render_key_unlock("hwkey = 3\n", req(KeyMode::KeyOnly, false)).is_err());
    // Never echoes a value of the file.
    let secret = "[remote]\ntoken = \"do-not-print\"\n[hwkey\n";
    let error = render_key_unlock(secret, req(KeyMode::KeyOnly, false))
        .unwrap_err()
        .to_string();
    assert!(!error.contains("do-not-print"), "{error}");
}

/// HWU3: the drop-in line follows the resulting settings: the FIDO2 access for a key mode or
/// the lock on removal, the stick access for the plain stick.
#[test]
fn test_hwu3_drop_in_line_follows_the_settings() {
    let state = |mode, plain_stick, lock_on_removal| KeyUnlockState {
        mode,
        plain_stick,
        lock_on_removal,
    };
    assert_eq!(
        state(KeyMode::Off, false, false).drop_ins_line(),
        "drop-ins: fido2=off stick=off"
    );
    assert_eq!(
        state(KeyMode::Off, false, true).drop_ins_line(),
        "drop-ins: fido2=on stick=off"
    );
    assert_eq!(
        state(KeyMode::Fallback, false, false).drop_ins_line(),
        "drop-ins: fido2=on stick=off"
    );
    assert_eq!(
        state(KeyMode::KeyAndFace, true, false).drop_ins_line(),
        "drop-ins: fido2=on stick=on"
    );
    assert_eq!(parse_key_unlock(""), Some(KeyUnlockState::default()));
    assert_eq!(parse_key_unlock("[hwkey]\nmode = \"bogus\"\n"), None);
    assert_eq!(
        parse_key_unlock("[hwkey]\nmode = \"key_only\"\nplain_stick = true\n"),
        None,
        "soos-daemon refuses this file"
    );
}

/// HWU3: the file writer: created 0644 when missing, the mode of an existing file kept,
/// `off` on a missing file creates nothing, a symbolic link is refused; the command line parses
/// with the daemon's file as the default.
#[test]
fn test_hwu3_writer_and_command_line() {
    let dir = scratch("writer");
    let path = dir.join("daemon.toml");
    let (outcome, state) = write_key_unlock(&path, req(KeyMode::Off, false)).unwrap();
    assert_eq!(outcome, KeyUnlockOutcome::Unchanged);
    assert_eq!(state, KeyUnlockState::default());
    assert!(!path.exists());

    let (outcome, state) = write_key_unlock(&path, req(KeyMode::KeyAndFace, true)).unwrap();
    assert_eq!(outcome, KeyUnlockOutcome::Created);
    assert!(state.needs_stick_access() && state.needs_fido2_access());
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o644);

    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    let (outcome, _) = write_key_unlock(&path, req(KeyMode::KeyOnly, false)).unwrap();
    assert_eq!(outcome, KeyUnlockOutcome::Updated);
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let (outcome, _) = write_key_unlock(&path, req(KeyMode::KeyOnly, false)).unwrap();
    assert_eq!(outcome, KeyUnlockOutcome::Unchanged);

    let link = dir.join("link.toml");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    let before = std::fs::read_to_string(&path).unwrap();
    assert!(write_key_unlock(&link, req(KeyMode::Fallback, false)).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);

    let cli = Cli::try_parse_from([
        "soos-admin",
        "key-unlock",
        "key_and_face",
        "--plain-stick",
        "on",
    ])
    .unwrap();
    let Commands::KeyUnlock(args) = cli.command else {
        panic!("key-unlock");
    };
    assert_eq!(args.mode, "key_and_face");
    assert_eq!(args.plain_stick, Some(OnOff::On));
    assert_eq!(args.config, PathBuf::from(DEFAULT_DAEMON_CONFIG));
    let cli = Cli::try_parse_from(["soos-admin", "key-unlock", "off"]).unwrap();
    let Commands::KeyUnlock(args) = cli.command else {
        panic!("key-unlock");
    };
    assert_eq!(args.plain_stick, None, "kept when not given");

    // The binary prints the outcome and the drop-in line, and never asks for a PIN.
    let out = Command::new(env!("CARGO_BIN_EXE_soos-admin"))
        .args(["key-unlock", "fallback", "--config"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("key unlock: mode fallback, plain stick off"),
        "{stdout}"
    );
    assert!(
        stdout.lines().any(|l| l == "drop-ins: fido2=on stick=off"),
        "{stdout}"
    );
    let out = Command::new(env!("CARGO_BIN_EXE_soos-admin"))
        .args(["key-unlock", "bogus", "--config"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(!out.status.success());
    let _ = std::fs::remove_dir_all(&dir);
}
