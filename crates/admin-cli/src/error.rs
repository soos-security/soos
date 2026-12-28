//! Typed errors for `soos-admin-cli`.

use thiserror::Error;

/// Diagnostic CLI error variants.
#[derive(Debug, Error)]
pub enum AdminCliError {
    /// Socket connection failure.
    #[error("failed to connect to daemon socket at {path}: {source}")]
    SocketConnect {
        path: String,
        #[source]
        source: std::io::Error,
    },

    /// Socket I/O failure.
    #[error("socket I/O error: {0}")]
    SocketIo(#[from] std::io::Error),

    /// Protocol codec error.
    #[error("protocol codec error: {0}")]
    Codec(#[from] soos_protocol::codec::CodecError),

    /// Cryptographic random number generator error.
    #[error("random generator failure: {0}")]
    Random(getrandom::Error),

    /// Communication deadline expired.
    #[error("daemon communication timed out")]
    Timeout,

    /// Unexpected response payload or format.
    #[error("unexpected daemon response: {0}")]
    UnexpectedResponse(String),

    /// Systemd unit query failure.
    #[error("systemd query error: {0}")]
    Systemd(String),

    /// Journal log retrieval error.
    #[error("failed to retrieve logs: {0}")]
    Logs(String),

    /// Invalid username format.
    #[error("invalid username '{0}': must follow POSIX naming rules and not exceed 32 characters")]
    InvalidUsername(String),

    /// User does not exist on the system.
    #[error("user '{0}' does not exist on this system")]
    UserNotFound(String),

    /// Execution failure for administrative user provisioning command.
    #[error("failed to execute user provisioning command: {0}")]
    CommandFailed(String),

    /// GDM configuration error.
    #[error("GDM configuration error: {0}")]
    GdmConfig(String),

    /// `camera ir-emitter probe|configure` refusal or failure (GitHub #378).
    #[error("camera ir-emitter: {0}")]
    IrEmitter(String),

    /// Network lock install or uninstall refusal (GitHub #365).
    #[error("network lock: {0}")]
    NetworkLock(String),

    /// `lost-mode arm|clear` refusal or failure (security review 2026-11-10, PPHY-02 /
    /// GitHub #570).
    #[error("lost mode: {0}")]
    LostMode(String),

    /// `face|presence enable|disable` refusal or failure (GitHub #758).
    #[error("feature switch: {0}")]
    FeatureSwitch(String),

    /// `absence-lock on|off` refusal or failure (GitHub #811); names keys, never a raw value.
    #[error("absence lock: {0}")]
    AbsenceLock(String),

    /// `sonar on|off` refusal or failure (GitHub #819 PR 4); names keys, never a raw value.
    #[error("sonar: {0}")]
    Sonar(String),

    /// `key-unlock <mode>` refusal or failure (GitHub #817 PR 5); names keys, never a raw value.
    #[error("key unlock: {0}")]
    KeyUnlock(String),

    /// A file of `settings apply` (GitHub #920.6), in words that name the file only.
    #[error("{0}")]
    SettingsFile(String),

    /// `settings apply` saved nothing (GitHub #920.6); the line on standard output says why.
    #[error("the settings were not saved")]
    Settings,

    /// `soos-admin key` failure (GitHub #817); carries no credential material.
    #[error("key: {0}")]
    Key(#[from] crate::hwkey::KeyCommandError),
}

impl From<getrandom::Error> for AdminCliError {
    fn from(err: getrandom::Error) -> Self {
        Self::Random(err)
    }
}
