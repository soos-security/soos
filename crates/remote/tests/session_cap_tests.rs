//! GitHub #609 (review finding RUNL-03): another local account's sessions must not make the
//! owner's status, lock and unlock unavailable.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "Test code utilizes direct assertions and indexing"
)]

use soos_remote::logind::{select_own_sessions, ListedSession, SourceError};
use soos_remote::{MAX_LISTED_SESSIONS, MAX_OWN_SESSIONS};

const OWNER: u32 = 1000;
const OTHER: u32 = 1001;

fn listed(id: &str, uid: u32) -> ListedSession {
    ListedSession {
        id: id.to_string(),
        uid,
        path: format!("/org/freedesktop/login1/session/_{id}"),
    }
}

#[test]
fn test_609_many_sessions_of_another_uid_do_not_hide_the_owner() {
    let mut listing: Vec<ListedSession> =
        (0..300).map(|i| listed(&format!("o{i}"), OTHER)).collect();
    listing.push(listed("c2", OWNER));
    let own = select_own_sessions(listing, OWNER).expect("the owner's session is found");
    assert_eq!(own.len(), 1);
    assert_eq!(own[0].0, "c2");
}

#[test]
fn test_609_listing_cap_is_the_logind_session_ceiling() {
    // logind refuses new sessions beyond SessionsMax (default 8192), so no unprivileged
    // account can push a default system past this bound.
    assert_eq!(MAX_LISTED_SESSIONS, 8192);
    let listing: Vec<ListedSession> = (0..MAX_LISTED_SESSIONS)
        .map(|i| listed(&format!("o{i}"), OTHER))
        .collect();
    assert_eq!(select_own_sessions(listing, OWNER).unwrap(), vec![]);
    let over: Vec<ListedSession> = (0..=MAX_LISTED_SESSIONS)
        .map(|i| listed(&format!("o{i}"), OTHER))
        .collect();
    assert_eq!(
        select_own_sessions(over, OWNER),
        Err(SourceError::TooManySessions)
    );
}

#[test]
fn test_609_own_session_cap_and_id_filter_still_apply() {
    let too_many: Vec<ListedSession> = (0..=MAX_OWN_SESSIONS)
        .map(|i| listed(&format!("c{i}"), OWNER))
        .collect();
    assert_eq!(
        select_own_sessions(too_many, OWNER),
        Err(SourceError::TooManySessions)
    );
    let invalid = vec![listed("../evil", OWNER), listed("c3", OWNER)];
    let own = select_own_sessions(invalid, OWNER).unwrap();
    assert_eq!(own.len(), 1, "an invalid session id is skipped");
}
