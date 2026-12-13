//! The fake OpenRGB SDK server of the test contract (spec §3.11): binds `127.0.0.1:0`,
//! serves scripted controller blobs (written by the independent test-side writer
//! [`super::blob`]), records every packet, applies `UPDATEMODE` and `UPDATELEDS` to its
//! device state like OpenRGB does, and can delay, stay silent, trickle, garble or close.

use std::collections::{HashMap, HashSet};
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use soos_lights::sdk::codec::{Controller, RED};
use soos_lights::sdk::transport::Endpoint;

use super::blob;

pub const ID_COUNT: u32 = 0;
pub const ID_DATA: u32 = 1;
pub const ID_PROTOCOL: u32 = 40;
pub const ID_NAME: u32 = 50;
pub const ID_LIST_UPDATED: u32 = 100;
pub const ID_UPDATELEDS: u32 = 1050;
pub const ID_SETCUSTOMMODE: u32 = 1100;
pub const ID_UPDATEMODE: u32 = 1101;

/// One packet received by the server.
#[derive(Debug, Clone)]
pub struct Packet {
    /// Accept ordinal of the connection (0 = first).
    pub conn: usize,
    pub at: Instant,
    pub device: u32,
    pub id: u32,
    pub data: Vec<u8>,
    /// Whether the watched path existed when the packet arrived.
    pub watched_exists: bool,
}

impl Packet {
    /// The colours of an `UPDATELEDS` packet.
    pub fn leds(&self) -> Option<Vec<u32>> {
        (self.id == ID_UPDATELEDS)
            .then(|| blob::parse_update_leds(&self.data))
            .flatten()
    }

    /// The index and mode of an `UPDATEMODE` packet (protocol 4).
    pub fn update_mode(&self, protocol: u32) -> Option<(i32, soos_lights::sdk::codec::Mode)> {
        (self.id == ID_UPDATEMODE)
            .then(|| blob::parse_update_mode(&self.data, protocol))
            .flatten()
    }
}

/// The scripted behaviour.
#[derive(Debug, Clone)]
pub struct Behaviour {
    /// The server's protocol version (OpenRGB 1.0rc3: 5).
    pub server_protocol: u32,
    /// Never reply.
    pub silent: bool,
    /// Write every reply one byte at a time with this pause.
    pub trickle_ms: Option<u64>,
    /// Unsolicited `DEVICE_LIST_UPDATED` packets written before every reply.
    pub unsolicited_before_reply: usize,
    /// Device → how many all-red `UPDATELEDS` frames close the connection
    /// (`usize::MAX`: always).
    pub close_on_red_frame: HashMap<u32, usize>,
    /// Device → how many `UPDATEMODE` packets close the connection (`usize::MAX`: always).
    pub close_on_update_mode: HashMap<u32, usize>,
    /// Devices whose `UPDATEMODE` is accepted but not applied.
    pub ignore_update_mode: HashSet<u32>,
    /// Devices whose controller data reply is garbage.
    pub garble_controller: HashSet<u32>,
    /// Connection ordinal → delay before its first protocol version reply (the negotiation;
    /// the later confirm round trips of that connection are not delayed, Part 3b).
    pub delay_protocol_reply_ms: HashMap<usize, u64>,
    /// Replaces the controller count reply.
    pub count_override: Option<u32>,
    /// Connection ordinals closed at their first controller data request, before any reply
    /// (GitHub #743 Part 6, R6-T17: a restore that fails before its first `UPDATEMODE`).
    pub close_on_controller_read: HashSet<usize>,
}

impl Default for Behaviour {
    fn default() -> Self {
        Self {
            server_protocol: 5,
            silent: false,
            trickle_ms: None,
            unsolicited_before_reply: 0,
            close_on_red_frame: HashMap::new(),
            close_on_update_mode: HashMap::new(),
            ignore_update_mode: HashSet::new(),
            garble_controller: HashSet::new(),
            delay_protocol_reply_ms: HashMap::new(),
            count_override: None,
            close_on_controller_read: HashSet::new(),
        }
    }
}

/// The server state.
#[derive(Debug, Default)]
pub struct State {
    pub devices: Vec<Controller>,
    pub packets: Vec<Packet>,
    pub connections: usize,
    pub behaviour: Behaviour,
    pub watch: Option<PathBuf>,
}

