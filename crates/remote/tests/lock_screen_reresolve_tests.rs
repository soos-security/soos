//! Contract tests of the lock-screen programs re-resolved during a run (GitHub #743, architect
//! spec `AI/architect_spec_intruder_alarm.md` §1a.3, §1a.5 tests 2 and 3, findings F3, R2 and
//! R3; matrix ITA2).
//!
//! - Test 2, pure: `reresolve_lock_screen_programs(configured, previous)` keeps every raw
//!   entry, then its current canonical target, then the targets remembered for it (newest
//!   first, deduplicated, at most `MAX_CANONICAL_HISTORY` per entry, dropped once they are no
//!   longer usable regular files); the list never exceeds `MAX_TRUSTED_LOCK_SCREEN_EXES`.
//! - Test 2, coverage (R3), observed through `GET /api/alerts` (`lock_screen`): `monitored`
//!   only while the current target of a configured entry exists; a remembered target keeps
//!   its trust but never makes the coverage `monitored`.
//! - Test 3, server: a scripted `JournalSource` and paused Tokio time. A line whose `_EXE` is
//!   the new target is untrusted before `LOCK_SCREEN_RERESOLVE_MS` has passed and trusted
//!   after it without a follower restart; the line that crosses the boundary triggers the
//!   re-resolution itself, before it is classified (lines every second keep idle ticks from
//!   firing); the history survives a follower restart.
//!
//! Every path lives in a `TempDir`; no real journal, no `journalctl`, no network.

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

#[path = "common/journal.rs"]
mod journal;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::Value;
use tempfile::TempDir;
use tokio::net::UnixListener;
use tokio::sync::oneshot;
use tokio::task::yield_now;

use harness::*;
use journal::*;
use passkey::*;
use soos_remote::alerts::{reresolve_lock_screen_programs, AlertSettings, LockScreenHistory};
use soos_remote::config::{AlertsConfig, AuthConfig, RemoteConfig, TailscaleLogin};
use soos_remote::journal::OwnerLogin;
use soos_remote::server::{serve, ServerState};
use soos_remote::{
    CREDENTIALS_FILE_NAME, DEFAULT_POLL_INTERVAL_MS, JOURNAL_IDLE_TICK_MS,
    LOCK_SCREEN_RERESOLVE_MS, MAX_CANONICAL_HISTORY, MAX_LOCK_SCREEN_PROGRAMS,
    MAX_TRUSTED_LOCK_SCREEN_EXES,
};

// ---------------------------------------------------------------------------------------
// Filesystem fixtures
// ---------------------------------------------------------------------------------------

/// A regular file standing for a lock-screen executable; returns its path.
fn locker(dir: &TempDir, name: &str) -> String {
    let path = dir.path().join(name);
    fs::write(&path, b"#!/bin/false\n").unwrap();
    path.to_string_lossy().into_owned()
}

/// (Re-)points the symlink `link` at `target` (which may not exist).
fn point(link: &str, target: &str) {
    let _ = fs::remove_file(link);
    symlink(target, link).unwrap();
}

fn link_path(dir: &TempDir, name: &str) -> String {
    dir.path().join(name).to_string_lossy().into_owned()
}

