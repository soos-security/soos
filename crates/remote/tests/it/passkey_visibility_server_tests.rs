//! End-to-end contract tests of passkey visibility in `soos-remote::server::serve` (security
//! review 2026-11-10 batch 1, GitHub #478; findings #566 `PPHN-01`, #569 `PPHY-01`, #585
//! `PUID-01`, #608 `RUNL-02`; spec `AI/architect_spec_remote_passkey_visibility.md` §2.2–§2.5;
//! matrix RPV2, RPV4–RPV6, RPV8).
//!
//! Same deterministic harness as `auth_server_tests.rs` (frozen paused clock, scripted logind,
//! raw HTTP/1.1 over the Unix socket in a `TempDir`, WebAuthn ceremonies), plus the Web Push
//! transport spy of `push_server_tests.rs` where a notice is expected. New tests only; no
//! existing test is changed. No network, no logind, no `~/.config`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use crate::common::passkey;

use crate::common::harness;

use crate::common::push;

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use serde_json::Value;
use tokio::net::UnixListener;
use tokio::sync::oneshot;

use harness::*;
use passkey::*;
use push::*;
use soos_remote::config::{AuthConfig, PushConfig, PushPreviews, RemoteConfig, TailscaleLogin};
use soos_remote::push::PushSettings;
use soos_remote::server::{serve, ServerState};
use soos_remote::{
    ACTIVITY_PUSH_MIN_INTERVAL_MS, CREDENTIALS_FILE_NAME, DEFAULT_POLL_INTERVAL_MS,
    ENROLL_CODE_TTL_S, MAX_AUTH_FAILURES, MIN_UNLOCK_INTERVAL_MS, PASSKEY_BASELINE_FILE_NAME,
    PUSH_ACTIVITY_TOPIC, PUSH_STORE_FILE_NAME, UNLOCK_REFUSED_AUDIT_MIN_INTERVAL_MS,
};

const IP_A: &str = "203.0.113.10";
const CODE: &str = "ABCDE12345";
const SUBJECT: &str = "mailto:owner@example.com";

fn assert_result(r: &HttpResponse, status: u16, result: &str) {
    assert_eq!(
        (r.status, r.result_or_body()),
        (status, result.to_string()),
        "expected {status} {result}"
    );
    r.assert_mandatory_headers();
}

fn capture_logs() -> (LogCapture, tracing::subscriber::DefaultGuard) {
    let capture = LogCapture::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(capture.clone())
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);
    (capture, guard)
}

fn lines_with<'a>(text: &'a str, needle: &str) -> Vec<&'a str> {
    text.lines().filter(|l| l.contains(needle)).collect()
}

/// Whether `line` carries the field `name` with `value` (quoted or not).
fn has_field(line: &str, name: &str, value: &str) -> bool {
    line.contains(&format!("{name}=\"{value}\""))
        || line.contains(&format!("{name}={value} "))
        || line.trim_end().ends_with(&format!("{name}={value}"))
}

fn fingerprint(auth: &Authenticator) -> String {
    to_hex(&sha256(&auth.credential_id))[..8].to_string()
}

fn owner_and(devices: &[&Authenticator]) -> Vec<StoredPasskey> {
    let mut list = vec![StoredPasskey::of(&Authenticator::owner())];
    list.extend(devices.iter().map(|a| StoredPasskey::of(a)));
    list
}

/// A Funnel-and-unlock harness with Web Push wired to `transport` (detailed previews).
async fn start_with_push(transport: &FakeTransport) -> Harness {
    start_with_push_in(tempfile::tempdir().unwrap(), transport).await
}

