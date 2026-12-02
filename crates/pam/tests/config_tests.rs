//! Contractual unit tests for PAM argv parsing and configuration extraction.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::print_stderr,
    reason = "Contractual integration tests use assertions, unwrap, and expect"
)]

use pam_soos::config::{flag_present, parse_argv, service_flag_names, PamEvent};
use std::ffi::CString;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

/// `true` when running as root, where `EACCES` cannot be produced on a `0o000` directory.
fn running_as_root() -> bool {
    // SAFETY: `geteuid()` takes no arguments and never fails.
    unsafe { libc::geteuid() == 0 }
}

#[test]
fn test_default_config_on_null_argv() {
    // SAFETY: null pointer passed with argc 0
    let config = unsafe { parse_argv(0, std::ptr::null()) };
    assert_eq!(config.timeout_ms, 1000);
    assert_eq!(config.event, None);
    assert_eq!(config.socket_path, PathBuf::from("/run/soos/daemon.sock"));
    assert_eq!(config.service, "pam_soos");
}

#[test]
fn test_negative_or_zero_argc_returns_default() {
    let ptr = std::ptr::null();
    // SAFETY: null pointer with negative or zero argc
    let config_neg = unsafe { parse_argv(-5, ptr) };
    assert_eq!(config_neg.timeout_ms, 1000);
    assert_eq!(config_neg.event, None);

    // SAFETY: null pointer with zero argc
    let config_zero = unsafe { parse_argv(0, ptr) };
    assert_eq!(config_zero.timeout_ms, 1000);
}

#[test]
fn test_parse_timeout_ms() {
    let arg1 = CString::new("timeout_ms=180").unwrap();
    let args = [arg1.as_ptr().cast::<u8>()];

    // SAFETY: args contains 1 valid C string pointer
    let config = unsafe { parse_argv(1, args.as_ptr()) };
    assert_eq!(config.timeout_ms, 180);
    assert_eq!(config.event, None);
}

#[test]
fn test_parse_event_password_failed() {
    let arg1 = CString::new("event=password-failed").unwrap();
    let arg2 = CString::new("timeout_ms=20").unwrap();
    let args = [arg1.as_ptr().cast::<u8>(), arg2.as_ptr().cast::<u8>()];

    // SAFETY: args contains 2 valid C string pointers
    let config = unsafe { parse_argv(2, args.as_ptr()) };
    assert_eq!(config.event, Some(PamEvent::PasswordFailed));
    assert_eq!(config.timeout_ms, 20);
}

#[test]
fn test_parse_custom_socket_and_service() {
    let arg1 = CString::new("socket_path=/tmp/custom.sock").unwrap();
    let arg2 = CString::new("service=sudo").unwrap();
    let args = [arg1.as_ptr().cast::<u8>(), arg2.as_ptr().cast::<u8>()];

    // SAFETY: args contains 2 valid C string pointers
    let config = unsafe { parse_argv(2, args.as_ptr()) };
    assert_eq!(config.socket_path, PathBuf::from("/tmp/custom.sock"));
    assert_eq!(config.service, "sudo");
}

#[test]
fn test_parse_timeout_clamping() {
    // Under minimum (10ms)
    let arg_low = CString::new("timeout_ms=5").unwrap();
    let args_low = [arg_low.as_ptr().cast::<u8>()];
    // SAFETY: args_low contains 1 valid pointer
    let config_low = unsafe { parse_argv(1, args_low.as_ptr()) };
    assert_eq!(config_low.timeout_ms, 10);

    // Over maximum (5000ms)
    let arg_high = CString::new("timeout_ms=99999").unwrap();
    let args_high = [arg_high.as_ptr().cast::<u8>()];
    // SAFETY: args_high contains 1 valid pointer
    let config_high = unsafe { parse_argv(1, args_high.as_ptr()) };
    assert_eq!(config_high.timeout_ms, 5000);
}

#[test]
fn test_safely_ignores_unknown_or_corrupted_arguments() {
    let arg1 = CString::new("invalid_arg").unwrap();
    let arg2 = CString::new("timeout_ms=not_a_number").unwrap();
    let arg3 = CString::new("something=other").unwrap();
    let args = [
        arg1.as_ptr().cast::<u8>(),
        std::ptr::null(), // Null pointer embedded inside array!
        arg2.as_ptr().cast::<u8>(),
        arg3.as_ptr().cast::<u8>(),
    ];

    // SAFETY: args array has length 4 with valid pointers and deliberate null
    let config = unsafe { parse_argv(4, args.as_ptr()) };
    assert_eq!(config.timeout_ms, 1000); // Kept default
    assert_eq!(config.event, None);
}

