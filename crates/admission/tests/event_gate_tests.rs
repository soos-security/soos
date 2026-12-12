//! Contractual tests for `PasswordFailed` event admission (security review 2026-11-10:
//! DIPCC-01 #514, DIPC-03 #511, EVID-02 #529; matrix rows DAL4, DAL7-DAL10).
//!
//! Contract (`soos_daemon::event_gate::EventGate::admit`, called verbatim by the dispatcher):
//! 1. an event from a remote-login PAM service (`sshd`, ...) never captures and consumes no
//!    quota;
//! 2. an unprivileged peer may report only for itself (ADR 2026-09-30, unchanged);
//! 3. root peers are counted per PAM service and per target UID, so a flood for one target or
//!    through one service never starves another; unprivileged peers are counted per account
//!    (every subordinate UID shares one key);
//! 4. an unprivileged self-report captures only while the peer owns a local seat session;
//! 5. the capture reason records the sanitized PAM service: `PasswordFailed:<service>`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::cell::Cell;

use soos_admission::event_gate::{
    is_remote_login_service, password_failed_evidence_reason, EventDrop, EventGate,
    MAX_EVENT_SERVICES, REMOTE_LOGIN_SERVICES,
};
use soos_admission::limits::{PeerAccount, PeerLimitsConfig, DEFAULT_MAX_EVENTS_PER_WINDOW};
use soos_admission::subordinate_ids::SubordinateIdRanges;
use soos_protocol::types::{Event, EventKind, CURRENT_VERSION};

const NOW: u64 = 1_000_000_000_000;

fn event(uid: Option<u32>, service: &str) -> Event {
    Event {
        version: CURRENT_VERSION,
        kind: EventKind::PasswordFailed,
        request_id: None,
        uid,
        service: service.to_string(),
        timestamp_monotonic_ns: NOW,
    }
}

fn gate() -> EventGate {
    EventGate::new(&PeerLimitsConfig::default())
}

fn seat(_uid: u32) -> bool {
    true
}

fn no_seat(_uid: u32) -> bool {
    false
}

/// DAL4: every subordinate UID shares one event quota.
#[test]
fn test_dal4_subordinate_uids_share_one_event_quota() {
    let ranges = SubordinateIdRanges::parse("mallory:100000:65536\n").expect("ranges");
    let mut gate = gate();
    let mut admitted = 0u32;
    for i in 0..20u32 {
        let uid = 100_000 + i;
        let peer = PeerAccount::classify(uid, &ranges);
        if gate
            .admit(peer, uid, &event(None, "swaylock"), NOW, seat)
            .is_ok()
        {
            admitted += 1;
        }
    }
    assert_eq!(
        admitted, DEFAULT_MAX_EVENTS_PER_WINDOW,
        "subordinate UIDs never get a fresh quota each"
    );
}

/// DAL7 (#511 a, #514): an unprivileged self-report without a local seat session stores
/// nothing; with one it captures under the peer's own UID.
#[test]
fn test_dal7_unprivileged_self_report_needs_a_local_seat_session() {
    let mut gate = gate();
    let asked = Cell::new(None);
    let drop = gate
        .admit(
            PeerAccount::Account(1001),
            1001,
            &event(None, "swaylock"),
            NOW,
            |uid| {
                asked.set(Some(uid));
                false
            },
        )
        .expect_err("no seat session: dropped");
    assert_eq!(drop, EventDrop::NoLocalSeatSession);
    assert_eq!(asked.get(), Some(1001), "the peer's own UID is checked");

    let capture = gate
        .admit(
            PeerAccount::Account(1001),
            1001,
            &event(Some(1001), "swaylock"),
            NOW,
            seat,
        )
        .expect("seat session: captured");
    assert_eq!(capture.target_uid, 1001);
}

/// DAL7: the foreign-UID rule of ADR 2026-09-30 is unchanged.
#[test]
fn test_dal7_unprivileged_peer_cannot_report_for_another_uid() {
    let mut gate = gate();
    assert_eq!(
        gate.admit(
            PeerAccount::Account(1001),
            1001,
            &event(Some(1000), "swaylock"),
            NOW,
            seat
        )
        .err(),
        Some(EventDrop::ForeignUid)
    );
}