async fn start_with_push_in(dir: tempfile::TempDir, transport: &FakeTransport) -> Harness {
    let frozen = FrozenClock::hold();
    let root = dir.path().to_path_buf();
    let path = root.join("remote.sock");
    let store_path = root.join(CREDENTIALS_FILE_NAME);
    let owner = Authenticator::owner();
    if !store_path.exists() {
        write_store(&store_path, &[StoredPasskey::of(&owner)]);
    }
    let config = RemoteConfig {
        allowed_logins: vec![TailscaleLogin::parse(LOGIN).unwrap()],
        socket_path: path.clone(),
        poll_interval_ms: DEFAULT_POLL_INTERVAL_MS,
        allowed_hosts: Vec::new(),
        allow_unlock: true,
        auth: AuthConfig {
            rp_id: Some(HOST.to_string()),
            allow_funnel: true,
            credentials_path: Some(store_path.clone()),
        },
        alerts: soos_remote::config::AlertsConfig::default(),
        push: PushConfig {
            enabled: true,
            vapid_subject: None,
            socket_path: None,
            previews: PushPreviews::Detailed,
        },
        camera: soos_remote::config::CameraConfig::default(),
        battery: soos_remote::config::BatteryConfig::default(),
        ring: soos_remote::config::RingConfig::default(),
        intruder: soos_remote::config::IntruderConfig::default(),
        offline: soos_remote::config::OfflineConfig::default(),
    };
    let settings = PushSettings {
        store_path: root.join(PUSH_STORE_FILE_NAME),
        subject: SUBJECT.to_string(),
        previews: PushPreviews::Detailed,
        rp_id: HOST.to_string(),
    };
    transport.bind_store(&settings.store_path);
    let source = MockSource::unlocked();
    let clock = TestClock::new();
    let clock_fn = Arc::clone(&clock);
    let state = ServerState::new(config, UID, source.clone())
        .with_unix_clock(Arc::new(move || clock_fn.now_ms()))
        .with_credentials_path(store_path.clone())
        .with_file_owner_uid(own_uid())
        .with_push(settings, transport.transport());
    let listener = UnixListener::bind(&path).unwrap();
    let (tx, rx) = oneshot::channel::<()>();
    let server = tokio::spawn(serve(listener, Arc::new(state), async move {
        let _ = rx.await;
    }));
    settle().await;
    let h = Harness {
        dir: root,
        _dir: dir,
        path,
        store_path,
        owner,
        source,
        clock,
        shutdown: Some(tx),
        server: Some(server),
        _frozen: frozen,
        secrets: Mutex::new(Vec::new()),
        tailnet_cookie: Mutex::new(None),
    };
    // Setup (GitHub #751): with `rp_id` configured the state-changing tailnet routes need a
    // web session, so the tailnet caller of this suite signs in once, as the web app does.
    h.sign_in_tailnet().await;
    h
}

/// Subscribes one Apple endpoint with keys `ua` from the tailnet (push must be active).
async fn subscribe_one(h: &Harness, ua: &UaFixture) {
    let view = h.get("/api/push").await;
    assert_eq!(view.json()["state"], "active", "push active");
    let r = h
        .send(
            &Via::Tailnet,
            "POST",
            "/api/push/subscribe",
            &[("X-Soos-Action", "push-subscribe"), ("Origin", ORIGIN)],
            Some(&subscribe_body(&apple_endpoint(1), ua)),
        )
        .await;
    assert_result(&r, 200, "subscribed");
}

/// The decrypted payloads of every activity notice the transport saw.
fn activity_payloads(t: &FakeTransport, ua: &UaFixture) -> Vec<Value> {
    t.calls_with_topic(PUSH_ACTIVITY_TOPIC)
        .iter()
        .map(|call| decrypt_json(&call.request.body, ua))
        .collect()
}

/// A wrong-signature unlock assertion over an unknown challenge (a counted failure).
fn rejected_unlock_body(h: &Harness) -> String {
    let fake_challenge = b64url(&[0x5a; 32]);
    let owner = h.owner.clone();
    h.assertion(
        &owner,
        &fake_challenge,
        owner.flags(),
        0,
        Some(&OWNER_HANDLE),
    )
}

// ---------------------------------------------------------------------------------------
// RPV5 — GET /api/passkeys
// ---------------------------------------------------------------------------------------

