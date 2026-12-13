//! The production client [`UPowerKbd`]: one bus connection (spec §5.2 "Connect",
//! "Deadlines", "Values").
//!
//! TDD Red phase: stubs with the specified signatures.

use std::path::Path;
use std::time::{Duration, Instant};

use crate::{BacklightPath, KbdBus, KbdError};

/// The production client: one bus connection.
#[derive(Debug)]
pub struct UPowerKbd {
    deadline: Option<Instant>,
}

impl UPowerKbd {
    /// Connects to `socket`, authenticates as `uid` (SASL EXTERNAL), sends `Hello`, all
    /// within `min(CONNECT_TIMEOUT_MS, budget)`. Production callers pass `SYSTEM_BUS_SOCKET`;
    /// tests pass a fake bus.
    ///
    /// # Errors
    /// [`KbdError::BusUnavailable`], [`KbdError::Timeout`], [`KbdError::Auth`],
    /// [`KbdError::Protocol`], [`KbdError::Closed`].
    pub fn connect(socket: &Path, uid: u32, budget: Duration) -> Result<Self, KbdError> {
        // TDD Red stub.
        let _ = (socket, uid, budget);
        Err(KbdError::Failed)
    }

    /// Caps every later call at `min(CALL_TIMEOUT_MS, until - now)`; `None` =
    /// `CALL_TIMEOUT_MS` only.
    pub fn set_deadline(&mut self, until: Option<Instant>) {
        self.deadline = until;
    }
}

impl KbdBus for UPowerKbd {
    fn backlights(&mut self) -> Result<Vec<BacklightPath>, KbdError> {
        Err(KbdError::Failed)
    }

    fn max_brightness(&mut self, p: &BacklightPath) -> Result<i32, KbdError> {
        let _ = p;
        Err(KbdError::Failed)
    }

    fn brightness(&mut self, p: &BacklightPath) -> Result<i32, KbdError> {
        let _ = p;
        Err(KbdError::Failed)
    }

    fn set_brightness(&mut self, p: &BacklightPath, level: i32) -> Result<(), KbdError> {
        let _ = (p, level);
        Err(KbdError::Failed)
    }
}
