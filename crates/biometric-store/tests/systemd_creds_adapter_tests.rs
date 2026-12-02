//! The production `systemd-creds` adapter (GitHub #501, batch 17 part B; spec
//! AI/architect_spec_key_sealing.md §2; rows KSL9-KSL11), tested without a TPM: argv, version
//! gate, bounded subprocess runner, and a stand-in program that records the protocol.
//!
//! Every test spawns processes and some write executable scripts; they hold `SPAWN` for their
//! whole body so a script is never executed while another test's fork still holds it open
//! (`ETXTBSY`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use soos_biometric_store::{
    parse_systemd_version, run_bounded, BiometricStoreError, CredentialSealer, SystemdCreds,
    MAX_COMMAND_OUTPUT_BYTES, MIN_SYSTEMD_CREDS_VERSION, SEAL_COMMAND_TIMEOUT,
    SYSTEMD_ANALYZE_PATHS, SYSTEMD_CREDS_PATHS,
};
use tempfile::TempDir;

static SPAWN: Mutex<()> = Mutex::new(());

fn spawn_guard() -> std::sync::MutexGuard<'static, ()> {
    SPAWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn script(dir: &Path, body: &str) -> PathBuf {
    named_script(dir, "systemd-creds", body)
}

fn named_script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o755)
        .open(&path)
        .unwrap();
    file.write_all(format!("#!/bin/sh\n{body}\n").as_bytes())
        .unwrap();
    file.sync_all().unwrap();
    drop(file);
    path
}

#[test]
fn test_ksl9_argv_paths_and_version_gate() {
    assert_eq!(
        SYSTEMD_CREDS_PATHS,
        ["/usr/bin/systemd-creds", "/bin/systemd-creds"],
        "absolute paths only, never a PATH lookup"
    );
    assert_eq!(MIN_SYSTEMD_CREDS_VERSION, 250);
    assert!(SEAL_COMMAND_TIMEOUT <= Duration::from_secs(10));
    assert_eq!(
        SystemdCreds::encrypt_args("soos-master.key"),
        vec![
            "encrypt",
            "--with-key=host+tpm2",
            "--tpm2-pcrs=",
            "--name=soos-master.key",
            "-",
            "-"
        ],
        "host key plus TPM2, explicitly no PCR binding, stdin to stdout"
    );
    assert_eq!(
        SystemdCreds::decrypt_args("soos-evidence.key"),
        vec!["decrypt", "--name=soos-evidence.key", "-", "-"]
    );
    assert_eq!(
        parse_systemd_version(b"systemd 262 (262.2-1-arch)\n+PAM +AUDIT\n"),
        Some(262)
    );
    assert_eq!(parse_systemd_version(b"systemd 249\n"), Some(249));
    assert_eq!(parse_systemd_version(b"garbage"), None);
    assert_eq!(parse_systemd_version(b""), None);
}

#[test]
fn test_ksl10_runner_is_bounded_in_time_and_output() {
    let _guard = spawn_guard();
    let cat = Path::new("/bin/cat");
    let out = run_bounded(
        cat,
        &[],
        b"hello",
        Duration::from_secs(5),
        MAX_COMMAND_OUTPUT_BYTES,
    )
    .unwrap();
    assert!(out.success);
    assert_eq!(&**out.stdout, b"hello");

    let started = Instant::now();
    let err = run_bounded(
        Path::new("/bin/sleep"),
        &["30".to_string()],
        b"",
        Duration::from_millis(300),
        16,
    )
    .unwrap_err();
    assert!(
        matches!(err, BiometricStoreError::CredentialCommand(_)),
        "{err:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "the child is killed at the deadline"
    );

    let big = vec![b'x'; 4096];
    let err = run_bounded(cat, &[], &big, Duration::from_secs(5), 1024).unwrap_err();
    assert!(
        matches!(err, BiometricStoreError::CredentialCommand(_)),
        "output over the bound is refused, not truncated ({err:?})"
    );

    let err = run_bounded(
        Path::new("relative/systemd-creds"),
        &[],
        b"",
        Duration::from_secs(1),
        16,
    )
    .unwrap_err();
    assert!(
        matches!(err, BiometricStoreError::CredentialCommand(_)),
        "absolute path only"
    );
}

