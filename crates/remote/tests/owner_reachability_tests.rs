//! Contract tests of security review batch 5 (GitHub #482): the companion stays reachable for
//! its owner under load (ADR 2026-11-20 "Owner Reachability of `soos-remote` Under Load"; spec
//! `AI/architect_spec_remote_owner_reachability.md`; matrix ROR1–ROR9).
//!
//! - #600 `RHTTP-01`: anonymous served Funnel responses release their permits and linger at
//!   most 100 ms; one client hint holds at most two anonymous connections;
//! - #614 `RWAN-01`: the Funnel limiter key and the Funnel unlock and camera-view pools are
//!   per web session;
//! - #615 `RWEB-01`: cross-site reads of the API are refused; tailnet and Funnel event
//!   streams have separate caps;
//! - #641 `XDOS-02`: a login with the same passkey takes over its least recently used session
//!   idle for a minute when the table is full; sessions of another passkey are never evicted.
//!
//! Same deterministic harness as `auth_server_tests.rs` (frozen paused clock; `tests/common`).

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

#[path = "common/passkey.rs"]
mod passkey;

#[path = "common/harness.rs"]
mod harness;

use tokio::time::Instant;

use harness::*;
use passkey::*;
use soos_remote::auth::{AuthState, Capacity, CapacityError, LimitKey};
use soos_remote::challenge::{ChallengeBinding, ChallengeError, ChallengePurpose, ChallengeStore};
use soos_remote::config::TailscaleLogin;
use soos_remote::http::{Method, RequestHead};
use soos_remote::identity::{client_hint, ClientHint, PathClass, TailnetCaller};
use soos_remote::routes::{check_read_fetch_metadata, route, CsrfError, Route};
use soos_remote::websession::{Touch, WebSessionError, WebSessionStore};
use soos_remote::{
    CHALLENGE_BYTES, MAX_ANONYMOUS_FUNNEL_CONNECTIONS, MAX_ANONYMOUS_FUNNEL_CONNECTIONS_PER_HINT,
    MAX_AUTH_FAILURES, MAX_CONNECTIONS, MAX_FUNNEL_SSE_STREAMS, MAX_PENDING_CHALLENGES,
    MAX_PENDING_FUNNEL_CAMERA_CHALLENGES, MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES, MAX_SSE_STREAMS,
    MAX_WEB_SESSIONS, SESSION_TOKEN_BYTES, WEB_SESSION_EVICT_IDLE_MS, WEB_SESSION_IDLE_MS,
};

const IP_A: &str = "203.0.113.10";
const IP_B: &str = "203.0.113.20";
const IP_C: &str = "203.0.113.30";
const IP_D: &str = "203.0.113.40";

/// The longest virtual time an anonymous served Funnel response may keep its global connection
/// permit; an independent copy of `soos_remote::FUNNEL_REFUSAL_LINGER_MS` (100 ms).
const ANONYMOUS_LINGER_BOUND_MS: u64 = 100;

fn assert_result(r: &HttpResponse, status: u16, result: &str) {
    assert_eq!(
        (r.status, r.result_or_body()),
        (status, result.to_string()),
        "expected {status} {result}"
    );
    r.assert_mandatory_headers();
}

fn hint(ip: &str) -> ClientHint {
    client_hint(&[("x-forwarded-for", ip.as_bytes())])
}

fn token(n: u8) -> [u8; SESSION_TOKEN_BYTES] {
    [n; SESSION_TOKEN_BYTES]
}

fn bytes(n: u32) -> [u8; CHALLENGE_BYTES] {
    let mut out = [0u8; CHALLENGE_BYTES];
    out[..4].copy_from_slice(&n.to_be_bytes());
    out[31] = 0x5a;
    out
}

// ---------------------------------------------------------------------------------------
// #600 RHTTP-01
// ---------------------------------------------------------------------------------------

