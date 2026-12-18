//! STW5–STW7: answers → `scripts/setup.sh` options, value validation, exit-code mapping.

use soos_setup_tui::answers::parse_answers;
use soos_setup_tui::command::{
    setup_args, valid_rp_id, valid_tailscale_login, valid_user_name, SetupOutcome,
};
use soos_setup_tui::progress::{failure_step, RunReport};
use soos_setup_tui::WizardError;

fn args(text: &str) -> Vec<String> {
    setup_args(&parse_answers(text).unwrap()).unwrap()
}

/// STW5: an empty answers file is a plain non-interactive run: `--yes` and nothing else, so
/// setup.sh keeps every current state (a feature already turned off stays off).
#[test]
fn test_stw5_absent_keys_emit_no_option() {
    assert_eq!(args(""), ["--yes"]);
    assert_eq!(args("mode = \"advanced\""), ["--yes"]);
    assert_eq!(
        args("enroll = true"),
        ["--yes"],
        "enroll on is setup's default"
    );
    assert_eq!(args("companion = true"), ["--yes"]);
}

/// STW5: every answered key maps to its exact setup.sh option, in a fixed order.
#[test]
fn test_stw5_full_answers_map_to_the_exact_options() {
    let text = r#"
user = "alice"
enroll = false
presence = false
lock_widget = true
companion = true
tailscale_login = "alice@example.com"
rp_id = "laptop.tail1234.ts.net"
funnel = true
remote_unlock = false
password_alerts = true
push = true
offline_alerts = false
camera_view = true
camera_view_funnel = false
ring = false
"#;
    assert_eq!(
        args(text),
        [
            "--yes",
            "--user",
            "alice",
            "--no-enroll",
            "--presence",
            "off",
            "--lock-widget",
            "on",
            "--tailscale-login",
            "alice@example.com",
            "--rp-id",
            "laptop.tail1234.ts.net",
            "--funnel",
            "on",
            "--remote-unlock",
            "off",
            "--password-alerts",
            "on",
            "--push",
            "on",
            "--offline-alerts",
            "off",
            "--camera-view",
            "on",
            "--camera-view-funnel",
            "off",
            "--ring",
            "off",
        ]
    );
    assert_eq!(
        args("companion = false\nenroll = true\nlock_widget = false"),
        ["--yes", "--lock-widget", "off", "--no-remote"]
    );
}

/// STW5: an inconsistent answers file yields no command at all.
#[test]
fn test_stw5_inconsistent_answers_yield_no_command() {
    let a = parse_answers("push = true\npassword_alerts = false").unwrap();
    assert!(matches!(setup_args(&a), Err(WizardError::Conflict { .. })));
    let a = parse_answers("companion = false\nring = true").unwrap();
    assert_eq!(setup_args(&a), Err(WizardError::CompanionOff));
}

/// STW6: the values mirror setup.sh's validators and can never start an option.
#[test]
fn test_stw6_value_validators() {
    for ok in ["alice", "_svc", "a-b_c9", "machine$", &"a".repeat(32)] {
        assert!(valid_user_name(ok), "{ok}");
    }
    for bad in [
        "",
        "root",
        "-alice",
        "Alice",
        "9lives",
        "a b",
        "a$b",
        "al/ice",
        &"a".repeat(33),
    ] {
        assert!(!valid_user_name(bad), "{bad}");
    }

    for ok in [
        "alice@example.com",
        "bob@github",
        "a.b_c%d+e@f-g",
        &"a".repeat(254),
    ] {
        assert!(valid_tailscale_login(ok), "{ok}");
    }
    for bad in [
        "",
        "-alice@example.com",
        "alice @example.com",
        "alice\"@x",
        "alice'@x",
        "alice;rm",
        "é@x",
        &"a".repeat(255),
    ] {
        assert!(!valid_tailscale_login(bad), "{bad}");
    }

    for ok in ["pc.tail.ts.net", "my-pc.tail-1234.ts.net", "a.b.c.ts.net"] {
        assert!(valid_rp_id(ok), "{ok}");
    }
    let long_label = format!("{}.tail.ts.net", "a".repeat(64));
    let too_long = format!("{}.ts.net", vec!["a".repeat(60); 5].join("."));
    for bad in [
        "",
        "ts.net",
        "tail.ts.net",
        "PC.tail.ts.net",
        "pc.tail.ts.net.",
        "pc..tail.ts.net",
        ".pc.tail.ts.net",
        "-pc.tail.ts.net",
        "pc-.tail.ts.net",
        "pc.tail.example.com",
        "https://pc.tail.ts.net",
        "pc.tail.ts.net:443",
        "pc_x.tail.ts.net",
        long_label.as_str(),
        too_long.as_str(),
    ] {
        assert!(!valid_rp_id(bad), "{bad}");
    }

    for (text, field) in [
        ("user = \"root\"", "user"),
        ("user = \"--help\"", "user"),
        ("tailscale_login = \"--dry-run\"", "tailscale_login"),
        ("rp_id = \"--system-phase\"", "rp_id"),
        ("rp_id = \"pc.tail.ts.net\\nx\"", "rp_id"),
    ] {
        let a = parse_answers(text).unwrap();
        assert_eq!(
            setup_args(&a),
            Err(WizardError::InvalidValue { field }),
            "{text}"
        );
    }
}

