//! Persistence of the escalating face back-off (security review 2026-11-10, GitHub #507 /
//! DDEC-01, `AI/architect_spec_face_backoff.md` §2.3).
//!
//! `FaceBackoffStore` is `soos-daemon`'s wrapper around the pure, clockless
//! [`soos_policy::FaceBackoff`]: it owns the `CLOCK_REALTIME` state directory and is the only
//! place in the workspace where that state touches disk (`soos-policy` stays zero-I/O, GitHub
//! #11 item 1).
//!
//! `open` is infallible (plan-evaluator finding F3: no `FaceBackoffStoreError` exists
//! anywhere) and treats a rejected or uncreatable `state_dir`, or an unreadable, oversize or
//! malformed state file, identically: one `warn!`, and the store degrades to a non-persisted,
//! in-process-only back-off. A security property of the *directory* must never be a reason to
//! refuse to start the daemon or to lock the owner out of face authentication
//! (caveat `G202-01`).

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tracing::warn;

use soos_biometric_store::store::{FORBIDDEN_STORE_DIR_BITS, STORE_DIR_MODE};
use soos_policy::{BackoffDecision, FaceBackoff, FaceBackoffConfig};

/// Directory of the daemon's persisted policy state (`0700`, `root:root`).
pub const DEFAULT_STATE_DIR: &str = "/var/lib/soos/state";

/// File name of the persisted face back-off state inside [`DEFAULT_STATE_DIR`] (`0600`).
pub const FACE_BACKOFF_FILE_NAME: &str = "face-backoff.state";

/// Upper bound of the persisted state file, in bytes. Refuses to read more.
pub const MAX_FACE_BACKOFF_FILE_BYTES: u64 = 65_536;

/// Loads, keeps and persists a [`FaceBackoff`] under `state_dir`.
pub struct FaceBackoffStore {
    state_dir: PathBuf,
    /// Whether this store ever attempts disk I/O. `false` for
    /// [`FaceBackoffStore::new_in_memory`] (the zero-configuration default of
    /// `ConnectionDispatcher`/`PresenceWorker`, never validated or logged about), `true` for
    /// [`FaceBackoffStore::open`] (the real, persisted store `soos-daemon` builds from
    /// `[pipeline.face_backoff]`).
    persist: bool,
    inner: Mutex<FaceBackoff>,
}

impl FaceBackoffStore {
    /// A store that never touches disk: the in-memory escalation works exactly like
    /// [`FaceBackoffStore::open`] with a permanently rejected directory, without ever
    /// validating a path or logging about it. This is the zero-configuration default of
    /// `ConnectionDispatcher` and `PresenceWorker`, so constructing either in a test never
    /// touches `/var/lib/soos/state` or emits a warning; `soos-daemon`'s `main.rs` always
    /// overrides it with [`FaceBackoffStore::open`] through
    /// `with_face_backoff_store`/`build_face_backoff_store`.
    #[must_use]
    pub fn new_in_memory(config: FaceBackoffConfig) -> Self {
        Self {
            state_dir: PathBuf::new(),
            persist: false,
            inner: Mutex::new(FaceBackoff::new(config)),
        }
    }

    /// Opens the store, reading the persisted state when it exists.
    ///
    /// `state_dir` is validated and, if absent, created exactly like
    /// `crates/biometric-store/src/store.rs`'s `validate_store_dir` / `create_store_dir`:
    /// missing parents get default permissions, the final component is created with mode
    /// `0700`; an existing directory is accepted only when it is a real directory (not a
    /// symlink), owned by root or by `euid`, and carries neither the group- nor the
    /// world-writable bit. Any rejection degrades to an empty, non-persisted in-memory
    /// [`FaceBackoff`]; `open` never fails, panics or blocks daemon startup.
    #[must_use]
    pub fn open(state_dir: &Path, config: FaceBackoffConfig, now_unix_ns: u64) -> Self {
        let backoff = if ensure_state_dir(state_dir) {
            read_persisted_state(state_dir, config, now_unix_ns)
        } else {
            FaceBackoff::new(config)
        };
        Self {
            state_dir: state_dir.to_path_buf(),
            persist: true,
            inner: Mutex::new(backoff),
        }
    }

