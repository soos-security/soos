//! Serving contract of `scene.js`, the script that draws and moves the phone page (GitHub #921, ADR
//! "[2026-12-25] New Interface of the Phone Page"). It takes the place of `reveal.js`, the web
//! start-up of GitHub #709 (ADR 2026-12-07, architect spec `AI/architect_spec_brand_reveal.md` 3.5),
//! with every check of it (matrix BRV8).
//!
//! `scene.js` is one more embedded static asset: `GET`/`HEAD /scene.js` only, as
//! `text/javascript; charset=utf-8`, Funnel-public like every other asset, under the unchanged
//! CSP and the global `Cache-Control: no-store`.
//!
//! The asset id is reached through `route()` (never named), so this file compiles before the
//! `AssetId::SceneJs` variant exists; the variant name is pinned through `Debug`.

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

use std::fs;
use std::path::PathBuf;

use harness::*;
use soos_remote::assets::{asset, AssetId};
use soos_remote::http::Method;
use soos_remote::routes::{allow_header, is_funnel_public, route, Route};

const IP_A: &str = "203.0.113.10";
const PATH: &str = "/scene.js";
const FILE: &str = "scene.js";
const CONTENT_TYPE: &str = "text/javascript; charset=utf-8";

fn on_disk() -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join(FILE);
    fs::read(&path).unwrap_or_else(|e| panic!("{} must exist (spec 3.5): {e}", path.display()))
}

/// The asset id `route(GET, /scene.js)` resolves to.
fn routed_id() -> AssetId {
    match route(Method::Get, PATH) {
        Route::Asset(id) => id,
        other => panic!("GET {PATH} must route to an asset, got {other:?}"),
    }
}

/// BRV8 (spec 3.5): `GET`/`HEAD /scene.js` route to their own `AssetId::SceneJs`, the other
/// methods are `405`, near misses are `404`, the body is the embedded file, the content type is
/// JavaScript and the route is Funnel-public like every asset.
#[test]
fn test_brv8_scene_js_route_and_asset_table() {
    let id = routed_id();
    assert_eq!(
        format!("{id:?}"),
        "SceneJs",
        "the asset id is AssetId::SceneJs"
    );
    assert_eq!(route(Method::Head, PATH), Route::Asset(id), "HEAD {PATH}");
    assert_eq!(
        route(Method::Get, "/scene.js?v=2"),
        Route::Asset(id),
        "query string ignored"
    );
    for method in [Method::Post, Method::Other] {
        assert_eq!(route(method, PATH), Route::MethodNotAllowed, "{PATH}");
    }
    assert_eq!(allow_header(PATH), "GET, HEAD");
    for near in [
        "/scene.js/",
        "/Scene.js",
        "/scene.JS",
        "/assets/scene.js",
        "/scene",
        // The start-up of before GitHub #921.
        "/reveal.js",
    ] {
        assert_eq!(route(Method::Get, near), Route::NotFound, "GET {near}");
    }
    for existing in [
        AssetId::Index,
        AssetId::AppJs,
        AssetId::StyleCss,
        AssetId::Manifest,
        AssetId::IconSvg,
        AssetId::AppleTouchIcon,
        AssetId::ServiceWorker,
        AssetId::Icon192,
        AssetId::Icon512,
        AssetId::IconMaskable512,
        AssetId::Badge96,
    ] {
        assert_ne!(id, existing, "scene.js has its own asset id");
    }
    let a = asset(id);
    assert_eq!(a.content_type, CONTENT_TYPE);
    assert_eq!(
        a.body,
        on_disk().as_slice(),
        "the embedded body is assets/scene.js"
    );
    assert!(!a.body.is_empty());
    assert!(
        is_funnel_public(Route::Asset(id)),
        "{PATH} is Funnel-public like every asset"
    );
}

