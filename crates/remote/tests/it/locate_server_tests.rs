//! End-to-end contract tests of locating the PC from the phone through `soos-remote` (GitHub
//! #679, ADR 2026-12-12 "Locate the PC on Request From the Phone: a Narrow Exception to the
//! No-Location Rule"; matrix RLOC1–RLOC13).
//!
//! Same deterministic harness as `lost_mode_server_tests.rs` (frozen paused clock, scripted
//! logind, raw HTTP/1.1 over the Unix socket in a `TempDir`); GeoClue is replaced by a scripted
//! [`soos_locate::PositionSource`] that counts every fix. Owner rulings under test: the feature
//! is off by default and then invisible (`404`, no fix, so no D-Bus connection); a fix needs a
//! web session **and** a fresh passkey assertion of its own purpose; the position is in the
//! HTTP answer only (never logged, never written to disk); every request is audited with an
//! outcome word only.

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

use crate::common::harness;
use crate::common::locate::*;
use crate::common::passkey;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use harness::*;
use passkey::*;
use soos_locate::{LocateError, LocateMode, LOCATE_DEADLINE_MS, LOCATE_MIN_INTERVAL_MS};

const IP_A: &str = "203.0.113.10";

fn assert_result(r: &HttpResponse, status: u16, result: &str) {
    assert_eq!(
        (r.status, r.result_or_body()),
        (status, result.to_string()),
        "expected {status} {result}"
    );
    r.assert_mandatory_headers();
}

/// A Funnel-enabled harness with the scripted locator wired in `mode` and `locate_funnel =
/// true` (RLOC11 covers the tailnet-only default), the owner signed in on the tailnet (the
/// route needs a web session there too).
async fn harness_with(mode: LocateMode) -> (Harness, Arc<ScriptedLocator>) {
    let locator = ScriptedLocator::new();
    let h = Harness::start_with(Options {
        locate: locator.wired(mode),
        locate_funnel: true,
        ..Options::funnel()
    })
    .await;
    h.sign_in_tailnet().await;
    (h, locator)
}

/// Locate options then `POST /api/locate` with a valid assertion of the owner.
async fn locate_with(h: &Harness, via: &Via) -> HttpResponse {
    let options = h.locate_options(via).await;
    if options.status != 200 {
        return options;
    }
    let challenge = h.challenge_of(&options);
    let body = h.valid_assertion(&h.owner.clone(), &challenge);
    h.post_locate(via, Some(&body)).await
}

/// RLOC1: `locate = "off"` (the default) answers `404` on both routes, for every caller and
/// every method, exactly like an unknown path, and never asks for a fix (no D-Bus connection).
#[tokio::test(start_paused = true)]
async fn test_rloc1_off_is_not_found_and_opens_no_connection() {
    let (h, locator) = harness_with(LocateMode::Off).await;
    let session = h.session(IP_A).await;
    for via in [Via::Tailnet, Via::funnel(IP_A), session] {
        assert_result(&h.locate_options(&via).await, 404, "not_found");
        assert_result(&h.post_locate(&via, Some("{}")).await, 404, "not_found");
        for (method, path) in [
            ("GET", "/api/locate"),
            ("HEAD", "/api/locate"),
            ("GET", "/api/auth/locate/options"),
        ] {
            assert_eq!(
                h.send(&via, method, path, &[], None).await.status,
                404,
                "{method} {path}"
            );
        }
    }
    assert_eq!(
        locator.calls(),
        0,
        "no fix, so no bus connection, while off"
    );

    // Not wired at all (the service default when the key is absent): the same.
    let plain = Harness::start_with(Options::funnel()).await;
    plain.sign_in_tailnet().await;
    assert_result(
        &plain.post_locate(&Via::Tailnet, None).await,
        404,
        "not_found",
    );
    assert_result(&plain.locate_options(&Via::Tailnet).await, 404, "not_found");
}

