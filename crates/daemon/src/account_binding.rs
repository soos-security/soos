//! Account binding of enrolled templates (GitHub #499, BSTO-01).
//!
//! A template records the account name it was enrolled for. Before a template is matched,
//! the daemon checks that this account still owns the UID: an account deleted and replaced by
//! another one with the same UID must not inherit the previous person's face. A template
//! written before the binding records no name and keeps its previous behaviour (no lookup);
//! `soos-enroll list` flags it.

use std::time::Duration;

use soos_biometric_store::{classify_account_binding, AccountBinding};

/// Resolves a UID to the name of the account that owns it (`Ok(None)`: no account).
///
/// A plain function pointer, so tests inject a fixed account database.
pub type AccountNameFn = fn(u32) -> Result<Option<String>, String>;

/// Upper bound of one account lookup in the request path. A slower answer fails closed.
pub const ACCOUNT_LOOKUP_TIMEOUT_MS: u64 = 250;

/// Production lookup: the system account database (`getpwuid_r` through NSS).
///
/// # Errors
/// A message when the account database cannot answer (never the account name).
pub fn system_account_name(uid: u32) -> Result<Option<String>, String> {
    nix::unistd::User::from_uid(nix::unistd::Uid::from_raw(uid))
        .map(|user| user.map(|u| u.name))
        .map_err(|e| format!("account lookup failed: {e}"))
}

/// Classifies `recorded` (the account name stored in the template) against the current owner
/// of `uid`.
///
/// An unbound template (`recorded == None`) is [`AccountBinding::Unbound`] and never calls
/// `lookup`. Otherwise `lookup` runs on the blocking pool under
/// [`ACCOUNT_LOOKUP_TIMEOUT_MS`]; a lookup error, a timeout or a failed task is
/// [`AccountBinding::NoAccount`] (fail closed).
pub async fn check_template_account(
    recorded: Option<&str>,
    uid: u32,
    lookup: AccountNameFn,
) -> AccountBinding {
    let Some(recorded) = recorded else {
        return AccountBinding::Unbound;
    };
    let task = tokio::task::spawn_blocking(move || lookup(uid));
    let current =
        match tokio::time::timeout(Duration::from_millis(ACCOUNT_LOOKUP_TIMEOUT_MS), task).await {
            Ok(Ok(Ok(current))) => current,
            Ok(Ok(Err(_))) | Ok(Err(_)) | Err(_) => None,
        };
    classify_account_binding(Some(recorded), current.as_deref())
}
