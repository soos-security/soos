//! OpenRGB SDK wire codec (spec §3.3): the 16-byte header, the seven request encoders and the
//! bounded, defensive controller parser. Layouts from the OpenRGB 1.0rc3 sources
//! (`NetworkProtocol.h`, `NetworkServer.cpp`, `RGBController.cpp`).

/// The header magic.
pub const MAGIC: [u8; 4] = *b"ORGB";
/// The header length in bytes.
pub const HEADER_LEN: usize = 16;

/// `NET_PACKET_ID_REQUEST_CONTROLLER_COUNT`.
pub const PKT_REQUEST_CONTROLLER_COUNT: u32 = 0;
/// `NET_PACKET_ID_REQUEST_CONTROLLER_DATA`.
pub const PKT_REQUEST_CONTROLLER_DATA: u32 = 1;
/// `NET_PACKET_ID_REQUEST_PROTOCOL_VERSION`.
pub const PKT_REQUEST_PROTOCOL_VERSION: u32 = 40;
/// `NET_PACKET_ID_SET_CLIENT_NAME`.
pub const PKT_SET_CLIENT_NAME: u32 = 50;
/// `NET_PACKET_ID_DEVICE_LIST_UPDATED` (sent by the server; read and ignored).
pub const PKT_DEVICE_LIST_UPDATED: u32 = 100;
/// `NET_PACKET_ID_RGBCONTROLLER_UPDATELEDS`.
pub const PKT_UPDATELEDS: u32 = 1050;
/// `NET_PACKET_ID_RGBCONTROLLER_SETCUSTOMMODE`.
pub const PKT_SETCUSTOMMODE: u32 = 1100;
/// `NET_PACKET_ID_RGBCONTROLLER_UPDATEMODE`.
pub const PKT_UPDATEMODE: u32 = 1101;

/// The highest protocol version this client speaks.
pub const CLIENT_PROTOCOL_MAX: u32 = 4;
/// The lowest accepted negotiated version (brightness fields).
pub const CLIENT_PROTOCOL_MIN: u32 = 3;
/// The client name sent with `SET_CLIENT_NAME`.
pub const CLIENT_NAME: &str = "soos-lights";

/// Largest accepted `data_size`.
pub const MAX_PACKET_BYTES: u32 = 1024 * 1024;
/// Largest accepted controller count.
pub const MAX_CONTROLLERS: u32 = 32;
/// Largest accepted string length field (the NUL included).
pub const MAX_STRING_BYTES: usize = 1024;
/// Largest accepted mode count.
pub const MAX_MODES: usize = 128;
/// Largest accepted zone count.
pub const MAX_ZONES: usize = 64;
/// Largest accepted segment count per zone.
pub const MAX_SEGMENTS: usize = 64;
/// Largest matrix a `u16` `matrix_len` can frame: (65 535 − 8) / 4.
pub const MAX_MATRIX_CELLS: usize = 16_381;
/// Largest accepted LED count.
pub const MAX_LEDS: usize = 4096;
/// Largest accepted colour count (controller and mode colours).
pub const MAX_COLORS: usize = 4096;

/// `MODE_FLAG_HAS_BRIGHTNESS`.
pub const MODE_FLAG_HAS_BRIGHTNESS: u32 = 1 << 4;
/// `MODE_FLAG_HAS_PER_LED_COLOR`.
pub const MODE_FLAG_HAS_PER_LED_COLOR: u32 = 1 << 5;
/// `MODE_FLAG_HAS_MODE_SPECIFIC_COLOR`.
pub const MODE_FLAG_HAS_MODE_SPECIFIC_COLOR: u32 = 1 << 6;
/// `MODE_FLAG_AUTOMATIC_SAVE`.
pub const MODE_FLAG_AUTOMATIC_SAVE: u32 = 1 << 9;
/// `MODE_COLORS_PER_LED`.
pub const MODE_COLORS_PER_LED: u32 = 1;
/// `MODE_COLORS_MODE_SPECIFIC`.
pub const MODE_COLORS_MODE_SPECIFIC: u32 = 2;

