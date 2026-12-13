//! A scripted fake system bus for tests (spec §5.2 "Fake bus"; feature `fake-bus`, dev-only,
//! never in a production build): binds a `UnixListener` at `dir/bus`, speaks the SASL subset
//! (accepts any `AUTH EXTERNAL`, answers `OK <32 hex>`, then `BEGIN`), answers `Hello`, and
//! serves a [`FakeUpower`] script for the five calls of §5.2. It records every method call it
//! receives (`Hello` included) and counts connections. `std` threads only.
//!
//! Object model: a backlight with suffix `s` lives at `KBD_PATH_PREFIX/s`, the suffix `""` at
//! the legacy `KBD_PATH_PREFIX`. `EnumerateKbdBacklights` answers every backlight path in
//! script order (`Supported`) or the error `org.freedesktop.DBus.Error.UnknownMethod`
//! (`UnknownMethod`). A call on an unknown backlight path answers
//! `org.freedesktop.DBus.Error.UnknownObject`. With `present: false`, every UPower call
//! answers `org.freedesktop.DBus.Error.ServiceUnknown`. `SetBrightness(l)` stores `l` (any
//! value; the fake does not clamp) and answers an empty reply; `GetBrightness` answers the
//! stored level (or `level_after_set` once set); `GetMaxBrightness` answers `max`.
//!
//! Timing (auditor constraint 13): every connection is read with blocking reads, and a call
//! is timestamped as soon as it is fully read, before any scripted delay. The scripted
//! delays apply before every answer, error answers included. Sleeps are taken in slices of
//! at most 20 ms that check the stop flag, so dropping the bus never waits for a delay; the
//! connection threads are detached and end within one slice.

use std::collections::{HashMap, HashSet};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::{KBD_PATH_PREFIX, UPOWER_PATH};

/// One backlight of the script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeBacklight {
    /// The element after `KBD_PATH_PREFIX/` (`""` = the legacy path itself).
    pub suffix: String,
    /// The `GetMaxBrightness` answer.
    pub max: i32,
    /// The current level (`GetBrightness`), changed by `SetBrightness`.
    pub level: i32,
}

impl FakeBacklight {
    /// A backlight.
    #[must_use]
    pub fn new(suffix: &str, max: i32, level: i32) -> Self {
        Self {
            suffix: suffix.to_owned(),
            max,
            level,
        }
    }
}

/// How `EnumerateKbdBacklights` answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Enumerate {
    /// The backlight paths (`ao`).
    #[default]
    Supported,
    /// `org.freedesktop.DBus.Error.UnknownMethod` (UPower older than the enumeration).
    UnknownMethod,
}

/// The UPower script.
#[derive(Debug, Clone)]
pub struct FakeUpower {
    /// `false`: every UPower call answers `ServiceUnknown` (`Hello` still answers).
    pub present: bool,
    /// The enumeration behaviour.
    pub enumerate: Enumerate,
    /// The backlights, in enumeration order.
    pub backlights: Vec<FakeBacklight>,
    /// A reply delay per member name (every path; `"Hello"` included).
    pub delays_ms: HashMap<String, u64>,
    /// A reply delay per `(suffix, member)`.
    pub path_delays_ms: HashMap<(String, String), u64>,
    /// An error name answered to the n-th call of a member (1-based, counted per member
    /// across every connection), instead of the normal reply (a failed `SetBrightness`
    /// changes nothing).
    pub errors: HashMap<(String, usize), String>,
    /// An error name answered to every call of a member on one backlight `(suffix, member)`.
    pub path_errors: HashMap<(String, String), String>,
    /// Once a `SetBrightness` reached the backlight with this suffix, its `GetBrightness`
    /// answers this level whatever is set (a backlight that does not take the level).
    pub level_after_set: HashMap<String, i32>,
    /// Unsolicited signals sent before every reply (bus-style `NameAcquired`-like signals).
    pub signals_before_reply: usize,
    /// Garbage bytes (not a D-Bus message) instead of the reply to the n-th method call of
    /// each connection (1-based, `Hello` included).
    pub garbage_after: Option<usize>,
    /// Each connection is closed after it received this many method calls (`Hello`
    /// included), without answering the last one.
    pub close_after: Option<usize>,
}