/// ROR1 (#600): one client hint holds at most `MAX_ANONYMOUS_FUNNEL_CONNECTIONS_PER_HINT`
/// anonymous connections, the global cap still holds across hints, a dropped permit frees its
/// hint slot, and the permit's `Debug` names no address.
#[test]
fn test_ror1_anonymous_connections_are_capped_per_hint() {
    assert_eq!(MAX_ANONYMOUS_FUNNEL_CONNECTIONS_PER_HINT, 2);
    assert_eq!(MAX_ANONYMOUS_FUNNEL_CONNECTIONS, 4);
    let capacity = Capacity::new();
    let a = hint(IP_A);
    let b = hint(IP_B);
    let mut held_a = Vec::new();
    for _ in 0..MAX_ANONYMOUS_FUNNEL_CONNECTIONS_PER_HINT {
        held_a.push(capacity.enter_anonymous_from(a).expect("hint A permit"));
    }
    assert!(
        matches!(capacity.enter_anonymous_from(a), Err(CapacityError::Busy)),
        "a third connection of one hint is refused"
    );
    let first_b = capacity
        .enter_anonymous_from(b)
        .expect("hint B is not blocked by A");
    let second_b = capacity
        .enter_anonymous_from(b)
        .expect("hint B second permit");
    assert!(
        matches!(
            capacity.enter_anonymous_from(hint(IP_C)),
            Err(CapacityError::Busy)
        ),
        "the global cap still holds"
    );
    assert!(!format!("{first_b:?}").contains("203.0.113"));
    drop(held_a.pop());
    let again = capacity
        .enter_anonymous_from(a)
        .expect("a dropped permit frees its hint slot and its global slot");
    drop((again, held_a, first_b, second_b));
    let mut unknown = Vec::new();
    for _ in 0..MAX_ANONYMOUS_FUNNEL_CONNECTIONS_PER_HINT {
        unknown.push(
            capacity
                .enter_anonymous_from(ClientHint::UNKNOWN)
                .expect("unknown hint"),
        );
    }
    assert!(
        matches!(
            capacity.enter_anonymous_from(ClientHint::UNKNOWN),
            Err(CapacityError::Busy)
        ),
        "requests without a client address share one hint"
    );
}

/// ROR2 (#600, the review's regression test; caveat `G202-02`): served anonymous Funnel
/// responses (`GET /app.js`, 94 KB) whose client keeps the socket open hold neither an
/// anonymous nor a Funnel permit, so every one of 12 is served and the owner's login options
/// from another address are answered at once; their global permits are released within
/// `ANONYMOUS_LINGER_BOUND_MS`, so the tailnet is served too.
#[tokio::test(start_paused = true)]
async fn test_ror2_anonymous_served_responses_release_permits_before_the_linger() {
    let h = Harness::start_with(Options::funnel()).await;
    let mut held = Vec::new();
    for i in 0..12 {
        let via = Via::funnel(&format!("198.51.100.{}", i + 1));
        let mut c = h.hold(&via, "GET", "/app.js", &[], None).await;
        let r = c.response_now().await.expect("served at once");
        assert_eq!(r.status, 200, "anonymous request {i} served");
        held.push(c);
    }
    let r = h.login_options(&Via::funnel(IP_D)).await;
    assert_eq!(
        r.status,
        200,
        "the owner's login is not starved: {}",
        r.result_or_body()
    );
    h.advance_ms(ANONYMOUS_LINGER_BOUND_MS).await;
    let mut more = Vec::new();
    for i in 0..MAX_CONNECTIONS - 2 {
        let via = Via::funnel(&format!("198.51.101.{}", i + 1));
        let mut c = h.hold(&via, "GET", "/", &[], None).await;
        let r = c.response_now().await.expect("served at once");
        assert_eq!(
            r.status, 200,
            "global permits were released after the linger"
        );
        more.push(c);
    }
    h.advance_ms(ANONYMOUS_LINGER_BOUND_MS).await;
    assert_eq!(h.get_via(&Via::Tailnet, "/api/status").await.status, 200);
    drop((held, more));
}

// ---------------------------------------------------------------------------------------
// #614 RWAN-01
// ---------------------------------------------------------------------------------------

