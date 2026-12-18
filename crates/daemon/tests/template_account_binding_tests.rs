//! GitHub #499 (BSTO-01): the daemon refuses a template whose recorded account no longer owns
//! the UID (account deleted, UID reused by another account) before any match, answering
//! `Unavailable` so that PAM falls back to the password (`PAM_IGNORE`). A template written
//! before the binding (no account name) keeps its *binding* behaviour and the account-binding
//! check ([`check_template_account`]) itself still never triggers a lookup for it.
//!
//! Contract migration (security review 2026-11-10, PSTKB-01 / GitHub #579, batch 9 /
//! GitHub #486): since that batch, step 8b''' of the dispatcher also classifies the shadow
//! password lock of the account that owns `uid_hint`, so that `passwd -l` is honoured even
//! for a template enrolled before the account binding of GitHub #499. For an *unbound*
//! template this now costs exactly one account-name lookup (there is no recorded name to
//! classify against, so the owning account must be resolved first); a *bound* template's
//! recorded name is reused and triggers none. `test_bsto01_unbound_template_keeps_its_behaviour_without_lookup`
//! was updated (not weakened: the assertion count moved from 0 to 1, with a comment
//! explaining why) to reflect this intentional, documented latency change, matching the
//! budget in `AI/architect_spec_face_service_scope.md` §5.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::RwLock;

use soos_biometric_store::{
    AccountBinding, BiometricStore, BiometricTemplate, MasterKey as BioMasterKey,
};
use soos_camera_v4l::{CameraConfigBuilder, CameraManager, MockCameraManager, PixelFormat};
use soos_daemon::account_binding::{
    check_template_account, AccountNameFn, ACCOUNT_LOOKUP_TIMEOUT_MS,
};
use soos_daemon::config::DispatcherConfig;
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_daemon::pipeline::{PipelineComponents, EMBEDDING_MODEL_ID};
use soos_evidence_store::{EvidenceConfig, EvidenceStore, MasterKey as EvMasterKey};
use soos_inference_ort::{MockEmbeddingExtractor, MockFaceDetector, MockPadDetector};
use soos_policy::{AuthorizationEngine, RateLimitConfig, RateLimiter, ThresholdConfig};
use soos_protocol::codec::{decode, encode};
use soos_protocol::types::{ReasonClass, Request, RequestKind, Response, Verdict, CURRENT_VERSION};
use soos_vision::{VisionPipeline, VisionPipelineConfig};

fn lookup_alice(_uid: u32) -> Result<Option<String>, String> {
    Ok(Some("alice".to_string()))
}

fn lookup_bob(_uid: u32) -> Result<Option<String>, String> {
    Ok(Some("bob".to_string()))
}

fn lookup_none(_uid: u32) -> Result<Option<String>, String> {
    Ok(None)
}

fn lookup_error(_uid: u32) -> Result<Option<String>, String> {
    Err("nss backend unavailable".to_string())
}

/// Serializes the tests of this file. They share `UNBOUND_LOOKUPS` and the process-wide
/// account-lookup slot pool (`MAX_ACCOUNT_LOOKUPS_IN_FLIGHT`), and the 250 ms lookup bound:
/// run concurrently, the slow-lookup test holds a slot for 650 ms and the other suites add
/// load, so a lookup could miss its bound and the counted lookup could be skipped (an
/// intermittent `before + 1` failure). Test setup only: no assertion changes.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

static UNBOUND_LOOKUPS: AtomicUsize = AtomicUsize::new(0);

fn lookup_counting(_uid: u32) -> Result<Option<String>, String> {
    UNBOUND_LOOKUPS.fetch_add(1, Ordering::SeqCst);
    Ok(Some("bob".to_string()))
}

fn lookup_slow(_uid: u32) -> Result<Option<String>, String> {
    std::thread::sleep(Duration::from_millis(ACCOUNT_LOOKUP_TIMEOUT_MS + 400));
    Ok(Some("alice".to_string()))
}

struct Fixture {
    dispatcher: Arc<ConnectionDispatcher>,
    camera: Arc<MockCameraManager>,
    sock_path: PathBuf,
    uid: u32,
    _temp: tempfile::TempDir,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.camera.stop();
    }
}