/// BRV8 (spec 3.5, round 1 F6(i)): served by the real server over the tailnet and to an
/// anonymous Funnel caller: `200`, JavaScript, the exact pinned CSP, `Cache-Control: no-store`
/// and the mandatory headers, no cookie; `HEAD` gives the same headers and no body; `POST` is
/// `405`.
#[tokio::test(start_paused = true)]
async fn test_brv8_scene_js_is_served_public_no_store_with_the_unchanged_csp() {
    let h = Harness::start_with(Options::funnel()).await;
    let anonymous = Via::funnel(IP_A);
    let body = on_disk();
    for via in [Via::Tailnet, anonymous] {
        let r = h.get_via(&via, PATH).await;
        assert_eq!(r.status, 200, "GET {PATH} via {via:?}");
        assert_eq!(r.header("content-type"), Some(CONTENT_TYPE));
        assert_eq!(r.header("content-security-policy"), Some(CSP));
        assert_eq!(r.header("x-content-type-options"), Some("nosniff"));
        assert_eq!(r.header("cache-control"), Some("no-store"));
        r.assert_mandatory_headers();
        assert_eq!(r.body, body, "{PATH} body");
        assert!(
            r.header("set-cookie").is_none(),
            "an asset never sets a cookie"
        );

        let head = h.send(&via, "HEAD", PATH, &[], None).await;
        assert_eq!(head.status, 200, "HEAD {PATH}");
        assert_eq!(head.header("content-type"), Some(CONTENT_TYPE));
        assert_eq!(
            head.header("content-length"),
            Some(body.len().to_string().as_str())
        );
        head.assert_mandatory_headers();
        assert!(head.body.is_empty(), "HEAD {PATH} has no body");
    }
    let r = h.send(&Via::Tailnet, "POST", PATH, &[], None).await;
    assert_eq!(r.status, 405, "POST {PATH}");
    assert_eq!(r.header("allow"), Some("GET, HEAD"));
    r.assert_mandatory_headers();
}

/// BRV8 (spec 3.1): the page served at `/` loads `scene.js` as the first child of `<body>`,
/// before `app.js`.
#[tokio::test(start_paused = true)]
async fn test_brv8_index_loads_scene_js_before_app_js() {
    let h = Harness::start_with(Options::funnel()).await;
    let index = h.get("/").await;
    assert_eq!(index.status, 200);
    let html = String::from_utf8(index.body).unwrap();
    let scene = html
        .find("<script src=\"scene.js\"></script>")
        .expect("index.html loads scene.js");
    let app = html
        .find("<script src=\"app.js\"></script>")
        .expect("index.html loads app.js");
    assert!(scene < app, "scene.js loads before app.js");
    let body = html.find("<body>").expect("<body>") + "<body>".len();
    assert!(
        html[body..]
            .trim_start()
            .starts_with("<script src=\"scene.js\"></script>"),
        "scene.js is the first child of <body>"
    );
}

/// RMC-S54, RSH-S6 (GitHub #921 section 9): the font is served like the other files, to everybody and
/// with the unchanged policy, and is the only answer that a browser keeps. Its name changes with its
/// bytes, so an old copy is never used for a new one.
#[tokio::test(start_paused = true)]
async fn test_the_font_is_served_and_is_the_only_file_that_is_kept() {
    const FONT: &str = "/geist-6db7e691.woff2";
    const KEPT: &str = "private, max-age=31536000, immutable";
    let h = Harness::start_with(Options::funnel()).await;
    for via in [Via::Tailnet, Via::funnel(IP_A)] {
        for method in ["GET", "HEAD"] {
            let r = h.send(&via, method, FONT, &[], None).await;
            assert_eq!(r.status, 200);
            assert_eq!(r.header("content-type"), Some("font/woff2"));
            assert_eq!(r.header("cache-control"), Some(KEPT));
            assert_eq!(r.header("content-security-policy"), Some(CSP));
            assert!(r.header("set-cookie").is_none());
            assert_eq!(r.body.starts_with(b"wOF2"), method == "GET");
        }
        let refused = h.send(&via, "POST", FONT, &[], None).await;
        assert_eq!(refused.status, 405);
        refused.assert_mandatory_headers();
        for path in [
            "/",
            "/app.js",
            "/scene.js",
            "/style.css",
            "/sw.js",
            "/icon.svg",
            "/icon-192.png",
            "/manifest.webmanifest",
            "/api/status",
            "/api/auth/state",
            "/geist.woff2",
            "/geist-00000000.woff2",
        ] {
            h.get_via(&via, path).await.assert_mandatory_headers();
        }
    }
}
