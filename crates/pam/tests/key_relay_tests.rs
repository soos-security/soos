//! HWK28: the PAM side of the security key PIN blind relay (GitHub #817 PR 3; ADR 2026-12-12
//! "Physical Security Key PIN Blind Relay and Unlock Modes"). A mock daemon plays the daemon and
//! the key (the authenticator side of PIN/UV auth protocol 2, from `soos-ctap-pin`): the PIN
//! never reaches it, a wrong PIN, a missing PIN, a replayed or foreign relay message, a stalled
//! daemon and a panic all fall back to `PAM_IGNORE`, and the PIN hash is only ever sent to a
//! root daemon end (review MINOR-6) outside the never-shipped `test-daemon-uid` feature.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual integration tests use assertions, unwrap, and expect"
)]
#![cfg_attr(
    not(feature = "test-daemon-uid"),
    allow(
        unused_imports,
        dead_code,
        reason = "the relay round trips need the test feature"
    )
)]

mod common;

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use pam_soos::config::PamConfig;
use pam_soos::{PamFeedback, PamResultCode, SoosPam, KEY_PIN_PROMPT, KEY_TOUCH_MESSAGE};
use soos_ctap_pin::{authenticate, Pin, PlatformKey};
use soos_protocol::codec::{decode, encode};
use soos_protocol::key_relay::{
    decode_key_pin_hash, decode_key_pin_param, split_sec1_point, KeyPinChallenge, KeyPinToken,
    KEY_RELAY_PIN_PROTOCOL,
};
use soos_protocol::types::{ReasonClass, Request, Response, Verdict, CURRENT_VERSION};
use tempfile::tempdir;

const PIN: &str = "4682";
const TOKEN: [u8; 32] = [0x3c; 32];
const CDH: [u8; 32] = [0x5e; 32];

/// The PAM environment: the PAM user is root (UID 0), the PIN answer is scripted.
struct Recorder {
    infos: Vec<String>,
    prompts: Vec<String>,
    pin: Option<&'static str>,
    panic_on_pin: bool,
}

impl Recorder {
    fn new(pin: Option<&'static str>) -> Self {
        Self {
            infos: Vec::new(),
            prompts: Vec::new(),
            pin,
            panic_on_pin: false,
        }
    }
}

impl PamFeedback for Recorder {
    fn info(&mut self, msg: &str) {
        self.infos.push(msg.to_owned());
    }

    fn user(&mut self) -> Option<String> {
        Some("root".to_owned())
    }

    fn service(&mut self) -> Option<Vec<u8>> {
        None
    }

    fn key_pin(&mut self, prompt: &str) -> Option<Pin> {
        self.prompts.push(prompt.to_owned());
        assert!(!self.panic_on_pin, "scripted panic inside the PIN prompt");
        self.pin
            .and_then(|pin| Pin::from_bytes(pin.as_bytes()).ok())
    }
}

fn config(socket: &Path, flag_dir: &Path) -> PamConfig {
    PamConfig {
        timeout_ms: 1000,
        socket_path: socket.to_path_buf(),
        uid: Some(0),
        flag_dir: flag_dir.to_path_buf(),
        daemon_uid: common::fixture_daemon_uid(),
        // The relay tests run on a stack that opted in to the key PIN prompt (HWK32).
        key_pin: true,
        ..Default::default()
    }
}

/// How the mock daemon misbehaves.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Script {
    /// A faithful daemon and key with the PIN [`PIN`].
    Honest,
    /// The challenge carries another request id.
    ForeignChallenge,
    /// The token message carries another request id (a replay from another exchange).
    ReplayedToken,
    /// The daemon never answers after the PIN hash.
    StallAfterHash,
}

/// What the mock daemon saw.
#[derive(Debug, Default)]
struct Seen {
    pin_hash: bool,
    param_valid: Option<bool>,
}