/// Red as an OpenRGB `RGBColor` (`r, g, b, 0` little-endian).
pub const RED: u32 = 0x0000_00FF;
/// Black.
pub const BLACK: u32 = 0;

/// A codec refusal. Every refusal skips one device; none panics.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CodecError {
    /// The header does not start with `ORGB`.
    #[error("openrgb packet without magic")]
    BadMagic,
    /// A declared size above its bound.
    #[error("openrgb packet too large")]
    TooLarge,
    /// The data ended before a field.
    #[error("openrgb packet truncated")]
    Truncated,
    /// Bytes left after the last field.
    #[error("openrgb packet has trailing bytes")]
    TrailingBytes,
    /// An internal size field disagrees with the header.
    #[error("openrgb size field mismatch")]
    SizeMismatch,
    /// A string whose last byte is not NUL (or an empty length).
    #[error("openrgb string without NUL")]
    MissingNul,
    /// A count above its bound.
    #[error("openrgb count above its bound")]
    Bound,
    /// A `matrix_len` other than 0 or `8 + 4·h·w`.
    #[error("openrgb zone matrix malformed")]
    BadMatrix,
    /// A negative or out-of-range active mode.
    #[error("openrgb active mode out of range")]
    BadActiveMode,
    /// A colour count different from the LED count.
    #[error("openrgb colour count mismatch")]
    ColorCountMismatch,
    /// A protocol version outside 3..=4.
    #[error("openrgb protocol version unsupported")]
    UnsupportedProtocol,
}

/// The 16-byte packet header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// `pkt_dev_idx`.
    pub device_index: u32,
    /// `pkt_id`.
    pub packet_id: u32,
    /// `pkt_size`: the data length after the header.
    pub data_size: u32,
}

impl Header {
    /// The 16 wire bytes.
    #[must_use]
    pub fn encode(&self) -> [u8; HEADER_LEN] {
        let mut out = [0u8; HEADER_LEN];
        let mut w = Vec::with_capacity(HEADER_LEN);
        w.extend_from_slice(&MAGIC);
        w.extend_from_slice(&self.device_index.to_le_bytes());
        w.extend_from_slice(&self.packet_id.to_le_bytes());
        w.extend_from_slice(&self.data_size.to_le_bytes());
        for (slot, byte) in out.iter_mut().zip(w) {
            *slot = byte;
        }
        out
    }

    /// Decodes and bounds a header (magic, `data_size <= MAX_PACKET_BYTES`).
    ///
    /// # Errors
    /// [`CodecError::BadMagic`], [`CodecError::TooLarge`].
    pub fn decode(bytes: &[u8; HEADER_LEN]) -> Result<Self, CodecError> {
        let mut r = Cursor::new(bytes);
        if r.bytes(MAGIC.len())? != MAGIC {
            return Err(CodecError::BadMagic);
        }
        let device_index = r.u32()?;
        let packet_id = r.u32()?;
        let data_size = r.u32()?;
        if data_size > MAX_PACKET_BYTES {
            return Err(CodecError::TooLarge);
        }
        Ok(Self {
            device_index,
            packet_id,
            data_size,
        })
    }
}

/// One mode record (`RGBController.cpp` `GetModeDescription`, without size and index).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Mode {
    /// Raw name bytes, without the NUL.
    pub name: Vec<u8>,
    /// `value`.
    pub value: i32,
    /// `flags`.
    pub flags: u32,
    /// `speed_min`.
    pub speed_min: u32,
    /// `speed_max`.
    pub speed_max: u32,
    /// `brightness_min` (v3+).
    pub brightness_min: u32,
    /// `brightness_max` (v3+).
    pub brightness_max: u32,
    /// `colors_min`.
    pub colors_min: u32,
    /// `colors_max`.
    pub colors_max: u32,
    /// `speed`.
    pub speed: u32,
    /// `brightness` (v3+).
    pub brightness: u32,
    /// `direction`.
    pub direction: u32,
    /// `color_mode`.
    pub color_mode: u32,
    /// The mode colours.
    pub colors: Vec<u32>,
}

