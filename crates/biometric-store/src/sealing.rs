//! Opt-in TPM2 sealing of the store keys with `systemd-creds` (GitHub #501 BSTO-03, security
//! review 2026-11-10 batch 17 part B; spec AI/architect_spec_key_sealing.md; ADR 2026-12-02
//! "Opt-in TPM2 Sealing of the Store Keys").
//!
//! Plain key files stay the default. `soos-enroll keys seal --tpm2` turns `<key>` into
//! `<key>.cred`, a `systemd-creds` credential encrypted with the host key plus the TPM2
//! (`--with-key=host+tpm2`) and bound to no PCR (`--tpm2-pcrs=`); `keys unseal` reverses it.
//! Every transition is crash-safe: the new form is written, synced and verified to decrypt to
//! the same key before the old form is removed, so at every instant at least one readable copy
//! of the key exists. Both forms present means an interrupted command: every key holder then
//! refuses the key ([`BiometricStoreError::KeySealIncomplete`]) until the command is re-run.
//!
//! `systemd-creds` runs as a child process behind the [`CredentialSealer`] trait (a fake in
//! tests, AI/MOCK_STRATEGY.md): absolute path, argv only, cleared environment, stderr
//! discarded, bounded output and a timeout. Decrypted keys live only in `Zeroizing` buffers;
//! no input, output or diagnostic of the child is logged or put into an error.
//!
//! This module works on the raw 32-byte key files, so it serves `evidence.key` too (same file
//! format and validation as `master.key`).

use crate::crypto::{open_key_for_rotation, read_existing_key, sync_parent_dir, MASTER_KEY_LEN};
use crate::error::BiometricStoreError;
use crate::keys::staged_key_path;
use crate::rekey::RotationKeyCustody;
use crate::store::overwrite_file_contents;
use crate::MasterKey;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// Suffix of a sealed key: `master.key.cred`, `evidence.key.cred`.
pub const SEALED_KEY_SUFFIX: &str = ".cred";

/// Absolute locations searched for `systemd-creds`, in order (never a `PATH` lookup).
pub const SYSTEMD_CREDS_PATHS: [&str; 2] = ["/usr/bin/systemd-creds", "/bin/systemd-creds"];

/// Absolute locations searched for `systemd-analyze`, whose `has-tpm2` verb is preferred to the
/// deprecated `systemd-creds has-tpm2` (owner decision Q4, 2026-12-02).
pub const SYSTEMD_ANALYZE_PATHS: [&str; 2] = ["/usr/bin/systemd-analyze", "/bin/systemd-analyze"];

/// Oldest systemd whose `systemd-creds` supports `--with-key=host+tpm2` and `--tpm2-pcrs=`.
pub const MIN_SYSTEMD_CREDS_VERSION: u32 = 250;

/// Deadline of one `systemd-creds` invocation (TPM2 operations take well under a second; the
/// daemon start runs at most two decrypts inside `TimeoutStartSec=60`).
pub const SEAL_COMMAND_TIMEOUT: Duration = Duration::from_secs(10);

/// Largest sealed credential file accepted (a sealed 32-byte key is about 1-2 KiB of Base64).
pub const MAX_SEALED_KEY_BYTES: usize = 16 * 1024;

/// Largest output read from one `systemd-creds` invocation; more is an error.
pub const MAX_COMMAND_OUTPUT_BYTES: usize = 64 * 1024;

/// Signed PCR policy keys that `systemd-creds encrypt` would use automatically. Their presence
/// would bind the credential to PCR 11, against owner decision D1 (no PCR binding): sealing is
/// then refused.
pub const SIGNED_PCR_POLICY_KEY_PATHS: [&str; 3] = [
    "/etc/systemd/tpm2-pcr-public-key.pem",
    "/run/systemd/tpm2-pcr-public-key.pem",
    "/usr/lib/systemd/tpm2-pcr-public-key.pem",
];

/// Environment of the child: a fixed `PATH` and the C locale (for `--version` parsing).
const CHILD_PATH: &str = "/usr/sbin:/usr/bin:/sbin:/bin";

/// Poll interval of the child deadline.
const CHILD_POLL_INTERVAL: Duration = Duration::from_millis(10);

/// Extra time, past the child deadline, granted to the end of its output once it has exited: a
/// grandchild that inherited the stdout pipe cannot hold the caller longer than this.
const OUTPUT_DRAIN_GRACE: Duration = Duration::from_secs(1);

/// Prefix of every credential name embedded by `systemd-creds --name=`.
const CREDENTIAL_NAME_PREFIX: &str = "soos-";

/// Suffix of the temporary file of a seal (ciphertext only).
const SEAL_TMP_SUFFIX: &str = ".tmp";