/// ROR3 (#614): limiter windows are per web session; a session's failures never lock another
/// session; the windows of sessions that left the store are dropped (at most
/// `MAX_WEB_SESSIONS` kept) and a session not in the store never gets one.
#[test]
fn test_ror3_funnel_limiter_is_per_session_and_bounded() {
    let now = Instant::now();
    let mut auth = AuthState::new(None);
    let a = sha256(&token(1));
    let b = sha256(&token(2));
    auth.sessions.create(now, token(1), [7; 32]).unwrap();
    auth.sessions.create(now, token(2), [7; 32]).unwrap();
    for _ in 0..MAX_AUTH_FAILURES {
        auth.record_failure(LimitKey::FunnelSession(a), now, &[]);
    }
    assert!(auth.locked_out(LimitKey::FunnelSession(a), now));
    assert!(
        !auth.locked_out(LimitKey::FunnelSession(b), now),
        "another session is never locked by these failures"
    );
    let owner = TailscaleLogin::parse("owner@example.com").unwrap();
    let tailnet =
        LimitKey::Tailnet(TailnetCaller::of(&owner, std::slice::from_ref(&owner)).unwrap());
    assert!(!auth.locked_out(tailnet, now));
    auth.record_issuance(LimitKey::FunnelSession(b), now, &[]);
    assert_eq!(auth.session_windows(), 2);

    // A key whose session is not in the store never gets a window.
    let ghost = sha256(&token(9));
    for _ in 0..MAX_AUTH_FAILURES {
        auth.record_failure(LimitKey::FunnelSession(ghost), now, &[]);
    }
    assert!(!auth.locked_out(LimitKey::FunnelSession(ghost), now));
    assert_eq!(auth.session_windows(), 2);

    // Logout of A: its window goes on the next creation.
    auth.sessions.remove(&a);
    auth.sessions.create(now, token(3), [7; 32]).unwrap();
    auth.record_issuance(LimitKey::FunnelSession(sha256(&token(3))), now, &[]);
    assert_eq!(
        auth.session_windows(),
        2,
        "the window of a removed session is dropped"
    );
    assert!(auth.session_windows() <= MAX_WEB_SESSIONS);
    assert_eq!(
        format!("{:?}", LimitKey::FunnelSession(a)),
        "LimitKey::FunnelSession(<redacted>)"
    );
}

/// ROR4 (#614): the `(Funnel, Unlock)` pool holds `MAX_PENDING_CHALLENGES` per web session and
/// `MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES` in total, never evicting; a full session leaves the
/// others their own room.
#[test]
fn test_ror4_funnel_unlock_pool_is_per_session() {
    assert_eq!(MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES, 16);
    let t0 = Instant::now();
    let mut store = ChallengeStore::new();
    let session = |n: u8| ChallengeBinding::WebSession([n; 32]);
    let issue = |store: &mut ChallengeStore, n: u8, b: u32| {
        store.issue(
            t0,
            PathClass::Funnel,
            ChallengePurpose::Unlock,
            session(n),
            None,
            bytes(b),
        )
    };
    for i in 0..MAX_PENDING_CHALLENGES as u32 {
        assert_eq!(issue(&mut store, 1, i), Ok(0));
    }
    assert_eq!(issue(&mut store, 1, 50), Err(ChallengeError::PoolFull));
    for n in 2..=MAX_WEB_SESSIONS as u8 {
        for i in 0..MAX_PENDING_CHALLENGES as u32 {
            assert_eq!(
                issue(&mut store, n, u32::from(n) * 100 + i),
                Ok(0),
                "session {n} keeps its own room"
            );
        }
    }
    assert_eq!(
        store.pending(PathClass::Funnel, ChallengePurpose::Unlock),
        MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES
    );
    assert_eq!(
        issue(&mut store, 9, 900),
        Err(ChallengeError::PoolFull),
        "the pool total is bounded"
    );
    // Nothing was evicted, and a challenge is still taken by its own session only.
    assert!(store
        .take(
            t0,
            PathClass::Funnel,
            ChallengePurpose::Unlock,
            &session(1),
            &bytes(0)
        )
        .is_ok());
    assert_eq!(
        store.take(
            t0,
            PathClass::Funnel,
            ChallengePurpose::Unlock,
            &session(1),
            &bytes(200)
        ),
        Err(ChallengeError::Mismatch)
    );
}