/// A zone matrix: `height`, `width`, then `height·width` cells.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Matrix {
    /// Rows.
    pub height: u32,
    /// Columns.
    pub width: u32,
    /// `height·width` cells.
    pub cells: Vec<u32>,
}

/// A zone segment (v4).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Segment {
    /// Raw name bytes, without the NUL.
    pub name: Vec<u8>,
    /// `type`.
    pub segment_type: i32,
    /// `start_idx`.
    pub start_idx: u32,
    /// `leds_count`.
    pub leds_count: u32,
}

/// A zone.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Zone {
    /// Raw name bytes, without the NUL.
    pub name: Vec<u8>,
    /// `type`.
    pub zone_type: i32,
    /// `leds_min`.
    pub leds_min: u32,
    /// `leds_max`.
    pub leds_max: u32,
    /// `leds_count`.
    pub leds_count: u32,
    /// `None` when `matrix_len` is 0.
    pub matrix: Option<Matrix>,
    /// The segments (always empty in v3).
    pub segments: Vec<Segment>,
}

/// An LED.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Led {
    /// Raw name bytes, without the NUL.
    pub name: Vec<u8>,
    /// `value`.
    pub value: u32,
}

/// A controller description (`GetDeviceDescription`, v3/v4).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Controller {
    /// `type`.
    pub device_type: i32,
    /// Raw name bytes, without the NUL.
    pub name: Vec<u8>,
    /// Raw vendor bytes.
    pub vendor: Vec<u8>,
    /// Raw description bytes.
    pub description: Vec<u8>,
    /// Raw version bytes.
    pub version: Vec<u8>,
    /// Raw serial bytes.
    pub serial: Vec<u8>,
    /// Raw location bytes.
    pub location: Vec<u8>,
    /// The modes.
    pub modes: Vec<Mode>,
    /// The active mode index (checked against `modes`).
    pub active_mode: usize,
    /// The zones.
    pub zones: Vec<Zone>,
    /// The LEDs.
    pub leds: Vec<Led>,
    /// The LED colours (as many as LEDs).
    pub colors: Vec<u32>,
}

// ---------------------------------------------------------------------------------------
// Cursor and writer
// ---------------------------------------------------------------------------------------

