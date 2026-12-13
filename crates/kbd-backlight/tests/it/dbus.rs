//! An independent test-side D-Bus marshaller (D-Bus specification "Message Format"): builds
//! replies, errors, signals and hostile messages in either endianness, and parses the
//! little-endian method calls the client sends. Written field by field, never through the
//! crate under test.

#![allow(
    dead_code,
    reason = "Shared test helpers used across the contract modules"
)]

/// Marshalling buffer. Offsets are relative to the start of the buffer, which is always
/// 8-aligned in a message (header start, or body start after the header padding).
#[derive(Debug, Clone, Default)]
pub struct W {
    pub buf: Vec<u8>,
    pub be: bool,
}

impl W {
    pub fn new(be: bool) -> Self {
        Self {
            buf: Vec::new(),
            be,
        }
    }

    pub fn pad(&mut self, align: usize) {
        while !self.buf.len().is_multiple_of(align) {
            self.buf.push(0);
        }
    }

    pub fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    pub fn u32(&mut self, v: u32) {
        self.pad(4);
        if self.be {
            self.buf.extend_from_slice(&v.to_be_bytes());
        } else {
            self.buf.extend_from_slice(&v.to_le_bytes());
        }
    }

    pub fn i32(&mut self, v: i32) {
        self.u32(v as u32);
    }

    /// `s` or `o`: 4-aligned `u32` length, the bytes, a NUL.
    pub fn string_bytes(&mut self, s: &[u8]) {
        self.u32(s.len() as u32);
        self.buf.extend_from_slice(s);
        self.buf.push(0);
    }

    pub fn string(&mut self, s: &str) {
        self.string_bytes(s.as_bytes());
    }

    /// `g`: one length byte, the bytes, a NUL.
    pub fn sig(&mut self, s: &str) {
        self.buf.push(s.len() as u8);
        self.buf.extend_from_slice(s.as_bytes());
        self.buf.push(0);
    }
}

/// A header field value.
#[derive(Debug, Clone)]
pub enum Field {
    /// `s`.
    Str(String),
    /// `s` with raw bytes (invalid UTF-8, …).
    StrBytes(Vec<u8>),
    /// `o`.
    Path(String),
    /// `g`.
    Sig(String),
    /// `u`.
    U32(u32),
    /// Any variant signature with pre-marshalled bytes (appended after the signature, after
    /// padding the value to `align`).
    Raw {
        sig: String,
        align: usize,
        bytes: Vec<u8>,
    },
    /// A `s` value whose terminating NUL is replaced by `b'x'`.
    StrNoNul(String),
}

/// A message to build.
#[derive(Debug, Clone)]
pub struct Msg {
    pub be: bool,
    pub ty: u8,
    pub flags: u8,
    pub version: u8,
    pub serial: u32,
    pub fields: Vec<(u8, Field)>,
    /// The marshalled body (built with a [`W`] of the same endianness from offset 0).
    pub body: Vec<u8>,
    /// Overrides the body length of the fixed header.
    pub body_len_override: Option<u32>,
    /// Overrides the header-field array length of the fixed header.
    pub fields_len_override: Option<u32>,
    /// Overrides the endianness byte.
    pub endian_override: Option<u8>,
}

pub const METHOD_CALL: u8 = 1;
pub const METHOD_RETURN: u8 = 2;
pub const ERROR: u8 = 3;
pub const SIGNAL: u8 = 4;

impl Msg {
    pub fn new(be: bool, ty: u8, serial: u32) -> Self {
        Self {
            be,
            ty,
            flags: 0x01,
            version: 1,
            serial,
            fields: Vec::new(),
            body: Vec::new(),
            body_len_override: None,
            fields_len_override: None,
            endian_override: None,
        }
    }

    pub fn field(mut self, code: u8, f: Field) -> Self {
        self.fields.push((code, f));
        self
    }