impl Default for FakeUpower {
    fn default() -> Self {
        Self {
            present: true,
            enumerate: Enumerate::Supported,
            backlights: Vec::new(),
            delays_ms: HashMap::new(),
            path_delays_ms: HashMap::new(),
            errors: HashMap::new(),
            path_errors: HashMap::new(),
            level_after_set: HashMap::new(),
            signals_before_reply: 0,
            garbage_after: None,
            close_after: None,
        }
    }
}

/// One method call received by the fake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallRecord {
    /// When the call was fully read (before any scripted delay).
    pub at: Instant,
    /// The connection ordinal (0-based, in accept order).
    pub conn: usize,
    /// The member (`Hello`, `EnumerateKbdBacklights`, `GetMaxBrightness`, `GetBrightness`,
    /// `SetBrightness`).
    pub member: String,
    /// The object path.
    pub path: String,
    /// The `i` argument of `SetBrightness`.
    pub arg: Option<i32>,
    /// Whether the watched path (see [`FakeBus::watch`]) existed when the call was read.
    pub watched_exists: bool,
}

#[derive(Debug, Default)]
struct State {
    calls: Vec<CallRecord>,
    connections: usize,
    /// Calls received per member, across every connection (the `errors` key).
    per_member: HashMap<String, usize>,
    /// The suffixes whose backlight received a `SetBrightness`.
    set_seen: HashSet<String>,
    /// The path recorded by [`FakeBus::watch`].
    watch: Option<PathBuf>,
}

/// What the bus threads share.
#[derive(Debug)]
struct Shared {
    script: Mutex<FakeUpower>,
    state: Mutex<State>,
    stop: AtomicBool,
}

/// Locks a mutex, recovering the data of a poisoned one (a panicking test thread must not
/// take the fake down with it).
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The longest sleep slice of the bus threads (they check the stop flag between slices).
const SLICE_MS: u64 = 20;
/// The largest method call accepted from the client (the fake closes the connection above).
const MAX_CALL_BYTES: usize = 65_536;
/// The longest SASL line accepted from the client.
const MAX_LINE_BYTES: usize = 1024;
/// The server GUID of the `OK` line.
const GUID: &str = "00112233445566778899aabbccddeeff";

/// The fake bus: a listener thread and one thread per connection; stopped on drop.
#[derive(Debug)]
pub struct FakeBus {
    socket: PathBuf,
    shared: Arc<Shared>,
    accept: Option<JoinHandle<()>>,
}

impl FakeBus {
    /// Starts a fake bus at `dir/bus` with the default script (UPower present, no
    /// backlight).
    #[must_use]
    pub fn start(dir: &Path) -> Self {
        Self::with(dir, FakeUpower::default())
    }

    /// Starts a fake bus at `dir/bus` serving `upower`. A bind failure leaves a bus that
    /// accepts nothing (the client then fails to connect).
    #[must_use]
    pub fn with(dir: &Path, upower: FakeUpower) -> Self {
        let socket = dir.join("bus");
        let shared = Arc::new(Shared {
            script: Mutex::new(upower),
            state: Mutex::new(State::default()),
            stop: AtomicBool::new(false),
        });
        let accept = UnixListener::bind(&socket)
            .and_then(|l| l.set_nonblocking(true).map(|()| l))
            .ok()
            .and_then(|listener| {
                let shared = Arc::clone(&shared);
                thread::Builder::new()
                    .name("fake-bus-accept".to_owned())
                    .spawn(move || accept_loop(&listener, &shared))
                    .ok()
            });
        Self {
            socket,
            shared,
            accept,
        }
    }

    /// The socket path to pass to `UPowerKbd::connect`.
    #[must_use]
    pub fn socket(&self) -> PathBuf {
        self.socket.clone()
    }

