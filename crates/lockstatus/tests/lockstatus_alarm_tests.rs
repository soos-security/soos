//! Contract of the intruder alarm output of `soos-lockstatus` (GitHub #743 part 4, architect
//! spec `AI/architect_spec_intruder_alarm.md` §4.2 and §4.6 tests 1–10; matrix ITA43–ITA45):
//! the reader rule over the v2 signal file, the vignette geometry, the hyprlock blink phase,
//! the SVG frames, the strobe cursor, the `--watch --alarm` line and the watch loop cadence.
//!
//! Pure and file tests only; the signal is written with
//! `soos_intruder::alarm_signal::write_alarm_signal` into a private (0700) temp directory.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::cell::{Cell, RefCell};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use soos_intruder::alarm_signal::{write_alarm_signal, AlarmSignal};
use soos_lockstatus::alarm::{
    alarm_live, alarm_svg, hyprlock_frame_on, parse_frame_size, strobe_steps, vignette_alpha,
    vignette_band_px, StrobeCursor, StrobeStep, ALARM_FRAME_EXIT_BUDGET_MS, ALARM_SIGNAL_FILE_NAME,
    ALARM_WATCH_POLL_MS, HYPRLOCK_BLINK_PERIOD_MS, MAX_ALARM_SVG_BYTES, MAX_FRAME_DIM,
    MAX_FRAME_PATH_BYTES, VIGNETTE_BAND_FRACTION, VIGNETTE_EDGE_ALPHA, VIGNETTE_RGB,
};
use soos_lockstatus::format::{json, json_with_options, json_with_remote_view};
use soos_lockstatus::poll::{ViewSource, WatchClock, WatchOptions};
use soos_lockstatus::view::{LockView, ViewState};
use soos_lockstatus::{current_uid, MAX_ALARM_JSON_LINE_BYTES};

/// A refresh time well after the epoch (2027-01-15), far from any overflow.
const R: u64 = 1_800_000_000_000;

fn private_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    dir
}

