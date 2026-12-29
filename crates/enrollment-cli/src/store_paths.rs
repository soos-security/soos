//! Where the stores and their keys are, for every `soos-enroll` subcommand (GitHub #949): a
//! path option, else `daemon.toml` as `soos-daemon` reads it, else the built-in default.

use std::path::{Path, PathBuf};

use soos_biometric_store::DEFAULT_BIOMETRICS_DIR;
use soos_camera_v4l::daemon_config::{
    parse_daemon_store_paths, read_daemon_config_text, DaemonConfigError, DaemonStorePaths,
    DEFAULT_DAEMON_CONFIG_PATH,
};
use soos_evidence_store::DEFAULT_EVIDENCE_DIR;

use crate::args::{validate_fhs_path, Cli};
use crate::error::EnrollmentCliError;
use crate::service::DEFAULT_KEY_PATH;

/// The store paths of one read of the daemon configuration, or why it cannot be used.
///
/// A missing file gives the built-in defaults, as for `soos-daemon`. An unusable one is an
/// error for each path that no option gives, never the default path: the command would work on
/// another store than the daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorePathConfig(Result<DaemonStorePaths, String>);

impl StorePathConfig {
    /// The paths of `/etc/soos/daemon.toml`.
    #[must_use]
    pub fn system() -> Self {
        Self::read(Path::new(DEFAULT_DAEMON_CONFIG_PATH))
    }

    /// The paths of the daemon configuration at `config_path`.
    #[must_use]
    pub fn read(config_path: &Path) -> Self {
        Self::from_read(config_path, &read_daemon_config_text(config_path))
    }

    /// The paths of a daemon configuration that was already read.
    #[must_use]
    pub fn from_read(config_path: &Path, read: &Result<String, DaemonConfigError>) -> Self {
        let parsed = match read {
            Ok(text) => parse_daemon_store_paths(text).map_err(|e| e.to_string()),
            Err(DaemonConfigError::NotFound) => Ok(DaemonStorePaths::default()),
            Err(e) => Err(e.to_string()),
        };
        Self(
            parsed.map_err(|e| format!("soos-daemon configuration {}: {e}", config_path.display())),
        )
    }

    /// Master key file and template directory: `--key-file` and `--biometrics-dir` win.
    ///
    /// # Errors
    ///
    /// [`EnrollmentCliError::InvalidDaemonStorePaths`] when the configuration cannot be used
    /// and an option is missing; [`EnrollmentCliError::InvalidPath`] for a path outside the
    /// allowed prefixes.
    pub fn template_store(&self, cli: &Cli) -> Result<(PathBuf, PathBuf), EnrollmentCliError> {
        Ok((
            self.master_key(cli)?,
            self.pick(cli.biometrics_dir.as_ref(), DEFAULT_BIOMETRICS_DIR, |c| {
                &c.biometrics_dir
            })?,
        ))
    }

    /// Master key file: `--key-file` wins.
    ///
    /// # Errors
    ///
    /// As [`StorePathConfig::template_store`].
    pub fn master_key(&self, cli: &Cli) -> Result<PathBuf, EnrollmentCliError> {
        self.pick(cli.key_file.as_ref(), DEFAULT_KEY_PATH, |c| {
            &c.master_key_path
        })
    }

    /// Evidence base directory: the option of the subcommand wins.
    ///
    /// # Errors
    ///
    /// As [`StorePathConfig::template_store`].
    pub fn evidence_dir(&self, option: Option<&PathBuf>) -> Result<PathBuf, EnrollmentCliError> {
        self.pick(option, DEFAULT_EVIDENCE_DIR, |c| &c.evidence_dir)
    }

    /// Evidence key file: the option of the subcommand wins.
    ///
    /// # Errors
    ///
    /// As [`StorePathConfig::template_store`].
    pub fn evidence_key(&self, option: Option<&PathBuf>) -> Result<PathBuf, EnrollmentCliError> {
        self.pick(option, soos_evidence_store::DEFAULT_KEY_PATH, |c| {
            &c.evidence_key_path
        })
    }

    fn pick(
        &self,
        option: Option<&PathBuf>,
        default: &str,
        configured: fn(&DaemonStorePaths) -> &Option<PathBuf>,
    ) -> Result<PathBuf, EnrollmentCliError> {
        if let Some(path) = option {
            return validate_fhs_path(path);
        }
        let config = self
            .0
            .as_ref()
            .map_err(|e| EnrollmentCliError::InvalidDaemonStorePaths(e.clone()))?;
        validate_fhs_path(configured(config).as_deref().unwrap_or(Path::new(default)))
    }
}
