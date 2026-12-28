//! Privileged (Polkit `pkexec`) operations executed off the UI thread (review finding CAM-06).
//!
//! `pkexec` blocks until the user answers the Polkit dialog. Running it from a click handler
//! froze the whole window, so every privileged command now goes through [`TaskRunner`]: the UI
//! submits a [`PrivilegedAction`], a worker thread runs it through a [`PrivilegedExecutor`], and
//! the [`PrivilegedOutcome`] comes back over a channel drained by [`TaskRunner::poll`] each frame.
//! At most one privileged action runs at a time so the user never faces stacked dialogs.

#![forbid(unsafe_code)]

use std::fmt;
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use soos_enrollment_cli::service::EnrolledUserSummary;
use zeroize::Zeroizing;

/// Upper bound on the `soos-enroll list --format json` output accepted from the helper.
pub const MAX_PROFILE_LIST_BYTES: usize = 1024 * 1024;

/// Absolute path of `pkexec` (polkit installs it there on every supported distribution).
/// Programs are never resolved through the caller's `PATH` (GitHub #314, CAM-NEW-7).
pub const PKEXEC_PROGRAM: &str = "/usr/bin/pkexec";

/// Absolute path of `systemctl` (`/usr/bin` on every supported merged-`/usr` distribution).
pub const SYSTEMCTL_PROGRAM: &str = "/usr/bin/systemctl";

/// Absolute path of `soos-enroll` as installed by `scripts/install.sh`, the Debian, Arch and
/// RPM packages (`/usr/bin/soos-enroll`). This is the default, used when the build-time
/// `SOOS_BINDIR` is unset or `/usr/bin` (every package builder sets `/usr/bin`).
#[cfg(not(soos_custom_bindir))]
pub const SOOS_ENROLL_PROGRAM: &str = "/usr/bin/soos-enroll";

/// Absolute path of `soos-enroll` under a non-default install prefix: `scripts/install.sh
/// --build --prefix <P>` exports `SOOS_BINDIR=<P>/bin`, which `build.rs` validated (normalized
/// absolute directory of `[A-Za-z0-9._+-]` components, otherwise the build fails) before it
/// enabled this `cfg` (GitHub #318).
#[cfg(soos_custom_bindir)]
pub const SOOS_ENROLL_PROGRAM: &str = concat!(env!("SOOS_BINDIR"), "/soos-enroll");

/// Absolute path of `soos-admin` as installed by `scripts/install.sh` and the packages; follows
/// the build-time `SOOS_BINDIR` exactly like [`SOOS_ENROLL_PROGRAM`] (GitHub #318, #379).
#[cfg(not(soos_custom_bindir))]
pub const SOOS_ADMIN_PROGRAM: &str = "/usr/bin/soos-admin";

/// Absolute path of `soos-admin` under a non-default install prefix (validated by `build.rs`).
#[cfg(soos_custom_bindir)]
pub const SOOS_ADMIN_PROGRAM: &str = concat!(env!("SOOS_BINDIR"), "/soos-admin");

/// A privileged operation requested by the UI.
pub enum PrivilegedAction {
    /// `pkexec systemctl stop soos-daemon.service`.
    PauseDaemon,
    /// `pkexec systemctl start soos-daemon.service`.
    ResumeDaemon,
    /// `pkexec soos-enroll list --format json`.
    ListProfiles,
    /// Imports a fused embedding into the root-owned system store via `soos-enroll import`.
    ImportTemplate {
        /// Target user ID.
        uid: u32,
        /// Fused embedding (zeroized on drop, never printed).
        embedding: Zeroizing<Vec<f32>>,
    },
    /// `pkexec soos-enroll delete --uid <uid> --yes`.
    DeleteTemplate {
        /// Target user ID.
        uid: u32,
    },
}

impl fmt::Debug for PrivilegedAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PauseDaemon => f.write_str("PauseDaemon"),
            Self::ResumeDaemon => f.write_str("ResumeDaemon"),
            Self::ListProfiles => f.write_str("ListProfiles"),
            Self::ImportTemplate { uid, embedding } => f
                .debug_struct("ImportTemplate")
                .field("uid", uid)
                .field("embedding_dim", &embedding.len())
                .finish_non_exhaustive(),
            Self::DeleteTemplate { uid } => {
                f.debug_struct("DeleteTemplate").field("uid", uid).finish()
            }
        }
    }
}