/// DAL8 (#511 b, #529): root events are counted per service and per target UID.
#[test]
fn test_dal8_root_flood_for_one_target_does_not_starve_another() {
    let mut gate = gate();
    for _ in 0..DEFAULT_MAX_EVENTS_PER_WINDOW {
        gate.admit(
            PeerAccount::Root,
            0,
            &event(Some(1001), "su-l"),
            NOW,
            no_seat,
        )
        .expect("within the quota of (su-l, 1001)");
    }
    assert_eq!(
        gate.admit(
            PeerAccount::Root,
            0,
            &event(Some(1001), "su-l"),
            NOW,
            no_seat
        )
        .err(),
        Some(EventDrop::QuotaExceeded),
        "the flooded bucket is exhausted"
    );
    let other_target = gate
        .admit(
            PeerAccount::Root,
            0,
            &event(Some(1000), "su-l"),
            NOW,
            no_seat,
        )
        .expect("another target keeps its quota");
    assert_eq!(other_target.target_uid, 1000);
    let other_service = gate
        .admit(
            PeerAccount::Root,
            0,
            &event(Some(1001), "gdm-password"),
            NOW,
            no_seat,
        )
        .expect("another service keeps its quota for the same target");
    assert_eq!(other_service.target_uid, 1001);
}

/// DAL8: root peers need no seat session (the greeter worker is in none) and default to
/// their own UID when the event names none.
#[test]
fn test_dal8_root_peer_needs_no_seat_session() {
    let mut gate = gate();
    let capture = gate
        .admit(PeerAccount::Root, 0, &event(None, "login"), NOW, no_seat)
        .expect("root event captured");
    assert_eq!(capture.target_uid, 0);
}

/// DAL8: the per-service table is bounded; extra services share one overflow quota and are
/// never refused for lack of a table slot.
#[test]
fn test_dal8_service_table_is_bounded() {
    let mut gate = gate();
    for i in 0..MAX_EVENT_SERVICES {
        gate.admit(
            PeerAccount::Root,
            0,
            &event(Some(1000), &format!("svc{i}")),
            NOW,
            no_seat,
        )
        .expect("tracked service");
    }
    assert!(gate.tracked_services() <= MAX_EVENT_SERVICES);
    let mut overflow_admitted = 0u32;
    for i in 0..20usize {
        if gate
            .admit(
                PeerAccount::Root,
                0,
                &event(Some(1000), &format!("extra{i}")),
                NOW,
                no_seat,
            )
            .is_ok()
        {
            overflow_admitted += 1;
        }
    }
    assert!(gate.tracked_services() <= MAX_EVENT_SERVICES);
    assert_eq!(
        overflow_admitted, DEFAULT_MAX_EVENTS_PER_WINDOW,
        "untracked services share one overflow quota"
    );
}

/// DAL9 (#529): remote-login services never capture and consume no quota.
#[test]
fn test_dal9_remote_login_services_never_capture() {
    for service in REMOTE_LOGIN_SERVICES {
        assert!(is_remote_login_service(service));
    }
    assert!(is_remote_login_service("SSHD"));
    assert!(!is_remote_login_service("sudo"));
    assert!(!is_remote_login_service("gdm-password"));
    assert!(!is_remote_login_service("sshd-extra"));

    let mut gate = gate();
    for _ in 0..50 {
        assert_eq!(
            gate.admit(PeerAccount::Root, 0, &event(Some(1000), "sshd"), NOW, seat)
                .err(),
            Some(EventDrop::RemoteService)
        );
    }
    for _ in 0..DEFAULT_MAX_EVENTS_PER_WINDOW {
        gate.admit(PeerAccount::Root, 0, &event(Some(1000), "login"), NOW, seat)
            .expect("remote events consumed no quota");
    }
}

/// DAL10 (#529): the evidence reason records the sanitized PAM service.
#[test]
fn test_dal10_reason_records_the_sanitized_service() {
    assert_eq!(
        password_failed_evidence_reason("sudo"),
        "PasswordFailed:sudo"
    );
    assert_eq!(
        password_failed_evidence_reason("gdm-password"),
        "PasswordFailed:gdm-password"
    );
    assert_eq!(
        password_failed_evidence_reason(""),
        "PasswordFailed:unknown"
    );
    assert_eq!(
        password_failed_evidence_reason("a b/../\n\u{1b}[31mx"),
        "PasswordFailed:ab..31mx"
    );
    let long = "s".repeat(500);
    let reason = password_failed_evidence_reason(&long);
    assert_eq!(reason.len(), "PasswordFailed:".len() + 64);

    let mut gate = gate();
    let capture = gate
        .admit(PeerAccount::Root, 0, &event(Some(1000), "sudo"), NOW, seat)
        .expect("captured");
    assert_eq!(capture.reason, "PasswordFailed:sudo");
}
