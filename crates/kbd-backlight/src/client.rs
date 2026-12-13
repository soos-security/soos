//! The production client [`UPowerKbd`]: one bus connection (spec §5.2 "Connect",
//! "Deadlines", "Values").

use std::io::{self, ErrorKind, Read};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use nix::errno::Errno;
use nix::sys::socket::sockopt::SendTimeout;
use nix::sys::socket::{self, setsockopt, AddressFamily, SockFlag, SockType, UnixAddr};
use nix::sys::time::TimeVal;

use crate::wire::{encode_call, next_serial, read_reply, write_all_until, Body, Call, Expect};
use crate::{
    sasl, BacklightPath, KbdBus, KbdError, CALL_TIMEOUT_MS, CONNECT_TIMEOUT_MS, KBD_PATH_PREFIX,
    MAX_LEVEL,
};

/// A reader over the stream whose every `read` first sets the read timeout to the time left
/// before `until` (never zero: a passed deadline is `TimedOut` without a syscall), and
/// retries an interrupted read with a recomputed remainder.
pub(crate) struct DeadlineReader<'a> {
    stream: &'a UnixStream,
    until: Instant,
}

impl<'a> DeadlineReader<'a> {
    pub(crate) fn new(stream: &'a UnixStream, until: Instant) -> Self {
        Self { stream, until }
    }
}

impl Read for DeadlineReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            let remaining = self.until.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(io::Error::from(ErrorKind::TimedOut));
            }
            self.stream.set_read_timeout(Some(remaining))?;
            let mut reader = self.stream;
            match reader.read(buf) {
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                other => return other,
            }
        }
    }
}

/// `d` as a `timeval`, rounded up to at least 1 µs: a zero `SO_SNDTIMEO` means "no timeout"
/// to Linux, so a sub-microsecond remainder must never truncate to zero.
fn timeval_at_least_1us(d: Duration) -> TimeVal {
    let micros = d
        .as_nanos()
        .div_ceil(1_000)
        .max(1)
        .min(u128::from(u32::MAX));
    let secs = micros.checked_div(1_000_000).unwrap_or(0);
    let usecs = micros.checked_rem(1_000_000).unwrap_or(0);
    TimeVal::new(
        secs.try_into().unwrap_or_default(),
        usecs.try_into().unwrap_or_default(),
    )
}

/// Opens one `AF_UNIX` stream to `path` whose connect waits for backlog room at most until
/// `until` (`SO_SNDTIMEO` set before the connect; Linux `unix_stream_connect`). An
/// interrupted connect is retried on a fresh socket while time remains.
fn open_stream(path: &Path, until: Instant) -> Result<UnixStream, KbdError> {
    let addr = UnixAddr::new(path).map_err(|_| KbdError::BusUnavailable)?;
    loop {
        let remaining = until.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(KbdError::Timeout);
        }
        let fd = socket::socket(
            AddressFamily::Unix,
            SockType::Stream,
            SockFlag::SOCK_CLOEXEC,
            None,
        )
        .map_err(|_| KbdError::BusUnavailable)?;
        setsockopt(&fd, SendTimeout, &timeval_at_least_1us(remaining))
            .map_err(|_| KbdError::BusUnavailable)?;
        match socket::connect(fd.as_raw_fd(), &addr) {
            Ok(()) => return Ok(UnixStream::from(fd)),
            Err(Errno::EAGAIN | Errno::EINPROGRESS | Errno::ETIMEDOUT) => {
                return Err(KbdError::Timeout)
            }
            Err(Errno::EINTR) => {}
            Err(_) => return Err(KbdError::BusUnavailable),
        }
    }
}

/// The production client: one bus connection.
#[derive(Debug)]
pub struct UPowerKbd {
    /// `None` once a `Timeout`, `Protocol` or `Closed` made the connection unusable.
    stream: Option<UnixStream>,
    /// The serial of the last call sent.
    serial: u32,
    deadline: Option<Instant>,
}