/// The canonical form of an existing path (what journald reports as `_EXE`).
fn canon(path: &str) -> String {
    fs::canonicalize(path)
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

/// One re-resolution step: returns the list and the next history.
fn step(configured: &[String], history: &LockScreenHistory) -> (Vec<String>, LockScreenHistory) {
    let (list, next) = reresolve_lock_screen_programs(configured, history);
    assert!(
        list.len() <= MAX_TRUSTED_LOCK_SCREEN_EXES,
        "bounded list: {}",
        list.len()
    );
    (list, next)
}

// ---------------------------------------------------------------------------------------
// Test 2 — pure re-resolution
// ---------------------------------------------------------------------------------------

/// ITA2: the constants of spec §1a.3.
#[test]
fn test_ita2_reresolve_constants() {
    assert_eq!(LOCK_SCREEN_RERESOLVE_MS, 10_000);
    assert_eq!(MAX_CANONICAL_HISTORY, 3);
    assert_eq!(MAX_TRUSTED_LOCK_SCREEN_EXES, 16);
    assert_eq!(
        MAX_TRUSTED_LOCK_SCREEN_EXES,
        MAX_LOCK_SCREEN_PROGRAMS * (1 + MAX_CANONICAL_HISTORY)
    );
}

/// ITA2: re-pointing a symlink adds the new target (current first) and keeps the old one
/// while it exists; once removed, the old target is dropped.
#[test]
fn test_ita2_repointed_symlink_keeps_old_target_until_removed() {
    let dir = tempfile::tempdir().unwrap();
    let a = locker(&dir, "quickshell-a");
    let b = locker(&dir, "quickshell-b");
    let link = link_path(&dir, "quickshell");
    point(&link, &a);
    let configured = strings(&[&link]);

    let (list, history) = step(&configured, &LockScreenHistory::default());
    assert_eq!(list, strings(&[&link, &canon(&a)]), "first resolution");

    point(&link, &b);
    let (list, history) = step(&configured, &history);
    assert_eq!(
        list,
        strings(&[&link, &canon(&b), &canon(&a)]),
        "new target added, old target kept while it exists"
    );

    let a_canon = canon(&a);
    fs::remove_file(&a).unwrap();
    let (list, _) = step(&configured, &history);
    assert_eq!(
        list,
        strings(&[&link, &canon(&b)]),
        "a removed old target ({a_canon}) is dropped"
    );
}

/// ITA2: a 4th target evicts the oldest (at most `MAX_CANONICAL_HISTORY` per entry, the
/// current one included); a target seen again is not duplicated and becomes the newest.
#[test]
fn test_ita2_fourth_target_evicts_oldest_and_targets_are_deduplicated() {
    let dir = tempfile::tempdir().unwrap();
    let targets: Vec<String> = ["a", "b", "c", "d"]
        .iter()
        .map(|n| locker(&dir, &format!("quickshell-{n}")))
        .collect();
    let link = link_path(&dir, "quickshell");
    let configured = strings(&[&link]);
    let mut history = LockScreenHistory::default();
    let mut list = Vec::new();
    for target in &targets {
        point(&link, target);
        (list, history) = step(&configured, &history);
    }
    assert_eq!(
        list,
        strings(&[
            &link,
            &canon(&targets[3]),
            &canon(&targets[2]),
            &canon(&targets[1])
        ]),
        "the oldest target is evicted by the 4th"
    );

    // Back to `c`: deduplicated, newest first.
    point(&link, &targets[2]);
    let (list, _) = step(&configured, &history);
    assert_eq!(
        list,
        strings(&[
            &link,
            &canon(&targets[2]),
            &canon(&targets[3]),
            &canon(&targets[1])
        ]),
        "a target seen again is not repeated"
    );
}

/// ITA2: with more entries than `MAX_LOCK_SCREEN_PROGRAMS`, each cycled through more targets
/// than the history keeps, the list stays at most `MAX_TRUSTED_LOCK_SCREEN_EXES` (16) long;
/// entries past the 4th are ignored.
#[test]
fn test_ita2_trusted_list_is_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let links: Vec<String> = (0..=MAX_LOCK_SCREEN_PROGRAMS)
        .map(|i| link_path(&dir, &format!("locker-{i}")))
        .collect();
    let configured = links.clone();
    let mut history = LockScreenHistory::default();
    let mut list = Vec::new();
    for round in 0..(MAX_CANONICAL_HISTORY + 2) {
        for (i, link) in links.iter().enumerate() {
            let target = locker(&dir, &format!("target-{i}-{round}"));
            point(link, &target);
        }
        (list, history) = step(&configured, &history);
    }
    assert_eq!(list.len(), MAX_TRUSTED_LOCK_SCREEN_EXES, "{list:?}");
    assert!(
        !list.contains(&links[MAX_LOCK_SCREEN_PROGRAMS]),
        "entries past MAX_LOCK_SCREEN_PROGRAMS are ignored"
    );
    for link in &links[..MAX_LOCK_SCREEN_PROGRAMS] {
        assert!(list.contains(link), "raw entry {link} kept");
    }
}