    /// Enables the terminal "password required" state after `charged_vetoes` charged spoof
    /// vetoes (`0` disables it, dropping any loaded terminal entry); see
    /// [`FaceBackoff::with_password_required_after`]. Builder: call it right after
    /// [`Self::open`], before the store is shared.
    #[must_use]
    pub fn with_password_required_after(self, charged_vetoes: u32) -> Self {
        let Self {
            state_dir,
            persist,
            inner,
        } = self;
        let backoff = inner
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Self {
            state_dir,
            persist,
            inner: Mutex::new(backoff.with_password_required_after(charged_vetoes)),
        }
    }

    /// Whether `uid` is in the terminal "password required" state.
    #[must_use]
    pub fn password_required(&self, uid: u32, now_unix_ns: u64) -> bool {
        let guard = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.password_required(uid, now_unix_ns)
    }

    /// Forgets `uid` (cool-down, veto counter and terminal state) and persists the result;
    /// returns whether an entry existed. Nothing is written for a UID that was not tracked,
    /// so a routine password success costs no disk I/O.
    ///
    /// The caller authorizes it: the daemon calls it only for a root peer's
    /// `PasswordSucceeded` event, never for an unprivileged peer (a reset any peer can send
    /// is forgeable, caveat `G202-01`).
    pub fn reset(&self, uid: u32, now_unix_ns: u64) -> bool {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !guard.reset_uid(uid) {
            return false;
        }
        let encoded = guard.encode_state(now_unix_ns);
        drop(guard);

        if self.persist && ensure_state_dir(&self.state_dir) {
            if let Err(path) = write_state_file(&self.state_dir, &encoded) {
                warn!(path = %path.display(), "Face back-off state persistence failed; in-memory reset still applies");
            }
        }
        true
    }

    /// Gate consulted before any camera or vision work.
    #[must_use]
    pub fn check(&self, uid: u32, now_unix_ns: u64) -> BackoffDecision {
        let guard = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.check(uid, now_unix_ns)
    }

    /// Records a veto and persists the new state (atomic `create_new` temp + `fsync` +
    /// rename, mode `0600` at creation). A persistence failure is logged and the in-memory
    /// escalation still applies; the directory is re-validated on every call, so a
    /// previously rejected `state_dir` is retried (and re-logged) rather than permanently
    /// remembered as degraded.
    pub fn record_veto(&self, uid: u32, now_unix_ns: u64) -> BackoffDecision {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let decision = guard.record_veto(uid, now_unix_ns);
        let encoded = guard.encode_state(now_unix_ns);
        drop(guard);

        if self.persist && ensure_state_dir(&self.state_dir) {
            if let Err(path) = write_state_file(&self.state_dir, &encoded) {
                warn!(path = %path.display(), "Face back-off state persistence failed; in-memory escalation still applies");
            }
        }
        decision
    }
}

/// Logs the single degraded-mode warning (constraint: never a username, frame or biometric
/// datum -- only `uid`-free facts: the path and the mode bits).
fn warn_rejected_dir(path: &Path, mode: Option<u32>) {
    match mode {
        Some(mode) => warn!(
            path = %path.display(),
            mode = format!("{:04o}", mode & 0o7777),
            "Face back-off state directory rejected; degrading to a non-persisted back-off"
        ),
        None => warn!(
            path = %path.display(),
            "Face back-off state directory could not be created; degrading to a non-persisted back-off"
        ),
    }
}

/// Validates (or creates) `path` as a usable `0700` state directory. Returns `false` on any
/// rejection, having already logged the one `warn!`.
fn ensure_state_dir(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(meta) => validate_state_dir(path, &meta),
        Err(e) if e.kind() == ErrorKind::NotFound => create_state_dir(path),
        Err(_) => {
            warn_rejected_dir(path, None);
            false
        }
    }
}

/// Accepts only a real directory (not a symlink) owned by root or by `euid`, neither
/// group- nor world-writable.
fn validate_state_dir(path: &Path, meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() || !meta.is_dir() {
        warn_rejected_dir(path, Some(meta.mode()));
        return false;
    }
    let euid = nix::unistd::geteuid().as_raw();
    if meta.uid() != 0 && meta.uid() != euid {
        warn_rejected_dir(path, Some(meta.mode()));
        return false;
    }
    if meta.mode() & FORBIDDEN_STORE_DIR_BITS != 0 {
        warn_rejected_dir(path, Some(meta.mode()));
        return false;
    }
    true
}