/// Result of a [`PrivilegedAction`], delivered back to the UI thread.
#[derive(Debug)]
pub enum PrivilegedOutcome {
    /// Result of [`PrivilegedAction::PauseDaemon`].
    DaemonPaused(Result<(), String>),
    /// Result of [`PrivilegedAction::ResumeDaemon`].
    DaemonResumed(Result<(), String>),
    /// Result of [`PrivilegedAction::ListProfiles`].
    ProfilesListed(Result<Vec<EnrolledUserSummary>, String>),
    /// Result of [`PrivilegedAction::ImportTemplate`].
    TemplateImported {
        /// Target user ID.
        uid: u32,
        /// Import result.
        result: Result<(), String>,
    },
    /// Result of [`PrivilegedAction::DeleteTemplate`].
    TemplateDeleted {
        /// Target user ID.
        uid: u32,
        /// Deletion result.
        result: Result<(), String>,
    },
}

/// What an action answers when its worker ends without an outcome.
fn lost(action: &PrivilegedAction) -> PrivilegedOutcome {
    let cause = Err(
        "The operation stopped without an answer. Look at its result before you try again"
            .to_owned(),
    );
    match action {
        PrivilegedAction::PauseDaemon => PrivilegedOutcome::DaemonPaused(cause),
        PrivilegedAction::ResumeDaemon => PrivilegedOutcome::DaemonResumed(cause),
        PrivilegedAction::ListProfiles => {
            PrivilegedOutcome::ProfilesListed(cause.map(|()| Vec::new()))
        }
        PrivilegedAction::ImportTemplate { uid, .. } => PrivilegedOutcome::TemplateImported {
            uid: *uid,
            result: cause,
        },
        PrivilegedAction::DeleteTemplate { uid } => PrivilegedOutcome::TemplateDeleted {
            uid: *uid,
            result: cause,
        },
    }
}

/// Executes privileged actions. May block for as long as the Polkit dialog is open.
pub trait PrivilegedExecutor: Send + Sync {
    /// Runs `action` to completion and reports its outcome.
    fn execute(&self, action: PrivilegedAction) -> PrivilegedOutcome;
}

/// Production executor invoking `pkexec` with fixed argument vectors (no shell).
#[derive(Debug, Default, Clone, Copy)]
pub struct PkexecExecutor;

/// `pkexec` ended with 126: the person closed the question.
pub const PASSWORD_NOT_GIVEN: &str = "The administrator password was not given";
/// `pkexec` ended with 127: not allowed, or not able to ask. It does not say which.
pub const NOT_ALLOWED: &str = "The system did not allow it";

/// `pkexec` ended with 127 because no window of the session can ask for the password.
pub const NO_PASSWORD_WINDOW: &str =
    "The window that asks for the administrator password is not available in this session";

/// What `pkexec` writes in that case (its messages are not translated).
const NO_AGENT_MESSAGE: &str = "No authentication agent found";
/// The part of the standard error of `pkexec` that is looked at.
const COMPLAINT_BYTES: u64 = 512;

/// `pkexec`, which asks in a window of the session or not at all. Without the option it falls back to
/// a question in the terminal that the app was started from (GitHub #1047).
#[must_use]
pub fn pkexec_command() -> Command {
    let mut command = Command::new(PKEXEC_PROGRAM);
    command.arg("--disable-internal-agent");
    command
}

/// The standard error of a started `pkexec`, read beside it so that the program never waits for a
/// reader. Only the start is kept, and it is never shown or logged.
pub(crate) struct Complaint(Option<JoinHandle<bool>>);

impl Complaint {
    /// `child` was started with a piped standard error.
    pub(crate) fn listen(child: &mut Child) -> Self {
        Self(child.stderr.take().and_then(|mut err| {
            thread::Builder::new()
                .name("soos-gui-pkexec-stderr".to_string())
                .spawn(move || {
                    let mut start = Vec::new();
                    let _ = err.by_ref().take(COMPLAINT_BYTES).read_to_end(&mut start);
                    let _ = std::io::copy(&mut err, &mut std::io::sink());
                    String::from_utf8_lossy(&start).contains(NO_AGENT_MESSAGE)
                })
                .ok()
        }))
    }