/// RLOC2: without a web session, without an assertion, with a replayed assertion or with an
/// assertion of another purpose, nothing is located.
#[tokio::test(start_paused = true)]
async fn test_rloc2_session_and_fresh_assertion_are_required() {
    let (h, locator) = harness_with(LocateMode::OnRequest).await;
    // No web session: the Funnel path and the tailnet path both refuse before any route work.
    let anonymous = Via::funnel(IP_A);
    assert_result(&h.locate_options(&anonymous).await, 403, "login_required");
    assert_result(
        &h.post_locate(&anonymous, None).await,
        403,
        "login_required",
    );
    let bare = Harness::start_with(Options {
        locate: locator.wired(LocateMode::OnRequest),
        locate_funnel: true,
        ..Options::funnel()
    })
    .await;
    assert_result(
        &bare.locate_options(&Via::Tailnet).await,
        403,
        "login_required",
    );
    assert_result(
        &bare.post_locate(&Via::Tailnet, None).await,
        403,
        "login_required",
    );

    // A session but no assertion.
    assert_result(
        &h.post_locate(&Via::Tailnet, None).await,
        403,
        "passkey_required",
    );
    // A replayed assertion.
    let challenge = h.challenge_of(&h.locate_options(&Via::Tailnet).await);
    let body = h.valid_assertion(&h.owner.clone(), &challenge);
    assert_eq!(h.post_locate(&Via::Tailnet, Some(&body)).await.status, 200);
    h.advance_ms(LOCATE_MIN_INTERVAL_MS).await;
    assert_result(
        &h.post_locate(&Via::Tailnet, Some(&body)).await,
        403,
        "passkey_rejected",
    );
    // An unlock-purpose and a lost-mode-purpose challenge are not locate challenges.
    for options in [
        h.unlock_options(&Via::Tailnet).await,
        h.lost_mode_options(&Via::Tailnet).await,
    ] {
        let other = h.valid_assertion(&h.owner.clone(), &h.challenge_of(&options));
        assert_result(
            &h.post_locate(&Via::Tailnet, Some(&other)).await,
            403,
            "passkey_rejected",
        );
    }
    // A user-presence-only assertion (no user verification).
    let challenge = h.challenge_of(&h.locate_options(&Via::Tailnet).await);
    let no_uv = h.assertion(&h.owner.clone(), &challenge, UP, 0, Some(&OWNER_HANDLE));
    assert_result(
        &h.post_locate(&Via::Tailnet, Some(&no_uv)).await,
        403,
        "passkey_rejected",
    );
    assert_eq!(
        locator.calls(),
        1,
        "only the first valid request asked for a fix"
    );

    // A Funnel challenge is bound to its session.
    let s1 = h.session(IP_A).await;
    let s2 = h.session("203.0.113.20").await;
    let challenge = h.challenge_of(&h.locate_options(&s1).await);
    let body = h.valid_assertion(&h.owner.clone(), &challenge);
    assert_result(
        &h.post_locate(&s2, Some(&body)).await,
        403,
        "passkey_rejected",
    );
    assert_eq!(locator.calls(), 1);
}

/// RLOC3: a valid request answers the position in the HTTP response only, with exactly the
/// issue's fields, `no-store`, on the tailnet path and on the Funnel path.
#[tokio::test(start_paused = true)]
async fn test_rloc3_answer_carries_the_fix_once() {
    let (h, locator) = harness_with(LocateMode::OnRequest).await;
    let r = locate_with(&h, &Via::Tailnet).await;
    assert_eq!(r.status, 200, "{}", r.result_or_body());
    r.assert_mandatory_headers();
    assert_eq!(r.header("cache-control"), Some("no-store"));
    let json = r.json();
    let mut keys: Vec<&str> = json
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["accuracy_m", "fixed_at", "latitude", "longitude", "result"]
    );
    assert_eq!(json["result"], "located");
    assert!((json["latitude"].as_f64().unwrap() - LATITUDE).abs() < 1e-6);
    assert!((json["longitude"].as_f64().unwrap() - LONGITUDE).abs() < 1e-6);
    assert_eq!(json["accuracy_m"], 35);
    assert_eq!(json["fixed_at"], FIXED_AT);
    assert_eq!(locator.calls(), 1);

    h.advance_ms(LOCATE_MIN_INTERVAL_MS).await;
    let session = h.session(IP_A).await;
    let r = locate_with(&h, &session).await;
    assert_eq!((r.status, r.result()), (200, "located".to_string()));
    assert_eq!(locator.calls(), 2);
}