impl UPowerKbd {
    /// Connects to `socket`, authenticates as `uid` (SASL EXTERNAL), sends `Hello`, all
    /// within `min(CONNECT_TIMEOUT_MS, budget)`. Production callers pass `SYSTEM_BUS_SOCKET`;
    /// tests pass a fake bus.
    ///
    /// # Errors
    /// [`KbdError::BusUnavailable`], [`KbdError::Timeout`], [`KbdError::Auth`],
    /// [`KbdError::Protocol`], [`KbdError::Closed`].
    pub fn connect(socket: &Path, uid: u32, budget: Duration) -> Result<Self, KbdError> {
        let until = Instant::now()
            .checked_add(budget.min(Duration::from_millis(CONNECT_TIMEOUT_MS)))
            .ok_or(KbdError::Timeout)?;
        let stream = open_stream(socket, until)?;
        sasl::handshake(&stream, uid, until)?;
        let mut client = Self {
            stream: Some(stream),
            serial: 0,
            deadline: Some(until),
        };
        // The unique name of the `Hello` reply is read (bounded) and discarded.
        client.call(&Call::Hello, Expect::Str)?;
        client.deadline = None;
        Ok(client)
    }

    /// Caps every later call at `min(CALL_TIMEOUT_MS, until - now)`; `None` =
    /// `CALL_TIMEOUT_MS` only.
    pub fn set_deadline(&mut self, until: Option<Instant>) {
        self.deadline = until;
    }

    /// One call under its absolute deadline (write, every skipped message and the reply).
    /// A `Timeout`, `Protocol` or `Closed` leaves the connection unusable; an error reply
    /// keeps it in sync.
    fn call(&mut self, call: &Call<'_>, expect: Expect) -> Result<Body, KbdError> {
        let Some(stream) = self.stream.as_ref() else {
            return Err(KbdError::Closed);
        };
        let now = Instant::now();
        let call_until = now
            .checked_add(Duration::from_millis(CALL_TIMEOUT_MS))
            .unwrap_or(now);
        let until = self.deadline.map_or(call_until, |d| d.min(call_until));
        let serial = next_serial(self.serial);
        let bytes = encode_call(call, serial)?;
        let result = if until <= now {
            Err(KbdError::Timeout)
        } else {
            write_all_until(stream, &bytes, until)
                .and_then(|()| read_reply(&mut DeadlineReader::new(stream, until), serial, expect))
        };
        self.serial = serial;
        if matches!(
            result,
            Err(KbdError::Timeout | KbdError::Protocol | KbdError::Closed)
        ) {
            self.stream = None;
        }
        result
    }

    /// An `i` reply in `lo..=MAX_LEVEL`, else `Protocol`.
    fn int_call(&mut self, call: &Call<'_>, lo: i32) -> Result<i32, KbdError> {
        match self.call(call, Expect::Int)? {
            Body::Int(v) if (lo..=MAX_LEVEL).contains(&v) => Ok(v),
            _ => Err(KbdError::Protocol),
        }
    }
}

impl KbdBus for UPowerKbd {
    fn backlights(&mut self) -> Result<Vec<BacklightPath>, KbdError> {
        match self.call(&Call::EnumerateKbdBacklights, Expect::Paths) {
            Ok(Body::Paths(paths)) => paths
                .iter()
                .map(|p| BacklightPath::parse(p))
                .collect::<Result<Vec<_>, _>>(),
            Ok(_) => Err(KbdError::Protocol),
            Err(KbdError::NoSuchObject) => {
                // An older UPower: the legacy object, iff it answers.
                let legacy = BacklightPath::parse(KBD_PATH_PREFIX)?;
                match self.max_brightness(&legacy) {
                    Ok(_) => Ok(vec![legacy]),
                    Err(KbdError::NoSuchObject) => Ok(Vec::new()),
                    Err(e) => Err(e),
                }
            }
            Err(e) => Err(e),
        }
    }

    fn max_brightness(&mut self, p: &BacklightPath) -> Result<i32, KbdError> {
        self.int_call(&Call::GetMaxBrightness(p), 1)
    }

    fn brightness(&mut self, p: &BacklightPath) -> Result<i32, KbdError> {
        self.int_call(&Call::GetBrightness(p), 0)
    }

    fn set_brightness(&mut self, p: &BacklightPath, level: i32) -> Result<(), KbdError> {
        if !(0..=MAX_LEVEL).contains(&level) {
            return Err(KbdError::Protocol);
        }
        match self.call(&Call::SetBrightness(p, level), Expect::Empty)? {
            Body::Empty => Ok(()),
            _ => Err(KbdError::Protocol),
        }
    }
}
