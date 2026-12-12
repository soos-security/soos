//! `soos-admin remote serve-check`: is the Tailscale node name dedicated to the companion?
//! (security review 2026-11-10, PWEB-01, GitHub #586, item 2; ADR 2026-12-12 "Read-Only
//! Dedicated Node Name Check for the Remote Companion").
//!
//! The browser-side defences of `soos-remote` assume that `https://<rp_id>` serves the companion
//! and nothing else: another path of port 443 (`tailscale serve --set-path`) is the same
//! origin, and another port of the same name (8443, 10000, any TCP forward) receives the
//! companion's host cookie (RFC 6265 section 8.5). This module reads
//! `tailscale serve status --json` and reports every handler other than `/` on port 443, every
//! other port, a `/` handler that is not a Unix socket, and a `TCP` entry on port 443 that is
//! not plain HTTPS (tailscaled routes the port to a `TCPForward` or `TerminateTLS` handler, not
//! to the companion's `Web` handler).
//!
//! The check is read-only and advisory: it never changes the Serve configuration, and a status
//! it cannot read or parse is `unknown` (exit [`EXIT_SERVE_UNKNOWN`]), never "dedicated".
//! `tailscale` is spawned by its absolute path ([`crate::programs::TAILSCALE_PROGRAM`]) with
//! a cleared environment, stdin and stderr null, its stdout bounded to
//! [`MAX_SERVE_STATUS_BYTES`] and its run bounded to [`SERVE_STATUS_TIMEOUT_MS`]; a child still
//! running at the deadline is killed and reaped. Tailscale Services (`Services`, each on its
//! own DNS name) are not the node name and are ignored; foreground serve sessions
//! (`Foreground`) are checked like the background configuration.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// The only port the companion is published on.
pub const COMPANION_HTTPS_PORT: u16 = 443;
/// Largest `tailscale serve status --json` output read (a larger one is `Oversized`).
pub const MAX_SERVE_STATUS_BYTES: u64 = 262_144;
/// Largest number of ports plus handlers examined (more is `TooManyEntries`).
pub const MAX_SERVE_ENTRIES: usize = 256;
/// A reported path is cut to this many characters (then `...` is appended).
pub const MAX_REPORTED_PATH_CHARS: usize = 64;
/// Deadline of the whole `tailscale serve status --json` run.
pub const SERVE_STATUS_TIMEOUT_MS: u64 = 5_000;
/// Exit code when the node name serves something besides the companion.
pub const EXIT_SERVE_SHARED: i32 = 1;
/// Exit code when the Serve status could not be read or parsed.
pub const EXIT_SERVE_UNKNOWN: i32 = 2;

/// Poll interval of the child while waiting for it to exit.
const POLL_INTERVAL_MS: u64 = 20;

/// One reason the node name is not dedicated to the companion.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ServeFinding {
    /// A port other than 443 is published on the node name (same cookie jar).
    OtherPort {
        /// The port.
        port: u16,
    },
    /// A handler other than `/` on port 443 (same origin); the path is sanitized and bounded.
    OtherPath {
        /// Printable-ASCII path, at most [`MAX_REPORTED_PATH_CHARS`] characters plus `...`.
        path: String,
    },
    /// The `/` handler of port 443 is not a Unix socket (not the companion).
    RootNotUnixSocket,
    /// The `TCP` entry of port 443 is not plain HTTPS (a `TCPForward`, `TerminateTLS` or HTTP
    /// handler, e.g. `tailscale serve --tcp 443`): tailscaled routes 443 to it, not to the
    /// companion's `Web` handler.
    #[serde(rename = "non_https_on_443")]
    NonHttpsOn443,
}

/// Verdict over a readable Serve configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServeAudit {
    /// Nothing is published on the node name.
    NotPublished,
    /// Only `/` on port 443, to a Unix socket: the setup-generated deployment.
    Dedicated,
    /// Something else is published; sorted, without duplicates.
    Shared(Vec<ServeFinding>),
}

/// Why the Serve status is unknown (every variant fails closed: never "dedicated").
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ServeStatusError {
    /// The `tailscale` program does not exist.
    #[error("tailscale not found")]
    NotFound,
    /// The program could not be started or waited for.
    #[error("tailscale could not be run")]
    Spawn,
    /// The program did not finish before the deadline (killed).
    #[error("tailscale serve status timed out")]
    Timeout,
    /// The program exited with a failure status.
    #[error("tailscale serve status failed")]
    Failed,
    /// The output exceeds `MAX_SERVE_STATUS_BYTES`.
    #[error("serve status too large")]
    Oversized,
    /// The output is not a Serve configuration.
    #[error("serve status malformed")]
    Malformed,
    /// More than `MAX_SERVE_ENTRIES` ports and handlers.
    #[error("serve status has too many entries")]
    TooManyEntries,
}

