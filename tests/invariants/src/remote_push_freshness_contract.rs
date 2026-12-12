//! Contracts of the Web Push freshness check (security review 2026-11-10 finding PPHN-03,
//! GitHub #568, ADR 2026-12-12 "Web Push Freshness: Event Time in the Visible Text and a Worker
//! Check for Late Notifications", architect spec `AI/architect_spec_push_freshness.md`; matrix
//! PFR4, PFR5):
//!
//! - PFR4 the behaviour of `crates/remote/assets/sw.js` under Node's `vm` module: a fresh alert
//!   or back-online notice is shown as sent, a late, undated or wrongly dated one shows the
//!   fixed late text under its own tag, both on the raw-payload path (`event.data`) and on the
//!   mutable Declarative Web Push path (`event.notification`); the push path makes no request.
//!   Skipped, with a message, when `node` is not installed outside CI; fails when `CI` is set;
//! - PFR5 static wiring: the worker's constants mirror the Rust ones, every payload struct is
//!   mutable, the late tag and text exist, the page states that the phone does not confirm
//!   receipt, and the documentation, ADR and matrix rows exist.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::print_stderr,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing; \
              a skipped behaviour check (no node) says so on stderr"
)]

use std::fs;
use std::process::Command;

use crate::remote_companion_contract::{read, strip_comments, workspace_root};

const SW_JS: &str = "crates/remote/assets/sw.js";
const APP_JS: &str = "crates/remote/assets/app.js";
// The payload builders moved to `soos-push-core` (GitHub #671; path migration only).
const PUSH_RS: &str = "crates/push-core/src/push.rs";
const REMOTE_LIB: &str = "crates/remote/src/lib.rs";
const REMOTE_DOC: &str = "Docs/REMOTE_COMPANION.md";
const DECISIONS: &str = "AI/DECISIONS.md";
const MATRIX: &str = "AI/VERIFICATION_MATRIX.md";

const ADR_TITLE: &str =
    "Web Push Freshness: Event Time in the Visible Text and a Worker Check for Late Notifications";
const LATE_BODY: &str = "Late or repeated notification \u{2014} open soos for current alerts";
const DELIVERED_TEXT: &str =
    "The push service accepted the last notification; the phone does not confirm receipt";

/// The phone clock of every scripted case (2027-01-15 08:00 UTC).
const NOW_MS: u64 = 1_800_000_000_000;
const TTL_MS: u64 = 43_200 * 1000;
const SLACK_MS: u64 = 3_600_000;

/// Loads `sw.js` into a fresh `vm` context per case, with `Date.now()` pinned to the case's
/// `now`, dispatches one `push` event and prints one line per case:
/// `count|fetches|title|body|tag|renotify|timestamp` of the notifications shown (the first one).
const HARNESS: &str = r#"
"use strict";
const vm = require("vm");
const fs = require("fs");
const src = fs.readFileSync(process.argv[2], "utf8");
const cases = JSON.parse(fs.readFileSync(process.argv[3], "utf8"));
async function run(c) {
  const handlers = {};
  const shown = [];
  const waits = [];
  let fetches = 0;
  const self = {
    addEventListener: (type, fn) => { handlers[type] = fn; },
    registration: {
      showNotification: (title, options) => {
        shown.push({ title: title, options: options });
        return Promise.resolve();
      },
      pushManager: {},
    },
    clients: {},
  };
  const ctx = vm.createContext({
    self: self,
    fetch: () => { fetches += 1; return Promise.reject(new Error("no network")); },
    setTimeout: setTimeout,
    clearTimeout: clearTimeout,
    AbortController: AbortController,
    TextEncoder: TextEncoder,
  });
  vm.runInContext("Date.now = function () { return " + c.now + "; };", ctx);
  vm.runInContext(src, ctx, { filename: "sw.js" });
  let data = null;
  if (c.raw !== undefined) {
    data = { json: () => JSON.parse(c.raw), text: () => c.raw };
  } else if (c.payload !== undefined) {
    data = { json: () => JSON.parse(JSON.stringify(c.payload)) };
  }
  const event = { data: data, waitUntil: (p) => { waits.push(p); } };
  if (c.notification !== undefined) {
    event.notification = c.notification;
  }
  handlers.push(event);
  await Promise.all(waits);
  const first = shown.length > 0 ? shown[0] : { title: "", options: {} };
  const o = first.options;
  return [shown.length, fetches, first.title, o.body, o.tag, o.renotify, o.timestamp].join("|");
}
(async () => {
  const out = [];
  for (const c of cases) {
    out.push(await run(c));
  }
  process.stdout.write(out.join("\n"));
})().catch((e) => { process.stderr.write(String(e && e.stack)); process.exit(2); });
"#;

