//! Contract tests of `soos-remote phone` (GitHub #735 PR 3; ADR 2026-12-11 "Android App as a
//! Trusted Web Activity Shell With a One-QR Install"; architect spec
//! `AI/architect_spec_android_twa.md` §3.1 and §3.5; matrix ATW6).
//!
//! The command prints one QR code of `https://<rp_id>/#enroll=<code>` (UTF-8 half blocks, the
//! light modules drawn, a quiet zone of `PHONE_QR_QUIET_ZONE` modules), the same URL as text and
//! a one-line instruction. The code is issued exactly like `soos-remote enroll-code` (one shared
//! `issue_code`: same generator, same `enroll-code` file, `0600`, `ENROLL_CODE_TTL_S` expiry).
//! Without `rp_id` it prints one line, writes no code and exits `EXIT_PHONE_NO_RP_ID` (2).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use qrcodegen::{QrCode, QrCodeEcc};
use soos_remote::auth::{RandomError, RandomSource};
use soos_remote::enroll::{issue_code, normalized_code_hash, read_code_file, EnrollCode};
use soos_remote::phone::{
    pairing_url, phone_lines, qr_lines, PhoneError, EXIT_PHONE_NO_RP_ID, PHONE_INSTRUCTION,
    PHONE_QR_QUIET_ZONE, PHONE_URL_FRAGMENT,
};
use soos_remote::{
    ENROLL_CODE_ALPHABET, ENROLL_CODE_FILE_NAME, ENROLL_CODE_LEN, ENROLL_CODE_TTL_S,
};

const RP_ID: &str = "pc.tail1234.ts.net";

/// Bytes `0xe0 + i`: only the low five bits select a symbol, so the code is "0123456789".
fn scripted_random() -> RandomSource {
    Arc::new(|buf: &mut [u8]| -> Result<(), RandomError> {
        for (i, b) in buf.iter_mut().enumerate() {
            *b = 0xe0u8.wrapping_add(i as u8);
        }
        Ok(())
    })
}

fn failing_random() -> RandomSource {
    Arc::new(|_: &mut [u8]| -> Result<(), RandomError> { Err(RandomError::Failed) })
}

fn scripted_code() -> EnrollCode {
    EnrollCode::generate(&scripted_random()).unwrap()
}

fn own_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn now_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// A private socket directory as `prepare_socket_dir` leaves it.
fn socket_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    dir
}

