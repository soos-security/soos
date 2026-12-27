//! Deterministic WebAuthn fixtures for the passkey contract tests (ADR 2026-10-06 "Tailscale
//! Funnel Access and In-House Passkey Authentication for `soos-remote`", architect spec §10).
//!
//! The generic software passkey fixtures (keys, CBOR, hashes, base64url, the WebAuthn L3
//! §16.2 vector) live in `soos_web_crypto::soft_authenticator`, enabled from
//! `[dev-dependencies]` only (owner answer Q5 of GitHub #671) and re-exported here, so one copy
//! exists. This file keeps the companion's own fixtures: the store and code files are written in
//! the on-disk formats of spec §4.4 / §4.5 by hand, never through the crate.

#![allow(
    dead_code,
    unused_imports,
    reason = "Shared test fixtures library used conditionally across test modules"
)]

use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

pub use soos_web_crypto::soft_authenticator::*;

/// What a fixture puts into one store record.
#[derive(Clone)]
pub struct StoredPasskey {
    pub auth: Authenticator,
    pub sign_count: u32,
    pub created_unix_s: u64,
}

impl StoredPasskey {
    pub fn of(auth: &Authenticator) -> Self {
        Self {
            auth: auth.clone(),
            sign_count: 0,
            created_unix_s: 1_700_000_000,
        }
    }
}

/// The store file text of spec §4.4 (version 1).
pub fn store_json(user_handle: &[u8], passkeys: &[StoredPasskey]) -> String {
    let records: Vec<String> = passkeys
        .iter()
        .map(|p| {
            format!(
                "{{\"credential_id\":\"{}\",\"public_key\":\"{}\",\"sign_count\":{},\"backup_eligible\":{},\"backup_state\":{},\"created_unix_s\":{}}}",
                b64url(&p.auth.credential_id),
                b64url(&p.auth.public_key()),
                p.sign_count,
                p.auth.synced,
                p.auth.synced,
                p.created_unix_s
            )
        })
        .collect();
    format!(
        "{{\"version\":1,\"user_handle\":\"{}\",\"passkeys\":[{}]}}",
        b64url(user_handle),
        records.join(",")
    )
}

/// A temp directory with mode `0755` under `umask 002` too: the companion refuses a
/// group-writable state or configuration directory, and accepts one that others can read.
pub fn tempdir_0755() -> tempfile::TempDir {
    use std::os::unix::fs::PermissionsExt;
    tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o755))
        .tempdir()
        .expect("create temp dir")
}

/// Writes `bytes` to `path` with `mode` (created or truncated, mode forced).
pub fn write_file_mode(path: &Path, bytes: &[u8], mode: u32) {
    let _ = fs::remove_file(path);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(path)
        .expect("create fixture file");
    file.write_all(bytes).expect("write fixture file");
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod fixture file");
}

/// The enrollment code file line of spec §4.5.
pub fn code_file_line(code_hash: &[u8; 32], expires_unix_s: u64) -> String {
    format!(
        "soos-remote-enroll-v1 {} {expires_unix_s}\n",
        to_hex(code_hash)
    )
}

/// SHA-256 of a normalized code (uppercase, no dash), the reference for `normalized_code_hash`.
pub fn code_hash(normalized: &str) -> [u8; 32] {
    sha256(normalized.as_bytes())
}

/// The process uid (owner of every fixture file).
pub fn own_uid() -> u32 {
    nix::unistd::getuid().as_raw()
}