#[test]
fn test_parse_uid_override() {
    let arg1 = CString::new("uid=1001").unwrap();
    let args = [arg1.as_ptr().cast::<u8>()];
    // SAFETY: args contains 1 valid C string pointer
    let config = unsafe { parse_argv(1, args.as_ptr()) };
    assert_eq!(config.uid, Some(1001));
}

#[test]
fn test_parse_whitespace_padded_arguments() {
    let arg1 = CString::new("  timeout_ms=150  ").unwrap();
    let arg2 = CString::new("  event=password-failed  ").unwrap();
    let arg3 = CString::new("  socket_path=/tmp/test.sock  ").unwrap();
    let arg4 = CString::new("  service=custom_svc  ").unwrap();
    let args = [
        arg1.as_ptr().cast::<u8>(),
        arg2.as_ptr().cast::<u8>(),
        arg3.as_ptr().cast::<u8>(),
        arg4.as_ptr().cast::<u8>(),
    ];

    // SAFETY: args contains 4 valid C string pointers with padding
    let config = unsafe { parse_argv(4, args.as_ptr()) };
    assert_eq!(config.timeout_ms, 150);
    assert_eq!(config.event, Some(PamEvent::PasswordFailed));
    assert_eq!(config.socket_path, PathBuf::from("/tmp/test.sock"));
    assert_eq!(config.service, "custom_svc");
}

#[test]
fn test_parse_zero_timeout_clamps_to_min() {
    let arg = CString::new("timeout_ms=0").unwrap();
    let args = [arg.as_ptr().cast::<u8>()];
    // SAFETY: args contains 1 valid pointer
    let config = unsafe { parse_argv(1, args.as_ptr()) };
    assert_eq!(config.timeout_ms, 10);
}

#[test]
fn test_parse_empty_socket_and_service_preserves_default() {
    let arg1 = CString::new("socket_path=").unwrap();
    let arg2 = CString::new("service=").unwrap();
    let args = [arg1.as_ptr().cast::<u8>(), arg2.as_ptr().cast::<u8>()];

    // SAFETY: args contains 2 valid pointers
    let config = unsafe { parse_argv(2, args.as_ptr()) };
    assert_eq!(config.socket_path, PathBuf::from("/run/soos/daemon.sock"));
    assert_eq!(config.service, "pam_soos");
}

#[test]
fn test_parse_argc_exceeding_max_argc_is_bounded() {
    let arg = CString::new("timeout_ms=100").unwrap();
    let mut args: Vec<*const u8> = (0..128).map(|_| arg.as_ptr().cast::<u8>()).collect();

    // SAFETY: args has 128 valid pointers, argc passed is 128 (> MAX_ARGC 64)
    let config = unsafe { parse_argv(128, args.as_mut_ptr()) };
    assert_eq!(config.timeout_ms, 100);
}

#[test]
fn test_parse_unterminated_string_exceeding_max_arg_len() {
    // 300 non-null bytes without terminating null
    let long_bytes = vec![b'a'; 300];
    let args = [long_bytes.as_ptr()];

    // SAFETY: pointer has 300 non-null bytes; extract_bounded_str must safely stop at MAX_ARG_LEN without out-of-bounds read
    let config = unsafe { parse_argv(1, args.as_ptr()) };
    assert_eq!(config.timeout_ms, 1000); // Kept default
}

#[test]
fn test_parse_disabled_arg_and_file_check() {
    let arg = CString::new("disabled").unwrap();
    let args = [arg.as_ptr().cast::<u8>()];
    // SAFETY: args contains 1 valid pointer to a null-terminated C string
    let config = unsafe { parse_argv(1, args.as_ptr()) };
    assert!(
        config.disabled,
        "Argument 'disabled' must set config.disabled = true"
    );
    assert!(
        config.is_disabled(),
        "config.is_disabled() must be true when disabled argument is set"
    );
}

#[test]
fn test_gdm_disable_file_triggers_disabled_state() {
    let temp = tempfile::tempdir().unwrap();
    let disable_file = temp.path().join("gdm.disable");
    std::fs::write(&disable_file, "disabled").unwrap();

    let config = pam_soos::config::PamConfig {
        service: "gdm-password".to_string(),
        disable_file: Some(disable_file),
        ..Default::default()
    };

    assert!(
        config.is_disabled(),
        "GDM password service must be reported as disabled when disable_file exists"
    );
}

