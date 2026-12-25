//! Static contracts of the Playwright cross-engine bench of the `soos-remote` web app
//! (GitHub #464, PR 2 of #355; owner decision of 2026-10-21 on #355; amendment of 2026-10-21 to
//! ADR 2026-10-13 "Browser Support Policy for the `soos-remote` Web App"; matrix RPW1–RPW9):
//!
//! - RPW-S1 the toolchain is pinned: exact `@playwright/test`, lockfile with integrity hashes
//!   and no install script, `.npmrc` without lifecycle scripts, the official image by digest
//!   at the same release, `npm ci --ignore-scripts`, a test run without network;
//! - RPW-S2 the CI job is a separate, advisory workflow: read-only token, SHA-pinned actions, no
//!   secret, three engines, step-level `continue-on-error` on the bench step only, outside
//!   `CI Success` and outside `ADVISORY_CHECKS` (still two entries);
//! - RPW-S3 the specs cover the RXB behaviours on Chromium, Firefox and WebKit, against the
//!   loopback fixture server only, with no trace, screenshot or video, no focused or skipped
//!   test, and a page-error guard on every test;
//! - RPW-S4 the bench is dev-only: never packaged, never a workspace member, ignored outputs;
//! - RPW-S5 ADR amendment, `Docs/REMOTE_COMPANION.md`, CI doc, matrix rows and walkthrough 248.
//!
//! The browser behaviour itself is proven by the bench (`tests/browser/specs`); these checks
//! keep its supply chain, isolation and advisory status from drifting.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use std::fs;

use crate::remote_companion_contract::{exists, read, workspace_root};

const BENCH: &str = "tests/browser";
const PACKAGE_JSON: &str = "tests/browser/package.json";
const PACKAGE_LOCK: &str = "tests/browser/package-lock.json";
const NPMRC: &str = "tests/browser/.npmrc";
const CONFIG: &str = "tests/browser/playwright.config.mjs";
const FIXTURES: &str = "tests/browser/fixtures.mjs";
const SCRIPT: &str = "scripts/remote_browser_tests.sh";
const WORKFLOW: &str = ".github/workflows/browser.yml";
const CI: &str = ".github/workflows/ci.yml";
const GATE: &str = "scripts/pr_checks_gate.sh";
const DEPENDABOT: &str = ".github/dependabot.yml";
const GITIGNORE: &str = ".gitignore";
const DECISIONS: &str = "AI/DECISIONS.md";
const MATRIX: &str = "AI/VERIFICATION_MATRIX.md";
const REMOTE_DOC: &str = "Docs/REMOTE_COMPANION.md";
const CI_DOC: &str = "Docs/CI_CD_AND_SECURITY.md";
const WALKTHROUGH: &str = "AI/walkthroughs/248_remote_playwright.md";

const ADR_TITLE: &str = "Browser Support Policy for the `soos-remote` Web App";
const ENGINES: [&str; 3] = ["chromium", "firefox", "webkit"];
/// The three packages of the lockfile (no other dependency is allowed).
const LOCKED_PACKAGES: [&str; 3] = [
    "node_modules/@playwright/test",
    "node_modules/playwright",
    "node_modules/playwright-core",
];
const IMAGE_PREFIX: &str = "readonly PLAYWRIGHT_IMAGE=\"mcr.microsoft.com/playwright:v";