    /// Every method call received so far, in arrival order.
    #[must_use]
    pub fn calls(&self) -> Vec<CallRecord> {
        lock(&self.shared.state).calls.clone()
    }

    /// The number of accepted connections.
    #[must_use]
    pub fn connections(&self) -> usize {
        lock(&self.shared.state).connections
    }

    /// The current level of the backlight with this suffix.
    #[must_use]
    pub fn level(&self, suffix: &str) -> Option<i32> {
        lock(&self.shared.script)
            .backlights
            .iter()
            .find(|b| b.suffix == suffix)
            .map(|b| b.level)
    }

    /// Sets the current level of a backlight (a user or a power manager changing it).
    pub fn set_level(&self, suffix: &str, level: i32) {
        if let Some(b) = lock(&self.shared.script)
            .backlights
            .iter_mut()
            .find(|b| b.suffix == suffix)
        {
            b.level = level;
        }
    }

    /// Changes the script.
    pub fn script(&self, f: impl FnOnce(&mut FakeUpower)) {
        f(&mut lock(&self.shared.script));
    }

    /// Records, with each later call, whether `path` exists.
    pub fn watch(&self, path: PathBuf) {
        lock(&self.shared.state).watch = Some(path);
    }
}

impl Drop for FakeBus {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.accept.take() {
            let _ = h.join();
        }
    }
}

fn stopped(shared: &Shared) -> bool {
    shared.stop.load(Ordering::SeqCst)
}

/// Sleeps `ms` in slices that check the stop flag; `false` when stopped.
fn nap(ms: u64, shared: &Shared) -> bool {
    let end = Instant::now()
        .checked_add(Duration::from_millis(ms))
        .unwrap_or_else(Instant::now);
    loop {
        if stopped(shared) {
            return false;
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return true;
        }
        thread::sleep(left.min(Duration::from_millis(SLICE_MS)));
    }
}

fn accept_loop(listener: &UnixListener, shared: &Arc<Shared>) {
    while !stopped(shared) {
        match listener.accept() {
            Ok((stream, _)) => {
                let conn = {
                    let mut st = lock(&shared.state);
                    let conn = st.connections;
                    st.connections = st.connections.saturating_add(1);
                    conn
                };
                let shared = Arc::clone(shared);
                // Detached: it ends within one slice after the stop, or at the peer's close.
                let _ = thread::Builder::new()
                    .name("fake-bus-conn".to_owned())
                    .spawn(move || {
                        let _ = serve(stream, conn, &shared);
                    });
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(5));
            }
            Err(_) => return,
        }
    }
}

/// Fills `buf` with blocking reads (a short read timeout only lets the stop flag be seen);
/// `None` at the end of stream, on an error or at the stop.
fn read_full(s: &mut UnixStream, buf: &mut [u8], shared: &Shared) -> Option<()> {
    let mut done = 0usize;
    while let Some(rest) = buf.get_mut(done..) {
        if rest.is_empty() {
            return Some(());
        }
        match s.read(rest) {
            Ok(0) => return None,
            Ok(n) => done = done.saturating_add(n),
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                ) =>
            {
                if stopped(shared) {
                    return None;
                }
            }
            Err(_) => return None,
        }
    }
    Some(())
}

/// Reads one CRLF line (bounded).
fn read_line(s: &mut UnixStream, shared: &Shared) -> Option<Vec<u8>> {
    let mut line = Vec::new();
    while line.len() < MAX_LINE_BYTES {
        let mut b = [0u8; 1];
        read_full(s, &mut b, shared)?;
        line.extend_from_slice(&b);
        if line.ends_with(b"\r\n") {
            return Some(line);
        }
    }
    None
}

/// One method call as received (little-endian, the client's encoding).
struct Received {
    serial: u32,
    member: String,
    path: String,
    arg: Option<i32>,
}

fn le32(b: &[u8], at: usize) -> Option<u32> {
    let end = at.checked_add(4)?;
    let w: [u8; 4] = b.get(at..end)?.try_into().ok()?;
    Some(u32::from_le_bytes(w))
}