struct Inner {
    state: Mutex<State>,
    stop: AtomicBool,
}

/// A running fake server; stopped on drop.
pub struct FakeServer {
    pub port: u16,
    inner: Arc<Inner>,
    accept: Option<JoinHandle<()>>,
}

impl FakeServer {
    pub fn start(devices: Vec<Controller>) -> Self {
        Self::with(devices, Behaviour::default())
    }

    pub fn with(devices: Vec<Controller>, behaviour: Behaviour) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let inner = Arc::new(Inner {
            state: Mutex::new(State {
                devices,
                behaviour,
                ..State::default()
            }),
            stop: AtomicBool::new(false),
        });
        let accept_inner = Arc::clone(&inner);
        let accept = thread::spawn(move || accept_loop(&listener, &accept_inner));
        Self {
            port,
            inner,
            accept: Some(accept),
        }
    }

    pub fn endpoint(&self) -> Endpoint {
        Endpoint {
            port: self.port,
            ipv6: false,
        }
    }

    pub fn packets(&self) -> Vec<Packet> {
        self.inner.state.lock().unwrap().packets.clone()
    }

    pub fn devices(&self) -> Vec<Controller> {
        self.inner.state.lock().unwrap().devices.clone()
    }

    pub fn connections(&self) -> usize {
        self.inner.state.lock().unwrap().connections
    }

    pub fn set_devices(&self, devices: Vec<Controller>) {
        self.inner.state.lock().unwrap().devices = devices;
    }

    pub fn behaviour(&self, f: impl FnOnce(&mut Behaviour)) {
        f(&mut self.inner.state.lock().unwrap().behaviour);
    }

    pub fn watch(&self, path: PathBuf) {
        self.inner.state.lock().unwrap().watch = Some(path);
    }

    pub fn clear_packets(&self) {
        self.inner.state.lock().unwrap().packets.clear();
    }

    /// Polls `pred` every 10 ms until it holds or `timeout` passes.
    pub fn wait_until(&self, timeout: Duration, pred: impl Fn(&State) -> bool) -> bool {
        let end = Instant::now() + timeout;
        loop {
            if pred(&self.inner.state.lock().unwrap()) {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for FakeServer {
    fn drop(&mut self) {
        self.inner.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.accept.take() {
            let _ = h.join();
        }
    }
}

fn accept_loop(listener: &TcpListener, inner: &Arc<Inner>) {
    while !inner.stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                let ordinal = {
                    let mut st = inner.state.lock().unwrap();
                    st.connections += 1;
                    st.connections - 1
                };
                let conn_inner = Arc::clone(inner);
                thread::spawn(move || {
                    let _ = connection(stream, ordinal, &conn_inner);
                });
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(5));
            }
            Err(_) => return,
        }
    }
}

/// Reads exactly `buf.len()` bytes; `false` on EOF, error or stop.
fn read_full(s: &mut TcpStream, buf: &mut [u8], inner: &Inner) -> bool {
    let mut got = 0;
    while got < buf.len() {
        if inner.stop.load(Ordering::SeqCst) {
            return false;
        }
        match s.read(&mut buf[got..]) {
            Ok(0) => return false,
            Ok(n) => got += n,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return false,
        }
    }
    true
}

fn reply(s: &mut TcpStream, inner: &Inner, bytes: &[u8]) -> Option<()> {
    let b = inner.state.lock().unwrap().behaviour.clone();
    if b.silent {
        return Some(());
    }
    for _ in 0..b.unsolicited_before_reply {
        s.write_all(&blob::header(0, ID_LIST_UPDATED, 0)).ok()?;
    }
    match b.trickle_ms {
        Some(ms) => {
            for byte in bytes {
                if inner.stop.load(Ordering::SeqCst) {
                    return None;
                }
                s.write_all(&[*byte]).ok()?;
                thread::sleep(Duration::from_millis(ms));
            }
        }
        None => s.write_all(bytes).ok()?,
    }
    Some(())
}

/// Decrements a close counter; `true` when the connection must close.
fn take_close(map: &mut HashMap<u32, usize>, device: u32) -> bool {
    match map.get_mut(&device) {
        Some(n) if *n == usize::MAX => true,
        Some(n) if *n > 0 => {
            *n -= 1;
            true
        }
        _ => false,
    }
}

