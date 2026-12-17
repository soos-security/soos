//! Funnel web sessions: cookie format and parsing, hashed tokens, TTLs, cap (architect spec
//! §4.3). Named `websession` because `session.rs` already means logind sessions.
//!
//! Only SHA-256 of a token is ever stored; the token itself exists once, in the
//! `Set-Cookie` of the login that created it. At most `MAX_WEB_SESSIONS` records; a record
//! expires `WEB_SESSION_IDLE_MS` after its last request-level use or
//! `WEB_SESSION_ABSOLUTE_MS` after its creation, whichever comes first. On a full table, a new
//! login of the same passkey takes over that passkey's least recently used record idle for at
//! least `WEB_SESSION_EVICT_IDLE_MS` (review XDOS-02: a record whose cookie was lost with an app
//! process can no longer be signed out); a record of another passkey, or one used within that
//! time, is never evicted. Every lookup compares every record in constant time.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::time::Instant;
use zeroize::Zeroizing;

use crate::{
    MAX_WEB_SESSIONS, SESSION_COOKIE_ATTRIBUTES, SESSION_COOKIE_NAME, SESSION_TOKEN_BYTES,
    WEB_SESSION_ABSOLUTE_MS, WEB_SESSION_EVICT_IDLE_MS, WEB_SESSION_IDLE_MS,
};
use soos_web_crypto::webauthn::{b64url_decode, b64url_encode};

/// `now` moved forward by the time the machine spent suspended, `boot_ms - mono_ms`
/// (`CLOCK_BOOTTIME` minus `CLOCK_MONOTONIC`, GitHub #610). Adds nothing when `boot_ms` is not
/// ahead of `mono_ms`.
#[must_use]
pub fn suspend_adjusted(now: Instant, boot_ms: u64, mono_ms: u64) -> Instant {
    now.checked_add(Duration::from_millis(boot_ms.saturating_sub(mono_ms)))
        .unwrap_or(now)
}

/// Largest suspend offset (ms) seen so far: the offset used is never smaller, so a failed or
/// jittery clock read can never make a session look younger (review of GitHub #610).
static SUSPEND_OFFSET_MS: AtomicU64 = AtomicU64::new(0);

/// Clock for web-session lifetimes (GitHub #610, RUNL-04): the monotonic `Instant` plus the
/// time spent in suspend, so the 15 min idle and 8 h absolute limits count wall time across
/// a suspend. The offset is non-decreasing: a failed kernel clock read reuses the largest
/// offset already seen instead of falling back to the plain monotonic clock.
#[must_use]
pub fn suspend_aware_now() -> Instant {
    let now = Instant::now();
    if let (Some(boot), Some(mono)) = (
        kernel_clock_ms(nix::time::ClockId::CLOCK_BOOTTIME),
        kernel_clock_ms(nix::time::ClockId::CLOCK_MONOTONIC),
    ) {
        SUSPEND_OFFSET_MS.fetch_max(boot.saturating_sub(mono), Ordering::Relaxed);
    }
    suspend_adjusted(now, SUSPEND_OFFSET_MS.load(Ordering::Relaxed), 0)
}

/// One kernel clock in ms (`None` on failure).
fn kernel_clock_ms(id: nix::time::ClockId) -> Option<u64> {
    let spec = nix::time::clock_gettime(id).ok()?;
    let seconds = u64::try_from(spec.tv_sec()).ok()?;
    let nanos = u64::try_from(spec.tv_nsec()).ok()?;
    Some(
        seconds
            .saturating_mul(1000)
            .saturating_add(nanos / 1_000_000),
    )
}

/// Length of the base64url (unpadded) cookie value of a `SESSION_TOKEN_BYTES` token.
const COOKIE_VALUE_LEN: usize = 43;

/// One live session (private): hashes only.
struct WebSessionRecord {
    token_hash: [u8; 32],
    credential_hash: [u8; 32],
    created: Instant,
    last_used: Instant,
}

