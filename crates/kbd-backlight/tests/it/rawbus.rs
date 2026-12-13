//! A raw scripted bus for the wire and transport contract (K1, K3, K4): a `UnixListener` in
//! a temporary directory, a scripted SASL answer, and per method call a list of byte-level
//! actions written by the test (replies, signals, delays, trickles, floods, close). It never
//! goes through the crate under test.

#![allow(
    dead_code,
    reason = "Shared test helpers used across the contract modules"
)]

use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::dbus::{self, Sent};

/// The 32-hex server GUID of the `OK` line.
pub const GUID: &str = "0123456789abcdef0123456789abcdef";

/// How the server answers the `AUTH` line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sasl {
    /// `OK <guid>\r\n`.
    Ok,
    /// `REJECTED EXTERNAL\r\n`.
    Rejected,
    /// `ERROR\r\n`.
    Error,
    /// An `OK` line of 513 bytes, CRLF included.
    LongLine,
    /// `OK <guid>\n` (no `\r\n`), then the connection is closed.
    NoCrlfThenClose,
    /// Never answers (the connection stays open).
    Silent,
}

/// One scripted action after a method call.
#[derive(Debug, Clone)]
pub enum Act {
    /// Writes these bytes.
    Send(Vec<u8>),
    /// Sleeps.
    Sleep(u64),
    /// Writes these bytes one byte every `ms`.
    Trickle(Vec<u8>, u64),
    /// Writes `chunk` every `ms` until the bus stops or the peer goes away.
    Flood(Vec<u8>, u64),
    /// Closes the connection.
    Close,
    /// Stops reading this connection (the peer's writes eventually block).
    StopReading,
}

#[derive(Debug, Default)]
pub struct Log {
    /// Every byte the client sent before the first message (NUL, AUTH, BEGIN …), per
    /// connection.
    pub sasl: Vec<Vec<u8>>,
    /// Every method call, in arrival order.
    pub calls: Vec<Sent>,
    pub connections: usize,
}

type Handler = dyn Fn(&Sent) -> Vec<Act> + Send + Sync;

pub struct RawBus {
    pub socket: PathBuf,
    pub log: Arc<Mutex<Log>>,
    stop: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
}

/// The `Hello` reply (`s`, our unique name) for the call `serial`.
pub fn hello_reply(serial: u32) -> Vec<u8> {
    dbus::method_return(false, 1, serial, "s", dbus::body_str(false, dbus::OUR_NAME)).encode()
}

/// The default answer: `Hello` gets its reply; every other call gets the `i` reply `level`.
pub fn answer_int(level: i32) -> impl Fn(&Sent) -> Vec<Act> + Send + Sync + 'static {
    move |c: &Sent| {
        if c.member == "Hello" {
            vec![Act::Send(hello_reply(c.serial))]
        } else {
            vec![Act::Send(dbus::reply_i32(false, c.serial, level))]
        }
    }
}

impl RawBus {
    pub fn start(
        dir: &Path,
        sasl: Sasl,
        handler: impl Fn(&Sent) -> Vec<Act> + Send + Sync + 'static,
    ) -> Self {
        let socket = dir.join("bus");
        let listener = UnixListener::bind(&socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        let log = Arc::new(Mutex::new(Log::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let handler: Arc<Handler> = Arc::new(handler);
        let accept = {
            let log = Arc::clone(&log);
            let stop = Arc::clone(&stop);
            thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((s, _)) => {
                            let ordinal = {
                                let mut l = log.lock().unwrap();
                                l.connections += 1;
                                l.sasl.push(Vec::new());
                                l.connections - 1
                            };
                            let (log, stop, handler) =
                                (Arc::clone(&log), Arc::clone(&stop), Arc::clone(&handler));
                            thread::spawn(move || {
                                let _ = serve(s, ordinal, sasl, &log, &stop, handler.as_ref());
                            });
                        }
                        Err(e) if e.kind() == ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => return,
                    }
                }
            })
        };
        Self {
            socket,
            log,
            stop,
            accept: Some(accept),
        }
    }

    pub fn calls(&self) -> Vec<Sent> {
        self.log.lock().unwrap().calls.clone()
    }

    pub fn sasl(&self, conn: usize) -> Vec<u8> {
        self.log.lock().unwrap().sasl[conn].clone()
    }

    pub fn connections(&self) -> usize {
        self.log.lock().unwrap().connections
    }
}