/// Suffix of the temporary file of an unseal (`master.key.unseal.tmp`, plain key).
const UNSEAL_TMP_SUFFIX: &str = ".unseal.tmp";

/// Path of the sealed credential of a key: `<key_path>.cred`.
pub fn sealed_key_path(key_path: &Path) -> PathBuf {
    with_suffix(key_path, SEALED_KEY_SUFFIX)
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

/// Credential name embedded in (and checked against) the sealed key: `soos-<file name>`,
/// e.g. `soos-master.key`. It stops a credential of one key from being accepted for another.
///
/// # Errors
///
/// [`BiometricStoreError::InvalidPath`] when the file name is missing or holds a character
/// outside `[A-Za-z0-9._-]`.
pub fn credential_name(key_path: &Path) -> Result<String, BiometricStoreError> {
    let name = key_path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| {
            !n.is_empty()
                && n.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        })
        .ok_or_else(|| {
            BiometricStoreError::InvalidPath(format!(
                "Key path '{}' has no file name usable as a credential name ([A-Za-z0-9._-])",
                key_path.display()
            ))
        })?;
    Ok(format!("{CREDENTIAL_NAME_PREFIX}{name}"))
}

/// How a store key is kept on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyStorage {
    /// Neither the key file nor its credential exists.
    Missing,
    /// Plain key file only (the default).
    Plain,
    /// Sealed credential only.
    Sealed,
    /// Both exist: an interrupted `keys seal` / `keys unseal`.
    Incomplete,
}

/// Classifies how the key at `key_path` is stored (`lstat` only; a symlink counts as present
/// and is refused by the read).
///
/// # Errors
///
/// `Io` when an entry cannot be examined.
pub fn key_storage(key_path: &Path) -> Result<KeyStorage, BiometricStoreError> {
    let plain = entry_exists(key_path)?;
    let sealed = entry_exists(&sealed_key_path(key_path))?;
    Ok(match (plain, sealed) {
        (false, false) => KeyStorage::Missing,
        (true, false) => KeyStorage::Plain,
        (false, true) => KeyStorage::Sealed,
        (true, true) => KeyStorage::Incomplete,
    })
}

fn entry_exists(path: &Path) -> Result<bool, BiometricStoreError> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(BiometricStoreError::Io(e)),
    }
}

/// Encrypts and decrypts key credentials (production: [`SystemdCreds`]).
pub trait CredentialSealer {
    /// Checks that sealing can work here. `require_tpm2` (sealing) also requires a usable TPM2
    /// and no signed PCR policy key; unsealing only needs the program.
    ///
    /// # Errors
    ///
    /// [`BiometricStoreError::SealingUnavailable`] with the reason.
    fn check_available(&self, require_tpm2: bool) -> Result<(), BiometricStoreError>;

    /// Seals `plaintext` under the credential `name`; returns the credential bytes.
    ///
    /// # Errors
    ///
    /// [`BiometricStoreError::CredentialCommand`] when sealing fails.
    fn seal(&self, name: &str, plaintext: &[u8]) -> Result<Vec<u8>, BiometricStoreError>;

    /// Decrypts the credential `sealed`, checking its embedded `name`.
    ///
    /// # Errors
    ///
    /// [`BiometricStoreError::CredentialCommand`] when decryption fails.
    fn unseal(&self, name: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, BiometricStoreError>;
}

/// Production [`CredentialSealer`]: runs `systemd-creds` as a bounded child process.
#[derive(Debug, Clone)]
pub struct SystemdCreds {
    programs: Vec<PathBuf>,
    analyze_programs: Vec<PathBuf>,
    timeout: Duration,
    signed_policy_key_paths: Vec<PathBuf>,
}

impl SystemdCreds {
    /// The system `systemd-creds` ([`SYSTEMD_CREDS_PATHS`]), [`SEAL_COMMAND_TIMEOUT`] and the
    /// system signed PCR policy key paths.
    #[must_use]
    pub fn system() -> Self {
        Self {
            programs: SYSTEMD_CREDS_PATHS.iter().map(PathBuf::from).collect(),
            analyze_programs: SYSTEMD_ANALYZE_PATHS.iter().map(PathBuf::from).collect(),
            timeout: SEAL_COMMAND_TIMEOUT,
            signed_policy_key_paths: SIGNED_PCR_POLICY_KEY_PATHS
                .iter()
                .map(PathBuf::from)
                .collect(),
        }
    }

    /// Uses `program` (an absolute path) instead of the system `systemd-creds`; no
    /// `systemd-analyze` is consulted unless [`SystemdCreds::with_analyze_program`] names one.
    #[must_use]
    pub fn with_program(program: PathBuf) -> Self {
        Self {
            programs: vec![program],
            analyze_programs: Vec::new(),
            ..Self::system()
        }
    }