    pub fn body(mut self, body: Vec<u8>) -> Self {
        self.body = body;
        self
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = W::new(self.be);
        w.u8(self
            .endian_override
            .unwrap_or(if self.be { b'B' } else { b'l' }));
        w.u8(self.ty);
        w.u8(self.flags);
        w.u8(self.version);
        w.u32(
            self.body_len_override
                .unwrap_or(u32::try_from(self.body.len()).unwrap()),
        );
        w.u32(self.serial);
        w.u32(0); // offset 12: header-field array length, patched below
        let start = w.buf.len(); // 16
        for (code, f) in &self.fields {
            w.pad(8);
            w.u8(*code);
            match f {
                Field::Str(s) => {
                    w.sig("s");
                    w.string(s);
                }
                Field::StrBytes(b) => {
                    w.sig("s");
                    w.string_bytes(b);
                }
                Field::StrNoNul(s) => {
                    w.sig("s");
                    w.string(s);
                    let last = w.buf.len() - 1;
                    w.buf[last] = b'x';
                }
                Field::Path(s) => {
                    w.sig("o");
                    w.string(s);
                }
                Field::Sig(s) => {
                    w.sig("g");
                    w.sig(s);
                }
                Field::U32(v) => {
                    w.sig("u");
                    w.u32(*v);
                }
                Field::Raw { sig, align, bytes } => {
                    w.sig(sig);
                    w.pad(*align);
                    w.buf.extend_from_slice(bytes);
                }
            }
        }
        let fields_len = u32::try_from(w.buf.len() - start).unwrap();
        let fl = self.fields_len_override.unwrap_or(fields_len);
        let fl_bytes = if self.be {
            fl.to_be_bytes()
        } else {
            fl.to_le_bytes()
        };
        w.buf[12..16].copy_from_slice(&fl_bytes);
        w.pad(8);
        w.buf.extend_from_slice(&self.body);
        w.buf
    }
}

pub const BUS_SENDER: &str = ":1.5";
pub const OUR_NAME: &str = ":1.42";

/// A `METHOD_RETURN` for `reply_serial` with the body signature `sig` (none when empty).
pub fn method_return(be: bool, serial: u32, reply_serial: u32, sig: &str, body: Vec<u8>) -> Msg {
    let mut m = Msg::new(be, METHOD_RETURN, serial)
        .field(5, Field::U32(reply_serial))
        .field(6, Field::Str(OUR_NAME.to_owned()))
        .field(7, Field::Str(BUS_SENDER.to_owned()));
    if !sig.is_empty() {
        m = m.field(8, Field::Sig(sig.to_owned()));
    }
    m.body(body)
}

/// An `ERROR` reply with `name` and a `s` message body.
pub fn error_reply(be: bool, serial: u32, reply_serial: u32, name: &str) -> Msg {
    let mut b = W::new(be);
    b.string("error text that must never leave the crate");
    Msg::new(be, ERROR, serial)
        .field(4, Field::Str(name.to_owned()))
        .field(5, Field::U32(reply_serial))
        .field(6, Field::Str(OUR_NAME.to_owned()))
        .field(7, Field::Str(BUS_SENDER.to_owned()))
        .field(8, Field::Sig("s".to_owned()))
        .body(b.buf)
}

pub fn body_i32(be: bool, v: i32) -> Vec<u8> {
    let mut w = W::new(be);
    w.i32(v);
    w.buf
}

pub fn body_str(be: bool, s: &str) -> Vec<u8> {
    let mut w = W::new(be);
    w.string(s);
    w.buf
}

/// `ao`: array length in bytes (elements only), then each object path 4-aligned.
pub fn body_paths(be: bool, paths: &[&str]) -> Vec<u8> {
    let mut w = W::new(be);
    w.u32(0);
    let start = w.buf.len();
    for p in paths {
        w.string(p);
    }
    let len = u32::try_from(w.buf.len() - start).unwrap();
    let bytes = if be {
        len.to_be_bytes()
    } else {
        len.to_le_bytes()
    };
    w.buf[0..4].copy_from_slice(&bytes);
    w.buf
}

/// A `METHOD_RETURN` with one `i`.
pub fn reply_i32(be: bool, reply_serial: u32, v: i32) -> Vec<u8> {
    method_return(be, 7000, reply_serial, "i", body_i32(be, v)).encode()
}