/// The part of Tailscale's `ipn.ServeConfig` the check reads (unknown fields ignored).
#[derive(Debug, Default, Deserialize)]
struct ServeConfig {
    #[serde(rename = "TCP", default)]
    tcp: BTreeMap<String, TcpPortHandler>,
    #[serde(rename = "Web", default)]
    web: BTreeMap<String, WebServerConfig>,
    #[serde(rename = "Foreground", default)]
    foreground: BTreeMap<String, ForegroundConfig>,
}

/// A foreground session's configuration (it never nests another `Foreground`).
#[derive(Debug, Default, Deserialize)]
struct ForegroundConfig {
    #[serde(rename = "TCP", default)]
    tcp: BTreeMap<String, TcpPortHandler>,
    #[serde(rename = "Web", default)]
    web: BTreeMap<String, WebServerConfig>,
}

/// The part of Tailscale's `ipn.TCPPortHandler` the check reads (unknown fields ignored).
#[derive(Debug, Default, Deserialize)]
struct TcpPortHandler {
    #[serde(rename = "HTTPS", default)]
    https: bool,
    #[serde(rename = "HTTP", default)]
    http: bool,
    #[serde(rename = "TCPForward", default)]
    tcp_forward: String,
    #[serde(rename = "TerminateTLS", default)]
    terminate_tls: String,
}

impl TcpPortHandler {
    /// Plain HTTPS served by the `Web` handlers: the only shape the companion uses on 443.
    fn is_plain_https(&self) -> bool {
        self.https && !self.http && self.tcp_forward.is_empty() && self.terminate_tls.is_empty()
    }
}

#[derive(Debug, Default, Deserialize)]
struct WebServerConfig {
    #[serde(rename = "Handlers", default)]
    handlers: BTreeMap<String, HttpHandler>,
}

#[derive(Debug, Default, Deserialize)]
struct HttpHandler {
    #[serde(rename = "Proxy", default)]
    proxy: Option<String>,
}

/// Printable ASCII only (anything else becomes `?`), cut to [`MAX_REPORTED_PATH_CHARS`].
fn sanitize_path(path: &str) -> String {
    let mut out: String = path
        .chars()
        .take(MAX_REPORTED_PATH_CHARS)
        .map(|c| if c.is_ascii_graphic() { c } else { '?' })
        .collect();
    if path.chars().nth(MAX_REPORTED_PATH_CHARS).is_some() {
        out.push_str("...");
    }
    out
}

fn parse_port(raw: &str) -> Result<u16, ServeStatusError> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ServeStatusError::Malformed);
    }
    raw.parse::<u16>().map_err(|_| ServeStatusError::Malformed)
}

/// Accumulates findings over one or more configurations, within [`MAX_SERVE_ENTRIES`].
#[derive(Default)]
struct Collector {
    entries: usize,
    findings: BTreeSet<ServeFinding>,
    companion_root: bool,
}

impl Collector {
    fn count(&mut self) -> Result<(), ServeStatusError> {
        self.entries = self.entries.saturating_add(1);
        if self.entries > MAX_SERVE_ENTRIES {
            return Err(ServeStatusError::TooManyEntries);
        }
        Ok(())
    }

    fn port(&mut self, port: u16) {
        if port != COMPANION_HTTPS_PORT {
            self.findings.insert(ServeFinding::OtherPort { port });
        }
    }

    fn add(
        &mut self,
        tcp: &BTreeMap<String, TcpPortHandler>,
        web: &BTreeMap<String, WebServerConfig>,
    ) -> Result<(), ServeStatusError> {
        for (raw, handler) in tcp {
            self.count()?;
            let port = parse_port(raw)?;
            self.port(port);
            // tailscaled routes the port to a TCP forward before any `Web` handler: anything but
            // plain HTTPS on 443 means the companion is not what answers there.
            if port == COMPANION_HTTPS_PORT && !handler.is_plain_https() {
                self.findings.insert(ServeFinding::NonHttpsOn443);
            }
        }
        for (host_port, server) in web {
            self.count()?;
            let (_, raw) = host_port
                .rsplit_once(':')
                .ok_or(ServeStatusError::Malformed)?;
            let port = parse_port(raw)?;
            self.port(port);
            for (path, handler) in &server.handlers {
                self.count()?;
                if port != COMPANION_HTTPS_PORT {
                    continue;
                }
                if path == "/" {
                    let unix = handler
                        .proxy
                        .as_deref()
                        .is_some_and(|proxy| proxy.starts_with("unix:/"));
                    if unix {
                        self.companion_root = true;
                    } else {
                        self.findings.insert(ServeFinding::RootNotUnixSocket);
                    }
                } else {
                    self.findings.insert(ServeFinding::OtherPath {
                        path: sanitize_path(path),
                    });
                }
            }
        }
        Ok(())
    }
}