    /// Uses `program` (an absolute path) as `systemd-analyze` for the TPM2 support check.
    #[must_use]
    pub fn with_analyze_program(mut self, program: PathBuf) -> Self {
        self.analyze_programs = vec![program];
        self
    }

    /// Whether the TPM2 is fully supported: `systemd-analyze has-tpm2` when that program exists
    /// and succeeds, else `systemd-creds has-tpm2` (an older `systemd-analyze` has no such
    /// verb; the `systemd-creds` verb is deprecated since systemd 257). Both run bounded, argv
    /// only; their output is ignored, only the exit status counts.
    fn has_tpm2(&self) -> bool {
        let verb = ["has-tpm2".to_string()];
        let analyze = self
            .analyze_programs
            .iter()
            .find(|p| p.is_absolute() && p.is_file())
            .is_some_and(|program| {
                run_bounded(program, &verb, b"", self.timeout, MAX_COMMAND_OUTPUT_BYTES)
                    .is_ok_and(|out| out.success)
            });
        analyze || self.run(&verb, b"").is_ok_and(|out| out.success)
    }

    /// Replaces the signed PCR policy key paths checked before sealing.
    #[must_use]
    pub fn with_signed_policy_key_paths(mut self, paths: Vec<PathBuf>) -> Self {
        self.signed_policy_key_paths = paths;
        self
    }

    /// Argv of a seal: host key plus TPM2, explicitly no PCR, named, stdin to stdout.
    #[must_use]
    pub fn encrypt_args(name: &str) -> Vec<String> {
        vec![
            "encrypt".to_string(),
            "--with-key=host+tpm2".to_string(),
            "--tpm2-pcrs=".to_string(),
            format!("--name={name}"),
            "-".to_string(),
            "-".to_string(),
        ]
    }

    /// Argv of an unseal: the embedded name is checked, stdin to stdout.
    #[must_use]
    pub fn decrypt_args(name: &str) -> Vec<String> {
        vec![
            "decrypt".to_string(),
            format!("--name={name}"),
            "-".to_string(),
            "-".to_string(),
        ]
    }

    fn program(&self) -> Result<&Path, BiometricStoreError> {
        self.programs
            .iter()
            .find(|p| p.is_absolute() && p.is_file())
            .map(PathBuf::as_path)
            .ok_or_else(|| {
                BiometricStoreError::SealingUnavailable(format!(
                    "systemd-creds not found at {}",
                    SYSTEMD_CREDS_PATHS.join(" or ")
                ))
            })
    }

    fn run(&self, args: &[String], stdin: &[u8]) -> Result<CommandOutput, BiometricStoreError> {
        run_bounded(
            self.program()?,
            args,
            stdin,
            self.timeout,
            MAX_COMMAND_OUTPUT_BYTES,
        )
    }
}

impl CredentialSealer for SystemdCreds {
    fn check_available(&self, require_tpm2: bool) -> Result<(), BiometricStoreError> {
        let version = self
            .run(&["--version".to_string()], b"")
            .ok()
            .filter(|out| out.success)
            .and_then(|out| parse_systemd_version(&out.stdout))
            .ok_or_else(|| {
                BiometricStoreError::SealingUnavailable(
                    "'systemd-creds --version' did not report a systemd version".to_string(),
                )
            })?;
        if version < MIN_SYSTEMD_CREDS_VERSION {
            return Err(BiometricStoreError::SealingUnavailable(format!(
                "systemd {version} is older than {MIN_SYSTEMD_CREDS_VERSION}"
            )));
        }
        if !require_tpm2 {
            return Ok(());
        }
        if !self.has_tpm2() {
            return Err(BiometricStoreError::SealingUnavailable(
                "no fully supported TPM2 ('systemd-analyze has-tpm2' and 'systemd-creds \
                 has-tpm2' failed)"
                    .to_string(),
            ));
        }
        if let Some(policy) = self
            .signed_policy_key_paths
            .iter()
            .find(|p| std::fs::symlink_metadata(p).is_ok())
        {
            return Err(BiometricStoreError::SealingUnavailable(format!(
                "signed PCR policy key '{}' present: systemd-creds would bind the key to PCR 11 \
                 (soos seals without PCR binding)",
                policy.display()
            )));
        }
        Ok(())
    }

    fn seal(&self, name: &str, plaintext: &[u8]) -> Result<Vec<u8>, BiometricStoreError> {
        let out = self.run(&Self::encrypt_args(name), plaintext)?;
        if !out.success {
            return Err(BiometricStoreError::CredentialCommand(
                "'systemd-creds encrypt' exited with an error".to_string(),
            ));
        }
        if out.stdout.is_empty() || out.stdout.len() > MAX_SEALED_KEY_BYTES {
            return Err(BiometricStoreError::CredentialCommand(format!(
                "'systemd-creds encrypt' returned {} bytes (expected 1..={MAX_SEALED_KEY_BYTES})",
                out.stdout.len()
            )));
        }
        Ok(out.stdout.to_vec())
    }

