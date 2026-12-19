//! The owner-chosen mode and the decision that combines the key factor with the face outcome.
//!
//! Off is the default and is exactly today's face-only verdict, whatever key is plugged in.
//! The plain stick is a weak factor: the policy accepts it only in the key-and-face mode, and
//! [`decide`] never lets it stand alone. Every refusal maps to `PAM_IGNORE` in the PAM module
//! (the password prompt); nothing here can produce a success from an error.

use std::fmt;

use crate::ids::UserName;

/// Smallest `[dispatcher] connection_timeout_ms` (and recommended PAM `timeout_ms`) of a key
/// mode: the daemon bounds the key search and the touch by the connection timeout, and the PAM
/// module bounds everything after the PIN by `timeout_ms` (review MINOR-5 of #817 PR 3). Below
/// it the daemon warns at startup and `soos-admin status` flags the setting.
pub const KEY_MODE_MIN_TIMEOUT_MS: u64 = 5_000;

/// Fewest PIN retries a key must have left before the daemon relays a PIN to it (review MAJOR-2
/// of #817 PR 3): wrong PINs (a lock screen sending the login password, say) can never block
/// the key; the owner keeps attempts for the key's own tool.
pub const KEY_MIN_PIN_RETRIES: u8 = 3;

/// The owner's choice (`[hwkey] mode` of `daemon.toml`, a later slice).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyMode {
    /// No key involved: the face path is unchanged (default).
    #[default]
    Off,
    /// The FIDO2 key (touch and PIN) unlocks on its own; the face is not used.
    KeyOnly,
    /// Both the key and the face are required, `sudo` included.
    KeyAndFace,
    /// The face as today; the FIDO2 key replaces it only when the camera is unavailable.
    Fallback,
}

impl KeyMode {
    /// Every mode, in configuration order: the one list of the accepted `[hwkey] mode` names
    /// (the daemon parser, `soos-admin key-unlock` and, mirrored and pinned by an invariant,
    /// the setup wizard).
    pub const ALL: [KeyMode; 4] = [Self::Off, Self::KeyOnly, Self::KeyAndFace, Self::Fallback];

    /// Stable configuration name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::KeyOnly => "key_only",
            Self::KeyAndFace => "key_and_face",
            Self::Fallback => "fallback",
        }
    }

    /// Parses a configuration name.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.as_str() == text)
    }

    /// Whether presence auto-unlock may unlock a session in this mode (GitHub #817, review of
    /// PR #864). Presence verifies the face only and can neither ask for a touch nor relay a
    /// PIN, so the modes that require the key (`key_only`, `key_and_face`) never let it
    /// unlock: the face alone would otherwise bypass the key the owner chose. `off` and
    /// `fallback` (the face as before; the key only when the camera is unavailable) allow it.
    #[must_use]
    pub fn allows_presence_unlock(self) -> bool {
        match self {
            Self::Off | Self::Fallback => true,
            Self::KeyOnly | Self::KeyAndFace => false,
        }
    }

    /// Whether the companion's opt-in, passkey-authenticated remote unlock (`soos-remote`) may
    /// unlock a session in this mode (GitHub #817, owner decision of 2026-12-19: "key required"
    /// means required everywhere). The phone never touches the key, so the modes that require
    /// it (`key_only`, `key_and_face`) refuse it; `off` and `fallback` (the key is optional)
    /// allow it, the same rule as [`Self::allows_presence_unlock`]. The daemon answers the
    /// companion's `RemoteUnlockPermit` request from this decision.
    #[must_use]
    pub fn allows_remote_unlock(self) -> bool {
        match self {
            Self::Off | Self::Fallback => true,
            Self::KeyOnly | Self::KeyAndFace => false,
        }
    }
}

/// A policy refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyError {
    /// The plain stick is allowed only in the key-and-face mode.
    PlainStickNeedsFace,
}

impl fmt::Display for PolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::PlainStickNeedsFace => {
                "the plain USB stick is allowed only in the key_and_face mode (it can be copied)"
            }
        })
    }
}

impl std::error::Error for PolicyError {}

/// The validated policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyPolicy {
    mode: KeyMode,
    plain_stick: bool,
    lock_on_removal: bool,
}