/// Mirrors the app.js `ENROLL_FRAGMENT_PATTERN` (`^#enroll=[0-9A-Za-z-]{1,16}$`).
fn web_app_accepts_fragment(fragment: &str) -> bool {
    let Some(code) = fragment.strip_prefix("#enroll=") else {
        return false;
    };
    (1..=16).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Decodes the half-block lines back into a light-module matrix (`true` = light). The last
/// line of an odd-height symbol carries only its top half.
fn decode_half_blocks(lines: &[String]) -> Vec<Vec<bool>> {
    let mut rows = Vec::new();
    for line in lines {
        let mut top = Vec::new();
        let mut bottom = Vec::new();
        for c in line.chars() {
            let (t, b) = match c {
                '\u{2588}' => (true, true),
                '\u{2580}' => (true, false),
                '\u{2584}' => (false, true),
                ' ' => (false, false),
                other => panic!("unexpected character {other:?} in the QR block"),
            };
            top.push(t);
            bottom.push(b);
        }
        rows.push(top);
        rows.push(bottom);
    }
    rows
}

/// Asserts that `lines` draw exactly `QrCode::encode_text(text, Medium)` with the quiet zone.
fn assert_lines_draw(lines: &[String], text: &str) {
    let qr = QrCode::encode_text(text, QrCodeEcc::Medium).unwrap();
    let size = usize::try_from(qr.size()).unwrap();
    let side = size + 2 * PHONE_QR_QUIET_ZONE;
    assert_eq!(
        lines.len(),
        side.div_ceil(2),
        "one line per two module rows"
    );
    let widths: Vec<usize> = lines.iter().map(|l| l.chars().count()).collect();
    assert!(
        widths.iter().all(|w| *w == side),
        "every QR line is {side} characters wide: {widths:?}"
    );
    let rows = decode_half_blocks(lines);
    for (y, row) in rows.iter().enumerate().take(side) {
        for (x, light) in row.iter().enumerate() {
            let inside = (PHONE_QR_QUIET_ZONE..PHONE_QR_QUIET_ZONE + size).contains(&x)
                && (PHONE_QR_QUIET_ZONE..PHONE_QR_QUIET_ZONE + size).contains(&y);
            let expected_light = if inside {
                let qx = i32::try_from(x - PHONE_QR_QUIET_ZONE).unwrap();
                let qy = i32::try_from(y - PHONE_QR_QUIET_ZONE).unwrap();
                !qr.get_module(qx, qy)
            } else {
                true
            };
            assert_eq!(*light, expected_light, "module ({x}, {y})");
        }
    }
    if side % 2 == 1 {
        let last = rows.last().unwrap();
        assert!(
            last.iter().all(|b| !b),
            "the missing bottom half of an odd symbol stays blank"
        );
    }
}

// ---------------------------------------------------------------------------------------
// Pure rendering
// ---------------------------------------------------------------------------------------

#[test]
fn test_atw6_constants() {
    assert_eq!(EXIT_PHONE_NO_RP_ID, 2);
    assert_eq!(PHONE_QR_QUIET_ZONE, 4);
    assert_eq!(PHONE_URL_FRAGMENT, "#enroll=");
    assert!(!PHONE_INSTRUCTION.contains('\n'), "one-line instruction");
    for needle in ["camera", "tailnet", "passkey", "\"Open in the soos app\""] {
        assert!(
            PHONE_INSTRUCTION.contains(needle),
            "instruction names {needle}: {PHONE_INSTRUCTION}"
        );
    }
    assert!(PHONE_INSTRUCTION.is_ascii());
}

#[test]
fn test_atw6_code_fits_the_web_app_fragment_pattern() {
    // The display form `XXXXX-XXXXX` must pass app.js `^#enroll=[0-9A-Za-z-]{1,16}$`.
    assert!(ENROLL_CODE_ALPHABET.iter().all(u8::is_ascii_alphanumeric));
    // The display adds one `-`: at most 16 characters.
    let shown_len = ENROLL_CODE_LEN.checked_add(1).unwrap();
    assert!(shown_len <= 16, "{shown_len}");
    let url = pairing_url(RP_ID, &scripted_code());
    let fragment = url.find('#').unwrap();
    assert!(
        web_app_accepts_fragment(&url[fragment..]),
        "{}",
        &url[fragment..]
    );
}

#[test]
fn test_atw6_pairing_url_shape_and_code_round_trip() {
    let code = scripted_code();
    let url = pairing_url(RP_ID, &code);
    assert_eq!(
        url.as_str(),
        "https://pc.tail1234.ts.net/#enroll=01234-56789"
    );
    // The code of the URL is the code whose hash is stored.
    let shown = url
        .strip_prefix("https://pc.tail1234.ts.net/#enroll=")
        .unwrap();
    assert_eq!(normalized_code_hash(shown), Some(code.hash()));
}

#[test]
fn test_atw6_qr_lines_draw_the_exact_symbol() {
    let text = "https://pc.tail1234.ts.net/#enroll=01234-56789";
    let lines = qr_lines(text).unwrap();
    assert_lines_draw(&lines, text);
    // Small enough for an 80-column terminal.
    assert!(lines[0].chars().count() <= 80);
}

#[test]
fn test_atw6_qr_lines_cover_the_longest_rp_id() {
    // A 253-byte host name still encodes and draws within a terminal of 120 columns.
    let label = "a".repeat(63);
    let host = format!("{label}.{label}.{label}.{}.ts.net", "b".repeat(54));
    assert_eq!(host.len(), 253);
    let text = format!("https://{host}/#enroll=01234-56789");
    let lines = qr_lines(&text).unwrap();
    assert_lines_draw(&lines, &text);
    assert!(lines[0].chars().count() <= 120);
}

#[test]
fn test_atw6_qr_lines_refuse_oversized_text() {
    assert_eq!(qr_lines(&"x".repeat(4096)), Err(PhoneError::Unencodable));
    assert_eq!(qr_lines(""), Err(PhoneError::Unencodable));
}

#[test]
fn test_atw6_phone_lines_layout() {
    let code = scripted_code();
    let lines = phone_lines(RP_ID, &code).unwrap();
    let url = "https://pc.tail1234.ts.net/#enroll=01234-56789";
    let qr = qr_lines(url).unwrap();
    assert_eq!(lines.len(), qr.len() + 3);
    assert_eq!(&lines[..qr.len()], qr.as_slice());
    assert_eq!(lines[qr.len()], "");
    assert_eq!(lines[qr.len() + 1], url);
    assert_eq!(lines[qr.len() + 2], PHONE_INSTRUCTION);
    // The code appears in the URL line only (the QR block draws it, the instruction does not).
    let with_code: Vec<&String> = lines.iter().filter(|l| l.contains("01234-56789")).collect();
    assert_eq!(with_code.len(), 1);
}

/// The desktop app reads the symbol out of this output (GitHub #920): its tests use this very text.
#[test]
fn test_atw6_the_desktop_app_reads_this_very_output() {
    let mut said = phone_lines(RP_ID, &scripted_code()).unwrap().join("\n");
    said.push('\n');
    assert_eq!(said, include_str!("../../../gui/tests/phone_code.txt"));
}

/// It also says how long the code lasts and when no phone can be added, with numbers of its own.
#[test]
fn test_atw6_the_desktop_app_has_the_same_bounds() {
    let app = include_str!("../../../gui-onboarding/src/phone_link.rs");
    let most = format!(
        "pub const MOST_PHONES: usize = {};",
        soos_remote::MAX_PASSKEYS
    );
    let life = format!("life: Duration::from_secs({ENROLL_CODE_TTL_S}),");
    assert!(app.contains(&most) && app.contains(&life));
}

// ---------------------------------------------------------------------------------------
// Shared code issuance (enroll-code and phone)
// ---------------------------------------------------------------------------------------

#[test]
fn test_atw6_issue_code_persists_like_enroll_code() {
    let dir = socket_dir();
    let code = issue_code(dir.path(), 1_000, &scripted_random()).unwrap();
    let path = dir.path().join(ENROLL_CODE_FILE_NAME);
    let meta = fs::symlink_metadata(&path).unwrap();
    assert!(meta.file_type().is_file());
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    let file = read_code_file(dir.path(), own_uid()).unwrap().unwrap();
    assert_eq!(file.expires_unix_s, 1_000 + ENROLL_CODE_TTL_S);
    assert_eq!(file.code_hash, code.hash());
    assert_eq!(normalized_code_hash(&code.display()), Some(code.hash()));
}

#[test]
fn test_atw6_issue_code_replaces_a_previous_code() {
    let dir = socket_dir();
    let first = issue_code(dir.path(), 1_000, &scripted_random()).unwrap();
    let second = issue_code(dir.path(), 2_000, &scripted_random()).unwrap();
    assert_eq!(first.hash(), second.hash());
    let file = read_code_file(dir.path(), own_uid()).unwrap().unwrap();
    assert_eq!(file.expires_unix_s, 2_000 + ENROLL_CODE_TTL_S);
}

#[test]
fn test_atw6_issue_code_failures_write_nothing() {
    let dir = socket_dir();
    assert!(issue_code(dir.path(), 1_000, &failing_random()).is_err());
    assert!(!dir.path().join(ENROLL_CODE_FILE_NAME).exists());
    let missing = dir.path().join("absent");
    assert!(issue_code(&missing, 1_000, &scripted_random()).is_err());
    assert!(!missing.exists());
}

#[test]
fn test_atw6_issue_code_saturates_the_expiry() {
    let dir = socket_dir();
    issue_code(dir.path(), u64::MAX, &scripted_random()).unwrap();
    let file = read_code_file(dir.path(), own_uid()).unwrap().unwrap();
    assert_eq!(file.expires_unix_s, u64::MAX);
}

#[test]
fn test_atw6_main_uses_the_shared_issuance_for_both_commands() {
    let main =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/main.rs")).unwrap();
    assert_eq!(
        main.matches("issue_code(").count(),
        2,
        "enroll-code and phone both call issue_code, once each"
    );
    assert!(
        !main.contains("EnrollCode::generate") && !main.contains("write_code_file"),
        "no second generator or file path in main.rs"
    );
}

// ---------------------------------------------------------------------------------------
// The binary
// ---------------------------------------------------------------------------------------

/// A private configuration directory with `remote.toml` (`socket_path` inside it).
struct Fixture {
    dir: tempfile::TempDir,
    config: PathBuf,
    socket_dir: PathBuf,
}

fn fixture(rp_id: Option<&str>) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let socket_dir = dir.path().join("sock");
    let mut text = format!(
        "allowed_logins = [\"owner@example.com\"]\nsocket_path = \"{}\"\n",
        socket_dir.join("remote.sock").display()
    );
    if let Some(rp_id) = rp_id {
        text.push_str(&format!("rp_id = \"{rp_id}\"\n"));
    }
    let config = dir.path().join("remote.toml");
    fs::write(&config, text).unwrap();
    fs::set_permissions(&config, fs::Permissions::from_mode(0o600)).unwrap();
    Fixture {
        dir,
        config,
        socket_dir,
    }
}

