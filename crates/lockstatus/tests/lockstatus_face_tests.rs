//! Contract of the face-in-view signal in `soos-lockstatus` (GitHub #840, owner decisions of
//! 2026-12-20, spec `AI/architect_spec_lock_eyes_face_signal.md` §3; matrix LEF5 and LEF6).
//!
//! - LEF5: `query_lock_state_face` asks with `RequestKind::LockStateFace`; a face answer gives
//!   the bit, the four-field answer of an older daemon gives no signal, a refusal and a wrong
//!   version are errors. `shared_fetch_face` falls back to a plain `LockState` exchange when the
//!   daemon closes the connection on the face request (a daemon older than the kind) and does not
//!   send the face request again for `FACE_REPROBE_MS`.
//! - LEF6: the private sibling cache file `soos-lockstatus.face`, and `watch_with_eyes_face`:
//!   without a signal its lines are byte-identical to `watch_with_eyes`; with one, the `face` key
//!   comes right before `eyes` and a change of the bit alone writes a line.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use std::cell::Cell;
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{runtime_dir, Behavior, MockDaemon};
use soos_lockstatus::client::{query_lock_state_face, LockStatusError};
use soos_lockstatus::face::{
    decode_face_record, encode_face_record, shared_fetch_face, FaceRecord, FaceSupport, FaceView,
    FACE_FILE_NAME, FACE_REPROBE_MS,
};
use soos_lockstatus::poll::{
    watch_with_eyes, watch_with_eyes_face, EyesWatchOptions, FaceViewSource, ViewSource, WatchClock,
};
use soos_lockstatus::shared::{shared_fetch, socket_hash, Source, CACHE_FRESH_MS};
use soos_lockstatus::view::{LockView, ViewState};
use soos_lockstatus::MAX_EYES_JSON_LINE_BYTES;
use soos_protocol::{
    decode_client_message, encode, ClientMessage, LockStateFaceResponse, LockStateResponse,
    LockWidgetState, ReasonClass, RequestKind, Verdict, CURRENT_VERSION,
};

const BUDGET: Duration = Duration::from_millis(250);

fn uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

fn face_bytes(state: LockWidgetState, sequence: u64, face_in_view: bool) -> Vec<u8> {
    encode(&LockStateFaceResponse {
        version: CURRENT_VERSION,
        state,
        sequence,
        remote_view: false,
        face_in_view,
    })
    .unwrap()
}

fn view(state: ViewState, sequence: u64) -> LockView {
    LockView {
        state,
        sequence,
        remote_view: false,
    }
}

// ---------------------------------------------------------------------------------------
// LEF5: the client exchange
// ---------------------------------------------------------------------------------------

#[test]
fn test_lef5_face_answer_carries_the_bit_and_the_request_kind_is_6() {
    let daemon = MockDaemon::start(Behavior::Raw(face_bytes(
        LockWidgetState::Scanning,
        3,
        true,
    )));
    let got = query_lock_state_face(&daemon.path, uid(), BUDGET).unwrap();
    assert_eq!(
        got,
        FaceView {
            view: view(ViewState::Scanning, 3),
            face: Some(true),
        }
    );
    let seen = daemon.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].kind, RequestKind::LockStateFace);
    assert_eq!(seen[0].uid_hint, uid());
    assert_eq!(seen[0].service, "soos-lockstatus");
}

#[test]
fn test_lef5_four_field_answer_gives_no_signal() {
    let daemon = MockDaemon::start(Behavior::AnswerRemoteView(LockWidgetState::Scanning, 4));
    let got = query_lock_state_face(&daemon.path, uid(), BUDGET).unwrap();
    assert_eq!(
        got.face, None,
        "an answer without the bit is no signal, never false"
    );
    assert_eq!(got.view.state, ViewState::Scanning);
    assert_eq!(got.view.sequence, 4);
    assert!(got.view.remote_view);
}

