//! Contract tests of the tailnet self-origin refusal of `soos-remote` (security review
//! 2026-11-10, finding RIDN-01, GitHub #601; ADR "[2026-12-11] Tailnet Requests From the Host
//! Itself Are Refused"; matrix RSO1-RSO6).
//!
//! In kernel-TUN mode `tailscaled` proxies a connection that any local process opens to the
//! node's own tailnet address and stamps the owner's login on it. Serve sets `X-Forwarded-For`
//! to that connection's source, so a tailnet request forwarded from one of the host's own
//! addresses comes from the PC itself and must be refused on every route, while the same
//! request from a peer address stays served. The host's addresses are read at request time
//! (short cache) and an enumeration failure fails closed (review caveat G201-01).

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
    clippy::type_complexity,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

#[path = "common/passkey.rs"]
mod passkey;

#[path = "common/harness.rs"]
mod harness;

use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use harness::*;
use soos_remote::self_origin::{
    check_tailnet_origin, forwarded_source, system_self_addresses, OriginError, SelfAddressCache,
    SelfAddressError, SelfAddressSource,
};
use soos_remote::{MAX_SELF_ADDRESSES, SELF_ADDRESS_CACHE_MS};

/// The node's own tailnet addresses in this suite (synthetic, IPv4 and IPv6).
const SELF_V4: &str = "100.101.102.103";
const SELF_V6: &str = "fd7a:115c:a1e0::1234:5678";
/// A peer (the owner's phone) on the tailnet.
const PEER_V4: &str = "100.64.0.9";

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

fn own_list() -> Arc<[IpAddr]> {
    Arc::from(vec![ip(SELF_V4), ip(SELF_V6), ip("192.168.1.20")])
}

fn self_source() -> SelfAddressSource {
    Arc::new(|| Ok(vec![ip(SELF_V4), ip(SELF_V6), ip("192.168.1.20")]))
}

fn failing_source() -> SelfAddressSource {
    Arc::new(|| Err(SelfAddressError::Enumeration))
}

// ---------------------------------------------------------------------------------------
// RSO1 — forwarded source parsing
// ---------------------------------------------------------------------------------------

/// RSO1: no header is `None`; exactly one OWS-trimmed IP is that address (an IPv4-mapped IPv6
/// address is its IPv4 form); a repeated header, a list, a port, brackets, a zone or garbage
/// is `Malformed`.
#[test]
fn test_rso1_forwarded_source_parses_exactly_one_address() {
    assert_eq!(forwarded_source(&[("Host", b"x")]), Ok(None));
    assert_eq!(
        forwarded_source(&[("X-Forwarded-For", b" 100.64.0.9\t")]),
        Ok(Some(ip("100.64.0.9")))
    );
    assert_eq!(
        forwarded_source(&[("x-forwarded-for", SELF_V6.as_bytes())]),
        Ok(Some(ip(SELF_V6)))
    );
    assert_eq!(
        forwarded_source(&[("X-Forwarded-For", b"::ffff:100.101.102.103")]),
        Ok(Some(ip(SELF_V4))),
        "an IPv4-mapped address is compared as IPv4"
    );
    for bad in [
        &b""[..],
        b"100.64.0.9, 100.101.102.103",
        b"100.64.0.9:443",
        b"[fd7a:115c:a1e0::1]",
        b"fe80::1%eth0",
        b"localhost",
        b"\xff\xfe",
    ] {
        assert_eq!(
            forwarded_source(&[("X-Forwarded-For", bad)]),
            Err(OriginError::Malformed),
            "{:?}",
            String::from_utf8_lossy(bad)
        );
    }
    assert_eq!(
        forwarded_source(&[
            ("X-Forwarded-For", b"100.64.0.9"),
            ("x-forwarded-for", b"100.64.0.9"),
        ]),
        Err(OriginError::Malformed),
        "a repeated header is refused"
    );
}

// ---------------------------------------------------------------------------------------
// RSO2 — the origin rule
// ---------------------------------------------------------------------------------------

