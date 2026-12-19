//! Why a presence tick ended without a scan (moved from the daemon's presence worker,
//! GitHub #671 PR 10; the worker re-exports it as `soos_daemon::presence::worker::SkipReason`).

/// Why a tick ended without a scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    /// `/etc/soos/disabled` or `/etc/soos/presence.disable` (or a stat error).
    KillSwitch,
    /// logind could not be queried.
    LogindUnavailable,
    /// Too many logind sessions.
    TooManySessions,
    /// Too many locked sessions to track.
    TrackerOverflow,
    /// No bound, locked session.
    NoLockedSession,
    /// The lock grace has not elapsed.
    InGrace,
    /// The last scan is more recent than the scan interval (or the session is waiting for
    /// an unlock confirmation, or its locker ignored an unlock).
    NotDue,
    /// The session owner has no template, or the store holds none at all and logind is
    /// not polled (GitHub #325).
    NotEnrolled,
    /// The template belongs to another embedding model.
    ForeignTemplate,
    /// The template could not be read.
    TemplateStoreError,
    /// No candidate is left.
    NoCandidate,
    /// More than one candidate (D5).
    AmbiguousCandidates,
    /// logind reports the lid closed.
    LidClosed,
    /// Every connected display is DPMS-off.
    DisplayOff,
    /// A PAM request holds the inference priority.
    InteractiveDemand,
    /// The shared rate limit keeps its reserve for PAM.
    RateLimited,
    /// The monotonic clock failed.
    ClockUnavailable,
    /// Inside the logind reconnect backoff window.
    Backoff,
    /// The account guard refused the owner (or could not determine its state).
    AccountRefused,
    /// The daemon is stopping: no new attempt is started.
    ShuttingDown,
    /// Face authentication is suspended for the owner after a camera change (GitHub #491).
    CameraTrustSuspended,
    /// The owner is in the escalating presentation-attack back-off cool-down
    /// (GitHub #507, #515).
    FaceBackoff,
    /// The owner has not opted in to presence auto-unlock: the per-user marker
    /// `<uid>.presence-off` exists next to the template, or cannot be read (fail closed;
    /// GitHub #516).
    PresenceNotEnabled,
    /// Presence stopped scanning this lock period after too many presentation-attack vetoes:
    /// the password is required until the session is next locked (GitHub #515).
    PeriodVetoCap,
    /// The proximity gate refused: the owner's paired phone is not near (GitHub #683,
    /// `[proximity] gate`), checked before the lid, the attempt and any camera wake.
    ProximityGate,
    /// The security key mode requires the key (`key_only`, `key_and_face`): presence, which
    /// verifies the face only, never unlocks (GitHub #817, review of PR #864), checked before the
    /// template read, the attempt and any camera wake.
    KeyModeRequiresKey,
    /// Absence watch (GitHub #819 PR 3): a fresh sonar `Present` and a camera match of the
    /// owner within `[presence] sonar_max_unconfirmed_s` let the camera stay off this tick;
    /// nothing is recorded in the absence watch.
    SonarCameraOff,
}

impl SkipReason {
    /// Stable, value-free code for logs (snake case of the variant).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::KillSwitch => "kill_switch",
            Self::LogindUnavailable => "logind_unavailable",
            Self::TooManySessions => "too_many_sessions",
            Self::TrackerOverflow => "tracker_overflow",
            Self::NoLockedSession => "no_locked_session",
            Self::InGrace => "in_grace",
            Self::NotDue => "not_due",
            Self::NotEnrolled => "not_enrolled",
            Self::ForeignTemplate => "foreign_template",
            Self::TemplateStoreError => "template_store_error",
            Self::NoCandidate => "no_candidate",
            Self::AmbiguousCandidates => "ambiguous_candidates",
            Self::LidClosed => "lid_closed",
            Self::DisplayOff => "display_off",
            Self::InteractiveDemand => "interactive_demand",
            Self::RateLimited => "rate_limited",
            Self::ClockUnavailable => "clock_unavailable",
            Self::Backoff => "backoff",
            Self::AccountRefused => "account_refused",
            Self::ShuttingDown => "shutting_down",
            Self::CameraTrustSuspended => "camera_trust_suspended",
            Self::FaceBackoff => "face_backoff",
            Self::PresenceNotEnabled => "presence_not_enabled",
            Self::PeriodVetoCap => "period_veto_cap",
            Self::ProximityGate => "proximity_gate",
            Self::KeyModeRequiresKey => "key_mode_requires_key",
            Self::SonarCameraOff => "sonar_camera_off",
        }
    }
}
