//! `soos-admin absence-lock on|off`: the only writer of `[presence] absence_lock*` (GitHub #811,
//! ADR 2026-12-12 "Presence Absence Lock (Maximum Security Mode)", amendment of 2026-12-18;
//! matrix ABL10). Everything runs against temporary files: no root, no daemon.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite uses assertions, unwrap and indexing"
)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use clap::Parser;
use soos_admin_cli::absence_lock_config::{
    render_absence_lock, write_absence_lock, AbsenceLockOutcome, AbsenceLockRequest,
    ABSENCE_LOCK_BLOCK_BEGIN, ABSENCE_LOCK_BLOCK_END, DEFAULT_DAEMON_CONFIG,
};
use soos_admin_cli::args::{AbsenceLockAction, Cli, Commands};
use soos_admin_cli::presence_mode::{parse_absence_lock, AbsenceLockSettings};

const ON: AbsenceLockRequest = AbsenceLockRequest::On { delay_s: None };

fn on_with(delay_s: u64) -> AbsenceLockRequest {
    AbsenceLockRequest::On {
        delay_s: Some(delay_s),
    }
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("soos_absence_lock_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Every key of `text` except the two absence lock keys, as a TOML value.
fn without_absence_keys(text: &str) -> toml::Table {
    let mut root: toml::Table = text.parse().unwrap();
    if let Some(toml::Value::Table(presence)) = root.get_mut("presence") {
        presence.remove("absence_lock");
        presence.remove("absence_lock_delay_s");
        if presence.is_empty() {
            root.remove("presence");
        }
    }
    root
}

/// ABL10: `on` appends a managed `[presence]` block when the file has no `[presence]` table, and
/// writes no delay when none is given (the daemon default applies, no default is copied).
#[test]
fn test_abl10_on_appends_a_managed_block_without_a_default_delay() {
    let original = "[pipeline]\ncamera_device = \"/dev/video2\"\n";
    let text = render_absence_lock(original, ON).unwrap().expect("changed");
    assert!(text.starts_with(original), "{text}");
    assert!(text.contains(ABSENCE_LOCK_BLOCK_BEGIN) && text.contains(ABSENCE_LOCK_BLOCK_END));
    assert!(
        text.contains("[presence]\nabsence_lock = \"on\"\n"),
        "{text}"
    );
    assert!(!text.contains("absence_lock_delay_s"), "{text}");
    assert_eq!(
        parse_absence_lock(&text),
        Some(AbsenceLockSettings {
            on: true,
            delay_s: parse_absence_lock("").unwrap().delay_s
        })
    );
    assert_eq!(without_absence_keys(&text), without_absence_keys(original));

    // An empty or missing file gets the block alone.
    let text = render_absence_lock("", on_with(30))
        .unwrap()
        .expect("changed");
    assert_eq!(
        parse_absence_lock(&text),
        Some(AbsenceLockSettings {
            on: true,
            delay_s: 30
        })
    );
}

/// ABL10: an existing `[presence]` table gets the keys inside it, right after its header, and
/// keeps every other key and comment.
#[test]
fn test_abl10_on_inserts_the_keys_after_an_existing_presence_header() {
    let original = "# admin file\n[presence]\nscan_interval_ms = 700\n\n[pipeline]\ncamera_device = \"/dev/video0\"\n";
    let text = render_absence_lock(original, on_with(12))
        .unwrap()
        .expect("changed");
    let header = text.find("[presence]\n").unwrap();
    let begin = text.find(ABSENCE_LOCK_BLOCK_BEGIN).unwrap();
    assert_eq!(begin, header + "[presence]\n".len(), "{text}");
    assert_eq!(text.matches("[presence]").count(), 1, "{text}");
    assert!(text.contains("# admin file\n"));
    assert_eq!(
        parse_absence_lock(&text),
        Some(AbsenceLockSettings {
            on: true,
            delay_s: 12
        })
    );
    assert_eq!(without_absence_keys(&text), without_absence_keys(original));
    // A header with a trailing comment is a plain header too.
    let commented = "[presence] # presence\nscan_interval_ms = 700\n";
    let text = render_absence_lock(commented, ON)
        .unwrap()
        .expect("changed");
    assert_eq!(parse_absence_lock(&text).map(|s| s.on), Some(true));
}

/// ABL10: re-runs are idempotent, a new request replaces the block, and `off` restores the
/// earlier bytes exactly (the daemon default is off).
#[test]
fn test_abl10_idempotent_replace_and_off_restores_the_original_bytes() {
    for original in [
        "",
        "[pipeline]\ncamera_device = \"/dev/video2\"\n",
        "[presence]\nscan_interval_ms = 700\n",
        "[pipeline]\ncamera_device = \"/dev/video2\"", // no final newline
    ] {
        let first = render_absence_lock(original, ON).unwrap().expect("changed");
        assert_eq!(render_absence_lock(&first, ON).unwrap(), None, "unchanged");
        let longer = render_absence_lock(&first, on_with(60))
            .unwrap()
            .expect("delay changed");
        assert_eq!(longer.matches(ABSENCE_LOCK_BLOCK_BEGIN).count(), 1);
        assert_eq!(parse_absence_lock(&longer).map(|s| s.delay_s), Some(60));
        assert_eq!(
            render_absence_lock(&longer, on_with(60)).unwrap(),
            None,
            "unchanged"
        );
        let off = render_absence_lock(&longer, AbsenceLockRequest::Off)
            .unwrap()
            .expect("block removed");
        let expected = if original.is_empty() || original.ends_with('\n') {
            original.to_string()
        } else {
            format!("{original}\n")
        };
        assert_eq!(off, expected);
        assert_eq!(
            render_absence_lock(&off, AbsenceLockRequest::Off).unwrap(),
            None,
            "off twice is unchanged"
        );
    }
    // Off on a file without the mode is unchanged.
    assert_eq!(
        render_absence_lock("[pipeline]\n", AbsenceLockRequest::Off).unwrap(),
        None
    );
}

/// ABL10: hand-written keys are never overwritten: the same values are unchanged, others are
/// refused; so are broken markers, a text that is not TOML, `[presence]` in another form, `on`
/// with presence disabled and a delay outside the daemon's range.
#[test]
fn test_abl10_refusals_write_nothing() {
    let by_hand = "[presence]\nabsence_lock = \"on\"\nabsence_lock_delay_s = 20\n";
    assert_eq!(render_absence_lock(by_hand, on_with(20)).unwrap(), None);
    assert!(render_absence_lock(by_hand, ON).is_err());
    assert!(render_absence_lock(by_hand, AbsenceLockRequest::Off).is_err());
    assert_eq!(
        render_absence_lock(
            "[presence]\nabsence_lock = \"off\"\n",
            AbsenceLockRequest::Off
        )
        .unwrap(),
        None
    );

    let begin = format!("{ABSENCE_LOCK_BLOCK_BEGIN}\n");
    let end = format!("{ABSENCE_LOCK_BLOCK_END}\n");
    for broken in [
        begin.clone(),
        end.clone(),
        format!("{end}{begin}"),
        format!("{begin}{end}{begin}{end}"),
    ] {
        assert!(render_absence_lock(&broken, ON).is_err(), "{broken:?}");
        assert!(
            render_absence_lock(&broken, AbsenceLockRequest::Off).is_err(),
            "{broken:?}"
        );
    }
    for refused in [
        "[presence\n",
        "presence = { scan_interval_ms = 700 }\n",
        "presence.scan_interval_ms = 700\n",
        "[presence]\nenabled = false\n",
        "[presence]\nabsense_lock = \"on\"\n",
        "x = \"\"\"\n[presence]\n\"\"\"\n[presence]\n",
    ] {
        assert!(render_absence_lock(refused, ON).is_err(), "{refused:?}");
    }
    let min = parse_absence_lock("[presence]\nabsence_lock_delay_s = 3\n");
    assert!(min.is_some(), "3 s is the daemon minimum");
    for delay in [0, 2, 121, 10_000] {
        assert!(
            render_absence_lock("", on_with(delay)).is_err(),
            "{delay} s is outside the daemon range"
        );
    }
    for delay in [3, 120] {
        assert!(render_absence_lock("", on_with(delay)).is_ok(), "{delay}");
    }
}

/// ABL10: the file write: created with mode 0644 when absent, replaced atomically with the
/// original mode, unchanged files are not rewritten, a symbolic link is refused, `off` on a
/// missing file creates nothing.
#[test]
fn test_abl10_write_creates_updates_and_never_follows_a_link() {
    let dir = scratch("write");
    let path = dir.join("daemon.toml");
    assert_eq!(
        write_absence_lock(&path, AbsenceLockRequest::Off).unwrap(),
        AbsenceLockOutcome::Unchanged
    );
    assert!(!path.exists(), "off never creates the file");

    assert_eq!(
        write_absence_lock(&path, ON).unwrap(),
        AbsenceLockOutcome::Created
    );
    let meta = std::fs::metadata(&path).unwrap();
    assert_eq!(meta.permissions().mode() & 0o777, 0o644);
    assert_eq!(
        write_absence_lock(&path, ON).unwrap(),
        AbsenceLockOutcome::Unchanged
    );

    std::fs::write(&path, "[pipeline]\ncamera_device = \"/dev/video2\"\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
    assert_eq!(
        write_absence_lock(&path, on_with(9)).unwrap(),
        AbsenceLockOutcome::Updated
    );
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(parse_absence_lock(&text).map(|s| s.delay_s), Some(9));
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o640
    );
    assert_eq!(
        write_absence_lock(&path, AbsenceLockRequest::Off).unwrap(),
        AbsenceLockOutcome::Updated
    );
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "[pipeline]\ncamera_device = \"/dev/video2\"\n"
    );

    let link = dir.join("link.toml");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    assert!(write_absence_lock(&link, ON).is_err());
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "[pipeline]\ncamera_device = \"/dev/video2\"\n",
        "the link target is untouched"
    );
    // A refusal leaves no temporary file behind.
    std::fs::write(&path, "[presence]\nenabled = false\n").unwrap();
    assert!(write_absence_lock(&path, ON).is_err());
    let names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.iter().all(|n| !n.ends_with(".tmp")), "{names:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// ABL10: the command line: `on [--delay-s N] [--config PATH]` and `off [--config PATH]`,
/// `/etc/soos/daemon.toml` by default; the binary writes the file and prints the outcome.
#[test]
fn test_abl10_command_line() {
    assert_eq!(DEFAULT_DAEMON_CONFIG, "/etc/soos/daemon.toml");
    let parse = |args: &[&str]| Cli::try_parse_from(args);
    let cli = parse(&["soos-admin", "absence-lock", "on"]).unwrap();
    let Commands::AbsenceLock(args) = cli.command else {
        panic!("absence-lock command");
    };
    assert_eq!(args.action, AbsenceLockAction::On { delay_s: None });
    assert_eq!(args.config, Path::new(DEFAULT_DAEMON_CONFIG));
    let cli = parse(&[
        "soos-admin",
        "absence-lock",
        "on",
        "--delay-s",
        "15",
        "--config",
        "/tmp/x.toml",
    ])
    .unwrap();
    let Commands::AbsenceLock(args) = cli.command else {
        panic!("absence-lock command");
    };
    assert_eq!(args.action, AbsenceLockAction::On { delay_s: Some(15) });
    assert_eq!(args.config, Path::new("/tmp/x.toml"));
    let cli = parse(&["soos-admin", "absence-lock", "off"]).unwrap();
    let Commands::AbsenceLock(args) = cli.command else {
        panic!("absence-lock command");
    };
    assert_eq!(args.action, AbsenceLockAction::Off);
    for bad in [
        &["soos-admin", "absence-lock"][..],
        &["soos-admin", "absence-lock", "maximum"],
        &["soos-admin", "absence-lock", "off", "--delay-s", "8"],
        &["soos-admin", "absence-lock", "on", "--delay-s", "-1"],
        &["soos-admin", "absence-lock", "on", "--delay-s", "x"],
    ] {
        assert!(parse(bad).is_err(), "{bad:?}");
    }

    let dir = scratch("binary");
    let path = dir.join("daemon.toml");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_soos-admin"))
            .args(args)
            .arg("--config")
            .arg(&path)
            .output()
            .unwrap()
    };
    let out = run(&["absence-lock", "on", "--delay-s", "10"]);
    assert!(out.status.success(), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("absence lock: on"));
    assert_eq!(
        parse_absence_lock(&std::fs::read_to_string(&path).unwrap()),
        Some(AbsenceLockSettings {
            on: true,
            delay_s: 10
        })
    );
    let out = run(&["absence-lock", "on", "--delay-s", "500"]);
    assert!(!out.status.success(), "{out:?}");
    let out = run(&["absence-lock", "off"]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
    let _ = std::fs::remove_dir_all(&dir);
}
