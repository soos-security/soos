//! Steps of the wizard, in the phase order of `scripts/setup.sh`.

/// One step shown in the step list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Build and runtime packages.
    Packages,
    /// Verified Rust toolchain.
    Toolchain,
    /// Release build as the normal user.
    Build,
    /// System install: daemon, master key, models with checksums, units.
    System,
    /// Socket access for the user.
    Access,
    /// Presence auto-unlock state.
    Presence,
    /// Lock-screen widget and adapters.
    LockScreen,
    /// Daemon health and camera check.
    DaemonCheck,
    /// Face enrollment.
    Enrollment,
    /// Phone companion.
    Companion,
    /// PAM stack report.
    PamStatus,
}

impl Step {
    /// Every step, in order.
    pub const ALL: [Step; 11] = [
        Step::Packages,
        Step::Toolchain,
        Step::Build,
        Step::System,
        Step::Access,
        Step::Presence,
        Step::LockScreen,
        Step::DaemonCheck,
        Step::Enrollment,
        Step::Companion,
        Step::PamStatus,
    ];

    /// Short title of the step list.
    pub fn title(self) -> &'static str {
        match self {
            Step::Packages => "Packages",
            Step::Toolchain => "Rust toolchain",
            Step::Build => "Build",
            Step::System => "System install",
            Step::Access => "Socket access",
            Step::Presence => "Presence auto-unlock",
            Step::LockScreen => "Lock screen",
            Step::DaemonCheck => "Daemon check",
            Step::Enrollment => "Face enrollment",
            Step::Companion => "Phone companion",
            Step::PamStatus => "PAM status",
        }
    }

    /// One English sentence shown with the current step.
    pub fn explanation(self) -> &'static str {
        match self {
            Step::Packages => "Installs the missing build and runtime packages of your distribution.",
            Step::Toolchain => "Checks for a Rust toolchain and installs a verified one when it is missing.",
            Step::Build => "Builds soos from this checkout as your normal user, never as root.",
            Step::System => {
                "Installs the daemon, the master key and the checksum-verified models, then starts the service."
            }
            Step::Access => "Gives your account access to the daemon socket.",
            Step::Presence => "Records whether presence auto-unlock is on or off.",
            Step::LockScreen => "Turns the lock-screen face-scan widget on or off and enables its adapter.",
            Step::DaemonCheck => "Checks that the daemon answers and that the camera works.",
            Step::Enrollment => "Records your face template from a local seat; a failed capture can be retried.",
            Step::Companion => {
                "Writes the companion configuration, starts the companion and prints the passkey enrollment code."
            }
            Step::PamStatus => {
                "Reports whether the PAM stack already calls the face module; password login is never changed."
            }
        }
    }

    /// True when the step may be skipped after a failure; the core install steps never are.
    pub fn skippable(self) -> bool {
        matches!(
            self,
            Step::Packages
                | Step::Presence
                | Step::LockScreen
                | Step::Enrollment
                | Step::Companion
                | Step::PamStatus
        )
    }
}
