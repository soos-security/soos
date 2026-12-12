//! Blocking loopback-only transport (spec §3.3 "Transport"): `std::net::TcpStream`, a fixed
//! loopback address, connect and I/O timeouts, and an absolute reply deadline that covers
//! every read of a reply (header, body and skipped unsolicited packets).

use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use super::codec::{
    encode_request_controller_count, encode_request_controller_data,
    encode_request_protocol_version, encode_set_client_name, negotiate_version, parse_controller,
    parse_controller_count, parse_u32_reply, CodecError, Controller, Header, CLIENT_PROTOCOL_MAX,
    HEADER_LEN, PKT_DEVICE_LIST_UPDATED, PKT_REQUEST_CONTROLLER_COUNT, PKT_REQUEST_CONTROLLER_DATA,
    PKT_REQUEST_PROTOCOL_VERSION,
};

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
pub fn loopback_addr(port: u16, ipv6: bool) -> SocketAddr {
    let ip = if ipv6 {
        IpAddr::V6(Ipv6Addr::LOCALHOST)
    } else {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    };
    SocketAddr::new(ip, port)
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
    /// A reply whose packet id or device index is not the request's (never skipped).
    #[error("openrgb unexpected reply")]
    Unexpected,
}

impl SdkError {
    /// Whether the error leaves the stream desynchronized: every transport or framing error.
    /// Only a codec refusal of a complete body keeps the connection usable.
    #[must_use]
    pub fn desyncs(&self) -> bool {
        !matches!(self, Self::Codec(_) | Self::UnsupportedProtocol)
    }
}

/// What a driver's write confirmation saw (spec §3.3, auditor constraint C15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unsolicited {
    /// No unsolicited packet.
    Nothing,
    /// The server sent `DEVICE_LIST_UPDATED`: device indices may have shifted.
    DeviceListUpdated,
}

/// One connection to the server.
#[derive(Debug)]
pub struct Connection {
    stream: TcpStream,
    /// An optional absolute limit that clips every operation (the restore deadline).
    limit: Option<Instant>,
    /// Set after any transport or framing error: the stream is desynchronized.
    broken: bool,
    /// A `DEVICE_LIST_UPDATED` was skipped since the last [`Connection::take_list_updated`].
    list_updated: bool,
}

fn ms(v: u64) -> Duration {
    Duration::from_millis(v)
}

/// `start + ms` without overflow (an unrepresentable instant falls back to `start`, an
/// immediate deadline).
pub(crate) fn later(start: Instant, millis: u64) -> Instant {
    start.checked_add(ms(millis)).unwrap_or(start)
}

/// The earlier of a deadline and an optional limit.
fn clip(deadline: Instant, limit: Option<Instant>) -> Instant {
    limit.map_or(deadline, |l| l.min(deadline))
}

fn map_io(e: &std::io::Error) -> SdkError {
    match e.kind() {
        ErrorKind::TimedOut | ErrorKind::WouldBlock => SdkError::Timeout,
        ErrorKind::ConnectionReset
        | ErrorKind::ConnectionAborted
        | ErrorKind::BrokenPipe
        | ErrorKind::UnexpectedEof
        | ErrorKind::NotConnected => SdkError::Closed,
        _ => SdkError::Io,
    }
}

impl Connection {
    /// Connects to the loopback endpoint with [`CONNECT_TIMEOUT_MS`], sets the I/O timeouts
    /// and `TCP_NODELAY`.
    ///
    /// # Errors
    /// [`SdkError::Connect`].
    pub fn connect(endpoint: &Endpoint) -> Result<Self, SdkError> {
        Self::connect_until(endpoint, None)
    }