/// ROR5 (#614, the review's regression test): two Funnel sessions A and B of the owner; A's
/// five malformed unlocks lock A only, A's full unlock pool leaves B its own, and B's valid
/// unlock assertion is accepted.
#[tokio::test(start_paused = true)]
async fn test_ror5_one_funnel_session_cannot_lock_another() {
    let h = Harness::start_with(Options::funnel()).await;
    h.source.set_locked();
    let a = h.session(IP_A).await;
    let b = h.session(IP_B).await;

    for _ in 0..MAX_PENDING_CHALLENGES {
        assert_eq!(h.unlock_options(&a).await.status, 200);
    }
    assert_result(&h.unlock_options(&a).await, 429, "too_many_challenges");
    assert_eq!(
        h.unlock_options(&b).await.status,
        200,
        "A's pending challenges never fill B's room"
    );

    for _ in 0..MAX_AUTH_FAILURES {
        assert_result(&h.post_unlock(&a, Some("{}")).await, 400, "bad_request");
    }
    assert_result(&h.unlock_options(&a).await, 429, "rate_limited");
    assert_result(&h.post_unlock(&a, Some("{}")).await, 429, "rate_limited");
    assert_result(
        &h.unlock_with(&b, &h.owner.clone()).await,
        202,
        "unlock_requested",
    );
    assert_eq!(h.source.unlock_ids().len(), 1);
}

// ---------------------------------------------------------------------------------------
// #615 RWEB-01
// ---------------------------------------------------------------------------------------

fn get_head(path: &str, headers: &[(&str, &[u8])]) -> RequestHead {
    RequestHead {
        method: Method::Get,
        path: path.to_string(),
        headers: headers
            .iter()
            .map(|(n, v)| (n.to_string(), v.to_vec()))
            .collect(),
    }
}

const READ_PATHS: [&str; 10] = [
    "/api/status",
    "/api/events",
    "/api/auth/state",
    "/api/alerts",
    "/api/push",
    "/api/camera",
    "/api/camera/stream/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    "/api/battery",
    "/api/offline",
    "/api/passkeys",
];

/// ROR14 (#614, camera part): the `(Funnel, CameraView)` pool holds `MAX_PENDING_CHALLENGES`
/// per web session and `MAX_PENDING_FUNNEL_CAMERA_CHALLENGES` in total, never evicting, kept
/// apart from the unlock pool; one session's full share never refuses another session, and a
/// camera challenge is taken by its own session only.
#[test]
fn test_ror14_funnel_camera_pool_is_per_session() {
    assert_eq!(MAX_PENDING_FUNNEL_CAMERA_CHALLENGES, 16);
    assert_eq!(
        MAX_PENDING_FUNNEL_CAMERA_CHALLENGES,
        MAX_PENDING_CHALLENGES * MAX_WEB_SESSIONS
    );
    let t0 = Instant::now();
    let mut store = ChallengeStore::new();
    let session = |n: u8| ChallengeBinding::WebSession([n; 32]);
    let issue = |store: &mut ChallengeStore, n: u8, b: u32| {
        store.issue(
            t0,
            PathClass::Funnel,
            ChallengePurpose::CameraView,
            session(n),
            None,
            bytes(b),
        )
    };
    for i in 0..MAX_PENDING_CHALLENGES as u32 {
        assert_eq!(issue(&mut store, 1, i), Ok(0));
    }
    assert_eq!(
        issue(&mut store, 1, 50),
        Err(ChallengeError::PoolFull),
        "a session holds at most its own share"
    );
    for n in 2..=MAX_WEB_SESSIONS as u8 {
        for i in 0..MAX_PENDING_CHALLENGES as u32 {
            assert_eq!(
                issue(&mut store, n, u32::from(n) * 100 + i),
                Ok(0),
                "session {n} keeps its own camera room"
            );
        }
    }
    assert_eq!(
        store.pending(PathClass::Funnel, ChallengePurpose::CameraView),
        MAX_PENDING_FUNNEL_CAMERA_CHALLENGES
    );
    assert_eq!(
        issue(&mut store, 9, 900),
        Err(ChallengeError::PoolFull),
        "the camera pool total is bounded"
    );
    // The unlock pool is separate and still has room for every session.
    for n in 1..=MAX_WEB_SESSIONS as u8 {
        assert_eq!(
            store.issue(
                t0,
                PathClass::Funnel,
                ChallengePurpose::Unlock,
                session(n),
                None,
                bytes(5000 + u32::from(n)),
            ),
            Ok(0),
            "session {n} unlock room is not taken by the camera pool"
        );
    }
    // Nothing was evicted, and a camera challenge is taken by its own session only.
    assert!(store
        .take(
            t0,
            PathClass::Funnel,
            ChallengePurpose::CameraView,
            &session(1),
            &bytes(0)
        )
        .is_ok());
    assert_eq!(
        store.take(
            t0,
            PathClass::Funnel,
            ChallengePurpose::CameraView,
            &session(1),
            &bytes(200)
        ),
        Err(ChallengeError::Mismatch)
    );
}