/// ITA2: every configured raw entry is always kept, first in its group: a missing path, a
/// dangling symlink, a regular file (its canonical form equal to it, not repeated) and a
/// symlink whose target was removed.
#[test]
fn test_ita2_raw_entry_is_always_kept() {
    let dir = tempfile::tempdir().unwrap();
    let missing = link_path(&dir, "missing");
    let dangling = link_path(&dir, "dangling");
    point(&dangling, &link_path(&dir, "nowhere"));
    let regular = canon(&locker(&dir, "regular"));
    let target = locker(&dir, "target");
    let link = link_path(&dir, "link");
    point(&link, &target);
    let configured = strings(&[&missing, &dangling, &regular, &link]);
    let (list, history) = step(&configured, &LockScreenHistory::default());
    assert_eq!(
        list,
        strings(&[&missing, &dangling, &regular, &link, &canon(&target)])
    );
    fs::remove_file(&target).unwrap();
    fs::remove_file(&regular).unwrap();
    let (list, _) = step(&configured, &history);
    assert_eq!(list, configured, "raw entries kept when nothing resolves");
}

/// ITA2 (R3), trusted-list half: the symlink removed or dangling while the remembered target
/// still exists → that target stays trusted; re-created → the target is current again (not
/// repeated).
#[test]
fn test_ita2_remembered_target_stays_trusted_without_its_symlink() {
    let dir = tempfile::tempdir().unwrap();
    let a = locker(&dir, "quickshell-a");
    let link = link_path(&dir, "quickshell");
    point(&link, &a);
    let configured = strings(&[&link]);
    let (list, history) = step(&configured, &LockScreenHistory::default());
    assert_eq!(list, strings(&[&link, &canon(&a)]));

    fs::remove_file(&link).unwrap();
    let (list, history) = step(&configured, &history);
    assert_eq!(
        list,
        strings(&[&link, &canon(&a)]),
        "symlink removed: the remembered target stays trusted"
    );

    point(&link, &link_path(&dir, "nowhere"));
    let (list, history) = step(&configured, &history);
    assert_eq!(
        list,
        strings(&[&link, &canon(&a)]),
        "symlink dangling: the remembered target stays trusted"
    );

    point(&link, &a);
    let (list, _) = step(&configured, &history);
    assert_eq!(
        list,
        strings(&[&link, &canon(&a)]),
        "re-created: current again, not repeated"
    );
}

// ---------------------------------------------------------------------------------------
// Server harness (alerts wired to a scripted journal)
// ---------------------------------------------------------------------------------------

/// Starts `serve` with password alerts on, `lock_screen_programs = configured`, wired to
/// `journal`.
async fn start(journal: &ScriptedJournal, configured: Vec<String>) -> Harness {
    let frozen = FrozenClock::hold();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("remote.sock");
    let store_path = dir.path().join(CREDENTIALS_FILE_NAME);
    let alerts = AlertsConfig {
        enabled: true,
        lock_screen_programs: configured.clone(),
    };
    let config = RemoteConfig {
        allowed_logins: vec![TailscaleLogin::parse(LOGIN).unwrap()],
        socket_path: path.clone(),
        poll_interval_ms: DEFAULT_POLL_INTERVAL_MS,
        allowed_hosts: Vec::new(),
        allow_unlock: false,
        auth: AuthConfig {
            rp_id: None,
            allow_funnel: false,
            credentials_path: Some(store_path.clone()),
        },
        alerts,
        push: soos_remote::config::PushConfig::default(),
        camera: soos_remote::config::CameraConfig::default(),
        battery: soos_remote::config::BatteryConfig::default(),
        ring: soos_remote::config::RingConfig::default(),
        intruder: soos_remote::config::IntruderConfig::default(),
        offline: soos_remote::config::OfflineConfig::default(),
    };
    let settings = AlertSettings {
        owner_login: Some(OwnerLogin::parse(OWNER).unwrap()),
        lock_screen_programs: configured,
        ack_path: None,
    };
    let source = MockSource::unlocked();
    let clock = TestClock::new();
    let clock_fn = Arc::clone(&clock);
    let state = ServerState::new(config, UID, source.clone())
        .with_unix_clock(Arc::new(move || clock_fn.now_ms()))
        .with_credentials_path(store_path.clone())
        .with_file_owner_uid(own_uid())
        .with_password_alerts(settings, Arc::new(journal.clone()));
    let listener = UnixListener::bind(&path).unwrap();
    let (tx, rx) = oneshot::channel::<()>();
    let server = tokio::spawn(serve(listener, Arc::new(state), async move {
        let _ = rx.await;
    }));
    settle().await;
    Harness {
        dir: dir.path().to_path_buf(),
        _dir: dir,
        path,
        store_path,
        owner: Authenticator::owner(),
        source,
        clock,
        shutdown: Some(tx),
        server: Some(server),
        _frozen: frozen,
        secrets: Mutex::new(Vec::new()),
        tailnet_cookie: Mutex::new(None),
    }
}