/// A dispatcher whose store holds a matching template for the current UID, recorded for
/// `account` (`None`: a template written before the binding), resolving UIDs with `lookup`.
async fn fixture(account: Option<&str>, lookup: AccountNameFn) -> Fixture {
    let temp = tempdir().unwrap();
    let sock_path = temp.path().join("daemon.sock");
    let bio_store = Arc::new(
        BiometricStore::new(
            temp.path().join("biometrics"),
            BioMasterKey::generate().unwrap(),
        )
        .unwrap(),
    );
    let ev_dir = temp.path().join("evidence");
    std::fs::create_dir_all(&ev_dir).unwrap();
    let evidence_store = Arc::new(EvidenceStore::new(
        EvidenceConfig {
            enabled: false,
            base_dir: ev_dir,
            retention_days: 7,
            daily_cap_per_uid: 3,
            key_path: temp.path().join("evidence.key"),
        },
        EvMasterKey::generate().unwrap(),
    ));

    let camera = Arc::new(MockCameraManager::new(
        CameraConfigBuilder::new()
            .device_path("/dev/null")
            .resolution(320, 240)
            .fps(30)
            .idle_timeout(Duration::from_secs(60))
            .format(PixelFormat::Rgb24)
            .warmup_frames(0)
            .build(),
    ));
    let mut frame = None;
    for _ in 0..100 {
        if let Some(f) = camera.latest_frame() {
            frame = Some(f);
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let frame = frame.expect("mock camera frame");

    let vision = Arc::new(VisionPipeline::new(
        Arc::new(MockFaceDetector::new_centered_face(640, 480, 0.95)),
        Arc::new(MockPadDetector::new_live()),
        Arc::new(MockEmbeddingExtractor::new(512)),
        VisionPipelineConfig {
            min_face_confidence: 0.70,
            match_threshold: 0.45,
            pad_threshold: 0.80,
            target_width: 112,
            target_height: 112,
            // GitHub #632: the mock detector's centered box is sized for a 640x480
            // frame while this fixture's mock camera captures a smaller one; the
            // PAD-context-scale gate is unrelated to what this test exercises.
            min_pad_context_scale: 0.0,
            ..Default::default()
        },
    ));
    let enrolled = vision
        .process_frame(&frame)
        .unwrap()
        .embedding
        .as_slice()
        .to_vec();

    let uid = nix::unistd::getuid().as_raw();
    let mut template = BiometricTemplate::new(
        uid,
        EMBEDDING_MODEL_ID.into(),
        "2.0.0".into(),
        1,
        zeroize::Zeroizing::new(enrolled),
    )
    .unwrap();
    if let Some(name) = account {
        template = template.with_account(name).unwrap();
    }
    bio_store.enroll(&template).unwrap();

    let policy = Arc::new(RwLock::new(AuthorizationEngine::with_rate_limiter(
        ThresholdConfig::default(),
        RateLimiter::new(RateLimitConfig::new(10, 60_000_000_000)),
    )));
    let components =
        PipelineComponents::new(camera.clone(), vision, bio_store, evidence_store, policy);

    let health = Arc::new(HealthState::new());
    health.set_socket_ready(true);
    health.set_camera_ready(camera.is_ready());
    health.set_models_verified(true);

    let dispatcher = ConnectionDispatcher::with_pipeline(
        DispatcherConfig {
            max_concurrent_connections: 8,
            connection_timeout: Duration::from_secs(5),
            enforce_active_session: false,
            logind_sessions_dir: PathBuf::from("/run/systemd/sessions"),
        },
        health,
        components,
    )
    .with_expected_embedding_model(EMBEDDING_MODEL_ID)
    .with_account_name_fn(lookup);

    Fixture {
        dispatcher: Arc::new(dispatcher),
        camera,
        sock_path,
        uid,
        _temp: temp,
    }
}

async fn auth(fx: &Fixture) -> Response {
    let listener = UnixListener::bind(&fx.sock_path).unwrap();
    let disp = fx.dispatcher.clone();
    tokio::spawn(async move {
        if let Ok((stream, _)) = listener.accept().await {
            let _ = disp.handle_connection(stream).await;
        }
    });

    let req = Request {
        version: CURRENT_VERSION,
        kind: RequestKind::Auth,
        request_id: [9u8; 32],
        uid_hint: fx.uid,
        service: "swaylock".into(),
        deadline_monotonic_ns: u64::MAX,
    };
    let mut client = UnixStream::connect(&fx.sock_path).await.unwrap();
    client.write_all(&encode(&req).unwrap()).await.unwrap();
    client.flush().await.unwrap();
    let mut len = [0u8; 4];
    client.read_exact(&mut len).await.unwrap();
    let body_len = u32::from_be_bytes(len) as usize;
    let mut buf = vec![0u8; 4 + body_len];
    buf[..4].copy_from_slice(&len);
    client.read_exact(&mut buf[4..]).await.unwrap();
    decode::<Response>(&buf).unwrap()
}

/// The regression named by the finding: a template recorded for `alice` under a UID that now
/// resolves to `bob` is answered `Unavailable` and no match runs.
#[tokio::test]
async fn test_bsto01_template_of_another_account_is_unavailable() {
    let _serial = SERIAL.lock().await;
    let fx = fixture(Some("alice"), lookup_bob).await;
    let resp = auth(&fx).await;
    assert_eq!(resp.verdict, Verdict::Unavailable);
    assert_eq!(
        resp.reason_class,
        ReasonClass::InternalError,
        "refused before any match (no score, no face verdict)"
    );
}

#[tokio::test]
async fn test_bsto01_template_whose_uid_has_no_account_is_unavailable() {
    let _serial = SERIAL.lock().await;
    let fx = fixture(Some("alice"), lookup_none).await;
    let resp = auth(&fx).await;
    assert_eq!(resp.verdict, Verdict::Unavailable);
    assert_eq!(resp.reason_class, ReasonClass::InternalError);
}

#[tokio::test]
async fn test_bsto01_account_lookup_error_fails_closed() {
    let _serial = SERIAL.lock().await;
    let fx = fixture(Some("alice"), lookup_error).await;
    let resp = auth(&fx).await;
    assert_eq!(resp.verdict, Verdict::Unavailable);
    assert_eq!(resp.reason_class, ReasonClass::InternalError);
}

#[tokio::test]
async fn test_bsto01_template_of_the_current_account_is_matched() {
    let _serial = SERIAL.lock().await;
    let fx = fixture(Some("alice"), lookup_alice).await;
    let resp = auth(&fx).await;
    assert_eq!(resp.verdict, Verdict::Allow);
    assert_eq!(resp.reason_class, ReasonClass::FaceMatch);
}

#[tokio::test]
async fn test_bsto01_unbound_template_keeps_its_behaviour_without_lookup() {
    let _serial = SERIAL.lock().await;
    let before = UNBOUND_LOOKUPS.load(Ordering::SeqCst);
    let fx = fixture(None, lookup_counting).await;
    let resp = auth(&fx).await;
    assert_eq!(resp.verdict, Verdict::Allow);
    assert_eq!(resp.reason_class, ReasonClass::FaceMatch);
    // Contract migration (PSTKB-01 / GitHub #579, batch 9): the account-binding check itself
    // (`check_template_account`) still never looks anything up for an unbound template (the
    // comparison is moot with nothing recorded), but step 8b''' now resolves the owning
    // account once to classify its password lock, so the total moved from 0 to exactly 1 —
    // never 2, confirming the binding check did not regain a lookup it never needed.
    assert_eq!(
        UNBOUND_LOOKUPS.load(Ordering::SeqCst),
        before + 1,
        "a template without an account name now triggers exactly one lookup, for the \
         PSTKB-01 password-lock check; the binding check itself still triggers none"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_bsto01_check_template_account_classifies_and_bounds_the_lookup() {
    let _serial = SERIAL.lock().await;
    assert_eq!(
        check_template_account(Some("alice"), 1000, lookup_alice).await,
        AccountBinding::Bound
    );
    assert_eq!(
        check_template_account(Some("alice"), 1000, lookup_bob).await,
        AccountBinding::Mismatch
    );
    assert_eq!(
        check_template_account(Some("alice"), 1000, lookup_none).await,
        AccountBinding::NoAccount
    );
    assert_eq!(
        check_template_account(Some("alice"), 1000, lookup_error).await,
        AccountBinding::NoAccount
    );
    assert_eq!(
        check_template_account(None, 1000, lookup_error).await,
        AccountBinding::Unbound
    );
    let started = std::time::Instant::now();
    assert_eq!(
        check_template_account(Some("alice"), 1000, lookup_slow).await,
        AccountBinding::NoAccount,
        "a lookup slower than the bound fails closed"
    );
    assert!(
        started.elapsed() < Duration::from_millis(ACCOUNT_LOOKUP_TIMEOUT_MS + 300),
        "the caller does not wait for the slow lookup"
    );
}

#[test]
fn test_bsto01_production_wiring_uses_the_system_account_lookup() {
    let dispatcher_rs = include_str!("../src/dispatcher.rs");
    assert!(
        dispatcher_rs.contains("account_name_fn: system_account_name"),
        "the dispatcher defaults to the system account database"
    );
    assert_eq!(ACCOUNT_LOOKUP_TIMEOUT_MS, 250);
}