/// ROR6 (#615): every read route accepts `Sec-Fetch-Site` absent, `same-origin` or `none` and
/// refuses `same-site`, `cross-site`, an unknown or a repeated value; the event stream also
/// refuses a `Sec-Fetch-Dest` other than `empty`; the page and assets are never refused.
#[test]
fn test_ror6_read_routes_refuse_cross_site_fetch_metadata() {
    for path in READ_PATHS {
        let resolved = route(Method::Get, path);
        assert!(
            !matches!(resolved, Route::NotFound | Route::MethodNotAllowed),
            "{path}"
        );
        let check = |headers: &[(&str, &[u8])]| {
            check_read_fetch_metadata(&get_head(path, headers), resolved)
        };
        assert_eq!(check(&[]), Ok(()), "{path}: absent");
        assert_eq!(
            check(&[("sec-fetch-site", b"same-origin")]),
            Ok(()),
            "{path}"
        );
        assert_eq!(check(&[("sec-fetch-site", b"none")]), Ok(()), "{path}");
        for value in [
            &b"same-site"[..],
            b"cross-site",
            b"Same-Origin",
            b"",
            b"other",
        ] {
            assert_eq!(
                check(&[("sec-fetch-site", value)]),
                Err(CsrfError::CrossSite),
                "{path}: {}",
                String::from_utf8_lossy(value)
            );
        }
        assert_eq!(
            check(&[
                ("sec-fetch-site", b"same-origin"),
                ("sec-fetch-site", b"same-origin")
            ]),
            Err(CsrfError::CrossSite),
            "{path}: repeated"
        );
    }
    let events = |headers: &[(&str, &[u8])]| {
        check_read_fetch_metadata(&get_head("/api/events", headers), Route::Events)
    };
    assert_eq!(events(&[("sec-fetch-dest", b"empty")]), Ok(()));
    for dest in [&b"document"[..], b"iframe", b"image", b""] {
        assert_eq!(
            events(&[("sec-fetch-site", b"same-origin"), ("sec-fetch-dest", dest)]),
            Err(CsrfError::CrossSite),
            "events dest {}",
            String::from_utf8_lossy(dest)
        );
    }
    assert_eq!(
        check_read_fetch_metadata(
            &get_head("/api/status", &[("sec-fetch-dest", b"document")]),
            Route::Status
        ),
        Ok(()),
        "only the stream checks the destination"
    );
    for path in ["/", "/index.html", "/app.js"] {
        assert_eq!(
            check_read_fetch_metadata(
                &get_head(path, &[("sec-fetch-site", b"cross-site")]),
                route(Method::Get, path)
            ),
            Ok(()),
            "{path} stays navigable from anywhere"
        );
    }
}

/// ROR7 (#615): on the tailnet a cross-site or same-site read of the status or the event
/// stream is `403 forbidden` and holds no stream slot; `none` and `same-origin` are served;
/// the page itself is served cross-site; a Funnel session's cross-site read is refused too.
#[tokio::test(start_paused = true)]
async fn test_ror7_cross_site_reads_are_refused_on_both_paths() {
    let h = Harness::start_with(Options::funnel()).await;
    let get = |extra: Vec<(&'static str, &'static str)>, path: &'static str| {
        raw_request("GET", path, &with_identity(&extra))
    };
    for site in ["cross-site", "same-site"] {
        let r = h
            .raw(&get(vec![("Sec-Fetch-Site", site)], "/api/status"))
            .await;
        assert_result(&r, 403, "forbidden");
        for _ in 0..MAX_SSE_STREAMS + 1 {
            match h
                .try_open_stream(&with_identity(&[("Sec-Fetch-Site", site)]))
                .await
            {
                Err(Outcome::Response(r)) => assert_result(&r, 403, "forbidden"),
                Ok(_) => panic!("a {site} stream was accepted"),
                Err(other) => panic!("{other:?}"),
            }
        }
    }
    match h
        .try_open_stream(&with_identity(&[
            ("Sec-Fetch-Site", "same-origin"),
            ("Sec-Fetch-Dest", "document"),
        ]))
        .await
    {
        Err(Outcome::Response(r)) => assert_result(&r, 403, "forbidden"),
        Ok(_) => panic!("a navigation to the stream was accepted"),
        Err(other) => panic!("{other:?}"),
    }
    for site in ["none", "same-origin"] {
        let r = h
            .raw(&get(vec![("Sec-Fetch-Site", site)], "/api/status"))
            .await;
        assert_eq!(r.status, 200, "{site}");
    }
    let mut stream = h
        .try_open_stream(&with_identity(&[
            ("Sec-Fetch-Site", "same-origin"),
            ("Sec-Fetch-Mode", "cors"),
            ("Sec-Fetch-Dest", "empty"),
        ]))
        .await
        .expect("the page's own stream");
    stream.expect_state_now("unlocked").await;
    let r = h
        .raw(&get(vec![("Sec-Fetch-Site", "cross-site")], "/"))
        .await;
    assert_eq!(r.status, 200, "the page stays navigable");

    let s = h.session(IP_A).await;
    let r = h
        .send(
            &s,
            "GET",
            "/api/status",
            &[("Sec-Fetch-Site", "cross-site")],
            None,
        )
        .await;
    assert_result(&r, 403, "forbidden");
    assert_eq!(h.get_via(&s, "/api/status").await.status, 200);
}

