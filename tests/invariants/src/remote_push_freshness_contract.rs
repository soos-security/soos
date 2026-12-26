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

use crate::remote_companion_contract::{
    read, strip_comments, sw_checked_for, sw_delivery_block, workspace_root, SW_DELIVERY_EXEMPT,
};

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
    // Owner-approved contract migration (2026-12-12, GitHub #568): only `indexedDB` is
    // checked outside the delivery block (`sw_checked_for`); the other bans cover it.
    for forbidden in ["indexedDB", "localStorage", "caches", "setInterval"] {
        assert!(
            !strip_comments(&sw_checked_for(&sw, forbidden)).contains(forbidden),
            "sw.js must not use {forbidden}"
        );
    }
    let push = read(PUSH_RS);
    assert!(push.contains("pub fn utc_minute_label(unix_ms: u64) -> String"));
    // Contract migration (GitHub #568 follow-ups): `notification.data` now also carries the
    // sequence number and the receipt tag; the event time is still its `t`.
    assert!(
        push.contains("    data: Option<NotificationData>,\n")
            && push.contains("struct NotificationData {\n    #[serde(skip_serializing_if = \"Option::is_none\")]\n    t: Option<u64>,\n"),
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

// ---------------------------------------------------------------------------------------
// PSQ8, PSQ9 — sequence numbers and delivery receipts (GitHub #568 follow-ups, ADR
// 2026-12-12 "Web Push Sequence Numbers and Authenticated Delivery Receipts")
// ---------------------------------------------------------------------------------------

const ROUTES_RS: &str = "crates/remote/src/routes.rs";
const REMOTE_PUSH_RS: &str = "crates/remote/src/push.rs";
const PUSH_CORE_LIB: &str = "crates/push-core/src/lib.rs";
const RECEIPT_ADR_TITLE: &str = "Web Push Sequence Numbers and Authenticated Delivery Receipts";

/// The PFR4 harness extended to scenarios (PSQ9): one `vm` context per scenario, so the worker
/// keeps one fake IndexedDB across its pushes; each push is dispatched after the previous one
/// settled. The fake IndexedDB is `ok` (in memory, one value per key, the upgrade on first
/// open), `broken` (every open fails) or `absent` (no `indexedDB` global); `fetch` resolves
/// (`ok`), rejects (`reject`) or throws synchronously (`throw`). Prints one line per push:
/// `count|fetches|title|body|tag|url|action|body|credentials|stored` (the last request of that
/// push, empty when none; `stored` is the stored highest number after the push).
const SCENARIO_HARNESS: &str = r#"
"use strict";
const vm = require("vm");
const fs = require("fs");
const src = fs.readFileSync(process.argv[2], "utf8");
const scenarios = JSON.parse(fs.readFileSync(process.argv[3], "utf8"));
function fakeIndexedDb(databases) {
  return {
    open: (name, version) => {
      const request = {};
      setTimeout(() => {
        let db = databases[name];
        const created = db === undefined;
        if (created) {
          db = { stores: {} };
          databases[name] = db;
        }
        const handle = {
          createObjectStore: (store) => { db.stores[store] = {}; },
          transaction: (store, mode) => {
            if (db.stores[store] === undefined || mode !== "readwrite") {
              throw new Error("no such store or mode");
            }
            const tx = {};
            const values = db.stores[store];
            tx.objectStore = () => ({
              get: (key) => {
                const read = {};
                setTimeout(() => {
                  read.result = values[key];
                  if (read.onsuccess) { read.onsuccess(); }
                  setTimeout(() => { if (tx.oncomplete) { tx.oncomplete(); } }, 0);
                }, 0);
                return read;
              },
              put: (value, key) => { values[key] = value; },
            });
            return tx;
          },
          close: () => {},
        };
        request.result = handle;
        if (created && request.onupgradeneeded) { request.onupgradeneeded(); }
        if (request.onsuccess) { request.onsuccess(); }
      }, 0);
      return request;
    },
  };
}
function brokenIndexedDb() {
  return {
    open: () => {
      const request = { error: new Error("broken") };
      setTimeout(() => { if (request.onerror) { request.onerror(); } }, 0);
      return request;
    },
  };
}
async function scenario(sc) {
  const handlers = {};
  const databases = {};
  let shown = [];
  let requests = [];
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
  const globals = {
    self: self,
    fetch: (url, init) => {
      requests.push({ url: url, init: init });
      if (sc.fetch === "throw") { throw new Error("no network"); }
      if (sc.fetch === "reject") { return Promise.reject(new Error("no network")); }
      return Promise.resolve({ status: 200 });
    },
    setTimeout: setTimeout,
    clearTimeout: clearTimeout,
    AbortController: AbortController,
    TextEncoder: TextEncoder,
  };
  if (sc.idb === "ok") { globals.indexedDB = fakeIndexedDb(databases); }
  if (sc.idb === "broken") { globals.indexedDB = brokenIndexedDb(); }
  const ctx = vm.createContext(globals);
  vm.runInContext("Date.now = function () { return " + sc.now + "; };", ctx);
  vm.runInContext(src, ctx, { filename: "sw.js" });
  const out = [];
  for (const push of sc.pushes) {
    shown = [];
    requests = [];
    const waits = [];
    let data = null;
    if (push.payload !== undefined) {
      data = { json: () => JSON.parse(JSON.stringify(push.payload)) };
    }
    const event = { data: data, waitUntil: (p) => { waits.push(p); } };
    if (push.notification !== undefined) {
      event.notification = push.notification;
    }
    handlers.push(event);
    await Promise.all(waits);
    const first = shown.length > 0 ? shown[0] : { title: "", options: {} };
    const last = requests.length > 0 ? requests[requests.length - 1] : null;
    const db = databases["soos-push"];
    const stored = db && db.stores.sequence ? db.stores.sequence.highest : undefined;
    out.push([
      shown.length,
      requests.length,
      first.title,
      first.options.body,
      first.options.tag,
      last ? last.url : "",
      last ? last.init.headers["X-Soos-Action"] : "",
      last ? last.init.body : "",
      last ? last.init.credentials + "/" + last.init.method : "",
      stored === undefined ? "" : String(stored),
    ].join("|"));
  }
  return out.join("\n");
}
(async () => {
  const out = [];
  for (const sc of scenarios) {
    out.push(await scenario(sc));
  }
  process.stdout.write(out.join("\n=====\n"));
})().catch((e) => { process.stderr.write(String(e && e.stack)); process.exit(2); });
"#;

/// What one push of a scenario did.
struct PushRun {
    count: usize,
    fetches: usize,
    title: String,
    body: String,
    tag: String,
    url: String,
    action: String,
    request_body: String,
    mode: String,
    stored: String,
}

/// Runs the scenarios (JSON objects); `None` when `node` is absent outside CI.
fn run_scenarios(scenarios: &[String]) -> Option<Vec<Vec<PushRun>>> {
    if !node_available() {
        assert!(
            std::env::var_os("CI").is_none(),
            "node is required in CI for the sw.js behaviour check (PSQ9)"
        );
        eprintln!("node not installed: sw.js sequence and receipt check skipped");
        return None;
    }
    let dir = std::env::temp_dir().join(format!("soos_psq9_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let harness = dir.join("harness.cjs");
    let input = dir.join("scenarios.json");
    fs::write(&harness, SCENARIO_HARNESS).unwrap();
    fs::write(&input, format!("[{}]", scenarios.join(","))).unwrap();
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
    let runs: Vec<Vec<PushRun>> = text
        .split("\n=====\n")
        .map(|block| {
            block
                .split('\n')
                .map(|line| {
                    let f: Vec<&str> = line.split('|').collect();
                    assert_eq!(f.len(), 10, "{line}");
                    PushRun {
                        count: f[0].parse().unwrap(),
                        fetches: f[1].parse().unwrap(),
                        title: f[2].to_string(),
                        body: f[3].to_string(),
                        tag: f[4].to_string(),
                        url: f[5].to_string(),
                        action: f[6].to_string(),
                        request_body: f[7].to_string(),
                        mode: f[8].to_string(),
                        stored: f[9].to_string(),
                    }
                })
                .collect()
        })
        .collect();
    assert_eq!(runs.len(), scenarios.len());
    Some(runs)
}

/// A 22-character receipt tag of the test (`n` makes it distinct).
fn tag(n: u8) -> String {
    format!("Ab-_0123456789xyzXYZq{}", char::from(b'a' + n))
}

/// A raw-path payload of `kind` with `data` (a JSON object text, without braces) as its
/// `notification.data` members.
fn stamped(kind: &str, tag_name: &str, data: &str) -> String {
    format!(
        "{{\"payload\":{{\"web_push\":8030,\"mutable\":true,\"notification\":{{\"title\":\"Shown {kind}\",\"body\":\"Body {kind}\",\"navigate\":\"https://pc.tail1234.ts.net/\",\"lang\":\"en\",\"tag\":\"{tag_name}\",\"data\":{{{data}}}}},\"soos\":{{\"v\":1,\"kind\":\"{kind}\"}}}}}}"
    )
}

/// A stamped test notification with number `s` and tag `r` (untimed).
fn test_msg(s: u64, r: &str) -> String {
    stamped("test", "soos-test", &format!("\"s\":{s},\"r\":\"{r}\""))
}

/// A stamped alert with event time `t`.
fn alert_msg(t: u64, s: u64, r: &str) -> String {
    stamped(
        "alerts",
        "soos-alerts",
        &format!("\"t\":{t},\"s\":{s},\"r\":\"{r}\""),
    )
}

fn scenario(idb: &str, fetch: &str, pushes: &[String]) -> String {
    format!(
        "{{\"now\":{NOW_MS},\"idb\":\"{idb}\",\"fetch\":\"{fetch}\",\"pushes\":[{}]}}",
        pushes.join(",")
    )
}

/// PSQ9 (GitHub #568 follow-ups): the worker's sequence check and receipt under Node's `vm`
/// module, with a fake IndexedDB kept across the pushes of one scenario.
#[test]
fn test_psq9_service_worker_sequence_and_receipt_behaviour() {
    let fresh = NOW_MS - 60_000;
    let day_old = NOW_MS - 24 * 3_600_000;
    let (r1, r2, r3) = (tag(1), tag(2), tag(3));
    assert_eq!(r1.len(), 22);
    let scenarios = vec![
        // 0: a current message is shown and confirmed once; the same number again, a lower
        // one, then a higher one.
        scenario(
            "ok",
            "ok",
            &[
                test_msg(100, &r1),
                test_msg(100, &r1),
                test_msg(99, &r2),
                alert_msg(fresh, 101, &r3),
            ],
        ),
        // 1: a failed receipt (rejected, then thrown) is silent: the notification is shown.
        scenario("ok", "reject", &[test_msg(5, &r1)]),
        scenario("ok", "throw", &[test_msg(6, &r1)]),
        // 3: a broken storage: the time check alone decides, both are shown and confirmed.
        scenario("broken", "ok", &[test_msg(7, &r1), test_msg(7, &r1)]),
        // 4: no IndexedDB at all: the same.
        scenario("absent", "ok", &[test_msg(8, &r1)]),
        // 5: invalid stamps are late (fail closed) and confirm nothing; an unstamped message
        // (sent before this version) is shown without a receipt and stores nothing.
        scenario(
            "ok",
            "ok",
            &[
                stamped("test", "soos-test", "\"s\":10"),
                stamped("test", "soos-test", &format!("\"r\":\"{r1}\"")),
                stamped("test", "soos-test", &format!("\"s\":\"10\",\"r\":\"{r1}\"")),
                stamped("test", "soos-test", &format!("\"s\":0,\"r\":\"{r1}\"")),
                stamped("test", "soos-test", &format!("\"s\":1.5,\"r\":\"{r1}\"")),
                stamped(
                    "test",
                    "soos-test",
                    &format!("\"s\":9007199254740992,\"r\":\"{r1}\""),
                ),
                stamped("test", "soos-test", "\"s\":11,\"r\":\"short\""),
                stamped("test", "soos-test", "\"s\":11,\"r\":\"++++++++++++++++++++++\""),
                stamped("test", "soos-test", ""),
                test_msg(12, &r2),
            ],
        ),
        // 6: a late (day-old) stamped alert is late by time and does not advance the stored
        // number, so a fresh message with a lower number than the late one is still current.
        scenario(
            "ok",
            "ok",
            &[alert_msg(day_old, 200, &r1), alert_msg(fresh, 150, &r2)],
        ),
        // 7: the mutable declarative path (WebKit model: no event.data, the data kept).
        format!(
            "{{\"now\":{NOW_MS},\"idb\":\"ok\",\"fetch\":\"ok\",\"pushes\":[{0},{0}]}}",
            format!(
                "{{\"notification\":{{\"title\":\"Your PC is back online\",\"body\":\"b\",\"tag\":\"soos-online\",\"timestamp\":{NOW_MS},\"data\":{{\"t\":{fresh},\"s\":300,\"r\":\"{r1}\"}}}}}}"
            )
        ),
    ];
    let Some(runs) = run_scenarios(&scenarios) else {
        return;
    };
    let current = |run: &PushRun, label: &str, title: &str, seq: u64, r: &str| {
        assert_eq!(run.count, 1, "{label}: one notification");
        assert_eq!(run.title, title, "{label}");
        assert_ne!(run.body, LATE_BODY, "{label}");
        assert_eq!(run.fetches, 1, "{label}: one receipt");
        assert_eq!(run.url, "/api/push/receipt", "{label}");
        assert_eq!(run.action, "push-receipt", "{label}");
        assert_eq!(run.mode, "same-origin/POST", "{label}");
        assert_eq!(
            run.request_body,
            format!("{{\"s\":{seq},\"r\":\"{r}\"}}"),
            "{label}: the number and the tag only"
        );
    };
    let late = |run: &PushRun, label: &str| {
        assert_eq!(run.count, 1, "{label}: one notification");
        assert_eq!(run.title, "soos", "{label}");
        assert_eq!(run.body, LATE_BODY, "{label}");
        assert_eq!(run.tag, "soos-late", "{label}");
        assert_eq!(run.fetches, 0, "{label}: no receipt");
    };
    let s0 = &runs[0];
    current(&s0[0], "first", "Shown test", 100, &r1);
    assert_eq!(s0[0].stored, "100");
    late(&s0[1], "repeated");
    late(&s0[2], "older");
    assert_eq!(
        s0[2].stored, "100",
        "a lower number never lowers the stored one"
    );
    current(&s0[3], "next", "Shown alerts", 101, &r3);
    assert_eq!(s0[3].tag, "soos-alerts");
    assert_eq!(s0[3].stored, "101");
    for (i, label) in [(1, "rejected receipt"), (2, "thrown receipt")] {
        let run = &runs[i][0];
        assert_eq!(run.count, 1, "{label}");
        assert_eq!(run.title, "Shown test", "{label}");
        assert_eq!(run.fetches, 1, "{label}: one attempt, no retry");
    }
    current(&runs[3][0], "broken storage", "Shown test", 7, &r1);
    current(
        &runs[3][1],
        "broken storage, same number",
        "Shown test",
        7,
        &r1,
    );
    assert_eq!(runs[3][1].stored, "");
    current(&runs[4][0], "no storage", "Shown test", 8, &r1);
    let s5 = &runs[5];
    for (i, run) in s5.iter().enumerate().take(8) {
        late(run, &format!("invalid stamp {i}"));
        assert_eq!(run.stored, "", "invalid stamp {i} stores nothing");
    }
    assert_eq!(s5[8].count, 1);
    assert_eq!(s5[8].title, "Shown test", "unstamped: shown");
    assert_eq!(s5[8].fetches, 0, "unstamped: no receipt");
    assert_eq!(s5[8].stored, "", "unstamped: nothing stored");
    current(&s5[9], "after unstamped", "Shown test", 12, &r2);
    late(&runs[6][0], "day-old stamped alert");
    assert_eq!(runs[6][0].stored, "", "a late message stores nothing");
    current(&runs[6][1], "fresh after late", "Shown alerts", 150, &r2);
    current(
        &runs[7][0],
        "declarative",
        "Your PC is back online",
        300,
        &r1,
    );
    late(&runs[7][1], "declarative repeated");
}

/// PSQ8 (GitHub #568 follow-ups): static wiring. The `sw.js` delivery block is the worker's
/// only storage and only push-time request: one database, one store, one key, the number only;
/// one `fetch(` to the receipt path; the constants mirror the Rust ones. The receipt route is
/// never Funnel-public and needs no tailnet session; `verify_receipt` has one caller, the
/// route; the page shows the receipt; docs, ADR and matrix rows exist.
#[test]
fn test_psq8_receipt_wiring_and_traceability() {
    // The block is exempt from exactly the two bans of the owner decision (one integer in
    // IndexedDB, one receipt request); every other worker ban covers it too.
    assert_eq!(SW_DELIVERY_EXEMPT, ["indexedDB", "fetch("]);
    let sw = read(SW_JS);
    let block = strip_comments(sw_delivery_block(&sw));
    assert_eq!(block.matches("indexedDB").count(), 1, "one IndexedDB use");
    assert!(block.contains("indexedDB.open(SEQUENCE_DB, 1)"));
    for needle in [
        "const SEQUENCE_DB = \"soos-push\";",
        "const SEQUENCE_STORE = \"sequence\";",
        "const SEQUENCE_KEY = \"highest\";",
        "store.put(seq, SEQUENCE_KEY)",
        "db.transaction(SEQUENCE_STORE, \"readwrite\")",
        "const RECEIPT_TIMEOUT_MS = 10000;",
        "credentials: \"same-origin\"",
        "cache: \"no-store\"",
        "clearTimeout(timer)",
        "JSON.stringify({ s: seq, r: receipt })",
    ] {
        assert!(
            block.contains(needle),
            "the delivery block must contain {needle}"
        );
    }
    assert_eq!(
        block.matches(".put(").count(),
        1,
        "one write, of the number only"
    );
    assert_eq!(block.matches("fetch(").count(), 1, "one request");
    assert!(block.contains("fetch(RECEIPT_PATH, {"));
    for forbidden in [
        "caches",
        "localStorage",
        "sessionStorage",
        "setInterval",
        "http://",
        "https://",
        "title",
        "body: shown",
        "notification",
        "deleteDatabase",
    ] {
        assert!(
            !block.contains(forbidden),
            "the delivery block must not contain {forbidden}"
        );
    }
    let code = strip_comments(&sw);
    let lib = read(REMOTE_LIB);
    let routes = read(ROUTES_RS);
    let js_text = |name: &str| -> String {
        let needle = format!("const {name} = \"");
        let at = code
            .find(&needle)
            .unwrap_or_else(|| panic!("sw.js defines {name}"));
        code[at + needle.len()..]
            .split('"')
            .next()
            .unwrap()
            .to_string()
    };
    assert_eq!(js_text("RECEIPT_PATH"), "/api/push/receipt");
    assert!(routes.contains("pub const PUSH_RECEIPT_PATH: &str = \"/api/push/receipt\";"));
    assert_eq!(js_text("RECEIPT_ACTION"), "push-receipt");
    assert!(lib.contains("pub const ACTION_PUSH_RECEIPT: &str = \"push-receipt\";"));
    assert_eq!(
        js_number(&code, "RECEIPT_BODY_LIMIT"),
        rust_number(&lib, "MAX_PUSH_RECEIPT_BODY_BYTES")
    );
    assert_eq!(
        js_number(&code, "MAX_SEQUENCE"),
        rust_number(&read(PUSH_CORE_LIB), "MAX_PUSH_SEQUENCE")
    );
    // The push listener: the check, then the notification, then the receipt.
    let push = &code[code.find("addEventListener(\"push\"").unwrap()..];
    let push = &push[..push.find("});").unwrap()];
    let (check, show, receipt) = (
        push.find("checkSequence(read)").expect("checkSequence"),
        push.find("showNotification(").expect("showNotification"),
        push.find("sendReceipt(shown)").expect("sendReceipt"),
    );
    assert!(
        check < show && show < receipt,
        "check → show → receipt: {push}"
    );

    // The route: never Funnel-public, no tailnet session, a body route.
    let public = routes
        .split("pub fn is_funnel_public")
        .nth(1)
        .unwrap()
        .split("\n}\n")
        .next()
        .unwrap();
    assert!(!public.contains("PushReceipt"), "never Funnel-public");
    let session = routes
        .split("pub fn requires_tailnet_session")
        .nth(1)
        .unwrap()
        .split("\n}\n")
        .next()
        .unwrap();
    assert!(!session.contains("PushReceipt"), "the tag is its own proof");
    let body = routes
        .split("pub fn accepts_body")
        .nth(1)
        .unwrap()
        .split("\n}\n")
        .next()
        .unwrap();
    assert!(body.contains("PUSH_RECEIPT_PATH"));

    // The tag is checked in one place: the receipt handler.
    let remote_push = read(REMOTE_PUSH_RS);
    assert_eq!(remote_push.matches("verify_receipt(").count(), 1);
    let handler = remote_push
        .split("pub(crate) async fn receipt(&self, body: &[u8]) -> RouteAnswer {")
        .nth(1)
        .expect("the receipt handler")
        .split("\n    }\n")
        .next()
        .unwrap();
    assert!(handler.contains("verify_receipt("));
    for forbidden in ["debug!", "info!", "warn!", "error!", "audit::"] {
        assert!(
            !handler.contains(forbidden),
            "the receipt handler never logs: {forbidden}"
        );
    }
    for entry in crate::remote_companion_contract::rust_files("crates") {
        let (rel, text) = entry;
        if rel.contains("/src/") && rel != REMOTE_PUSH_RS && rel != PUSH_RS {
            assert!(
                !text.contains("verify_receipt("),
                "{rel} must not check receipts"
            );
        }
    }

    // The page and the docs.
    // Contract migration of 2026-12-25 (GitHub #921 section 12, a row "Added" that waits for the
    // approval of the owner), one sentence: "Delivered to the phone at …" is now "Last one delivered …" with the day and the
    // hour, still written only from the receipt of the phone (`view.receipt`).
    let app = read(APP_JS);
    for needle in [
        ": \"Last one delivered \" + at;",
        "Every device confirmed the last notification, latest at ",
        "not yet confirmed by the phone",
        "view.receipt",
    ] {
        assert!(app.contains(needle), "app.js must contain {needle}");
    }
    let doc = read(REMOTE_DOC);
    for needle in [
        "/api/push/receipt",
        "push-receipt",
        "Delivered to the phone at",
        "IndexedDB",
        "receipt_key",
        "MAX_PUSH_SEQUENCE",
    ] {
        assert!(doc.contains(needle), "REMOTE_COMPANION.md names {needle}");
    }
    let decisions = read(DECISIONS);
    assert!(
        decisions.contains(RECEIPT_ADR_TITLE),
        "the ADR of the follow-ups"
    );
    let matrix = read(MATRIX);
    for n in 1..=9 {
        assert!(
            matrix
                .lines()
                .any(|l| l.starts_with(&format!("| PSQ{n} |"))),
            "matrix row PSQ{n}"
        );
    }
}