fn align(x: usize, a: usize) -> Option<usize> {
    x.checked_next_multiple_of(a)
}

/// Parses one method call with bounds (`None` closes the connection).
fn parse_call(raw: &[u8]) -> Option<Received> {
    if raw.first() != Some(&b'l') || raw.get(1) != Some(&1) {
        return None;
    }
    let serial = le32(raw, 8)?;
    let fields_len = usize::try_from(le32(raw, 12)?).ok()?;
    let end = fields_len.checked_add(16)?;
    let mut pos = 16usize;
    let (mut member, mut path, mut signature) = (String::new(), String::new(), String::new());
    while pos < end {
        pos = align(pos, 8)?;
        let code = *raw.get(pos)?;
        let sig_len = usize::from(*raw.get(pos.checked_add(1)?)?);
        let sig_start = pos.checked_add(2)?;
        let sig = raw
            .get(sig_start..sig_start.checked_add(sig_len)?)?
            .to_vec();
        pos = sig_start.checked_add(sig_len)?.checked_add(1)?;
        match sig.as_slice() {
            b"s" | b"o" => {
                pos = align(pos, 4)?;
                let len = usize::try_from(le32(raw, pos)?).ok()?;
                let start = pos.checked_add(4)?;
                let text = raw.get(start..start.checked_add(len)?)?;
                let text = String::from_utf8(text.to_vec()).ok()?;
                pos = start.checked_add(len)?.checked_add(1)?;
                match code {
                    1 => path = text,
                    3 => member = text,
                    _ => {}
                }
            }
            b"g" => {
                let len = usize::from(*raw.get(pos)?);
                let start = pos.checked_add(1)?;
                signature =
                    String::from_utf8(raw.get(start..start.checked_add(len)?)?.to_vec()).ok()?;
                pos = start.checked_add(len)?.checked_add(1)?;
            }
            b"u" => pos = align(pos, 4)?.checked_add(4)?,
            _ => return None,
        }
    }
    let body_at = align(end, 8)?;
    let arg = if signature == "i" {
        Some(i32::from_ne_bytes(le32(raw, body_at)?.to_ne_bytes()))
    } else {
        None
    };
    Some(Received {
        serial,
        member,
        path,
        arg,
    })
}

/// A little-endian message under construction (offsets from the message start).
struct Out(Vec<u8>);

impl Out {
    fn pad(&mut self, a: usize) {
        while !self.0.len().is_multiple_of(a) {
            self.0.push(0);
        }
    }