fn node_available() -> bool {
    Command::new("node")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// What one case showed.
struct Shown {
    count: usize,
    fetches: usize,
    title: String,
    body: String,
    tag: String,
    renotify: String,
    timestamp: String,
}

/// Runs the harness over `cases` (JSON objects); `None` when `node` is absent.
fn run_worker(cases: &[String]) -> Option<Vec<Shown>> {
    if !node_available() {
        // Never a silent pass in CI: there the behaviour check is mandatory.
        assert!(
            std::env::var_os("CI").is_none(),
            "node is required in CI for the sw.js behaviour check (PFR4)"
        );
        eprintln!("node not installed: sw.js behaviour check skipped");
        return None;
    }
    let dir = std::env::temp_dir().join(format!("soos_pfr4_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let harness = dir.join("harness.cjs");
    let input = dir.join("cases.json");
    fs::write(&harness, HARNESS).unwrap();
    fs::write(&input, format!("[{}]", cases.join(","))).unwrap();
    let out = Command::new("node")
        .arg(&harness)
        .arg(workspace_root().join(SW_JS))
        .arg(&input)
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&dir);
    assert!(
        out.status.success(),
        "node harness: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    let results: Vec<Shown> = text
        .split('\n')
        .map(|line| {
            let f: Vec<&str> = line.split('|').collect();
            assert_eq!(f.len(), 7, "{line}");
            Shown {
                count: f[0].parse().unwrap(),
                fetches: f[1].parse().unwrap(),
                title: f[2].to_string(),
                body: f[3].to_string(),
                tag: f[4].to_string(),
                renotify: f[5].to_string(),
                timestamp: f[6].to_string(),
            }
        })
        .collect();
    assert_eq!(results.len(), cases.len());
    Some(results)
}

/// A raw-path payload of `kind` as the companion renders it; `time` (a JSON value text) is
/// both `notification.timestamp` and `notification.data.t`.
fn payload(kind: &str, tag: &str, time: Option<&str>) -> String {
    let ts = time.map_or(String::new(), |t| {
        format!(",\"timestamp\":{t},\"data\":{{\"t\":{t}}}")
    });
    format!(
        "{{\"now\":{NOW_MS},\"payload\":{{\"web_push\":8030,\"mutable\":true,\"notification\":{{\"title\":\"Failed password on your PC\",\"body\":\"3 wrong passwords \u{2014} lock screen, your account \u{b7} 2027-01-15 07:59 UTC\",\"navigate\":\"https://pc.tail1234.ts.net/\",\"lang\":\"en\",\"tag\":\"{tag}\"{ts}}},\"soos\":{{\"v\":1,\"kind\":\"{kind}\"}}}}}}"
    )
}

/// The mutable declarative path as WebKit builds it: no `event.data`, the proposed
/// notification only, whose `timestamp` is its creation time (WebKit's declarative parser
/// drops the payload's `timestamp`) and whose `data` keeps the payload's `{"t": time}`.
fn declarative(tag: &str, time: u64) -> String {
    format!(
        "{{\"now\":{NOW_MS},\"notification\":{{\"title\":\"Your PC is back online\",\"body\":\"Offline for 12 min (network lost) \u{b7} 2027-01-15 07:59 UTC\",\"tag\":\"{tag}\",\"timestamp\":{NOW_MS},\"data\":{{\"t\":{time}}}}}}}"
    )
}

/// The one notification a case showed, after the common checks.
fn single(results: &[Shown], i: usize) -> &Shown {
    let r = &results[i];
    assert_eq!(r.fetches, 0, "case {i}: the push path makes no request");
    assert_eq!(r.count, 1, "case {i}: exactly one notification");
    assert_eq!(r.renotify, "true", "case {i}");
    r
}

/// PFR4 (GitHub #568, regression test of the issue): a payload whose event time is older than
/// the TTL plus the slack, undated or wrongly dated, never shows its stored title and body.
#[test]
fn test_pfr4_service_worker_freshness_behaviour() {
    let fresh = (NOW_MS - 60_000).to_string();
    let bound = (NOW_MS - (TTL_MS + SLACK_MS)).to_string();
    let past_bound = (NOW_MS - (TTL_MS + SLACK_MS) - 1).to_string();
    let day_old_ms = NOW_MS - 24 * 3_600_000;
    let day_old = day_old_ms.to_string();
    let ahead = (NOW_MS + 3_600_000).to_string();
    let cases = vec![
        // 0: a fresh alert is shown as sent, with its event time.
        payload("alerts", "soos-alerts", Some(&fresh)),
        // 1: a 24-hour-old alert (the issue's regression case) is late.
        payload("alerts", "soos-alerts", Some(&day_old)),
        // 2: exactly at the bound: still fresh.
        payload("alerts", "soos-alerts", Some(&bound)),
        // 3: one millisecond past the bound: late.
        payload("alerts", "soos-alerts", Some(&past_bound)),
        // 4: an undated alert is late (fail closed).
        payload("alerts", "soos-alerts", None),
        // 5: a wrongly typed time is late.
        payload("alerts", "soos-alerts", Some("\"1800000000000\"")),
        // 6: a day-old back-online notice is late.
        payload("back_online", "soos-online", Some(&day_old)),
        // 7: a fresh back-online notice keeps its own tag.
        payload("back_online", "soos-online", Some(&fresh)),
        // 8: the test notification has no event time and is shown.
        payload("test", "soos-test", None),
        // 9: an activity notice has no event time and is shown.
        payload("activity", "soos-activity", None),
        // 10: mutable declarative path (WebKit model: `timestamp` = now), late back-online notice.
        declarative("soos-online", day_old_ms),
        // 11: mutable declarative path, fresh back-online notice.
        declarative("soos-online", NOW_MS - 60_000),
        // 12: mutable declarative path, late alert.
        declarative("soos-alerts", day_old_ms),
        // 13: no payload at all: the generic text.
        format!("{{\"now\":{NOW_MS}}}"),
        // 14: an unreadable payload: the generic text.
        format!("{{\"now\":{NOW_MS},\"raw\":\"not json\"}}"),
        // 15: a time ahead of the phone clock (clock skew) is not late.
        payload("alerts", "soos-alerts", Some(&ahead)),
        // 16: an alert without a `soos` kind falls back to the notification tag: late.
        format!(
            "{{\"now\":{NOW_MS},\"payload\":{{\"web_push\":8030,\"notification\":{{\"title\":\"Failed password on your PC\",\"body\":\"old\",\"navigate\":\"https://pc.tail1234.ts.net/\",\"tag\":\"soos-alerts\",\"timestamp\":{day_old},\"data\":{{\"t\":{day_old}}}}}}}}}"
        ),
        // 17: a Number.MAX_VALUE-like time is not finite-safe: late.
        payload("alerts", "soos-alerts", Some("1e400")),
        // 18: WebKit, no `data`: `timestamp` is the creation time ("now") and is never trusted,
        // so the undated message is late (fail closed).
        format!(
            "{{\"now\":{NOW_MS},\"notification\":{{\"title\":\"Failed password on your PC\",\"body\":\"old\",\"tag\":\"soos-alerts\",\"timestamp\":{NOW_MS}}}}}"
        ),
        // 19: raw path, a fresh `timestamp` without `data.t`: late (only `data.t` counts).
        format!(
            "{{\"now\":{NOW_MS},\"payload\":{{\"web_push\":8030,\"mutable\":true,\"notification\":{{\"title\":\"Failed password on your PC\",\"body\":\"old\",\"navigate\":\"https://pc.tail1234.ts.net/\",\"tag\":\"soos-alerts\",\"timestamp\":{fresh}}},\"soos\":{{\"v\":1,\"kind\":\"alerts\"}}}}}}"
        ),
        // 20: WebKit model, the issue's regression case on Safari: `timestamp` = now, the
        // 24-hour-old event time only in `data`: late.
        declarative("soos-alerts", day_old_ms),
    ];
    let Some(results) = run_worker(&cases) else {
        return;
    };
    let shown_as_sent = |i: usize, tag: &str| {
        let r = single(&results, i);
        assert_ne!(r.title, "soos", "case {i}: {}", r.body);
        assert_ne!(r.body, LATE_BODY, "case {i}");
        assert_eq!(r.tag, tag, "case {i}");
    };
    let late = |i: usize| {
        let r = single(&results, i);
        assert_eq!(r.title, "soos", "case {i}");
        assert_eq!(r.body, LATE_BODY, "case {i}");
        assert_eq!(
            r.tag, "soos-late",
            "case {i}: never replaces a current alert"
        );
    };
    shown_as_sent(0, "soos-alerts");
    let r = single(&results, 0);
    assert_eq!(r.title, "Failed password on your PC");
    assert!(r.body.ends_with("2027-01-15 07:59 UTC"), "{}", r.body);
    assert_eq!(
        r.timestamp, fresh,
        "the event time reaches the notification"
    );
    late(1);
    shown_as_sent(2, "soos-alerts");
    late(3);
    late(4);
    late(5);
    late(6);
    shown_as_sent(7, "soos-online");
    shown_as_sent(8, "soos-test");
    shown_as_sent(9, "soos-activity");
    late(10);
    shown_as_sent(11, "soos-online");
    assert_eq!(single(&results, 11).title, "Your PC is back online");
    late(12);
    for i in [13, 14] {
        let r = single(&results, i);
        assert_eq!(r.title, "soos", "case {i}");
        assert_eq!(r.body, "New security alert \u{2014} open soos", "case {i}");
        assert_eq!(r.tag, "soos-alerts", "case {i}");
    }
    shown_as_sent(15, "soos-alerts");
    late(16);
    late(17);
    late(18);
    late(19);
    late(20);
}

fn js_number(code: &str, name: &str) -> u64 {
    let needle = format!("const {name} = ");
    let at = code
        .find(&needle)
        .unwrap_or_else(|| panic!("sw.js defines {name}"));
    code[at + needle.len()..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap()
}

fn rust_number(code: &str, name: &str) -> u64 {
    let needle = format!("pub const {name}: ");
    let at = code
        .find(&needle)
        .unwrap_or_else(|| panic!("lib.rs defines {name}"));
    let rest = &code[at + needle.len()..];
    let eq = rest.find("= ").unwrap();
    rest[eq + 2..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '_')
        .filter(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap()
}

/// PFR5 (GitHub #568): static wiring of the freshness check.
#[test]
fn test_pfr5_freshness_wiring_and_traceability() {
    let sw = read(SW_JS);
    let code = strip_comments(&sw);
    let lib = read(REMOTE_LIB);
    for name in ["PUSH_TTL_S", "PUSH_FRESHNESS_SLACK_MS"] {
        assert_eq!(
            js_number(&code, name),
            rust_number(&lib, name),
            "sw.js mirrors {name}"
        );
    }
    assert_eq!(rust_number(&lib, "PUSH_FRESHNESS_SLACK_MS"), SLACK_MS);
    assert_eq!(rust_number(&lib, "PUSH_TTL_S") * 1000, TTL_MS);
    for needle in [
        "\"soos-late\"",
        LATE_BODY,
        "event.notification",
        "notification.data",
    ] {
        assert!(code.contains(needle), "sw.js must contain {needle}");
    }
    assert!(
        !code.contains("notification.timestamp"),
        "sw.js never trusts notification.timestamp (WebKit drops it; GitHub #568)"
    );
    for forbidden in ["indexedDB", "localStorage", "caches", "setInterval"] {
        assert!(!code.contains(forbidden), "sw.js must not use {forbidden}");
    }
    let push = read(PUSH_RS);
    assert!(push.contains("pub fn utc_minute_label(unix_ms: u64) -> String"));
    assert!(
        push.contains("    data: Option<EventTime>,\n")
            && push.contains("struct EventTime {\n    t: u64,\n}"),
        "the event time travels in notification.data.t"
    );
    assert_eq!(
        push.matches("    mutable: bool,\n").count(),
        3,
        "the alert/test, back-online and activity payload structs are mutable"
    );
    assert!(
        push.matches("mutable: true,").count() >= 4,
        "every payload builder sets mutable"
    );
    let app = read(APP_JS);
    assert!(app.contains(DELIVERED_TEXT), "the page names the limit");
    let doc = read(REMOTE_DOC);
    for needle in ["soos-late", "mutable", "does not confirm receipt", "UTC"] {
        assert!(doc.contains(needle), "REMOTE_COMPANION.md names {needle}");
    }
    assert!(
        read(DECISIONS).contains(ADR_TITLE),
        "the ADR of GitHub #568"
    );
    let matrix = read(MATRIX);
    for n in 1..=6 {
        assert!(
            matrix
                .lines()
                .any(|l| l.starts_with(&format!("| PFR{n} |"))),
            "matrix row PFR{n}"
        );
    }
}