fn connection(mut s: TcpStream, ordinal: usize, inner: &Inner) -> Option<()> {
    s.set_nonblocking(false).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(50))).ok()?;
    s.set_nodelay(true).ok()?;
    let mut protocol = 0u32;
    let mut negotiated = false;
    loop {
        let mut head = [0u8; 16];
        if !read_full(&mut s, &mut head, inner) {
            return None;
        }
        if &head[0..4] != b"ORGB" {
            return None;
        }
        let word = |i: usize| u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
        let (device, id, size) = (word(4), word(8), word(12));
        let mut data = vec![0u8; usize::try_from(size).ok()?.min(4 * 1024 * 1024)];
        if !read_full(&mut s, &mut data, inner) {
            return None;
        }
        let behaviour = {
            let mut st = inner.state.lock().unwrap();
            let watched_exists = st.watch.as_ref().is_some_and(|p| p.exists());
            st.packets.push(Packet {
                conn: ordinal,
                at: Instant::now(),
                device,
                id,
                data: data.clone(),
                watched_exists,
            });
            st.behaviour.clone()
        };
        match id {
            ID_PROTOCOL => {
                let client = blob::Reader {
                    data: &data,
                    pos: 0,
                }
                .u32()
                .unwrap_or(0);
                protocol = client.min(behaviour.server_protocol);
                if let Some(ms) = behaviour.delay_protocol_reply_ms.get(&ordinal) {
                    if !negotiated {
                        thread::sleep(Duration::from_millis(*ms));
                    }
                }
                negotiated = true;
                let mut out = Vec::new();
                blob::u32le(&mut out, behaviour.server_protocol);
                reply(&mut s, inner, &blob::packet(0, ID_PROTOCOL, &out))?;
            }
            ID_COUNT => {
                let n = behaviour.count_override.unwrap_or_else(|| {
                    u32::try_from(inner.state.lock().unwrap().devices.len()).unwrap()
                });
                let mut out = Vec::new();
                blob::u32le(&mut out, n);
                reply(&mut s, inner, &blob::packet(0, ID_COUNT, &out))?;
            }
            ID_DATA => {
                if behaviour.close_on_controller_read.contains(&ordinal) {
                    return None;
                }
                let requested = blob::Reader {
                    data: &data,
                    pos: 0,
                }
                .u32()
                .unwrap_or(protocol);
                let dev = inner
                    .state
                    .lock()
                    .unwrap()
                    .devices
                    .get(usize::try_from(device).ok()?)
                    .cloned();
                let Some(dev) = dev else { continue };
                let body = if behaviour.garble_controller.contains(&device) {
                    let mut g = vec![0xABu8; 64];
                    blob::fix_size(&mut g);
                    g[4] = 0xFF;
                    g[8] = 0xFF;
                    g[9] = 0xFF;
                    g
                } else {
                    blob::controller(&dev, requested)
                };
                reply(&mut s, inner, &blob::packet(device, ID_DATA, &body))?;
            }
            ID_UPDATELEDS => {
                let colors = blob::parse_update_leds(&data)?;
                let mut st = inner.state.lock().unwrap();
                if !colors.is_empty()
                    && colors.iter().all(|c| *c == RED)
                    && take_close(&mut st.behaviour.close_on_red_frame, device)
                {
                    return None;
                }
                if let Some(dev) = st.devices.get_mut(usize::try_from(device).ok()?) {
                    if dev.colors.len() == colors.len() {
                        dev.colors = colors;
                    }
                }
            }
            ID_UPDATEMODE => {
                let mut st = inner.state.lock().unwrap();
                if take_close(&mut st.behaviour.close_on_update_mode, device) {
                    return None;
                }
                let (index, mode) = blob::parse_update_mode(&data, protocol)?;
                if !st.behaviour.ignore_update_mode.contains(&device) {
                    if let Some(dev) = st.devices.get_mut(usize::try_from(device).ok()?) {
                        if let Some(slot) = usize::try_from(index)
                            .ok()
                            .and_then(|i| dev.modes.get_mut(i))
                        {
                            *slot = mode;
                            dev.active_mode = usize::try_from(index).ok()?;
                        }
                    }
                }
            }
            _ => {}
        }
    }
}