#[test]
fn test_lef5_refusal_close_and_wrong_version_are_errors() {
    let refused = MockDaemon::start(Behavior::Refuse(
        Verdict::ProtocolError,
        ReasonClass::RateLimited,
    ));
    assert!(matches!(
        query_lock_state_face(&refused.path, uid(), BUDGET),
        Err(LockStatusError::Refused)
    ));
    let closed = MockDaemon::start(Behavior::Close);
    assert!(matches!(
        query_lock_state_face(&closed.path, uid(), BUDGET),
        Err(LockStatusError::Io(_))
    ));
    let mut wrong = face_bytes(LockWidgetState::Scanning, 1, true);
    wrong[4] = CURRENT_VERSION + 1;
    let versioned = MockDaemon::start(Behavior::Raw(wrong));
    assert!(matches!(
        query_lock_state_face(&versioned.path, uid(), BUDGET),
        Err(LockStatusError::Version(_))
    ));
    let garbage = MockDaemon::start(Behavior::Raw(vec![0, 0, 0, 2, 9, 9]));
    assert!(matches!(
        query_lock_state_face(&garbage.path, uid(), BUDGET),
        Err(LockStatusError::Decode)
    ));
}

/// A daemon that knows `LockState` but not `LockStateFace`: it closes the connection on the
/// unknown kind (what an older daemon does) and answers `Scanning`/7 to a plain request.
struct OldDaemon {
    _dir: tempfile::TempDir,
    path: PathBuf,
    kinds: Arc<Mutex<Vec<RequestKind>>>,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl OldDaemon {
    fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("daemon.sock");
        let listener = UnixListener::bind(&path).unwrap();
        listener.set_nonblocking(true).unwrap();
        let kinds = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let handle = {
            let kinds = Arc::clone(&kinds);
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((stream, _)) => serve_old(stream, &kinds),
                        Err(_) => std::thread::sleep(Duration::from_millis(1)),
                    }
                }
            })
        };
        Self {
            _dir: dir,
            path,
            kinds,
            stop,
            handle: Some(handle),
        }
    }

    fn kinds(&self) -> Vec<RequestKind> {
        self.kinds.lock().unwrap().clone()
    }
}

