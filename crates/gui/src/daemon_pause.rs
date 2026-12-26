//! Lifetime of a daemon pause made from `soos-gui` (GitHub #550, security review finding GUI-05).
//!
//! The header switch pauses `soos-daemon` with `pkexec systemctl stop`, which lasts until the
//! next boot or a manual start. Without a guard, closing the window left face unlock, presence
//! auto-unlock, failed-password evidence and the remote camera view off with no warning.
//!
//! [`DaemonPauseGuard`] is a pure state machine owned by the UI thread. It remembers a pause made
//! by this session (from the submission of `PauseDaemon` until `DaemonPaused(Err)` or a
//! successful `DaemonResumed`). When the window is asked to close while that pause still holds
//! and the daemon is not seen running, the close is cancelled and the owner chooses between
//! resuming the daemon and closing ([`CloseChoice::ResumeAndClose`], which submits exactly
//! [`PrivilegedAction::ResumeDaemon`] and closes only once it succeeded), closing with the
//! daemon left paused, or keeping the window open. A close without a pause by this session is
//! never delayed.

#![forbid(unsafe_code)]

use crate::daemon_control::DaemonState;
use crate::privileged::{PrivilegedAction, PrivilegedOutcome};

/// What the window does with a close request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseStep {
    /// Let the window close.
    Close,
    /// Cancel the close and show the resume question.
    Ask,
}

/// The owner's answer to the resume question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseChoice {
    /// Resume `soos-daemon`, then close once it is running.
    ResumeAndClose,
    /// Close and leave `soos-daemon` paused until the next boot or a manual start.
    KeepPausedAndClose,
    /// Keep the window open.
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// No close in progress.
    Idle,
    /// The resume question is shown.
    Asking,
    /// `ResumeDaemon` was submitted on the owner's request; waiting for its outcome.
    Resuming,
    /// The window may close; `close_sent` says whether the close command was issued.
    Closing { close_sent: bool },
}

/// Remembers a daemon pause made by this session and holds the window close while it lasts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonPauseGuard {
    paused_by_session: bool,
    /// A `PauseDaemon` of this session is submitted and has no outcome yet (for example while
    /// the Polkit dialog is open): the daemon may still be seen running.
    pause_pending: bool,
    /// The monitor reported the daemon not running at least once since the last
    /// `DaemonPaused(Ok)`. Until then an `Active` state is the stale pre-pause probe and never
    /// releases the close.
    stopped_seen_since_pause: bool,
    phase: Phase,
    error: Option<String>,
}

impl Default for DaemonPauseGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl DaemonPauseGuard {
    /// A guard for a session that has not paused the daemon.
    pub const fn new() -> Self {
        Self {
            paused_by_session: false,
            pause_pending: false,
            stopped_seen_since_pause: false,
            phase: Phase::Idle,
            error: None,
        }
    }

    /// Whether this session paused the daemon (or has a pause awaiting authorization) and has
    /// not resumed it since.
    pub fn paused_by_session(&self) -> bool {
        self.paused_by_session
    }

    /// Whether the resume question is shown.
    pub fn is_asking(&self) -> bool {
        self.phase == Phase::Asking
    }

    /// Whether the resume requested from the question is waiting for its outcome.
    pub fn is_resuming(&self) -> bool {
        self.phase == Phase::Resuming
    }

    /// The error of the last resume that failed while the question was there, shown with it.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Records a privileged action accepted by the task runner. A pause counts from its
    /// submission: it may still succeed after the window was asked to close.
    pub fn note_submitted(&mut self, action: &PrivilegedAction) {
        if matches!(action, PrivilegedAction::PauseDaemon) {
            self.paused_by_session = true;
            self.pause_pending = true;
        }
    }

    /// Records the daemon state published by the monitor (fed every frame). A state other than
    /// `Active` seen after `DaemonPaused(Ok)` lets a later `Active` mean "started again".
    pub fn observe_daemon(&mut self, daemon: DaemonState) {
        if self.paused_by_session && !self.pause_pending && daemon != DaemonState::Active {
            self.stopped_seen_since_pause = true;
        }
    }

    /// Records the outcome of a privileged action.
    pub fn record(&mut self, outcome: &PrivilegedOutcome) {
        match outcome {
            PrivilegedOutcome::DaemonPaused(Ok(())) => {
                self.paused_by_session = true;
                self.pause_pending = false;
                self.stopped_seen_since_pause = false;
            }
            PrivilegedOutcome::DaemonPaused(Err(_)) => {
                self.paused_by_session = false;
                self.pause_pending = false;
            }
            PrivilegedOutcome::DaemonResumed(Ok(())) => {
                self.paused_by_session = false;
                if self.phase == Phase::Resuming {
                    self.error = None;
                    self.phase = Phase::Closing { close_sent: false };
                }
            }
            // Also a resume that was asked for before the question.
            PrivilegedOutcome::DaemonResumed(Err(e))
                if matches!(self.phase, Phase::Resuming | Phase::Asking) =>
            {
                self.error = Some(e.clone());
                self.phase = Phase::Asking;
            }
            _ => {}
        }
        // A pause that failed, or a resume that succeeded, while the question is shown leaves
        // nothing to resume: the close the owner asked for goes ahead.
        if self.phase == Phase::Asking && !self.pause_pending && !self.paused_by_session {
            self.error = None;
            self.phase = Phase::Closing { close_sent: false };
        }
    }

    /// Decides a window close request, given the daemon state published by the monitor. The
    /// close is held while this session's pause is pending, or while it holds and the daemon is
    /// not seen running again since the monitor reported it stopped after the pause (a daemon
    /// started again elsewhere has nothing left to resume).
    pub fn close_requested(&mut self, daemon: DaemonState) -> CloseStep {
        match self.phase {
            Phase::Closing { .. } => CloseStep::Close,
            Phase::Asking | Phase::Resuming => CloseStep::Ask,
            Phase::Idle => {
                self.observe_daemon(daemon);
                let started_again = daemon == DaemonState::Active && self.stopped_seen_since_pause;
                if self.pause_pending || (self.paused_by_session && !started_again) {
                    self.error = None;
                    self.phase = Phase::Asking;
                    CloseStep::Ask
                } else {
                    CloseStep::Close
                }
            }
        }
    }

    /// Applies the owner's answer. Returns the action to submit (only `ResumeDaemon`, for
    /// [`CloseChoice::ResumeAndClose`]); ignored unless the question is shown.
    pub fn choose(&mut self, choice: CloseChoice) -> Option<PrivilegedAction> {
        if self.phase != Phase::Asking {
            return None;
        }
        match choice {
            CloseChoice::ResumeAndClose => {
                self.error = None;
                self.phase = Phase::Resuming;
                Some(PrivilegedAction::ResumeDaemon)
            }
            CloseChoice::KeepPausedAndClose => {
                self.error = None;
                self.phase = Phase::Closing { close_sent: false };
                None
            }
            CloseChoice::Cancel => {
                self.error = None;
                self.phase = Phase::Idle;
                None
            }
        }
    }

    /// The `ResumeDaemon` returned by [`DaemonPauseGuard::choose`] could not be submitted: the
    /// question is shown again with `error`.
    pub fn submit_failed(&mut self, error: String) {
        if self.phase == Phase::Resuming {
            self.error = Some(error);
            self.phase = Phase::Asking;
        }
    }

    /// Returns `true` exactly once when the window should now be closed.
    pub fn take_close(&mut self) -> bool {
        if self.phase == (Phase::Closing { close_sent: false }) {
            self.phase = Phase::Closing { close_sent: true };
            true
        } else {
            false
        }
    }
}