#[test]
fn test_ksl11_adapter_refuses_old_systemd_missing_tpm2_or_a_signed_pcr_policy() {
    let _guard = spawn_guard();
    let missing = SystemdCreds::with_program(PathBuf::from("/nonexistent/systemd-creds"));
    assert!(matches!(
        missing.check_available(true),
        Err(BiometricStoreError::SealingUnavailable(_))
    ));

    let dir = TempDir::new().unwrap();
    let old = SystemdCreds::with_program(script(
        dir.path(),
        "case \"$1\" in --version) echo 'systemd 249 (249)';; has-tpm2) exit 0;; esac",
    ));
    assert!(matches!(
        old.check_available(false),
        Err(BiometricStoreError::SealingUnavailable(_))
    ));

    let dir = TempDir::new().unwrap();
    let no_tpm = SystemdCreds::with_program(script(
        dir.path(),
        "case \"$1\" in --version) echo 'systemd 255 (255)';; has-tpm2) echo partial; exit 1;; esac",
    ));
    assert!(matches!(
        no_tpm.check_available(true),
        Err(BiometricStoreError::SealingUnavailable(_))
    ));
    assert!(
        no_tpm.check_available(false).is_ok(),
        "unseal does not need has-tpm2"
    );

    let dir = TempDir::new().unwrap();
    let policy = dir.path().join("tpm2-pcr-public-key.pem");
    fs::write(&policy, b"-----BEGIN PUBLIC KEY-----").unwrap();
    let signed = SystemdCreds::with_program(script(
        dir.path(),
        "case \"$1\" in --version) echo 'systemd 255 (255)';; has-tpm2) exit 0;; esac",
    ))
    .with_signed_policy_key_paths(vec![policy]);
    assert!(
        matches!(
            signed.check_available(true),
            Err(BiometricStoreError::SealingUnavailable(_))
        ),
        "systemd-creds would bind to a signed PCR policy automatically (D1: no PCR binding)"
    );
}

#[test]
fn test_ksl11_adapter_round_trips_through_the_program() {
    let _guard = spawn_guard();
    let dir = TempDir::new().unwrap();
    // Stand-in: encrypt checks the argv and prefixes the input; decrypt checks the name and
    // strips the prefix; anything else fails.
    let creds = SystemdCreds::with_program(script(
        dir.path(),
        r#"case "$1" in
  --version) echo 'systemd 255 (255)';;
  has-tpm2) exit 0;;
  encrypt) [ "$2" = "--with-key=host+tpm2" ] && [ "$3" = "--tpm2-pcrs=" ] && [ "$4" = "--name=soos-master.key" ] || exit 9; printf 'SEALED:'; /bin/cat;;
  decrypt) [ "$2" = "--name=soos-master.key" ] || exit 8; /bin/dd bs=7 skip=1 2>/dev/null;;
  *) exit 7;;
esac"#,
    ))
    .with_signed_policy_key_paths(Vec::new());
    creds.check_available(true).unwrap();
    let key = [0x42u8; 32];
    let sealed = creds.seal("soos-master.key", &key).unwrap();
    assert!(sealed.starts_with(b"SEALED:"));
    let plain = creds.unseal("soos-master.key", &sealed).unwrap();
    assert_eq!(&**plain, &key);
    let err = creds.unseal("soos-evidence.key", &sealed).unwrap_err();
    match err {
        BiometricStoreError::CredentialCommand(text) => {
            assert!(
                !text.contains("SEALED"),
                "no child output in errors: {text}"
            );
        }
        other => panic!("unexpected {other:?}"),
    }
}

