//! Test-side OpenRGB wire writer and mode-record reader, written straight from the OpenRGB
//! 1.0rc3 layouts (`RGBController.cpp` `GetDeviceDescription` :131, `GetModeDescription`
//! :1224, `GetColorDescription` :1525; `NetworkServer.cpp` :596 header), independent of the
//! crate's codec so that the byte-exact tests pin the wire, not the implementation.

use soos_lights::sdk::codec::{Controller, Mode};

pub fn u16le(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

pub fn u32le(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

pub fn i32le(out: &mut Vec<u8>, v: i32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// A string as OpenRGB writes it: `u16` length including the NUL, the bytes, the NUL.
pub fn string(out: &mut Vec<u8>, s: &[u8]) {
    u16le(out, u16::try_from(s.len() + 1).unwrap());
    out.extend_from_slice(s);
    out.push(0);
}

/// The 16-byte header.
pub fn header(device: u32, id: u32, size: u32) -> Vec<u8> {
    let mut out = b"ORGB".to_vec();
    u32le(&mut out, device);
    u32le(&mut out, id);
    u32le(&mut out, size);
    out
}

/// A full packet: header plus data.
pub fn packet(device: u32, id: u32, data: &[u8]) -> Vec<u8> {
    let mut out = header(device, id, u32::try_from(data.len()).unwrap());
    out.extend_from_slice(data);
    out
}

/// The mode record (name through colours), `GetModeDescription` without size and index.
pub fn mode_record(m: &Mode, protocol: u32) -> Vec<u8> {
    let mut out = Vec::new();
    string(&mut out, &m.name);
    i32le(&mut out, m.value);
    u32le(&mut out, m.flags);
    u32le(&mut out, m.speed_min);
    u32le(&mut out, m.speed_max);
    if protocol >= 3 {
        u32le(&mut out, m.brightness_min);
        u32le(&mut out, m.brightness_max);
    }
    u32le(&mut out, m.colors_min);
    u32le(&mut out, m.colors_max);
    u32le(&mut out, m.speed);
    if protocol >= 3 {
        u32le(&mut out, m.brightness);
    }
    u32le(&mut out, m.direction);
    u32le(&mut out, m.color_mode);
    u16le(&mut out, u16::try_from(m.colors.len()).unwrap());
    for c in &m.colors {
        u32le(&mut out, *c);
    }
    out
}

/// `UPDATEMODE` data: `u32` size (whole data), `i32` index, record.
pub fn update_mode_data(index: i32, m: &Mode, protocol: u32) -> Vec<u8> {
    let record = mode_record(m, protocol);
    let mut out = Vec::new();
    u32le(&mut out, u32::try_from(4 + 4 + record.len()).unwrap());
    i32le(&mut out, index);
    out.extend_from_slice(&record);
    out
}

/// `UPDATELEDS` data: `u32` size (whole data), `u16` count, colours.
pub fn update_leds_data(colors: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    u32le(&mut out, u32::try_from(4 + 2 + 4 * colors.len()).unwrap());
    u16le(&mut out, u16::try_from(colors.len()).unwrap());
    for c in colors {
        u32le(&mut out, *c);
    }
    out
}

/// Field offsets of a controller blob, for the mutation tests.
#[derive(Debug, Default, Clone)]
pub struct Offsets {
    /// Offset of the `u16` modes count.
    pub modes_count: usize,
    /// Offset of the `i32` active mode.
    pub active_mode: usize,
    /// Offset of the `u16` zones count.
    pub zones_count: usize,
    /// Offset of each zone's `u16` matrix_len.
    pub matrix_len: Vec<usize>,
    /// Offset of the `u16` LEDs count.
    pub leds_count: usize,
    /// Offset of the `u16` colours count.
    pub colors_count: usize,
    /// Offset of the name's `u16` length.
    pub name_len: usize,
}

/// The controller description (`GetDeviceDescription`, v3/v4), starting with its `u32` size,
/// with the offsets of the count fields.
pub fn controller_with_offsets(c: &Controller, protocol: u32) -> (Vec<u8>, Offsets) {
    let mut o = Offsets::default();
    let mut out = vec![0, 0, 0, 0];
    i32le(&mut out, c.device_type);
    o.name_len = out.len();
    string(&mut out, &c.name);
    string(&mut out, &c.vendor);
    string(&mut out, &c.description);
    string(&mut out, &c.version);
    string(&mut out, &c.serial);
    string(&mut out, &c.location);
    o.modes_count = out.len();
    u16le(&mut out, u16::try_from(c.modes.len()).unwrap());
    o.active_mode = out.len();
    i32le(&mut out, i32::try_from(c.active_mode).unwrap());
    for m in &c.modes {
        out.extend_from_slice(&mode_record(m, protocol));
    }
    o.zones_count = out.len();
    u16le(&mut out, u16::try_from(c.zones.len()).unwrap());
    for z in &c.zones {
        string(&mut out, &z.name);
        i32le(&mut out, z.zone_type);
        u32le(&mut out, z.leds_min);
        u32le(&mut out, z.leds_max);
        u32le(&mut out, z.leds_count);
        o.matrix_len.push(out.len());
        match &z.matrix {
            None => u16le(&mut out, 0),
            Some(m) => {
                u16le(&mut out, u16::try_from(8 + 4 * m.cells.len()).unwrap());
                u32le(&mut out, m.height);
                u32le(&mut out, m.width);
                for cell in &m.cells {
                    u32le(&mut out, *cell);
                }
            }
        }
        if protocol >= 4 {
            u16le(&mut out, u16::try_from(z.segments.len()).unwrap());
            for s in &z.segments {
                string(&mut out, &s.name);
                i32le(&mut out, s.segment_type);
                u32le(&mut out, s.start_idx);
                u32le(&mut out, s.leds_count);
            }
        }
    }
    o.leds_count = out.len();
    u16le(&mut out, u16::try_from(c.leds.len()).unwrap());
    for l in &c.leds {
        string(&mut out, &l.name);
        u32le(&mut out, l.value);
    }
    o.colors_count = out.len();
    u16le(&mut out, u16::try_from(c.colors.len()).unwrap());
    for col in &c.colors {
        u32le(&mut out, *col);
    }
    let size = u32::try_from(out.len()).unwrap();
    out[0..4].copy_from_slice(&size.to_le_bytes());
    (out, o)
}

/// The controller description alone.
pub fn controller(c: &Controller, protocol: u32) -> Vec<u8> {
    controller_with_offsets(c, protocol).0
}

/// Rewrites the leading `u32` size of a blob to its length.
pub fn fix_size(blob: &mut [u8]) {
    let size = u32::try_from(blob.len()).unwrap();
    blob[0..4].copy_from_slice(&size.to_le_bytes());
}

/// A tiny cursor for the fake server.
pub struct Reader<'a> {
    pub data: &'a [u8],
    pub pos: usize,
}

impl Reader<'_> {
    pub fn u16(&mut self) -> Option<u16> {
        let b = self.data.get(self.pos..self.pos + 2)?;
        self.pos += 2;
        Some(u16::from_le_bytes([b[0], b[1]]))
    }

    pub fn u32(&mut self) -> Option<u32> {
        let b = self.data.get(self.pos..self.pos + 4)?;
        self.pos += 4;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn i32(&mut self) -> Option<i32> {
        self.u32().map(|v| v as i32)
    }

    pub fn string(&mut self) -> Option<Vec<u8>> {
        let len = usize::from(self.u16()?);
        let b = self.data.get(self.pos..self.pos + len)?;
        self.pos += len;
        let (last, body) = b.split_last()?;
        (*last == 0).then(|| body.to_vec())
    }
}

/// Reads one mode record (the fake server's `UPDATEMODE` handler).
pub fn read_mode(r: &mut Reader<'_>, protocol: u32) -> Option<Mode> {
    let mut m = Mode {
        name: r.string()?,
        value: r.i32()?,
        flags: r.u32()?,
        speed_min: r.u32()?,
        speed_max: r.u32()?,
        ..Mode::default()
    };
    if protocol >= 3 {
        m.brightness_min = r.u32()?;
        m.brightness_max = r.u32()?;
    }
    m.colors_min = r.u32()?;
    m.colors_max = r.u32()?;
    m.speed = r.u32()?;
    if protocol >= 3 {
        m.brightness = r.u32()?;
    }
    m.direction = r.u32()?;
    m.color_mode = r.u32()?;
    let n = r.u16()?;
    for _ in 0..n {
        m.colors.push(r.u32()?);
    }
    Some(m)
}

/// Parses `UPDATEMODE` data: (index, mode); `None` when the size field disagrees.
pub fn parse_update_mode(data: &[u8], protocol: u32) -> Option<(i32, Mode)> {
    let mut r = Reader { data, pos: 0 };
    let size = usize::try_from(r.u32()?).ok()?;
    if size != data.len() {
        return None;
    }
    let index = r.i32()?;
    let mode = read_mode(&mut r, protocol)?;
    (r.pos == data.len()).then_some((index, mode))
}

/// Parses `UPDATELEDS` data; `None` when the size field disagrees.
pub fn parse_update_leds(data: &[u8]) -> Option<Vec<u32>> {
    let mut r = Reader { data, pos: 0 };
    let size = usize::try_from(r.u32()?).ok()?;
    if size != data.len() {
        return None;
    }
    let n = r.u16()?;
    let mut colors = Vec::new();
    for _ in 0..n {
        colors.push(r.u32()?);
    }
    (r.pos == data.len()).then_some(colors)
}