fn run_phone(fixture: &Fixture) -> Output {
    Command::new(env!("CARGO_BIN_EXE_soos-remote"))
        .arg("--config")
        .arg(&fixture.config)
        .arg("phone")
        .env_clear()
        .env("HOME", fixture.dir.path())
        .env("XDG_RUNTIME_DIR", fixture.dir.path())
        .output()
        .unwrap()
}

/// The binary refuses root (EXIT_CONFIG): these process tests run as an ordinary user only.
fn is_root() -> bool {
    nix::unistd::geteuid().is_root()
}

#[test]
fn test_atw6_phone_without_rp_id_exits_2_with_one_line_and_writes_nothing() {
    if is_root() {
        return;
    }
    let fixture = fixture(None);
    let output = run_phone(&fixture);
    assert_eq!(output.status.code(), Some(i32::from(EXIT_PHONE_NO_RP_ID)));
    assert!(output.stdout.is_empty(), "nothing on stdout");
    let stderr = String::from_utf8(output.stderr).unwrap();
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 1, "exactly one line: {stderr:?}");
    assert!(lines[0].contains("rp_id"), "{stderr:?}");
    assert!(!fixture.socket_dir.join(ENROLL_CODE_FILE_NAME).exists());
}

#[test]
fn test_atw6_phone_prints_the_qr_url_and_instruction_and_persists_the_code() {
    if is_root() {
        return;
    }
    let fixture = fixture(Some(RP_ID));
    let before = now_s();
    let output = run_phone(&fixture);
    let after = now_s();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<String> = stdout.lines().map(str::to_string).collect();
    assert!(lines.len() > 4, "{stdout}");
    let n = lines.len();
    assert_eq!(lines[n - 1], PHONE_INSTRUCTION);
    let url = lines[n - 2].clone();
    assert_eq!(lines[n - 3], "");
    let prefix = format!("https://{RP_ID}/#enroll=");
    let shown = url.strip_prefix(&prefix).expect("URL line shape");
    assert!(web_app_accepts_fragment(&url[url.find('#').unwrap()..]));
    // The QR block draws exactly that URL.
    assert_lines_draw(&lines[..n - 3], &url);
    // The code is persisted exactly like enroll-code: same file, 0600, TTL expiry.
    let path = fixture.socket_dir.join(ENROLL_CODE_FILE_NAME);
    let meta = fs::symlink_metadata(&path).unwrap();
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    let dir_meta = fs::symlink_metadata(&fixture.socket_dir).unwrap();
    assert_eq!(dir_meta.permissions().mode() & 0o777, 0o700);
    let file = read_code_file(&fixture.socket_dir, own_uid())
        .unwrap()
        .unwrap();
    assert_eq!(normalized_code_hash(shown), Some(file.code_hash));
    assert!((before + ENROLL_CODE_TTL_S..=after + ENROLL_CODE_TTL_S).contains(&file.expires_unix_s));
    // The code is never logged: stderr does not carry it.
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(!stderr.contains(shown), "{stderr}");
}

