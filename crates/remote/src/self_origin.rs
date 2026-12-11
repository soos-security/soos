//! Self-origin refusal of the tailnet path (security review 2026-11-10, RIDN-01, GitHub #601).
//!
//! In kernel-TUN mode `tailscaled` also accepts connections that a process of the PC itself
//! opens to the node's own tailnet address, port 443, and stamps the node owner's login on
//! them. A second local account, a service account or a host-network container would then be
//! classified as the owner's tailnet caller. `tailscale serve` sets `X-Forwarded-For` to the
//! connection's source address, so a tailnet request whose forwarded source is one of the
//! host's own addresses comes from the PC itself and is refused on every route.
//!
//! The host's addresses are read at request time from the interface list (`getifaddrs`),
//! behind a cache of `SELF_ADDRESS_CACHE_MS`, so an address added later (a renumbered node,
//! the IPv6 address) is covered within that window; no list is ever written by setup
//! (review caveat G201-01). An enumeration failure fails closed. A tailnet request without
//! `X-Forwarded-For` is a direct client of the `0600` socket (the owner) and is not refused:
//! Serve always sets the header.

use core::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::{FORWARDED_FOR_HEADER, MAX_SELF_ADDRESSES};

/// Failure to list the host's own addresses; every variant fails closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SelfAddressError {
    /// `getifaddrs` (or an injected source) failed.
    #[error("interface enumeration failed")]
    Enumeration,
    /// More than `MAX_SELF_ADDRESSES` addresses: the list is not trusted.
    #[error("too many interface addresses")]
    TooMany,
}

/// Refusal of a tailnet request by its forwarded source address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OriginError {
    /// The forwarded source is one of the host's own addresses (or loopback / unspecified).
    #[error("tailnet request from the host itself")]
    SelfOrigin,
    /// `X-Forwarded-For` is repeated, a list, or not one IP address.
    #[error("forwarded source malformed")]
    Malformed,
    /// The host's addresses could not be listed (fail closed).
    #[error("own addresses unavailable")]
    Unavailable,
}

/// Source of the host's own addresses. Production: [`system_self_addresses`].
pub type SelfAddressSource = Arc<dyn Fn() -> Result<Vec<IpAddr>, SelfAddressError> + Send + Sync>;

/// The production source: every IPv4 and IPv6 address of every interface (`getifaddrs`,
/// nix `net` feature, safe API). More than `MAX_SELF_ADDRESSES` addresses fails closed.
///
/// # Errors
///
/// [`SelfAddressError`].
pub fn system_self_addresses() -> Result<Vec<IpAddr>, SelfAddressError> {
    let interfaces = nix::ifaddrs::getifaddrs().map_err(|_| SelfAddressError::Enumeration)?;
    let mut list = Vec::new();
    for interface in interfaces {
        let Some(address) = interface.address else {
            continue;
        };
        let ip = if let Some(v4) = address.as_sockaddr_in() {
            IpAddr::V4(v4.ip())
        } else if let Some(v6) = address.as_sockaddr_in6() {
            IpAddr::V6(v6.ip())
        } else {
            continue;
        };
        if list.len() >= MAX_SELF_ADDRESSES {
            return Err(SelfAddressError::TooMany);
        }
        list.push(ip);
    }
    Ok(list)
}

/// Optional whitespace (SP / HTAB) trimmed from both ends of a raw header value.
fn trim_ows(value: &[u8]) -> &[u8] {
    let is_ows = |b: &u8| *b == b' ' || *b == b'\t';
    let start = value.iter().position(|b| !is_ows(b)).unwrap_or(value.len());
    let end = value
        .iter()
        .rposition(|b| !is_ows(b))
        .map_or(start, |p| p.saturating_add(1));
    value.get(start..end.max(start)).unwrap_or_default()
}

/// An IPv4-mapped IPv6 address in its IPv4 form; anything else unchanged.
fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        IpAddr::V4(_) => ip,
    }
}

/// Pure. The forwarded source address of a request: `None` without `X-Forwarded-For` (names
/// compared ASCII-case-insensitively); otherwise exactly one header whose OWS-trimmed value
/// parses as one `IpAddr` (no list, port, brackets or zone), IPv4-mapped IPv6 returned as IPv4.
///
/// # Errors
///
/// [`OriginError::Malformed`].
pub fn forwarded_source(headers: &[(&str, &[u8])]) -> Result<Option<IpAddr>, OriginError> {
    let mut values = headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case(FORWARDED_FOR_HEADER))
        .map(|(_, value)| *value);
    let Some(raw) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() {
        return Err(OriginError::Malformed);
    }
    std::str::from_utf8(trim_ows(raw))
        .ok()
        .and_then(|text| text.parse::<IpAddr>().ok())
        .map(|ip| Some(canonical(ip)))
        .ok_or(OriginError::Malformed)
}

/// Pure over `own` (called at most once, and only when `X-Forwarded-For` is present and
/// valid). Order: (1) no header → `Ok` (a direct client of the `0600` socket); (2) malformed
/// → [`OriginError::Malformed`]; (3) loopback or unspecified → [`OriginError::SelfOrigin`];
/// (4) `own` fails → [`OriginError::Unavailable`] (fail closed); (5) the source is one of
/// `own` (compared in canonical form) → [`OriginError::SelfOrigin`]; (6) `Ok`.
///
/// # Errors
///
/// [`OriginError`].
pub fn check_tailnet_origin(
    headers: &[(&str, &[u8])],
    own: impl FnOnce() -> Result<Arc<[IpAddr]>, SelfAddressError>,
) -> Result<(), OriginError> {
    let Some(source) = forwarded_source(headers)? else {
        return Ok(());
    };
    if source.is_loopback() || source.is_unspecified() {
        return Err(OriginError::SelfOrigin);
    }
    let own = own().map_err(|_| OriginError::Unavailable)?;
    if own.iter().any(|candidate| canonical(*candidate) == source) {
        return Err(OriginError::SelfOrigin);
    }
    Ok(())
}

/// Request-time cache of the host's own addresses.
pub struct SelfAddressCache {
    source: SelfAddressSource,
    ttl: Duration,
    cached: Mutex<Option<(Instant, Arc<[IpAddr]>)>>,
}

impl std::fmt::Debug for SelfAddressCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SelfAddressCache")
            .field("ttl", &self.ttl)
            .finish_non_exhaustive()
    }
}

impl SelfAddressCache {
    /// A cache over `source`, valid `ttl` after each successful read.
    #[must_use]
    pub fn new(source: SelfAddressSource, ttl: Duration) -> Self {
        Self {
            source,
            ttl,
            cached: Mutex::new(None),
        }
    }

    /// The host's addresses at `now`: the cached list while younger than the lifetime,
    /// otherwise a fresh read (the mutex serializes reads). A failure is never cached.
    ///
    /// # Errors
    ///
    /// [`SelfAddressError`].
    pub fn addresses(&self, now: Instant) -> Result<Arc<[IpAddr]>, SelfAddressError> {
        let mut cached = self.cached.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((read_at, list)) = cached.as_ref() {
            if now.saturating_duration_since(*read_at) < self.ttl && now >= *read_at {
                return Ok(Arc::clone(list));
            }
        }
        *cached = None;
        let list = (self.source)()?;
        if list.len() > MAX_SELF_ADDRESSES {
            return Err(SelfAddressError::TooMany);
        }
        let list: Arc<[IpAddr]> = Arc::from(list);
        *cached = Some((now, Arc::clone(&list)));
        Ok(list)
    }
}