#[test]
fn test_authenticate_with_none_handle_returns_ignore_cleanly() {
    // Hermetic setup: an absent socket in a private directory, never the default
    // `/run/soos/daemon.sock`. On a host running `soos-daemon` with an enrolled user in
    // front of the camera, the default socket answered `Allow` and this test saw
    // `PAM_SUCCESS`.
    let tmp = tempfile::tempdir().unwrap();
    let config = pam_soos::config::PamConfig {
        socket_path: tmp.path().join("absent.sock"),
        ..Default::default()
    };
    let result = pam_soos::SoosPam::authenticate_with_config(None, &config);
    assert_eq!(
        result,
        pam_soos::PamResultCode::PAM_IGNORE,
        "authenticate_with_config(None) must return PAM_IGNORE without panicking"
    );
}

// ---------------------------------------------------------------------------
// GitHub #176 (review PAM-05): the PAM_SERVICE item drives the service name and the
// administrator disable flags (`gdm.disable`, `<service>.disable`) actually apply.
// ---------------------------------------------------------------------------

fn config_with_flag_dir(dir: &std::path::Path) -> pam_soos::config::PamConfig {
    pam_soos::config::PamConfig {
        flag_dir: dir.to_path_buf(),
        ..Default::default()
    }
}

#[test]
fn test_default_flag_dir_is_etc_soos() {
    let config = pam_soos::config::PamConfig::default();
    assert_eq!(config.flag_dir, PathBuf::from("/etc/soos"));
    assert!(!config.service_from_args);
}

#[test]
fn test_service_argument_marks_service_as_explicit() {
    let arg = CString::new("service=sudo").unwrap();
    let args = [arg.as_ptr().cast::<u8>()];
    // SAFETY: args contains 1 valid C string pointer
    let config = unsafe { parse_argv(1, args.as_ptr()) };
    assert_eq!(config.service, "sudo");
    assert!(config.service_from_args);

    let empty = CString::new("service=").unwrap();
    let args_empty = [empty.as_ptr().cast::<u8>()];
    // SAFETY: args_empty contains 1 valid C string pointer
    let config_empty = unsafe { parse_argv(1, args_empty.as_ptr()) };
    assert!(
        !config_empty.service_from_args,
        "an empty service= argument must not count as an explicit service"
    );
}

#[test]
fn test_pam_service_item_used_when_no_service_argument() {
    let mut config = pam_soos::config::PamConfig::default();
    config.apply_pam_service(b"gdm-password");
    assert_eq!(config.service, "gdm-password");
}

#[test]
fn test_explicit_service_argument_wins_over_pam_service_item() {
    let arg = CString::new("service=sudo").unwrap();
    let args = [arg.as_ptr().cast::<u8>()];
    // SAFETY: args contains 1 valid C string pointer
    let mut config = unsafe { parse_argv(1, args.as_ptr()) };
    config.apply_pam_service(b"gdm-password");
    assert_eq!(config.service, "sudo");
}

#[test]
fn test_pam_service_item_is_bounded_and_validated() {
    let mut long = pam_soos::config::PamConfig::default();
    long.apply_pam_service("s".repeat(200).as_bytes());
    assert_eq!(long.service.len(), soos_protocol::MAX_SERVICE_LEN);

    // Multi-byte UTF-8 straddling the bound is truncated on a char boundary.
    let mut multibyte = pam_soos::config::PamConfig::default();
    let name = format!("{}é", "a".repeat(soos_protocol::MAX_SERVICE_LEN - 1));
    multibyte.apply_pam_service(name.as_bytes());
    assert_eq!(
        multibyte.service,
        "a".repeat(soos_protocol::MAX_SERVICE_LEN - 1)
    );

    let mut invalid = pam_soos::config::PamConfig::default();
    invalid.apply_pam_service(&[0xff, 0xfe, b'x']);
    assert_eq!(
        invalid.service, "pam_soos",
        "non UTF-8 service keeps the default"
    );

    let mut empty = pam_soos::config::PamConfig::default();
    empty.apply_pam_service(b"   ");
    assert_eq!(empty.service, "pam_soos", "blank service keeps the default");
}

#[test]
fn test_gdm_disable_flag_in_flag_dir_disables_every_gdm_service() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("gdm.disable"), "").unwrap();

    for service in ["gdm-password", "gdm-fingerprint", "gdm-smartcard"] {
        let mut config = config_with_flag_dir(temp.path());
        config.apply_pam_service(service.as_bytes());
        assert!(
            config.is_disabled(),
            "{service} must be disabled by <flag_dir>/gdm.disable"
        );
    }

    let mut sudo = config_with_flag_dir(temp.path());
    sudo.apply_pam_service(b"sudo");
    assert!(
        !sudo.is_disabled(),
        "gdm.disable must not disable non-GDM services"
    );
}