impl WebSessionRecord {
    fn is_live(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.last_used) < Duration::from_millis(WEB_SESSION_IDLE_MS)
            && now.saturating_duration_since(self.created)
                < Duration::from_millis(WEB_SESSION_ABSOLUTE_MS)
    }
}

/// Live web sessions (at most `MAX_WEB_SESSIONS`).
#[derive(Default)]
pub struct WebSessionStore {
    records: Vec<WebSessionRecord>,
}

impl fmt::Debug for WebSessionStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WebSessionStore(<redacted>)")
    }
}

/// A freshly issued token (43-char base64url), zeroized on drop; `Debug` redacted.
pub struct IssuedToken(Zeroizing<String>);

impl fmt::Debug for IssuedToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("IssuedToken(<redacted>)")
    }
}

impl IssuedToken {
    /// The cookie value.
    #[must_use]
    pub fn set_cookie_value(&self) -> String {
        self.0.as_str().to_string()
    }
}

/// Whether a validation counts as activity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Touch {
    /// Request-level validation: refreshes the idle time.
    Refresh,
    /// SSE keep-alive re-validation: never refreshes the idle time.
    Keep,
}

/// SHA-256 of `bytes`.
fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

impl WebSessionStore {
    /// Empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Purges expired records; when the store is still full, evicts the least recently used
    /// record of the same `credential_hash` idle for at least `WEB_SESSION_EVICT_IDLE_MS`, or
    /// refuses with [`WebSessionError::TooMany`] when there is none; then stores the token
    /// hash and returns the cookie value. Only called after a verified assertion of that
    /// passkey (a fresh user verification of the same principal).
    ///
    /// # Errors
    ///
    /// [`WebSessionError::TooMany`].
    pub fn create(
        &mut self,
        now: Instant,
        token: [u8; SESSION_TOKEN_BYTES],
        credential_hash: [u8; 32],
    ) -> Result<IssuedToken, WebSessionError> {
        let token = Zeroizing::new(token);
        self.records.retain(|r| r.is_live(now));
        if self.records.len() >= MAX_WEB_SESSIONS {
            let victim = self.idle_record_of(now, &credential_hash);
            match victim {
                Some(index) if index < self.records.len() => {
                    self.records.remove(index);
                }
                _ => return Err(WebSessionError::TooMany),
            }
        }
        self.records.push(WebSessionRecord {
            token_hash: sha256(token.as_slice()),
            credential_hash,
            created: now,
            last_used: now,
        });
        Ok(IssuedToken(Zeroizing::new(b64url_encode(token.as_slice()))))
    }

    /// Index of the record with `token_hash` (every record compared in constant time).
    fn position(&self, token_hash: &[u8; 32]) -> Option<usize> {
        let mut found = None;
        for (index, record) in self.records.iter().enumerate() {
            if bool::from(record.token_hash.ct_eq(token_hash)) && found.is_none() {
                found = Some(index);
            }
        }
        found
    }

    /// Valid ⇔ a record with an equal hash exists, idle for less than
    /// `WEB_SESSION_IDLE_MS` and younger than `WEB_SESSION_ABSOLUTE_MS`. A valid lookup returns
    /// the token hash and, only with [`Touch::Refresh`], sets `last_used = now`; an expired
    /// record is removed.
    #[must_use]
    pub fn validate(
        &mut self,
        now: Instant,
        token_hash: &[u8; 32],
        touch: Touch,
    ) -> Option<[u8; 32]> {
        let index = self.position(token_hash)?;
        let record = self.records.get_mut(index)?;
        if !record.is_live(now) {
            self.records.remove(index);
            return None;
        }
        if touch == Touch::Refresh {
            record.last_used = now;
        }
        Some(record.token_hash)
    }

    /// Whether a record with `token_hash` exists (live, or expired and not yet purged).
    #[must_use]
    pub fn contains(&self, token_hash: &[u8; 32]) -> bool {
        self.position(token_hash).is_some()
    }