impl Drop for OldDaemon {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn serve_old(mut stream: UnixStream, kinds: &Mutex<Vec<RequestKind>>) {
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut len = [0u8; 4];
    if stream.read_exact(&mut len).is_err() {
        return;
    }
    let mut body = vec![0u8; u32::from_be_bytes(len) as usize];
    if stream.read_exact(&mut body).is_err() {
        return;
    }
    let Ok((ClientMessage::Request(req), _)) = decode_client_message(&body) else {
        return;
    };
    kinds.lock().unwrap().push(req.kind);
    if req.kind == RequestKind::LockState {
        let answer = encode(&LockStateResponse {
            version: CURRENT_VERSION,
            state: LockWidgetState::Scanning,
            sequence: 7,
            remote_view: false,
        })
        .unwrap();
        let _ = stream.write_all(&answer);
    }
    // Any other kind: closed without an answer.
}

#[test]
fn test_lef5_old_daemon_falls_back_to_lock_state_and_holds_off_the_probe() {
    let daemon = OldDaemon::start();
    let runtime = runtime_dir();
    let clock = Cell::new(1_000_000_u64);
    let now = || Some(clock.get());
    let mut support = FaceSupport::new();

    let first = shared_fetch_face(
        Some(runtime.path()),
        &daemon.path,
        uid(),
        BUDGET,
        &now,
        &mut support,
    );
    assert_eq!(first.source, Source::Daemon);
    assert_eq!(
        first.view,
        FaceView {
            view: view(ViewState::Scanning, 7),
            face: None,
        },
        "the same call falls back to a plain exchange: the scan state is never lost"
    );
    assert_eq!(
        daemon.kinds(),
        vec![RequestKind::LockStateFace, RequestKind::LockState]
    );
    assert!(!support.face_enabled(Some(clock.get())));

    // Inside the hold-off only plain requests are sent.
    clock.set(clock.get() + CACHE_FRESH_MS + 1);
    let second = shared_fetch_face(
        Some(runtime.path()),
        &daemon.path,
        uid(),
        BUDGET,
        &now,
        &mut support,
    );
    assert_eq!(second.view.face, None);
    assert_eq!(daemon.kinds().len(), 3);
    assert_eq!(daemon.kinds()[2], RequestKind::LockState);

    // After FACE_REPROBE_MS the face request is tried again.
    clock.set(clock.get() + FACE_REPROBE_MS);
    assert!(support.face_enabled(Some(clock.get())));
    let _third = shared_fetch_face(
        Some(runtime.path()),
        &daemon.path,
        uid(),
        BUDGET,
        &now,
        &mut support,
    );
    assert_eq!(daemon.kinds()[3], RequestKind::LockStateFace);
}

#[test]
fn test_lef5_reprobe_hold_off_is_bounded() {
    assert_eq!(FACE_REPROBE_MS, 30_000);
    let mut support = FaceSupport::new();
    assert!(support.face_enabled(Some(5)));
    assert!(support.face_enabled(None));
    support.note_unsupported(Some(100));
    assert!(!support.face_enabled(Some(100)));
    assert!(!support.face_enabled(Some(100 + FACE_REPROBE_MS - 1)));
    assert!(support.face_enabled(Some(100 + FACE_REPROBE_MS)));
    // Without a clock the hold-off cannot be measured: the face request is always tried.
    support.note_unsupported(None);
    assert!(support.face_enabled(None));
}

#[test]
fn test_lef5_a_refusal_is_not_taken_for_an_old_daemon() {
    let daemon = MockDaemon::start(Behavior::Refuse(
        Verdict::ProtocolError,
        ReasonClass::RateLimited,
    ));
    let runtime = runtime_dir();
    let mut support = FaceSupport::new();
    let got = shared_fetch_face(
        Some(runtime.path()),
        &daemon.path,
        uid(),
        BUDGET,
        &|| Some(10),
        &mut support,
    );
    assert_eq!(got.view.view.state, ViewState::Unavailable);
    assert_eq!(daemon.requests(), 1, "no fallback exchange after a refusal");
    assert!(support.face_enabled(Some(10)));
}

// ---------------------------------------------------------------------------------------
// LEF6: the sibling cache file
// ---------------------------------------------------------------------------------------

#[test]
fn test_lef6_face_record_codec_is_strict() {
    let hash = 0x0123_4567_89ab_cdef_u64;
    for face in [Some(true), Some(false), None] {
        let record = FaceRecord {
            face,
            stamp_ms: 42,
            socket_hash: hash,
        };
        let text = encode_face_record(&record);
        assert!(text.starts_with("f1 ") && text.ends_with('\n'), "{text:?}");
        assert_eq!(decode_face_record(text.as_bytes()), Some(record));
    }
    assert_eq!(
        encode_face_record(&FaceRecord {
            face: Some(true),
            stamp_ms: 42,
            socket_hash: hash,
        }),
        "f1 t 42 0123456789abcdef\n"
    );
    for bad in [
        "",
        "f1 t 42 0123456789abcdef",
        "f2 t 42 0123456789abcdef\n",
        "f1 x 42 0123456789abcdef\n",
        "f1 t -1 0123456789abcdef\n",
        "f1 t 42 0123456789ABCDEF\n",
        "f1 t 42 0123\n",
        "f1 t 42 0123456789abcdef extra\n",
        "f1  t 42 0123456789abcdef\n",
    ] {
        assert_eq!(decode_face_record(bad.as_bytes()), None, "{bad:?}");
    }
    let long = format!("f1 t {} 0123456789abcdef\n", "1".repeat(200));
    assert_eq!(decode_face_record(long.as_bytes()), None);
}

#[test]
fn test_lef6_face_answer_is_cached_with_its_bit() {
    let daemon = MockDaemon::start(Behavior::Raw(face_bytes(
        LockWidgetState::Scanning,
        3,
        true,
    )));
    let runtime = runtime_dir();
    let mut support = FaceSupport::new();
    let now = || Some(5_000);
    let a = shared_fetch_face(
        Some(runtime.path()),
        &daemon.path,
        uid(),
        BUDGET,
        &now,
        &mut support,
    );
    let b = shared_fetch_face(
        Some(runtime.path()),
        &daemon.path,
        uid(),
        BUDGET,
        &now,
        &mut support,
    );
    assert_eq!(a.source, Source::Daemon);
    assert_eq!(b.source, Source::Cache);
    assert_eq!(a.view, b.view);
    assert_eq!(b.view.face, Some(true));
    assert_eq!(daemon.requests(), 1);

    // The sibling file is private and holds the same stamp as the main record.
    let sibling = runtime.path().join(FACE_FILE_NAME);
    let meta = std::fs::symlink_metadata(&sibling).unwrap();
    assert!(meta.file_type().is_file());
    assert_eq!(meta.mode() & 0o777, 0o600);
    assert_eq!(meta.uid(), uid());
    let text = std::fs::read_to_string(&sibling).unwrap();
    assert_eq!(
        decode_face_record(text.as_bytes()),
        Some(FaceRecord {
            face: Some(true),
            stamp_ms: 5_000,
            socket_hash: socket_hash(&daemon.path),
        })
    );

    // A plain client reuses the same main record.
    let plain = shared_fetch(Some(runtime.path()), &daemon.path, uid(), BUDGET, &now);
    assert_eq!(plain.source, Source::Cache);
    assert_eq!(plain.view, view(ViewState::Scanning, 3));
    assert_eq!(daemon.requests(), 1);
}

#[test]
fn test_lef6_a_record_written_by_a_plain_client_is_not_reused_for_the_bit() {
    let daemon = MockDaemon::start(Behavior::Raw(face_bytes(
        LockWidgetState::Scanning,
        3,
        true,
    )));
    let runtime = runtime_dir();
    let now = || Some(9_000);
    // A plain exchange of another client (the mock answers the face layout, which a plain client
    // cannot decode; use a four-field answer for it).
    daemon.set_behavior(Behavior::Answer(LockWidgetState::Scanning, 3));
    let plain = shared_fetch(Some(runtime.path()), &daemon.path, uid(), BUDGET, &now);
    assert_eq!(plain.source, Source::Daemon);
    daemon.set_behavior(Behavior::Raw(face_bytes(
        LockWidgetState::Scanning,
        3,
        true,
    )));
    let mut support = FaceSupport::new();
    let face = shared_fetch_face(
        Some(runtime.path()),
        &daemon.path,
        uid(),
        BUDGET,
        &now,
        &mut support,
    );
    assert_eq!(
        face.source,
        Source::Daemon,
        "the face client asks for itself"
    );
    assert_eq!(face.view.face, Some(true));
    assert_eq!(daemon.requests(), 2);
}

#[test]
fn test_lef6_a_symlinked_sibling_is_never_followed() {
    let daemon = MockDaemon::start(Behavior::Raw(face_bytes(
        LockWidgetState::Scanning,
        3,
        true,
    )));
    let runtime = runtime_dir();
    let elsewhere = tempfile::tempdir().unwrap();
    let target = elsewhere.path().join("target");
    std::fs::write(&target, "untouched").unwrap();
    std::os::unix::fs::symlink(&target, runtime.path().join(FACE_FILE_NAME)).unwrap();
    let mut support = FaceSupport::new();
    let now = || Some(7_000);
    let a = shared_fetch_face(
        Some(runtime.path()),
        &daemon.path,
        uid(),
        BUDGET,
        &now,
        &mut support,
    );
    assert_eq!(a.view.face, Some(true), "the answer itself is still used");
    let b = shared_fetch_face(
        Some(runtime.path()),
        &daemon.path,
        uid(),
        BUDGET,
        &now,
        &mut support,
    );
    assert_eq!(
        b.source,
        Source::Daemon,
        "no cache without a private sibling"
    );
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "untouched");
}