#[test]
fn test_global_disabled_flag_in_flag_dir_disables_everything() {
    let temp = tempfile::tempdir().unwrap();
    let config = config_with_flag_dir(temp.path());
    assert!(!config.is_disabled());
    std::fs::write(temp.path().join("disabled"), "").unwrap();
    assert!(config.is_disabled());
}

#[test]
fn test_per_service_disable_flag_in_flag_dir() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("sudo.disable"), "").unwrap();

    let mut sudo = config_with_flag_dir(temp.path());
    sudo.apply_pam_service(b"sudo");
    assert!(
        sudo.is_disabled(),
        "<flag_dir>/sudo.disable must disable sudo"
    );

    let mut login = config_with_flag_dir(temp.path());
    login.apply_pam_service(b"login");
    assert!(!login.is_disabled());
}

#[test]
fn test_per_service_flag_rejects_path_traversal_service_names() {
    let temp = tempfile::tempdir().unwrap();
    let flags = temp.path().join("flags");
    std::fs::create_dir(&flags).unwrap();
    // A flag outside flag_dir must never be reachable through a crafted service name.
    std::fs::write(temp.path().join("escape.disable"), "").unwrap();

    for service in ["../escape", "a/../../escape", ".hidden", "/abs"] {
        let mut config = config_with_flag_dir(&flags);
        config.apply_pam_service(service.as_bytes());
        assert!(
            !config.is_disabled(),
            "service name {service:?} must not resolve a flag outside flag_dir"
        );
    }
}

// ---------------------------------------------------------------------------
// PAM-02 (GitHub #559): the disable-flag probe must fail CLOSED (treat the
// flag as present, disabling face) on every stat error other than NotFound,
// not just on an exact existing/absent entry. Real filesystem fixtures only
// (no mocking of `flag_present`'s result), per the batch 9 testing note.
// ---------------------------------------------------------------------------

#[test]
fn test_flag_present_false_on_absent_path() {
    let temp = tempfile::tempdir().unwrap();
    assert!(!flag_present(&temp.path().join("nothing-here")));
}

#[test]
fn test_flag_present_true_on_existing_file() {
    let temp = tempfile::tempdir().unwrap();
    let flag = temp.path().join("disabled");
    std::fs::write(&flag, "").unwrap();
    assert!(flag_present(&flag));
}

#[test]
fn test_flag_present_true_on_dangling_symlink() {
    let temp = tempfile::tempdir().unwrap();
    let flag = temp.path().join("disabled");
    std::os::unix::fs::symlink(temp.path().join("never-exists"), &flag).unwrap();
    assert!(
        flag_present(&flag),
        "a dangling symlink must fail closed (counted as present)"
    );
}

#[test]
fn test_flag_present_true_on_symlink_loop() {
    let temp = tempfile::tempdir().unwrap();
    let a = temp.path().join("a");
    let b = temp.path().join("b");
    std::os::unix::fs::symlink(&b, &a).unwrap();
    std::os::unix::fs::symlink(&a, &b).unwrap();
    assert!(
        flag_present(&a),
        "a symlink loop (ELOOP) must fail closed (counted as present)"
    );
}

#[test]
fn test_flag_present_true_when_parent_is_a_regular_file() {
    let temp = tempfile::tempdir().unwrap();
    let not_a_dir = temp.path().join("not-a-dir");
    std::fs::write(&not_a_dir, "").unwrap();
    let flag = not_a_dir.join("disabled");
    assert!(
        flag_present(&flag),
        "ENOTDIR under a flag path must fail closed (counted as present)"
    );
}

#[test]
fn test_flag_present_true_on_symlink_to_directory() {
    let temp = tempfile::tempdir().unwrap();
    let real_dir = temp.path().join("real");
    std::fs::create_dir(&real_dir).unwrap();
    let link = temp.path().join("disabled");
    std::os::unix::fs::symlink(&real_dir, &link).unwrap();
    assert!(
        flag_present(&link),
        "a symlink to a directory counts as present (symlink_metadata never follows it)"
    );
}