    /// Index of the least recently used record of `credential_hash` idle for at least
    /// `WEB_SESSION_EVICT_IDLE_MS` (every record's credential compared in constant time).
    fn idle_record_of(&self, now: Instant, credential_hash: &[u8; 32]) -> Option<usize> {
        let min_idle = Duration::from_millis(WEB_SESSION_EVICT_IDLE_MS);
        let mut victim: Option<(usize, Instant)> = None;
        for (index, record) in self.records.iter().enumerate() {
            let same = bool::from(record.credential_hash.ct_eq(credential_hash));
            let idle = now.saturating_duration_since(record.last_used) >= min_idle;
            let older = victim.is_none_or(|(_, used)| record.last_used < used);
            if same && idle && older {
                victim = Some((index, record.last_used));
            }
        }
        victim.map(|(index, _)| index)
    }

    /// Removes the record (logout); idempotent.
    pub fn remove(&mut self, token_hash: &[u8; 32]) {
        if let Some(index) = self.position(token_hash) {
            self.records.remove(index);
        }
    }

    /// Removes every record whose credential is not in `live` (passkey removal), or all of
    /// them when `live` is `None` (store unreadable).
    pub fn retain_credentials(&mut self, live: Option<&[[u8; 32]]>) {
        match live {
            None => self.records.clear(),
            Some(live) => self.records.retain(|record| {
                live.iter().fold(false, |any, hash| {
                    any | bool::from(hash.ct_eq(&record.credential_hash))
                })
            }),
        }
    }

    /// Removes every record (`soos-remote sessions revoke-all`, GitHub #749) and returns how
    /// many of them were live at `now`.
    pub fn revoke_all(&mut self, now: Instant) -> usize {
        let live = self.records.iter().filter(|r| r.is_live(now)).count();
        self.records.clear();
        live
    }

    /// Number of records (expired ones included until purged).
    #[must_use]
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// No record.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
}

/// Pure. Scans every `cookie` header (several are allowed: HTTP/2 crumbs re-joined by the
/// proxy), splits on `;`, trims optional whitespace; exactly one pair named
/// `SESSION_COOKIE_NAME` across all headers (zero or several ⇒ `None`); its value must be
/// exactly 43 base64url characters decoding to `SESSION_TOKEN_BYTES`. Returns SHA-256 of the
/// decoded token.
#[must_use]
pub fn session_token_hash(headers: &[(&str, &[u8])]) -> Option<[u8; 32]> {
    let mut found: Option<&str> = None;
    for (name, value) in headers {
        if !name.eq_ignore_ascii_case("cookie") {
            continue;
        }
        let text = std::str::from_utf8(value).ok()?;
        for pair in text.split(';') {
            let pair = pair.trim_matches([' ', '\t']);
            let Some((key, cookie)) = pair.split_once('=') else {
                continue;
            };
            if key == SESSION_COOKIE_NAME {
                if found.is_some() {
                    return None;
                }
                found = Some(cookie);
            }
        }
    }
    let value = found?;
    if value.len() != COOKIE_VALUE_LEN {
        return None;
    }
    let token = Zeroizing::new(b64url_decode(value, SESSION_TOKEN_BYTES).ok()?);
    if token.len() != SESSION_TOKEN_BYTES {
        return None;
    }
    Some(sha256(token.as_slice()))
}

/// `"__Host-soos_session=<token>; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=28800"`.
#[must_use]
pub fn set_cookie_header(token: &IssuedToken) -> String {
    format!(
        "{SESSION_COOKIE_NAME}={}; {SESSION_COOKIE_ATTRIBUTES}; Max-Age={}",
        token.0.as_str(),
        WEB_SESSION_ABSOLUTE_MS / 1000
    )
}

/// `"__Host-soos_session=; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=0"`.
#[must_use]
pub fn clear_cookie_header() -> String {
    format!("{SESSION_COOKIE_NAME}=; {SESSION_COOKIE_ATTRIBUTES}; Max-Age=0")
}

/// Session refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WebSessionError {
    /// `429 too_many_sessions`.
    #[error("too many web sessions")]
    TooMany,
}