    fn unseal(&self, name: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, BiometricStoreError> {
        let out = self.run(&Self::decrypt_args(name), sealed)?;
        if !out.success {
            return Err(BiometricStoreError::CredentialCommand(
                "'systemd-creds decrypt' exited with an error (wrong host, TPM2 cleared or \
                 replaced, or a credential of another key)"
                    .to_string(),
            ));
        }
        Ok(out.stdout)
    }
}

/// Parses the first line of `systemd-creds --version` (`systemd 262 (262.2-1-arch)`).
#[must_use]
pub fn parse_systemd_version(output: &[u8]) -> Option<u32> {
    let text = std::str::from_utf8(output).ok()?;
    let mut words = text.lines().next()?.split_whitespace();
    if words.next()? != "systemd" {
        return None;
    }
    words.next()?.parse().ok()
}

/// Result of a bounded child process.
pub struct CommandOutput {
    /// Whether the child exited with status 0.
    pub success: bool,
    /// Its standard output (zeroized on drop: it may hold a decrypted key).
    pub stdout: Zeroizing<Vec<u8>>,
}

impl std::fmt::Debug for CommandOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommandOutput")
            .field("success", &self.success)
            .field("stdout_len", &self.stdout.len())
            .finish()
    }
}

/// Runs `program` (absolute path, argv only, no shell, cleared environment) with `stdin`,
/// stderr discarded, reading at most `max_output` bytes of stdout, and kills it at `timeout`.
///
/// # Errors
///
/// [`BiometricStoreError::CredentialCommand`] for a relative path, a spawn failure, a timeout
/// or more than `max_output` bytes of output. The message never holds the child's input or
/// output.
pub fn run_bounded(
    program: &Path,
    args: &[String],
    stdin: &[u8],
    timeout: Duration,
    max_output: usize,
) -> Result<CommandOutput, BiometricStoreError> {
    if !program.is_absolute() {
        return Err(BiometricStoreError::CredentialCommand(format!(
            "program path '{}' is not absolute",
            program.display()
        )));
    }
    let mut child = Command::new(program)
        .args(args)
        .env_clear()
        .env("PATH", CHILD_PATH)
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            BiometricStoreError::CredentialCommand(format!(
                "cannot start '{}': {}",
                program.display(),
                e.kind()
            ))
        })?;

    let input = Zeroizing::new(stdin.to_vec());
    let child_stdin = child.stdin.take();
    let writer = std::thread::spawn(move || {
        if let Some(mut pipe) = child_stdin {
            // A child that exits without reading closes the pipe: EPIPE is not an error here.
            let _ = pipe.write_all(&input);
        }
    });
    let child_stdout = child.stdout.take();
    let (output_tx, output_rx) = std::sync::mpsc::sync_channel(1);
    // Detached: when the output is not closed in time (a grandchild holding the pipe), the
    // caller stops waiting; the thread then ends, zeroizing its buffer, once the pipe closes.
    std::thread::spawn(move || {
        let _ = output_tx.send(read_output(child_stdout, max_output));
    });

    let deadline = Instant::now().checked_add(timeout);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(_) => break None,
        }
        if deadline.is_none_or(|d| Instant::now() >= d) {
            break None;
        }
        std::thread::sleep(CHILD_POLL_INTERVAL);
    };
    if status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    // The input (at most a 16 KiB credential) fits in the pipe buffer: the writer never blocks.
    let _ = writer.join();
    let Some(status) = status else {
        return Err(BiometricStoreError::CredentialCommand(format!(
            "'{}' did not finish within {} ms and was killed",
            program.display(),
            timeout.as_millis()
        )));
    };
    // The child has exited: its output ends by the deadline plus a short grace, or never.
    let drain_wait = deadline
        .map_or(Duration::ZERO, |d| {
            d.saturating_duration_since(Instant::now())
        })
        .saturating_add(OUTPUT_DRAIN_GRACE);
    let output = output_rx.recv_timeout(drain_wait).map_err(|e| {
        BiometricStoreError::CredentialCommand(match e {
            std::sync::mpsc::RecvTimeoutError::Timeout => format!(
                "the output of '{}' was not closed by its deadline plus {} ms",
                program.display(),
                OUTPUT_DRAIN_GRACE.as_millis()
            ),
            std::sync::mpsc::RecvTimeoutError::Disconnected => {
                "output reader thread failed".to_string()
            }
        })
    })?;
    let stdout = output.map_err(|e| {
        BiometricStoreError::CredentialCommand(format!("cannot read the output: {}", e.kind()))
    })?;
    if stdout.len() > max_output {
        return Err(BiometricStoreError::CredentialCommand(format!(
            "output exceeds {max_output} bytes"
        )));
    }
    Ok(CommandOutput {
        success: status.success(),
        stdout,
    })
}