/// RSO2: a forwarded source among the host's addresses (IPv4, IPv6 or IPv4-mapped), a loopback
/// or an unspecified address is `SelfOrigin`; a peer address passes; a malformed header is
/// refused before the list is read.
#[test]
fn test_rso2_self_addresses_are_refused_and_peers_pass() {
    let check =
        |value: &[u8]| check_tailnet_origin(&[("X-Forwarded-For", value)], || Ok(own_list()));
    assert_eq!(check(SELF_V4.as_bytes()), Err(OriginError::SelfOrigin));
    assert_eq!(check(SELF_V6.as_bytes()), Err(OriginError::SelfOrigin));
    assert_eq!(
        check(b"::ffff:100.101.102.103"),
        Err(OriginError::SelfOrigin)
    );
    assert_eq!(check(b"192.168.1.20"), Err(OriginError::SelfOrigin));
    for local in [&b"127.0.0.1"[..], b"127.8.9.10", b"::1", b"0.0.0.0", b"::"] {
        assert_eq!(
            check_tailnet_origin(&[("X-Forwarded-For", local)], || Ok(Arc::from(vec![]))),
            Err(OriginError::SelfOrigin),
            "{:?} is the host even when the enumeration omits it",
            String::from_utf8_lossy(local)
        );
    }
    assert_eq!(check(PEER_V4.as_bytes()), Ok(()));
    assert_eq!(check(b"fd7a:115c:a1e0::9"), Ok(()));
    let read = AtomicUsize::new(0);
    assert_eq!(
        check_tailnet_origin(&[("X-Forwarded-For", b"1.2.3.4, 5.6.7.8")], || {
            read.fetch_add(1, Ordering::SeqCst);
            Ok(own_list())
        }),
        Err(OriginError::Malformed)
    );
    assert_eq!(read.load(Ordering::SeqCst), 0);
}

/// RSO3: an enumeration failure fails closed for a forwarded request; a request without
/// `X-Forwarded-For` (a direct client of the `0600` socket) never reads the list.
#[test]
fn test_rso3_enumeration_failure_fails_closed_and_direct_clients_pass() {
    for err in [SelfAddressError::Enumeration, SelfAddressError::TooMany] {
        assert_eq!(
            check_tailnet_origin(&[("X-Forwarded-For", PEER_V4.as_bytes())], || Err(err)),
            Err(OriginError::Unavailable)
        );
    }
    let read = AtomicUsize::new(0);
    assert_eq!(
        check_tailnet_origin(&[("Tailscale-User-Login", b"owner@example.com")], || {
            read.fetch_add(1, Ordering::SeqCst);
            Err(SelfAddressError::Enumeration)
        }),
        Ok(())
    );
    assert_eq!(read.load(Ordering::SeqCst), 0, "no header, no enumeration");
}

// ---------------------------------------------------------------------------------------
// RSO4 — request-time cache
// ---------------------------------------------------------------------------------------

/// RSO4: the list is read again once `SELF_ADDRESS_CACHE_MS` has passed (an address added to
/// an interface is seen), never within it; a failure is not cached; more than
/// `MAX_SELF_ADDRESSES` addresses is `TooMany`.
#[test]
fn test_rso4_cache_rereads_after_its_lifetime_and_never_caches_failures() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let source: SelfAddressSource = Arc::new(move || {
        let n = counted.fetch_add(1, Ordering::SeqCst);
        match n {
            0 => Ok(vec![ip(SELF_V4)]),
            1 => Err(SelfAddressError::Enumeration),
            _ => Ok(vec![ip(SELF_V4), ip(SELF_V6)]),
        }
    });
    let cache = SelfAddressCache::new(source, Duration::from_millis(SELF_ADDRESS_CACHE_MS));
    let t0 = Instant::now();
    assert_eq!(&*cache.addresses(t0).unwrap(), &[ip(SELF_V4)][..]);
    let within = t0 + Duration::from_millis(SELF_ADDRESS_CACHE_MS - 1);
    assert_eq!(&*cache.addresses(within).unwrap(), &[ip(SELF_V4)][..]);
    assert_eq!(calls.load(Ordering::SeqCst), 1, "served from the cache");
    let after = t0 + Duration::from_millis(SELF_ADDRESS_CACHE_MS);
    assert_eq!(cache.addresses(after), Err(SelfAddressError::Enumeration));
    assert_eq!(
        &*cache.addresses(after).unwrap(),
        &[ip(SELF_V4), ip(SELF_V6)][..],
        "a failure is not cached and the new address is seen"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 3);

    let many: SelfAddressSource = Arc::new(|| {
        Ok((0..=MAX_SELF_ADDRESSES)
            .map(|i| IpAddr::from([10, 0, (i >> 8) as u8, i as u8]))
            .collect())
    });
    let cache = SelfAddressCache::new(many, Duration::from_millis(SELF_ADDRESS_CACHE_MS));
    assert_eq!(cache.addresses(t0), Err(SelfAddressError::TooMany));
}

/// RSO5: the production source (`getifaddrs`, nix `net` feature) lists the loopback address,
/// present on every Linux host and container.
#[test]
fn test_rso5_system_source_lists_the_loopback_address() {
    let list = system_self_addresses().unwrap();
    assert!(list.contains(&ip("127.0.0.1")), "{list:?}");
    assert!(list.len() <= MAX_SELF_ADDRESSES);
}

// ---------------------------------------------------------------------------------------
// RSO6 — server: every route refused from the host itself
// ---------------------------------------------------------------------------------------