#[test]
fn test_atw6_each_phone_run_issues_a_fresh_code() {
    if is_root() {
        return;
    }
    let fixture = fixture(Some(RP_ID));
    let first = run_phone(&fixture);
    let first_hash = read_code_file(&fixture.socket_dir, own_uid())
        .unwrap()
        .unwrap()
        .code_hash;
    let second = run_phone(&fixture);
    let second_hash = read_code_file(&fixture.socket_dir, own_uid())
        .unwrap()
        .unwrap()
        .code_hash;
    assert_eq!(first.status.code(), Some(0));
    assert_eq!(second.status.code(), Some(0));
    assert_ne!(
        first_hash, second_hash,
        "a fresh code replaces the previous one"
    );
    assert_ne!(first.stdout, second.stdout);
}

// ---------------------------------------------------------------------------------------
// The paths the binary acted on (GitHub #533, G204-01; ADR 2026-12-11 "Remote Companion
// Configuration Path Pinned in the User Unit"; matrix CPP6-CPP7). These process tests share the
// fixture above: one test binary for the CLI of soos-remote.
// ---------------------------------------------------------------------------------------

fn run_cli(fixture: &Fixture, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_soos-remote"))
        .arg("--config")
        .arg(&fixture.config)
        .args(args)
        .env_clear()
        .env("HOME", fixture.dir.path())
        .env("XDG_RUNTIME_DIR", fixture.dir.path())
        .output()
        .unwrap()
}

