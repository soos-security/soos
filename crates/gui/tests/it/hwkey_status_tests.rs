//! GitHub #817 (last code piece): the security key rows of the Live Inspection telemetry card
//! (matrix HWG1–HWG4). The GUI maps `[hwkey] mode`, `[hwkey] lock_on_removal` and the daemon's
//! `hwkey-status` record to display enums only; anything unrecognised or unreadable is unknown.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions and unwrap"
)]

use std::fs;
use std::time::{Duration, Instant};

use soos_gui::hwkey_status::{
    decode_removal_status, hwkey_rows, parse_hwkey_keys, read_hwkey_keys, read_removal_status,
    shown_hwkey_rows, HwkeyPoll, HwkeyView, KeyUnlockView, RemovalSetting, RemovalStatusView,
    HWKEY_POLL_INTERVAL, HWKEY_STATUS_FILE, MAX_HWKEY_STATUS_LEN,
};
use soos_gui::proximity_status::RowTone;

/// HWG1: the four mode names and the removal boolean map to their enums; a missing table or
/// key is off; invalid TOML, a non-table `[hwkey]`, a wrong type or an unknown name is unknown.
#[test]
fn test_hwg1_daemon_toml_keys_map_to_display_enums() {
    assert_eq!(
        parse_hwkey_keys(""),
        (KeyUnlockView::Off, RemovalSetting::Off)
    );
    assert_eq!(
        parse_hwkey_keys("[pipeline]\ncamera_device = \"/dev/video0\"\n"),
        (KeyUnlockView::Off, RemovalSetting::Off)
    );
    for (name, view) in [
        ("off", KeyUnlockView::Off),
        ("key_only", KeyUnlockView::KeyOnly),
        ("key_and_face", KeyUnlockView::KeyAndFace),
        ("fallback", KeyUnlockView::Fallback),
        ("KEY_ONLY", KeyUnlockView::Unknown),
        ("on", KeyUnlockView::Unknown),
    ] {
        assert_eq!(
            parse_hwkey_keys(&format!("[hwkey]\nmode = \"{name}\"\n")).0,
            view,
            "{name}"
        );
    }
    assert_eq!(
        parse_hwkey_keys("[hwkey]\nmode = 1\n").0,
        KeyUnlockView::Unknown
    );
    assert_eq!(
        parse_hwkey_keys("[hwkey]\nlock_on_removal = true\n"),
        (KeyUnlockView::Off, RemovalSetting::On)
    );
    assert_eq!(
        parse_hwkey_keys("[hwkey]\nlock_on_removal = false\nmode = \"key_and_face\"\n"),
        (KeyUnlockView::KeyAndFace, RemovalSetting::Off)
    );
    assert_eq!(
        parse_hwkey_keys("[hwkey]\nlock_on_removal = \"yes\"\n").1,
        RemovalSetting::Unknown
    );
    for broken in ["hwkey = 3\n", "[hwkey\nmode = \"off\"\n"] {
        assert_eq!(
            parse_hwkey_keys(broken),
            (KeyUnlockView::Unknown, RemovalSetting::Unknown),
            "{broken}"
        );
    }

    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("daemon.toml");
    assert_eq!(
        read_hwkey_keys(&path),
        (KeyUnlockView::Off, RemovalSetting::Off),
        "no daemon.toml: the daemon defaults"
    );
    fs::write(
        &path,
        "[hwkey]\nmode = \"fallback\"\nlock_on_removal = true\n",
    )
    .unwrap();
    assert_eq!(
        read_hwkey_keys(&path),
        (KeyUnlockView::Fallback, RemovalSetting::On)
    );
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert_eq!(
        read_hwkey_keys(&path),
        (KeyUnlockView::Unknown, RemovalSetting::Unknown),
        "not a regular file"
    );
}

/// HWG2: the status record decodes to its four states; anything else (a missing newline,
/// garbage, an oversized file, a symbolic link, a directory or a FIFO) is invalid, and a missing
/// file is missing; never followed, never blocking.
#[test]
fn test_hwg2_status_file_is_read_bounded() {
    for (state, view) in [
        ("disarmed", RemovalStatusView::Disarmed),
        ("present", RemovalStatusView::Present),
        ("absent", RemovalStatusView::Absent),
        ("unknown", RemovalStatusView::KeyStateUnknown),
    ] {
        assert_eq!(
            decode_removal_status(format!("lock_on_removal={state}\n").as_bytes()),
            view
        );
    }
    for bad in [
        &b"lock_on_removal=present"[..],
        b"lock_on_removal=armed\n",
        b"garbage\n",
        b"",
        b"\xff\n",
    ] {
        assert_eq!(decode_removal_status(bad), RemovalStatusView::Invalid);
    }

    let temp = tempfile::tempdir().unwrap();
    assert_eq!(read_removal_status(temp.path()), RemovalStatusView::Missing);
    let file = temp.path().join(HWKEY_STATUS_FILE);
    fs::write(&file, "lock_on_removal=present\n").unwrap();
    assert_eq!(read_removal_status(temp.path()), RemovalStatusView::Present);
    fs::write(&file, vec![b'a'; MAX_HWKEY_STATUS_LEN + 1]).unwrap();
    assert_eq!(read_removal_status(temp.path()), RemovalStatusView::Invalid);
    fs::remove_file(&file).unwrap();
    let target = temp.path().join("real");
    fs::write(&target, "lock_on_removal=present\n").unwrap();
    std::os::unix::fs::symlink(&target, &file).unwrap();
    assert_eq!(read_removal_status(temp.path()), RemovalStatusView::Invalid);
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    assert_eq!(read_removal_status(temp.path()), RemovalStatusView::Invalid);
    fs::remove_dir(&file).unwrap();
    nix::unistd::mkfifo(&file, nix::sys::stat::Mode::from_bits_truncate(0o600)).unwrap();
    assert_eq!(read_removal_status(temp.path()), RemovalStatusView::Invalid);
}