#[test]
fn test_flag_present_true_on_permission_denied_parent() {
    if running_as_root() {
        eprintln!("skipping: EACCES cannot be produced while running as root");
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let locked_dir = temp.path().join("locked");
    std::fs::create_dir(&locked_dir).unwrap();
    let flag = locked_dir.join("disabled");
    std::fs::set_permissions(&locked_dir, std::fs::Permissions::from_mode(0o000)).unwrap();
    let result = std::panic::catch_unwind(|| flag_present(&flag));
    // Always restore permissions before asserting, so a failing assertion never leaves an
    // unreadable temp directory behind for the harness to clean up.
    std::fs::set_permissions(&locked_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        result.unwrap(),
        "EACCES on the parent directory must fail closed (counted as present)"
    );
}

#[test]
fn test_flag_present_reevaluates_every_call_toctou() {
    let temp = tempfile::tempdir().unwrap();
    let flag = temp.path().join("disabled");
    assert!(!flag_present(&flag), "absent before creation");
    std::fs::write(&flag, "").unwrap();
    assert!(flag_present(&flag), "present immediately after creation");
    std::fs::remove_file(&flag).unwrap();
    assert!(
        !flag_present(&flag),
        "absent again after removal; no caching across calls"
    );
}

#[test]
fn test_is_disabled_fails_closed_on_dangling_symlink_flag() {
    let temp = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(
        temp.path().join("never-exists"),
        temp.path().join("disabled"),
    )
    .unwrap();
    let config = config_with_flag_dir(temp.path());
    assert!(
        config.is_disabled(),
        "a dangling 'disabled' symlink must disable face authentication"
    );
}

#[test]
fn test_is_disabled_fails_closed_on_undeterminable_flag_dir() {
    let temp = tempfile::tempdir().unwrap();
    let not_a_dir = temp.path().join("flags-is-a-file");
    std::fs::write(&not_a_dir, "").unwrap();
    let config = config_with_flag_dir(&not_a_dir);
    assert!(
        config.is_disabled(),
        "an ENOTDIR flag_dir must disable face authentication (fail closed)"
    );
}

// ---------------------------------------------------------------------------
// PAM-03 (GitHub #560): the per-service disable flag must also match the
// known PAM service aliases (`sudo-i`, `su-l`, `runuser-l`), not only the
// exact `PAM_SERVICE` string, so an operator writing `sudo.disable` also
// covers `sudo -i`.
// ---------------------------------------------------------------------------

#[test]
fn test_service_flag_names_includes_canonical_alias_target() {
    let names = service_flag_names("sudo-i");
    assert!(names.contains(&"sudo-i.disable".to_string()));
    assert!(
        names.contains(&"sudo.disable".to_string()),
        "sudo-i must also probe the canonical sudo.disable flag"
    );
}

#[test]
fn test_service_flag_names_no_duplicate_when_already_canonical() {
    let names = service_flag_names("sudo");
    let sudo_count = names.iter().filter(|n| *n == "sudo.disable").count();
    assert_eq!(sudo_count, 1, "sudo.disable must be probed exactly once");
}

#[test]
fn test_only_canonical_disable_flag_present_disables_the_alias_service() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("sudo.disable"), "").unwrap();

    let mut sudo_i = config_with_flag_dir(temp.path());
    sudo_i.apply_pam_service(b"sudo-i");
    assert!(
        sudo_i.is_disabled(),
        "only sudo.disable present must still disable the sudo-i alias (PAM-03)"
    );
}

#[test]
fn test_only_su_disable_flag_present_disables_su_l_alias() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("su.disable"), "").unwrap();

    let mut su_l = config_with_flag_dir(temp.path());
    su_l.apply_pam_service(b"su-l");
    assert!(
        su_l.is_disabled(),
        "only su.disable present must still disable the su-l alias (PAM-03)"
    );
}

#[test]
fn test_only_runuser_disable_flag_present_disables_runuser_l_alias() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("runuser.disable"), "").unwrap();

    let mut runuser_l = config_with_flag_dir(temp.path());
    runuser_l.apply_pam_service(b"runuser-l");
    assert!(
        runuser_l.is_disabled(),
        "only runuser.disable present must still disable the runuser-l alias (PAM-03)"
    );
}

#[test]
fn test_alias_disable_flag_does_not_leak_to_unrelated_service() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("sudo.disable"), "").unwrap();

    let mut login = config_with_flag_dir(temp.path());
    login.apply_pam_service(b"login");
    assert!(
        !login.is_disabled(),
        "sudo.disable must not disable an unrelated service"
    );

    // A service that merely ends in "-i" without being the exact alias is unaffected.
    let mut foo_i = config_with_flag_dir(temp.path());
    foo_i.apply_pam_service(b"foo-i");
    assert!(
        !foo_i.is_disabled(),
        "foo-i is not the sudo-i alias and must not be disabled by sudo.disable"
    );
}