/// Reads at most `max_output + 1` bytes of `pipe` into one buffer allocated once at that size.
///
/// The bytes go straight from `read(2)` into the zeroized allocation: no stack probe buffer and
/// no reallocation ever leaves an unzeroized copy of a decrypted key behind. Dropping the pipe
/// after the bound makes a flooding child fail with `EPIPE`; the caller refuses the extra byte.
fn read_output(
    pipe: Option<std::process::ChildStdout>,
    max_output: usize,
) -> std::io::Result<Zeroizing<Vec<u8>>> {
    let capacity = max_output.saturating_add(1);
    let mut buf = Zeroizing::new(vec![0u8; capacity]);
    let mut filled = 0usize;
    if let Some(pipe) = pipe {
        let limit = u64::try_from(capacity).unwrap_or(u64::MAX);
        let mut pipe = pipe.take(limit);
        while let Some(spare) = buf.get_mut(filled..).filter(|s| !s.is_empty()) {
            match pipe.read(spare) {
                Ok(0) => break,
                Ok(n) => filled = filled.saturating_add(n),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
    // Shrinking the length never reallocates; the tail is zero and is zeroized again on drop.
    buf.truncate(filled);
    Ok(buf)
}

/// Reads a sealed credential file without following a symlink, validated on the descriptor:
/// regular file, owned by root or the effective UID, no group or world bit, 1 to
/// [`MAX_SEALED_KEY_BYTES`] bytes. With `writable`, the handle is returned for a later
/// overwrite of the retired inode.
fn read_sealed_file(path: &Path, writable: bool) -> Result<(Vec<u8>, File), BiometricStoreError> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(writable)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.file_type().is_file() {
        return Err(BiometricStoreError::KeyError(format!(
            "Sealed key '{}' is not a regular file",
            path.display()
        )));
    }
    let euid = nix::unistd::geteuid().as_raw();
    if meta.uid() != 0 && meta.uid() != euid {
        return Err(BiometricStoreError::KeyError(format!(
            "Sealed key '{}' is owned by UID {}; only root or UID {euid} is trusted",
            path.display(),
            meta.uid()
        )));
    }
    if meta.mode() & 0o077 != 0 {
        return Err(BiometricStoreError::KeyError(format!(
            "Sealed key '{}' has mode {:o}; group or world permission bits are forbidden",
            path.display(),
            meta.mode() & 0o7777
        )));
    }
    let max = u64::try_from(MAX_SEALED_KEY_BYTES).unwrap_or(u64::MAX);
    if meta.len() == 0 || meta.len() > max {
        return Err(BiometricStoreError::KeyError(format!(
            "Sealed key '{}' has {} bytes (expected 1..={MAX_SEALED_KEY_BYTES})",
            path.display(),
            meta.len()
        )));
    }
    let mut blob = Vec::new();
    (&mut file)
        .take(max.saturating_add(1))
        .read_to_end(&mut blob)?;
    if blob.is_empty() || blob.len() > MAX_SEALED_KEY_BYTES {
        return Err(BiometricStoreError::KeyError(format!(
            "Sealed key '{}' changed size while read",
            path.display()
        )));
    }
    Ok((blob, file))
}

/// Decrypts a credential and checks that it holds exactly one key.
fn unseal_to_key(
    sealer: &dyn CredentialSealer,
    name: &str,
    blob: &[u8],
    path: &Path,
) -> Result<Zeroizing<[u8; MASTER_KEY_LEN]>, BiometricStoreError> {
    let plain = sealer.unseal(name, blob)?;
    if plain.len() != MASTER_KEY_LEN {
        return Err(BiometricStoreError::KeyError(format!(
            "Sealed key '{}' does not decrypt to a {MASTER_KEY_LEN}-byte key",
            path.display()
        )));
    }
    let mut key = Zeroizing::new([0u8; MASTER_KEY_LEN]);
    key.copy_from_slice(&plain);
    Ok(key)
}

/// Loads the sealed key of `key_path` when the store is sealed.
///
/// `Ok(None)` for a plain or missing key (the caller keeps the part A plain path, which never
/// calls `systemd-creds`); the decrypted key when only `<key>.cred` exists.
///
/// # Errors
///
/// [`BiometricStoreError::KeySealIncomplete`] when both forms exist; validation, decryption and
/// length errors of the credential. A sealed store never falls back to minting a plain key.
pub fn unseal_key_if_sealed(
    key_path: &Path,
    sealer: &dyn CredentialSealer,
) -> Result<Option<Zeroizing<[u8; MASTER_KEY_LEN]>>, BiometricStoreError> {
    match key_storage(key_path)? {
        KeyStorage::Missing | KeyStorage::Plain => Ok(None),
        KeyStorage::Incomplete => Err(BiometricStoreError::KeySealIncomplete {
            key_path: key_path.to_path_buf(),
        }),
        KeyStorage::Sealed => {
            let name = credential_name(key_path)?;
            let sealed = sealed_key_path(key_path);
            let (blob, _file) = read_sealed_file(&sealed, false)?;
            unseal_to_key(sealer, &name, &blob, &sealed).map(Some)
        }
    }
}

/// Outcome of [`seal_key_file`] / [`unseal_key_file`] for one key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SealOutcome {
    /// The key changed form in this run.
    Done,
    /// An interrupted run was finished (both forms held the same key).
    Resumed,
    /// The key already had the requested form; nothing was changed.
    AlreadyDone,
    /// No key exists; nothing was created.
    NoKey,
}

/// Creates `path` exclusively (`O_CREAT | O_EXCL | O_NOFOLLOW`, mode `0600`), writes `bytes`
/// and syncs it. A partial file is removed on error.
fn write_new_private_file(path: &Path, bytes: &[u8]) -> Result<(), BiometricStoreError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = written {
        let _ = std::fs::remove_file(path);
        return Err(BiometricStoreError::Io(e));
    }
    Ok(())
}