/// A read cursor that never indexes past its slice: every read is a checked `get`.
struct Cursor<'a> {
    rest: &'a [u8],
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { rest: data }
    }

    fn remaining(&self) -> usize {
        self.rest.len()
    }

    fn bytes(&mut self, n: usize) -> Result<&'a [u8], CodecError> {
        if n > self.rest.len() {
            return Err(CodecError::Truncated);
        }
        let (head, tail) = self.rest.split_at(n);
        self.rest = tail;
        Ok(head)
    }

    fn u16(&mut self) -> Result<u16, CodecError> {
        let b = self.bytes(2)?;
        let arr: [u8; 2] = b.try_into().map_err(|_| CodecError::Truncated)?;
        Ok(u16::from_le_bytes(arr))
    }

    fn u32(&mut self) -> Result<u32, CodecError> {
        let b = self.bytes(4)?;
        let arr: [u8; 4] = b.try_into().map_err(|_| CodecError::Truncated)?;
        Ok(u32::from_le_bytes(arr))
    }

    fn i32(&mut self) -> Result<i32, CodecError> {
        let b = self.bytes(4)?;
        let arr: [u8; 4] = b.try_into().map_err(|_| CodecError::Truncated)?;
        Ok(i32::from_le_bytes(arr))
    }

    /// A string: `u16` length including the NUL (bounded by [`MAX_STRING_BYTES`]), the
    /// bytes, the NUL. The raw bytes are kept (no UTF-8 check).
    fn string(&mut self) -> Result<Vec<u8>, CodecError> {
        let len = usize::from(self.u16()?);
        if len == 0 {
            return Err(CodecError::MissingNul);
        }
        if len > MAX_STRING_BYTES {
            return Err(CodecError::Bound);
        }
        let raw = self.bytes(len)?;
        match raw.split_last() {
            Some((0, body)) => Ok(body.to_vec()),
            _ => Err(CodecError::MissingNul),
        }
    }

    /// Checks that `count` elements of at least `min_size` bytes each can still be present
    /// before anything is allocated for them.
    fn fits(&self, count: usize, min_size: usize) -> Result<(), CodecError> {
        match count.checked_mul(min_size) {
            Some(need) if need <= self.remaining() => Ok(()),
            _ => Err(CodecError::Truncated),
        }
    }

    /// `count` little-endian `u32` values (count already bounded by the caller).
    fn u32s(&mut self, count: usize) -> Result<Vec<u32>, CodecError> {
        self.fits(count, 4)?;
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            out.push(self.u32()?);
        }
        Ok(out)
    }

    fn finish(&self) -> Result<(), CodecError> {
        if self.rest.is_empty() {
            Ok(())
        } else {
            Err(CodecError::TrailingBytes)
        }
    }
}

/// A little-endian writer with framing checks.
#[derive(Default)]
struct Writer {
    out: Vec<u8>,
}

impl Writer {
    fn u16(&mut self, v: u16) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }

    fn u32(&mut self, v: u32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }

    fn i32(&mut self, v: i32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }

    /// A count framed by a `u16`, bounded by `max`.
    fn count(&mut self, n: usize, max: usize) -> Result<(), CodecError> {
        if n > max {
            return Err(CodecError::Bound);
        }
        self.u16(u16::try_from(n).map_err(|_| CodecError::Bound)?);
        Ok(())
    }

    /// A string with its `u16` length (the NUL included) and its NUL.
    fn string(&mut self, s: &[u8]) -> Result<(), CodecError> {
        let len = s.len().checked_add(1).ok_or(CodecError::Bound)?;
        if len > MAX_STRING_BYTES {
            return Err(CodecError::Bound);
        }
        self.u16(u16::try_from(len).map_err(|_| CodecError::Bound)?);
        self.out.extend_from_slice(s);
        self.out.push(0);
        Ok(())
    }
}

fn check_protocol(protocol: u32) -> Result<(), CodecError> {
    if (CLIENT_PROTOCOL_MIN..=CLIENT_PROTOCOL_MAX).contains(&protocol) {
        Ok(())
    } else {
        Err(CodecError::UnsupportedProtocol)
    }
}

/// A packet: the header with `data_size = data.len()`, then the data.
fn packet(device_index: u32, packet_id: u32, data: &[u8]) -> Result<Vec<u8>, CodecError> {
    let data_size = u32::try_from(data.len()).map_err(|_| CodecError::TooLarge)?;
    if data_size > MAX_PACKET_BYTES {
        return Err(CodecError::TooLarge);
    }
    let mut out = Vec::with_capacity(HEADER_LEN.saturating_add(data.len()));
    out.extend_from_slice(
        &Header {
            device_index,
            packet_id,
            data_size,
        }
        .encode(),
    );
    out.extend_from_slice(data);
    Ok(out)
}

/// A packet whose data is small and fixed (never above the bound).
fn small_packet(device_index: u32, packet_id: u32, data: &[u8]) -> Vec<u8> {
    packet(device_index, packet_id, data).unwrap_or_default()
}

// ---------------------------------------------------------------------------------------
// Requests
// ---------------------------------------------------------------------------------------

