//! GitHub #500 (BSTO-02): every template write by `soos-enroll` (enroll, import, delete) emits
//! one value-free audit record in the journal native format, with a stable `MESSAGE_ID`, so
//! that an administrator (or an alerting pipeline) can see a face credential being created,
//! replaced or removed. The record never carries an embedding value.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::io::Cursor;
use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tempfile::TempDir;

use soos_biometric_store::{BiometricStore, MasterKey};
use soos_enrollment_cli::args::{DeleteArgs, ImportArgs};
use soos_enrollment_cli::audit::{
    emit, format_journal_record, invoker_uid_from_env, AuditSink, TemplateAuditOp,
    TemplateAuditRecord, JOURNAL_SOCKET_PATH, TEMPLATE_AUDIT_MESSAGE_ID,
};
use soos_enrollment_cli::service::{
    EnrollmentService, IMPORT_EMBEDDING_DIM, IMPORT_STDIN_PATH, MODEL_ID_EMBEDDING,
};

fn lookup_alice(_uid: u32) -> Result<Option<String>, String> {
    Ok(Some("alice".to_string()))
}

struct Journal {
    socket: UnixDatagram,
    path: PathBuf,
}

impl Journal {
    fn bind(temp: &TempDir) -> Self {
        let path = temp.path().join("journal.sock");
        let socket = UnixDatagram::bind(&path).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        Self { socket, path }
    }

    fn sink(&self) -> AuditSink {
        AuditSink::Socket(self.path.clone())
    }

    fn next(&self) -> String {
        let mut buf = vec![0u8; 8192];
        let n = self.socket.recv(&mut buf).expect("an audit record");
        String::from_utf8(buf[..n].to_vec()).unwrap()
    }

    fn is_empty(&self) -> bool {
        self.socket.set_nonblocking(true).unwrap();
        let mut buf = vec![0u8; 8192];
        let empty = self.socket.recv(&mut buf).is_err();
        self.socket.set_nonblocking(false).unwrap();
        empty
    }
}

fn service(temp: &TempDir, journal: &Journal) -> (EnrollmentService, Arc<BiometricStore>) {
    let key = MasterKey::generate().unwrap();
    let store = Arc::new(BiometricStore::new(temp.path().join("biometrics"), key).unwrap());
    (
        EnrollmentService::new_store_only(Arc::clone(&store), false)
            .with_account_lookup(lookup_alice)
            .with_audit_sink(journal.sink()),
        store,
    )
}

fn import_args(uid: u32) -> ImportArgs {
    ImportArgs {
        uid: Some(uid),
        username: None,
        file: PathBuf::from(IMPORT_STDIN_PATH),
        model_id: MODEL_ID_EMBEDDING.to_string(),
        model_version: "2.0.0".to_string(),
    }
}

fn embedding(value: f32) -> Cursor<Vec<u8>> {
    Cursor::new(
        serde_json::to_string(&vec![value; IMPORT_EMBEDDING_DIM])
            .unwrap()
            .into_bytes(),
    )
}

fn field<'a>(record: &'a str, key: &str) -> Option<&'a str> {
    record
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{key}=")))
}

#[test]
fn test_bsto02_import_emits_one_value_free_record() {
    let temp = TempDir::new().unwrap();
    let journal = Journal::bind(&temp);
    let (service, _store) = service(&temp, &journal);

    service
        .import_from_reader(&import_args(1000), embedding(0.123_456))
        .unwrap();
    let first = journal.next();
    assert_eq!(field(&first, "MESSAGE_ID"), Some(TEMPLATE_AUDIT_MESSAGE_ID));
    assert_eq!(field(&first, "SOOS_TEMPLATE_OP"), Some("import"));
    assert_eq!(field(&first, "SOOS_TEMPLATE_UID"), Some("1000"));
    assert_eq!(field(&first, "SOOS_TEMPLATE_ACCOUNT"), Some("alice"));
    assert_eq!(field(&first, "SOOS_TEMPLATE_REPLACED"), Some("0"));
    assert_eq!(field(&first, "SYSLOG_IDENTIFIER"), Some("soos-enroll"));
    assert_eq!(field(&first, "SYSLOG_FACILITY"), Some("10"));
    assert!(field(&first, "MESSAGE").is_some());
    assert!(
        !first.contains("0.123"),
        "an embedding value must never reach the record: {first}"
    );
    assert!(journal.is_empty(), "exactly one record per write");

    service
        .import_from_reader(&import_args(1000), embedding(0.5))
        .unwrap();
    let second = journal.next();
    assert_eq!(field(&second, "SOOS_TEMPLATE_REPLACED"), Some("1"));
}

