//! `soos-admin remote serve-check` (security review 2026-11-10, PWEB-01, GitHub #586, item 2;
//! matrix TSV1-TSV9, TSV11). Every test feeds a fixed `tailscale serve status --json` document or a stub
//! program written into a temporary directory: no test ever runs the real `tailscale`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use clap::Parser;
use soos_admin_cli::args::{Cli, Commands, RemoteAction};
use soos_admin_cli::programs::TAILSCALE_PROGRAM;
use soos_admin_cli::serve_check::{
    audit_serve_status, read_serve_status_with, serve_check_with, ServeAudit, ServeFinding,
    ServeStatusError, COMPANION_HTTPS_PORT, EXIT_SERVE_SHARED, EXIT_SERVE_UNKNOWN,
    MAX_REPORTED_PATH_CHARS, MAX_SERVE_ENTRIES, MAX_SERVE_STATUS_BYTES, SERVE_STATUS_TIMEOUT_MS,
};

const NODE: &str = "pc.example.ts.net";

/// Serializes writing a stub and spawning it: a stub written while another test of this
/// binary forks can be inherited open for writing by that child, and exec then fails with
/// `ETXTBSY`.
static SPAWN_LOCK: Mutex<()> = Mutex::new(());

fn dedicated() -> String {
    format!(
        r#"{{"TCP":{{"443":{{"HTTPS":true}}}},"Web":{{"{NODE}:443":{{"Handlers":{{"/":{{"Proxy":"unix:/run/user/1000/soos-remote/remote.sock"}}}}}}}},"AllowFunnel":{{"{NODE}:443":true}}}}"#
    )
}

fn shared(findings: &[ServeFinding]) -> ServeAudit {
    ServeAudit::Shared(findings.to_vec())
}

/// Writes an executable `/bin/sh` stub named `tailscale` into `dir`.
fn stub(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("tailscale");
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    path
}

/// TSV1: bounds and the absolute program path.
#[test]
fn test_tsv1_constants_and_absolute_program() {
    assert_eq!(COMPANION_HTTPS_PORT, 443);
    assert_eq!(MAX_SERVE_STATUS_BYTES, 262_144);
    assert_eq!(MAX_SERVE_ENTRIES, 256);
    assert_eq!(MAX_REPORTED_PATH_CHARS, 64);
    assert_eq!(SERVE_STATUS_TIMEOUT_MS, 5_000);
    assert_eq!(EXIT_SERVE_SHARED, 1);
    assert_eq!(EXIT_SERVE_UNKNOWN, 2);
    assert_eq!(TAILSCALE_PROGRAM, "/usr/bin/tailscale");
}

/// TSV2: the setup-generated deployment (only `/` on port 443, to a Unix socket) is dedicated;
/// an empty configuration publishes nothing.
#[test]
fn test_tsv2_dedicated_and_not_published() {
    assert_eq!(
        audit_serve_status(dedicated().as_bytes()),
        Ok(ServeAudit::Dedicated)
    );
    assert_eq!(audit_serve_status(b"{}"), Ok(ServeAudit::NotPublished));
    assert_eq!(audit_serve_status(b"{}\n"), Ok(ServeAudit::NotPublished));
}

/// TSV3: another path of port 443 (`--set-path`) is the same origin (variant A).
#[test]
fn test_tsv3_other_path_on_443_is_reported() {
    let json = format!(
        r#"{{"TCP":{{"443":{{"HTTPS":true}}}},"Web":{{"{NODE}:443":{{"Handlers":{{"/":{{"Proxy":"unix:/run/user/1000/soos-remote/remote.sock"}},"/dash":{{"Proxy":"http://127.0.0.1:3000"}}}}}}}}}}"#
    );
    assert_eq!(
        audit_serve_status(json.as_bytes()),
        Ok(shared(&[ServeFinding::OtherPath {
            path: "/dash".to_string()
        }]))
    );
}