/// `REQUEST_PROTOCOL_VERSION` with the client maximum (header and data).
#[must_use]
pub fn encode_request_protocol_version(client_max: u32) -> Vec<u8> {
    small_packet(0, PKT_REQUEST_PROTOCOL_VERSION, &client_max.to_le_bytes())
}

/// `SET_CLIENT_NAME` with the NUL-terminated [`CLIENT_NAME`].
#[must_use]
pub fn encode_set_client_name() -> Vec<u8> {
    let mut name = CLIENT_NAME.as_bytes().to_vec();
    name.push(0);
    small_packet(0, PKT_SET_CLIENT_NAME, &name)
}

/// `REQUEST_CONTROLLER_COUNT` (no data).
#[must_use]
pub fn encode_request_controller_count() -> Vec<u8> {
    small_packet(0, PKT_REQUEST_CONTROLLER_COUNT, &[])
}

/// `REQUEST_CONTROLLER_DATA` for a device, with the protocol version as data.
#[must_use]
pub fn encode_request_controller_data(device_index: u32, protocol: u32) -> Vec<u8> {
    small_packet(
        device_index,
        PKT_REQUEST_CONTROLLER_DATA,
        &protocol.to_le_bytes(),
    )
}

/// `SETCUSTOMMODE` for a device (no data).
#[must_use]
pub fn encode_set_custom_mode(device_index: u32) -> Vec<u8> {
    small_packet(device_index, PKT_SETCUSTOMMODE, &[])
}

/// Prepends the leading `u32` size field (the whole data length, equal to the header's
/// `data_size`) and frames the packet.
fn sized_packet(device_index: u32, packet_id: u32, body: &[u8]) -> Result<Vec<u8>, CodecError> {
    let total = body.len().checked_add(4).ok_or(CodecError::TooLarge)?;
    let size = u32::try_from(total).map_err(|_| CodecError::TooLarge)?;
    let mut data = Vec::with_capacity(total);
    data.extend_from_slice(&size.to_le_bytes());
    data.extend_from_slice(body);
    packet(device_index, packet_id, &data)
}

/// `UPDATEMODE`: `u32` size (equal to the header's `data_size`), `i32` mode index, the mode
/// record. A negative mode index is never encoded.
///
/// # Errors
/// [`CodecError::Bound`] for a mode beyond the bounds or a negative index,
/// [`CodecError::UnsupportedProtocol`].
pub fn encode_update_mode(
    device_index: u32,
    mode_index: i32,
    mode: &Mode,
    protocol: u32,
) -> Result<Vec<u8>, CodecError> {
    if mode_index < 0 {
        return Err(CodecError::Bound);
    }
    let record = encode_mode_record(mode, protocol)?;
    let mut body = Vec::with_capacity(record.len().saturating_add(4));
    body.extend_from_slice(&mode_index.to_le_bytes());
    body.extend_from_slice(&record);
    sized_packet(device_index, PKT_UPDATEMODE, &body)
}

/// `UPDATELEDS`: `u32` size (equal to the header's `data_size`), `u16` count, the colours.
///
/// # Errors
/// [`CodecError::Bound`] above [`MAX_LEDS`].
pub fn encode_update_leds(device_index: u32, colors: &[u32]) -> Result<Vec<u8>, CodecError> {
    let mut w = Writer::default();
    w.count(colors.len(), MAX_LEDS)?;
    for c in colors {
        w.u32(*c);
    }
    sized_packet(device_index, PKT_UPDATELEDS, &w.out)
}

// ---------------------------------------------------------------------------------------
// Mode records
// ---------------------------------------------------------------------------------------