    /// [`refusal`], with the case of the missing window told apart.
    pub(crate) fn refusal(self, code: Option<i32>) -> Option<&'static str> {
        // Only 127 waits for the reader: `pkexec` then ran nothing that could keep the pipe open.
        let no_window = code == Some(127) && self.0.is_some_and(|t| t.join().unwrap_or(false));
        if no_window {
            Some(NO_PASSWORD_WINDOW)
        } else {
            refusal(code)
        }
    }
}

/// Why `pkexec` ran nothing; `None` when it ran the program.
#[must_use]
pub fn refusal(code: Option<i32>) -> Option<&'static str> {
    match code {
        Some(126) => Some(PASSWORD_NOT_GIVEN),
        Some(127) => Some(NOT_ALLOWED),
        _ => None,
    }
}

fn pkexec_status(args: &[&str], what: &str) -> Result<(), String> {
    let mut child = pkexec_command()
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to invoke pkexec: {e}"))?;
    let complaint = Complaint::listen(&mut child);
    let status = child
        .wait()
        .map_err(|e| format!("Failed to wait for pkexec: {e}"))?;
    if status.success() {
        Ok(())
    } else if let Some(cause) = complaint.refusal(status.code()) {
        Err(cause.to_string())
    } else {
        Err(format!(
            "Failed to {what} (authorization denied or error, exit code {:?})",
            status.code()
        ))
    }
}

