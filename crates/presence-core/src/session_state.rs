//! The logind session ID and session snapshot types of the presence state (moved from the
//! daemon's logind adapter, GitHub #671 PR 10; the adapter re-exports them as
//! `soos_daemon::presence::logind::{SessionId, LogindSessionState}`).

use soos_admission::session_policy::{is_valid_session_id, SessionRecord};

use crate::account::UserName;

/// Validated logind session ID (ASCII alphanumeric, 1..=`MAX_SESSION_ID_LEN` bytes).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SessionId(String);

impl SessionId {
    /// `None` for an invalid ID (never sent to logind).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        if is_valid_session_id(raw) {
            Some(Self(raw.to_string()))
        } else {
            None
        }
    }

    /// The ID.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One logind snapshot of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogindSessionState {
    /// Session ID.
    pub id: SessionId,
    /// Same struct and predicate as the `Auth` path (`check_local_seat_session_of`).
    pub record: SessionRecord,
    /// `LockedHint`; `false` when the property is absent or ill-typed (never scans).
    pub locked: bool,
    /// Session property `Name` (owner's user name), validated; `None` when absent,
    /// ill-typed or invalid (the account guard then refuses).
    pub user_name: Option<UserName>,
}
