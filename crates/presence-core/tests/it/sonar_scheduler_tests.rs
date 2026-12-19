//! SPI3–SPI4 (GitHub #819 PR 3): the pure hybrid camera scheduler of the experimental sonar and
//! the `[presence] sonar_*` values. The camera may stay off only on a fresh `Present` after a
//! camera match within the bound; every other input is camera-only; the scheduler never yields
//! a watch sample, so the absence watch locks only on camera misses.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions and unwrap"
)]

use std::time::Duration;

use proptest::prelude::*;
use soos_presence_core::absence_lock::{AbsenceWatch, MissCause, WatchDecision, WatchSample};
use soos_presence_core::session_state::SessionId;
use soos_presence_core::sonar::{
    CameraPlan, CameraReason, SonarConfig, SonarInbox, SonarObservation, SonarScheduler,
    SonarVerdict, DEFAULT_SONAR_ENABLED, DEFAULT_SONAR_MAX_UNCONFIRMED_S,
    MAX_SONAR_MAX_UNCONFIRMED_S, MAX_SONAR_REPORTERS, MIN_SONAR_MAX_UNCONFIRMED_S,
    SONAR_REPORT_STALE_MS,
};

const S: u64 = 1_000_000_000;
const MS: u64 = 1_000_000;
const UID: u32 = 1000;

fn scheduler_60s() -> SonarScheduler {
    SonarScheduler::new(Duration::from_secs(60))
}

fn obs(verdict: SonarVerdict, received_ns: u64) -> Option<SonarObservation> {
    Some(SonarObservation {
        verdict,
        received_ns,
    })
}

const ALL_VERDICTS: [SonarVerdict; 5] = [
    SonarVerdict::Present,
    SonarVerdict::Absent,
    SonarVerdict::Approaching,
    SonarVerdict::Leaving,
    SonarVerdict::Unknown,
];

// ---------------------------------------------------------------------------------------
// SPI3 — configuration
// ---------------------------------------------------------------------------------------

#[test]
fn test_spi3_config_defaults_off_and_bounds() {
    assert_eq!(
        (
            DEFAULT_SONAR_ENABLED,
            MIN_SONAR_MAX_UNCONFIRMED_S,
            MAX_SONAR_MAX_UNCONFIRMED_S,
            DEFAULT_SONAR_MAX_UNCONFIRMED_S
        ),
        (false, 10, 300, 60),
        "the sonar is off by default; documented bounds"
    );
    let config = SonarConfig::default();
    assert!(!config.enabled);
    assert_eq!(config.max_unconfirmed_s, 60);
    assert!(config.scheduler().is_none(), "off: no scheduler");
    assert!(config.validate().is_ok());
    for ok in [10, 60, 300] {
        let config = SonarConfig {
            enabled: true,
            max_unconfirmed_s: ok,
        };
        assert!(config.validate().is_ok());
        assert_eq!(
            config.scheduler().unwrap().max_unconfirmed(),
            Duration::from_secs(ok)
        );
    }
    for bad in [0, 9, 301, u64::MAX] {
        for enabled in [false, true] {
            let err = SonarConfig {
                enabled,
                max_unconfirmed_s: bad,
            }
            .validate()
            .unwrap_err()
            .to_string();
            assert!(err.contains("sonar_max_unconfirmed_s"), "{err}");
            assert!(!err.contains(&bad.to_string()) || bad < 10, "{err}");
        }
    }
}

// ---------------------------------------------------------------------------------------
// SPI3 — rules
// ---------------------------------------------------------------------------------------

#[test]
fn test_spi3_no_report_stale_or_future_is_camera_only() {
    let mut s = scheduler_60s();
    s.record_camera(100 * S, WatchSample::Seen);
    let now = 101 * S;
    assert_eq!(
        s.plan(now, None),
        CameraPlan::Sample(CameraReason::NoReport)
    );
    let stale = now - SONAR_REPORT_STALE_MS * MS - 1;
    assert_eq!(
        s.plan(now, obs(SonarVerdict::Present, stale)),
        CameraPlan::Sample(CameraReason::Stale)
    );
    assert_eq!(
        s.plan(now, obs(SonarVerdict::Present, now + 1)),
        CameraPlan::Sample(CameraReason::Stale),
        "a report dated in the future is stale"
    );
    // Exactly at the bound it is still fresh.
    assert_eq!(
        s.plan(
            now,
            obs(SonarVerdict::Present, now - SONAR_REPORT_STALE_MS * MS)
        ),
        CameraPlan::StayOff
    );
}