/// RLOC4: the CSRF rules of the other passkey routes: the action header and the app origin
/// are both required; a locate challenge never unlocks the PC.
#[tokio::test(start_paused = true)]
async fn test_rloc4_csrf_and_purpose_isolation() {
    let (h, locator) = harness_with(LocateMode::OnRequest).await;
    for (path, action) in [
        ("/api/auth/locate/options", "locate-options"),
        ("/api/locate", "locate"),
    ] {
        let no_action = h
            .send(&Via::Tailnet, "POST", path, &[("Origin", ORIGIN)], None)
            .await;
        assert_result(&no_action, 403, "forbidden");
        let wrong_action = h
            .send(
                &Via::Tailnet,
                "POST",
                path,
                &[("X-Soos-Action", "unlock"), ("Origin", ORIGIN)],
                None,
            )
            .await;
        assert_result(&wrong_action, 403, "forbidden");
        let no_origin = h
            .send(
                &Via::Tailnet,
                "POST",
                path,
                &[("X-Soos-Action", action)],
                None,
            )
            .await;
        assert_result(&no_origin, 403, "forbidden");
        let cross = h
            .send(
                &Via::Tailnet,
                "POST",
                path,
                &[
                    ("X-Soos-Action", action),
                    ("Origin", "https://evil.example"),
                ],
                None,
            )
            .await;
        assert_result(&cross, 403, "forbidden");
    }
    h.source.set_locked();
    let challenge = h.challenge_of(&h.locate_options(&Via::Tailnet).await);
    let body = h.valid_assertion(&h.owner.clone(), &challenge);
    assert_result(
        &h.post_unlock(&Via::Tailnet, Some(&body)).await,
        403,
        "passkey_rejected",
    );
    assert!(h.source.unlock_ids().is_empty(), "no UnlockSession call");
    assert_eq!(locator.calls(), 0);
}

/// RLOC5: rate limit: one fix per `LOCATE_MIN_INTERVAL_MS` (refused before any challenge is
/// issued or consumed) and one fix in flight at a time.
#[tokio::test(start_paused = true)]
async fn test_rloc5_rate_limited_and_one_in_flight() {
    let (h, locator) = harness_with(LocateMode::OnRequest).await;
    assert_eq!(locate_with(&h, &Via::Tailnet).await.status, 200);
    assert_result(&h.locate_options(&Via::Tailnet).await, 429, "rate_limited");
    h.advance_ms(LOCATE_MIN_INTERVAL_MS - 1).await;
    assert_result(&h.locate_options(&Via::Tailnet).await, 429, "rate_limited");
    h.advance_ms(1).await;
    assert_eq!(locate_with(&h, &Via::Tailnet).await.status, 200);
    assert_eq!(locator.calls(), 2);

    // A slow fix: a second request while it runs is `409 locate_busy`.
    h.advance_ms(LOCATE_MIN_INTERVAL_MS).await;
    locator.set_delay(Duration::from_secs(5));
    let challenge = h.challenge_of(&h.locate_options(&Via::Tailnet).await);
    let body = h.valid_assertion(&h.owner.clone(), &challenge);
    let first = h.post_locate(&Via::Tailnet, Some(&body));
    let second = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        h.locate_options(&Via::Tailnet).await
    };
    let (first, second) = tokio::join!(first, second);
    assert_eq!(first.status, 200);
    assert_result(&second, 409, "locate_busy");
    assert_eq!(locator.calls(), 3);
}

/// RLOC6: the deadline and every typed error reach the phone as a fixed word.
#[tokio::test(start_paused = true)]
async fn test_rloc6_deadline_and_typed_errors() {
    let (h, locator) = harness_with(LocateMode::OnRequest).await;
    locator.set(Answer::Hang);
    let started = tokio::time::Instant::now();
    assert_result(&locate_with(&h, &Via::Tailnet).await, 504, "locate_timeout");
    let waited = started.elapsed();
    assert!(
        waited >= Duration::from_millis(LOCATE_DEADLINE_MS)
            && waited < Duration::from_millis(LOCATE_DEADLINE_MS + 1_000),
        "{waited:?}"
    );
    for (error, status, word) in [
        (LocateError::Unavailable, 503, "locate_unavailable"),
        (LocateError::Denied, 503, "locate_denied"),
        (LocateError::Timeout, 504, "locate_timeout"),
        (LocateError::NoFix, 503, "locate_no_fix"),
    ] {
        h.advance_ms(LOCATE_MIN_INTERVAL_MS).await;
        locator.set(Answer::Fail(error));
        assert_result(&locate_with(&h, &Via::Tailnet).await, status, word);
    }
    assert_eq!(locator.calls(), 5);
}