/// STX26: exit code 8 (the Funnel exposure did not answer from the Internet, ADR 2026-12-18
/// "Setup Exposes the Phone Companion Through Tailscale") has its own outcome and summary.
#[test]
fn test_stx_exit_8_maps_to_funnel_unverified() {
    let outcome = SetupOutcome::from_exit(Some(8));
    assert_eq!(outcome, SetupOutcome::FunnelUnverified);
    assert!(outcome.retry_makes_sense());
    let text = outcome.summary();
    assert!(
        text.is_ascii() && text.ends_with('.') && text.contains("Funnel"),
        "{text}"
    );
    assert_ne!(text, SetupOutcome::Unknown.summary());
}

/// STW7b (GitHub #707 follow-up of #854): exit code 6 (installed, the PAM activation failed
/// and the PAM stack was restored) has its own outcome and summary instead of `Unknown`.
#[test]
fn test_stw7b_exit_6_maps_to_pam_rolled_back() {
    let outcome = SetupOutcome::from_exit(Some(6));
    assert_eq!(outcome, SetupOutcome::PamRolledBack);
    assert!(outcome.retry_makes_sense());
    let text = outcome.summary();
    assert!(
        text.is_ascii() && text.ends_with('.') && text.contains("PAM") && text.contains("restored"),
        "{text}"
    );
    assert_ne!(text, SetupOutcome::Unknown.summary());
    assert_eq!(failure_step(outcome, &RunReport::new()), None);
}

/// STW7: every documented setup.sh exit code has a fixed English summary.
#[test]
fn test_stw7_exit_codes_map_to_fixed_summaries() {
    let cases = [
        (Some(0), SetupOutcome::Done, false),
        (Some(1), SetupOutcome::Failed, true),
        (Some(2), SetupOutcome::UsageError, false),
        (Some(3), SetupOutcome::EnrollmentFailed, true),
        (Some(4), SetupOutcome::SystemPhaseRefused, false),
        (Some(5), SetupOutcome::CompanionFailed, true),
        (Some(40), SetupOutcome::BuildFailed, true),
        (Some(70), SetupOutcome::DaemonNotReady, true),
        (Some(129), SetupOutcome::Interrupted, true),
        (Some(130), SetupOutcome::Interrupted, true),
        (Some(131), SetupOutcome::Interrupted, true),
        (Some(143), SetupOutcome::Interrupted, true),
        (None, SetupOutcome::Interrupted, true),
        (Some(6), SetupOutcome::PamRolledBack, true),
        (Some(-1), SetupOutcome::Unknown, false),
    ];
    let mut summaries = std::collections::BTreeSet::new();
    for (code, outcome, retry) in cases {
        assert_eq!(SetupOutcome::from_exit(code), outcome, "{code:?}");
        assert_eq!(outcome.retry_makes_sense(), retry, "{outcome:?}");
        let text = outcome.summary();
        assert!(text.is_ascii() && text.ends_with('.') && !text.is_empty());
        summaries.insert(text);
    }
    assert_eq!(summaries.len(), 11, "one distinct summary per outcome");
}