/// Removes a leftover temporary file of an interrupted command: overwritten first (it may
/// hold a key), never following a symlink.
fn destroy_leftover(path: &Path) -> Result<(), BiometricStoreError> {
    if !entry_exists(path)? {
        return Ok(());
    }
    if let Ok(file) = OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        let _ = overwrite_file_contents(&file);
    }
    std::fs::remove_file(path)?;
    Ok(())
}

/// Removes a retired key form: unlink, directory sync, then overwrite of the inode through
/// the handle kept open (best effort). Unlinking first keeps the remaining form the only one on
/// disk at every instant, never a garbage file next to it.
fn retire(path: &Path, handle: &File) -> Result<(), BiometricStoreError> {
    std::fs::remove_file(path)?;
    sync_parent_dir(path)?;
    let _ = overwrite_file_contents(handle);
    Ok(())
}

/// Seals the plain key file `key_path` into `<key_path>.cred` (see the module docs).
///
/// # Errors
///
/// [`BiometricStoreError::SealedKeyMismatch`] when an existing credential holds another key or
/// the written credential does not decrypt to the key; sealing, validation and I/O errors.
/// On every error the plain key file is unchanged.
pub fn seal_key_file(
    key_path: &Path,
    sealer: &dyn CredentialSealer,
) -> Result<SealOutcome, BiometricStoreError> {
    let name = credential_name(key_path)?;
    let sealed = sealed_key_path(key_path);
    match key_storage(key_path)? {
        KeyStorage::Missing => Ok(SealOutcome::NoKey),
        KeyStorage::Sealed => Ok(SealOutcome::AlreadyDone),
        KeyStorage::Incomplete => {
            let (key, handle) = open_key_for_rotation(key_path)?;
            let (blob, _file) = read_sealed_file(&sealed, false)?;
            let from_credential = unseal_to_key(sealer, &name, &blob, &sealed)?;
            if *from_credential != *key.as_bytes() {
                return Err(mismatch(key_path));
            }
            drop(key);
            retire(key_path, &handle)?;
            Ok(SealOutcome::Resumed)
        }
        KeyStorage::Plain => {
            let (key, handle) = open_key_for_rotation(key_path)?;
            let blob = sealer.seal(&name, key.as_bytes())?;
            let tmp = with_suffix(&sealed, SEAL_TMP_SUFFIX);
            destroy_leftover(&tmp)?;
            write_new_private_file(&tmp, &blob)?;
            let verified = read_sealed_file(&tmp, false)
                .and_then(|(written, _)| unseal_to_key(sealer, &name, &written, &tmp));
            match verified {
                Ok(from_credential) if *from_credential == *key.as_bytes() => {}
                Ok(_) => {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(mismatch(key_path));
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e);
                }
            }
            drop(key);
            // `link` never replaces an existing credential (unlike `rename`).
            let published = std::fs::hard_link(&tmp, &sealed);
            let _ = std::fs::remove_file(&tmp);
            published?;
            sync_parent_dir(&sealed)?;
            retire(key_path, &handle)?;
            Ok(SealOutcome::Done)
        }
    }
}