    /// [`Connection::connect`], with every later operation clipped to `limit`.
    ///
    /// # Errors
    /// [`SdkError::Connect`], or [`SdkError::Timeout`] when the limit has passed.
    pub fn connect_until(endpoint: &Endpoint, limit: Option<Instant>) -> Result<Self, SdkError> {
        let now = Instant::now();
        let deadline = clip(later(now, CONNECT_TIMEOUT_MS), limit);
        let timeout = deadline.saturating_duration_since(now);
        if timeout.is_zero() {
            return Err(SdkError::Timeout);
        }
        let stream = TcpStream::connect_timeout(&endpoint.socket_addr(), timeout)
            .map_err(|_| SdkError::Connect)?;
        stream.set_nodelay(true).map_err(|_| SdkError::Connect)?;
        stream
            .set_read_timeout(Some(ms(IO_TIMEOUT_MS)))
            .map_err(|_| SdkError::Connect)?;
        stream
            .set_write_timeout(Some(ms(IO_TIMEOUT_MS)))
            .map_err(|_| SdkError::Connect)?;
        Ok(Self {
            stream,
            limit,
            broken: false,
            list_updated: false,
        })
    }

    /// Whether a previous error desynchronized the stream (the connection must be discarded).
    #[must_use]
    pub fn is_broken(&self) -> bool {
        self.broken
    }

    /// Whether a `DEVICE_LIST_UPDATED` was skipped while waiting for a reply since the last
    /// call (device indices may have shifted); clears the flag.
    pub fn take_list_updated(&mut self) -> bool {
        std::mem::take(&mut self.list_updated)
    }

    /// Records a desynchronizing error.
    fn fail<T>(&mut self, e: SdkError) -> Result<T, SdkError> {
        if e.desyncs() {
            self.broken = true;
        }
        Err(e)
    }