fn read_frame(stream: &mut UnixStream) -> Option<Vec<u8>> {
    let mut len = [0u8; 4];
    stream.read_exact(&mut len).ok()?;
    let mut body = vec![0u8; u32::from_be_bytes(len) as usize];
    stream.read_exact(&mut body).ok()?;
    Some(body)
}

fn final_response(request_id: [u8; 32], verdict: Verdict, reason: ReasonClass) -> Vec<u8> {
    let (issued, expires) = common::stamps::fresh_stamps();
    encode(&Response {
        version: CURRENT_VERSION,
        request_id,
        verdict,
        reason_class: reason,
        issued_monotonic_ns: issued,
        expires_monotonic_ns: expires,
    })
    .unwrap()
}

/// The daemon and the key in one thread.
fn spawn_relay_daemon(listener: UnixListener, script: Script) -> thread::JoinHandle<Seen> {
    thread::spawn(move || {
        let mut seen = Seen::default();
        let (mut stream, _) = listener.accept().unwrap();
        let body = read_frame(&mut stream).unwrap();
        let mut framed = u32::try_from(body.len()).unwrap().to_be_bytes().to_vec();
        framed.extend_from_slice(&body);
        let request: Request = decode(&framed).unwrap();
        let key = PlatformKey::from_bytes(&[0x2b; 32]).unwrap();
        let (x, y) = split_sec1_point(&key.public_sec1()).unwrap();
        let mut challenge_id = request.request_id;
        if script == Script::ForeignChallenge {
            challenge_id[0] ^= 1;
        }
        let challenge = KeyPinChallenge {
            version: CURRENT_VERSION,
            request_id: challenge_id,
            pin_protocol: KEY_RELAY_PIN_PROTOCOL,
            key_agreement_x: x,
            key_agreement_y: y,
        };
        stream.write_all(&challenge.encode().unwrap()).unwrap();
        let Some(frame) = read_frame(&mut stream) else {
            return seen;
        };
        let hash = decode_key_pin_hash(&frame).unwrap();
        seen.pin_hash = true;
        assert!(hash.continues(&request.request_id));
        let platform = soos_protocol::key_relay::sec1_point(&hash.platform_x, &hash.platform_y);
        let shared = key.agree(2, &platform).unwrap();
        let pin_hash = shared.decrypt(&hash.pin_hash_enc).unwrap();
        let expected = Pin::from_bytes(PIN.as_bytes()).unwrap().hash16();
        if pin_hash.as_slice() != expected.as_slice() {
            stream
                .write_all(&final_response(
                    request.request_id,
                    Verdict::Deny,
                    ReasonClass::PolicyRefused,
                ))
                .unwrap();
            return seen;
        }
        if script == Script::StallAfterHash {
            thread::sleep(Duration::from_millis(2_500));
            return seen;
        }
        let sealed = shared.encrypt(&[0x11; 16], &TOKEN).unwrap();
        let mut token_id = request.request_id;
        if script == Script::ReplayedToken {
            token_id[31] ^= 1;
        }
        let token = KeyPinToken {
            version: CURRENT_VERSION,
            request_id: token_id,
            client_data_hash: CDH,
            token_iv: sealed[..16].try_into().unwrap(),
            token_ciphertext: sealed[16..].try_into().unwrap(),
        };
        stream.write_all(&token.encode().unwrap()).unwrap();
        let Some(frame) = read_frame(&mut stream) else {
            return seen;
        };
        let param = decode_key_pin_param(&frame).unwrap();
        let expected = authenticate(2, &TOKEN, &CDH).unwrap();
        let valid = param.pin_uv_auth_param.as_slice() == expected.as_slice();
        seen.param_valid = Some(valid);
        let verdict = if valid { Verdict::Allow } else { Verdict::Deny };
        stream
            .write_all(&final_response(
                request.request_id,
                verdict,
                ReasonClass::FaceMatch,
            ))
            .unwrap();
        seen
    })
}

fn run(script: Script, recorder: &mut Recorder) -> (PamResultCode, Seen, Duration) {
    run_with(script, recorder, true)
}