/// ROR8 (#615): tailnet streams and Funnel streams have separate caps: with every tailnet
/// slot taken a Funnel session still opens its streams, and the reverse; each class is still
/// refused beyond its own cap.
#[tokio::test(start_paused = true)]
async fn test_ror8_tailnet_and_funnel_stream_caps_are_separate() {
    const { assert!(MAX_SSE_STREAMS + MAX_FUNNEL_SSE_STREAMS < MAX_CONNECTIONS) };
    let h = Harness::start_with(Options::funnel()).await;
    let s = h.session(IP_A).await;
    let mut tailnet = Vec::new();
    for _ in 0..MAX_SSE_STREAMS {
        let mut c = h
            .open_stream_via(&Via::Tailnet)
            .await
            .expect("tailnet stream");
        c.expect_event_now().await;
        tailnet.push(c);
    }
    match h.open_stream_via(&Via::Tailnet).await {
        Err(Outcome::Response(r)) => assert_eq!(r.status, 503),
        Ok(_) => panic!("a fifth tailnet stream was accepted"),
        Err(other) => panic!("{other:?}"),
    }
    let mut funnel = Vec::new();
    for _ in 0..MAX_FUNNEL_SSE_STREAMS {
        let mut c = h
            .open_stream_via(&s)
            .await
            .expect("a Funnel stream while every tailnet slot is taken");
        c.expect_event_now().await;
        funnel.push(c);
    }
    match h.open_stream_via(&s).await {
        Err(Outcome::Response(r)) => assert_eq!(r.status, 503),
        Ok(_) => panic!("a third Funnel stream was accepted"),
        Err(other) => panic!("{other:?}"),
    }
    drop((tailnet, funnel));
}

// ---------------------------------------------------------------------------------------
// #641 XDOS-02
// ---------------------------------------------------------------------------------------