    /// Writes all of `bytes`, each write bounded by [`IO_TIMEOUT_MS`] and the limit.
    fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), SdkError> {
        if self.broken {
            return Err(SdkError::Closed);
        }
        let now = Instant::now();
        let deadline = clip(later(now, IO_TIMEOUT_MS), self.limit);
        let timeout = deadline.saturating_duration_since(now);
        if timeout.is_zero() {
            return self.fail(SdkError::Timeout);
        }
        if self.stream.set_write_timeout(Some(timeout)).is_err() {
            return self.fail(SdkError::Io);
        }
        match self.stream.write_all(bytes) {
            Ok(()) => Ok(()),
            Err(e) => self.fail(map_io(&e)),
        }
    }

    /// Fills `buf` before `deadline`: each read's timeout is the remaining time; a remaining
    /// time of zero is a timeout (never `set_read_timeout(Some(ZERO))`).
    fn read_until(&mut self, buf: &mut [u8], deadline: Instant) -> Result<(), SdkError> {
        let mut done = 0usize;
        while let Some(rest) = buf.get_mut(done..) {
            if rest.is_empty() {
                break;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(SdkError::Timeout);
            }
            self.stream
                .set_read_timeout(Some(remaining))
                .map_err(|_| SdkError::Io)?;
            match self.stream.read(rest) {
                Ok(0) => return Err(SdkError::Closed),
                Ok(n) => done = done.saturating_add(n),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {}
                Err(e) => return Err(map_io(&e)),
            }
        }
        Ok(())
    }

    /// Reads one header and body before `deadline`.
    fn read_packet(&mut self, deadline: Instant) -> Result<(Header, Vec<u8>), SdkError> {
        let mut head = [0u8; HEADER_LEN];
        self.read_until(&mut head, deadline)?;
        let header = Header::decode(&head).map_err(SdkError::Codec)?;
        let len = usize::try_from(header.data_size).map_err(|_| SdkError::Io)?;
        let mut body = vec![0u8; len];
        self.read_until(&mut body, deadline)?;
        Ok((header, body))
    }

    /// Sends a request and waits for its reply under one absolute deadline of
    /// [`REPLY_TIMEOUT_MS`] from the send (clipped to the limit), which covers the header, the
    /// body and every skipped `DEVICE_LIST_UPDATED` (at most [`MAX_SKIPPED_PACKETS`]). The
    /// reply must carry the request's packet id and, when given, its device index.
    fn request(
        &mut self,
        packet: &[u8],
        packet_id: u32,
        device_index: Option<u32>,
    ) -> Result<Vec<u8>, SdkError> {
        self.request_counted(packet, packet_id, device_index)
            .map(|(body, _)| body)
    }

    /// [`Connection::request`], also returning how many `DEVICE_LIST_UPDATED` were skipped.
    fn request_counted(
        &mut self,
        packet: &[u8],
        packet_id: u32,
        device_index: Option<u32>,
    ) -> Result<(Vec<u8>, usize), SdkError> {
        self.write_bytes(packet)?;
        let deadline = clip(later(Instant::now(), REPLY_TIMEOUT_MS), self.limit);
        let mut skipped = 0usize;
        loop {
            let (header, body) = match self.read_packet(deadline) {
                Ok(p) => p,
                Err(e) => {
                    // Nothing after a header refusal, a short read or the deadline can be
                    // trusted: the stream is desynchronized whatever the error (C5).
                    self.broken = true;
                    return Err(e);
                }
            };
            if header.packet_id == PKT_DEVICE_LIST_UPDATED {
                self.list_updated = true;
                skipped = skipped.saturating_add(1);
                if skipped > MAX_SKIPPED_PACKETS {
                    return self.fail(SdkError::TooManyUnsolicited);
                }
                continue;
            }
            if header.packet_id != packet_id
                || device_index.is_some_and(|d| d != header.device_index)
            {
                return self.fail(SdkError::Unexpected);
            }
            return Ok((body, skipped));
        }
    }

    /// Sends `REQUEST_PROTOCOL_VERSION` (client maximum 4), reads the reply, sends
    /// `SET_CLIENT_NAME`, and returns `min(server, 4)`.
    ///
    /// # Errors
    /// [`SdkError::UnsupportedProtocol`] below 3, or a transport error.
    pub fn negotiate(&mut self) -> Result<u32, SdkError> {
        let body = self.request(
            &encode_request_protocol_version(CLIENT_PROTOCOL_MAX),
            PKT_REQUEST_PROTOCOL_VERSION,
            None,
        )?;
        let server = parse_u32_reply(&body).map_err(SdkError::Codec)?;
        let version = negotiate_version(server).map_err(|_| SdkError::UnsupportedProtocol)?;
        self.write_bytes(&encode_set_client_name())?;
        Ok(version)
    }

    /// `REQUEST_CONTROLLER_COUNT`, bounded by `MAX_CONTROLLERS`.
    ///
    /// # Errors
    /// A transport or codec error.
    pub fn controller_count(&mut self) -> Result<u32, SdkError> {
        let body = self.request(
            &encode_request_controller_count(),
            PKT_REQUEST_CONTROLLER_COUNT,
            None,
        )?;
        parse_controller_count(&body).map_err(SdkError::Codec)
    }

    /// `REQUEST_CONTROLLER_DATA` for one device, parsed.
    ///
    /// # Errors
    /// A transport or codec error.
    pub fn controller(&mut self, device_index: u32, protocol: u32) -> Result<Controller, SdkError> {
        let body = self.request(
            &encode_request_controller_data(device_index, protocol),
            PKT_REQUEST_CONTROLLER_DATA,
            Some(device_index),
        )?;
        parse_controller(&body, protocol).map_err(SdkError::Codec)
    }

    /// Writes one encoded packet (no reply expected).
    ///
    /// # Errors
    /// A transport error.
    pub fn send(&mut self, packet: &[u8]) -> Result<(), SdkError> {
        self.write_bytes(packet)
    }

    /// The write confirmation of a driver after each frame: a `REQUEST_PROTOCOL_VERSION` round
    /// trip (the cheapest request with a reply; it re-sends the same client maximum, so the
    /// server keeps the negotiated version). OpenRGB never replies to `UPDATELEDS` or
    /// `UPDATEMODE` and closes the connection on a refused one; without a reply, the close is
    /// only seen on a later write, after frames were lost. The reply proves the server
    /// processed every earlier packet of this connection. It measures nothing and changes no
    /// pattern (spec §3.4 "No device-rate measurement"). A `DEVICE_LIST_UPDATED` seen while
    /// waiting is reported (auditor constraint C15).
    ///
    /// # Errors
    /// A transport error (the connection is then discarded).
    pub fn confirm(&mut self) -> Result<Unsolicited, SdkError> {
        let (_, skipped) = self.request_counted(
            &encode_request_protocol_version(CLIENT_PROTOCOL_MAX),
            PKT_REQUEST_PROTOCOL_VERSION,
            None,
        )?;
        Ok(if skipped > 0 {
            Unsolicited::DeviceListUpdated
        } else {
            Unsolicited::Nothing
        })
    }
}