fn run_with(
    script: Script,
    recorder: &mut Recorder,
    key_pin: bool,
) -> (PamResultCode, Seen, Duration) {
    let dir = tempdir().unwrap();
    let socket = dir.path().join("soos.sock");
    let daemon = spawn_relay_daemon(UnixListener::bind(&socket).unwrap(), script);
    let started = Instant::now();
    let config = PamConfig {
        key_pin,
        ..config(&socket, dir.path())
    };
    let code = SoosPam::authenticate_with_feedback(recorder, &config, 0);
    let elapsed = started.elapsed();
    (code, daemon.join().unwrap(), elapsed)
}

#[cfg(feature = "test-daemon-uid")]
#[test]
fn test_hwk28_right_pin_unlocks_and_the_pin_never_leaves() {
    let mut recorder = Recorder::new(Some(PIN));
    let (code, seen, _) = run(Script::Honest, &mut recorder);
    assert_eq!(code, PamResultCode::PAM_SUCCESS);
    assert!(seen.pin_hash);
    assert_eq!(seen.param_valid, Some(true));
    assert_eq!(recorder.prompts, [KEY_PIN_PROMPT]);
    assert!(recorder.infos.iter().any(|m| m == KEY_TOUCH_MESSAGE));
    assert!(recorder
        .infos
        .iter()
        .any(|m| m == "[soos] Security key verified. Unlocking..."));
}

#[cfg(feature = "test-daemon-uid")]
#[test]
fn test_hwk28_wrong_pin_is_pam_ignore() {
    let mut recorder = Recorder::new(Some("0000"));
    let (code, seen, _) = run(Script::Honest, &mut recorder);
    assert_eq!(code, PamResultCode::PAM_IGNORE);
    assert!(seen.pin_hash);
    assert_eq!(seen.param_valid, None);
    assert!(recorder
        .infos
        .iter()
        .any(|m| m == "[soos] Security key not accepted."));
}

#[cfg(feature = "test-daemon-uid")]
#[test]
fn test_hwk28_replayed_token_is_refused_without_a_param() {
    let mut recorder = Recorder::new(Some(PIN));
    let (code, seen, _) = run(Script::ReplayedToken, &mut recorder);
    assert_eq!(code, PamResultCode::PAM_IGNORE);
    assert!(seen.pin_hash);
    assert_eq!(
        seen.param_valid, None,
        "no pinUvAuthParam for a foreign token"
    );
}

#[cfg(feature = "test-daemon-uid")]
#[test]
fn test_hwk28_deadline_expiring_mid_relay_is_pam_ignore() {
    let mut recorder = Recorder::new(Some(PIN));
    let (code, seen, elapsed) = run(Script::StallAfterHash, &mut recorder);
    assert_eq!(code, PamResultCode::PAM_IGNORE);
    assert!(seen.pin_hash);
    // The fresh relay budget is the clamped timeout_ms (1000 ms here), not the stall.
    assert!(elapsed < Duration::from_millis(2_000), "{elapsed:?}");
}

#[test]
fn test_hwk28_no_pin_answer_sends_nothing_and_is_pam_ignore() {
    let mut recorder = Recorder::new(None);
    let (code, seen, _) = run(Script::Honest, &mut recorder);
    assert_eq!(code, PamResultCode::PAM_IGNORE);
    assert!(!seen.pin_hash);
    assert_eq!(recorder.prompts.len(), 1);
}

#[test]
fn test_hwk28_foreign_challenge_never_prompts() {
    let mut recorder = Recorder::new(Some(PIN));
    let (code, seen, _) = run(Script::ForeignChallenge, &mut recorder);
    assert_eq!(code, PamResultCode::PAM_IGNORE);
    assert!(!seen.pin_hash);
    assert!(
        recorder.prompts.is_empty(),
        "no PIN asked for another request"
    );
}