/// ROR9 (#641): on a full table, a login of the same passkey takes over its least recently
/// used session idle for at least `WEB_SESSION_EVICT_IDLE_MS`; a session used within that time
/// or a session of another passkey is never evicted.
#[test]
fn test_ror9_full_table_evicts_only_an_idle_session_of_the_same_passkey() {
    const { assert!(WEB_SESSION_EVICT_IDLE_MS < WEB_SESSION_IDLE_MS) };
    let cred_a = [0xa1; 32];
    let cred_b = [0xb2; 32];
    let t0 = Instant::now();
    let mut store = WebSessionStore::new();
    for n in 1..=MAX_WEB_SESSIONS as u8 {
        store.create(t0, token(n), cred_a).unwrap();
    }
    // Sessions 2.. are used one second later; session 1 is the least recently used.
    let t1 = t0 + ms(1000);
    for n in 2..=MAX_WEB_SESSIONS as u8 {
        assert!(store
            .validate(t1, &sha256(&token(n)), Touch::Refresh)
            .is_some());
    }
    assert!(matches!(
        store.create(t0 + ms(WEB_SESSION_EVICT_IDLE_MS - 1), token(20), cred_a),
        Err(WebSessionError::TooMany)
    ));
    let t2 = t0 + ms(WEB_SESSION_EVICT_IDLE_MS);
    store
        .create(t2, token(21), cred_a)
        .expect("takes over the idle session");
    assert!(store.contains(&sha256(&token(21))));
    assert!(
        !store.contains(&sha256(&token(1))),
        "the least recently used one"
    );
    assert_eq!(store.validate(t2, &sha256(&token(1)), Touch::Keep), None);
    for n in 2..=MAX_WEB_SESSIONS as u8 {
        assert!(store
            .validate(t2, &sha256(&token(n)), Touch::Keep)
            .is_some());
    }
    assert_eq!(store.len(), MAX_WEB_SESSIONS);
    assert!(
        matches!(
            store.create(t2, token(22), cred_a),
            Err(WebSessionError::TooMany)
        ),
        "no other session of the passkey is idle long enough"
    );

    // Another passkey's sessions are never taken over, however idle.
    let mut store = WebSessionStore::new();
    for n in 1..=MAX_WEB_SESSIONS as u8 {
        store.create(t0, token(n), cred_b).unwrap();
    }
    assert!(matches!(
        store.create(t0 + ms(WEB_SESSION_IDLE_MS - 1), token(30), cred_a),
        Err(WebSessionError::TooMany)
    ));
    // Mixed: the idle session of the same passkey goes, never the older one of the other.
    let mut store = WebSessionStore::new();
    store.create(t0, token(1), cred_b).unwrap();
    store.create(t0 + ms(10), token(2), cred_a).unwrap();
    store.create(t0 + ms(20), token(3), cred_b).unwrap();
    store.create(t0 + ms(30), token(4), cred_b).unwrap();
    let t3 = t0 + ms(10 + WEB_SESSION_EVICT_IDLE_MS);
    store.create(t3, token(5), cred_a).expect("same passkey");
    assert!(!store.contains(&sha256(&token(2))));
    for n in [1, 3, 4, 5] {
        assert!(store.contains(&sha256(&token(n))), "session {n} kept");
    }
}

/// ROR10 (#641, the review's regression test): four Funnel logins of the owner's passkey from
/// four cookie-less clients, then (after a minute in which three of them were used) a fifth
/// login answers `200 logged_in`, the least recently used cookie is `403 login_required` and the
/// others keep working; four sessions of another passkey still make the owner's login `429`.
#[tokio::test(start_paused = true)]
async fn test_ror10_relogin_of_the_same_passkey_takes_over_an_orphaned_session() {
    let h = Harness::start_with(Options::funnel()).await;
    let ips = [
        "198.51.100.1",
        "198.51.100.2",
        "198.51.100.3",
        "198.51.100.4",
    ];
    let mut sessions = Vec::new();
    for ip in ips {
        sessions.push(h.session(ip).await);
    }
    h.advance_ms(WEB_SESSION_EVICT_IDLE_MS).await;
    for s in &sessions[1..] {
        assert_eq!(h.get_via(s, "/api/status").await.status, 200);
    }
    let r = h
        .login(&Via::funnel("198.51.100.99"), &h.owner.clone())
        .await;
    assert_result(&r, 200, "logged_in");
    let fresh = Via::funnel("198.51.100.99").with_cookie(&cookie_of(&r));
    assert_result(
        &h.get_via(&sessions[0], "/api/status").await,
        403,
        "login_required",
    );
    for s in &sessions[1..] {
        assert_eq!(h.get_via(s, "/api/status").await.status, 200);
    }
    assert_eq!(h.get_via(&fresh, "/api/status").await.status, 200);

    // Four sessions of another passkey are never taken over.
    let other = Authenticator::device(0x55, b"other-device-55");
    let h = Harness::start_with(Options {
        store: StoreSetup::Passkeys(vec![
            StoredPasskey::of(&Authenticator::owner()),
            StoredPasskey::of(&other),
        ]),
        ..Options::funnel()
    })
    .await;
    for ip in ips {
        let r = h.login(&Via::funnel(ip), &other).await;
        assert_result(&r, 200, "logged_in");
    }
    h.advance_ms(WEB_SESSION_IDLE_MS - 1).await;
    let r = h
        .login(&Via::funnel("198.51.100.99"), &h.owner.clone())
        .await;
    assert_result(&r, 429, "too_many_sessions");
    assert!(r.header("set-cookie").is_none());
}