/// RPV5 (PPHY-01): `GET /api/passkeys` lists every stored passkey in store order with its
/// number, registration time, backup class and fingerprint, and nothing else; it is
/// authenticated (an anonymous Funnel caller is `403 login_required`), `GET|HEAD` only, never
/// reads logind and never returns a credential id, key, handle or transport.
#[tokio::test(start_paused = true)]
async fn test_rpv_passkeys_route_lists_every_passkey() {
    let device = Authenticator::device(0x61, b"listed-device-credential");
    let mut stored = owner_and(&[&device]);
    stored[1].created_unix_s = 1_700_000_123;
    let h = Harness::start_with(Options {
        store: StoreSetup::Passkeys(stored),
        ..Options::funnel()
    })
    .await;

    let r = h.get("/api/passkeys").await;
    assert_eq!(r.status, 200);
    r.assert_mandatory_headers();
    r.assert_json_body();
    let v = r.json();
    let keys: BTreeSet<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(keys, ["passkeys"].into_iter().collect());
    let list = v["passkeys"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    for entry in list {
        let keys: BTreeSet<&str> = entry
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            ["backup", "created_unix_s", "fingerprint", "number"]
                .into_iter()
                .collect()
        );
    }
    assert_eq!(list[0]["number"], 1);
    assert_eq!(list[0]["created_unix_s"], 1_700_000_000u64);
    assert_eq!(list[0]["backup"], "synced");
    assert_eq!(list[0]["fingerprint"], fingerprint(&h.owner));
    assert_eq!(list[1]["number"], 2);
    assert_eq!(list[1]["created_unix_s"], 1_700_000_123u64);
    assert_eq!(list[1]["backup"], "device_bound");
    assert_eq!(list[1]["fingerprint"], fingerprint(&device));
    let body = String::from_utf8_lossy(&r.body).into_owned();
    for secret in [
        h.owner.credential_id_b64(),
        device.credential_id_b64(),
        b64url(&h.owner.public_key()),
        b64url(&OWNER_HANDLE),
        to_hex(&device.credential_id),
    ] {
        assert!(!body.contains(&secret), "the list leaks passkey material");
    }
    assert!(!body.contains("transports") && !body.contains("sign_count"));

    assert_eq!(
        h.send(&Via::Tailnet, "HEAD", "/api/passkeys", &[], None)
            .await
            .status,
        200
    );
    let r = h
        .send(&Via::Tailnet, "POST", "/api/passkeys", &[], None)
        .await;
    assert_eq!(r.status, 405);
    assert_eq!(r.header("allow"), Some("GET, HEAD"));

    let anonymous = Via::funnel(IP_A);
    assert_result(
        &h.get_via(&anonymous, "/api/passkeys").await,
        403,
        "login_required",
    );
    let session = h.session(IP_A).await;
    let r = h.get_via(&session, "/api/passkeys").await;
    assert_eq!(r.status, 200);
    assert_eq!(r.json()["passkeys"].as_array().unwrap().len(), 2);
    assert_eq!(h.source.reads(), 0, "no logind read");
}

/// RPV5: without a store file the list is empty; an unreadable store answers
/// `503 store_unavailable`.
#[tokio::test(start_paused = true)]
async fn test_rpv_passkeys_route_empty_and_unavailable() {
    let h = Harness::start_with(Options {
        store: StoreSetup::Absent,
        ..Options::passkeys()
    })
    .await;
    let r = h.get("/api/passkeys").await;
    assert_eq!(r.status, 200);
    assert_eq!(r.json(), serde_json::json!({"passkeys": []}));
    write_file_mode(&h.store_path, b"{not json", 0o600);
    assert_result(&h.get("/api/passkeys").await, 503, "store_unavailable");
}

// ---------------------------------------------------------------------------------------
// RPV6 — attributed audit lines
// ---------------------------------------------------------------------------------------