/// `(spec file, test titles it must define)`: the RXB behaviours of the owner decision, plus the
/// web start-up brand reveal (GitHub #709 PR 3, architect spec 3.8, N6; recorded migration 3.7).
///
/// Owner-approved contract migration (2026-12-25, GitHub #921 section 12): each spec file states the
/// words, the tabs and the start-up of the new page, with every check of before. Titles that named
/// what is gone: "an enroll link over Funnel shows the sign-in screen with the Tailscale hint", "the
/// state numeral animates and the buttons transition", "without Path2D the reveal adds nothing" and
/// "the contour paths are parsed once" have the four new ones below in their place. New: the pages of
/// the tour, the guide, and the lock that needs a session.
const SPECS: [(&str, &[&str]); 7] = [
    (
        "tests/browser/specs/signin.spec.mjs",
        &["sign-in screen renders with an enabled passkey button"],
    ),
    (
        "tests/browser/specs/cards.spec.mjs",
        &[
            "status card shows the locked state and the idle session",
            "battery line comes from the event stream",
            "alerts card lists the failed passwords",
            "offline history card lists both periods, newest first",
            "status, battery, alerts and offline cards",
            "a hidden page closes the question and sends nothing",
            "the lock is asked for once from another tab",
        ],
    ),
    // The `#enroll=` landing of the pairing QR code (GitHub #735, spec
    // AI/architect_spec_android_twa.md §3.1 steps 2 and 3, matrix ATW3).
    (
        "tests/browser/specs/pairing.spec.mjs",
        &[
            "an enroll link pre-fills the code, drops the fragment and offers no tour",
            "an enroll link shows the Open in the soos app intent link",
            "without an enroll link no intent link is shown",
            "an enroll link over Funnel says to connect Tailscale and scan again",
            "a signed-in phone that opens a pairing link reaches its screen",
            "a malformed enroll fragment is dropped and never pre-filled",
            "an enroll landing sends no request with the code and stores nothing",
        ],
    ),
    (
        "tests/browser/specs/tour.spec.mjs",
        &[
            "the tour shows once, then is remembered",
            "with a blocked storage the tour shows again after a reload",
            "the four pages end with Start, and Escape leaves at any time",
            "the guide says what each function does and leads to it",
        ],
    ),
    (
        "tests/browser/specs/motion.spec.mjs",
        &[
            "no element animates or transitions",
            "the buttons transition and nothing moves by itself",
            "a row that leads to another tab moves the focus and shows the place",
        ],
    ),
    (
        "tests/browser/specs/degradation.spec.mjs",
        &[
            "sign-in is disabled with the fixed sentence",
            "unlock is disabled with the fixed sentence, status still works",
            "lock keeps working on an unlocked PC",
            "lock is off where it needs a session that this browser cannot open",
            "with WebAuthn no passkey sentence is shown",
            "the status is polled every STATUS_POLL_MS instead",
            "the push card names the missing feature and hides its buttons",
            "without a service worker the card asks for a normal window",
            "with push the card offers Enable notifications",
        ],
    ),
    (
        "tests/browser/specs/reveal.spec.mjs",
        &[
            "the overlay covers the page at about one second and is gone within twelve seconds",
            "the state is true while the overlay covers it",
            "a click on Lock now during the reveal skips it and sends no lock",
            "a tap on Lock now during the reveal skips it and sends no lock",
            "Escape during the reveal skips it and leaves the tour open and unseen",
            "a key skips the reveal and a bare modifier does not",
            "a modifier combination skips without losing its default action",
            "a hidden page skips the reveal",
            "with reduced motion the reveal adds nothing",
            "without the animation interface the reveal adds nothing",
            "an exception in a frame tears the overlay down at once",
            "a stalled frame loop is ended by the hard cap",
            "no inline style is left on the cards after the end",
            "no inline style is left on the cards after a skip",
            "no console error during the reveal",
            // Auditor tests WT1–WT10 (AI/auditor_constraints_brand_reveal_web.md).
            "a click without a press skips the reveal and sends no lock",
            "a cancelled pointer ends the swallow within the gesture bound",
            "a press held after the skip is ended by the hard cap",
            "pagehide ends the reveal",
            "switching to reduced motion ends the reveal",
            "a modified Escape skips the reveal and leaves the tour open and unseen",
            "Lock now works once the reveal has ended",
            "an exception during setup leaves no overlay and no listener",
            "the frame loop stops after the reveal",
            "the start-up creates nothing while it runs",
        ],
    ),
];

/// The value of a top-level `"key": "value"` line of a two-space-indented JSON file.
fn json_string_field(text: &str, indent: usize, key: &str) -> Option<String> {
    let prefix = format!("{}\"{key}\": \"", " ".repeat(indent));
    text.lines()
        .find_map(|l| l.strip_prefix(prefix.as_str()))
        .map(|rest| rest.trim_end_matches(',').trim_end_matches('"').to_string())
}