/// Creates a missing state directory: missing parents with default permissions, the final
/// component with mode `0700`. A directory that appears concurrently (or anything else that
/// now exists at `path`) is validated like any other existing directory.
fn create_state_dir(path: &Path) -> bool {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && fs::create_dir_all(parent).is_err() {
            warn_rejected_dir(path, None);
            return false;
        }
    }
    match DirBuilder::new().mode(STORE_DIR_MODE).create(path) {
        Ok(()) => {
            // The process umask can only remove bits; re-assert the exact mode on the
            // directory this call created (never on a pre-existing one).
            if fs::set_permissions(path, fs::Permissions::from_mode(STORE_DIR_MODE)).is_err() {
                warn_rejected_dir(path, None);
                return false;
            }
            true
        }
        Err(e) if e.kind() == ErrorKind::AlreadyExists => match fs::symlink_metadata(path) {
            Ok(meta) => validate_state_dir(path, &meta),
            Err(_) => {
                warn_rejected_dir(path, None);
                false
            }
        },
        Err(_) => {
            warn_rejected_dir(path, None);
            false
        }
    }
}

/// Reads and decodes the persisted state file, bounding the read itself rather than trusting
/// a `stat` taken before the `open` (TOCTOU-safe, mirrors
/// `crates/biometric-store/src/store.rs::read_decrypted_with_identity`). A missing file is the
/// ordinary empty-state case (no warning); any other rejection is logged once.
fn read_persisted_state(
    state_dir: &Path,
    config: FaceBackoffConfig,
    now_unix_ns: u64,
) -> FaceBackoff {
    let path = state_dir.join(FACE_BACKOFF_FILE_NAME);
    match read_bounded_state_file(&path) {
        Ok(Some(content)) => {
            let (backoff, skipped) = FaceBackoff::decode_state(config, &content, now_unix_ns);
            if skipped > 0 {
                warn!(
                    path = %path.display(),
                    skipped,
                    "Face back-off state file had malformed lines; they were skipped"
                );
            }
            backoff
        }
        Ok(None) => FaceBackoff::new(config),
        Err(()) => FaceBackoff::new(config),
    }
}

/// Opens, type-checks and bound-reads `path`. `Ok(None)`: the file does not exist (ordinary
/// first run). `Err(())`: rejected (not a regular file, unreadable, or past
/// [`MAX_FACE_BACKOFF_FILE_BYTES`]); the one `warn!` is already logged.
fn read_bounded_state_file(path: &Path) -> Result<Option<String>, ()> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => {
            warn_rejected_file(path);
            return Err(());
        }
    };
    let Ok(meta) = file.metadata() else {
        warn_rejected_file(path);
        return Err(());
    };
    if !meta.file_type().is_file() {
        warn_rejected_file(path);
        return Err(());
    }

    let mut bytes = Vec::new();
    if file
        .take(MAX_FACE_BACKOFF_FILE_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .is_err()
    {
        warn_rejected_file(path);
        return Err(());
    }
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_FACE_BACKOFF_FILE_BYTES {
        warn_rejected_file(path);
        return Err(());
    }
    Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
}

fn warn_rejected_file(path: &Path) {
    warn!(
        path = %path.display(),
        "Face back-off state file rejected; starting with an empty back-off"
    );
}

/// Writes `content` atomically into `state_dir`'s state file: a `create_new` temp file in the
/// same directory (mode `0600` at creation), `write_all`, `sync_all`, then `rename`.
///
/// Returns the final path on any failure (for the caller's log line); never panics.
fn write_state_file(state_dir: &Path, content: &str) -> Result<(), PathBuf> {
    let final_path = state_dir.join(FACE_BACKOFF_FILE_NAME);
    let tmp_path = state_dir.join(format!(
        "{FACE_BACKOFF_FILE_NAME}.tmp.{}.{:016x}",
        std::process::id(),
        tmp_suffix()
    ));

    let write_result = (|| -> std::io::Result<()> {
        let mut tmp = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp_path)?;
        tmp.write_all(content.as_bytes())?;
        tmp.sync_all()?;
        drop(tmp);
        fs::rename(&tmp_path, &final_path)?;
        if let Ok(dir) = File::open(state_dir) {
            let _ = dir.sync_all();
        }
        Ok(())
    })();

    write_result.map_err(|_| {
        let _ = fs::remove_file(&tmp_path);
        final_path.clone()
    })
}

/// A cheap, non-cryptographic uniqueness suffix for the temp file name (collisions are
/// harmless: `create_new` simply fails and the write is reported as a persistence failure,
/// handled identically to any other write error).
fn tmp_suffix() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_nanos()).ok())
        .unwrap_or(0)
}