/// Audits a `tailscale serve status --json` document.
///
/// # Errors
///
/// [`ServeStatusError::Oversized`], [`ServeStatusError::Malformed`] or
/// [`ServeStatusError::TooManyEntries`]; the caller reports them as `unknown`.
pub fn audit_serve_status(json: &[u8]) -> Result<ServeAudit, ServeStatusError> {
    let oversized = u64::try_from(json.len()).map_or(true, |len| len > MAX_SERVE_STATUS_BYTES);
    if oversized {
        return Err(ServeStatusError::Oversized);
    }
    // An object is required at the top level: serde also maps a JSON array onto a struct.
    let object: serde_json::Map<String, serde_json::Value> =
        serde_json::from_slice(json).map_err(|_| ServeStatusError::Malformed)?;
    let config: ServeConfig = serde_json::from_value(serde_json::Value::Object(object))
        .map_err(|_| ServeStatusError::Malformed)?;
    let mut collector = Collector::default();
    collector.add(&config.tcp, &config.web)?;
    for session in config.foreground.values() {
        collector.count()?;
        collector.add(&session.tcp, &session.web)?;
    }
    if !collector.findings.is_empty() {
        return Ok(ServeAudit::Shared(collector.findings.into_iter().collect()));
    }
    if collector.companion_root {
        Ok(ServeAudit::Dedicated)
    } else {
        Ok(ServeAudit::NotPublished)
    }
}

fn kill_and_reap(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Runs `<program> serve status --json` under `timeout` and returns its stdout.
///
/// Stdin and stderr are null and the environment is cleared. Stdout is drained on a helper
/// thread (at most `MAX_SERVE_STATUS_BYTES + 1` bytes) so a child filling the pipe never
/// blocks; the child is polled until `timeout`, then killed and reaped. A reader still running
/// at the deadline (a descendant keeps the pipe open) is detached.
///
/// # Errors
///
/// Every [`ServeStatusError`] except `Malformed` and `TooManyEntries`.
pub fn read_serve_status_with(
    program: &Path,
    timeout: Duration,
) -> Result<Vec<u8>, ServeStatusError> {
    // An unrepresentable deadline is treated as already expired (fail closed).
    let deadline = Instant::now().checked_add(timeout);
    let remaining = || {
        deadline.map_or(Duration::ZERO, |d| {
            d.saturating_duration_since(Instant::now())
        })
    };
    let mut child = Command::new(program)
        .args(["serve", "status", "--json"])
        .env_clear()
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                ServeStatusError::NotFound
            } else {
                ServeStatusError::Spawn
            }
        })?;
    let Some(stdout) = child.stdout.take() else {
        kill_and_reap(&mut child);
        return Err(ServeStatusError::Spawn);
    };
    let (sender, receiver) = mpsc::channel();
    let reader = thread::Builder::new()
        .name("soos-admin-tailscale".into())
        .spawn(move || {
            let mut bytes = Vec::new();
            let result = stdout
                .take(MAX_SERVE_STATUS_BYTES.saturating_add(1))
                .read_to_end(&mut bytes)
                .map(|_| bytes);
            // The receiver may be gone (deadline passed): nothing to report then.
            let _ = sender.send(result);
        });
    if reader.is_err() {
        kill_and_reap(&mut child);
        return Err(ServeStatusError::Spawn);
    }

    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(_) => {
                kill_and_reap(&mut child);
                return Err(ServeStatusError::Spawn);
            }
        }
        let left = remaining();
        if left.is_zero() {
            kill_and_reap(&mut child);
            return Err(ServeStatusError::Timeout);
        }
        thread::sleep(left.min(Duration::from_millis(POLL_INTERVAL_MS)));
    };

    let output = match receiver.recv_timeout(remaining()) {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(_)) => return Err(ServeStatusError::Spawn),
        Err(_) => return Err(ServeStatusError::Timeout),
    };
    let oversized = u64::try_from(output.len()).map_or(true, |len| len > MAX_SERVE_STATUS_BYTES);
    if oversized {
        return Err(ServeStatusError::Oversized);
    }
    if !status.success() {
        return Err(ServeStatusError::Failed);
    }
    Ok(output)
}