/// RPV6 (PPHN-01, RUNL-02): the login, unlock, registration and lock audit lines carry the
/// path class and (for passkey actions) the 8-hex credential fingerprint, and nothing else
/// that identifies the caller.
#[tokio::test(start_paused = true)]
async fn test_rpv_audit_lines_carry_path_and_fingerprint() {
    let h = Harness::start_with(Options::funnel()).await;
    // Setup (GitHub #751): the tailnet lock below needs a tailnet web session, opened before
    // the capture so that the audit lines counted here are the test's own.
    h.sign_in_tailnet().await;
    let (capture, _guard) = capture_logs();
    let owner = h.owner.clone();
    let owner_fp = fingerprint(&owner);

    h.source.set_locked();
    let session = h.session(IP_A).await;
    assert_eq!(h.unlock_with(&session, &owner).await.status, 202);
    h.advance_ms(MIN_UNLOCK_INTERVAL_MS).await;
    h.source.set_locked();
    assert_eq!(h.unlock_with(&Via::Tailnet, &owner).await.status, 202);

    h.write_code(CODE, h.now_unix_s() + ENROLL_CODE_TTL_S);
    let device = Authenticator::device(0x62, b"audited-device-credential");
    let (_, r) = h.register(&device, CODE).await;
    assert_result(&r, 200, "registered");

    h.source.set_unlocked();
    assert_result(&h.lock(&[]).await, 202, "lock_requested");

    let text = capture.text();
    let login = lines_with(&text, "remote login accepted");
    assert_eq!(login.len(), 1, "{text}");
    assert!(login[0].contains("INFO"), "{}", login[0]);
    assert!(has_field(login[0], "path", "funnel"), "{}", login[0]);
    assert!(has_field(login[0], "credential", &owner_fp), "{}", login[0]);

    let unlock = lines_with(&text, "remote unlock requested");
    assert_eq!(unlock.len(), 2, "{text}");
    assert!(has_field(unlock[0], "path", "funnel"), "{}", unlock[0]);
    assert!(has_field(unlock[1], "path", "tailnet"), "{}", unlock[1]);
    for line in &unlock {
        assert!(line.contains("INFO"), "{line}");
        assert!(has_field(line, "credential", &owner_fp), "{line}");
    }

    let registered = lines_with(&text, "passkey registered");
    assert_eq!(registered.len(), 1, "{text}");
    assert!(
        has_field(registered[0], "path", "tailnet"),
        "{}",
        registered[0]
    );
    assert!(
        has_field(registered[0], "credential", &fingerprint(&device)),
        "{}",
        registered[0]
    );

    let lock = lines_with(&text, "remote lock requested");
    assert_eq!(lock.len(), 1, "{text}");
    assert!(lock[0].contains("INFO"), "{}", lock[0]);
    assert!(has_field(lock[0], "path", "tailnet"), "{}", lock[0]);

    for forbidden in [
        owner.credential_id_b64(),
        to_hex(&owner.credential_id),
        device.credential_id_b64(),
        to_hex(&device.credential_id),
        b64url(&OWNER_HANDLE),
        LOGIN.to_string(),
        IP_A.to_string(),
        SESSION_ID.to_string(),
    ] {
        assert!(!text.contains(&forbidden), "the log leaks {forbidden}");
    }
}