/// Restores the plain key file `key_path` from `<key_path>.cred`, then removes the credential
/// (see the module docs).
///
/// # Errors
///
/// [`BiometricStoreError::SealedKeyMismatch`] when both forms hold different keys or the
/// restored file does not read back as the key; decryption, validation and I/O errors. On
/// every error the credential is unchanged.
pub fn unseal_key_file(
    key_path: &Path,
    sealer: &dyn CredentialSealer,
) -> Result<SealOutcome, BiometricStoreError> {
    let name = credential_name(key_path)?;
    let sealed = sealed_key_path(key_path);
    match key_storage(key_path)? {
        KeyStorage::Missing => Ok(SealOutcome::NoKey),
        KeyStorage::Plain => Ok(SealOutcome::AlreadyDone),
        KeyStorage::Incomplete => {
            let key = read_existing_key(key_path)?;
            let (blob, handle) = read_sealed_file(&sealed, true)?;
            let from_credential = unseal_to_key(sealer, &name, &blob, &sealed)?;
            if *from_credential != *key.as_bytes() {
                return Err(mismatch(key_path));
            }
            retire(&sealed, &handle)?;
            Ok(SealOutcome::Resumed)
        }
        KeyStorage::Sealed => {
            let (blob, handle) = read_sealed_file(&sealed, true)?;
            let key = unseal_to_key(sealer, &name, &blob, &sealed)?;
            let tmp = with_suffix(key_path, UNSEAL_TMP_SUFFIX);
            destroy_leftover(&tmp)?;
            write_new_private_file(&tmp, &*key)?;
            match read_existing_key(&tmp) {
                Ok(read_back) if *read_back.as_bytes() == *key => {}
                Ok(_) => {
                    let _ = destroy_leftover(&tmp);
                    return Err(mismatch(key_path));
                }
                Err(e) => {
                    let _ = destroy_leftover(&tmp);
                    return Err(e);
                }
            }
            let published = std::fs::hard_link(&tmp, key_path);
            let _ = std::fs::remove_file(&tmp);
            published?;
            sync_parent_dir(key_path)?;
            retire(&sealed, &handle)?;
            Ok(SealOutcome::Done)
        }
    }
}

/// Adds the operator hint to a decryption error of the staged credential of an interrupted
/// rotation (review finding 5, PR #667). Other errors (I/O, file validation) are unchanged.
fn with_staged_hint(error: BiometricStoreError, staged: &Path) -> BiometricStoreError {
    let hint = format!(
        "the staged credential '{}' of an interrupted rotation could not be decrypted, so the \
         rotation cannot resume; run 'soos-enroll rekey' again to rule out a transient failure. \
         Remove the file by hand only if it stays unreadable (torn by a crash while it was \
         written): templates already re-encrypted with it become unreadable once it is removed",
        staged.display()
    );
    match error {
        BiometricStoreError::CredentialCommand(text) => {
            BiometricStoreError::CredentialCommand(format!("{text}; {hint}"))
        }
        BiometricStoreError::KeyError(text) => {
            BiometricStoreError::KeyError(format!("{text}; {hint}"))
        }
        other => other,
    }
}

fn mismatch(key_path: &Path) -> BiometricStoreError {
    BiometricStoreError::SealedKeyMismatch {
        key_path: key_path.to_path_buf(),
    }
}

/// Rotation custody of a sealed key (`soos-enroll rekey` on a sealed store): the current key is
/// `<key>.cred`, the staged key `<key>.cred.next` (sealed before it is written), and the commit
/// renames the staged credential over the current one. No plain key is ever written. The
/// byte-level methods also serve the evidence store's custody trait.
pub struct SealedKeyCustody<'a> {
    key_path: PathBuf,
    sealed: PathBuf,
    staged: PathBuf,
    name: String,
    sealer: &'a dyn CredentialSealer,
    retired: Option<File>,
}

impl std::fmt::Debug for SealedKeyCustody<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SealedKeyCustody")
            .field("sealed", &self.sealed)
            .finish_non_exhaustive()
    }
}

impl<'a> SealedKeyCustody<'a> {
    /// Custody of the sealed key of `key_path`.
    ///
    /// # Errors
    ///
    /// [`BiometricStoreError::InvalidPath`] for a file name unusable as a credential name.
    pub fn new(
        key_path: &Path,
        sealer: &'a dyn CredentialSealer,
    ) -> Result<Self, BiometricStoreError> {
        let sealed = sealed_key_path(key_path);
        Ok(Self {
            key_path: key_path.to_path_buf(),
            staged: staged_key_path(&sealed),
            name: credential_name(key_path)?,
            sealed,
            sealer,
            retired: None,
        })
    }

    /// Reads the current sealed key and keeps its handle for the post-commit overwrite.
    ///
    /// # Errors
    ///
    /// [`BiometricStoreError::KeySealIncomplete`] when a plain key file or a plain staged key
    /// exists next to the credential; `Io(NotFound)` without a credential; read errors.
    pub fn open_current_bytes(
        &mut self,
    ) -> Result<Zeroizing<[u8; MASTER_KEY_LEN]>, BiometricStoreError> {
        if entry_exists(&self.key_path)? || entry_exists(&staged_key_path(&self.key_path))? {
            return Err(BiometricStoreError::KeySealIncomplete {
                key_path: self.key_path.clone(),
            });
        }
        let (blob, handle) = read_sealed_file(&self.sealed, true)?;
        let key = unseal_to_key(self.sealer, &self.name, &blob, &self.sealed)?;
        self.retired = Some(handle);
        Ok(key)
    }