impl KeyPolicy {
    /// Validates a policy.
    ///
    /// # Errors
    /// [`PolicyError::PlainStickNeedsFace`] when `plain_stick` is set outside
    /// [`KeyMode::KeyAndFace`].
    pub fn new(
        mode: KeyMode,
        plain_stick: bool,
        lock_on_removal: bool,
    ) -> Result<Self, PolicyError> {
        if plain_stick && mode != KeyMode::KeyAndFace {
            return Err(PolicyError::PlainStickNeedsFace);
        }
        Ok(Self {
            mode,
            plain_stick,
            lock_on_removal,
        })
    }

    /// The mode.
    #[must_use]
    pub fn mode(&self) -> KeyMode {
        self.mode
    }

    /// Whether the plain stick is accepted (with the face).
    #[must_use]
    pub fn plain_stick(&self) -> bool {
        self.plain_stick
    }

    /// Whether removing a verified key locks the session (independent of the mode: it only
    /// removes rights).
    #[must_use]
    pub fn lock_on_removal(&self) -> bool {
        self.lock_on_removal
    }
}

/// What the face pipeline concluded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaceOutcome {
    /// A live, enrolled face matched.
    Matched,
    /// The camera worked and no face matched.
    NotMatched,
    /// The camera could not be used (missing, busy, broken).
    CameraUnavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Factor {
    Absent,
    Fido2,
    PlainStick,
}

/// The key factor of one attempt; only built from a verified proof (or absent).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyFactor<'a> {
    factor: Factor,
    user: Option<&'a UserName>,
}

impl<'a> KeyFactor<'a> {
    /// No key proof.
    #[must_use]
    pub fn absent() -> Self {
        Self {
            factor: Factor::Absent,
            user: None,
        }
    }

    pub(crate) fn fido2(user: &'a UserName) -> Self {
        Self {
            factor: Factor::Fido2,
            user: Some(user),
        }
    }

    pub(crate) fn plain_stick(user: &'a UserName) -> Self {
        Self {
            factor: Factor::PlainStick,
            user: Some(user),
        }
    }
}

/// Why an attempt is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefuseReason {
    /// The mode needs a verified FIDO2 key (or, with the face, an accepted plain stick).
    KeyMissing,
    /// The face did not match.
    FaceNotMatched,
    /// The camera was unavailable.
    CameraUnavailable,
    /// A plain stick was the only factor.
    PlainStickAlone,
}

/// The decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Authenticate.
    Allow,
    /// Do not authenticate (the PAM module answers `PAM_IGNORE`).
    Refuse(RefuseReason),
}

/// Today's verdict without any key: only a matched face allows.
#[must_use]
pub fn face_only_verdict(face: FaceOutcome) -> Verdict {
    match face {
        FaceOutcome::Matched => Verdict::Allow,
        FaceOutcome::NotMatched => Verdict::Refuse(RefuseReason::FaceNotMatched),
        FaceOutcome::CameraUnavailable => Verdict::Refuse(RefuseReason::CameraUnavailable),
    }
}

/// Combines the key factor of `user` with the face outcome under `policy`. A proof issued for
/// another user counts as absent.
#[must_use]
pub fn decide(
    policy: &KeyPolicy,
    user: &UserName,
    key: KeyFactor<'_>,
    face: FaceOutcome,
) -> Verdict {
    let factor = match key.user {
        Some(owner) if owner == user => key.factor,
        _ => Factor::Absent,
    };
    match policy.mode {
        KeyMode::Off => face_only_verdict(face),
        KeyMode::KeyOnly => match factor {
            Factor::Fido2 => Verdict::Allow,
            Factor::PlainStick => Verdict::Refuse(RefuseReason::PlainStickAlone),
            Factor::Absent => Verdict::Refuse(RefuseReason::KeyMissing),
        },
        KeyMode::KeyAndFace => {
            let key_ok = match factor {
                Factor::Fido2 => true,
                Factor::PlainStick => policy.plain_stick,
                Factor::Absent => false,
            };
            match face_only_verdict(face) {
                Verdict::Allow if key_ok => Verdict::Allow,
                Verdict::Allow => Verdict::Refuse(RefuseReason::KeyMissing),
                refused => refused,
            }
        }
        KeyMode::Fallback => match (face, factor) {
            (FaceOutcome::CameraUnavailable, Factor::Fido2) => Verdict::Allow,
            (FaceOutcome::CameraUnavailable, Factor::PlainStick) => {
                Verdict::Refuse(RefuseReason::PlainStickAlone)
            }
            _ => face_only_verdict(face),
        },
    }
}