/// Every file under `dir` (recursively) with its bytes.
fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(next) = stack.pop() {
        for entry in std::fs::read_dir(&next).unwrap() {
            let entry = entry.unwrap();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                stack.push(entry.path());
            } else if kind.is_file() {
                out.insert(
                    entry.path().display().to_string(),
                    std::fs::read(entry.path()).unwrap(),
                );
            }
        }
    }
    out
}

/// RLOC7: the position is never written to disk: no new file in the state directory, and no
/// file there holds a coordinate.
#[tokio::test(start_paused = true)]
async fn test_rloc7_nothing_is_written_to_disk() {
    let (h, locator) = harness_with(LocateMode::OnRequest).await;
    let session = h.session(IP_A).await;
    let before = snapshot(&h.dir);
    assert_eq!(locate_with(&h, &Via::Tailnet).await.status, 200);
    h.advance_ms(LOCATE_MIN_INTERVAL_MS).await;
    assert_eq!(locate_with(&h, &session).await.status, 200);
    settle().await;
    let after = snapshot(&h.dir);
    let before_paths: Vec<&String> = before.keys().collect();
    let after_paths: Vec<&String> = after.keys().collect();
    assert_eq!(after_paths, before_paths, "no file created or removed");
    for (path, bytes) in &after {
        let text = String::from_utf8_lossy(bytes);
        for needle in COORDINATE_NEEDLES {
            assert!(!text.contains(needle), "{path} holds a coordinate");
        }
    }
    assert_eq!(locator.calls(), 2);
}