fn write_mode(w: &mut Writer, mode: &Mode) -> Result<(), CodecError> {
    w.string(&mode.name)?;
    w.i32(mode.value);
    w.u32(mode.flags);
    w.u32(mode.speed_min);
    w.u32(mode.speed_max);
    // Protocol 3 and 4 both carry the brightness fields (the only accepted versions).
    w.u32(mode.brightness_min);
    w.u32(mode.brightness_max);
    w.u32(mode.colors_min);
    w.u32(mode.colors_max);
    w.u32(mode.speed);
    w.u32(mode.brightness);
    w.u32(mode.direction);
    w.u32(mode.color_mode);
    w.count(mode.colors.len(), MAX_COLORS)?;
    for c in &mode.colors {
        w.u32(*c);
    }
    Ok(())
}

/// The smallest mode record: a one-byte string, twelve 32-bit fields, a `u16` count.
const MIN_MODE_BYTES: usize = 3 + 12 * 4 + 2;

fn read_mode(r: &mut Cursor<'_>) -> Result<Mode, CodecError> {
    let name = r.string()?;
    let value = r.i32()?;
    let flags = r.u32()?;
    let speed_min = r.u32()?;
    let speed_max = r.u32()?;
    let brightness_min = r.u32()?;
    let brightness_max = r.u32()?;
    let colors_min = r.u32()?;
    let colors_max = r.u32()?;
    let speed = r.u32()?;
    let brightness = r.u32()?;
    let direction = r.u32()?;
    let color_mode = r.u32()?;
    let count = usize::from(r.u16()?);
    if count > MAX_COLORS {
        return Err(CodecError::Bound);
    }
    let colors = r.u32s(count)?;
    Ok(Mode {
        name,
        value,
        flags,
        speed_min,
        speed_max,
        brightness_min,
        brightness_max,
        colors_min,
        colors_max,
        speed,
        brightness,
        direction,
        color_mode,
        colors,
    })
}

/// The mode record alone (name through colours), as stored in the restore record.
///
/// # Errors
/// [`CodecError::Bound`], [`CodecError::UnsupportedProtocol`].
pub fn encode_mode_record(mode: &Mode, protocol: u32) -> Result<Vec<u8>, CodecError> {
    check_protocol(protocol)?;
    let mut w = Writer::default();
    write_mode(&mut w, mode)?;
    Ok(w.out)
}

/// Parses exactly one mode record (no trailing bytes).
///
/// # Errors
/// Any [`CodecError`].
pub fn parse_mode_record(bytes: &[u8], protocol: u32) -> Result<Mode, CodecError> {
    check_protocol(protocol)?;
    let mut r = Cursor::new(bytes);
    let mode = read_mode(&mut r)?;
    r.finish()?;
    Ok(mode)
}

// ---------------------------------------------------------------------------------------
// Controller descriptions
// ---------------------------------------------------------------------------------------