fn store_path(fixture: &Fixture) -> PathBuf {
    fixture.dir.path().join(soos_remote::CREDENTIALS_FILE_NAME)
}

/// CPP6: without a passkey store `passkeys list` names the configuration and the store path it
/// looked at and says the store was not found, never "No passkey registered."; it still exits 0
/// (setup validates a fresh configuration with it).
#[test]
fn test_cpp6_passkeys_list_names_a_missing_store() {
    if is_root() {
        return;
    }
    let fixture = fixture(Some(RP_ID));
    let output = run_cli(&fixture, &["passkeys", "list"]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8(output.stdout).unwrap();
    let config_line = format!("Configuration: {}", fixture.config.display());
    let missing_line = format!(
        "Passkey store not found at {}.",
        store_path(&fixture).display()
    );
    assert!(stdout.lines().any(|l| l == config_line), "{stdout:?}");
    assert!(stdout.lines().any(|l| l == missing_line), "{stdout:?}");
    assert!(!stdout.contains("No passkey registered."), "{stdout:?}");
}

/// CPP6: with an existing store `passkeys list` names the store it read, then lists it (here an
/// empty store: "No passkey registered.").
#[test]
fn test_cpp6_passkeys_list_names_an_existing_store() {
    if is_root() {
        return;
    }
    let fixture = fixture(Some(RP_ID));
    let mut store = soos_remote::credentials::CredentialStore::new(store_path(&fixture), own_uid());
    store
        .update(&scripted_random(), |_| {
            Ok((
                soos_remote::credentials::PasskeyFile {
                    user_handle: [7u8; soos_remote::USER_HANDLE_BYTES],
                    passkeys: Vec::new(),
                },
                (),
            ))
        })
        .unwrap();
    let output = run_cli(&fixture, &["passkeys", "list"]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines,
        vec![
            format!("Configuration: {}", fixture.config.display()).as_str(),
            format!("Passkey store: {}", store_path(&fixture).display()).as_str(),
            "No passkey registered.",
        ],
        "{stdout:?}"
    );
}

/// CPP7: the service logs, at start-up and before anything else it does, the configuration it
/// loaded and the passkey store it uses (one `info` line), so `journalctl --user -u soos-remote`
/// shows which file is in effect.
#[test]
fn test_cpp7_service_logs_the_loaded_paths_at_start_up() {
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;
    use std::sync::mpsc;
    use std::time::Duration;

    if is_root() {
        return;
    }
    let fixture = fixture(Some(RP_ID));
    fs::create_dir_all(&fixture.socket_dir).unwrap();
    fs::set_permissions(&fixture.socket_dir, fs::Permissions::from_mode(0o700)).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_soos-remote"))
        .arg("--config")
        .arg(&fixture.config)
        .env_clear()
        .env("HOME", fixture.dir.path())
        .env("XDG_RUNTIME_DIR", fixture.dir.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stderr = child.stderr.take().unwrap();
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let wanted_config = fixture.config.display().to_string();
    let wanted_store = store_path(&fixture).display().to_string();
    let mut seen = Vec::new();
    let mut found = false;
    while let Ok(line) = rx.recv_timeout(Duration::from_secs(60)) {
        if line.contains("configuration loaded")
            && line.contains(&wanted_config)
            && line.contains(&wanted_store)
        {
            found = true;
            break;
        }
        seen.push(line);
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = reader.join();
    assert!(found, "no start-up line with both paths in {seen:?}");
}

// ---------------------------------------------------------------------------------------
// `soos-remote sessions revoke-all` (GitHub #749; ADR 2026-12-12 "Local Revocation of Every
// `soos-remote` Web Session"; matrix RSR5). Same process fixture: one test binary for the CLI.
// ---------------------------------------------------------------------------------------

/// The two lines `sessions revoke-all` prints.
const REVOKE_ALL_LINES: [&str; 2] = [
    "Every Funnel web session ends at its next request; the registered passkeys are kept.",
    "Sign in again on the phone with your passkey.",
];

/// RSR5: `sessions revoke-all` works without `rp_id`, prepares the `0700` socket directory,
/// writes the `0600` request file there, prints exactly two fixed lines, touches no passkey
/// store, and can be run again; a missing action is a command-line error (`EXIT_CONFIG`) that
/// writes nothing.
#[test]
fn test_rsr_sessions_revoke_all_writes_the_local_request() {
    use soos_remote::SESSIONS_REVOKE_FILE_NAME;
    use std::os::unix::fs::MetadataExt;

    if is_root() {
        return;
    }
    let fixture = fixture(None);
    let request = fixture.socket_dir.join(SESSIONS_REVOKE_FILE_NAME);

    let usage = run_cli(&fixture, &["sessions"]);
    assert_eq!(
        usage.status.code(),
        Some(i32::from(soos_remote::EXIT_CONFIG)),
        "a command-line error is a configuration-class failure"
    );
    assert!(!request.exists());

    for _ in 0..2 {
        let output = run_cli(&fixture, &["sessions", "revoke-all"]);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        let lines: Vec<&str> = stdout.lines().collect();
        assert_eq!(lines, REVOKE_ALL_LINES.to_vec());
        let meta = fs::symlink_metadata(&request).unwrap();
        assert!(meta.file_type().is_file());
        assert_eq!(meta.mode() & 0o777, 0o600);
        assert_eq!(
            fs::read_to_string(&request).unwrap(),
            "soos-remote-sessions-revoke-v1\n"
        );
        let dir_mode = fs::metadata(&fixture.socket_dir)
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(dir_mode & 0o777, 0o700);
        assert!(
            !store_path(&fixture).exists(),
            "no passkey store is created"
        );
    }
}

/// DBA8 (GitHub #354): `passkeys list` names each credential's kind (`passkey-synced` for a
/// backup-eligible passkey, `passkey-device-bound` otherwise) and never prints a credential id
/// or a public key.
#[test]
fn test_dba8_passkeys_list_shows_each_credential_kind() {
    use crate::common::passkey::{b64url, store_json, Authenticator, StoredPasskey};
    if is_root() {
        return;
    }
    let fixture = fixture(Some(RP_ID));
    let synced = Authenticator::owner();
    let device = Authenticator::device(0x23, b"security-key-credential-id-00001");
    let path = store_path(&fixture);
    fs::write(
        &path,
        store_json(
            &[7u8; soos_remote::USER_HANDLE_BYTES],
            &[StoredPasskey::of(&synced), StoredPasskey::of(&device)],
        ),
    )
    .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let output = run_cli(&fixture, &["passkeys", "list"]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 4, "{stdout:?}");
    assert!(
        lines[2]
            .starts_with("1  kind=passkey-synced  created_unix_s=1700000000  synced  fingerprint="),
        "{stdout:?}"
    );
    assert!(
        lines[3].starts_with(
            "2  kind=passkey-device-bound  created_unix_s=1700000000  device-bound  fingerprint="
        ),
        "{stdout:?}"
    );
    for auth in [&synced, &device] {
        assert!(!stdout.contains(&b64url(&auth.credential_id)), "{stdout:?}");
        assert!(!stdout.contains(&b64url(&auth.public_key())), "{stdout:?}");
    }
}

// ---------------------------------------------------------------------------------------
// `soos-remote check-config` (GitHub #920.6, matrix DUI141): the desktop app asks it before a new
// file takes the place of the old one.
// ---------------------------------------------------------------------------------------

/// Every entry below `dir`, with its bytes.
fn tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path.clone());
                found.push((path, Vec::new()));
            } else {
                let bytes = fs::read(&path).unwrap();
                found.push((path, bytes));
            }
        }
    }
    found.sort();
    found
}