/// Owner decision Q4 (2026-12-02): `systemd-analyze has-tpm2` is preferred (the
/// `systemd-creds has-tpm2` verb is deprecated since systemd 257); `systemd-creds has-tpm2` is the
/// fallback when `systemd-analyze` is absent or does not succeed (an older `systemd-analyze`
/// has no such verb). Same hardening: absolute paths, argv `["has-tpm2"]` only.
#[test]
fn test_ksl11_has_tpm2_prefers_systemd_analyze_then_falls_back_to_systemd_creds() {
    let _guard = spawn_guard();
    assert_eq!(
        SYSTEMD_ANALYZE_PATHS,
        ["/usr/bin/systemd-analyze", "/bin/systemd-analyze"],
        "absolute paths only, never a PATH lookup"
    );
    let creds_body = |tpm2_exit: u8| {
        format!(
            "case \"$1\" in --version) echo 'systemd 257 (257)';; has-tpm2) [ $# -eq 1 ] || exit 9; exit {tpm2_exit};; esac"
        )
    };
    let analyze_body =
        |exit: u8| format!("[ \"$1\" = has-tpm2 ] && [ $# -eq 1 ] || exit 9; exit {exit}");
    let sealer = |dir: &Path, creds_exit: u8, analyze_exit: Option<u8>| {
        let creds =
            SystemdCreds::with_program(named_script(dir, "systemd-creds", &creds_body(creds_exit)))
                .with_signed_policy_key_paths(Vec::new());
        match analyze_exit {
            Some(exit) => creds.with_analyze_program(named_script(
                dir,
                "systemd-analyze",
                &analyze_body(exit),
            )),
            None => creds.with_analyze_program(dir.join("missing-systemd-analyze")),
        }
    };

    // Preferred: systemd-analyze reports full support, the deprecated verb is not needed.
    let dir = TempDir::new().unwrap();
    assert!(sealer(dir.path(), 1, Some(0)).check_available(true).is_ok());

    // Fallback: systemd-analyze without the verb (or failing), systemd-creds reports support.
    let dir = TempDir::new().unwrap();
    assert!(sealer(dir.path(), 0, Some(1)).check_available(true).is_ok());

    // Fallback: no systemd-analyze at all.
    let dir = TempDir::new().unwrap();
    assert!(sealer(dir.path(), 0, None).check_available(true).is_ok());

    // Neither reports full support: refused.
    let dir = TempDir::new().unwrap();
    assert!(matches!(
        sealer(dir.path(), 1, Some(1)).check_available(true),
        Err(BiometricStoreError::SealingUnavailable(_))
    ));
    let dir = TempDir::new().unwrap();
    assert!(matches!(
        sealer(dir.path(), 1, None).check_available(true),
        Err(BiometricStoreError::SealingUnavailable(_))
    ));

    // Unsealing never asks for TPM2 support.
    let dir = TempDir::new().unwrap();
    assert!(sealer(dir.path(), 1, Some(1))
        .check_available(false)
        .is_ok());
}

/// Review finding 1 (PR #667): the decrypted key is read straight into one buffer sized once to
/// the output bound, never into a stack probe buffer or a growing `Vec` whose freed smaller
/// allocations would keep unzeroized copies of the key.
#[test]
fn test_ksl10_runner_reads_into_one_preallocated_buffer() {
    let _guard = spawn_guard();
    let cat = Path::new("/bin/cat");
    let key = [0x42u8; 32];
    let out = run_bounded(cat, &[], &key, Duration::from_secs(5), 1024).unwrap();
    assert_eq!(&**out.stdout, &key);
    assert_eq!(
        out.stdout.capacity(),
        1025,
        "the buffer is allocated once at the bound plus one byte"
    );

    let full = vec![b'k'; 1024];
    let out = run_bounded(cat, &[], &full, Duration::from_secs(5), 1024).unwrap();
    assert_eq!(
        out.stdout.len(),
        1024,
        "an output of exactly the bound is accepted"
    );
    assert_eq!(
        out.stdout.capacity(),
        1025,
        "a full-size read never reallocates"
    );
}

/// Review finding 2 (PR #667): a grandchild that inherits the stdout pipe cannot hold the
/// runner past its deadline; the undrained output is an error.
#[test]
fn test_ksl10_runner_does_not_wait_for_a_grandchild_holding_the_output() {
    let _guard = spawn_guard();
    let dir = TempDir::new().unwrap();
    let program = script(dir.path(), "/bin/sleep 6 &\nexit 0");
    let started = Instant::now();
    let err = run_bounded(&program, &[], b"", Duration::from_millis(300), 16).unwrap_err();
    assert!(
        matches!(err, BiometricStoreError::CredentialCommand(_)),
        "{err:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "the output wait is bounded ({:?})",
        started.elapsed()
    );
}
