//! Lock-screen view of one poll and its presentation policy.

use soos_protocol::{LockStateResponse, LockWidgetState};

/// What one poll learned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViewState {
    /// The daemon could not be asked or refused to answer (transport error, refusal, old daemon).
    Unavailable,
    /// No scan in progress and nothing to report.
    Idle,
    /// A face scan of the user is in progress.
    Scanning,
    /// The last scan ended without verifying the face, whatever the reason.
    NotRecognized,
    /// A presence scan waits for the double-blink intent gesture (GitHub #680).
    AwaitingIntent,
}

/// One poll result: the state, the daemon's per-UID transition counter (`0` when unavailable) and
/// the device-wide remote view flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LockView {
    /// Polled state.
    pub state: ViewState,
    /// Daemon transition counter; a lower value starts a new epoch.
    pub sequence: u64,
    /// A `soos-remote` live camera view is being served (GitHub #763); always `false` when
    /// unavailable. Shown next to the scan state, never instead of it.
    pub remote_view: bool,
}

/// The only states a locked screen may show (owner decision Q2 of 2026-10-13 on #352).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Presented {
    /// Nothing to show (also every transport error).
    Idle,
    /// A scan is running.
    Scanning,
    /// The last scan failed (every reason collapsed).
    NotRecognized,
    /// A presence scan waits for the double-blink intent gesture: "Blink twice to unlock"
    /// (GitHub #680, shown from the scan start, never a success).
    AwaitingIntent,
}

impl LockView {
    /// The view of every failed poll.
    pub const UNAVAILABLE: Self = Self {
        state: ViewState::Unavailable,
        sequence: 0,
        remote_view: false,
    };

    /// Maps a decoded daemon answer; a response of another protocol version is unavailable.
    #[must_use]
    pub fn from_response(response: &LockStateResponse) -> Self {
        if !response.is_current() {
            return Self::UNAVAILABLE;
        }
        let state = match response.state {
            LockWidgetState::Idle => ViewState::Idle,
            LockWidgetState::Scanning => ViewState::Scanning,
            LockWidgetState::NotRecognized => ViewState::NotRecognized,
            LockWidgetState::AwaitingIntent => ViewState::AwaitingIntent,
        };
        Self {
            state,
            sequence: response.sequence,
            remote_view: response.remote_view,
        }
    }

    /// The state shown at the locked screen: unavailable renders as idle.
    #[must_use]
    pub fn presented(&self) -> Presented {
        match self.state {
            ViewState::Unavailable | ViewState::Idle => Presented::Idle,
            ViewState::Scanning => Presented::Scanning,
            ViewState::NotRecognized => Presented::NotRecognized,
            ViewState::AwaitingIntent => Presented::AwaitingIntent,
        }
    }

    /// Whether the daemon answered (only `false` for [`ViewState::Unavailable`]).
    #[must_use]
    pub fn available(&self) -> bool {
        self.state != ViewState::Unavailable
    }
}