/// RLOC8: one `remote location request` audit line per request with its outcome word only; no
/// coordinate in any log line at any level; no line names the position.
#[tokio::test(start_paused = true)]
async fn test_rloc8_audit_outcome_only_and_no_coordinate_in_logs() {
    let capture = LogCapture::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(capture.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let (h, locator) = harness_with(LocateMode::OnRequest).await;
    // Answered, then rate limited, then a rejected assertion, then a typed error.
    assert_eq!(locate_with(&h, &Via::Tailnet).await.status, 200);
    assert_eq!(h.locate_options(&Via::Tailnet).await.status, 429);
    h.advance_ms(LOCATE_MIN_INTERVAL_MS).await;
    let challenge = h.challenge_of(&h.locate_options(&Via::Tailnet).await);
    let bad = h.assertion(&h.owner.clone(), &challenge, UP, 0, Some(&OWNER_HANDLE));
    assert_eq!(h.post_locate(&Via::Tailnet, Some(&bad)).await.status, 403);
    locator.set(Answer::Fail(LocateError::Denied));
    assert_eq!(locate_with(&h, &Via::Tailnet).await.status, 503);

    let text = capture.text();
    let audit: Vec<&str> = text
        .lines()
        .filter(|l| l.contains("remote location request"))
        .collect();
    let outcomes: Vec<&str> = audit
        .iter()
        .map(|line| {
            let at = line.find("outcome=").expect("outcome field") + "outcome=".len();
            line[at..]
                .split_whitespace()
                .next()
                .unwrap()
                .trim_matches('"')
        })
        .collect();
    assert_eq!(
        outcomes,
        ["answered", "rate_limited", "refused", "denied"],
        "{text}"
    );
    for line in &audit {
        assert!(!line.contains("credential"), "{line}");
        assert!(
            !line.contains("latitude") && !line.contains("longitude"),
            "{line}"
        );
    }
    for needle in COORDINATE_NEEDLES {
        assert!(!text.contains(needle), "log leaks a coordinate ({needle})");
    }
    assert!(!text.to_ascii_lowercase().contains("latitude"), "{text}");
}

/// RLOC9: a request never sends a push notification (the push path has no locate notice) and
/// the answer is the only place the coordinates exist: the status and auth views are unchanged.
#[tokio::test(start_paused = true)]
async fn test_rloc9_no_other_route_shows_the_position() {
    let (h, _locator) = harness_with(LocateMode::OnRequest).await;
    let status_before = h.get_via(&Via::Tailnet, "/api/status").await;
    assert_eq!(locate_with(&h, &Via::Tailnet).await.status, 200);
    for path in ["/api/status", "/api/auth/state", "/api/alerts", "/api/push"] {
        let r = h.get_via(&Via::Tailnet, path).await;
        let body = String::from_utf8_lossy(&r.body).to_string();
        for needle in COORDINATE_NEEDLES {
            assert!(!body.contains(needle), "{path} shows a coordinate");
        }
        assert!(!body.contains("latitude"), "{path}");
    }
    assert_eq!(
        h.get_via(&Via::Tailnet, "/api/status").await.status,
        status_before.status
    );
}

/// RLOC13 (iOS follow-up of #679): the served page carries the Apple Maps universal link base for
/// the iPhone tap, and the served Content-Security-Policy still lets the page fetch nothing but
/// its own origin: the link is a top-level navigation the owner taps, which `connect-src`,
/// `img-src` and `default-src 'self'` do not cover and which the page never fetches.
#[tokio::test(start_paused = true)]
async fn test_rloc13_apple_maps_link_served_and_csp_unchanged() {
    let (h, locator) = harness_with(LocateMode::OnRequest).await;
    let r = h.get_via(&Via::Tailnet, "/app.js").await;
    assert_eq!(r.status, 200);
    r.assert_mandatory_headers();
    let js = String::from_utf8_lossy(&r.body).to_string();
    assert_eq!(
        js.matches("const LOCATE_APPLE_MAPS_URL = \"https://maps.apple.com/\";")
            .count(),
        1
    );
    assert!(js.contains("? LOCATE_APPLE_MAPS_URL + \"?ll=\" + point + \"&q=\" + point"));
    assert!(js.contains(": \"geo:\" + point + \"?q=\" + point;"));
    let csp = r.header("content-security-policy").expect("CSP");
    for directive in ["default-src 'self'", "connect-src 'self'", "img-src 'self'"] {
        assert!(csp.contains(directive), "{csp}");
    }
    assert!(!csp.contains("maps.apple.com"), "{csp}");
    assert_eq!(r.header("referrer-policy"), Some("no-referrer"));
    // Serving the page never asks for a position.
    assert_eq!(locator.calls(), 0);
}

/// RLOC10: the `locate` key of `remote.toml`: absent is `off`; only `off` and `on_request`
/// parse (anything else is refused without echoing the value); `on_request` needs `rp_id`.
#[test]
fn test_rloc10_config_key() {
    use soos_remote::config::{parse_config_with_android, ConfigError, LoadedConfig};
    let parse = |extra: &str| -> Result<LoadedConfig, ConfigError> {
        parse_config_with_android(
            &format!("allowed_logins = [\"owner@example.com\"]\n{extra}"),
            Some(Path::new("/run/user/1000")),
        )
    };
    let rp = "rp_id = \"pc.tail1234.ts.net\"\n";
    assert_eq!(parse("").unwrap().locate, LocateMode::Off);
    assert_eq!(parse(rp).unwrap().locate, LocateMode::Off);
    assert_eq!(
        parse(&format!("{rp}locate = \"off\"\n")).unwrap().locate,
        LocateMode::Off
    );
    assert_eq!(
        parse(&format!("{rp}locate = \"on_request\"\n"))
            .unwrap()
            .locate,
        LocateMode::OnRequest
    );
    assert_eq!(
        parse("locate = \"off\"\n").unwrap().locate,
        LocateMode::Off,
        "off needs nothing"
    );
    for bad in ["on", "always", "ON_REQUEST", "on-request", ""] {
        let err = parse(&format!("{rp}locate = \"{bad}\"\n")).unwrap_err();
        assert_eq!(err, ConfigError::InvalidLocate, "{bad:?}");
        assert_eq!(err.to_string(), "locate must be off or on_request");
    }
    for typed in [
        "locate = true\n",
        "locate = 1\n",
        "locate = [\"on_request\"]\n",
    ] {
        assert_eq!(
            parse(&format!("{rp}{typed}")).unwrap_err(),
            ConfigError::Syntax,
            "{typed}"
        );
    }
    assert_eq!(
        parse("locate = \"on_request\"\n").unwrap_err(),
        ConfigError::LocateRequiresRpId
    );
    assert_eq!(
        ConfigError::LocateRequiresRpId.to_string(),
        "locate requires rp_id"
    );
}

/// RLOC11: `locate_funnel = false` (the default) keeps both locate routes tailnet only, like
/// the camera view without `camera_view_funnel`: a signed-in Funnel caller gets
/// `403 locate_tailnet_only` and no fix; the tailnet path still answers.
#[tokio::test(start_paused = true)]
async fn test_rloc11_funnel_needs_locate_funnel() {
    let locator = ScriptedLocator::new();
    let h = Harness::start_with(Options {
        locate: locator.wired(LocateMode::OnRequest),
        ..Options::funnel()
    })
    .await;
    h.sign_in_tailnet().await;
    let session = h.session(IP_A).await;
    assert_result(
        &h.locate_options(&session).await,
        403,
        "locate_tailnet_only",
    );
    assert_result(
        &h.post_locate(&session, Some("{}")).await,
        403,
        "locate_tailnet_only",
    );
    assert_eq!(locator.calls(), 0, "no fix for a Funnel caller");
    let r = locate_with(&h, &Via::Tailnet).await;
    assert_eq!((r.status, r.result()), (200, "located".to_string()));
    assert_eq!(locator.calls(), 1);

    // With `locate_funnel = true` the same signed-in Funnel caller is located.
    let (h, locator) = harness_with(LocateMode::OnRequest).await;
    let session = h.session(IP_A).await;
    let r = locate_with(&h, &session).await;
    assert_eq!((r.status, r.result()), (200, "located".to_string()));
    assert_eq!(locator.calls(), 1);
}

/// RLOC12: `remote.toml` `locate_funnel`: default `false`; `true` needs `locate =
/// "on_request"` and `allow_funnel = true`; a non-boolean is a syntax error.
#[test]
fn test_rloc12_locate_funnel_config_key() {
    use soos_remote::config::{parse_config_with_android, ConfigError, LoadedConfig};
    let parse = |extra: &str| -> Result<LoadedConfig, ConfigError> {
        parse_config_with_android(
            &format!("allowed_logins = [\"owner@example.com\"]\n{extra}"),
            Some(Path::new("/run/user/1000")),
        )
    };
    let rp = "rp_id = \"pc.tail1234.ts.net\"\n";
    let on = "locate = \"on_request\"\n";
    let funnel = "allow_funnel = true\n";
    assert!(!parse("").unwrap().locate_funnel);
    assert!(!parse(&format!("{rp}{on}{funnel}")).unwrap().locate_funnel);
    assert!(
        !parse(&format!("{rp}{on}{funnel}locate_funnel = false\n"))
            .unwrap()
            .locate_funnel
    );
    assert!(
        parse(&format!("{rp}{on}{funnel}locate_funnel = true\n"))
            .unwrap()
            .locate_funnel
    );
    for without_locate in ["", "locate = \"off\"\n"] {
        assert_eq!(
            parse(&format!(
                "{rp}{funnel}{without_locate}locate_funnel = true\n"
            ))
            .unwrap_err(),
            ConfigError::LocateFunnelRequiresLocate
        );
    }
    assert_eq!(
        parse(&format!("{rp}{on}locate_funnel = true\n")).unwrap_err(),
        ConfigError::LocateFunnelRequiresAllowFunnel
    );
    assert_eq!(
        ConfigError::LocateFunnelRequiresLocate.to_string(),
        "locate_funnel requires locate = on_request"
    );
    assert_eq!(
        ConfigError::LocateFunnelRequiresAllowFunnel.to_string(),
        "locate_funnel requires allow_funnel"
    );
    for typed in ["locate_funnel = \"true\"\n", "locate_funnel = 1\n"] {
        assert_eq!(
            parse(&format!("{rp}{on}{funnel}{typed}")).unwrap_err(),
            ConfigError::Syntax,
            "{typed}"
        );
    }
}