/// Encodes a controller description (the data of a `REQUEST_CONTROLLER_DATA` reply, starting
/// with its `u32` size).
///
/// # Errors
/// [`CodecError::Bound`] when a count or the matrix cannot be framed,
/// [`CodecError::UnsupportedProtocol`].
pub fn encode_controller(controller: &Controller, protocol: u32) -> Result<Vec<u8>, CodecError> {
    check_protocol(protocol)?;
    let mut w = Writer::default();
    w.u32(0);
    w.i32(controller.device_type);
    for s in [
        &controller.name,
        &controller.vendor,
        &controller.description,
        &controller.version,
        &controller.serial,
        &controller.location,
    ] {
        w.string(s)?;
    }
    w.count(controller.modes.len(), MAX_MODES)?;
    w.i32(i32::try_from(controller.active_mode).map_err(|_| CodecError::BadActiveMode)?);
    for m in &controller.modes {
        write_mode(&mut w, m)?;
    }
    w.count(controller.zones.len(), MAX_ZONES)?;
    for z in &controller.zones {
        w.string(&z.name)?;
        w.i32(z.zone_type);
        w.u32(z.leds_min);
        w.u32(z.leds_max);
        w.u32(z.leds_count);
        match &z.matrix {
            None => w.u16(0),
            Some(m) => {
                let len = m
                    .cells
                    .len()
                    .checked_mul(4)
                    .and_then(|n| n.checked_add(8))
                    .ok_or(CodecError::Bound)?;
                w.u16(u16::try_from(len).map_err(|_| CodecError::Bound)?);
                w.u32(m.height);
                w.u32(m.width);
                for cell in &m.cells {
                    w.u32(*cell);
                }
            }
        }
        if protocol >= 4 {
            w.count(z.segments.len(), MAX_SEGMENTS)?;
            for s in &z.segments {
                w.string(&s.name)?;
                w.i32(s.segment_type);
                w.u32(s.start_idx);
                w.u32(s.leds_count);
            }
        }
    }
    w.count(controller.leds.len(), MAX_LEDS)?;
    for l in &controller.leds {
        w.string(&l.name)?;
        w.u32(l.value);
    }
    w.count(controller.colors.len(), MAX_COLORS)?;
    for c in &controller.colors {
        w.u32(*c);
    }
    let size = u32::try_from(w.out.len()).map_err(|_| CodecError::TooLarge)?;
    if size > MAX_PACKET_BYTES {
        return Err(CodecError::TooLarge);
    }
    let mut out = w.out;
    for (slot, byte) in out.iter_mut().zip(size.to_le_bytes()) {
        *slot = byte;
    }
    Ok(out)
}

fn read_matrix(r: &mut Cursor<'_>) -> Result<Option<Matrix>, CodecError> {
    let len = usize::from(r.u16()?);
    if len == 0 {
        return Ok(None);
    }
    let cells_bytes = len.checked_sub(8).ok_or(CodecError::BadMatrix)?;
    if cells_bytes % 4 != 0 {
        return Err(CodecError::BadMatrix);
    }
    let height = r.u32()?;
    let width = r.u32()?;
    let cells = u64::from(height)
        .checked_mul(u64::from(width))
        .ok_or(CodecError::BadMatrix)?;
    let framed = u64::try_from(cells_bytes / 4).map_err(|_| CodecError::BadMatrix)?;
    if cells != framed {
        return Err(CodecError::BadMatrix);
    }
    let count = usize::try_from(cells).map_err(|_| CodecError::BadMatrix)?;
    if count > MAX_MATRIX_CELLS {
        return Err(CodecError::Bound);
    }
    let cells = r.u32s(count)?;
    Ok(Some(Matrix {
        height,
        width,
        cells,
    }))
}

/// The smallest zone: a one-byte name, the type and three counts, a `u16` matrix length
/// (plus a `u16` segment count in v4, not counted here).
const MIN_ZONE_BYTES: usize = 3 + 4 * 4 + 2;
/// The smallest segment: a one-byte name, the type, the start and the count.
const MIN_SEGMENT_BYTES: usize = 3 + 3 * 4;
/// The smallest LED: a one-byte name and its value.
const MIN_LED_BYTES: usize = 3 + 4;

fn read_zone(r: &mut Cursor<'_>, protocol: u32) -> Result<Zone, CodecError> {
    let name = r.string()?;
    let zone_type = r.i32()?;
    let leds_min = r.u32()?;
    let leds_max = r.u32()?;
    let leds_count = r.u32()?;
    let matrix = read_matrix(r)?;
    let mut segments = Vec::new();
    if protocol >= 4 {
        let count = usize::from(r.u16()?);
        if count > MAX_SEGMENTS {
            return Err(CodecError::Bound);
        }
        r.fits(count, MIN_SEGMENT_BYTES)?;
        segments.reserve_exact(count);
        for _ in 0..count {
            segments.push(Segment {
                name: r.string()?,
                segment_type: r.i32()?,
                start_idx: r.u32()?,
                leds_count: r.u32()?,
            });
        }
    }
    Ok(Zone {
        name,
        zone_type,
        leds_min,
        leds_max,
        leds_count,
        matrix,
        segments,
    })
}