#[test]
fn test_spi3_only_present_may_keep_the_camera_off() {
    let mut s = scheduler_60s();
    s.record_camera(100 * S, WatchSample::Seen);
    let now = 110 * S;
    for (verdict, reason) in [
        (SonarVerdict::Absent, CameraReason::Absent),
        (SonarVerdict::Leaving, CameraReason::Leaving),
        (SonarVerdict::Approaching, CameraReason::Approaching),
        (SonarVerdict::Unknown, CameraReason::Unknown),
    ] {
        assert_eq!(s.plan(now, obs(verdict, now)), CameraPlan::Sample(reason));
    }
    assert_eq!(
        s.plan(now, obs(SonarVerdict::Present, now)),
        CameraPlan::StayOff
    );
}

#[test]
fn test_spi3_present_needs_a_camera_match_within_the_bound() {
    let mut s = scheduler_60s();
    // No camera match in this period yet.
    assert_eq!(
        s.plan(5 * S, obs(SonarVerdict::Present, 5 * S)),
        CameraPlan::Sample(CameraReason::NotConfirmed)
    );
    s.record_camera(10 * S, WatchSample::Seen);
    assert_eq!(
        s.plan(69 * S, obs(SonarVerdict::Present, 69 * S)),
        CameraPlan::StayOff
    );
    assert_eq!(
        s.plan(70 * S, obs(SonarVerdict::Present, 70 * S)),
        CameraPlan::Sample(CameraReason::ConfirmationDue),
        "the camera confirms at least every sonar_max_unconfirmed_s"
    );
    // A confirmation dated in the future never keeps the camera off.
    assert_eq!(
        s.plan(9 * S, obs(SonarVerdict::Present, 9 * S)),
        CameraPlan::Sample(CameraReason::NotConfirmed)
    );
}

#[test]
fn test_spi3_a_camera_miss_clears_the_confirmation() {
    for cause in [
        MissCause::Absent,
        MissCause::PresentationAttack,
        MissCause::CameraUnavailable,
        MissCause::CameraUntrusted,
        MissCause::LidClosed,
        MissCause::Error,
    ] {
        let mut s = scheduler_60s();
        s.record_camera(10 * S, WatchSample::Seen);
        s.record_camera(12 * S, WatchSample::Missed(cause));
        assert_eq!(
            s.plan(13 * S, obs(SonarVerdict::Present, 13 * S)),
            CameraPlan::Sample(CameraReason::NotConfirmed),
            "{cause:?}"
        );
        s.record_camera(14 * S, WatchSample::Seen);
        assert_eq!(
            s.plan(15 * S, obs(SonarVerdict::Present, 15 * S)),
            CameraPlan::StayOff
        );
    }
}

#[test]
fn test_spi3_reset_forgets_the_confirmation() {
    let mut s = scheduler_60s();
    s.record_camera(10 * S, WatchSample::Seen);
    s.reset();
    assert_eq!(
        s.plan(11 * S, obs(SonarVerdict::Present, 11 * S)),
        CameraPlan::Sample(CameraReason::NotConfirmed)
    );
}

#[test]
fn test_spi3_inbox_keeps_the_latest_report_per_uid_bounded() {
    let mut inbox = SonarInbox::new();
    assert!(inbox.is_empty());
    assert_eq!(inbox.latest(UID), None);
    inbox.record(
        UID,
        SonarObservation {
            verdict: SonarVerdict::Present,
            received_ns: 1,
        },
    );
    inbox.record(
        UID,
        SonarObservation {
            verdict: SonarVerdict::Leaving,
            received_ns: 2,
        },
    );
    assert_eq!(inbox.len(), 1);
    assert_eq!(
        inbox.latest(UID),
        Some(SonarObservation {
            verdict: SonarVerdict::Leaving,
            received_ns: 2
        })
    );
    assert_eq!(
        inbox.latest(UID + 1),
        None,
        "another UID's report is not the owner's"
    );
    for uid in 0..(u32::try_from(MAX_SONAR_REPORTERS).unwrap() + 4) {
        inbox.record(
            2000 + uid,
            SonarObservation {
                verdict: SonarVerdict::Present,
                received_ns: 3,
            },
        );
    }
    assert_eq!(inbox.len(), MAX_SONAR_REPORTERS);
    assert_eq!(inbox.latest(UID), None, "the oldest reporter is evicted");
    let reasons: Vec<&str> = [
        CameraReason::NoReport,
        CameraReason::Stale,
        CameraReason::Unknown,
        CameraReason::Absent,
        CameraReason::Leaving,
        CameraReason::Approaching,
        CameraReason::NotConfirmed,
        CameraReason::ConfirmationDue,
    ]
    .iter()
    .map(|r| r.as_str())
    .collect();
    assert!(reasons
        .iter()
        .all(|r| r.chars().all(|c| c.is_ascii_lowercase() || c == '_')));
}

// ---------------------------------------------------------------------------------------
// SPI4 — properties, and the scheduler driving the pure absence watch
// ---------------------------------------------------------------------------------------