impl Drop for RawBus {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.accept.take() {
            let _ = h.join();
        }
    }
}

/// Reads one byte; `None` on EOF, error or stop.
fn byte(s: &mut UnixStream, stop: &AtomicBool) -> Option<u8> {
    let mut b = [0u8; 1];
    loop {
        if stop.load(Ordering::SeqCst) {
            return None;
        }
        match s.read(&mut b) {
            Ok(0) => return None,
            Ok(_) => return Some(b[0]),
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                ) => {}
            Err(_) => return None,
        }
    }
}

fn read_exact(s: &mut UnixStream, buf: &mut [u8], stop: &AtomicBool) -> Option<()> {
    for slot in buf.iter_mut() {
        *slot = byte(s, stop)?;
    }
    Some(())
}

/// Reads one CRLF-terminated line (bounded), appending every byte to the SASL log.
fn line(s: &mut UnixStream, conn: usize, log: &Mutex<Log>, stop: &AtomicBool) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    while out.len() < 4096 {
        let b = byte(s, stop)?;
        log.lock().unwrap().sasl[conn].push(b);
        out.push(b);
        if out.ends_with(b"\r\n") {
            return Some(out);
        }
    }
    None
}

fn idle(stop: &AtomicBool) {
    while !stop.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(10));
    }
}

fn serve(
    mut s: UnixStream,
    conn: usize,
    sasl: Sasl,
    log: &Mutex<Log>,
    stop: &AtomicBool,
    handler: &Handler,
) -> Option<()> {
    s.set_nonblocking(false).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(20))).ok()?;
    // The NUL byte, then the AUTH line.
    let nul = byte(&mut s, stop)?;
    log.lock().unwrap().sasl[conn].push(nul);
    let _auth = line(&mut s, conn, log, stop)?;
    match sasl {
        Sasl::Ok => s.write_all(format!("OK {GUID}\r\n").as_bytes()).ok()?,
        Sasl::Rejected => s.write_all(b"REJECTED EXTERNAL\r\n").ok()?,
        Sasl::Error => s.write_all(b"ERROR\r\n").ok()?,
        Sasl::LongLine => {
            let mut l = b"OK ".to_vec();
            l.extend(std::iter::repeat_n(b'a', 513 - 5));
            l.extend_from_slice(b"\r\n");
            assert_eq!(l.len(), 513);
            s.write_all(&l).ok()?;
        }
        Sasl::NoCrlfThenClose => {
            s.write_all(format!("OK {GUID}\n").as_bytes()).ok()?;
            return None;
        }
        Sasl::Silent => {
            idle(stop);
            return None;
        }
    }
    if sasl != Sasl::Ok {
        // Keep the connection open: the client must decide on the line alone.
        idle(stop);
        return None;
    }
    // Until BEGIN.
    loop {
        let l = line(&mut s, conn, log, stop)?;
        if l == b"BEGIN\r\n" {
            break;
        }
    }
    loop {
        let mut head = [0u8; 16];
        read_exact(&mut s, &mut head, stop)?;
        let total = dbus::total_len(&head);
        let mut raw = head.to_vec();
        raw.resize(total, 0);
        read_exact(&mut s, &mut raw[16..], stop)?;
        let sent = dbus::parse_call(&raw);
        log.lock().unwrap().calls.push(sent.clone());
        for act in handler(&sent) {
            match act {
                Act::Send(bytes) => s.write_all(&bytes).ok()?,
                Act::Sleep(ms) => thread::sleep(Duration::from_millis(ms)),
                Act::Trickle(bytes, ms) => {
                    for b in bytes {
                        if stop.load(Ordering::SeqCst) {
                            return None;
                        }
                        s.write_all(&[b]).ok()?;
                        thread::sleep(Duration::from_millis(ms));
                    }
                }
                Act::Flood(chunk, ms) => loop {
                    if stop.load(Ordering::SeqCst) {
                        return None;
                    }
                    s.write_all(&chunk).ok()?;
                    thread::sleep(Duration::from_millis(ms));
                },
                Act::Close => return None,
                Act::StopReading => {
                    idle(stop);
                    return None;
                }
            }
        }
    }
}