/// Parses a controller description with a cursor that never indexes past its slice; every
/// bound is checked before any allocation.
///
/// # Errors
/// Any [`CodecError`].
pub fn parse_controller(data: &[u8], protocol: u32) -> Result<Controller, CodecError> {
    check_protocol(protocol)?;
    let mut r = Cursor::new(data);
    let size = r.u32()?;
    if usize::try_from(size).ok() != Some(data.len()) {
        return Err(CodecError::SizeMismatch);
    }
    let device_type = r.i32()?;
    let name = r.string()?;
    let vendor = r.string()?;
    let description = r.string()?;
    let version = r.string()?;
    let serial = r.string()?;
    let location = r.string()?;

    let modes_count = usize::from(r.u16()?);
    if modes_count > MAX_MODES {
        return Err(CodecError::Bound);
    }
    let active = r.i32()?;
    r.fits(modes_count, MIN_MODE_BYTES)?;
    let mut modes = Vec::with_capacity(modes_count);
    for _ in 0..modes_count {
        modes.push(read_mode(&mut r)?);
    }
    let active_mode = usize::try_from(active).map_err(|_| CodecError::BadActiveMode)?;
    if active_mode >= modes.len() {
        return Err(CodecError::BadActiveMode);
    }

    let zones_count = usize::from(r.u16()?);
    if zones_count > MAX_ZONES {
        return Err(CodecError::Bound);
    }
    r.fits(zones_count, MIN_ZONE_BYTES)?;
    let mut zones = Vec::with_capacity(zones_count);
    for _ in 0..zones_count {
        zones.push(read_zone(&mut r, protocol)?);
    }

    let leds_count = usize::from(r.u16()?);
    if leds_count > MAX_LEDS {
        return Err(CodecError::Bound);
    }
    r.fits(leds_count, MIN_LED_BYTES)?;
    let mut leds = Vec::with_capacity(leds_count);
    for _ in 0..leds_count {
        leds.push(Led {
            name: r.string()?,
            value: r.u32()?,
        });
    }

    let colors_count = usize::from(r.u16()?);
    if colors_count > MAX_COLORS {
        return Err(CodecError::Bound);
    }
    if colors_count != leds.len() {
        return Err(CodecError::ColorCountMismatch);
    }
    let colors = r.u32s(colors_count)?;
    r.finish()?;
    Ok(Controller {
        device_type,
        name,
        vendor,
        description,
        version,
        serial,
        location,
        modes,
        active_mode,
        zones,
        leds,
        colors,
    })
}

/// Parses a `u32` reply (protocol version).
///
/// # Errors
/// [`CodecError::Truncated`], [`CodecError::TrailingBytes`].
pub fn parse_u32_reply(data: &[u8]) -> Result<u32, CodecError> {
    let mut r = Cursor::new(data);
    let v = r.u32()?;
    r.finish()?;
    Ok(v)
}

/// Parses the controller count reply, bounded by [`MAX_CONTROLLERS`].
///
/// # Errors
/// [`CodecError::Bound`] above the bound, or a [`parse_u32_reply`] error.
pub fn parse_controller_count(data: &[u8]) -> Result<u32, CodecError> {
    let n = parse_u32_reply(data)?;
    if n > MAX_CONTROLLERS {
        return Err(CodecError::Bound);
    }
    Ok(n)
}

/// `min(server, CLIENT_PROTOCOL_MAX)`, refused below [`CLIENT_PROTOCOL_MIN`].
///
/// # Errors
/// [`CodecError::UnsupportedProtocol`].
pub fn negotiate_version(server: u32) -> Result<u32, CodecError> {
    let v = server.min(CLIENT_PROTOCOL_MAX);
    if v < CLIENT_PROTOCOL_MIN {
        return Err(CodecError::UnsupportedProtocol);
    }
    Ok(v)
}