/// The mandatory `PAM_IGNORE` fallback of the new pathway: a panic inside the PIN prompt.
#[test]
fn test_hwk28_panic_in_the_pin_prompt_is_pam_ignore() {
    let mut recorder = Recorder::new(Some(PIN));
    recorder.panic_on_pin = true;
    let (code, seen, _) = run(Script::Honest, &mut recorder);
    assert_eq!(code, PamResultCode::PAM_IGNORE);
    assert!(!seen.pin_hash);
}

/// MINOR-6: the PIN hash goes only to a daemon end running as root; this test runs
/// unprivileged, so its own end is refused and nothing is written.
#[test]
fn test_hwk28_pin_hash_only_to_a_root_peer() {
    // SAFETY: `geteuid()` takes no arguments and never fails.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let (mut client, mut server) = UnixStream::pair().unwrap();
    let hash = soos_protocol::key_relay::KeyPinHash {
        version: CURRENT_VERSION,
        request_id: [7; 32],
        platform_x: [1; 32],
        platform_y: [2; 32],
        pin_hash_enc: [3; 32],
    };
    let deadline = pam_soos::ipc::ExchangeDeadline::start(500);
    let refused = pam_soos::ipc::send_key_pin_hash(&mut client, 0, &hash, deadline);
    assert!(matches!(
        refused,
        Err(pam_soos::ipc::IpcError::UntrustedDaemon { .. })
    ));
    drop(client);
    let mut got = Vec::new();
    server.read_to_end(&mut got).unwrap();
    assert!(got.is_empty(), "nothing reaches a non-root peer");
}

/// Outside the test feature the relay expects root whatever `daemon_uid` says, so against
/// this unprivileged mock daemon the PIN hash is never sent.
#[cfg(not(feature = "test-daemon-uid"))]
#[test]
fn test_hwk28_production_relay_refuses_a_non_root_daemon() {
    // SAFETY: `geteuid()` takes no arguments and never fails.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let mut recorder = Recorder::new(Some(PIN));
    let (code, seen, _) = run(Script::Honest, &mut recorder);
    assert_eq!(code, PamResultCode::PAM_IGNORE);
    assert!(
        !seen.pin_hash,
        "the PIN hash never reaches a non-root daemon end"
    );
    assert_eq!(
        pam_soos::ipc::relay_peer_uid(&PamConfig {
            daemon_uid: 1234,
            ..Default::default()
        }),
        0
    );
}

/// HWK32 (review MAJOR-2): the key PIN prompt is opt-in per PAM stack (`key_pin`), off by
/// default: a lock screen that answers every hidden prompt with the login password never
/// prompts, never relays and never spends a key retry; the module returns `PAM_IGNORE`.
#[test]
fn test_hwk32_without_key_pin_the_module_never_prompts_nor_relays() {
    assert!(!PamConfig::default().key_pin, "off by default");
    let mut recorder = Recorder::new(Some(PIN));
    let (code, seen, _) = run_with(Script::Honest, &mut recorder, false);
    assert_eq!(code, PamResultCode::PAM_IGNORE);
    assert!(recorder.prompts.is_empty(), "no PIN prompt");
    assert!(!seen.pin_hash, "nothing relayed");
}

/// HWK32: `key_pin` is a bare flag argument; anything else is not it.
#[test]
fn test_hwk32_key_pin_argument_is_a_bare_flag() {
    use std::ffi::CString;
    let parse = |args: &[&str]| {
        let owned: Vec<CString> = args.iter().map(|a| CString::new(*a).unwrap()).collect();
        pam_soos::config::parse_cstrs_with_warnings(owned.iter().map(CString::as_c_str))
    };
    let (config, warnings) = parse(&["key_pin"]);
    assert!(config.key_pin);
    assert!(warnings.is_empty());
    for other in ["key_pin=1", "key_pin=yes", "keypin", "KEY_PIN"] {
        let (config, warnings) = parse(&[other]);
        assert!(!config.key_pin, "{other}");
        assert!(!warnings.is_empty(), "{other} is reported");
    }
    let (config, _) = parse(&["timeout_ms=5000"]);
    assert!(!config.key_pin);
}
