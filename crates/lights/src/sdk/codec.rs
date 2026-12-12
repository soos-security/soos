//! OpenRGB SDK wire codec (spec §3.3): the 16-byte header, the seven request encoders and the
//! bounded, defensive controller parser. Layouts from the OpenRGB 1.0rc3 sources
//! (`NetworkProtocol.h`, `NetworkServer.cpp`, `RGBController.cpp`).
//!
//! Phase 2 (TDD Red) skeleton: the types and signatures are the contract; the bodies are
//! deliberately incomplete.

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
        [0; HEADER_LEN]
    }

    /// Decodes and bounds a header (magic, `data_size <= MAX_PACKET_BYTES`).
    ///
    /// # Errors
    /// [`CodecError::BadMagic`], [`CodecError::TooLarge`].
    pub fn decode(_bytes: &[u8; HEADER_LEN]) -> Result<Self, CodecError> {
        Err(CodecError::BadMagic)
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

/// `REQUEST_PROTOCOL_VERSION` with the client maximum (header and data).
#[must_use]
pub fn encode_request_protocol_version(_client_max: u32) -> Vec<u8> {
    Vec::new()
}

/// `SET_CLIENT_NAME` with the NUL-terminated [`CLIENT_NAME`].
#[must_use]
pub fn encode_set_client_name() -> Vec<u8> {
    Vec::new()
}

/// `REQUEST_CONTROLLER_COUNT` (no data).
#[must_use]
pub fn encode_request_controller_count() -> Vec<u8> {
    Vec::new()
}

/// `REQUEST_CONTROLLER_DATA` for a device, with the protocol version as data.
#[must_use]
pub fn encode_request_controller_data(_device_index: u32, _protocol: u32) -> Vec<u8> {
    Vec::new()
}

/// `SETCUSTOMMODE` for a device (no data).
#[must_use]
pub fn encode_set_custom_mode(_device_index: u32) -> Vec<u8> {
    Vec::new()
}

/// `UPDATEMODE`: `u32` size (equal to the header's `data_size`), `i32` mode index, the mode
/// record.
///
/// # Errors
/// [`CodecError::Bound`] for a mode beyond the bounds, [`CodecError::UnsupportedProtocol`].
pub fn encode_update_mode(
    _device_index: u32,
    _mode_index: i32,
    _mode: &Mode,
    _protocol: u32,
) -> Result<Vec<u8>, CodecError> {
    Ok(Vec::new())
}

/// `UPDATELEDS`: `u32` size (equal to the header's `data_size`), `u16` count, the colours.
///
/// # Errors
/// [`CodecError::Bound`] above [`MAX_LEDS`].
pub fn encode_update_leds(_device_index: u32, _colors: &[u32]) -> Result<Vec<u8>, CodecError> {
    Ok(Vec::new())
}

/// The mode record alone (name through colours), as stored in the restore record.
///
/// # Errors
/// [`CodecError::Bound`], [`CodecError::UnsupportedProtocol`].
pub fn encode_mode_record(_mode: &Mode, _protocol: u32) -> Result<Vec<u8>, CodecError> {
    Ok(Vec::new())
}

/// Parses exactly one mode record (no trailing bytes).
///
/// # Errors
/// Any [`CodecError`].
pub fn parse_mode_record(_bytes: &[u8], _protocol: u32) -> Result<Mode, CodecError> {
    Err(CodecError::Truncated)
}

/// Encodes a controller description (the data of a `REQUEST_CONTROLLER_DATA` reply, starting
/// with its `u32` size).
///
/// # Errors
/// [`CodecError::Bound`] when a count or the matrix cannot be framed,
/// [`CodecError::UnsupportedProtocol`].
pub fn encode_controller(_controller: &Controller, _protocol: u32) -> Result<Vec<u8>, CodecError> {
    Ok(Vec::new())
}

/// Parses a controller description with a cursor that never indexes past its slice; every
/// bound is checked before any allocation.
///
/// # Errors
/// Any [`CodecError`].
pub fn parse_controller(_data: &[u8], _protocol: u32) -> Result<Controller, CodecError> {
    Err(CodecError::Truncated)
}

/// Parses a `u32` reply (protocol version).
///
/// # Errors
/// [`CodecError::Truncated`], [`CodecError::TrailingBytes`].
pub fn parse_u32_reply(_data: &[u8]) -> Result<u32, CodecError> {
    Err(CodecError::Truncated)
}

/// Parses the controller count reply, bounded by [`MAX_CONTROLLERS`].
///
/// # Errors
/// [`CodecError::Bound`] above the bound, or a [`parse_u32_reply`] error.
pub fn parse_controller_count(_data: &[u8]) -> Result<u32, CodecError> {
    Err(CodecError::Truncated)
}

/// `min(server, CLIENT_PROTOCOL_MAX)`, refused below [`CLIENT_PROTOCOL_MIN`].
///
/// # Errors
/// [`CodecError::UnsupportedProtocol`].
pub fn negotiate_version(_server: u32) -> Result<u32, CodecError> {
    Err(CodecError::UnsupportedProtocol)
}
