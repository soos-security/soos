//! LMS3–LMS5 (GitHub #908, owner decision 4 of 2026-12-23): `soos-lockstatus --lost-mode`, the
//! read-only way for a lock screen to learn whether to show the lost-mode sign. Discreet by
//! default: the daemon answers `show: false` unless the administrator turned the sign on, and
//! every failure shows nothing.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use soos_lockstatus::lost_mode::{
    query_lost_mode_sign, sign_text, LostModeSignView, LOST_MODE_SIGN_TEXT,
};
use soos_lockstatus::{CLIENT_SERVICE, EXCHANGE_BUDGET_MS};
use soos_protocol::codec::encode;
use soos_protocol::message::{decode_client_message, ClientMessage};
use soos_protocol::{
    LostModeSignResponse, ReasonClass, Request, RequestKind, Response, Verdict, CURRENT_VERSION,
    LOST_MODE_SIGN_MARKER,
};

const BUDGET: Duration = Duration::from_millis(EXCHANGE_BUDGET_MS);

/// What the fake daemon answers to the request it decoded.
type Answer = Arc<dyn Fn(&Request) -> Vec<u8> + Send + Sync>;

struct Fake {
    path: PathBuf,
    seen: Arc<Mutex<Vec<Request>>>,
    _dir: tempfile::TempDir,
}

fn fake(answer: Answer) -> Fake {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut len = [0u8; 4];
            if stream.read_exact(&mut len).is_err() {
                continue;
            }
            let mut payload = vec![0u8; u32::from_be_bytes(len) as usize];
            if stream.read_exact(&mut payload).is_err() {
                continue;
            }
            let Ok((ClientMessage::Request(req), _)) = decode_client_message(&payload) else {
                continue;
            };
            log.lock().unwrap().push(req.clone());
            let bytes = answer(&req);
            let _ = stream.write_all(&bytes);
        }
    });
    Fake {
        path,
        seen,
        _dir: dir,
    }
}

fn sign_answer(show: bool, contact: &'static str) -> Answer {
    Arc::new(move |req: &Request| {
        encode(&LostModeSignResponse {
            version: CURRENT_VERSION,
            request_id: req.request_id,
            marker: LOST_MODE_SIGN_MARKER,
            show,
            contact: contact.to_owned(),
        })
        .unwrap()
    })
}

fn uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

/// LMS3: one bound `LostModeSign` request for the own UID; the answer gives the sign.
#[test]
fn test_lms3_query_reads_the_sign() {
    let daemon = fake(sign_answer(true, "Call +33 6 00 00 00 00"));
    let view = query_lost_mode_sign(&daemon.path, uid(), BUDGET).unwrap();
    assert_eq!(
        view,
        LostModeSignView {
            show: true,
            contact: "Call +33 6 00 00 00 00".to_owned()
        }
    );
    let seen = daemon.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].kind, RequestKind::LostModeSign);
    assert_eq!(seen[0].uid_hint, uid());
    assert_eq!(seen[0].service, CLIENT_SERVICE);

    let off = fake(sign_answer(false, ""));
    assert_eq!(
        query_lost_mode_sign(&off.path, uid(), BUDGET).unwrap(),
        LostModeSignView::default()
    );
}

/// LMS3: a refusal, garbage, a foreign request id, a wrong marker, an invalid contact or no
/// daemon is an error (the lock screen shows nothing).
#[test]
fn test_lms3_anything_else_is_an_error() {
    let refusal: Answer = Arc::new(|req: &Request| {
        encode(&Response {
            version: CURRENT_VERSION,
            request_id: req.request_id,
            verdict: Verdict::ProtocolError,
            reason_class: ReasonClass::RateLimited,
            issued_monotonic_ns: 1,
            expires_monotonic_ns: 2,
        })
        .unwrap()
    });
    let foreign: Answer = Arc::new(|req: &Request| {
        let mut id = req.request_id;
        id[0] ^= 0xFF;
        encode(&LostModeSignResponse {
            version: CURRENT_VERSION,
            request_id: id,
            marker: LOST_MODE_SIGN_MARKER,
            show: true,
            contact: String::new(),
        })
        .unwrap()
    });
    let bad_contact: Answer = Arc::new(|req: &Request| {
        encode(&LostModeSignResponse {
            version: CURRENT_VERSION,
            request_id: req.request_id,
            marker: LOST_MODE_SIGN_MARKER,
            show: true,
            contact: "a\u{202E}b".to_owned(),
        })
        .unwrap()
    });
    let garbage: Answer = Arc::new(|_: &Request| vec![0, 0, 0, 3, 1, 2, 3]);
    for answer in [refusal, foreign, bad_contact, garbage] {
        let daemon = fake(answer);
        assert!(query_lost_mode_sign(&daemon.path, uid(), BUDGET).is_err());
    }
    assert!(
        query_lost_mode_sign(&PathBuf::from("/nonexistent/daemon.sock"), uid(), BUDGET).is_err()
    );
}

/// LMS4: the text: nothing when hidden; the fixed line, then the contact line when present.
#[test]
fn test_lms4_sign_text() {
    assert_eq!(LOST_MODE_SIGN_TEXT, "Lost mode: password only");
    assert_eq!(sign_text(&LostModeSignView::default()), "");
    let bare = LostModeSignView {
        show: true,
        contact: String::new(),
    };
    assert_eq!(sign_text(&bare), "Lost mode: password only");
    let with_contact = LostModeSignView {
        show: true,
        contact: "Reward if found".to_owned(),
    };
    assert_eq!(
        sign_text(&with_contact),
        "Lost mode: password only\nReward if found"
    );
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_soos-lockstatus"))
        .args(args)
        .output()
        .unwrap()
}

/// LMS5: `--lost-mode` prints the sign or nothing, always exits 0, never writes to stderr, and
/// prints nothing when the daemon is missing.
#[test]
fn test_lms5_cli_prints_the_sign_or_nothing() {
    let daemon = fake(sign_answer(true, "Reward if found"));
    let out = run(&["--lost-mode", "--socket", daemon.path.to_str().unwrap()]);
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "Lost mode: password only\nReward if found\n"
    );
    assert!(out.stderr.is_empty());

    let off = fake(sign_answer(false, ""));
    let out = run(&["--lost-mode", "--socket", off.path.to_str().unwrap()]);
    assert!(out.status.success());
    assert!(out.stdout.is_empty());

    let out = run(&["--lost-mode", "--socket", "/nonexistent/daemon.sock"]);
    assert!(out.status.success());
    assert!(out.stdout.is_empty() && out.stderr.is_empty());
}

/// LMS5: `--lost-mode` is its own mode: combined with another mode it is a usage error, reported
/// quietly like `--once` (exit 0, nothing on stdout or stderr), so a configuration mistake never
/// reaches the lock screen; the parser refuses the combination.
#[test]
fn test_lms5_cli_lost_mode_is_a_mode() {
    for other in ["--watch", "--once"] {
        let out = run(&["--lost-mode", other]);
        assert!(out.status.success(), "{other}");
        assert!(out.stdout.is_empty() && out.stderr.is_empty(), "{other}");
        assert!(
            soos_lockstatus::args::Args::try_parse_checked([
                "soos-lockstatus",
                "--lost-mode",
                other
            ])
            .is_err(),
            "{other}"
        );
    }
    assert!(
        soos_lockstatus::args::Args::try_parse_checked(["soos-lockstatus", "--lost-mode"]).is_ok()
    );
}
