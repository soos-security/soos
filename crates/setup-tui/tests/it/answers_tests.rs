//! STW1–STW2: the answers file is strict, bounded and never followed through a link.

use soos_setup_tui::answers::{load_answers, parse_answers, Answers, Mode, MAX_ANSWERS_BYTES};
use soos_setup_tui::WizardError;

/// STW1: an empty file is valid and answers nothing; every documented key parses.
#[test]
fn test_stw1_empty_and_full_answers_parse() {
    assert_eq!(parse_answers("").unwrap(), Answers::default());
    assert_eq!(Answers::default().mode, None);

    let full = r#"
mode = "advanced"
user = "alice"
enroll = true
presence = false
lock_widget = true
companion = true
tailscale_login = "alice@example.com"
rp_id = "laptop.tail1234.ts.net"
funnel = true
remote_unlock = false
password_alerts = true
push = true
offline_alerts = true
camera_view = true
camera_view_funnel = false
ring = true
"#;
    let a = parse_answers(full).unwrap();
    assert_eq!(a.mode, Some(Mode::Advanced));
    assert_eq!(a.user.as_deref(), Some("alice"));
    assert_eq!(a.enroll, Some(true));
    assert_eq!(a.presence, Some(false));
    assert_eq!(a.lock_widget, Some(true));
    assert_eq!(a.companion, Some(true));
    assert_eq!(a.tailscale_login.as_deref(), Some("alice@example.com"));
    assert_eq!(a.rp_id.as_deref(), Some("laptop.tail1234.ts.net"));
    assert_eq!(a.funnel, Some(true));
    assert_eq!(a.remote_unlock, Some(false));
    assert_eq!(a.password_alerts, Some(true));
    assert_eq!(a.push, Some(true));
    assert_eq!(a.offline_alerts, Some(true));
    assert_eq!(a.camera_view, Some(true));
    assert_eq!(a.camera_view_funnel, Some(false));
    assert_eq!(a.ring, Some(true));
    assert_eq!(
        parse_answers("mode = \"normal\"").unwrap().mode,
        Some(Mode::Normal)
    );
    assert_eq!(Mode::default(), Mode::Normal);
}

/// STW1: an unknown key, a wrong type, a bad mode or broken TOML is refused with a fixed text
/// that never echoes the file.
#[test]
fn test_stw1_unknown_key_wrong_type_and_bad_toml_are_refused() {
    for text in [
        "password = \"hunter2\"",
        "funnel = \"yes\"",
        "mode = \"expert\"",
        "user = [\"alice\"]",
        "ring = true\nring = false",
        "this is not toml",
    ] {
        let err = parse_answers(text).unwrap_err();
        assert_eq!(err, WizardError::AnswersInvalid, "{text:?}");
        let shown = err.to_string();
        assert!(!shown.contains("hunter2"), "the error never echoes content");
        assert!(shown.is_ascii());
    }
}

/// STW2: a file longer than the bound is refused before parsing.
#[test]
fn test_stw2_oversized_answers_are_refused() {
    let mut text = String::from("# ");
    text.push_str(&"x".repeat(MAX_ANSWERS_BYTES));
    assert_eq!(
        parse_answers(&text).unwrap_err(),
        WizardError::AnswersTooLarge {
            max: MAX_ANSWERS_BYTES
        }
    );
    let at_bound = format!("#{}", "x".repeat(MAX_ANSWERS_BYTES - 1));
    assert_eq!(at_bound.len(), MAX_ANSWERS_BYTES);
    assert!(parse_answers(&at_bound).is_ok());

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.toml");
    std::fs::write(&path, &text).unwrap();
    assert_eq!(
        load_answers(&path).unwrap_err(),
        WizardError::AnswersTooLarge {
            max: MAX_ANSWERS_BYTES
        }
    );
}

/// STW2: a symbolic link, a directory or a FIFO is never opened; a missing file or non-UTF-8
/// content is unreadable; a regular file loads.
#[test]
fn test_stw2_only_regular_files_are_loaded() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("answers.toml");
    std::fs::write(&real, "ring = false\n").unwrap();
    assert_eq!(load_answers(&real).unwrap().ring, Some(false));

    let link = dir.path().join("link.toml");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    assert_eq!(
        load_answers(&link).unwrap_err(),
        WizardError::AnswersNotRegularFile
    );
    assert_eq!(
        load_answers(dir.path()).unwrap_err(),
        WizardError::AnswersNotRegularFile
    );

    let fifo = dir.path().join("fifo");
    let status = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .unwrap();
    assert!(status.success());
    // Must return at once: a FIFO without a writer would block an open().
    assert_eq!(
        load_answers(&fifo).unwrap_err(),
        WizardError::AnswersNotRegularFile
    );

    assert_eq!(
        load_answers(&dir.path().join("missing.toml")).unwrap_err(),
        WizardError::AnswersUnreadable
    );
    let binary = dir.path().join("binary.toml");
    std::fs::write(&binary, [0xff, 0xfe, 0x00]).unwrap();
    assert_eq!(
        load_answers(&binary).unwrap_err(),
        WizardError::AnswersUnreadable
    );
}