/// Error returned by [`read_bounded`].
#[derive(Debug, thiserror::Error)]
pub enum BoundedReadError {
    /// The source produced more than the allowed number of bytes.
    #[error("output exceeds {limit} bytes")]
    Oversized {
        /// Maximum accepted size in bytes.
        limit: usize,
    },
    /// Reading the source failed.
    #[error("failed to read output: {0}")]
    Io(#[from] std::io::Error),
}

/// Reads `reader` to its end, consuming at most `limit + 1` bytes.
///
/// The bound is enforced while reading (the source is wrapped in [`Read::take`]), so an
/// oversized or never-ending output cannot grow the buffer beyond `limit + 1` bytes.
///
/// # Errors
///
/// [`BoundedReadError::Oversized`] when more than `limit` bytes are available;
/// [`BoundedReadError::Io`] when reading fails.
pub fn read_bounded<R: Read>(reader: R, limit: usize) -> Result<Vec<u8>, BoundedReadError> {
    let mut buf = Vec::new();
    let cap = u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(1);
    reader.take(cap).read_to_end(&mut buf)?;
    if buf.len() > limit {
        return Err(BoundedReadError::Oversized { limit });
    }
    Ok(buf)
}

fn list_profiles() -> Result<Vec<EnrolledUserSummary>, String> {
    let mut child = pkexec_command()
        .args([SOOS_ENROLL_PROGRAM, "list", "--format", "json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to invoke pkexec: {e}"))?;
    let complaint = Complaint::listen(&mut child);
    // The bound is enforced while reading (candid review finding 7): the helper's stdout is
    // never buffered beyond `MAX_PROFILE_LIST_BYTES + 1` bytes.
    let read = match child.stdout.take() {
        Some(stdout) => read_bounded(stdout, MAX_PROFILE_LIST_BYTES),
        None => Err(BoundedReadError::Io(std::io::Error::other(
            "helper stdout was not captured",
        ))),
    };
    if read.is_err() {
        // Do not wait for a helper that may still be writing into a pipe nobody reads.
        let _ = child.kill();
    }
    let status = child
        .wait()
        .map_err(|e| format!("Failed to wait for pkexec: {e}"))?;
    let stdout = match read {
        Ok(bytes) => bytes,
        Err(BoundedReadError::Oversized { .. }) => {
            return Err("soos-enroll returned an oversized profile list".to_string());
        }
        Err(BoundedReadError::Io(e)) => {
            return Err(format!("Failed to read the soos-enroll profile list: {e}"));
        }
    };
    if let Some(cause) = complaint.refusal(status.code()) {
        return Err(cause.to_string());
    }
    if !status.success() {
        return Err("Loading profiles via Polkit was denied or failed".to_string());
    }
    serde_json::from_slice(&stdout)
        .map_err(|_| "soos-enroll returned a malformed profile list".to_string())
}

/// Argument vector of the import helper: `/usr/bin/soos-enroll import --uid <uid> --file -`
/// (absolute path, so pkexec never resolves the program through the caller's `PATH`).
///
/// `--file -` makes `soos-enroll` read the embedding from its standard input, so the
/// plaintext template never touches the filesystem (GitHub #156).
pub fn import_helper_args(uid: u32) -> Vec<String> {
    vec![
        SOOS_ENROLL_PROGRAM.to_string(),
        "import".to_string(),
        "--uid".to_string(),
        uid.to_string(),
        "--file".to_string(),
        "-".to_string(),
        // Explicit consent to replace an existing template: `import` refuses to overwrite
        // without `--yes` (GitHub #237), and GUI re-enrollment is a deliberate replacement.
        "--yes".to_string(),
    ]
}

/// Serializes `embedding` as a JSON float array into a zeroizing buffer reserved once at
/// the exact encoded size (measured by a counting pass that stores nothing), so the buffer
/// never reallocates and no freed intermediate copy of the embedding is left unzeroized.
///
/// # Errors
///
/// A user-facing message when serialization or the allocation fails (never the values).
pub fn embedding_json(embedding: &[f32]) -> Result<Zeroizing<Vec<u8>>, String> {
    let mut counter = ByteCounter(0);
    serde_json::to_writer(&mut counter, embedding)
        .map_err(|e| format!("Failed to serialize embedding: {e}"))?;
    let mut json = Zeroizing::new(Vec::new());
    json.try_reserve_exact(counter.0)
        .map_err(|e| format!("Failed to allocate the embedding buffer: {e}"))?;
    serde_json::to_writer(&mut *json, embedding)
        .map_err(|e| format!("Failed to serialize embedding: {e}"))?;
    Ok(json)
}

/// `Write` sink that only counts the bytes written (nothing is stored).
struct ByteCounter(usize);

impl Write for ByteCounter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 = self
            .0
            .checked_add(buf.len())
            .ok_or_else(|| std::io::Error::other("encoded size overflow"))?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Runs `command` (production: `pkexec`) with [`import_helper_args`] and pipes the embedding
/// as JSON to its standard input.
///
/// The serialized JSON lives only in a zeroizing buffer and in the pipe; no file is created.
/// The child is always reaped, even when writing to its stdin fails (it may exit early, e.g.
/// on a denied Polkit prompt).
///
/// # Errors
///
/// A user-facing message when the helper cannot be spawned, the embedding cannot be
/// delivered, or the helper exits unsuccessfully. Embedding values are never included.
pub fn import_template_with(
    mut command: Command,
    uid: u32,
    embedding: &[f32],
) -> Result<(), String> {
    let json = embedding_json(embedding)?;
    let mut child = command
        .args(import_helper_args(uid))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to invoke pkexec: {e}"))?;
    let complaint = Complaint::listen(&mut child);
    let delivered = match child.stdin.take() {
        // Dropping `stdin` at the end of this arm closes the pipe (EOF for the helper).
        Some(mut stdin) => stdin.write_all(&json).and_then(|()| stdin.flush()),
        None => Err(std::io::Error::other("helper stdin was not captured")),
    };
    drop(json);
    let status = child
        .wait()
        .map_err(|e| format!("Failed to wait for pkexec: {e}"))?;
    if let Some(cause) = complaint.refusal(status.code()) {
        return Err(cause.to_string());
    }
    if !status.success() {
        return Err(format!(
            "Failed to import the template into the system store (authorization denied or \
             error, exit code {:?})",
            status.code()
        ));
    }
    delivered.map_err(|e| format!("Failed to pass the embedding to soos-enroll: {e}"))
}

fn import_template(uid: u32, embedding: &[f32]) -> Result<(), String> {
    import_template_with(pkexec_command(), uid, embedding)
}

impl PrivilegedExecutor for PkexecExecutor {
    fn execute(&self, action: PrivilegedAction) -> PrivilegedOutcome {
        match action {
            PrivilegedAction::PauseDaemon => PrivilegedOutcome::DaemonPaused(pkexec_status(
                &[SYSTEMCTL_PROGRAM, "stop", "soos-daemon.service"],
                "pause soos-daemon",
            )),
            PrivilegedAction::ResumeDaemon => PrivilegedOutcome::DaemonResumed(pkexec_status(
                &[SYSTEMCTL_PROGRAM, "start", "soos-daemon.service"],
                "resume soos-daemon",
            )),
            PrivilegedAction::ListProfiles => PrivilegedOutcome::ProfilesListed(list_profiles()),
            PrivilegedAction::ImportTemplate { uid, embedding } => {
                PrivilegedOutcome::TemplateImported {
                    uid,
                    result: import_template(uid, &embedding),
                }
            }
            PrivilegedAction::DeleteTemplate { uid } => {
                let uid_arg = uid.to_string();
                PrivilegedOutcome::TemplateDeleted {
                    uid,
                    result: pkexec_status(
                        &[SOOS_ENROLL_PROGRAM, "delete", "--uid", &uid_arg, "--yes"],
                        "delete the template from the system store",
                    ),
                }
            }
        }
    }
}

/// Error returned by [`TaskRunner::submit`].
#[derive(Debug, thiserror::Error)]
pub enum TaskRunnerError {
    /// Another privileged action is still running.
    #[error("another privileged operation is already in progress")]
    Busy,
    /// The worker thread could not be spawned.
    #[error("failed to start the privileged operation worker: {0}")]
    Spawn(#[from] std::io::Error),
}

/// Callback waking the UI when an outcome is ready (e.g. `egui::Context::request_repaint`).
pub type Notify = Arc<dyn Fn() + Send + Sync>;

/// Runs one privileged action at a time on a background thread.
pub struct TaskRunner {
    executor: Arc<dyn PrivilegedExecutor>,
    notify: Notify,
    tx: Sender<PrivilegedOutcome>,
    rx: Receiver<PrivilegedOutcome>,
    in_flight: Option<JoinHandle<()>>,
}

impl TaskRunner {
    /// Creates a runner using `executor`, calling `notify` whenever an outcome is delivered.
    pub fn new(executor: Arc<dyn PrivilegedExecutor>, notify: Notify) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            executor,
            notify,
            tx,
            rx,
            in_flight: None,
        }
    }