/// Lets the server run many scheduler rounds without moving the clock.
async fn pump() {
    for _ in 0..POLL_ROUNDS {
        yield_now().await;
    }
}

fn now_us(h: &Harness) -> u64 {
    h.clock.now_ms() * 1000
}

async fn view(h: &Harness) -> Value {
    pump().await;
    let r = h.get("/api/alerts").await;
    assert_eq!(r.status, 200, "GET /api/alerts: {}", r.result_or_body());
    r.json()
}

/// Lock-screen wrong-password attempts recorded (sum of the history counts).
fn lock_screen_attempts(v: &Value) -> u64 {
    v["history"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["source"] == "lock_screen" && r["kind"] == "wrong_password")
        .map(|r| r["count"].as_u64().unwrap())
        .sum()
}

async fn wait_follows(h: &Harness, journal: &ScriptedJournal, n: usize, max_ms: u64) {
    let mut elapsed = 0;
    loop {
        pump().await;
        if journal.follows() >= n {
            return;
        }
        assert!(
            elapsed < max_ms,
            "follower {n} not started within {max_ms} ms"
        );
        h.advance_ms(50).await;
        elapsed += 50;
    }
}

/// Moves the clock in 500 ms steps (idle ticks fire) until `lock_screen == expected`; panics
/// after `max_ms`.
async fn coverage_within(h: &Harness, expected: &str, max_ms: u64) {
    let mut elapsed = 0;
    loop {
        let v = view(h).await;
        if v["lock_screen"] == expected {
            return;
        }
        assert!(
            elapsed < max_ms,
            "lock_screen not {expected} within {max_ms} ms: {v}"
        );
        h.advance_ms(500).await;
        elapsed += 500;
    }
}

/// One wrong password on the lock screen, as logged by the locker `exe` (owner side).
fn locker_failure(h: &Harness, exe: &str) -> JLine {
    pam_unix_line("hyprlock", OWNER_UID, Some(exe), OWNER, now_us(h))
}

/// A journal line of the owner that is no signal (keeps idle ticks from firing).
fn noise(h: &Harness) -> JLine {
    process_line(
        OWNER_UID,
        Some("/usr/bin/true"),
        "unrelated message",
        now_us(h),
    )
}

/// The re-resolution is a lock-screen one: the effective interval is 10 to 12 s (spec
/// §1a.3); the coverage tests allow one more idle tick of slack.
const COVERAGE_MAX_MS: u64 = LOCK_SCREEN_RERESOLVE_MS + 2 * JOURNAL_IDLE_TICK_MS + 1000;

// ---------------------------------------------------------------------------------------
// Test 2 — coverage (R3), observed through the view
// ---------------------------------------------------------------------------------------

/// ITA2 (R3): coverage is `monitored` while the current target exists; the symlink removed
/// or dangling while the remembered target exists → that target is still trusted but the
/// coverage is `not_configured`; the symlink re-created → `monitored` again; re-pointed to
/// another existing target → stays `monitored`. No follower restart is involved.
#[tokio::test(start_paused = true)]
async fn test_ita2_coverage_follows_current_target_not_history() {
    let lockers = tempfile::tempdir().unwrap();
    let a = locker(&lockers, "quickshell-a");
    let b = locker(&lockers, "quickshell-b");
    let link = link_path(&lockers, "quickshell");
    point(&link, &a);
    let j = ScriptedJournal::new();
    let h = start(&j, vec![link.clone()]).await;
    wait_follows(&h, &j, 1, 1000).await;
    assert_eq!(view(&h).await["lock_screen"], "monitored");

    fs::remove_file(&link).unwrap();
    coverage_within(&h, "not_configured", COVERAGE_MAX_MS).await;
    j.push(&locker_failure(&h, &canon(&a)));
    let v = view(&h).await;
    assert_eq!(
        lock_screen_attempts(&v),
        1,
        "symlink removed: the remembered target stays trusted: {v}"
    );
    assert_eq!(v["lock_screen"], "not_configured", "{v}");

    point(&link, &a);
    coverage_within(&h, "monitored", COVERAGE_MAX_MS).await;

    point(&link, &link_path(&lockers, "nowhere"));
    coverage_within(&h, "not_configured", COVERAGE_MAX_MS).await;
    h.advance_ms(1000).await;
    j.push(&locker_failure(&h, &canon(&a)));
    let v = view(&h).await;
    assert_eq!(
        lock_screen_attempts(&v),
        2,
        "symlink dangling: the remembered target stays trusted: {v}"
    );

    point(&link, &b);
    coverage_within(&h, "monitored", COVERAGE_MAX_MS).await;
    for _ in 0..(COVERAGE_MAX_MS / 500) {
        h.advance_ms(500).await;
        assert_eq!(
            view(&h).await["lock_screen"],
            "monitored",
            "a current target exists"
        );
    }
    assert_eq!(j.follows(), 1, "no follower restart");
}