/// RPV6 (RUNL-02): a counted unlock refusal leaves a `WARN remote unlock refused` line with
/// the path (at most one per `UNLOCK_REFUSED_AUDIT_MIN_INTERVAL_MS`), the failure that starts
/// the lockout leaves exactly one `WARN remote unlock locked out` line, and no refusal is
/// ever audited as `remote unlock requested`.
#[tokio::test(start_paused = true)]
async fn test_rpv_unlock_refusals_and_lockout_are_audited() {
    let (capture, _guard) = capture_logs();
    let h = Harness::start_with(Options::passkeys()).await;
    h.source.set_locked();

    let body = rejected_unlock_body(&h);
    assert_result(
        &h.post_unlock(&Via::Tailnet, Some(&body)).await,
        403,
        "passkey_rejected",
    );
    assert_result(
        &h.post_unlock(&Via::Tailnet, Some(&body)).await,
        403,
        "passkey_rejected",
    );
    let text = capture.text();
    let refused = lines_with(&text, "remote unlock refused");
    assert_eq!(refused.len(), 1, "rate gated: {text}");
    assert!(refused[0].contains("WARN"), "{}", refused[0]);
    assert!(has_field(refused[0], "path", "tailnet"), "{}", refused[0]);

    h.advance_ms(UNLOCK_REFUSED_AUDIT_MIN_INTERVAL_MS).await;
    assert_result(
        &h.post_unlock(&Via::Tailnet, Some("{\"id\":1}")).await,
        400,
        "bad_request",
    );
    assert_eq!(
        lines_with(&capture.text(), "remote unlock refused").len(),
        2
    );
    assert!(lines_with(&capture.text(), "remote unlock locked out").is_empty());

    // Failures 4 and 5 (the fifth starts the lockout), then refusals at the lockout gate.
    for _ in 3..MAX_AUTH_FAILURES {
        assert_result(
            &h.post_unlock(&Via::Tailnet, Some(&body)).await,
            403,
            "passkey_rejected",
        );
    }
    for _ in 0..3 {
        assert_result(
            &h.post_unlock(&Via::Tailnet, Some(&body)).await,
            429,
            "rate_limited",
        );
    }
    let text = capture.text();
    let locked = lines_with(&text, "remote unlock locked out");
    assert_eq!(locked.len(), 1, "on the transition only: {text}");
    assert!(locked[0].contains("WARN"), "{}", locked[0]);
    assert!(has_field(locked[0], "path", "tailnet"), "{}", locked[0]);
    assert_eq!(
        lines_with(&text, "remote unlock refused").len(),
        2,
        "{text}"
    );
    h.advance_ms(UNLOCK_REFUSED_AUDIT_MIN_INTERVAL_MS).await;
    assert_result(
        &h.post_unlock(&Via::Tailnet, Some(&body)).await,
        429,
        "rate_limited",
    );
    assert_eq!(
        lines_with(&capture.text(), "remote unlock refused").len(),
        3
    );
    assert!(!capture.text().contains("remote unlock requested"));
    assert!(h.source.unlock_ids().is_empty());
}

// ---------------------------------------------------------------------------------------
// RPV2 / RPV4 / RPV8 — passkey-set notices and remote unlock notices
// ---------------------------------------------------------------------------------------

/// RPV2, RPV4 (PUID-01 regression): a passkey planted by a direct write of the store file
/// while the service runs is reported by the first request that reads the store (here an
/// anonymous Funnel page load): one `WARN passkey set changed` line and one activity notice
/// to every subscription; further requests report nothing.
#[tokio::test(start_paused = true)]
async fn test_rpv_direct_store_edit_pushes_one_notice() {
    let (capture, _guard) = capture_logs();
    let t = FakeTransport::new();
    let h = start_with_push(&t).await;
    let ua = UaFixture::new(1);
    subscribe_one(&h, &ua).await;
    assert!(lines_with(&capture.text(), "passkey set changed").is_empty());

    let planted = Authenticator::device(0x63, b"planted-by-a-script");
    write_store(&h.store_path, &owner_and(&[&planted]));
    assert_eq!(h.get_via(&Via::funnel(IP_A), "/").await.status, 200);
    h.step_ms(500, 5_000).await;
    let notices = activity_payloads(&t, &ua);
    assert_eq!(notices.len(), 1, "one notice");
    assert_eq!(notices[0]["soos"]["kind"], "activity");
    assert_eq!(notices[0]["soos"]["passkeys_added"], 1);
    assert_eq!(notices[0]["soos"]["passkeys_removed"], 0);
    assert_eq!(notices[0]["soos"]["funnel_unlocks"], 0);
    assert_eq!(notices[0]["notification"]["body"], "A passkey was added");

    let text = capture.text();
    let changed = lines_with(&text, "passkey set changed");
    assert_eq!(changed.len(), 1, "{text}");
    assert!(changed[0].contains("WARN"), "{}", changed[0]);
    assert!(has_field(changed[0], "added", "1"), "{}", changed[0]);
    assert!(has_field(changed[0], "removed", "0"), "{}", changed[0]);

    assert_eq!(h.get_via(&Via::funnel(IP_A), "/").await.status, 200);
    assert_eq!(h.get("/api/passkeys").await.status, 200);
    h.step_ms(500, ACTIVITY_PUSH_MIN_INTERVAL_MS + 5_000).await;
    assert_eq!(activity_payloads(&t, &ua).len(), 1, "reported once");
    assert_eq!(lines_with(&capture.text(), "passkey set changed").len(), 1);
}