    /// Whether a staged credential exists (an interrupted rotation).
    ///
    /// # Errors
    ///
    /// `Io` when the entry cannot be examined.
    pub fn staged_exists(&self) -> Result<bool, BiometricStoreError> {
        entry_exists(&self.staged)
    }

    /// Reads and decrypts the staged credential of an interrupted rotation.
    ///
    /// # Errors
    ///
    /// Validation and decryption errors.
    pub fn read_staged_bytes(
        &mut self,
    ) -> Result<Zeroizing<[u8; MASTER_KEY_LEN]>, BiometricStoreError> {
        let (blob, _file) = read_sealed_file(&self.staged, false)?;
        unseal_to_key(self.sealer, &self.name, &blob, &self.staged)
            .map_err(|e| with_staged_hint(e, &self.staged))
    }

    /// Reads back the staged credential this run just wrote (no operator hint: a failure
    /// removes it).
    fn verify_staged_bytes(&self) -> Result<Zeroizing<[u8; MASTER_KEY_LEN]>, BiometricStoreError> {
        let (blob, _file) = read_sealed_file(&self.staged, false)?;
        unseal_to_key(self.sealer, &self.name, &blob, &self.staged)
    }

    /// Generates a fresh key, seals it, writes the staged credential exclusively (`0600`,
    /// synced, directory synced) and verifies that it decrypts to the key.
    ///
    /// # Errors
    ///
    /// CSPRNG, sealing and I/O errors, or [`BiometricStoreError::SealedKeyMismatch`]; the
    /// staged credential is removed on every error.
    pub fn create_staged_bytes(
        &mut self,
    ) -> Result<Zeroizing<[u8; MASTER_KEY_LEN]>, BiometricStoreError> {
        let key = MasterKey::generate()?;
        let blob = self.sealer.seal(&self.name, key.as_bytes())?;
        write_new_private_file(&self.staged, &blob)?;
        let verified = sync_parent_dir(&self.staged)
            .map_err(BiometricStoreError::Io)
            .and_then(|()| self.verify_staged_bytes());
        match verified {
            Ok(staged) if *staged == *key.as_bytes() => Ok(staged),
            Ok(_) => {
                self.discard_staged();
                Err(mismatch(&self.key_path))
            }
            Err(e) => {
                self.discard_staged();
                Err(e)
            }
        }
    }

    /// Removes a staged credential no file uses yet (refused pre-flight); best effort.
    pub fn discard_staged(&mut self) {
        let _ = destroy_leftover(&self.staged);
        let _ = sync_parent_dir(&self.staged);
    }

    /// Commits the rotation: `rename(<key>.cred.next, <key>.cred)`, then a directory sync.
    ///
    /// # Errors
    ///
    /// I/O errors (the rotation then resumes on the next run).
    pub fn commit_staged(&mut self) -> Result<(), BiometricStoreError> {
        std::fs::rename(&self.staged, &self.sealed)?;
        sync_parent_dir(&self.sealed)?;
        Ok(())
    }

    /// Overwrites the retired credential inode (best effort); `true` on success.
    pub fn overwrite_retired(&mut self) -> bool {
        self.retired
            .as_ref()
            .is_some_and(|file| overwrite_file_contents(file).is_ok())
    }
}

impl RotationKeyCustody for SealedKeyCustody<'_> {
    fn open_current(&mut self) -> Result<MasterKey, BiometricStoreError> {
        self.open_current_bytes().map(|k| MasterKey::from_bytes(*k))
    }

    fn staged_exists(&self) -> Result<bool, BiometricStoreError> {
        SealedKeyCustody::staged_exists(self)
    }

    fn read_staged(&mut self) -> Result<MasterKey, BiometricStoreError> {
        self.read_staged_bytes().map(|k| MasterKey::from_bytes(*k))
    }

    fn create_staged(&mut self) -> Result<MasterKey, BiometricStoreError> {
        self.create_staged_bytes()
            .map(|k| MasterKey::from_bytes(*k))
    }

    fn discard_staged(&mut self) {
        SealedKeyCustody::discard_staged(self);
    }

    fn commit_staged(&mut self) -> Result<(), BiometricStoreError> {
        SealedKeyCustody::commit_staged(self)
    }

    fn overwrite_retired(&mut self) -> bool {
        SealedKeyCustody::overwrite_retired(self)
    }
}