/// DUI141: an accepted file gives exactly one fixed line and exit 0, and nothing is written,
/// not even the passkey store, the lock file or the socket.
#[test]
fn test_dui141_check_config_accepts_with_one_line_and_touches_nothing() {
    if is_root() {
        return;
    }
    let fixture = fixture(Some(RP_ID));
    let before = tree(fixture.dir.path());
    let output = run_cli(&fixture, &["check-config"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, b"soos-remote-config: accepted\n");
    assert_eq!(soos_remote::CONFIG_ACCEPTED, "soos-remote-config: accepted");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(tree(fixture.dir.path()), before);
}

/// DUI141: what the service refuses at its start is refused, with exit 78 and one fixed line that
/// says no value of the file: a key without what it needs, an unknown key, a file that others can read.
#[test]
fn test_dui141_check_config_refuses_what_the_service_refuses() {
    if is_root() {
        return;
    }
    for added in [
        "push_notifications = true\n",
        "camera_view_funnel = true\n",
        "no_such_key = true\n",
        "ring = \"yes\"\n",
        "[android]\nno_such_key = true\n",
    ] {
        let fixture = fixture(Some(RP_ID));
        let text = fs::read_to_string(&fixture.config).unwrap();
        fs::write(&fixture.config, format!("{text}{added}")).unwrap();
        let output = run_cli(&fixture, &["check-config"]);
        assert_eq!(output.status.code(), Some(78), "{added}");
        assert_eq!(output.stdout, b"soos-remote-config: refused\n", "{added}");
        // The service itself says nothing on stdout.
        assert!(run_cli(&fixture, &[]).stdout.is_empty(), "{added}");
    }
    let fixture = fixture(Some(RP_ID));
    fs::set_permissions(&fixture.config, fs::Permissions::from_mode(0o622)).unwrap();
    let output = run_cli(&fixture, &["check-config"]);
    assert_eq!(output.status.code(), Some(78));
    assert_eq!(output.stdout, b"soos-remote-config: refused\n");
}