fn write_raw(dir: &Path, bytes: &[u8], mode: u32) {
    let path = dir.join(ALARM_SIGNAL_FILE_NAME);
    std::fs::write(&path, bytes).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn live_signal_bytes() -> Vec<u8> {
    writer_bytes(&AlarmSignal::flashing(R, R))
}

/// The writer's own JSON (through a scratch directory), so the bytes are exactly what
/// `soos-remote` would write.
fn writer_bytes(signal: &AlarmSignal) -> Vec<u8> {
    let scratch = private_dir();
    write_alarm_signal(scratch.path(), current_uid(), signal).unwrap();
    std::fs::read(scratch.path().join(ALARM_SIGNAL_FILE_NAME)).unwrap()
}

// ---------------------------------------------------------------------------------------------
// Test 1: constants.
// ---------------------------------------------------------------------------------------------

/// ITA43/ITA44/ITA45 (Part 4 test 1): the alarm constants and the re-exports.
#[test]
fn test_ita43_alarm_constants() {
    assert_eq!(VIGNETTE_BAND_FRACTION.to_bits(), 0.18_f32.to_bits());
    assert_eq!(VIGNETTE_EDGE_ALPHA.to_bits(), 0.85_f32.to_bits());
    assert_eq!(VIGNETTE_RGB, (255, 0, 0));
    assert_eq!(ALARM_WATCH_POLL_MS, 500);
    assert_eq!(HYPRLOCK_BLINK_PERIOD_MS, 2000);
    assert_eq!(ALARM_FRAME_EXIT_BUDGET_MS, 50);
    assert_eq!(MAX_FRAME_DIM, 8192);
    assert_eq!(MAX_FRAME_PATH_BYTES, 1024);
    assert_eq!(MAX_ALARM_SVG_BYTES, 2048);
    assert_eq!(MAX_ALARM_JSON_LINE_BYTES, 144);
    assert_eq!(
        ALARM_SIGNAL_FILE_NAME,
        soos_intruder::alarm_signal::ALARM_SIGNAL_FILE_NAME
    );
    assert_eq!(ALARM_SIGNAL_FILE_NAME, "soos-intruder-alarm.json");
    for reduced in [false, true] {
        assert_eq!(
            strobe_steps(reduced),
            soos_intruder::strobe::steps(reduced),
            "strobe_steps is the soos-intruder table (reduced = {reduced})"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Test 2: alarm_live.
// ---------------------------------------------------------------------------------------------

/// ITA43 (Part 4 test 2): a v2 flashing signal is live from `refreshed - 1000` to
/// `refreshed + 34_999`, inclusive.
#[test]
fn test_ita43_alarm_live_follows_the_reader_rule() {
    let dir = private_dir();
    let uid = current_uid();
    write_alarm_signal(dir.path(), uid, &AlarmSignal::flashing(R - 5000, R)).unwrap();
    for now in [R, R - 1000, R + 34_999] {
        assert!(
            alarm_live(Some(dir.path()), uid, Some(now)),
            "live at {now}"
        );
    }
    for now in [R - 1001, R + 35_000] {
        assert!(
            !alarm_live(Some(dir.path()), uid, Some(now)),
            "not live at {now}"
        );
    }
    assert!(
        !alarm_live(Some(dir.path()), uid, None),
        "a clock before the epoch is fail-off"
    );
    assert!(
        !alarm_live(Some(dir.path()), uid.wrapping_add(1), Some(R)),
        "a file of another uid is fail-off"
    );
}

/// ITA43 (Part 4 test 2): an idle signal, a v1 document, 257 bytes, bad JSON, a symbolic link
/// to a live signal and a group/other-writable file (`0o622`) are never live.
#[test]
fn test_ita43_alarm_live_is_fail_off_on_bad_files() {
    let uid = current_uid();

    let dir = private_dir();
    write_alarm_signal(dir.path(), uid, &AlarmSignal::idle()).unwrap();
    assert!(!alarm_live(Some(dir.path()), uid, Some(R)), "idle");

    let dir = private_dir();
    let v1 = format!(
        "{{\"v\":1,\"ringing\":true,\"started_unix_ms\":{R},\"until_unix_ms\":{}}}",
        R + 35_000
    );
    write_raw(dir.path(), v1.as_bytes(), 0o600);
    assert!(!alarm_live(Some(dir.path()), uid, Some(R)), "a v1 document");

    // A live document padded with JSON whitespace to 257 bytes: only the size refuses it.
    let dir = private_dir();
    let mut padded = live_signal_bytes();
    assert!(padded.len() < 257);
    padded.resize(257, b' ');
    write_raw(dir.path(), &padded, 0o600);
    assert!(!alarm_live(Some(dir.path()), uid, Some(R)), "257 bytes");
    let dir = private_dir();
    padded.truncate(256);
    write_raw(dir.path(), &padded, 0o600);
    assert!(
        alarm_live(Some(dir.path()), uid, Some(R)),
        "the same document at 256 bytes is live"
    );

    let dir = private_dir();
    write_raw(dir.path(), b"{\"v\":2,\"flash\":tru", 0o600);
    assert!(!alarm_live(Some(dir.path()), uid, Some(R)), "bad JSON");

    let dir = private_dir();
    let target = dir.path().join("target.json");
    std::fs::write(&target, live_signal_bytes()).unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::os::unix::fs::symlink(&target, dir.path().join(ALARM_SIGNAL_FILE_NAME)).unwrap();
    assert!(
        !alarm_live(Some(dir.path()), uid, Some(R)),
        "a symbolic link at the path (target live)"
    );

    let dir = private_dir();
    write_raw(dir.path(), &live_signal_bytes(), 0o622);
    assert!(!alarm_live(Some(dir.path()), uid, Some(R)), "mode 0o622");
}

/// ITA43 (Part 4 test 2): no runtime directory, a relative path and a directory with group
/// permissions (`0o750`) are never live, even with a live signal inside.
#[test]
fn test_ita43_alarm_live_requires_a_private_runtime_dir() {
    let uid = current_uid();
    assert!(!alarm_live(None, uid, Some(R)), "no runtime directory");
    assert!(
        !alarm_live(Some(Path::new("relative/dir")), uid, Some(R)),
        "a relative path"
    );
    let dir = private_dir();
    write_alarm_signal(dir.path(), uid, &AlarmSignal::flashing(R, R)).unwrap();
    assert!(
        alarm_live(Some(dir.path()), uid, Some(R)),
        "the control case is live"
    );
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o750)).unwrap();
    assert!(
        !alarm_live(Some(dir.path()), uid, Some(R)),
        "a 0o750 runtime directory"
    );
}

// ---------------------------------------------------------------------------------------------
// Test 3: vignette_band_px.
// ---------------------------------------------------------------------------------------------

/// ITA45 (Part 4 test 3): `round(min(w, h) * 0.18)`, 0 for an empty side.
#[test]
fn test_ita45_vignette_band_px_values() {
    for ((w, h), band) in [
        ((1920, 1080), 194),
        ((1080, 1920), 194),
        ((3840, 2160), 389),
        ((0, 100), 0),
        ((100, 0), 0),
        ((3, 3), 1),
        ((1, 1), 0),
        ((8192, 8192), 1475),
    ] {
        assert_eq!(vignette_band_px(w, h), band, "{w}x{h}");
    }
}

/// ITA45 (Part 4 test 3): for every side pair up to 2000 the band is at most half the shorter
/// side (the defensive clamp never binds).
#[test]
fn test_ita45_vignette_band_px_is_at_most_half_the_shorter_side() {
    for w in 0..=2000_u32 {
        for h in 0..=2000_u32 {
            let band = vignette_band_px(w, h);
            let min = w.min(h);
            assert!(band <= min / 2, "{w}x{h}: band {band}");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Test 4: vignette_alpha.
// ---------------------------------------------------------------------------------------------

/// ITA45 (Part 4 test 4): the edge alpha at the pixel centre, 0 at and past the band.
#[test]
fn test_ita45_vignette_alpha_values() {
    let first = vignette_alpha(0, 194);
    let expected = 0.85_f32 * (1.0 - 0.5 / 194.0);
    assert!((first - expected).abs() <= 1e-6, "{first} vs {expected}");
    assert!(vignette_alpha(193, 194) > 0.0);
    assert_eq!(vignette_alpha(194, 194).to_bits(), 0.0_f32.to_bits());
    assert_eq!(vignette_alpha(u32::MAX, 194).to_bits(), 0.0_f32.to_bits());
    assert_eq!(vignette_alpha(0, 0).to_bits(), 0.0_f32.to_bits(), "band 0");
    assert_eq!(vignette_alpha(5, 0).to_bits(), 0.0_f32.to_bits(), "band 0");
    let mut previous = f32::INFINITY;
    for depth in 0..=194 {
        let a = vignette_alpha(depth, 194);
        assert!(a <= previous, "non-increasing at depth {depth}");
        previous = a;
    }
}

/// ITA45 (Part 4 test 4): exhaustive loop over `depth, band in 0..=2000` (no proptest: the
/// dev-dependencies stay `{tempfile}`): finite, in `[0, VIGNETTE_EDGE_ALPHA]`, non-increasing
/// in `depth`, 0 at and past the band.
#[test]
fn test_ita45_vignette_alpha_exhaustive_bounds() {
    for band in 0..=2000_u32 {
        let mut previous = f32::INFINITY;
        for depth in 0..=2000_u32 {
            let a = vignette_alpha(depth, band);
            assert!(a.is_finite(), "({depth}, {band}) = {a}");
            assert!(
                a >= 0.0 && a <= VIGNETTE_EDGE_ALPHA,
                "({depth}, {band}) = {a}"
            );
            assert!(a <= previous, "({depth}, {band}) increases");
            if depth >= band {
                assert_eq!(a.to_bits(), 0.0_f32.to_bits(), "({depth}, {band})");
            } else {
                assert!(a > 0.0, "({depth}, {band}) inside the band");
            }
            previous = a;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Test 5: hyprlock_frame_on.
// ---------------------------------------------------------------------------------------------

/// ITA44 (Part 4 test 5): 0.5 Hz blink, on during the first half of every 2000 ms period.
#[test]
fn test_ita44_hyprlock_frame_on_blinks_at_half_a_hertz() {
    for now in [0, 999, 1000, 1999, 2000, 3999, 4000, u64::MAX] {
        assert!(!hyprlock_frame_on(false, now), "not live at {now}");
    }
    for (now, on) in [
        (0, true),
        (999, true),
        (1000, false),
        (1999, false),
        (2000, true),
        (2999, true),
        (3000, false),
        (u64::MAX, false), // 18446744073709551615 % 2000 = 1615
    ] {
        assert_eq!(hyprlock_frame_on(true, now), on, "live at {now}");
    }
}

// ---------------------------------------------------------------------------------------------
// Test 6: parse_frame_size.
// ---------------------------------------------------------------------------------------------

/// ITA45 (Part 4 test 6): `WxH`, ASCII digits only, no sign, no leading zero, lowercase `x`,
/// sides in `1..=8192`, at most 9 bytes.
#[test]
fn test_ita45_parse_frame_size() {
    for (text, size) in [
        ("1920x1080", (1920, 1080)),
        ("1x1", (1, 1)),
        ("8192x8192", (8192, 8192)),
        ("1080x1920", (1080, 1920)),
    ] {
        assert_eq!(parse_frame_size(text), Some(size), "{text}");
    }
    for text in [
        "",
        "x",
        "0x1",
        "1x0",
        "8193x1",
        "1x8193",
        "1920X1080",
        "1920x",
        "x1080",
        "+1x1",
        "-1x1",
        "01x1",
        "1x01",
        " 1x1",
        "1x1 ",
        "1x1x1",
        "\u{ff11}x1",
        "1920x10800",
        "99999999999x1",
    ] {
        assert_eq!(parse_frame_size(text), None, "{text:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// Test 7: alarm_svg.
// ---------------------------------------------------------------------------------------------

fn golden_on(w: u32, h: u32, b: u32) -> String {
    let stops = "<stop offset=\"0\" stop-color=\"#ff0000\" stop-opacity=\"0.85\"/><stop offset=\"1\" stop-color=\"#ff0000\" stop-opacity=\"0\"/>";
    [
        format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">"),
        "<defs>".to_owned(),
        format!("<linearGradient id=\"t\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\">{stops}</linearGradient>"),
        format!("<linearGradient id=\"b\" x1=\"0\" y1=\"1\" x2=\"0\" y2=\"0\">{stops}</linearGradient>"),
        format!("<linearGradient id=\"l\" x1=\"0\" y1=\"0\" x2=\"1\" y2=\"0\">{stops}</linearGradient>"),
        format!("<linearGradient id=\"r\" x1=\"1\" y1=\"0\" x2=\"0\" y2=\"0\">{stops}</linearGradient>"),
        "</defs>".to_owned(),
        format!("<rect x=\"0\" y=\"0\" width=\"{w}\" height=\"{b}\" fill=\"url(#t)\"/>"),
        format!("<rect x=\"0\" y=\"{}\" width=\"{w}\" height=\"{b}\" fill=\"url(#b)\"/>", h - b),
        format!("<rect x=\"0\" y=\"0\" width=\"{b}\" height=\"{h}\" fill=\"url(#l)\"/>"),
        format!("<rect x=\"{}\" y=\"0\" width=\"{b}\" height=\"{h}\" fill=\"url(#r)\"/>", w - b),
        "</svg>".to_owned(),
    ]
    .join("\n")
}

fn golden_off(w: u32, h: u32) -> String {
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\"/>")
}

/// ITA45 (Part 4 test 7): the on frame is the golden text of spec §4.4.2, byte for byte (one
/// line per element, no trailing newline: the CLI adds it); the off frame is the empty
/// transparent document of the same size.
#[test]
fn test_ita45_alarm_svg_golden_frames() {
    let on = alarm_svg(true, 1920, 1080).expect("1920x1080 on");
    assert_eq!(on, golden_on(1920, 1080, 194));
    assert!(on.contains("y=\"886\"") && on.contains("x=\"1726\""));
    assert_eq!(
        alarm_svg(false, 1920, 1080).expect("1920x1080 off"),
        golden_off(1920, 1080)
    );
    assert_eq!(
        alarm_svg(true, 1080, 1920).expect("portrait"),
        golden_on(1080, 1920, 194)
    );
    assert_eq!(alarm_svg(true, 3, 3).expect("3x3"), golden_on(3, 3, 1));
}

/// ITA45 (Part 4 test 7): sides outside `1..=8192` are refused; the largest documents fit in
/// `MAX_ALARM_SVG_BYTES` with the CLI's newline; no script, external reference or text.
#[test]
fn test_ita45_alarm_svg_bounds_and_content() {
    for on in [true, false] {
        for (w, h) in [(0, 1), (1, 0), (0, 0), (8193, 1), (1, 8193), (8193, 8193)] {
            assert_eq!(alarm_svg(on, w, h), None, "{on} {w}x{h}");
        }
        let big = alarm_svg(on, 8192, 8192).expect("8192x8192");
        let with_newline = big.len() + 1;
        assert!(
            with_newline <= MAX_ALARM_SVG_BYTES,
            "{on}: {with_newline} bytes"
        );
        for (w, h) in [(1, 1), (8192, 8192), (1920, 1080), (1, 8192)] {
            let doc = alarm_svg(on, w, h).expect("in range");
            assert!(doc.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\" "));
            let without_ns = doc.replacen("xmlns=\"http://www.w3.org/2000/svg\"", "", 1);
            for banned in [
                "<script",
                "href",
                "http:",
                "https:",
                "<text",
                "<image",
                "<foreignObject",
            ] {
                assert!(
                    !without_ns.contains(banned),
                    "{on} {w}x{h} contains {banned}"
                );
            }
            assert!(!doc.contains('\n') || on, "the off document is one line");
            assert!(!doc.ends_with('\n'), "the CLI adds the newline");
        }
    }
    assert_eq!(
        alarm_svg(true, 8192, 8192).unwrap(),
        golden_on(8192, 8192, 1475)
    );
}

// ---------------------------------------------------------------------------------------------
// Test 8: StrobeCursor.
// ---------------------------------------------------------------------------------------------

fn step(on: bool, next_edge_ms: u64) -> StrobeStep {
    StrobeStep { on, next_edge_ms }
}

/// ITA46 (Part 4 test 8): the full table from origin 1000, edges on absolute times.
#[test]
fn test_ita46_strobe_cursor_full_table() {
    let cursor = StrobeCursor::new(1000, false);
    for (now, expected) in [
        (1000, step(true, 1060)),
        (1059, step(true, 1060)),
        (1060, step(false, 1120)),
        (1120, step(true, 1180)),
        (1180, step(false, 1240)),
        (1240, step(true, 1300)),
        (1300, step(false, 1760)),
        (1759, step(false, 1760)),
        (1760, step(true, 1820)),
        (0, step(true, 1060)), // before the origin reads as the origin
        (999, step(true, 1060)),
    ] {
        assert_eq!(cursor.at(now), expected, "at {now}");
    }
}

/// ITA46 (Part 4 test 8): for every elapsed ms of two periods the cursor agrees with
/// `soos_intruder::strobe_on`.
#[test]
fn test_ita46_strobe_cursor_matches_strobe_on() {
    let origin = 1000;
    let cursor = StrobeCursor::new(origin, false);
    for e in 0..1520_u64 {
        let s = cursor.at(origin + e);
        assert_eq!(
            s.on,
            soos_intruder::strobe_on(Duration::from_millis(e)),
            "elapsed {e}"
        );
        assert!(s.next_edge_ms > origin + e, "elapsed {e}");
        assert!(s.next_edge_ms - (origin + e) <= 460, "elapsed {e}");
    }
}

/// ITA46 (Part 4 test 8): the reduced 1 Hz pulse.
#[test]
fn test_ita46_strobe_cursor_reduced_table() {
    let cursor = StrobeCursor::new(0, true);
    assert_eq!(cursor.at(0), step(true, 500));
    assert_eq!(cursor.at(499), step(true, 500));
    assert_eq!(cursor.at(500), step(false, 1000));
    assert_eq!(cursor.at(1000), step(true, 1500));
}

/// ITA46 (Part 4 test 8): `next_edge_ms > now` away from `u64::MAX`; near it the edge
/// saturates to `u64::MAX` without panic.
#[test]
fn test_ita46_strobe_cursor_edges_and_saturation() {
    for reduced in [false, true] {
        for origin in [0_u64, 7, 1000, u64::MAX / 2] {
            let cursor = StrobeCursor::new(origin, reduced);
            for now in (origin..origin + 4000).chain([u64::MAX - 761, u64::MAX - 2000]) {
                let s = cursor.at(now);
                assert!(s.next_edge_ms > now, "{reduced} {origin} {now}");
            }
        }
        for (origin, now) in [
            (0, u64::MAX),
            (u64::MAX - 10, u64::MAX - 1),
            (u64::MAX, u64::MAX),
            (u64::MAX - 1, u64::MAX),
        ] {
            let s = StrobeCursor::new(origin, reduced).at(now);
            assert_eq!(s.next_edge_ms, u64::MAX, "{reduced} {origin} {now}");
            assert!(s.next_edge_ms >= now);
        }
        // Origin at u64::MAX: `now` before it reads as the origin (on).
        assert!(StrobeCursor::new(u64::MAX, reduced).at(5).on);
    }
}

// ---------------------------------------------------------------------------------------------
// Test 9: json_with_options.
// ---------------------------------------------------------------------------------------------

const fn opts(remote_view: bool, alarm: bool) -> WatchOptions {
    WatchOptions { remote_view, alarm }
}

/// ITA43 (Part 4 test 9): exact lines for the four option combinations; key order `state`,
/// `available`, `sequence`, [`remote_view`], `alarm`.
#[test]
fn test_ita43_json_with_options_exact_lines() {
    let view = LockView {
        state: ViewState::Scanning,
        sequence: 7,
        remote_view: true,
    };
    let base = r#"{"state":"scanning","available":true,"sequence":7}"#;
    assert_eq!(json_with_options(&view, opts(false, false), true), base);
    assert_eq!(json_with_options(&view, opts(false, false), false), base);
    assert_eq!(
        json_with_options(&view, opts(true, false), true),
        r#"{"state":"scanning","available":true,"sequence":7,"remote_view":true}"#
    );
    assert_eq!(
        json_with_options(&view, opts(false, true), true),
        r#"{"state":"scanning","available":true,"sequence":7,"alarm":true}"#
    );
    assert_eq!(
        json_with_options(&view, opts(false, true), false),
        r#"{"state":"scanning","available":true,"sequence":7,"alarm":false}"#
    );
    assert_eq!(
        json_with_options(&view, opts(true, true), false),
        r#"{"state":"scanning","available":true,"sequence":7,"remote_view":true,"alarm":false}"#
    );
    assert_eq!(
        json_with_options(&view, opts(true, true), true),
        r#"{"state":"scanning","available":true,"sequence":7,"remote_view":true,"alarm":true}"#
    );
}

/// ITA43 (Part 4 test 9): `alarm` is independent of `available`.
#[test]
fn test_ita43_json_with_options_alarm_without_daemon() {
    assert_eq!(
        json_with_options(&LockView::UNAVAILABLE, opts(false, true), true),
        r#"{"state":"idle","available":false,"sequence":0,"alarm":true}"#
    );
    assert_eq!(
        json_with_options(&LockView::UNAVAILABLE, opts(true, true), true),
        r#"{"state":"idle","available":false,"sequence":0,"remote_view":false,"alarm":true}"#
    );
}

/// ITA43 (Part 4 test 9): with the alarm option off the line is `json` / `json_with_remote_view`
/// byte for byte, whatever the alarm value.
#[test]
fn test_ita43_json_with_options_alarm_off_is_unchanged() {
    for state in [
        ViewState::Unavailable,
        ViewState::Idle,
        ViewState::Scanning,
        ViewState::NotRecognized,
        ViewState::AwaitingIntent,
    ] {
        for (sequence, remote_view) in [(0, false), (3, true), (u64::MAX, false), (u64::MAX, true)]
        {
            let view = LockView {
                state,
                sequence,
                remote_view,
            };
            for alarm in [false, true] {
                assert_eq!(
                    json_with_options(&view, opts(false, false), alarm),
                    json(&view)
                );
                assert_eq!(
                    json_with_options(&view, opts(true, false), alarm),
                    json_with_remote_view(&view)
                );
            }
        }
    }
}

/// ITA43 (Part 4 test 9): the worst-case line of §4.2.3 is 112 bytes with its newline and fits
/// `MAX_ALARM_JSON_LINE_BYTES`; every real line fits too.
#[test]
fn test_ita43_json_with_options_line_bound() {
    let worst = r#"{"state":"awaiting_intent","available":false,"sequence":18446744073709551615,"remote_view":false,"alarm":false}"#;
    let worst_with_newline = worst.len() + 1;
    assert_eq!(worst_with_newline, 112);
    assert!(worst_with_newline <= MAX_ALARM_JSON_LINE_BYTES);
    let longest_real = LockView {
        state: ViewState::AwaitingIntent,
        sequence: u64::MAX,
        remote_view: false,
    };
    let line = json_with_options(&longest_real, opts(true, true), false);
    assert_eq!(
        line,
        r#"{"state":"awaiting_intent","available":true,"sequence":18446744073709551615,"remote_view":false,"alarm":false}"#
    );
    let line_with_newline = line.len() + 1;
    assert!(line_with_newline <= MAX_ALARM_JSON_LINE_BYTES);
}

// ---------------------------------------------------------------------------------------------
// Test 10: watch_with_options on a fake clock and a scripted view source.
// ---------------------------------------------------------------------------------------------

/// Fake time shared by the clock, the scripted source and the closures.
type Now = Rc<Cell<u64>>;

struct FakeClock {
    now: Now,
    sleeps: Rc<RefCell<Vec<u64>>>,
}

impl WatchClock for FakeClock {
    fn now_ms(&self) -> u64 {
        self.now.get()
    }

    fn sleep(&mut self, duration: Duration) {
        let ms = u64::try_from(duration.as_millis()).unwrap();
        self.sleeps.borrow_mut().push(ms);
        self.now.set(self.now.get() + ms);
    }
}

/// Scripted daemon: the i-th poll returns `views[min(i, last)]` and `delays[min(i, last)]`, and
/// records the fake time of every poll.
struct Script {
    now: Now,
    views: Vec<LockView>,
    delays: Vec<u64>,
    polls: Vec<u64>,
}

impl ViewSource for Script {
    fn poll(&mut self) -> (LockView, Duration) {
        let i = self.polls.len();
        self.polls.push(self.now.get());
        let view = self.views[i.min(self.views.len() - 1)];
        let delay = self.delays[i.min(self.delays.len() - 1)];
        (view, Duration::from_millis(delay))
    }
}

/// The daemon back-off delays of a failing daemon: polls at 0, 1000, 3000, 7000, 11000 ms.
const DELAYS: [u64; 4] = [1000, 2000, 4000, 4000];
const POLL_TIMES: [u64; 5] = [0, 1000, 3000, 7000, 11_000];
/// The loop runs while the fake time is below this (the poll at 11000 happens, the next at
/// 15000 does not).
const END_MS: u64 = 11_500;
/// Guard against a loop that never sleeps.
const MAX_ITERATIONS: usize = 100_000;

struct Run {
    lines: Vec<String>,
    polls: Vec<u64>,
    sleeps: Vec<u64>,
    alarm_reads: Vec<u64>,
}

fn run_watch(views: Vec<LockView>, options: WatchOptions, alarm_at: &dyn Fn(u64) -> bool) -> Run {
    let now: Now = Rc::new(Cell::new(0));
    let sleeps = Rc::new(RefCell::new(Vec::new()));
    let mut clock = FakeClock {
        now: Rc::clone(&now),
        sleeps: Rc::clone(&sleeps),
    };
    let mut source = Script {
        now: Rc::clone(&now),
        views,
        delays: DELAYS.to_vec(),
        polls: Vec::new(),
    };
    let reads = RefCell::new(Vec::new());
    let iterations = Cell::new(0_usize);
    let keep_running = || {
        iterations.set(iterations.get() + 1);
        assert!(
            iterations.get() < MAX_ITERATIONS,
            "the watch loop spins without sleeping"
        );
        now.get() < END_MS
    };
    let alarm = || {
        let t = now.get();
        reads.borrow_mut().push(t);
        alarm_at(t)
    };
    let mut out = Vec::new();
    soos_lockstatus::poll::watch_with_options(
        &mut source,
        &mut out,
        &keep_running,
        options,
        &alarm,
        &mut clock,
    )
    .unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(text.is_empty() || text.ends_with('\n'), "{text:?}");
    let lines = text.lines().map(str::to_owned).collect();
    let alarm_reads = reads.borrow().clone();
    let sleeps = sleeps.borrow().clone();
    Run {
        lines,
        polls: source.polls,
        sleeps,
        alarm_reads,
    }
}

const IDLE_1: LockView = LockView {
    state: ViewState::Idle,
    sequence: 1,
    remote_view: false,
};

/// ITA43 (Part 4 test 10): with the alarm on, every sleep is at most 500 ms, the signal is read
/// at least every 500 ms of fake time, and the daemon is polled exactly at the scripted times,
/// the same as with the alarm off (no extra daemon traffic).
#[test]
fn test_ita43_watch_alarm_cadence_without_extra_daemon_polls() {
    let off = run_watch(vec![IDLE_1], opts(false, false), &|_| false);
    assert_eq!(
        off.polls, POLL_TIMES,
        "alarm off: polls at the scripted times"
    );

    let on = run_watch(vec![IDLE_1], opts(false, true), &|_| false);
    assert_eq!(on.polls, POLL_TIMES, "alarm on: the same daemon polls");
    assert_eq!(on.polls.len(), off.polls.len(), "no extra daemon traffic");
    assert!(!on.sleeps.is_empty());
    for s in &on.sleeps {
        assert!(*s <= ALARM_WATCH_POLL_MS, "sleep {s} ms with the alarm on");
    }
    assert_eq!(
        on.alarm_reads.first(),
        Some(&0),
        "the signal is read at the start"
    );
    for pair in on.alarm_reads.windows(2) {
        assert!(
            pair[1] - pair[0] <= ALARM_WATCH_POLL_MS,
            "alarm reads at {} and {}",
            pair[0],
            pair[1]
        );
    }
    let last = *on.alarm_reads.last().unwrap();
    assert!(
        last + ALARM_WATCH_POLL_MS >= END_MS,
        "the signal is read until the end (last read at {last})"
    );
}

/// ITA43 (Part 4 test 10): with the alarm off the closure is never called and every sleep is
/// the scripted daemon delay.
#[test]
fn test_ita43_watch_alarm_off_never_reads_the_signal() {
    for remote_view in [false, true] {
        let run = run_watch(vec![IDLE_1], opts(remote_view, false), &|_| true);
        assert!(
            run.alarm_reads.is_empty(),
            "the alarm closure is never called"
        );
        assert_eq!(run.polls, POLL_TIMES);
        assert!(run.sleeps.len() >= run.polls.len() - 1, "{:?}", run.sleeps);
        for (i, s) in run.sleeps.iter().enumerate() {
            assert_eq!(*s, DELAYS[i.min(DELAYS.len() - 1)], "sleep {i}");
        }
        assert!(run.lines.iter().all(|l| !l.contains("alarm")));
    }
}

/// ITA43 (Part 4 test 10): a change of the alarm alone writes exactly one line; a stable alarm
/// writes nothing more.
#[test]
fn test_ita43_watch_alarm_change_alone_writes_one_line() {
    // Live in [2000, 5000): two changes, none at a daemon poll.
    let run = run_watch(vec![IDLE_1], opts(false, true), &|t| {
        (2000..5000).contains(&t)
    });
    assert_eq!(
        run.lines,
        [
            r#"{"state":"idle","available":true,"sequence":1,"alarm":false}"#,
            r#"{"state":"idle","available":true,"sequence":1,"alarm":true}"#,
            r#"{"state":"idle","available":true,"sequence":1,"alarm":false}"#,
        ]
    );
    let stable = run_watch(vec![IDLE_1], opts(false, true), &|_| true);
    assert_eq!(
        stable.lines,
        [r#"{"state":"idle","available":true,"sequence":1,"alarm":true}"#]
    );
    let with_remote_view = run_watch(vec![IDLE_1], opts(true, true), &|t| t >= 4000);
    assert_eq!(
        with_remote_view.lines,
        [
            r#"{"state":"idle","available":true,"sequence":1,"remote_view":false,"alarm":false}"#,
            r#"{"state":"idle","available":true,"sequence":1,"remote_view":false,"alarm":true}"#,
        ]
    );
}

/// ITA43 (Part 4 test 10): with the alarm on and the daemon unavailable, the alarm is still
/// reported (`available: false`, `alarm: true`).
#[test]
fn test_ita43_watch_alarm_is_independent_of_the_daemon() {
    let run = run_watch(vec![LockView::UNAVAILABLE], opts(false, true), &|_| true);
    assert_eq!(
        run.lines,
        [r#"{"state":"idle","available":false,"sequence":0,"alarm":true}"#]
    );
}

/// ITA43 (Part 4 test 10, evaluator round 2 N1): with the alarm off, the lines are the
/// expected `json` / `json_with_remote_view` strings of the scripted views (one per change of
/// the key tuple; a change of `remote_view` alone writes a line only with `remote_view`).
#[test]
fn test_ita43_watch_alarm_off_lines_are_the_plain_lines() {
    let views = vec![
        LockView::UNAVAILABLE,
        LockView {
            state: ViewState::Scanning,
            sequence: 1,
            remote_view: false,
        },
        LockView {
            state: ViewState::Scanning,
            sequence: 1,
            remote_view: true,
        },
        LockView {
            state: ViewState::NotRecognized,
            sequence: 2,
            remote_view: true,
        },
        LockView {
            state: ViewState::NotRecognized,
            sequence: 2,
            remote_view: true,
        },
    ];
    let base = run_watch(views.clone(), opts(false, false), &|_| true);
    assert_eq!(
        base.lines,
        [
            r#"{"state":"idle","available":false,"sequence":0}"#,
            r#"{"state":"scanning","available":true,"sequence":1}"#,
            r#"{"state":"not_recognized","available":true,"sequence":2}"#,
        ]
    );
    let remote = run_watch(views.clone(), opts(true, false), &|_| true);
    assert_eq!(
        remote.lines,
        [
            r#"{"state":"idle","available":false,"sequence":0,"remote_view":false}"#,
            r#"{"state":"scanning","available":true,"sequence":1,"remote_view":false}"#,
            r#"{"state":"scanning","available":true,"sequence":1,"remote_view":true}"#,
            r#"{"state":"not_recognized","available":true,"sequence":2,"remote_view":true}"#,
        ]
    );
    // The same script with the alarm on adds the key to the same changes (alarm stable).
    let alarm = run_watch(views, opts(true, true), &|_| false);
    assert_eq!(
        alarm.lines,
        [
            r#"{"state":"idle","available":false,"sequence":0,"remote_view":false,"alarm":false}"#,
            r#"{"state":"scanning","available":true,"sequence":1,"remote_view":false,"alarm":false}"#,
            r#"{"state":"scanning","available":true,"sequence":1,"remote_view":true,"alarm":false}"#,
            r#"{"state":"not_recognized","available":true,"sequence":2,"remote_view":true,"alarm":false}"#,
        ]
    );
}

/// ITA43 (Part 4 test 10): the first write error ends the loop and is returned.
#[test]
fn test_ita43_watch_with_options_returns_the_write_error() {
    struct Broken;
    impl std::io::Write for Broken {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let now: Now = Rc::new(Cell::new(0));
    let mut clock = FakeClock {
        now: Rc::clone(&now),
        sleeps: Rc::new(RefCell::new(Vec::new())),
    };
    let mut source = Script {
        now: Rc::clone(&now),
        views: vec![IDLE_1],
        delays: DELAYS.to_vec(),
        polls: Vec::new(),
    };
    let err = soos_lockstatus::poll::watch_with_options(
        &mut source,
        &mut Broken,
        &|| now.get() < END_MS,
        opts(false, true),
        &|| true,
        &mut clock,
    )
    .expect_err("a broken pipe ends the loop");
    assert_eq!(err.kind(), std::io::ErrorKind::BrokenPipe);
    assert_eq!(source.polls, [0], "no poll after the failed write");
}