    fn u32(&mut self, v: u32) {
        self.pad(4);
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    fn string(&mut self, s: &str) {
        self.u32(u32::try_from(s.len()).unwrap_or(0));
        self.0.extend_from_slice(s.as_bytes());
        self.0.push(0);
    }

    fn sig(&mut self, s: &str) {
        self.0.push(u8::try_from(s.len()).unwrap_or(0));
        self.0.extend_from_slice(s.as_bytes());
        self.0.push(0);
    }

    fn field_str(&mut self, code: u8, ty: &str, v: &str) {
        self.pad(8);
        self.0.push(code);
        self.sig(ty);
        self.string(v);
    }
}

/// A body (`sig`, bytes from an 8-aligned start) for a reply.
struct Reply {
    error: Option<String>,
    sig: &'static str,
    body: Vec<u8>,
}

/// Encodes a message of type `ty`: `REPLY_SERIAL` for a reply, the given string fields, the
/// error name, the signature, the body.
fn encode(
    ty: u8,
    serial: u32,
    reply_serial: Option<u32>,
    reply: &Reply,
    fields: &[(u8, &str, &str)],
) -> Vec<u8> {
    let mut m = Out(vec![b'l', ty, 0x01, 1]);
    m.u32(u32::try_from(reply.body.len()).unwrap_or(0));
    m.u32(serial);
    m.u32(0);
    for (code, ty, v) in fields {
        m.field_str(*code, ty, v);
    }
    if let Some(rs) = reply_serial {
        m.pad(8);
        m.0.push(5);
        m.sig("u");
        m.u32(rs);
    }
    if let Some(name) = &reply.error {
        m.field_str(4, "s", name);
    }
    if !reply.sig.is_empty() {
        m.pad(8);
        m.0.push(8);
        m.sig("g");
        m.sig(reply.sig);
    }
    let fields_len = u32::try_from(m.0.len().saturating_sub(16)).unwrap_or(0);
    if let Some(slot) = m.0.get_mut(12..16) {
        slot.copy_from_slice(&fields_len.to_le_bytes());
    }
    m.pad(8);
    m.0.extend_from_slice(&reply.body);
    m.0
}

fn body_of(f: impl FnOnce(&mut Out)) -> Vec<u8> {
    let mut o = Out(Vec::new());
    f(&mut o);
    o.0
}

fn error(name: &str) -> Reply {
    Reply {
        error: Some(name.to_owned()),
        sig: "s",
        body: body_of(|o| o.string("fake bus error")),
    }
}

fn int_reply(v: i32) -> Reply {
    Reply {
        error: None,
        sig: "i",
        body: body_of(|o| o.u32(u32::from_ne_bytes(v.to_ne_bytes()))),
    }
}

fn path_of(suffix: &str) -> String {
    if suffix.is_empty() {
        KBD_PATH_PREFIX.to_owned()
    } else {
        format!("{KBD_PATH_PREFIX}/{suffix}")
    }
}

const UNKNOWN_METHOD: &str = "org.freedesktop.DBus.Error.UnknownMethod";
const UNKNOWN_OBJECT: &str = "org.freedesktop.DBus.Error.UnknownObject";
const SERVICE_UNKNOWN: &str = "org.freedesktop.DBus.Error.ServiceUnknown";
const INVALID_ARGS: &str = "org.freedesktop.DBus.Error.InvalidArgs";

/// The answer to one UPower call, computed after the delay (a `SetBrightness` changes the
/// level only here, and only when it succeeds).
fn answer(call: &Received, injected: Option<String>, conn: usize, shared: &Shared) -> Reply {
    if call.member == "Hello" {
        return Reply {
            error: None,
            sig: "s",
            body: body_of(|o| o.string(&format!(":1.{conn}"))),
        };
    }
    let mut script = lock(&shared.script);
    if !script.present {
        return error(SERVICE_UNKNOWN);
    }
    if let Some(name) = injected {
        return error(&name);
    }
    if call.member == "EnumerateKbdBacklights" {
        if call.path != UPOWER_PATH || script.enumerate == Enumerate::UnknownMethod {
            return error(UNKNOWN_METHOD);
        }
        let paths: Vec<String> = script
            .backlights
            .iter()
            .map(|b| path_of(&b.suffix))
            .collect();
        let body = body_of(|o| {
            o.u32(0);
            let start = o.0.len();
            for p in &paths {
                o.string(p);
            }
            let len = u32::try_from(o.0.len().saturating_sub(start)).unwrap_or(0);
            if let Some(slot) = o.0.get_mut(0..4) {
                slot.copy_from_slice(&len.to_le_bytes());
            }
        });
        return Reply {
            error: None,
            sig: "ao",
            body,
        };
    }
    let level_after_set = script.level_after_set.clone();
    let path_errors = script.path_errors.clone();
    let Some(b) = script
        .backlights
        .iter_mut()
        .find(|b| path_of(&b.suffix) == call.path)
    else {
        return error(UNKNOWN_OBJECT);
    };
    if let Some(name) = path_errors.get(&(b.suffix.clone(), call.member.clone())) {
        return error(name);
    }
    match call.member.as_str() {
        "GetMaxBrightness" => int_reply(b.max),
        "GetBrightness" => {
            let after = lock(&shared.state).set_seen.contains(&b.suffix);
            let forced = level_after_set.get(&b.suffix).filter(|_| after).copied();
            int_reply(forced.unwrap_or(b.level))
        }
        "SetBrightness" => match call.arg {
            Some(level) => {
                b.level = level;
                lock(&shared.state).set_seen.insert(b.suffix.clone());
                Reply {
                    error: None,
                    sig: "",
                    body: Vec::new(),
                }
            }
            None => error(INVALID_ARGS),
        },
        _ => error(UNKNOWN_METHOD),
    }
}

/// The SASL subset: the NUL byte, any `AUTH` line answered `OK <guid>`, then lines until
/// `BEGIN`.
fn sasl(s: &mut UnixStream, shared: &Shared) -> Option<()> {
    let mut nul = [0u8; 1];
    read_full(s, &mut nul, shared)?;
    read_line(s, shared)?;
    s.write_all(format!("OK {GUID}\r\n").as_bytes()).ok()?;
    loop {
        if read_line(s, shared)? == b"BEGIN\r\n" {
            return Some(());
        }
    }
}

fn serve(mut s: UnixStream, conn: usize, shared: &Shared) -> Option<()> {
    s.set_nonblocking(false).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(SLICE_MS)))
        .ok()?;
    s.set_write_timeout(Some(Duration::from_secs(2))).ok()?;
    sasl(&mut s, shared)?;
    let mut serial: u32 = 0;
    let mut received = 0usize;
    loop {
        let mut head = [0u8; 16];
        read_full(&mut s, &mut head, shared)?;
        let body_len = usize::try_from(le32(&head, 4)?).ok()?;
        let fields_len = usize::try_from(le32(&head, 12)?).ok()?;
        let total = align(fields_len.checked_add(16)?, 8)?.checked_add(body_len)?;
        if total > MAX_CALL_BYTES {
            return None;
        }
        let mut raw = head.to_vec();
        raw.resize(total, 0);
        read_full(&mut s, raw.get_mut(16..)?, shared)?;
        let at = Instant::now();
        let call = parse_call(&raw)?;
        received = received.saturating_add(1);
        let (injected, delay, signals, garbage, close) = {
            let mut st = lock(&shared.state);
            let watched_exists = st.watch.as_ref().is_some_and(|p| p.exists());
            let n = st.per_member.entry(call.member.clone()).or_insert(0);
            *n = n.saturating_add(1);
            let n = *n;
            st.calls.push(CallRecord {
                at,
                conn,
                member: call.member.clone(),
                path: call.path.clone(),
                arg: call.arg,
                watched_exists,
            });
            drop(st);
            let script = lock(&shared.script);
            let suffix = script
                .backlights
                .iter()
                .find(|b| path_of(&b.suffix) == call.path)
                .map(|b| b.suffix.clone());
            let delay = script
                .delays_ms
                .get(&call.member)
                .copied()
                .unwrap_or(0)
                .max(
                    suffix
                        .and_then(|sfx| script.path_delays_ms.get(&(sfx, call.member.clone())))
                        .copied()
                        .unwrap_or(0),
                );
            (
                script.errors.get(&(call.member.clone(), n)).cloned(),
                delay,
                script.signals_before_reply,
                script.garbage_after == Some(received),
                script.close_after.is_some_and(|c| received >= c),
            )
        };
        if close {
            return None;
        }
        // The scripted delay applies before every answer, error answers included (A-8).
        if !nap(delay, shared) {
            return None;
        }
        if garbage {
            s.write_all(b"garbage!garbage!garbage!").ok()?;
            continue;
        }
        for _ in 0..signals {
            serial = serial.wrapping_add(1);
            let signal = encode(
                4,
                serial,
                None,
                &Reply {
                    error: None,
                    sig: "",
                    body: Vec::new(),
                },
                &[
                    (1, "o", "/org/freedesktop/DBus"),
                    (2, "s", "org.freedesktop.DBus"),
                    (3, "s", "NameAcquired"),
                ],
            );
            s.write_all(&signal).ok()?;
        }
        let reply = answer(&call, injected, conn, shared);
        serial = serial.wrapping_add(1);
        let ty = if reply.error.is_some() { 3 } else { 2 };
        s.write_all(&encode(ty, serial, Some(call.serial), &reply, &[]))
            .ok()?;
    }
}
