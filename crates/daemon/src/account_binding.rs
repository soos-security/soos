//! Account binding of enrolled templates (GitHub #499, BSTO-01).
//!
//! A template records the account name it was enrolled for. Before a template is matched,
//! the daemon checks that this account still owns the UID: an account deleted and replaced by
//! another one with the same UID must not inherit the previous person's face. A template
//! written before the binding records no name and keeps its previous behaviour (no lookup);
//! `soos-enroll list` flags it.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use soos_biometric_store::{classify_account_binding, AccountBinding};

use crate::presence::account::{PasswordLock, SystemAccountGuard, UserName};

/// Resolves a UID to the name of the account that owns it (`Ok(None)`: no account).
///
/// A plain function pointer, so tests inject a fixed account database.
pub type AccountNameFn = fn(u32) -> Result<Option<String>, String>;

/// Upper bound of one account lookup in the request path. A slower answer fails closed.
pub const ACCOUNT_LOOKUP_TIMEOUT_MS: u64 = 250;

/// Upper bound of account lookups running at the same time on the blocking pool.
///
/// A lookup that outlives [`ACCOUNT_LOOKUP_TIMEOUT_MS`] (a hung NSS backend) keeps its
/// blocking-pool thread until NSS returns. The check runs before the per-UID attempt
/// reservation, so without this cap every request with a bound template would pin one more
/// thread. When the cap is reached the check fails closed without starting a lookup.
pub const MAX_ACCOUNT_LOOKUPS_IN_FLIGHT: usize = 4;

/// Account lookups currently running (finished or not, timed out or not).
static ACCOUNT_LOOKUPS_IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);

/// One slot of [`MAX_ACCOUNT_LOOKUPS_IN_FLIGHT`], released when the lookup itself returns
/// (the guard moves into the blocking task, so a timeout does not release it early).
struct LookupSlot;

impl LookupSlot {
    fn acquire() -> Option<Self> {
        ACCOUNT_LOOKUPS_IN_FLIGHT
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < MAX_ACCOUNT_LOOKUPS_IN_FLIGHT).then(|| n.saturating_add(1))
            })
            .ok()
            .map(|_| Self)
    }
}

impl Drop for LookupSlot {
    fn drop(&mut self) {
        ACCOUNT_LOOKUPS_IN_FLIGHT.fetch_sub(1, Ordering::AcqRel);
    }
}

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
/// [`ACCOUNT_LOOKUP_TIMEOUT_MS`]; a lookup error, a timeout, a failed task or
/// [`MAX_ACCOUNT_LOOKUPS_IN_FLIGHT`] lookups already running is [`AccountBinding::NoAccount`]
/// (fail closed).
pub async fn check_template_account(
    recorded: Option<&str>,
    uid: u32,
    lookup: AccountNameFn,
) -> AccountBinding {
    let Some(recorded) = recorded else {
        return AccountBinding::Unbound;
    };
    let Some(slot) = LookupSlot::acquire() else {
        return AccountBinding::NoAccount;
    };
    let task = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        lookup(uid)
    });
    let current =
        match tokio::time::timeout(Duration::from_millis(ACCOUNT_LOOKUP_TIMEOUT_MS), task).await {
            Ok(Ok(Ok(current))) => current,
            Ok(Ok(Err(_))) | Ok(Err(_)) | Err(_) => None,
        };
    classify_account_binding(Some(recorded), current.as_deref())
}

/// The current account name of `uid` through `lookup` on the blocking pool, bounded like
/// [`check_template_account`] ([`ACCOUNT_LOOKUP_TIMEOUT_MS`], at most
/// [`MAX_ACCOUNT_LOOKUPS_IN_FLIGHT`] lookups); `None` for no account, an error or a timeout
/// (fail closed). Used by the security key unlock (GitHub #817).
pub async fn lookup_account_name(uid: u32, lookup: AccountNameFn) -> Option<String> {
    let slot = LookupSlot::acquire()?;
    let task = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        lookup(uid)
    });
    match tokio::time::timeout(Duration::from_millis(ACCOUNT_LOOKUP_TIMEOUT_MS), task).await {
        Ok(Ok(Ok(current))) => current,
        Ok(Ok(Err(_))) | Ok(Err(_)) | Err(_) => None,
    }
}

/// Classifies the shadow password lock of an account name (security review 2026-11-10,
/// PSTKB-01 / GitHub #579).
///
/// A plain function pointer, so tests inject a fixed shadow database.
pub type PasswordLockFn = fn(&str) -> PasswordLock;

/// Production classifier: [`SystemAccountGuard::new`]`.password_lock` over `/etc/shadow`. An
/// account name that fails [`UserName::parse`] (never happens for a name obtained from
/// `getpwuid_r`, kept only for a fail-closed default of the function pointer) is
/// [`PasswordLock::Undeterminable`].
#[must_use]
pub fn system_password_lock(account: &str) -> PasswordLock {
    match UserName::parse(account) {
        Some(user) => SystemAccountGuard::new().password_lock(&user),
        None => PasswordLock::Undeterminable,
    }
}

/// Classifies the password lock of the account that owns `uid`.
///
/// `recorded` is the account name bound into the enrolled template. When it is `Some`, step
/// 8b' has already proven it equals the current owner of `uid`, so no account lookup runs.
/// When it is `None` (a template written before GitHub #499) one bounded lookup runs under
/// [`ACCOUNT_LOOKUP_TIMEOUT_MS`] and [`MAX_ACCOUNT_LOOKUPS_IN_FLIGHT`], exactly like
/// [`check_template_account`]; a lookup failure, a timeout or an exhausted slot pool is
/// [`PasswordLock::Undeterminable`], never [`PasswordLock::Locked`] (fail-closed in the
/// other direction would block every legacy template on an account-database hiccup; the
/// `Auth` path only ever refuses on a positive, determinable lock).
pub async fn check_password_lock(
    recorded: Option<&str>,
    uid: u32,
    lookup: AccountNameFn,
    classify: PasswordLockFn,
) -> PasswordLock {
    if let Some(recorded) = recorded {
        return classify(recorded);
    }
    let Some(slot) = LookupSlot::acquire() else {
        return PasswordLock::Undeterminable;
    };
    let task = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        lookup(uid)
    });
    let current =
        match tokio::time::timeout(Duration::from_millis(ACCOUNT_LOOKUP_TIMEOUT_MS), task).await {
            Ok(Ok(Ok(current))) => current,
            Ok(Ok(Err(_))) | Ok(Err(_)) | Err(_) => None,
        };
    match current {
        Some(account) => classify(&account),
        None => PasswordLock::Undeterminable,
    }
}