/// HWG3: the rows: the mode, and the live removal state when the daemon publishes one (else the
/// setting, unknown when the status cannot be read); hidden while everything is off; no digit
/// (no key id, credential, UUID or device number) in any row.
#[test]
fn test_hwg3_rows_show_enums_only() {
    let view = |mode, removal, status| HwkeyView {
        mode,
        removal,
        status,
    };
    let rows = hwkey_rows(HwkeyView::OFF);
    assert_eq!(rows[0].label, "Security key");
    assert_eq!(rows[0].value, "Off");
    assert_eq!(rows[1].label, "Lock when the key is unplugged");
    assert_eq!(rows[1].value, "Off");
    assert!(shown_hwkey_rows(HwkeyView::OFF).is_none());
    assert!(
        shown_hwkey_rows(view(
            KeyUnlockView::Off,
            RemovalSetting::Off,
            RemovalStatusView::Denied
        ))
        .is_none(),
        "a closed /run/soos with both settings off shows nothing"
    );

    let mut all = Vec::new();
    for (mode, expected) in [
        (
            KeyUnlockView::KeyOnly,
            (
                "Key only",
                "Your face is not used to unlock. Nothing unlocks when you arrive.",
            ),
        ),
        (
            KeyUnlockView::KeyAndFace,
            (
                "Key and face",
                "Both are needed. Nothing unlocks when you arrive.",
            ),
        ),
        (
            KeyUnlockView::Fallback,
            (
                "Backup",
                "The key takes over when the camera is not available.",
            ),
        ),
        (
            KeyUnlockView::Unknown,
            (
                "Not known",
                "The settings of the service could not be read.",
            ),
        ),
    ] {
        let v = view(mode, RemovalSetting::Off, RemovalStatusView::Missing);
        let rows = shown_hwkey_rows(v).expect("shown while a mode is set or unknown");
        assert_eq!((rows[0].value, rows[0].note), expected);
        assert_eq!(rows[1].value, "Off");
        all.extend(rows);
    }

    for (status, expected, note, tone) in [
        (
            RemovalStatusView::Present,
            "On, key present",
            "This PC locks when you unplug the key.",
            RowTone::Good,
        ),
        (
            RemovalStatusView::Absent,
            "On, no key",
            "The key was unplugged: this PC locks.",
            RowTone::Bad,
        ),
        (
            RemovalStatusView::Disarmed,
            "On, no key used yet",
            "It starts once a registered key has been used.",
            RowTone::Warning,
        ),
        (
            RemovalStatusView::KeyStateUnknown,
            "On, key not readable",
            "Nothing locks while the key cannot be read.",
            RowTone::Warning,
        ),
        (
            RemovalStatusView::Missing,
            "Not known",
            "The service does not report it. It may be stopped.",
            RowTone::Muted,
        ),
        (
            RemovalStatusView::Denied,
            "Not known",
            "This account cannot read it.",
            RowTone::Muted,
        ),
        (
            RemovalStatusView::Invalid,
            "Not known",
            "What the service wrote could not be understood.",
            RowTone::Muted,
        ),
    ] {
        let rows = shown_hwkey_rows(view(KeyUnlockView::Off, RemovalSetting::On, status))
            .expect("shown while the lock on removal is on");
        assert_eq!(rows[1].value, expected, "{status:?}");
        assert_eq!(rows[1].note, note, "{status:?}");
        assert_eq!(rows[1].tone, tone, "{status:?}");
        all.extend(rows);
    }
    let unknown = hwkey_rows(view(
        KeyUnlockView::Unknown,
        RemovalSetting::Unknown,
        RemovalStatusView::Missing,
    ));
    assert_eq!(unknown[1].value, "Not known");
    all.extend(unknown);
    // A live status is shown even when the configuration reads off (not restarted yet).
    let live = hwkey_rows(view(
        KeyUnlockView::Off,
        RemovalSetting::Off,
        RemovalStatusView::Present,
    ));
    assert_eq!(live[1].value, "On, key present");
    for row in all {
        let words = format!("{}{}", row.value, row.note);
        assert!(!words.chars().any(|c| c.is_ascii_digit()), "{row:?}");
    }
}

/// HWG4: the poll reads both files at most once per interval; the disabled poll never reads.
#[test]
fn test_hwg4_poll_is_throttled() {
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("daemon.toml");
    let mut poll = HwkeyPoll::new(config.clone(), temp.path().to_path_buf());
    let start = Instant::now();
    assert_eq!(poll.view_at(start), HwkeyView::OFF);
    fs::write(
        &config,
        "[hwkey]\nmode = \"key_only\"\nlock_on_removal = true\n",
    )
    .unwrap();
    fs::write(
        temp.path().join(HWKEY_STATUS_FILE),
        "lock_on_removal=disarmed\n",
    )
    .unwrap();
    assert_eq!(
        poll.view_at(start + Duration::from_millis(500)),
        HwkeyView::OFF,
        "not reread before the interval"
    );
    assert_eq!(
        poll.view_at(start + HWKEY_POLL_INTERVAL),
        HwkeyView {
            mode: KeyUnlockView::KeyOnly,
            removal: RemovalSetting::On,
            status: RemovalStatusView::Disarmed,
        }
    );
    assert_eq!(HwkeyPoll::disabled().view_at(start), HwkeyView::OFF);
}