/// A plain signal (`PropertiesChanged`-like) with a small body.
pub fn signal(be: bool, serial: u32) -> Msg {
    let mut b = W::new(be);
    b.string("x");
    Msg::new(be, SIGNAL, serial)
        .field(1, Field::Path("/org/example/Flood".to_owned()))
        .field(2, Field::Str("org.example.Flood".to_owned()))
        .field(3, Field::Str("Ping".to_owned()))
        .field(7, Field::Str(":1.99".to_owned()))
        .field(8, Field::Sig("s".to_owned()))
        .body(b.buf)
}

/// A signal of exactly `total` bytes (no header field, raw body; never parsed by the
/// reader). `total` must be at least 16.
pub fn signal_of_size(total: usize, serial: u32) -> Vec<u8> {
    assert!(total >= 16);
    Msg::new(false, SIGNAL, serial)
        .body(vec![0xA5; total - 16])
        .encode()
}

// -------------------------------------------------------------------------------------------
// Parsing the client's calls (little-endian, as the client sends)
// -------------------------------------------------------------------------------------------

/// One method call as sent by the client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub raw: Vec<u8>,
    pub flags: u8,
    pub serial: u32,
    pub path: String,
    pub interface: String,
    pub member: String,
    pub destination: String,
    pub signature: Option<String>,
    pub arg: Option<i32>,
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn align(x: usize, a: usize) -> usize {
    x.div_ceil(a) * a
}

/// The total length of the message whose 16-byte fixed header is `head` (little-endian).
pub fn total_len(head: &[u8]) -> usize {
    let body = le32(head, 4) as usize;
    let fields = le32(head, 12) as usize;
    align(16 + fields, 8) + body
}

/// Parses one little-endian method call.
pub fn parse_call(raw: &[u8]) -> Sent {
    assert_eq!(raw[0], b'l', "the client sends little-endian");
    assert_eq!(raw[1], METHOD_CALL, "a method call");
    let serial = le32(raw, 8);
    let fields_len = le32(raw, 12) as usize;
    let end = 16 + fields_len;
    let mut pos = 16;
    let (mut path, mut interface, mut member, mut destination) =
        (String::new(), String::new(), String::new(), String::new());
    let mut signature = None;
    while pos < end {
        pos = align(pos, 8);
        let code = raw[pos];
        let sig_len = raw[pos + 1] as usize;
        let sig = std::str::from_utf8(&raw[pos + 2..pos + 2 + sig_len]).unwrap();
        pos += 2 + sig_len + 1;
        match sig {
            "s" | "o" => {
                pos = align(pos, 4);
                let len = le32(raw, pos) as usize;
                let s = String::from_utf8(raw[pos + 4..pos + 4 + len].to_vec()).unwrap();
                assert_eq!(raw[pos + 4 + len], 0, "NUL-terminated");
                pos += 4 + len + 1;
                match code {
                    1 => path = s,
                    2 => interface = s,
                    3 => member = s,
                    6 => destination = s,
                    _ => {}
                }
            }
            "g" => {
                let len = raw[pos] as usize;
                signature = Some(String::from_utf8(raw[pos + 1..pos + 1 + len].to_vec()).unwrap());
                pos += 1 + len + 1;
            }
            "u" => {
                pos = align(pos, 4) + 4;
            }
            other => panic!("unexpected field signature {other}"),
        }
    }
    let body_at = align(end, 8);
    let arg = (raw.len() >= body_at + 4).then(|| le32(raw, body_at) as i32);
    Sent {
        raw: raw.to_vec(),
        flags: raw[2],
        serial,
        path,
        interface,
        member,
        destination,
        signature,
        arg,
    }
}

// -------------------------------------------------------------------------------------------
// A counting reader (the allocation proxy of K2/K4)
// -------------------------------------------------------------------------------------------

/// Reads from a byte string and records the largest buffer the reader under test asked to
/// fill and the bytes it consumed. A reader that allocates a message-sized buffer and reads
/// into it shows up as a large request; the discard path asks for at most
/// `DISCARD_BUFFER_BYTES` at a time.
#[derive(Debug)]
pub struct Counting<'a> {
    pub data: &'a [u8],
    pub pos: usize,
    pub max_request: usize,
}

impl<'a> Counting<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            max_request: 0,
        }
    }
}

impl std::io::Read for Counting<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.max_request = self.max_request.max(buf.len());
        let n = buf.len().min(self.data.len() - self.pos);
        buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}