/// Result of `soos-admin remote serve-check`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServeCheckReport {
    /// The verdict, or why the status is unknown.
    pub outcome: Result<ServeAudit, ServeStatusError>,
}

/// JSON shape of the report.
#[derive(Serialize)]
struct ServeCheckJson<'a> {
    verdict: &'static str,
    findings: &'a [ServeFinding],
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

const DOC_POINTER: &str = "Docs/REMOTE_COMPANION.md section 8";

fn finding_line(finding: &ServeFinding) -> String {
    match finding {
        ServeFinding::OtherPort { port } => format!(
            "  - port {port} is published on this node name: browsers send it the companion's session cookie"
        ),
        ServeFinding::OtherPath { path } => format!(
            "  - path {path} on port 443 is the same origin as the companion"
        ),
        ServeFinding::RootNotUnixSocket => {
            "  - / on port 443 is not a Unix socket: it is not the companion".to_string()
        }
        ServeFinding::NonHttpsOn443 => {
            "  - port 443 has a TCP forward or non-HTTPS handler: it does not reach the companion".to_string()
        }
    }
}

impl ServeCheckReport {
    /// Process exit code: 0 dedicated or nothing published, [`EXIT_SERVE_SHARED`],
    /// [`EXIT_SERVE_UNKNOWN`].
    #[must_use]
    pub fn exit_code(&self) -> i32 {
        match &self.outcome {
            Ok(ServeAudit::Dedicated | ServeAudit::NotPublished) => 0,
            Ok(ServeAudit::Shared(_)) => EXIT_SERVE_SHARED,
            Err(_) => EXIT_SERVE_UNKNOWN,
        }
    }

    /// Human-readable report.
    #[must_use]
    pub fn format_table(&self) -> String {
        match &self.outcome {
            Ok(ServeAudit::Dedicated) => {
                "[OK] This Tailscale node name serves only the companion (/ on port 443 to a Unix socket).\n"
                    .to_string()
            }
            Ok(ServeAudit::NotPublished) => {
                "[OK] Nothing is published by tailscale serve or funnel on this node.\n".to_string()
            }
            Ok(ServeAudit::Shared(findings)) => {
                let mut out = String::from(
                    "[WARN] This Tailscale node name serves more than the companion:\n",
                );
                for finding in findings {
                    out.push_str(&finding_line(finding));
                    out.push('\n');
                }
                out.push_str(&format!(
                    "  Content on another path or port of the companion's node name shares its origin or its cookies: move it to another node ({DOC_POINTER}).\n"
                ));
                out
            }
            Err(error) => format!(
                "[WARN] Could not check the Tailscale serve configuration ({error}): run tailscale serve status and make sure the node name serves only the companion ({DOC_POINTER}).\n"
            ),
        }
    }

    /// Machine-readable report (`verdict`: `dedicated`, `not_published`, `shared`, `unknown`).
    #[must_use]
    pub fn to_json(&self) -> String {
        let (verdict, findings, error): (&'static str, &[ServeFinding], Option<String>) =
            match &self.outcome {
                Ok(ServeAudit::Dedicated) => ("dedicated", &[], None),
                Ok(ServeAudit::NotPublished) => ("not_published", &[], None),
                Ok(ServeAudit::Shared(findings)) => ("shared", findings.as_slice(), None),
                Err(error) => ("unknown", &[], Some(error.to_string())),
            };
        serde_json::to_string(&ServeCheckJson {
            verdict,
            findings,
            error,
        })
        .unwrap_or_else(|_| r#"{"verdict":"unknown","findings":[]}"#.to_string())
    }
}

/// Reads the Serve status through `program` and audits it.
#[must_use]
pub fn serve_check_with(program: &Path, timeout: Duration) -> ServeCheckReport {
    let outcome =
        read_serve_status_with(program, timeout).and_then(|bytes| audit_serve_status(&bytes));
    ServeCheckReport { outcome }
}

/// Production entry point: [`crate::programs::TAILSCALE_PROGRAM`] under
/// [`SERVE_STATUS_TIMEOUT_MS`].
#[must_use]
pub fn serve_check() -> ServeCheckReport {
    serve_check_with(
        Path::new(crate::programs::TAILSCALE_PROGRAM),
        Duration::from_millis(SERVE_STATUS_TIMEOUT_MS),
    )
}