// ---------------------------------------------------------------------------------------
// Test 3 — follower re-resolution
// ---------------------------------------------------------------------------------------

/// ITA2 (R2): after the symlink is re-pointed, a line whose `_EXE` is the new target is
/// untrusted before `LOCK_SCREEN_RERESOLVE_MS` has passed since the follower start, and
/// trusted once it has passed, without a follower restart. A non-signal line every second
/// keeps idle ticks from firing, so the trusted line is the first one past the boundary: it
/// triggers the re-resolution itself, which runs before it is classified.
#[tokio::test(start_paused = true)]
async fn test_ita2_follower_reresolves_without_restart() {
    let lockers = tempfile::tempdir().unwrap();
    let a = locker(&lockers, "quickshell-a");
    let b = locker(&lockers, "quickshell-b");
    let link = link_path(&lockers, "quickshell");
    point(&link, &a);
    let j = ScriptedJournal::new();
    let h = start(&j, vec![link.clone()]).await;
    // The follower (and its start re-resolution) began at most 50 ms before this point.
    wait_follows(&h, &j, 1, 1000).await;
    point(&link, &b);

    h.advance_ms(1000).await;
    j.push(&locker_failure(&h, &canon(&b)));
    let v = view(&h).await;
    assert_eq!(
        lock_screen_attempts(&v),
        0,
        "the new target is untrusted before the re-resolution interval: {v}"
    );

    // Lines every second up to 9 s after the start: no idle tick, no boundary crossed.
    for _ in 2..=9 {
        h.advance_ms(1000).await;
        j.push(&noise(&h));
        pump().await;
    }
    // 10.5 s after the start, 1.5 s after the last line (< one idle tick).
    h.advance_ms(1500).await;
    j.push(&locker_failure(&h, &canon(&b)));
    let v = view(&h).await;
    assert_eq!(
        lock_screen_attempts(&v),
        1,
        "the line past the boundary is judged against the re-resolved list: {v}"
    );
    assert_eq!(j.follows(), 1, "no follower restart");
}

/// ITA2 (R2): the history is kept outside the restart loop: after the follower ends and
/// restarts, the old target and the new one are both trusted.
#[tokio::test(start_paused = true)]
async fn test_ita2_history_survives_follower_restart() {
    let lockers = tempfile::tempdir().unwrap();
    let a = locker(&lockers, "quickshell-a");
    let b = locker(&lockers, "quickshell-b");
    let link = link_path(&lockers, "quickshell");
    point(&link, &a);
    let j = ScriptedJournal::new();
    let h = start(&j, vec![link.clone()]).await;
    wait_follows(&h, &j, 1, 1000).await;
    point(&link, &b);
    // Idle ticks past the interval: the running follower re-resolves (B current, A remembered).
    h.step_ms(500, LOCK_SCREEN_RERESOLVE_MS + 2 * JOURNAL_IDLE_TICK_MS)
        .await;

    j.end();
    wait_follows(&h, &j, 2, 5000).await;
    j.push(&locker_failure(&h, &canon(&a)));
    let v = view(&h).await;
    assert_eq!(
        lock_screen_attempts(&v),
        1,
        "the old target is still trusted after the restart: {v}"
    );
    h.advance_ms(1000).await;
    j.push(&locker_failure(&h, &canon(&b)));
    let v = view(&h).await;
    assert_eq!(
        lock_screen_attempts(&v),
        2,
        "the new target is trusted after the restart: {v}"
    );
    assert!(Path::new(&a).exists() && Path::new(&b).exists());
}