/// RPV2, RPV4 (PPHY-01 regression): a passkey registered through the tailnet ceremony is
/// pushed to the existing subscriptions without any further request.
#[tokio::test(start_paused = true)]
async fn test_rpv_registration_pushes_passkey_added() {
    let t = FakeTransport::new();
    let h = start_with_push(&t).await;
    let ua = UaFixture::new(2);
    subscribe_one(&h, &ua).await;
    h.write_code(CODE, h.now_unix_s() + ENROLL_CODE_TTL_S);
    let device = Authenticator::device(0x64, b"registered-from-a-phone");
    let (_, r) = h.register(&device, CODE).await;
    assert_result(&r, 200, "registered");
    h.step_ms(500, 5_000).await;
    let notices = activity_payloads(&t, &ua);
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0]["soos"]["passkeys_added"], 1);
}

/// RPV2: a change made while the service was stopped is reported at start, before any
/// request (a `WARN passkey set changed` line).
#[tokio::test(start_paused = true)]
async fn test_rpv_change_while_stopped_is_reported_at_start() {
    let (capture, _guard) = capture_logs();
    let dir = tempfile::tempdir().unwrap();
    let owner = Authenticator::owner();
    let planted = Authenticator::device(0x65, b"planted-while-stopped");
    write_store(
        &dir.path().join(CREDENTIALS_FILE_NAME),
        &owner_and(&[&planted]),
    );
    write_file_mode(
        &dir.path().join(PASSKEY_BASELINE_FILE_NAME),
        format!(
            "{{\"version\":1,\"seen\":[\"{}\"]}}",
            to_hex(&sha256(&owner.credential_id))
        )
        .as_bytes(),
        0o600,
    );
    let t = FakeTransport::new();
    let _h = start_with_push_in(dir, &t).await;
    let text = capture.text();
    let changed = lines_with(&text, "passkey set changed");
    assert_eq!(changed.len(), 1, "{text}");
    assert!(has_field(changed[0], "added", "1"), "{}", changed[0]);
}

/// RPV8 (PPHN-01, PPHN-02): every accepted Funnel unlock sends one activity notice to every
/// subscription (merged within `ACTIVITY_PUSH_MIN_INTERVAL_MS`); a tailnet unlock and a
/// Funnel login alone send none.
#[tokio::test(start_paused = true)]
async fn test_rpv_funnel_unlock_pushes_an_activity_notice() {
    let t = FakeTransport::new();
    let h = start_with_push(&t).await;
    let ua = UaFixture::new(3);
    subscribe_one(&h, &ua).await;
    let owner = h.owner.clone();

    h.source.set_locked();
    assert_eq!(h.unlock_with(&Via::Tailnet, &owner).await.status, 202);
    let session = h.session(IP_A).await;
    h.step_ms(500, 5_000).await;
    assert!(
        activity_payloads(&t, &ua).is_empty(),
        "tailnet unlock and login: none"
    );

    h.source.set_locked();
    assert_eq!(h.unlock_with(&session, &owner).await.status, 202);
    h.step_ms(500, 5_000).await;
    let notices = activity_payloads(&t, &ua);
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0]["soos"]["funnel_unlocks"], 1);
    assert_eq!(notices[0]["soos"]["passkeys_added"], 0);
    assert_eq!(
        notices[0]["notification"]["body"],
        "PC unlocked over the Internet"
    );

    // Two more Funnel unlocks inside the interval: one merged notice once it has passed.
    for _ in 0..2 {
        h.advance_ms(MIN_UNLOCK_INTERVAL_MS).await;
        h.source.set_locked();
        assert_eq!(h.unlock_with(&session, &owner).await.status, 202);
    }
    h.step_ms(500, 10_000).await;
    assert_eq!(activity_payloads(&t, &ua).len(), 1, "spaced");
    h.step_ms(1_000, ACTIVITY_PUSH_MIN_INTERVAL_MS).await;
    let notices = activity_payloads(&t, &ua);
    assert_eq!(notices.len(), 2, "merged");
    assert_eq!(notices[1]["soos"]["funnel_unlocks"], 2);
}