/// TSV4: another HTTPS port (8443, 10000) shares the cookie jar (variant B), and so does any
/// other TCP port of the node name; a root handler that is not a Unix socket is reported.
#[test]
fn test_tsv4_other_ports_and_foreign_root_are_reported() {
    let json = format!(
        r#"{{"TCP":{{"443":{{"HTTPS":true}},"8443":{{"HTTPS":true}},"22":{{"TCPForward":"127.0.0.1:22"}}}},"Web":{{"{NODE}:443":{{"Handlers":{{"/":{{"Proxy":"http://127.0.0.1:3000"}}}}}},"{NODE}:8443":{{"Handlers":{{"/":{{"Proxy":"http://127.0.0.1:8080"}}}}}}}}}}"#
    );
    assert_eq!(
        audit_serve_status(json.as_bytes()),
        Ok(shared(&[
            ServeFinding::OtherPort { port: 22 },
            ServeFinding::OtherPort { port: 8443 },
            ServeFinding::RootNotUnixSocket,
        ]))
    );
    let web_only =
        format!(r#"{{"Web":{{"{NODE}:10000":{{"Handlers":{{"/":{{"Text":"hi"}}}}}}}}}}"#);
    assert_eq!(
        audit_serve_status(web_only.as_bytes()),
        Ok(shared(&[ServeFinding::OtherPort { port: 10000 }]))
    );
}

/// TSV5: foreground serve sessions count too; Tailscale Services (their own DNS name) do not.
#[test]
fn test_tsv5_foreground_counts_services_do_not() {
    let json = format!(
        r#"{{"TCP":{{"443":{{"HTTPS":true}}}},"Web":{{"{NODE}:443":{{"Handlers":{{"/":{{"Proxy":"unix:/s.sock"}}}}}}}},"Services":{{"svc:dash":{{"TCP":{{"8080":{{"HTTPS":true}}}},"Web":{{"dash.example.ts.net:8080":{{"Handlers":{{"/x":{{"Proxy":"http://127.0.0.1:1"}}}}}}}}}}}},"Foreground":{{"abc":{{"Web":{{"{NODE}:443":{{"Handlers":{{"/fg":{{"Path":"/srv"}}}}}}}}}}}}}}"#
    );
    assert_eq!(
        audit_serve_status(json.as_bytes()),
        Ok(shared(&[ServeFinding::OtherPath {
            path: "/fg".to_string()
        }]))
    );
}

/// TSV6: malformed, oversized or over-populated input fails closed (unknown, never dedicated).
#[test]
fn test_tsv6_malformed_and_oversized_input_fail_closed() {
    assert_eq!(audit_serve_status(b""), Err(ServeStatusError::Malformed));
    assert_eq!(audit_serve_status(b"[]"), Err(ServeStatusError::Malformed));
    assert_eq!(
        audit_serve_status(br#"{"TCP":{"https":{}}}"#),
        Err(ServeStatusError::Malformed)
    );
    assert_eq!(
        audit_serve_status(br#"{"Web":{"pc.example.ts.net":{"Handlers":{}}}}"#),
        Err(ServeStatusError::Malformed)
    );
    assert_eq!(
        audit_serve_status(br#"{"Web":{"pc.example.ts.net:70000":{"Handlers":{}}}}"#),
        Err(ServeStatusError::Malformed)
    );
    let big = vec![b' '; usize::try_from(MAX_SERVE_STATUS_BYTES).unwrap() + 1];
    assert_eq!(audit_serve_status(&big), Err(ServeStatusError::Oversized));
    let mut handlers = String::new();
    for i in 0..=MAX_SERVE_ENTRIES {
        if i > 0 {
            handlers.push(',');
        }
        handlers.push_str(&format!(r#""/p{i}":{{"Text":"x"}}"#));
    }
    let many = format!(r#"{{"Web":{{"{NODE}:443":{{"Handlers":{{{handlers}}}}}}}}}"#);
    assert_eq!(
        audit_serve_status(many.as_bytes()),
        Err(ServeStatusError::TooManyEntries)
    );
}

/// TSV7: a reported path is printable ASCII and bounded (no terminal escape reaches the output).
#[test]
fn test_tsv7_reported_paths_are_sanitized_and_bounded() {
    let long = "a".repeat(200);
    let json = format!(
        r#"{{"Web":{{"{NODE}:443":{{"Handlers":{{"/":{{"Proxy":"unix:/s.sock"}},"/\u001b[2J":{{"Text":"x"}},"/{long}":{{"Text":"x"}}}}}}}}}}"#
    );
    let Ok(ServeAudit::Shared(findings)) = audit_serve_status(json.as_bytes()) else {
        panic!("expected shared");
    };
    assert_eq!(findings.len(), 2);
    for finding in &findings {
        let ServeFinding::OtherPath { path } = finding else {
            panic!("expected a path finding");
        };
        assert!(path.chars().all(|c| c.is_ascii_graphic()), "{path:?}");
        assert!(
            path.chars().count() <= MAX_REPORTED_PATH_CHARS + 3,
            "{path:?}"
        );
    }
    assert!(findings.contains(&ServeFinding::OtherPath {
        path: "/?[2J".to_string()
    }));
}

/// TSV8: the bounded runner: stub output is audited; a failing, silent-hanging, oversized or
/// missing program is an error within the deadline, never a dedicated verdict.
#[test]
fn test_tsv8_bounded_runner_with_stub_programs() {
    let _guard = SPAWN_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = tempfile::tempdir().unwrap();
    let args_file = dir.path().join("args");
    let program = stub(
        dir.path(),
        &format!(
            "printf '%s ' \"$@\" > '{}'\ncat <<'EOF'\n{}\nEOF",
            args_file.display(),
            dedicated()
        ),
    );
    let bytes = read_serve_status_with(&program, Duration::from_secs(5)).unwrap();
    assert_eq!(audit_serve_status(&bytes), Ok(ServeAudit::Dedicated));
    assert_eq!(
        fs::read_to_string(&args_file).unwrap().trim_end(),
        "serve status --json"
    );
    let report = serve_check_with(&program, Duration::from_secs(5));
    assert_eq!(report.exit_code(), 0);

    let failing = stub(dir.path(), "echo '{}'\nexit 1");
    assert_eq!(
        read_serve_status_with(&failing, Duration::from_secs(5)),
        Err(ServeStatusError::Failed)
    );

    let hanging = stub(dir.path(), "exec sleep 30");
    let start = Instant::now();
    assert_eq!(
        read_serve_status_with(&hanging, Duration::from_millis(300)),
        Err(ServeStatusError::Timeout)
    );
    assert!(start.elapsed() < Duration::from_secs(5));

    let flood = stub(dir.path(), "head -c 400000 /dev/zero");
    assert_eq!(
        read_serve_status_with(&flood, Duration::from_secs(5)),
        Err(ServeStatusError::Oversized)
    );

    let missing = dir.path().join("absent").join("tailscale");
    assert_eq!(
        read_serve_status_with(&missing, Duration::from_secs(5)),
        Err(ServeStatusError::NotFound)
    );
    let report = serve_check_with(&missing, Duration::from_secs(5));
    assert_eq!(report.exit_code(), EXIT_SERVE_UNKNOWN);
}

/// TSV9: report rendering and exit codes, and the `remote serve-check` command line.
#[test]
fn test_tsv9_report_and_command_line() {
    let _guard = SPAWN_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = tempfile::tempdir().unwrap();
    let json = format!(
        r#"{{"Web":{{"{NODE}:443":{{"Handlers":{{"/":{{"Proxy":"unix:/s.sock"}},"/dash":{{"Text":"x"}}}}}},"{NODE}:8443":{{"Handlers":{{"/":{{"Text":"x"}}}}}}}}}}"#
    );
    let program = stub(dir.path(), &format!("cat <<'EOF'\n{json}\nEOF"));
    let report = serve_check_with(&program, Duration::from_secs(5));
    assert_eq!(report.exit_code(), EXIT_SERVE_SHARED);
    let table = report.format_table();
    assert!(table.contains("[WARN]"), "{table}");
    assert!(table.contains("port 8443"), "{table}");
    assert!(table.contains("path /dash"), "{table}");
    assert!(table.contains("Docs/REMOTE_COMPANION.md"), "{table}");
    let value: serde_json::Value = serde_json::from_str(&report.to_json()).unwrap();
    assert_eq!(value["verdict"], "shared");
    assert_eq!(value["findings"].as_array().unwrap().len(), 2);

    let ok = stub(dir.path(), &format!("cat <<'EOF'\n{}\nEOF", dedicated()));
    let report = serve_check_with(&ok, Duration::from_secs(5));
    assert_eq!(report.exit_code(), 0);
    assert!(report.format_table().contains("[OK]"));
    let value: serde_json::Value = serde_json::from_str(&report.to_json()).unwrap();
    assert_eq!(value["verdict"], "dedicated");

    let missing = serve_check_with(&dir.path().join("none"), Duration::from_secs(5));
    let value: serde_json::Value = serde_json::from_str(&missing.to_json()).unwrap();
    assert_eq!(value["verdict"], "unknown");
    assert!(missing.format_table().contains("[WARN]"));

    let cli = Cli::try_parse_from(["soos-admin", "remote", "serve-check"]).unwrap();
    let Commands::Remote(args) = cli.command else {
        panic!("expected the remote command");
    };
    assert_eq!(args.action, RemoteAction::ServeCheck);
}

/// TSV11: a `TCP` entry on port 443 that is not plain HTTPS (`tailscale serve --tcp 443`, a
/// TLS-terminated TCP forward) takes port 443 away from the companion's `Web` handler: it is
/// always a finding, alone or next to the companion handler, never `dedicated` or
/// `not_published`.
#[test]
fn test_tsv11_non_https_handler_on_443_is_shared() {
    let companion =
        format!(r#""Web":{{"{NODE}:443":{{"Handlers":{{"/":{{"Proxy":"unix:/s.sock"}}}}}}}}"#);
    let handlers = [
        r#"{"TCPForward":"127.0.0.1:8000"}"#.to_string(),
        format!(r#"{{"TCPForward":"127.0.0.1:8000","TerminateTLS":"{NODE}"}}"#),
        format!(r#"{{"TerminateTLS":"{NODE}"}}"#),
        r#"{"HTTPS":true,"TCPForward":"127.0.0.1:8000"}"#.to_string(),
        r#"{"HTTP":true}"#.to_string(),
    ];
    for handler in &handlers {
        let alone = format!(r#"{{"TCP":{{"443":{handler}}}}}"#);
        assert_eq!(
            audit_serve_status(alone.as_bytes()),
            Ok(shared(&[ServeFinding::NonHttpsOn443])),
            "{alone}"
        );
        let with_companion = format!(r#"{{"TCP":{{"443":{handler}}},{companion}}}"#);
        assert_eq!(
            audit_serve_status(with_companion.as_bytes()),
            Ok(shared(&[ServeFinding::NonHttpsOn443])),
            "{with_companion}"
        );
        let foreground = format!(r#"{{"Foreground":{{"abc":{{"TCP":{{"443":{handler}}}}}}}}}"#);
        assert_eq!(
            audit_serve_status(foreground.as_bytes()),
            Ok(shared(&[ServeFinding::NonHttpsOn443])),
            "{foreground}"
        );
    }
    let report = soos_admin_cli::serve_check::ServeCheckReport {
        outcome: audit_serve_status(
            format!(r#"{{"TCP":{{"443":{{"TCPForward":"127.0.0.1:8000"}}}},{companion}}}"#)
                .as_bytes(),
        ),
    };
    assert_eq!(report.exit_code(), EXIT_SERVE_SHARED);
    assert!(
        report.format_table().contains("port 443"),
        "{}",
        report.format_table()
    );
    let value: serde_json::Value = serde_json::from_str(&report.to_json()).unwrap();
    assert_eq!(value["verdict"], "shared");
    assert_eq!(value["findings"][0]["kind"], "non_https_on_443");
    // The plain HTTPS entry of the setup-generated deployment stays dedicated.
    assert_eq!(
        audit_serve_status(dedicated().as_bytes()),
        Ok(ServeAudit::Dedicated)
    );
}