#[test]
fn test_bsto02_delete_emits_a_record_only_when_a_template_was_removed() {
    let temp = TempDir::new().unwrap();
    let journal = Journal::bind(&temp);
    let (service, _store) = service(&temp, &journal);
    service
        .import_from_reader(&import_args(1001), embedding(0.25))
        .unwrap();
    let _ = journal.next();

    let args = DeleteArgs {
        uid: Some(1001),
        username: None,
        yes: true,
    };
    assert!(service.delete(&args, |_| true).unwrap());
    let record = journal.next();
    assert_eq!(field(&record, "SOOS_TEMPLATE_OP"), Some("delete"));
    assert_eq!(field(&record, "SOOS_TEMPLATE_UID"), Some("1001"));

    assert!(service.delete(&args, |_| true).is_err());
    assert!(journal.is_empty(), "no record when nothing was deleted");
}

#[test]
fn test_bsto02_refused_write_emits_nothing() {
    let temp = TempDir::new().unwrap();
    let journal = Journal::bind(&temp);
    let (service, _store) = service(&temp, &journal);
    service
        .import_from_reader(&import_args(1002), embedding(0.25))
        .unwrap();
    let _ = journal.next();
    let refused =
        service.import_with_overwrite_from_reader(&import_args(1002), false, embedding(0.5));
    assert!(refused.is_err());
    assert!(journal.is_empty());
}

#[test]
fn test_bsto02_record_format_and_escaping() {
    let record = TemplateAuditRecord {
        op: TemplateAuditOp::Enroll,
        uid: 1003,
        account: None,
        replaced: true,
        invoker_uid: Some(1000),
        tool: "soos-gui",
    };
    let text = format_journal_record(&record);
    assert!(text.ends_with('\n'));
    for line in text.lines() {
        assert!(line.contains('='), "KEY=value lines only: {line:?}");
    }
    assert_eq!(field(&text, "SOOS_TEMPLATE_OP"), Some("enroll"));
    assert_eq!(field(&text, "SOOS_TEMPLATE_REPLACED"), Some("1"));
    assert_eq!(field(&text, "SOOS_INVOKER_UID"), Some("1000"));
    assert_eq!(field(&text, "SYSLOG_IDENTIFIER"), Some("soos-gui"));
    assert_eq!(field(&text, "PRIORITY"), Some("5"));
    assert!(field(&text, "SOOS_TEMPLATE_ACCOUNT").is_none());

    assert_eq!(TEMPLATE_AUDIT_MESSAGE_ID.len(), 32);
    assert!(TEMPLATE_AUDIT_MESSAGE_ID
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
    assert_eq!(JOURNAL_SOCKET_PATH, "/run/systemd/journal/socket");
    assert_eq!(
        AuditSink::system(),
        AuditSink::Socket(PathBuf::from(JOURNAL_SOCKET_PATH))
    );
}

#[test]
fn test_bsto02_missing_socket_is_ignored() {
    let temp = TempDir::new().unwrap();
    let record = TemplateAuditRecord {
        op: TemplateAuditOp::Delete,
        uid: 1,
        account: None,
        replaced: false,
        invoker_uid: None,
        tool: "soos-enroll",
    };
    emit(&AuditSink::Socket(temp.path().join("absent.sock")), &record);
    emit(&AuditSink::Disabled, &record);
}

#[test]
fn test_bsto02_invoker_uid_from_env() {
    assert_eq!(invoker_uid_from_env(Some("1000"), None), Some(1000));
    assert_eq!(invoker_uid_from_env(None, Some("1001")), Some(1001));
    assert_eq!(invoker_uid_from_env(Some("1000"), Some("1001")), Some(1000));
    assert_eq!(invoker_uid_from_env(Some("x1"), None), None);
    assert_eq!(invoker_uid_from_env(Some(""), Some("12345678901")), None);
    assert_eq!(invoker_uid_from_env(None, None), None);
}

#[test]
fn test_bsto02_production_builders_send_records_to_the_journal() {
    let source = include_str!("../src/service.rs");
    for builder in [
        "pub fn build_store_only(",
        "pub fn build_full_service_with_notes(",
    ] {
        let body = &source[source.find(builder).unwrap()..];
        let body = &body[..body.find("\n}\n").unwrap()];
        assert!(
            body.contains(".with_audit_sink(AuditSink::system())"),
            "{builder} must audit to the journal"
        );
    }
}
