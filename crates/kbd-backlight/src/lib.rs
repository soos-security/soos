//! UPower keyboard backlight client of `soos-lights` (GitHub #743 Part 5, architect spec
//! `AI/architect_spec_intruder_alarm.md` §5.2): a minimal **blocking** D-Bus client (SASL
//! `EXTERNAL`, the method-call/reply subset) on the pinned system bus socket, the UPower
//! `org.freedesktop.UPower.KbdBacklight` adapter [`UPowerKbd`], the [`KbdBus`] seam, and a
//! scripted fake bus behind the dev-only feature `fake-bus`.
//!
//! No Tokio, no async, no other D-Bus crate: `thiserror` and `nix` only.

#![forbid(unsafe_code)]

mod client;
#[cfg(feature = "fake-bus")]
pub mod fake_bus;
mod sasl;
pub mod wire;

pub use client::UPowerKbd;

/// The pinned system bus socket (never `DBUS_SYSTEM_BUS_ADDRESS`; the same address as
/// `soos_locate::SYSTEM_BUS_ADDRESS` and the others, as a path).
pub const SYSTEM_BUS_SOCKET: &str = "/run/dbus/system_bus_socket";
/// The UPower bus name.
pub const UPOWER_NAME: &str = "org.freedesktop.UPower";
/// The UPower manager object.
pub const UPOWER_PATH: &str = "/org/freedesktop/UPower";
/// The UPower manager interface.
pub const UPOWER_IFACE: &str = "org.freedesktop.UPower";
/// The keyboard backlight interface.
pub const KBD_IFACE: &str = "org.freedesktop.UPower.KbdBacklight";
/// The legacy object (UPower without `EnumerateKbdBacklights`) and the prefix of every
/// accepted backlight path.
pub const KBD_PATH_PREFIX: &str = "/org/freedesktop/UPower/KbdBacklight";
/// Most backlights handled (a longer `ao` is refused as a whole).
pub const MAX_BACKLIGHTS: usize = 8;
/// Largest accepted maximum level (UPower reports sysfs `max_brightness`; real values are
/// 1–255).
pub const MAX_LEVEL: i32 = 65_535;
/// Absolute deadline of one call, from the send to the matching reply (skipped messages
/// included).
pub const CALL_TIMEOUT_MS: u64 = 500;
/// Absolute deadline of the connect, the SASL handshake and `Hello` together.
pub const CONNECT_TIMEOUT_MS: u64 = 500;
/// Largest **matched reply** kept in memory (fixed header + header fields + padding + body).
pub const MAX_MESSAGE_BYTES: usize = 65_536;
/// Most bytes of unsolicited messages discarded while waiting for one reply (streamed through
/// a fixed buffer, never allocated); over it the call is `Protocol`.
pub const MAX_SKIPPED_BYTES: u64 = 1_048_576;
/// Size of the fixed stack buffer used to discard skipped bodies.
pub const DISCARD_BUFFER_BYTES: usize = 4_096;
/// Largest header-field array.
pub const MAX_HEADER_FIELDS_BYTES: usize = 4_096;
/// Largest SASL line, CRLF included.
pub const MAX_SASL_LINE_BYTES: usize = 512;
/// Longest object path or string accepted from the bus.
pub const MAX_NAME_BYTES: usize = 255;

/// A validated backlight object path: `KBD_PATH_PREFIX` itself, or `KBD_PATH_PREFIX/<elem>`
/// with one element of `[A-Za-z0-9_]+`; at most `MAX_NAME_BYTES`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BacklightPath(String);

impl BacklightPath {
    /// Validates a backlight path.
    ///
    /// # Errors
    /// [`KbdError::Protocol`] on any violation.
    pub fn parse(s: &str) -> Result<Self, KbdError> {
        if s.len() > MAX_NAME_BYTES {
            return Err(KbdError::Protocol);
        }
        if s == KBD_PATH_PREFIX {
            return Ok(Self(s.to_owned()));
        }
        let element = s
            .strip_prefix(KBD_PATH_PREFIX)
            .and_then(|rest| rest.strip_prefix('/'))
            .ok_or(KbdError::Protocol)?;
        if element.is_empty()
            || !element
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(KbdError::Protocol);
        }
        Ok(Self(s.to_owned()))
    }

    /// The path.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The element after the prefix (`""` for the legacy path); printed by `probe kbd-list`
    /// only.
    #[must_use]
    pub fn suffix(&self) -> &str {
        self.0
            .strip_prefix(KBD_PATH_PREFIX)
            .and_then(|rest| rest.strip_prefix('/'))
            .unwrap_or("")
    }
}

/// A bus or UPower failure. The error name and message text of the bus never leave the
/// crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KbdError {
    /// Socket missing, connect refused (a connect over its deadline is `Timeout`).
    #[error("system bus unavailable")]
    BusUnavailable,
    /// SASL `REJECTED` / `ERROR` / a bad line.
    #[error("system bus refused the client")]
    Auth,
    /// A deadline passed.
    #[error("bus call timed out")]
    Timeout,
    /// `ServiceUnknown`, `NameHasNoOwner`.
    #[error("upower unavailable")]
    ServiceUnavailable,
    /// `UnknownObject`, `UnknownMethod`, `UnknownInterface`.
    #[error("no such backlight")]
    NoSuchObject,
    /// `AccessDenied`, `AuthFailed`, `InteractiveAuthorizationRequired`.
    #[error("backlight change not allowed")]
    Denied,
    /// Any other error reply (`GeneralError` …).
    #[error("upower call failed")]
    Failed,
    /// Malformed, over a bound (reply or skipped bytes), wrong signature, `UNIX_FDS`.
    #[error("bus protocol error")]
    Protocol,
    /// The connection is closed or unusable.
    #[error("bus connection closed")]
    Closed,
}

/// The seam `soos-lights` drives (the production [`UPowerKbd`], or a test double).
pub trait KbdBus: Send {
    /// `EnumerateKbdBacklights`; on `NoSuchObject` (older UPower) the legacy path is returned
    /// iff its `GetMaxBrightness` answers. An empty `ao` is empty (no legacy probe).
    ///
    /// # Errors
    /// [`KbdError`].
    fn backlights(&mut self) -> Result<Vec<BacklightPath>, KbdError>;
    /// `GetMaxBrightness` (`1..=MAX_LEVEL`, else `Protocol`).
    ///
    /// # Errors
    /// [`KbdError`].
    fn max_brightness(&mut self, p: &BacklightPath) -> Result<i32, KbdError>;
    /// `GetBrightness` (`0..=MAX_LEVEL`, else `Protocol`).
    ///
    /// # Errors
    /// [`KbdError`].
    fn brightness(&mut self, p: &BacklightPath) -> Result<i32, KbdError>;
    /// `SetBrightness`; a level outside `0..=MAX_LEVEL` is `Protocol` with nothing sent.
    ///
    /// # Errors
    /// [`KbdError`].
    fn set_brightness(&mut self, p: &BacklightPath, level: i32) -> Result<(), KbdError>;
}