    /// Starts `action` on a worker thread and returns immediately.
    ///
    /// # Errors
    ///
    /// [`TaskRunnerError::Busy`] while another action runs; [`TaskRunnerError::Spawn`] if the
    /// worker thread cannot be created.
    pub fn submit(&mut self, action: PrivilegedAction) -> Result<(), TaskRunnerError> {
        if self.in_flight.is_some() {
            return Err(TaskRunnerError::Busy);
        }
        let executor = Arc::clone(&self.executor);
        let notify = Arc::clone(&self.notify);
        let tx = self.tx.clone();
        let lost = lost(&action);
        let handle = thread::Builder::new()
            .name("soos-gui-privileged".to_string())
            .spawn(move || {
                let run = std::panic::AssertUnwindSafe(|| executor.execute(action));
                let outcome = std::panic::catch_unwind(run).unwrap_or_else(|_| {
                    tracing::error!("privileged operation worker panicked");
                    lost
                });
                let _ = tx.send(outcome);
                notify();
            })?;
        self.in_flight = Some(handle);
        Ok(())
    }

    /// Returns whether a privileged action is still running.
    pub fn is_busy(&self) -> bool {
        self.in_flight.is_some()
    }

    /// Drains delivered outcomes without blocking. Call once per frame from the UI thread.
    pub fn poll(&mut self) -> Vec<PrivilegedOutcome> {
        let finished = self.in_flight.as_ref().is_some_and(JoinHandle::is_finished);
        let outcomes: Vec<PrivilegedOutcome> = self.rx.try_iter().collect();
        if !outcomes.is_empty() || finished {
            if finished && outcomes.is_empty() {
                tracing::error!("privileged operation worker terminated without an outcome");
            }
            self.in_flight = None;
        }
        outcomes
    }
}