#[test]
fn test_lef6_a_group_readable_sibling_is_ignored() {
    let daemon = MockDaemon::start(Behavior::Raw(face_bytes(
        LockWidgetState::Scanning,
        3,
        false,
    )));
    let runtime = runtime_dir();
    let sibling = runtime.path().join(FACE_FILE_NAME);
    std::fs::write(&sibling, "").unwrap();
    std::fs::set_permissions(&sibling, std::fs::Permissions::from_mode(0o640)).unwrap();
    let mut support = FaceSupport::new();
    let now = || Some(7_000);
    let a = shared_fetch_face(
        Some(runtime.path()),
        &daemon.path,
        uid(),
        BUDGET,
        &now,
        &mut support,
    );
    assert_eq!(a.view.face, Some(false));
    let b = shared_fetch_face(
        Some(runtime.path()),
        &daemon.path,
        uid(),
        BUDGET,
        &now,
        &mut support,
    );
    assert_eq!(b.source, Source::Daemon);
    assert_eq!(daemon.requests(), 2);
}

#[test]
fn test_lef6_no_runtime_dir_contacts_nobody() {
    let daemon = MockDaemon::start(Behavior::Raw(face_bytes(
        LockWidgetState::Scanning,
        3,
        true,
    )));
    let mut support = FaceSupport::new();
    let got = shared_fetch_face(None, &daemon.path, uid(), BUDGET, &|| Some(1), &mut support);
    assert_eq!(got.source, Source::NoRuntimeDir);
    assert_eq!(got.view, FaceView::UNAVAILABLE);
    assert_eq!(daemon.requests(), 0);
}