/// One simulated second of the hybrid watch: the scheduler decides; when the camera samples,
/// `camera_sees_owner` is the only source of a watch sample.
struct Sim {
    watch: AbsenceWatch,
    scheduler: SonarScheduler,
    last_camera_ns: u64,
    max_gap_ns: u64,
    locks: usize,
    lock_without_camera: bool,
}

impl Sim {
    fn new(max_unconfirmed_s: u64) -> Self {
        let mut watch = AbsenceWatch::new(Duration::from_secs(8));
        watch.follow(&SessionId::parse("2").unwrap(), UID, 0);
        Self {
            watch,
            scheduler: SonarScheduler::new(Duration::from_secs(max_unconfirmed_s)),
            last_camera_ns: 0,
            max_gap_ns: 0,
            locks: 0,
            lock_without_camera: false,
        }
    }

    fn tick(&mut self, now: u64, verdict: SonarVerdict, camera_sees_owner: bool) {
        if !self.watch.sample_due(now, Duration::from_secs(1)) {
            return;
        }
        match self.scheduler.plan(now, obs(verdict, now)) {
            CameraPlan::StayOff => {}
            CameraPlan::Sample(_) => {
                self.max_gap_ns = self.max_gap_ns.max(now - self.last_camera_ns);
                self.last_camera_ns = now;
                let sample = if camera_sees_owner {
                    WatchSample::Seen
                } else {
                    WatchSample::Missed(MissCause::Absent)
                };
                self.scheduler.record_camera(now, sample);
                if let WatchDecision::Lock(_) = self.watch.record(now, sample) {
                    self.locks += 1;
                    if camera_sees_owner {
                        self.lock_without_camera = true;
                    }
                }
            }
        }
    }
}

proptest! {
    /// SPI4: whatever the sonar says, the camera samples at least once every
    /// `sonar_max_unconfirmed_s` (plus one tick), and the camera alone decides every lock.
    #[test]
    fn prop_spi4_camera_confirms_within_the_bound(
        bound in MIN_SONAR_MAX_UNCONFIRMED_S..=40,
        verdicts in proptest::collection::vec(0_usize..5, 120..400),
        owner in proptest::collection::vec(any::<bool>(), 120..400),
    ) {
        let mut sim = Sim::new(bound);
        for (i, v) in verdicts.iter().enumerate() {
            let now = (i as u64 + 1) * S;
            let sees = owner.get(i).copied().unwrap_or(true);
            sim.tick(now, ALL_VERDICTS[*v], sees);
        }
        prop_assert!(sim.max_gap_ns <= (bound + 1) * S, "gap {} s", sim.max_gap_ns / S);
        prop_assert!(!sim.lock_without_camera);
    }

    /// SPI4: an owner who left is locked out even if the sonar keeps saying `Present` (a wrong or
    /// forged verdict): at most the bound plus the delay later than at the last match.
    #[test]
    fn prop_spi4_forged_present_only_delays_the_lock_by_the_bound(
        bound in MIN_SONAR_MAX_UNCONFIRMED_S..=60,
        leave_at in 2_u64..30,
    ) {
        let mut sim = Sim::new(bound);
        let mut lock_at = None;
        for i in 1..=(leave_at + bound + 30) {
            let now = i * S;
            let before = sim.locks;
            sim.tick(now, SonarVerdict::Present, i < leave_at);
            if sim.locks > before && lock_at.is_none() {
                lock_at = Some(i);
            }
        }
        let lock_at = lock_at.expect("the camera locks the departed owner");
        prop_assert!(lock_at <= leave_at + bound + 8 + 1, "locked at {} s", lock_at);
        prop_assert_eq!(sim.locks, 1);
    }

    /// SPI4: `StayOff` only ever answers a fresh `Present` after a camera match within the bound.
    #[test]
    fn prop_spi4_stay_off_only_for_fresh_present_and_recent_match(
        confirmed in proptest::option::of(0_u64..200),
        received in 0_u64..200,
        now in 0_u64..200,
        v in 0_usize..5,
    ) {
        let mut s = scheduler_60s();
        if let Some(at) = confirmed {
            s.record_camera(at * S, WatchSample::Seen);
        }
        let plan = s.plan(now * S, obs(ALL_VERDICTS[v], received * S));
        if plan == CameraPlan::StayOff {
            prop_assert_eq!(ALL_VERDICTS[v], SonarVerdict::Present);
            prop_assert!(received <= now && (now - received) * S <= SONAR_REPORT_STALE_MS * MS);
            let at = confirmed.unwrap();
            prop_assert!(at <= now && now - at < DEFAULT_SONAR_MAX_UNCONFIRMED_S);
        }
    }
}
