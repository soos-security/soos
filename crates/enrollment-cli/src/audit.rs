//! Value-free audit record of every biometric template write (GitHub #500, BSTO-02).
//!
//! `soos-enroll enroll`, `import` and `delete` (and the GUI system-store path) send one record
//! to the systemd journal after a successful write, in the journal native protocol (one
//! datagram of `KEY=value` lines) with a stable `MESSAGE_ID`, so that an administrator or an
//! alerting pipeline can see a face credential being created, replaced or removed.
//!
//! The record carries the operation, the UID, the recorded account name, whether a template
//! was replaced and the invoking user behind `sudo`/`pkexec`: never an embedding value, a
//! score or key material. Sending is best effort: a missing journal socket or a send error
//! never fails (or undoes) the write. Root is outside the threat model
//! (`AI/ARCHITECTURE.md`): a root attacker can suppress the record; it serves honest-admin
//! auditing and mistake detection.

use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;

/// The journal native-protocol socket.
pub const JOURNAL_SOCKET_PATH: &str = "/run/systemd/journal/socket";

/// Stable `MESSAGE_ID` of a template audit record (128-bit, lowercase hexadecimal).
pub const TEMPLATE_AUDIT_MESSAGE_ID: &str = "6f0c1e0d8b5a4f7e9a2c3d4b5e6f7a81";

/// `SYSLOG_FACILITY` of the record: `authpriv` (10).
const AUTHPRIV_FACILITY: u8 = 10;

/// `PRIORITY` of the record: `notice` (5).
const NOTICE_PRIORITY: u8 = 5;

/// Maximum accepted length of an invoker UID environment value (`u32::MAX` has 10 digits).
const MAX_INVOKER_UID_LEN: usize = 10;

/// The template write being audited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplateAuditOp {
    /// Guided or CLI capture enrollment.
    Enroll,
    /// Import of an embedding (`soos-enroll import`, used by the GUI Polkit path).
    Import,
    /// Deletion of a template.
    Delete,
    /// The user opted in to presence auto-unlock (`soos-enroll presence on`, GitHub #516).
    PresenceOn,
    /// The user opted out of presence auto-unlock (`soos-enroll presence off`, GitHub #516).
    PresenceOff,
}

impl TemplateAuditOp {
    /// The value of `SOOS_TEMPLATE_OP`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Enroll => "enroll",
            Self::Import => "import",
            Self::Delete => "delete",
            Self::PresenceOn => "presence-on",
            Self::PresenceOff => "presence-off",
        }
    }
}

/// One audit record. It has no field able to hold biometric data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateAuditRecord {
    /// Operation.
    pub op: TemplateAuditOp,
    /// Target UID.
    pub uid: u32,
    /// Account name recorded in the template (`None`: unbound template or deletion).
    pub account: Option<String>,
    /// Whether an existing template was replaced.
    pub replaced: bool,
    /// Invoking user behind `sudo` / `pkexec`, when known.
    pub invoker_uid: Option<u32>,
    /// `SYSLOG_IDENTIFIER` (`soos-enroll` or `soos-gui`).
    pub tool: &'static str,
}

/// Where audit records go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditSink {
    /// No record (library and test constructors).
    Disabled,
    /// A journal native-protocol datagram socket.
    Socket(PathBuf),
}

impl AuditSink {
    /// The system journal ([`JOURNAL_SOCKET_PATH`]).
    #[must_use]
    pub fn system() -> Self {
        Self::Socket(PathBuf::from(JOURNAL_SOCKET_PATH))
    }
}

/// Keeps a value on one line: control characters (newlines included) become `?`, so a field
/// can never inject another `KEY=value` line.
fn single_line(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

/// Formats `record` as journal native-protocol `KEY=value` lines (each ending with `\n`).
#[must_use]
pub fn format_journal_record(record: &TemplateAuditRecord) -> String {
    let verb = match record.op {
        TemplateAuditOp::Enroll | TemplateAuditOp::Import if record.replaced => "replaced",
        TemplateAuditOp::Enroll | TemplateAuditOp::Import => "created",
        TemplateAuditOp::Delete => "deleted",
        TemplateAuditOp::PresenceOn => "opted in to presence unlock",
        TemplateAuditOp::PresenceOff => "opted out of presence unlock",
    };
    let account = record.account.as_deref().map(single_line);
    let mut message = format!(
        "Face template of UID {} {verb} ({})",
        record.uid,
        record.op.as_str()
    );
    if let Some(name) = account.as_deref() {
        message.push_str(&format!(", account {name}"));
    }
    if let Some(invoker) = record.invoker_uid {
        message.push_str(&format!(", by UID {invoker}"));
    }
    let mut out = String::new();
    let mut line = |key: &str, value: &str| {
        out.push_str(key);
        out.push('=');
        out.push_str(&single_line(value));
        out.push('\n');
    };
    line("MESSAGE", &message);
    line("MESSAGE_ID", TEMPLATE_AUDIT_MESSAGE_ID);
    line("PRIORITY", &NOTICE_PRIORITY.to_string());
    line("SYSLOG_FACILITY", &AUTHPRIV_FACILITY.to_string());
    line("SYSLOG_IDENTIFIER", record.tool);
    line("SOOS_TEMPLATE_OP", record.op.as_str());
    line("SOOS_TEMPLATE_UID", &record.uid.to_string());
    if let Some(name) = account.as_deref() {
        line("SOOS_TEMPLATE_ACCOUNT", name);
    }
    line(
        "SOOS_TEMPLATE_REPLACED",
        if record.replaced { "1" } else { "0" },
    );
    if let Some(invoker) = record.invoker_uid {
        line("SOOS_INVOKER_UID", &invoker.to_string());
    }
    out
}

/// Sends `record` to `sink`, best effort: every failure is ignored.
pub fn emit(sink: &AuditSink, record: &TemplateAuditRecord) {
    let AuditSink::Socket(path) = sink else {
        return;
    };
    let Ok(socket) = UnixDatagram::unbound() else {
        return;
    };
    let _ = socket.send_to(format_journal_record(record).as_bytes(), path);
}

/// The invoking user behind `sudo` (`SUDO_UID`, preferred) or `pkexec` (`PKEXEC_UID`).
///
/// A value is accepted only as 1 to 10 ASCII digits fitting in `u32`; the first variable that
/// is present decides (a malformed `SUDO_UID` gives `None`, it never falls through).
#[must_use]
pub fn invoker_uid_from_env(sudo_uid: Option<&str>, pkexec_uid: Option<&str>) -> Option<u32> {
    let raw = sudo_uid.or(pkexec_uid)?;
    if raw.is_empty() || raw.len() > MAX_INVOKER_UID_LEN || !raw.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    raw.parse::<u32>().ok()
}

/// [`invoker_uid_from_env`] over the process environment.
#[must_use]
pub fn invoker_uid() -> Option<u32> {
    let sudo = std::env::var("SUDO_UID").ok();
    let pkexec = std::env::var("PKEXEC_UID").ok();
    invoker_uid_from_env(sudo.as_deref(), pkexec.as_deref())
}