// ---------------------------------------------------------------------------------------
// LEF6: the eyes line
// ---------------------------------------------------------------------------------------

type Now = Rc<Cell<u64>>;

struct FakeClock {
    now: Now,
}

impl WatchClock for FakeClock {
    fn now_ms(&self) -> u64 {
        self.now.get()
    }

    fn sleep(&mut self, duration: Duration) {
        self.now
            .set(self.now.get() + u64::try_from(duration.as_millis()).unwrap());
    }
}

/// The i-th poll returns `script[min(i, last)]`, every 500 ms.
struct Script {
    script: Vec<FaceView>,
    polls: usize,
}

impl FaceViewSource for Script {
    fn poll(&mut self) -> (FaceView, Duration) {
        let at = self.polls.min(self.script.len() - 1);
        self.polls += 1;
        (self.script[at], Duration::from_millis(500))
    }
}

impl ViewSource for Script {
    fn poll(&mut self) -> (LockView, Duration) {
        let (face, delay) = FaceViewSource::poll(self);
        (face.view, delay)
    }
}

fn run_face(script: Vec<FaceView>, options: EyesWatchOptions, end_ms: u64) -> Vec<String> {
    let now: Now = Rc::new(Cell::new(0));
    let mut clock = FakeClock {
        now: Rc::clone(&now),
    };
    let mut source = Script { script, polls: 0 };
    let mut out = Vec::new();
    let stop_at = Rc::clone(&now);
    watch_with_eyes_face(
        &mut source,
        &mut out,
        &|| stop_at.get() < end_ms,
        options,
        &|| false,
        &mut || 160,
        &mut clock,
    )
    .unwrap();
    String::from_utf8(out)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn run_plain(script: Vec<FaceView>, options: EyesWatchOptions, end_ms: u64) -> Vec<String> {
    let now: Now = Rc::new(Cell::new(0));
    let mut clock = FakeClock {
        now: Rc::clone(&now),
    };
    let mut source = Script { script, polls: 0 };
    let mut out = Vec::new();
    let stop_at = Rc::clone(&now);
    watch_with_eyes(
        &mut source,
        &mut out,
        &|| stop_at.get() < end_ms,
        options,
        &|| false,
        &mut || 160,
        &mut clock,
    )
    .unwrap();
    String::from_utf8(out)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn fv(state: ViewState, sequence: u64, face: Option<bool>) -> FaceView {
    FaceView {
        view: view(state, sequence),
        face,
    }
}

#[test]
fn test_lef6_without_a_signal_the_lines_are_those_of_watch_with_eyes() {
    let script = vec![
        fv(ViewState::Idle, 0, None),
        fv(ViewState::Scanning, 1, None),
        fv(ViewState::Scanning, 1, None),
        fv(ViewState::NotRecognized, 2, None),
    ];
    for options in [
        EyesWatchOptions {
            remote_view: true,
            alarm: true,
        },
        EyesWatchOptions::default(),
    ] {
        let face = run_face(script.clone(), options, 3_000);
        assert_eq!(face, run_plain(script.clone(), options, 3_000));
        assert!(face.iter().all(|l| !l.contains("face")), "{face:?}");
    }
}

#[test]
fn test_lef6_the_face_key_comes_before_eyes_and_its_change_writes_a_line() {
    let script = vec![
        fv(ViewState::Scanning, 1, Some(false)),
        fv(ViewState::Scanning, 1, Some(true)),
        fv(ViewState::Scanning, 1, Some(true)),
        fv(ViewState::Scanning, 1, Some(false)),
    ];
    let lines = run_face(
        script,
        EyesWatchOptions {
            remote_view: true,
            alarm: true,
        },
        2_400,
    );
    assert_eq!(
        lines,
        vec![
            r#"{"state":"scanning","available":true,"sequence":1,"remote_view":false,"alarm":false,"face":false,"eyes":160}"#,
            r#"{"state":"scanning","available":true,"sequence":1,"remote_view":false,"alarm":false,"face":true,"eyes":160}"#,
            r#"{"state":"scanning","available":true,"sequence":1,"remote_view":false,"alarm":false,"face":false,"eyes":160}"#,
        ]
    );
    for line in &lines {
        assert!(line.len() < MAX_EYES_JSON_LINE_BYTES);
    }
}

#[test]
fn test_lef6_longest_face_line_fits_the_bound() {
    let script = vec![FaceView {
        view: LockView {
            state: ViewState::AwaitingIntent,
            sequence: u64::MAX,
            remote_view: true,
        },
        face: Some(false),
    }];
    let lines = run_face(
        script,
        EyesWatchOptions {
            remote_view: true,
            alarm: true,
        },
        600,
    );
    assert_eq!(lines.len(), 1);
    assert!(
        lines[0].len() < MAX_EYES_JSON_LINE_BYTES,
        "{} bytes",
        lines[0].len() + 1
    );
}

#[test]
fn test_lef6_unavailable_view_never_carries_the_key() {
    let lines = run_face(
        vec![FaceView {
            view: LockView::UNAVAILABLE,
            face: Some(true),
        }],
        EyesWatchOptions::default(),
        600,
    );
    assert_eq!(lines.len(), 1);
    assert!(!lines[0].contains("face"), "{}", lines[0]);
}

/// A failure record written by a plain client keeps its back-off for a face client too (plan
/// evaluation F4): no exchange, no signal, whatever the sibling file says.
#[test]
fn test_lef6_a_plain_failure_record_holds_the_face_client_off() {
    let daemon = MockDaemon::start(Behavior::Close);
    let runtime = runtime_dir();
    let now = || Some(20_000);
    let plain = shared_fetch(Some(runtime.path()), &daemon.path, uid(), BUDGET, &now);
    assert_eq!(plain.view, LockView::UNAVAILABLE);
    assert_eq!(daemon.requests(), 1);
    std::fs::write(
        runtime.path().join(FACE_FILE_NAME),
        encode_face_record(&FaceRecord {
            face: Some(true),
            stamp_ms: 20_000,
            socket_hash: socket_hash(&daemon.path),
        }),
    )
    .unwrap();
    std::fs::set_permissions(
        runtime.path().join(FACE_FILE_NAME),
        std::fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    let mut support = FaceSupport::new();
    let got = shared_fetch_face(
        Some(runtime.path()),
        &daemon.path,
        uid(),
        BUDGET,
        &now,
        &mut support,
    );
    assert_eq!(got.source, Source::Cache);
    assert_eq!(got.view, FaceView::UNAVAILABLE);
    assert_eq!(daemon.requests(), 1, "the shared back-off holds");
}

/// Two face clients of one user coalesce into one exchange (plan evaluation F5).
#[test]
fn test_lef6_two_face_clients_share_one_exchange() {
    let daemon = MockDaemon::start(Behavior::Raw(face_bytes(LockWidgetState::Idle, 2, false)));
    let runtime = runtime_dir();
    let now = || Some(30_000);
    let mut first = FaceSupport::new();
    let mut second = FaceSupport::new();
    let a = shared_fetch_face(
        Some(runtime.path()),
        &daemon.path,
        uid(),
        BUDGET,
        &now,
        &mut first,
    );
    let b = shared_fetch_face(
        Some(runtime.path()),
        &daemon.path,
        uid(),
        BUDGET,
        &now,
        &mut second,
    );
    assert_eq!((a.source, b.source), (Source::Daemon, Source::Cache));
    assert_eq!(a.view, b.view);
    assert_eq!(daemon.requests(), 1);
}
