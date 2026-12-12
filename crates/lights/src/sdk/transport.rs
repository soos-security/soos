//! Blocking loopback-only transport (spec §3.3 "Transport"): `std::net::TcpStream`, a fixed
//! loopback address, connect and I/O timeouts, and an absolute reply deadline that covers
//! every read of a reply (header, body and skipped unsolicited packets).
//!
//! Phase 2 (TDD Red) skeleton.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream};

use super::codec::{CodecError, Controller};

/// The default OpenRGB SDK port.
pub const DEFAULT_PORT: u16 = 6742;
/// `connect_timeout`.
pub const CONNECT_TIMEOUT_MS: u64 = 500;
/// Read and write timeout of each socket operation.
pub const IO_TIMEOUT_MS: u64 = 1000;
/// Absolute deadline of a reply, from the send.
pub const REPLY_TIMEOUT_MS: u64 = 2000;
/// Unsolicited packets (id 100) skipped per wait; one more fails the wait.
pub const MAX_SKIPPED_PACKETS: usize = 16;

/// Where the OpenRGB server listens: always loopback; only the port and the family vary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    /// The TCP port, `1..=65535`.
    pub port: u16,
    /// `::1` instead of `127.0.0.1`.
    pub ipv6: bool,
}

impl Endpoint {
    /// The loopback socket address of this endpoint ([`loopback_addr`]).
    #[must_use]
    pub fn socket_addr(&self) -> SocketAddr {
        loopback_addr(self.port, self.ipv6)
    }
}

/// The loopback address builder: `SocketAddr::new(Ipv4Addr::LOCALHOST | Ipv6Addr::LOCALHOST,
/// port)`. The only source of a connect address in the crate.
#[must_use]
pub fn loopback_addr(_port: u16, _ipv6: bool) -> SocketAddr {
    SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0))
}

/// A transport or server error. Every one of them is a device error for a driver.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SdkError {
    /// The connect failed or timed out.
    #[error("openrgb connect failed")]
    Connect,
    /// A reply did not arrive before its absolute deadline.
    #[error("openrgb reply timed out")]
    Timeout,
    /// The server closed the connection.
    #[error("openrgb connection closed")]
    Closed,
    /// Any other I/O error.
    #[error("openrgb I/O error")]
    Io,
    /// More than [`MAX_SKIPPED_PACKETS`] unsolicited packets before a reply.
    #[error("openrgb too many unsolicited packets")]
    TooManyUnsolicited,
    /// The negotiated version is below 3.
    #[error("openrgb protocol version unsupported")]
    UnsupportedProtocol,
    /// A codec refusal.
    #[error("openrgb codec refusal: {0}")]
    Codec(CodecError),
}

/// One connection to the server.
#[derive(Debug)]
pub struct Connection {
    stream: TcpStream,
}

impl Connection {
    /// Connects to the loopback endpoint with [`CONNECT_TIMEOUT_MS`], sets the I/O timeouts
    /// and `TCP_NODELAY`.
    ///
    /// # Errors
    /// [`SdkError::Connect`].
    pub fn connect(_endpoint: &Endpoint) -> Result<Self, SdkError> {
        Err(SdkError::Io)
    }

    /// Sends `REQUEST_PROTOCOL_VERSION` (client maximum 4), reads the reply, sends
    /// `SET_CLIENT_NAME`, and returns `min(server, 4)`.
    ///
    /// # Errors
    /// [`SdkError::UnsupportedProtocol`] below 3, or a transport error.
    pub fn negotiate(&mut self) -> Result<u32, SdkError> {
        let _ = &self.stream;
        Err(SdkError::Io)
    }

    /// `REQUEST_CONTROLLER_COUNT`, bounded by `MAX_CONTROLLERS`.
    ///
    /// # Errors
    /// A transport or codec error.
    pub fn controller_count(&mut self) -> Result<u32, SdkError> {
        Err(SdkError::Io)
    }

    /// `REQUEST_CONTROLLER_DATA` for one device, parsed.
    ///
    /// # Errors
    /// A transport or codec error.
    pub fn controller(
        &mut self,
        _device_index: u32,
        _protocol: u32,
    ) -> Result<Controller, SdkError> {
        Err(SdkError::Io)
    }

    /// Writes one encoded packet (no reply expected).
    ///
    /// # Errors
    /// A transport error.
    pub fn send(&mut self, _packet: &[u8]) -> Result<(), SdkError> {
        Err(SdkError::Io)
    }
}
