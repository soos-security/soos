//! Enrollment target of the guided enrollment (GitHub #547, GUI-01).
//!
//! The account typed in the field is the only input: its UID is resolved through
//! the account database when the template is saved, never typed. Root is never an implicit
//! target (the rule of `soos-enroll`, GitHub #184), and replacing a template already listed
//! for the resolved UID needs an explicit confirmation.

#![forbid(unsafe_code)]

use nix::errno::Errno;
use soos_enrollment_cli::args::resolve_default_target_uid;

/// The account a guided enrollment writes its template for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrollmentTarget {
    /// UID owning the account (resolved, never typed).
    pub uid: u32,
    /// Account name, as resolved.
    pub username: String,
}

/// Why the account field does not name an enrollment target, in the words of the page.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EnrollmentTargetError {
    /// The field is empty.
    #[error("Type the name of the account to enroll")]
    EmptyUsername,
    /// No account has this name.
    #[error("No account with this name on this PC")]
    UnknownAccount(String),
    /// The account database could not answer, and why.
    #[error("The accounts of this PC could not be read.")]
    Lookup(String),
    /// The typed name is not the name the account database gives for its UID (an alias or
    /// a duplicate passwd entry): the daemon would refuse the bound template.
    #[error("{typed} is another name of {primary}. Type {primary}.")]
    NotPrimaryName {
        /// Name typed in the field.
        typed: String,
        /// Name returned for the UID (`getpwuid_r`), the one the daemon compares.
        primary: String,
    },
    /// The resolved UID has no name in the account database.
    #[error("This user number has no account name.")]
    UnnamedUid(u32),
}

/// Checks that the target's name is the one the account database gives for its UID.
///
/// The daemon compares a bound template against `getpwuid_r(uid)` and the Polkit import
/// binds that name, so the direct save path binds only a name that matches it.
///
/// # Errors
/// [`EnrollmentTargetError::NotPrimaryName`] for an alias, and
/// [`EnrollmentTargetError::UnnamedUid`] when the UID has no name.
pub fn require_primary_name(
    target: &EnrollmentTarget,
    name_of: &dyn Fn(u32) -> Option<String>,
) -> Result<(), EnrollmentTargetError> {
    match name_of(target.uid) {
        Some(primary) if primary == target.username => Ok(()),
        Some(primary) => Err(EnrollmentTargetError::NotPrimaryName {
            typed: target.username.clone(),
            primary,
        }),
        None => Err(EnrollmentTargetError::UnnamedUid(target.uid)),
    }
}

/// Resolves the Username field (surrounding whitespace ignored) to its account.
///
/// # Errors
/// [`EnrollmentTargetError`] for an empty field, an unknown account or a lookup failure.
pub fn resolve_enrollment_target(
    field: &str,
    lookup: &dyn Fn(&str) -> Result<Option<u32>, String>,
) -> Result<EnrollmentTarget, EnrollmentTargetError> {
    let name = field.trim();
    if name.is_empty() {
        return Err(EnrollmentTargetError::EmptyUsername);
    }
    match lookup(name) {
        Ok(Some(uid)) => Ok(EnrollmentTarget {
            uid,
            username: name.to_string(),
        }),
        Ok(None) => Err(EnrollmentTargetError::UnknownAccount(name.to_string())),
        Err(e) => Err(EnrollmentTargetError::Lookup(e)),
    }
}

/// Initial value of the Username field.
///
/// The invoking user, as `soos-enroll` picks it ([`resolve_default_target_uid`]: the real UID
/// of a normal session, `SUDO_UID` / `PKEXEC_UID` in a root session), mapped to its name.
/// Empty when that rule refuses (a root session without an invoking user, a malformed
/// variable) or the UID has no name: root is never an implicit target.
#[must_use]
pub fn default_enrollment_username(
    real_uid: u32,
    sudo_uid: Option<&str>,
    pkexec_uid: Option<&str>,
    name_of: &dyn Fn(u32) -> Option<String>,
) -> String {
    resolve_default_target_uid(real_uid, sudo_uid, pkexec_uid)
        .ok()
        .and_then(name_of)
        .unwrap_or_default()
}

/// Whether saving for `target_uid` replaces a listed template that was not confirmed for
/// that UID.
#[must_use]
pub fn replacement_needs_confirmation(
    target_uid: u32,
    enrolled: &[u32],
    confirmed: Option<u32>,
) -> bool {
    enrolled.contains(&target_uid) && confirmed != Some(target_uid)
}

/// Production account lookup by name (`getpwnam_r`).
///
/// # Errors
/// A message when the account database cannot answer.
pub fn system_uid_of(name: &str) -> Result<Option<u32>, String> {
    match nix::unistd::User::from_name(name) {
        Ok(user) => Ok(user.map(|u| u.uid.as_raw())),
        // getpwnam_r(3): an account service that does not know the name may answer any of these.
        Err(Errno::ENOENT | Errno::ESRCH | Errno::EBADF | Errno::EPERM) => Ok(None),
        Err(e) => {
            tracing::warn!("the account database could not be read: {e}");
            Err(e.to_string())
        }
    }
}

/// Production account name by UID (`getpwuid_r`).
#[must_use]
pub fn system_name_of(uid: u32) -> Option<String> {
    nix::unistd::User::from_uid(nix::unistd::Uid::from_raw(uid))
        .ok()
        .flatten()
        .map(|u| u.name)
}

/// [`default_enrollment_username`] for this process (real UID, `SUDO_UID`, `PKEXEC_UID`).
#[must_use]
pub fn process_default_enrollment_username() -> String {
    // A non-UTF-8 value is mapped to a non-numeric marker so it fails closed.
    let sudo = std::env::var_os("SUDO_UID");
    let pkexec = std::env::var_os("PKEXEC_UID");
    default_enrollment_username(
        nix::unistd::getuid().as_raw(),
        sudo.as_deref().map(|v| v.to_str().unwrap_or("\u{fffd}")),
        pkexec.as_deref().map(|v| v.to_str().unwrap_or("\u{fffd}")),
        &system_name_of,
    )
}
