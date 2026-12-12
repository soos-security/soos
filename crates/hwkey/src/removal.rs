//! Lock on removal: once a verified key was seen, unplugging it locks the session once.
//!
//! The watch is armed only by a verified proof (a silent presence check or an unlock) and only
//! when the owner opted in. The adapter polls whether the armed key's device is still present;
//! [`REMOVAL_CONFIRM_POLLS`] absent polls in a row fire [`RemovalAction::Lock`] once and disarm,
//! so a short USB glitch does not lock and one removal never locks twice. Plugging a key back
//! in never re-arms by itself and never unlocks: the machine has no unlock action at all.

use crate::assertion::{PresenceProof, UnlockProof};
use crate::ids::KeyId;
use crate::mode::KeyPolicy;

/// Absent polls in a row before the lock fires.
pub const REMOVAL_CONFIRM_POLLS: u8 = 2;

/// What the caller must do after an observation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemovalAction {
    /// Nothing.
    None,
    /// Lock the session (through the daemon's dedicated `lock_session`).
    Lock,
}

/// The lock-on-removal machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovalWatch {
    enabled: bool,
    armed: Option<KeyId>,
    absent_polls: u8,
}

impl RemovalWatch {
    /// A disarmed watch; it can only arm when `policy` opts in.
    #[must_use]
    pub fn new(policy: &KeyPolicy) -> Self {
        Self {
            enabled: policy.lock_on_removal(),
            armed: None,
            absent_polls: 0,
        }
    }

    fn arm(&mut self, key_id: KeyId) {
        if self.enabled {
            self.armed = Some(key_id);
            self.absent_polls = 0;
        }
    }

    /// Arms on a verified silent presence check.
    pub fn arm_presence(&mut self, proof: &PresenceProof) {
        self.arm(proof.key_id());
    }

    /// Arms on a verified unlock.
    pub fn arm_unlock(&mut self, proof: &UnlockProof) {
        self.arm(proof.key_id());
    }

    /// Disarms if armed with `key_id` (revocation).
    pub fn disarm_key(&mut self, key_id: &KeyId) {
        if self.armed.as_ref() == Some(key_id) {
            self.armed = None;
            self.absent_polls = 0;
        }
    }

    /// Whether a removal would lock.
    #[must_use]
    pub fn is_armed(&self) -> bool {
        self.armed.is_some()
    }

    /// One poll: is the armed key's device still present?
    pub fn observe(&mut self, present: bool) -> RemovalAction {
        if self.armed.is_none() {
            return RemovalAction::None;
        }
        if present {
            self.absent_polls = 0;
            return RemovalAction::None;
        }
        self.absent_polls = self.absent_polls.saturating_add(1);
        if self.absent_polls >= REMOVAL_CONFIRM_POLLS {
            self.armed = None;
            self.absent_polls = 0;
            return RemovalAction::Lock;
        }
        RemovalAction::None
    }
}
