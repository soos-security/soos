//! The opt-in device-bound credential policy of the remote companion (GitHub #354 Part 1, ADR
//! 2026-12-18 "Device-Bound Phone Authentication for `soos-remote`").
//!
//! `device_bound_actions` in `remote.toml` names the sensitive actions (`unlock`, `camera`)
//! that accept only an assertion from a credential that is not backup eligible (WebAuthn flag
//! `BE = 0`: a passkey whose key never leaves its device, such as a FIDO2 security key). The
//! flag is self-asserted under attestation `none`; the trusted enrolment ceremony (tailnet
//! identity and local one-time code) is what makes it acceptable. Pure: no I/O, no logging.

/// A sensitive action the policy can cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceBoundAction {
    /// `POST /api/unlock`.
    Unlock,
    /// `POST /api/camera/start` (the live camera view).
    Camera,
}

impl DeviceBoundAction {
    /// The exact, case-sensitive configuration name; anything else is `None`.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "unlock" => Some(Self::Unlock),
            "camera" => Some(Self::Camera),
            _ => None,
        }
    }

    /// The configuration name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unlock => "unlock",
            Self::Camera => "camera",
        }
    }
}

/// Which actions require a device-bound credential; `Default` = none (policy off).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DeviceBoundPolicy {
    /// `unlock` listed.
    pub unlock: bool,
    /// `camera` listed.
    pub camera: bool,
}

impl DeviceBoundPolicy {
    /// Parses `device_bound_actions`: every entry a known action, each at most once.
    ///
    /// # Errors
    ///
    /// The index of the first unknown or repeated entry (its text is never returned).
    pub fn parse(raw: &[String]) -> Result<Self, usize> {
        let mut policy = Self::default();
        for (index, entry) in raw.iter().enumerate() {
            let slot = match DeviceBoundAction::parse(entry) {
                Some(DeviceBoundAction::Unlock) => &mut policy.unlock,
                Some(DeviceBoundAction::Camera) => &mut policy.camera,
                None => return Err(index),
            };
            if *slot {
                return Err(index);
            }
            *slot = true;
        }
        Ok(policy)
    }

    /// Whether `action` accepts only a device-bound credential.
    #[must_use]
    pub const fn requires(self, action: DeviceBoundAction) -> bool {
        match action {
            DeviceBoundAction::Unlock => self.unlock,
            DeviceBoundAction::Camera => self.camera,
        }
    }

    /// Whether any action is covered.
    #[must_use]
    pub const fn is_enabled(self) -> bool {
        self.unlock || self.camera
    }
}

/// Whether a verified assertion comes from a device-bound credential: the stored record and
/// the assertion's own `authenticatorData` both say `BE = 0`. An unreadable assertion flag
/// (`None`) is never device-bound (fail closed).
#[must_use]
pub const fn is_device_bound(
    stored_backup_eligible: bool,
    assertion_backup_eligible: Option<bool>,
) -> bool {
    !stored_backup_eligible && matches!(assertion_backup_eligible, Some(false))
}

/// The kind of a stored credential, as `soos-remote passkeys list` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialKind {
    /// A backup-eligible passkey (`BE = 1`), synced by a password manager or able to be.
    SyncedPasskey,
    /// A passkey that is not backup eligible (`BE = 0`).
    DeviceBoundPasskey,
}

impl CredentialKind {
    /// The kind of a record with this stored BE flag.
    #[must_use]
    pub const fn of(backup_eligible: bool) -> Self {
        if backup_eligible {
            Self::SyncedPasskey
        } else {
            Self::DeviceBoundPasskey
        }
    }

    /// The listing label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SyncedPasskey => "passkey-synced",
            Self::DeviceBoundPasskey => "passkey-device-bound",
        }
    }
}
