//! The validated Tailscale login (`Tailscale-User-Login` value) that the identity checks compare
//! with `allowed_logins` of `remote.toml`. Moved verbatim from `crates/remote/src/config.rs`
//! (GitHub #671); `soos_remote::config::TailscaleLogin` re-exports it.

use std::fmt;

use crate::MAX_LOGIN_LEN;

/// Validated Tailscale login (`Tailscale-User-Login` value), stored ASCII-lowercased.
#[derive(Clone, PartialEq, Eq)]
pub struct TailscaleLogin(String);

impl TailscaleLogin {
    /// `None` unless 1..=`MAX_LOGIN_LEN` bytes, printable ASCII (0x21..=0x7E), no `,` `;` `"`.
    /// Idempotent on its own output.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        if raw.is_empty() || raw.len() > MAX_LOGIN_LEN {
            return None;
        }
        let printable = raw
            .bytes()
            .all(|b| (0x21..=0x7e).contains(&b) && b != b',' && b != b';' && b != b'"');
        printable.then(|| Self(raw.to_ascii_lowercase()))
    }

    /// The lowercased login.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The login is an identity: it never reaches a log, an error context or a test
/// diagnostic through `Debug` (RC-5).
impl fmt::Debug for TailscaleLogin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TailscaleLogin(<redacted>)")
    }
}