/// The body lines of the object opened by `"name": {` at `indent` spaces, up to its closing
/// brace at the same indent.
fn json_object<'a>(text: &'a str, indent: usize, name: &str) -> Vec<&'a str> {
    let open = format!("{}\"{name}\": {{", " ".repeat(indent));
    let close = format!("{}}}", " ".repeat(indent));
    let mut lines = text.lines().skip_while(|l| *l != open);
    assert!(lines.next().is_some(), "object `{name}` not found");
    lines
        .take_while(|l| l.trim_end_matches(',') != close)
        .collect()
}

/// Keys of the direct members of an object body at `indent` spaces.
fn member_keys(body: &[&str], indent: usize) -> Vec<String> {
    let prefix = format!("{}\"", " ".repeat(indent));
    body.iter()
        .filter_map(|l| l.strip_prefix(prefix.as_str()))
        .filter_map(|rest| rest.split('"').next())
        .map(str::to_string)
        .collect()
}

fn is_exact_semver(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

/// The exact `@playwright/test` version of `package.json`.
fn playwright_version() -> String {
    let package = read(PACKAGE_JSON);
    let dev = json_object(&package, 2, "devDependencies");
    assert_eq!(
        member_keys(&dev, 4),
        vec!["@playwright/test".to_string()],
        "the only dependency"
    );
    let version = json_string_field(&dev.join("\n"), 4, "@playwright/test").expect("version");
    assert!(
        is_exact_semver(&version),
        "exact version, no range: {version}"
    );
    version
}

/// Lines of `text` that are not shell comments.
fn shell_code(text: &str) -> String {
    text.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The steps of the bench workflow job, each as its own text block.
fn workflow_steps(workflow: &str) -> Vec<String> {
    let steps = &workflow[workflow.find("\n    steps:\n").expect("steps")..];
    steps
        .split("\n      - ")
        .skip(1)
        .map(|s| format!("- {s}"))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// RPW-S1
// ---------------------------------------------------------------------------------------------

/// RPW-S1 (RPW6): exact versions, integrity-hashed lockfile without install scripts, no lifecycle
/// script, the official image by digest at the same release, `npm ci --ignore-scripts` and a
/// test run without network.
#[test]
fn test_rpw_s1_toolchain_is_pinned() {
    let version = playwright_version();
    let package = read(PACKAGE_JSON);
    assert!(
        package.contains("\n  \"private\": true,"),
        "never published"
    );
    assert!(
        !package.contains("\"dependencies\""),
        "dev dependencies only"
    );
    let scripts = json_object(&package, 2, "scripts");
    assert_eq!(member_keys(&scripts, 4), vec!["test".to_string()]);
    let engines = json_object(&package, 2, "engines");
    let node = json_string_field(&engines.join("\n"), 4, "node").expect("engines.node");
    assert!(is_exact_semver(&node), "exact Node version: {node}");

    let lock = read(PACKAGE_LOCK);
    assert!(lock.contains("\n  \"lockfileVersion\": 3,"), "lockfile v3");
    assert!(!lock.contains("hasInstallScript"), "no install script");
    let packages = json_object(&lock, 2, "packages");
    let mut keys = member_keys(&packages, 4);
    keys.sort();
    let mut expected: Vec<String> = std::iter::once(String::new())
        .chain(LOCKED_PACKAGES.iter().map(|p| (*p).to_string()))
        .collect();
    expected.sort();
    assert_eq!(keys, expected, "exactly the three Playwright packages");
    for name in LOCKED_PACKAGES {
        let entry = json_object(&lock, 4, name).join("\n");
        assert_eq!(
            json_string_field(&entry, 6, "version").as_deref(),
            Some(version.as_str()),
            "{name} at the pinned release"
        );
        let resolved = json_string_field(&entry, 6, "resolved").expect("resolved");
        assert!(
            resolved.starts_with("https://registry.npmjs.org/"),
            "{name}: {resolved}"
        );
        let integrity = json_string_field(&entry, 6, "integrity").expect("integrity");
        assert!(
            integrity.starts_with("sha512-") && integrity.len() > 80,
            "{name}: {integrity}"
        );
        assert!(entry.contains("\"dev\": true"), "{name} is dev-only");
    }

    let npmrc = read(NPMRC);
    for line in [
        "ignore-scripts=true",
        "save-exact=true",
        "engine-strict=true",
    ] {
        assert!(npmrc.lines().any(|l| l == line), ".npmrc: {line}");
    }

    let script = read(SCRIPT);
    assert!(script.starts_with("#!/usr/bin/env bash\n"));
    assert!(script.contains("set -euo pipefail"));
    let image_line = script
        .lines()
        .find(|l| l.starts_with(IMAGE_PREFIX))
        .expect("pinned image line");
    let rest = &image_line[IMAGE_PREFIX.len()..];
    let (tag, digest) = rest
        .trim_end_matches('"')
        .split_once("@sha256:")
        .expect("image pinned by digest");
    assert_eq!(
        tag,
        format!("{version}-noble"),
        "image and package at one release"
    );
    assert!(
        digest.len() == 64
            && digest
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)),
        "sha256 digest: {digest}"
    );
    let code = shell_code(&script);
    assert_eq!(
        code.matches("mcr.microsoft.com/").count(),
        1,
        "one image reference"
    );
    assert_eq!(code.matches("\"$PLAYWRIGHT_IMAGE\"").count(), 2);
    assert!(code.contains("npm ci --ignore-scripts"));
    assert!(code.contains("PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1"));
    for flag in [
        "--network none",
        "--cap-drop ALL",
        "--security-opt no-new-privileges",
        ":ro",
        "--user \"$(id -u):$(id -g)\"",
        "npx --no-install playwright test",
    ] {
        assert!(code.contains(flag), "{SCRIPT}: {flag}");
    }
    for forbidden in [
        "npm install",
        "npm i ",
        "playwright install",
        "--network host",
        "--privileged",
        "--ipc=host",
        "secret",
        "TOKEN",
        "curl",
        "wget",
        "docker push",
        "docker login",
    ] {
        assert!(
            !code.contains(forbidden),
            "{SCRIPT} must not use {forbidden}"
        );
    }
    // The test run (the second container) is the one without network.
    let npm = code.find("npm ci --ignore-scripts").unwrap();
    let offline = code.find("--network none").unwrap();
    let test_run = code.find("npx --no-install playwright test").unwrap();
    assert!(
        npm < offline && offline < test_run,
        "install, then offline test run"
    );
}

// ---------------------------------------------------------------------------------------------
// RPW-S2
// ---------------------------------------------------------------------------------------------

/// RPW-S2 (RPW7): a separate, advisory workflow with a read-only token, SHA-pinned actions and no
/// secret; outside `CI Success` and outside `ADVISORY_CHECKS`.
#[test]
fn test_rpw_s2_workflow_is_separate_and_advisory() {
    let workflow = read(WORKFLOW);
    assert!(workflow.contains("\npermissions:\n  contents: read\n"));
    assert_eq!(
        workflow.matches("permissions:").count(),
        1,
        "no job-level permission"
    );
    for forbidden in [
        "secrets.",
        "pull_request_target",
        "GITHUB_TOKEN",
        "upload-artifact",
        "self-hosted",
        "write-all",
    ] {
        assert!(
            !workflow.contains(forbidden),
            "{WORKFLOW} must not use {forbidden}"
        );
    }
    let mut uses = 0;
    for line in workflow.lines().filter(|l| l.contains("uses:")) {
        uses += 1;
        let reference = line.split("uses:").nth(1).unwrap().trim();
        let sha = reference
            .split('@')
            .nth(1)
            .and_then(|r| r.split_whitespace().next())
            .unwrap_or_default();
        assert!(
            sha.len() == 40 && sha.chars().all(|c| c.is_ascii_hexdigit()),
            "action pinned to a full commit SHA: {line}"
        );
    }
    assert!(uses >= 1);
    assert!(workflow.contains("persist-credentials: false"));
    assert!(workflow.contains("engine: [chromium, firefox, webkit]"));
    assert!(workflow.contains("fail-fast: false"));
    assert!(workflow.contains("timeout-minutes:"));
    assert!(
        workflow.contains("name: \"Remote web app (${{ matrix.engine }}, Playwright, advisory)\"")
    );

    let steps = workflow_steps(&workflow);
    let with_continue: Vec<&String> = steps
        .iter()
        .filter(|s| s.contains("continue-on-error"))
        .collect();
    assert_eq!(with_continue.len(), 1, "only the bench step is advisory");
    let bench = with_continue[0];
    assert!(bench.contains("continue-on-error: true"));
    assert!(bench.contains("id: bench"));
    assert!(bench.contains("run: ./scripts/remote_browser_tests.sh -- --project=\"$ENGINE\""));
    let report = steps
        .iter()
        .find(|s| s.contains("name: Advisory result"))
        .expect("result step");
    for needle in [
        "if: always()",
        "${{ steps.bench.outcome }}",
        "$GITHUB_STEP_SUMMARY",
        "::warning",
    ] {
        assert!(report.contains(needle), "the result is reported: {needle}");
    }
    let header = &workflow[..workflow.find("\nname: ").unwrap()];
    for needle in ["CI Success", "ADVISORY_CHECKS", "continue-on-error"] {
        assert!(header.contains(needle), "the header explains {needle}");
    }

    let ci = read(CI);
    for forbidden in [
        "remote_browser_tests",
        "Playwright",
        "tests/browser",
        "remote-browsers",
    ] {
        assert!(
            !ci.contains(forbidden),
            "ci.yml stays unaware of {forbidden}"
        );
    }
    let gate_line = read(GATE)
        .lines()
        .find(|l| l.starts_with("readonly ADVISORY_CHECKS=("))
        .expect("advisory list")
        .to_string();
    assert!(!gate_line.contains("Playwright") && !gate_line.contains("Remote web app"));
    assert_eq!(gate_line.matches("\" \"").count(), 1, "still two entries");

    let dependabot = read(DEPENDABOT);
    let npm = &dependabot[dependabot
        .find("package-ecosystem: npm")
        .expect("npm ecosystem")..];
    assert!(npm.contains("directory: /tests/browser"));
    assert!(npm.contains("default-days: 7"), "npm cooldown");
}

// ---------------------------------------------------------------------------------------------
// RPW-S3
// ---------------------------------------------------------------------------------------------

/// RPW-S3 (RPW1–RPW5, RPW8): the specs cover the RXB behaviours on the three engines, against the
/// loopback fixture server only, with no trace, screenshot or video and a page-error guard. Since
/// the web start-up brand reveal (GitHub #709 PR 3, architect spec 3.6, N6) every project runs
/// under `reducedMotion: "reduce"`, so the existing specs never see the reveal; only
/// `motion.spec.mjs` and `reveal.spec.mjs` opt back into full motion, and the touch cases of
/// `reveal.spec.mjs` use `test.use({ hasTouch: true })` rather than a fourth project.
#[test]
fn test_rpw_s3_specs_cover_the_rxb_behaviours() {
    let config = read(CONFIG);
    for engine in ENGINES {
        assert!(
            config.contains(&format!("{{ name: \"{engine}\", use:")),
            "project {engine}"
        );
    }
    for off in ["trace: \"off\"", "screenshot: \"off\"", "video: \"off\""] {
        assert!(config.contains(off), "{CONFIG}: {off}");
    }
    for needle in [
        "forbidOnly: true",
        "retries: 0",
        "timezoneId: \"UTC\"",
        "locale: \"en-US\"",
        "reducedMotion: \"reduce\"",
    ] {
        assert!(config.contains(needle), "{CONFIG}: {needle}");
    }
    let shared_use = &config[config.find("  use: {").expect("the shared `use` block")..];
    let shared_use = &shared_use[..shared_use.find("\n  },").expect("end of `use`")];
    assert!(
        shared_use.contains("reducedMotion: \"reduce\""),
        "every project defaults to reduced motion (3.6)"
    );
    assert_eq!(
        config.matches("{ name: \"").count(),
        3,
        "exactly three projects (N6: touch is a test.use, not a fourth project)"
    );
    for (file, _) in SPECS {
        let full_motion = read(file).contains("reducedMotion: \"no-preference\"");
        let allowed = file.ends_with("/motion.spec.mjs") || file.ends_with("/reveal.spec.mjs");
        assert_eq!(
            full_motion, allowed,
            "{file}: only motion.spec.mjs and reveal.spec.mjs opt into full motion"
        );
    }
    let reveal = read("tests/browser/specs/reveal.spec.mjs");
    for needle in [
        "test.use({ hasTouch: true })",
        "page.touchscreen.tap(",
        "\"/api/lock\"",
        "MutationObserver",
        "canvas.brand-reveal",
        "REVEAL_END_TIMEOUT_MS = 13000",
    ] {
        assert!(reveal.contains(needle), "reveal.spec.mjs: {needle}");
    }

    let fixtures = read(FIXTURES);
    for needle in [
        "process.env.SOOS_FIXTURE_SERVER",
        "\"--clock\", \"fixed\"",
        "http://127.0.0.1:",
        "page.on(\"pageerror\"",
        "{ auto: true }",
        "expect(errors, \"uncaught page errors\").toEqual([])",
        "page.clock.setFixedTime(FIXED_CAPTURE_UNIX_MS)",
        "FIXED_CAPTURE_UNIX_MS = 1790847660000;",
        "child.kill(\"SIGKILL\")",
    ] {
        assert!(fixtures.contains(needle), "{FIXTURES}: {needle}");
    }
    assert!(
        read("tests/fixtures/mod.rs").contains("FIXED_CAPTURE_UNIX_MS: u64 = 1_790_847_660_000;"),
        "the bench and the fixture share one capture instant"
    );

    let dir = workspace_root().join(BENCH).join("specs");
    let mut found: Vec<String> = fs::read_dir(&dir)
        .expect("specs dir")
        .filter_map(Result::ok)
        .map(|e| format!("{BENCH}/specs/{}", e.file_name().to_string_lossy()))
        .collect();
    found.sort();
    let mut listed: Vec<String> = SPECS.iter().map(|(f, _)| (*f).to_string()).collect();
    listed.sort();
    assert_eq!(found, listed, "the spec files are exactly the contract");

    let mut sources: Vec<(String, String)> = SPECS
        .iter()
        .map(|(f, _)| ((*f).to_string(), read(f)))
        .collect();
    sources.push((CONFIG.to_string(), config));
    sources.push((FIXTURES.to_string(), fixtures));
    for (file, text) in &sources {
        let without_loopback = text.replace("http://127.0.0.1:", "");
        for forbidden in [
            "http://",
            "https://",
            "ws://",
            "wss://",
            "test.only",
            "describe.only",
            "test.skip",
            "test.fixme",
            "test.fail",
            "console.log",
            "localhost",
            "toHaveScreenshot",
            "screenshot(",
        ] {
            assert!(
                !without_loopback.contains(forbidden),
                "{file} must not contain {forbidden}"
            );
        }
        if file.ends_with(".spec.mjs") {
            assert!(
                text.contains("from \"../fixtures.mjs\""),
                "{file} uses the guarded fixtures"
            );
            assert!(
                !text.contains("from \"@playwright/test\""),
                "{file} never bypasses the page-error guard"
            );
        }
    }
    for (file, titles) in SPECS {
        let text = read(file);
        for title in titles {
            assert!(
                text.contains(&format!("test(\"{title}\"")),
                "{file} defines `{title}`"
            );
        }
    }
    // Missing features are removed before any page script runs, never stubbed into success.
    let degradation = read("tests/browser/specs/degradation.spec.mjs");
    for feature in [
        "\"webauthn\"",
        "\"eventSource\"",
        "\"push\"",
        "\"serviceWorker\"",
    ] {
        assert!(
            degradation.contains(feature),
            "degradation covers {feature}"
        );
    }
    for text in [
        "PASSKEY_UNSUPPORTED_TEXT",
        "PUSH_UNSUPPORTED_TEXT",
        "PUSH_NO_WORKER_TEXT",
    ] {
        assert!(
            degradation.contains(&format!("appText(\"{text}\")")),
            "the fixed sentence {text} is read from app.js"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// RPW-S4
// ---------------------------------------------------------------------------------------------

/// RPW-S4 (RPW8): the bench is dev-only (never packaged, never a workspace member) and its
/// install tree and outputs are ignored.
#[test]
fn test_rpw_s4_bench_is_dev_only() {
    let manifest = read("Cargo.toml");
    assert!(
        !manifest.contains("tests/browser"),
        "not a workspace member"
    );
    let root = workspace_root();
    let mut stack = vec![root.join("packaging")];
    let mut scanned = 0;
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(text) = fs::read_to_string(&path) {
                scanned += 1;
                for forbidden in ["tests/browser", "playwright", "remote_browser_tests"] {
                    assert!(
                        !text.contains(forbidden),
                        "{} must not ship {forbidden}",
                        path.display()
                    );
                }
            }
        }
    }
    assert!(scanned > 0, "the packaging tree was scanned");
    for rel in [
        "Dockerfile",
        "scripts/install.sh",
        "scripts/setup.sh",
        "scripts/release_dry_run.sh",
    ] {
        if exists(rel) {
            assert!(
                !read(rel).contains("tests/browser"),
                "{rel} must not use the bench"
            );
        }
    }
    let ignore = read(GITIGNORE);
    for line in [
        "tests/browser/node_modules/",
        "tests/browser/test-results/",
        "tests/browser/playwright-report/",
    ] {
        assert!(ignore.lines().any(|l| l == line), ".gitignore: {line}");
    }
}

// ---------------------------------------------------------------------------------------------
// RPW-S5
// ---------------------------------------------------------------------------------------------

/// RPW-S5 (RPW9): ADR amendment, companion and CI documentation, matrix rows and walkthrough.
#[test]
fn test_rpw_s5_docs_adr_matrix_walkthrough() {
    let decisions = read(DECISIONS);
    let adr = decisions
        .lines()
        .find(|l| l.contains(ADR_TITLE) && l.starts_with("* **[2026-10-13]"))
        .expect("the browser support ADR");
    for needle in [
        "Amendment 2026-10-21",
        "#464",
        "Playwright",
        "advisory",
        "--network none",
        "continue-on-error",
    ] {
        assert!(adr.contains(needle), "the ADR amendment names {needle}");
    }
    let doc = read(REMOTE_DOC);
    let i = doc.find("\n## 2i. Browser support").expect("## 2i.");
    let three = doc.find("\n## 3. ").expect("## 3.");
    let section = &doc[i..three];
    for needle in [
        "scripts/remote_browser_tests.sh",
        "Chromium",
        "Firefox",
        "WebKit",
        "advisory",
        "RPW1",
    ] {
        assert!(section.contains(needle), "§2i mentions {needle}");
    }
    let ci_doc = read(CI_DOC);
    for needle in [
        "browser.yml",
        "scripts/remote_browser_tests.sh",
        "continue-on-error",
        "ADVISORY_CHECKS",
        "--network none",
        "sha256:",
        "package-lock.json",
    ] {
        assert!(ci_doc.contains(needle), "{CI_DOC} mentions {needle}");
    }
    let matrix = read(MATRIX);
    for row in 1..=9 {
        assert!(
            matrix.contains(&format!("| RPW{row} |")),
            "matrix row RPW{row}"
        );
    }
    assert!(exists(WALKTHROUGH), "{WALKTHROUGH} exists");
    let walkthrough = read(WALKTHROUGH);
    for needle in ["#464", "#355", "deliberate break"] {
        assert!(
            walkthrough.contains(needle),
            "the walkthrough names {needle}"
        );
    }
}