/// Every route of the tailnet surface, with the headers its CSRF gate needs.
const ROUTES: &[(&str, &str, &[(&str, &str)])] = &[
    ("GET", "/", &[]),
    ("GET", "/api/status", &[]),
    ("GET", "/api/events", &[]),
    ("GET", "/api/alerts", &[]),
    ("GET", "/api/push", &[]),
    ("GET", "/api/battery", &[]),
    ("GET", "/api/camera", &[]),
    ("GET", "/api/offline", &[]),
    ("GET", "/api/passkeys", &[]),
    ("GET", "/api/auth/state", &[]),
    ("GET", "/api/ring", &[]),
    ("POST", "/api/lock", &[("X-Soos-Action", "lock")]),
    (
        "POST",
        "/api/alerts/ack",
        &[("X-Soos-Action", "alerts-ack")],
    ),
    ("POST", "/api/push/test", &[("X-Soos-Action", "push-test")]),
    (
        "POST",
        "/api/camera/stop",
        &[("X-Soos-Action", "camera-stop")],
    ),
    ("POST", "/api/unlock", &[("X-Soos-Action", "unlock")]),
    ("GET", "/no-such-route", &[]),
];

fn serve_head<'a>(forwarded_for: &'a str, extra: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mut headers = vec![
        ("Host", "localhost"),
        ("Tailscale-User-Login", LOGIN),
        ("X-Forwarded-For", forwarded_for),
        ("X-Forwarded-Host", HOST),
        ("X-Forwarded-Proto", "https"),
    ];
    headers.extend_from_slice(extra);
    headers
}

/// RSO6 (issue regression test): a tailnet request with the allowed login and one of the
/// host's own addresses (IPv4 or IPv6) in `X-Forwarded-For` is `403` on every route and never
/// reads logind; the same request from a peer address is served.
#[tokio::test(start_paused = true)]
async fn test_rso6_self_origin_tailnet_request_is_403_on_every_route() {
    let h = Harness::start_with(Options {
        self_addresses: Some(self_source()),
        ..Options::default()
    })
    .await;
    for own in [SELF_V4, SELF_V6, "127.0.0.1"] {
        for (method, target, extra) in ROUTES {
            let r = h
                .raw(&raw_request(method, target, &serve_head(own, extra)))
                .await;
            assert_eq!(r.status, 403, "{method} {target} from {own}");
            assert_eq!(r.json()["result"], "forbidden", "{method} {target}");
        }
    }
    assert_eq!(h.source.reads(), 0, "a refused request never reads logind");
    assert!(
        h.source.lock_ids().is_empty(),
        "a refused request never locks"
    );

    let r = h
        .raw(&raw_request(
            "GET",
            "/api/status",
            &serve_head(PEER_V4, &[]),
        ))
        .await;
    assert_eq!(r.status, 200, "{:?}", String::from_utf8_lossy(&r.body));
    assert_eq!(r.json()["state"], "unlocked");
}

/// RSO6: a malformed `X-Forwarded-For` on the tailnet is `403`; an enumeration failure is
/// `503 unavailable` for a forwarded tailnet request (fail closed) while a direct socket
/// client without the header is still served.
#[tokio::test(start_paused = true)]
async fn test_rso6_malformed_source_and_enumeration_failure_fail_closed() {
    let h = Harness::start_with(Options {
        self_addresses: Some(self_source()),
        ..Options::default()
    })
    .await;
    let r = h
        .raw(&raw_request(
            "GET",
            "/api/status",
            &serve_head("100.64.0.9, 100.64.0.10", &[]),
        ))
        .await;
    assert_eq!(r.status, 403);
    assert_eq!(r.json()["result"], "forbidden");
    drop(h);

    let h = Harness::start_with(Options {
        self_addresses: Some(failing_source()),
        ..Options::default()
    })
    .await;
    let r = h
        .raw(&raw_request(
            "GET",
            "/api/status",
            &serve_head(PEER_V4, &[]),
        ))
        .await;
    assert_eq!(r.status, 503);
    assert_eq!(r.json()["result"], "unavailable");
    let r = h.get("/api/status").await;
    assert_eq!(r.status, 200, "a direct socket client never needs the list");
    assert_eq!(h.source.reads(), 1);
}

/// RSO6: the Funnel path is not affected by the host's addresses (its `X-Forwarded-For` is the
/// public client, used only as a rate bucket).
#[tokio::test(start_paused = true)]
async fn test_rso6_funnel_requests_are_not_classified_by_self_addresses() {
    let h = Harness::start_with(Options {
        self_addresses: Some(failing_source()),
        ..Options::funnel()
    })
    .await;
    let r = h
        .raw(&request_bytes(
            &Via::funnel(SELF_V4),
            "GET",
            "/api/auth/state",
            &[],
            None,
        ))
        .await;
    assert_eq!(r.status, 200, "{:?}", String::from_utf8_lossy(&r.body));
    assert_eq!(r.json()["mode"], "funnel");
}
