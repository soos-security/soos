//! V4L2 capture-path validation and streaming loop (GitHub #192, #193, #194).
//!
//! - **Driver format validation** (#192): `VIDIOC_S_FMT` may substitute the pixel format and pad
//!   rows. [`validate_negotiated_format`] adopts the driver-returned fourcc only when its memory
//!   layout is known, and records `bytesperline` so padded rows can be removed.
//! - **Captured buffer validation** (#192): [`validate_captured_buffer`] skips
//!   `V4L2_BUF_FLAG_ERROR` buffers, bounds `bytesused`, rejects short uncompressed buffers and
//!   de-strides padded rows, so every published [`Frame`] matches
//!   [`PixelFormat::expected_buffer_size`] exactly.
//! - **Frame rate** (#193): [`apply_frame_rate`] sends [`requested_frame_interval`] with
//!   `VIDIOC_S_PARM` (a refusal is a non-fatal warning);
//!   `idle_fps` is a publication throttle shared with the mock ([`publish_due`],
//!   [`CameraConfig::publish_fps`]).
//! - **Bounded DQBUF wait** (#194): [`dqbuf_poll_timeout`] is clamped to 150-250 ms so that the
//!   capture thread re-checks its shutdown flag at least that often (Criterion C9); consecutive
//!   timeouts escalate to [`CameraError::Starved`] after [`MAX_STREAM_STALL`].
//! - **Driver capture time** (GitHub #503): a frame is stamped with the driver's
//!   `CLOCK_MONOTONIC` capture time when `V4L2_BUF_FLAG_TIMESTAMP_MONOTONIC` is set
//!   ([`driver_timestamp_ns`], [`frame_timestamp_ns`]), never later than its publication; a
//!   buffer older than [`stale_buffer_age_ns`] (the backlog drained after a stall) is not
//!   published, and a jump in the driver sequence ([`driver_sequence_jumped`]) publishes the
//!   first fresh frame past the idle throttle so it replaces any backlog frame.

use crate::config::CameraConfig;
use crate::deep_grey::DeepGreyFormat;
use crate::error::CameraError;
use crate::frame::{Frame, PixelFormat};
use crate::ir_lamp::{mean_luma, UnlitFilter};
use crate::sensor::SensorType;
use arc_swap::ArcSwapOption;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use thiserror::Error;
use tracing::{debug, info, warn};

/// Lower bound of the DQBUF poll timeout.
pub const MIN_DQBUF_POLL_TIMEOUT: Duration = Duration::from_millis(150);
/// Upper bound of the DQBUF poll timeout: the capture thread never blocks longer than this
/// between two checks of its shutdown flag.
pub const MAX_DQBUF_POLL_TIMEOUT: Duration = Duration::from_millis(250);
/// Criterion C9: dropping a camera manager completes within this budget.
pub const C9_SHUTDOWN_BUDGET: Duration = Duration::from_millis(500);
/// Continuous time without a dequeued buffer after which the stream is reported
/// [`CameraError::Starved`] and the device is reopened (the pre-#194 single-poll tolerance).
pub const MAX_STREAM_STALL: Duration = Duration::from_millis(2000);
/// Consecutive rejected (corrupted, short or error-flagged) buffers after which the device is
/// reopened instead of silently dropping frames forever (about one second at 30 fps).
pub const MAX_CONSECUTIVE_REJECTED_FRAMES: u32 = 30;

/// Rate used when a configuration carries a zero frame rate (struct literal bypassing the
/// builder clamp).
const FALLBACK_FPS: u32 = 30;

/// `V4L2_BUF_FLAG_TIMESTAMP_MASK`: the bits of `v4l2_buffer.flags` naming the timestamp clock.
pub const V4L2_BUF_FLAG_TIMESTAMP_MASK: u32 = 0x0000_e000;
/// `V4L2_BUF_FLAG_TIMESTAMP_MONOTONIC`: the buffer timestamp was taken from `CLOCK_MONOTONIC`.
pub const V4L2_BUF_FLAG_TIMESTAMP_MONOTONIC: u32 = 0x0000_2000;
/// Floor of [`stale_buffer_age_ns`]: a buffer whose driver capture time is at least this old at
/// publication is never published (GitHub #503).
pub const MIN_STALE_BUFFER_AGE: Duration = Duration::from_millis(250);
/// Frame intervals of [`stale_buffer_age_ns`] at the configured rate (GitHub #503).
pub const STALE_BUFFER_FRAME_INTERVALS: u64 = 4;
/// Consecutive stale buffers after which the driver clock is distrusted (GitHub #503). A drained
/// backlog is at most the 4 MMAP buffers, so a longer run means the driver stamps are not
/// `CLOCK_MONOTONIC` despite the flag: the publication stamp is used instead of silently
/// dropping every frame, until [`MIN_CONSECUTIVE_FRESH_BUFFERS`] restore the trust.
pub const MAX_CONSECUTIVE_STALE_BUFFERS: u32 = 30;
/// Consecutive fresh driver stamps (younger than [`stale_buffer_age_ns`]) after which a
/// distrusted driver clock is trusted again for the stream (GitHub #503). Twice the 4 MMAP
/// buffers, so a drained backlog can never complete the run by itself.
pub const MIN_CONSECUTIVE_FRESH_BUFFERS: u32 = 8;

/// How [`DriverClockTrust::classify`] stamps one dequeued buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BufferStamp {
    /// Publish the buffer with this monotonic timestamp (nanoseconds).
    Publish(u64),
    /// The buffer is backlog from a stall: drop it (not a rejection, no sequence consumed).
    Stale,
}

/// Trust transition reported by [`DriverClockTrust::classify`], logged once by the loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriverClockEvent {
    /// No transition.
    None,
    /// [`MAX_CONSECUTIVE_STALE_BUFFERS`] stale buffers in a row: the driver clock is distrusted.
    Distrusted,
    /// [`MIN_CONSECUTIVE_FRESH_BUFFERS`] fresh stamps in a row: the driver clock is trusted again.
    Retrusted,
}

/// Per-stream trust in the driver capture clock (GitHub #503).
///
/// Trusted, a buffer is stamped with [`frame_timestamp_ns`] and dropped when it is at least the
/// stale age old; a run of [`MAX_CONSECUTIVE_STALE_BUFFERS`] stale buffers distrusts the clock.
/// Distrusted, every buffer is published with the publication stamp (never dropped), and a run
/// of [`MIN_CONSECUTIVE_FRESH_BUFFERS`] fresh driver stamps restores the trust; a stale or
/// missing stamp restarts that run. Both counters saturate, so the state stays bounded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriverClockTrust {
    trusted: bool,
    stale_run: u32,
    fresh_run: u32,
}

impl Default for DriverClockTrust {
    fn default() -> Self {
        Self::new()
    }
}

impl DriverClockTrust {
    /// A new stream trusts the driver clock.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            trusted: true,
            stale_run: 0,
            fresh_run: 0,
        }
    }

    /// Returns whether the driver capture clock is currently trusted.
    #[must_use]
    pub const fn is_trusted(&self) -> bool {
        self.trusted
    }

    /// Classifies one dequeued buffer from its driver stamp (`None` when untrusted by the flags)
    /// and returns how to stamp it plus any trust transition.
    pub fn classify(
        &mut self,
        driver_ns: Option<u64>,
        stream_start_ns: u64,
        now_ns: u64,
        stale_age_ns: u64,
    ) -> (BufferStamp, DriverClockEvent) {
        if self.trusted {
            let timestamp_ns = frame_timestamp_ns(driver_ns, stream_start_ns, now_ns);
            if now_ns.saturating_sub(timestamp_ns) < stale_age_ns {
                self.stale_run = 0;
                return (BufferStamp::Publish(timestamp_ns), DriverClockEvent::None);
            }
            self.stale_run = self.stale_run.saturating_add(1);
            if self.stale_run < MAX_CONSECUTIVE_STALE_BUFFERS {
                return (BufferStamp::Stale, DriverClockEvent::None);
            }
            self.trusted = false;
            self.stale_run = 0;
            self.fresh_run = 0;
            return (BufferStamp::Stale, DriverClockEvent::Distrusted);
        }

        let fresh_stamp = driver_ns
            .map(|driver| frame_timestamp_ns(Some(driver), stream_start_ns, now_ns))
            .filter(|stamp| now_ns.saturating_sub(*stamp) < stale_age_ns);
        let Some(stamp) = fresh_stamp else {
            self.fresh_run = 0;
            return (BufferStamp::Publish(now_ns), DriverClockEvent::None);
        };
        self.fresh_run = self.fresh_run.saturating_add(1);
        if self.fresh_run < MIN_CONSECUTIVE_FRESH_BUFFERS {
            return (BufferStamp::Publish(now_ns), DriverClockEvent::None);
        }
        self.trusted = true;
        self.fresh_run = 0;
        self.stale_run = 0;
        (BufferStamp::Publish(stamp), DriverClockEvent::Retrusted)
    }
}

fn effective_fps(fps: u32) -> u32 {
    if fps == 0 {
        FALLBACK_FPS
    } else {
        fps
    }
}

/// Returns the DQBUF poll timeout for a stream running at `fps`: three frame intervals,
/// clamped to [`MIN_DQBUF_POLL_TIMEOUT`]..=[`MAX_DQBUF_POLL_TIMEOUT`].
pub fn dqbuf_poll_timeout(fps: u32) -> Duration {
    let fps = u64::from(effective_fps(fps));
    let three_intervals_ms = 3_000u64.checked_div(fps).unwrap_or(0);
    Duration::from_millis(three_intervals_ms).clamp(MIN_DQBUF_POLL_TIMEOUT, MAX_DQBUF_POLL_TIMEOUT)
}

/// Returns how many consecutive poll timeouts of `poll_timeout` make up [`MAX_STREAM_STALL`]
/// (rounded up, at least 1).
pub fn max_consecutive_poll_timeouts(poll_timeout: Duration) -> u32 {
    let poll = poll_timeout.as_nanos();
    if poll == 0 {
        return 1;
    }
    let count = MAX_STREAM_STALL.as_nanos().div_ceil(poll).max(1);
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// Frame interval `(numerator, denominator)` in seconds requested with `VIDIOC_S_PARM`.
pub fn requested_frame_interval(fps: u32) -> (u32, u32) {
    (1, effective_fps(fps))
}

/// Integer frame rate granted by the driver for a `numerator / denominator` second interval,
/// or `None` when the driver reported no usable interval.
pub fn granted_fps(numerator: u32, denominator: u32) -> Option<u32> {
    denominator.checked_div(numerator).filter(|fps| *fps > 0)
}

/// Result of the best-effort `VIDIOC_S_PARM` frame-rate request made by [`apply_frame_rate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameRateOutcome {
    /// The driver accepted the request and reported the interval it actually applied, which may
    /// differ from the requested one (drivers round to their closest supported interval).
    Granted {
        /// Frame rate that was requested (after the zero-rate fallback).
        requested_fps: u32,
        /// Granted frame-interval numerator in seconds.
        numerator: u32,
        /// Granted frame-interval denominator in seconds.
        denominator: u32,
    },
    /// The driver refused the request; streaming continues at the driver default rate.
    Refused {
        /// Frame rate that was requested (after the zero-rate fallback).
        requested_fps: u32,
    },
}

impl FrameRateOutcome {
    /// Integer frame rate granted by the driver, or `None` when it was refused or the granted
    /// interval is unusable (the caller then keeps the configured rate).
    pub fn granted_fps(&self) -> Option<u32> {
        match *self {
            Self::Granted {
                numerator,
                denominator,
                ..
            } => granted_fps(numerator, denominator),
            Self::Refused { .. } => None,
        }
    }
}

/// Requests the configured frame rate through `set_interval` (the `VIDIOC_S_PARM` ioctl in
/// production, a closure in tests) and logs the outcome (GitHub #193).
///
/// `set_interval(numerator, denominator)` receives the [`requested_frame_interval`] and returns
/// the interval the driver granted. A refusal is logged as a warning and never propagated: a
/// driver without frame-interval control simply streams at its default rate.
pub fn apply_frame_rate<F>(device_path: &Path, fps: u32, set_interval: F) -> FrameRateOutcome
where
    F: FnOnce(u32, u32) -> io::Result<(u32, u32)>,
{
    let (numerator, denominator) = requested_frame_interval(fps);
    match set_interval(numerator, denominator) {
        Ok((granted_num, granted_den)) => {
            let outcome = FrameRateOutcome::Granted {
                requested_fps: denominator,
                numerator: granted_num,
                denominator: granted_den,
            };
            info!(
                "Camera '{}' frame rate: requested {} fps, driver granted {}/{} s ({:?} fps)",
                device_path.display(),
                denominator,
                granted_num,
                granted_den,
                outcome.granted_fps()
            );
            outcome
        }
        Err(e) => {
            warn!(
                "Camera '{}' did not accept a {} fps frame interval ({}); streaming at the driver default",
                device_path.display(),
                denominator,
                e
            );
            FrameRateOutcome::Refused {
                requested_fps: denominator,
            }
        }
    }
}

/// Returns whether a frame should be published given the time since the last published frame.
///
/// At the full rate every hardware frame is published. Below it (the `idle_fps` throttle),
/// a frame is published once one throttled interval has elapsed, with half a hardware frame
/// interval of tolerance for dequeue jitter.
pub fn publish_due(since_last: Option<Duration>, publish_fps: u32, full_fps: u32) -> bool {
    let full_fps = effective_fps(full_fps);
    if publish_fps == 0 || publish_fps >= full_fps {
        return true;
    }
    let Some(elapsed) = since_last else {
        return true;
    };
    let interval = Duration::from_micros(
        1_000_000u64
            .checked_div(u64::from(publish_fps))
            .unwrap_or(0),
    );
    let tolerance = Duration::from_micros(
        1_000_000u64
            .checked_div(u64::from(full_fps))
            .and_then(|us| us.checked_div(2))
            .unwrap_or(0),
    );
    elapsed.saturating_add(tolerance) >= interval
}

/// Capture format actually granted by the driver (`VIDIOC_S_FMT` result).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NegotiatedFormat {
    /// Pixel format of the buffers the driver will deliver (the driver-returned fourcc).
    pub format: PixelFormat,
    /// Granted frame width in pixels.
    pub width: u32,
    /// Granted frame height in pixels.
    pub height: u32,
    /// Bytes between the starts of two rows; `0` for compressed formats.
    pub bytes_per_line: u32,
    /// Whether the driver substituted a different format than the one requested.
    pub substituted: bool,
}

/// Why a driver-returned format cannot be streamed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FormatValidationError {
    /// The driver returned a fourcc whose memory layout is not supported.
    #[error("driver returned unsupported pixel format '{actual}' for requested '{requested}'")]
    UnsupportedFourcc {
        /// Requested fourcc.
        requested: String,
        /// Driver-returned fourcc (escaped).
        actual: String,
    },
    /// The driver returned a frame size that cannot be streamed with this format.
    #[error("driver returned invalid frame size {width}x{height} for {format:?}")]
    InvalidDimensions {
        /// Driver-returned format.
        format: PixelFormat,
        /// Driver-returned width.
        width: u32,
        /// Driver-returned height.
        height: u32,
    },
    /// The driver-returned stride cannot hold one row of pixels.
    #[error(
        "driver stride {bytes_per_line} is smaller than a {format:?} row of {row_bytes} bytes"
    )]
    StrideTooSmall {
        /// Driver-returned format.
        format: PixelFormat,
        /// Driver-returned `bytesperline`.
        bytes_per_line: u32,
        /// Bytes of pixel data in one row.
        row_bytes: usize,
    },
}

/// Why a dequeued buffer was not published.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FrameRejection {
    /// The driver flagged the buffer with `V4L2_BUF_FLAG_ERROR` (corrupted data).
    #[error("driver flagged the buffer as corrupted (V4L2_BUF_FLAG_ERROR)")]
    ErrorFlag,
    /// `bytesused` exceeds the mapped buffer.
    #[error("bytesused {bytesused} exceeds the mapped buffer of {capacity} bytes")]
    BytesUsedExceedsBuffer {
        /// Driver-reported `bytesused`.
        bytesused: u32,
        /// Mapped buffer length.
        capacity: usize,
    },
    /// The buffer is shorter than the negotiated frame.
    #[error("buffer holds {actual} bytes, the negotiated frame needs {expected}")]
    ShortBuffer {
        /// Bytes required by the negotiated layout.
        expected: usize,
        /// Bytes available.
        actual: usize,
    },
    /// A compressed buffer carries no payload.
    #[error("compressed buffer carries no payload")]
    EmptyPayload,
}

/// Maps a driver-returned fourcc to a [`PixelFormat`] whose memory layout matches exactly.
///
/// Stricter than [`crate::fourcc_to_pixel_format`]: `BGR3` (swapped channels) and `RGB4`
/// (four bytes per pixel) are never labelled [`PixelFormat::Rgb24`].
fn layout_pixel_format(fourcc: [u8; 4]) -> Option<PixelFormat> {
    match &fourcc {
        b"RGB3" => Some(PixelFormat::Rgb24),
        b"YUYV" => Some(PixelFormat::Yuyv),
        b"NV12" => Some(PixelFormat::Nv12),
        b"MJPG" => Some(PixelFormat::Mjpeg),
        b"GREY" | b"Y800" | b"Y8  " => Some(PixelFormat::Grey),
        _ => None,
    }
}

/// Bytes of pixel data in one row, or `None` for compressed formats.
fn row_bytes(format: PixelFormat, width: u32) -> Option<usize> {
    let width = usize::try_from(width).ok()?;
    match format {
        PixelFormat::Yuyv => width.checked_mul(2),
        PixelFormat::Rgb24 => width.checked_mul(3),
        PixelFormat::Grey | PixelFormat::Nv12 => Some(width),
        PixelFormat::Mjpeg => None,
    }
}

/// Number of `bytes_per_line` rows in a frame (NV12 adds a half-height chroma plane).
fn stride_rows(format: PixelFormat, height: u32) -> Option<usize> {
    let height = usize::try_from(height).ok()?;
    match format {
        PixelFormat::Nv12 => height.checked_add(height.checked_div(2)?),
        _ => Some(height),
    }
}

/// Validates the format returned by `VIDIOC_S_FMT` against the request.
///
/// A driver substitution is adopted (and the frames labelled with it) only when the returned
/// fourcc has a known layout; `bytes_per_line == 0` means tightly packed rows.
///
/// # Errors
///
/// [`FormatValidationError`] when the fourcc layout is unknown, a dimension is zero (or odd
/// for NV12), the frame size overflows, or the stride cannot hold a row.
pub fn validate_negotiated_format(
    requested: PixelFormat,
    actual_fourcc: [u8; 4],
    width: u32,
    height: u32,
    bytes_per_line: u32,
) -> Result<NegotiatedFormat, FormatValidationError> {
    let format = layout_pixel_format(actual_fourcc).ok_or_else(|| {
        FormatValidationError::UnsupportedFourcc {
            requested: requested.fourcc_str().to_string(),
            actual: actual_fourcc.as_slice().escape_ascii().to_string(),
        }
    })?;
    let invalid = FormatValidationError::InvalidDimensions {
        format,
        width,
        height,
    };
    if width == 0 || height == 0 {
        return Err(invalid);
    }
    if format == PixelFormat::Nv12 && (!width.is_multiple_of(2) || !height.is_multiple_of(2)) {
        return Err(invalid);
    }
    let bytes_per_line = match row_bytes(format, width) {
        None => 0,
        Some(row) => {
            let row_u32 = u32::try_from(row).map_err(|_| invalid.clone())?;
            let stride = if bytes_per_line == 0 {
                row_u32
            } else if bytes_per_line < row_u32 {
                return Err(FormatValidationError::StrideTooSmall {
                    format,
                    bytes_per_line,
                    row_bytes: row,
                });
            } else {
                bytes_per_line
            };
            let rows = stride_rows(format, height).ok_or_else(|| invalid.clone())?;
            usize::try_from(stride)
                .ok()
                .and_then(|s| s.checked_mul(rows))
                .ok_or(invalid)?;
            stride
        }
    };
    Ok(NegotiatedFormat {
        format,
        width,
        height,
        bytes_per_line,
        substituted: format != requested,
    })
}

/// Validates a deep-greyscale (`Y8I`, `Y10`, `Y12`, `Y16`) format returned by `VIDIOC_S_FMT`
/// (GitHub #192 applied to the #195 deep-greyscale path).
///
/// The returned layout describes the *delivered* frames ([`PixelFormat::Grey`], `width` x
/// `height`), while `bytes_per_line` keeps the driver's wire stride (2 bytes per pixel, `0`
/// meaning tight rows) consumed by [`validate_deep_grey_buffer`]. `substituted` is set when
/// `requested` was not greyscale.
///
/// # Errors
///
/// [`FormatValidationError`] when a dimension is zero, the frame size overflows, or the stride
/// cannot hold one 16-bit row.
pub fn validate_deep_grey_format(
    requested: PixelFormat,
    width: u32,
    height: u32,
    bytes_per_line: u32,
) -> Result<NegotiatedFormat, FormatValidationError> {
    let invalid = FormatValidationError::InvalidDimensions {
        format: PixelFormat::Grey,
        width,
        height,
    };
    if width == 0 || height == 0 {
        return Err(invalid);
    }
    let row = width.checked_mul(2).ok_or_else(|| invalid.clone())?;
    let stride = if bytes_per_line == 0 {
        row
    } else if bytes_per_line < row {
        return Err(FormatValidationError::StrideTooSmall {
            format: PixelFormat::Grey,
            bytes_per_line,
            row_bytes: usize::try_from(row).unwrap_or(usize::MAX),
        });
    } else {
        bytes_per_line
    };
    usize::try_from(stride)
        .ok()
        .zip(usize::try_from(height).ok())
        .and_then(|(s, h)| s.checked_mul(h))
        .ok_or(invalid)?;
    Ok(NegotiatedFormat {
        format: PixelFormat::Grey,
        width,
        height,
        bytes_per_line: stride,
        substituted: requested != PixelFormat::Grey,
    })
}

/// Validates one deep-greyscale buffer and normalises it to packed 8-bit greyscale.
///
/// Applies the same error-flag and `bytesused` checks as [`validate_captured_buffer`], then
/// [`DeepGreyFormat::to_grey8`] with the wire stride recorded in `layout.bytes_per_line`; the
/// result is exactly `width * height` bytes.
///
/// # Errors
///
/// [`FrameRejection`] when the buffer is error-flagged, `bytesused` exceeds the mapping, or
/// the buffer is shorter than the negotiated frame.
pub fn validate_deep_grey_buffer(
    buf: &[u8],
    meta: BufferMeta,
    layout: &NegotiatedFormat,
    deep: DeepGreyFormat,
) -> Result<Vec<u8>, FrameRejection> {
    if meta.error_flag {
        return Err(FrameRejection::ErrorFlag);
    }
    let used = usize::try_from(meta.bytesused).unwrap_or(usize::MAX);
    if used > buf.len() {
        return Err(FrameRejection::BytesUsedExceedsBuffer {
            bytesused: meta.bytesused,
            capacity: buf.len(),
        });
    }
    let payload = if used == 0 {
        buf
    } else {
        buf.get(..used).unwrap_or(buf)
    };
    deep.to_grey8(payload, layout.width, layout.height, layout.bytes_per_line)
        .ok_or_else(|| {
            let rows = usize::try_from(layout.height).unwrap_or(usize::MAX);
            let stride = usize::try_from(layout.bytes_per_line).unwrap_or(usize::MAX);
            let row = usize::try_from(layout.width)
                .unwrap_or(usize::MAX)
                .saturating_mul(2);
            FrameRejection::ShortBuffer {
                expected: rows
                    .saturating_sub(1)
                    .saturating_mul(stride)
                    .saturating_add(row),
                actual: payload.len(),
            }
        })
}

/// Metadata of one dequeued buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BufferMeta {
    /// Driver-reported bytes of payload (`0`: not reported).
    pub bytesused: u32,
    /// Whether `V4L2_BUF_FLAG_ERROR` is set.
    pub error_flag: bool,
    /// Driver capture time in `CLOCK_MONOTONIC` nanoseconds, `Some` only when the driver set
    /// `V4L2_BUF_FLAG_TIMESTAMP_MONOTONIC` and the stamp is valid ([`driver_timestamp_ns`]);
    /// `None` keeps the publication stamp (GitHub #503).
    pub timestamp_ns: Option<u64>,
    /// Driver frame counter (`v4l2_buffer.sequence`), used to detect frames the driver dropped
    /// while every buffer was full ([`driver_sequence_jumped`]).
    pub sequence: u32,
}

/// Returns whether `v4l2_buffer.flags` declares a `CLOCK_MONOTONIC` timestamp.
#[must_use]
pub fn timestamp_is_monotonic(flags: u32) -> bool {
    flags & V4L2_BUF_FLAG_TIMESTAMP_MASK == V4L2_BUF_FLAG_TIMESTAMP_MONOTONIC
}

/// Converts a driver buffer timestamp (`timeval`) to `CLOCK_MONOTONIC` nanoseconds.
///
/// `None` (untrusted, the publication stamp is kept) when the clock is not monotonic, the stamp
/// is zero (not set by the driver), the microseconds are out of range or the value overflows.
#[must_use]
pub fn driver_timestamp_ns(monotonic: bool, sec: u64, usec: u64) -> Option<u64> {
    if !monotonic || usec >= 1_000_000 || (sec == 0 && usec == 0) {
        return None;
    }
    sec.checked_mul(1_000_000_000)?
        .checked_add(usec.checked_mul(1_000)?)
}

/// Converts the raw `v4l2_buffer` clock fields to a trusted driver capture time.
///
/// `flags` is `v4l2_buffer.flags`; `sec` and `usec` are the signed `timeval` fields (`time_t`,
/// widened to `i64` so 32-bit targets share the rule). A negative field is invalid and leaves
/// the stamp untrusted (`None`), like a clock other than `CLOCK_MONOTONIC`
/// ([`timestamp_is_monotonic`]) or any stamp [`driver_timestamp_ns`] refuses.
#[must_use]
pub fn buffer_timestamp_ns(flags: u32, sec: i64, usec: i64) -> Option<u64> {
    let sec = u64::try_from(sec).ok()?;
    let usec = u64::try_from(usec).ok()?;
    driver_timestamp_ns(timestamp_is_monotonic(flags), sec, usec)
}

/// Returns the timestamp of a published frame: the trusted driver capture time clamped to
/// `[stream_start_ns, now_ns]`, or `now_ns` when there is none.
///
/// The result is never later than the publication clock (a frame cannot look fresher than its
/// copy) and never earlier than the stream set-up (GitHub #331 stays true).
#[must_use]
pub fn frame_timestamp_ns(driver_ns: Option<u64>, stream_start_ns: u64, now_ns: u64) -> u64 {
    driver_ns.map_or(now_ns, |driver| driver.max(stream_start_ns).min(now_ns))
}

/// Age (nanoseconds) from which a dequeued buffer is the backlog of a stall and is not
/// published: [`STALE_BUFFER_FRAME_INTERVALS`] frame intervals at `fps`, at least
/// [`MIN_STALE_BUFFER_AGE`].
#[must_use]
pub fn stale_buffer_age_ns(fps: u32) -> u64 {
    let floor = u64::try_from(MIN_STALE_BUFFER_AGE.as_nanos()).unwrap_or(u64::MAX);
    let intervals = 1_000_000_000u64
        .checked_div(u64::from(effective_fps(fps)))
        .unwrap_or(0)
        .saturating_mul(STALE_BUFFER_FRAME_INTERVALS);
    intervals.max(floor)
}

/// Returns whether the driver skipped at least one frame between two dequeued buffers
/// (`current` more than one ahead of `previous`, modulo `u32` wrap-around). A repeated or
/// backwards counter is not a jump.
#[must_use]
pub fn driver_sequence_jumped(previous: Option<u32>, current: u32) -> bool {
    previous.is_some_and(|prev| {
        let ahead = current.wrapping_sub(prev);
        ahead > 1 && ahead < 1 << 31
    })
}

/// Validates one dequeued buffer against the negotiated layout and returns the frame payload.
///
/// Uncompressed payloads are returned tightly packed (padding removed), so their length is
/// exactly [`PixelFormat::expected_buffer_size`]; MJPEG payloads are returned as the first
/// `bytesused` bytes. No copy is made for a rejected buffer.
///
/// # Errors
///
/// [`FrameRejection`] when the buffer is error-flagged, `bytesused` exceeds the mapping, an
/// uncompressed buffer is short, or a compressed buffer is empty.
pub fn validate_captured_buffer(
    buf: &[u8],
    meta: BufferMeta,
    layout: &NegotiatedFormat,
) -> Result<Vec<u8>, FrameRejection> {
    if meta.error_flag {
        return Err(FrameRejection::ErrorFlag);
    }
    let used = usize::try_from(meta.bytesused).unwrap_or(usize::MAX);
    if used > buf.len() {
        return Err(FrameRejection::BytesUsedExceedsBuffer {
            bytesused: meta.bytesused,
            capacity: buf.len(),
        });
    }
    let payload = if used == 0 {
        buf
    } else {
        buf.get(..used).unwrap_or(buf)
    };

    let Some(row) = row_bytes(layout.format, layout.width) else {
        if used == 0 || payload.is_empty() {
            return Err(FrameRejection::EmptyPayload);
        }
        return Ok(payload.to_vec());
    };

    let short = |expected: usize| FrameRejection::ShortBuffer {
        expected,
        actual: payload.len(),
    };
    let rows = stride_rows(layout.format, layout.height).unwrap_or(usize::MAX);
    let stride = usize::try_from(layout.bytes_per_line).unwrap_or(usize::MAX);
    let tight = row.checked_mul(rows).ok_or_else(|| short(usize::MAX))?;
    // The last row's padding is optional; its pixels are not.
    let required = rows
        .checked_sub(1)
        .and_then(|r| r.checked_mul(stride))
        .and_then(|b| b.checked_add(row))
        .ok_or_else(|| short(usize::MAX))?;
    if payload.len() < required {
        return Err(short(required));
    }
    if stride == row {
        return payload
            .get(..tight)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| short(tight));
    }
    let mut out = Vec::with_capacity(tight);
    for chunk in payload.chunks(stride).take(rows) {
        out.extend_from_slice(chunk.get(..row).ok_or_else(|| short(required))?);
    }
    Ok(out)
}

/// How the streaming loop ended without an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StreamExit {
    /// Shutdown was requested.
    Shutdown,
    /// The idle timeout elapsed: release the device (auto-standby).
    Suspend,
}

/// Abstraction over an MMAP capture stream, implemented by the V4L2 stream and by test doubles.
pub(crate) trait CaptureSource {
    /// Waits up to `timeout` for a filled buffer; `Ok(false)` on timeout.
    fn wait_ready(&mut self, timeout: Duration) -> io::Result<bool>;
    /// Re-queues the previously returned buffer and dequeues the next filled one (the first
    /// call queues every buffer and starts streaming).
    fn next_buffer(&mut self) -> io::Result<(&[u8], BufferMeta)>;
    /// Dequeues one filled buffer without re-queuing, discarding it. Used after
    /// [`CaptureSource::next_buffer`] timed out: its re-queued buffer is still owned by the
    /// driver, so calling `next_buffer` again would queue it twice.
    fn resync(&mut self) -> io::Result<()>;
}

/// Shared state the streaming loop publishes into.
pub(crate) struct StreamTargets<'a> {
    pub(crate) latest_frame: &'a ArcSwapOption<Frame>,
    pub(crate) is_ready: &'a AtomicBool,
    pub(crate) running: &'a AtomicBool,
    pub(crate) last_activity: &'a RwLock<Instant>,
    pub(crate) health: &'a AtomicU8,
    /// Encoded health value stored after each published frame.
    pub(crate) streaming_health: u8,
}

/// Per-stream parameters of the streaming loop.
pub(crate) struct StreamSettings<'a> {
    pub(crate) config: &'a CameraConfig,
    pub(crate) device_path: &'a Path,
    pub(crate) layout: NegotiatedFormat,
    pub(crate) sensor_type: SensorType,
    pub(crate) poll_timeout: Duration,
    /// Deep-greyscale wire format normalised to 8-bit greyscale (GitHub #195), `None` when the
    /// negotiated format is streamed natively.
    pub(crate) deep_grey: Option<DeepGreyFormat>,
    /// The infrared lamp is driven: unlit frames are not published (GitHub #1002).
    pub(crate) lamp_lit: bool,
}

fn dequeue_error(path: &Path, err: io::Error) -> CameraError {
    CameraError::from_ioctl_error(path.to_path_buf(), err, |reason| {
        CameraError::BufferDequeue {
            path: path.to_path_buf(),
            reason,
        }
    })
}

/// Streams frames from `source` until shutdown, auto-standby or an error.
///
/// Never blocks longer than `settings.poll_timeout` between two checks of `running`.
pub(crate) fn run_capture_loop<S: CaptureSource + ?Sized>(
    source: &mut S,
    settings: &StreamSettings<'_>,
    targets: &StreamTargets<'_>,
    clock_ns: &dyn Fn() -> u64,
) -> Result<StreamExit, CameraError> {
    let config = settings.config;
    let stall_limit = max_consecutive_poll_timeouts(settings.poll_timeout);
    let mut stalls: u32 = 0;
    let mut rejected: u32 = 0;
    let mut started = false;
    let mut resync_pending = false;
    let mut warmup_discarded: usize = 0;
    let mut sequence: u64 = 0;
    let mut last_published: Option<Instant> = None;
    // GitHub #503: every frame of this stream is captured after this reading (VIDIOC_STREAMON
    // runs at the first dequeue below), so it bounds the driver stamps from below.
    let stream_start_ns = clock_ns();
    let stale_age_ns = stale_buffer_age_ns(config.fps);
    let mut last_driver_sequence: Option<u32> = None;
    let mut clock_trust = DriverClockTrust::new();
    // Set by a driver sequence jump: the next valid fresh buffer is published past the idle
    // throttle, so it replaces any backlog frame already published. At most one forced
    // publication per throttle interval, so a driver that skips on every buffer cannot defeat
    // the idle_fps throttle.
    let mut force_publish = false;
    let mut last_forced: Option<Instant> = None;
    let mut unlit_filter = settings.lamp_lit.then(UnlitFilter::default);

    // Records one poll timeout: Shutdown when requested, Starved once the stall budget is spent.
    let on_timeout = |stalls: &mut u32| -> Option<Result<StreamExit, CameraError>> {
        if !targets.running.load(Ordering::Acquire) {
            return Some(Ok(StreamExit::Shutdown));
        }
        *stalls = stalls.saturating_add(1);
        (*stalls >= stall_limit).then_some(Err(CameraError::Starved))
    };

    while targets.running.load(Ordering::Acquire) {
        if resync_pending {
            match source.resync() {
                Ok(()) => {
                    resync_pending = false;
                    stalls = 0;
                }
                Err(e) if e.kind() == io::ErrorKind::TimedOut => {
                    if let Some(exit) = on_timeout(&mut stalls) {
                        return exit;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(dequeue_error(settings.device_path, e)),
            }
            continue;
        }

        if started {
            match source.wait_ready(settings.poll_timeout) {
                Ok(true) => {}
                Ok(false) => {
                    if let Some(exit) = on_timeout(&mut stalls) {
                        return exit;
                    }
                    continue;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(dequeue_error(settings.device_path, e)),
            }
        }

        let next = source.next_buffer();
        started = true;
        let (buf, meta) = match next {
            Ok(val) => val,
            // `next()` may already have re-queued the last buffer before its poll timed out or
            // was interrupted by a signal: resync (dequeue one buffer) instead of reopening.
            Err(e) if e.kind() == io::ErrorKind::TimedOut => {
                resync_pending = true;
                if let Some(exit) = on_timeout(&mut stalls) {
                    return exit;
                }
                continue;
            }
            // A signal is not a poll timeout: it never spends the stall budget, like EINTR
            // in `wait_ready` and `resync` (GitHub #285). The loop re-checks `running`.
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                resync_pending = true;
                continue;
            }
            Err(e) => return Err(dequeue_error(settings.device_path, e)),
        };
        stalls = 0;

        if driver_sequence_jumped(last_driver_sequence, meta.sequence) {
            debug!(
                "Camera '{}' driver skipped {} frame(s)",
                settings.device_path.display(),
                meta.sequence
                    .wrapping_sub(last_driver_sequence.unwrap_or(meta.sequence))
                    .saturating_sub(1)
            );
            force_publish = true;
        }
        last_driver_sequence = Some(meta.sequence);

        // GitHub #1002: every buffer is compared, the ones that are not published included.
        let unlit = unlit_filter
            .as_mut()
            .is_some_and(|filter| filter.is_unlit(mean_luma(buf)));

        // Discard initial frames for auto-exposure convergence.
        if warmup_discarded < config.warmup_frames {
            warmup_discarded = warmup_discarded.saturating_add(1);
            targets.is_ready.store(false, Ordering::Release);
            continue;
        }

        let idle_elapsed = targets
            .last_activity
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .elapsed();
        // Idle auto-standby: release the device handle to extinguish the privacy LED.
        if !config.idle_timeout.is_zero() && idle_elapsed > config.idle_timeout {
            return Ok(StreamExit::Suspend);
        }

        if unlit {
            continue;
        }

        // idle_fps publication throttle (same rule as the mock), checked before any copy. A
        // pending forced publication passes it only once per throttle interval.
        let publish_fps = config.publish_fps(idle_elapsed);
        let throttle_open =
            publish_due(last_published.map(|t| t.elapsed()), publish_fps, config.fps);
        let forced = !throttle_open
            && force_publish
            && publish_due(last_forced.map(|t| t.elapsed()), publish_fps, config.fps);
        if !throttle_open && !forced {
            continue;
        }

        // GitHub #503: stamp with the driver capture time (never later than now), and drop a
        // buffer that waited in the driver queue during a stall instead of publishing it as new.
        // A stale buffer is not a rejection: it never counts toward a device reopen.
        let now_ns = clock_ns();
        let (stamp, event) =
            clock_trust.classify(meta.timestamp_ns, stream_start_ns, now_ns, stale_age_ns);
        match event {
            DriverClockEvent::None => {}
            DriverClockEvent::Distrusted => warn!(
                "Camera '{}' reported {} consecutive stale buffer timestamps; using the publication time until {} fresh ones in a row",
                settings.device_path.display(),
                MAX_CONSECUTIVE_STALE_BUFFERS,
                MIN_CONSECUTIVE_FRESH_BUFFERS
            ),
            DriverClockEvent::Retrusted => info!(
                "Camera '{}' reported {} consecutive fresh buffer timestamps; using the driver capture time again",
                settings.device_path.display(),
                MIN_CONSECUTIVE_FRESH_BUFFERS
            ),
        }
        let BufferStamp::Publish(timestamp_ns) = stamp else {
            continue;
        };

        let validated = match settings.deep_grey {
            Some(deep) => validate_deep_grey_buffer(buf, meta, &settings.layout, deep),
            None => validate_captured_buffer(buf, meta, &settings.layout),
        };
        let data = match validated {
            Ok(data) => {
                if rejected > 0 {
                    debug!(
                        "Camera '{}' recovered after {} rejected frame(s)",
                        settings.device_path.display(),
                        rejected
                    );
                }
                rejected = 0;
                data
            }
            Err(rejection) => {
                rejected = rejected.saturating_add(1);
                if rejected == 1 {
                    warn!(
                        "Dropping invalid frame from '{}': {}",
                        settings.device_path.display(),
                        rejection
                    );
                }
                if rejected >= MAX_CONSECUTIVE_REJECTED_FRAMES {
                    return Err(CameraError::BufferDequeue {
                        path: settings.device_path.to_path_buf(),
                        reason: format!(
                            "{rejected} consecutive invalid frames (last: {rejection})"
                        ),
                    });
                }
                continue;
            }
        };

        let frame = Frame::new(
            data,
            settings.layout.width,
            settings.layout.height,
            timestamp_ns,
            settings.layout.format,
            sequence,
        )
        .with_sensor_type(settings.sensor_type);

        targets.latest_frame.store(Some(Arc::new(frame)));
        // Publish readiness with Release after storing the frame.
        targets.is_ready.store(true, Ordering::Release);
        targets
            .health
            .store(targets.streaming_health, Ordering::Release);
        sequence = sequence.saturating_add(1);
        let published_at = Instant::now();
        last_published = Some(published_at);
        if forced {
            last_forced = Some(published_at);
        }
        force_publish = false;
    }

    Ok(StreamExit::Shutdown)
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Unit tests use direct assertions on scripted capture sources"
)]
mod tests {
    use super::*;
    use crate::config::CameraConfigBuilder;
    use std::collections::VecDeque;
    use std::path::PathBuf;
    use std::sync::Arc;

    const STREAMING: u8 = 1;

    /// One scripted outcome of a [`CaptureSource`] call.
    enum Step {
        /// `next_buffer` returns this buffer.
        Frame(Vec<u8>, BufferMeta),
        /// `next_buffer` (or `resync`) times out inside the driver poll.
        DequeueTimeout,
        /// `next_buffer` is interrupted by a signal (`EINTR`) inside the driver poll.
        DequeueInterrupted,
        /// `wait_ready` times out.
        PollTimeout,
        /// `resync` succeeds.
        Resynced,
        /// Clears `running` and times out `wait_ready` (shutdown requested mid-stall).
        StopDuringPoll,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Call {
        Wait(Duration),
        Next,
        Resync,
    }

    struct ScriptedSource {
        steps: VecDeque<Step>,
        calls: Vec<Call>,
        running: Arc<AtomicBool>,
        current: Vec<u8>,
    }

    impl ScriptedSource {
        fn new(steps: Vec<Step>, running: Arc<AtomicBool>) -> Self {
            Self {
                steps: steps.into(),
                calls: Vec::new(),
                running,
                current: Vec::new(),
            }
        }

        /// When the script is exhausted the stream stalls and shutdown is requested.
        fn stop(&self) {
            self.running.store(false, Ordering::Release);
        }
    }

    impl CaptureSource for ScriptedSource {
        fn wait_ready(&mut self, timeout: Duration) -> io::Result<bool> {
            self.calls.push(Call::Wait(timeout));
            match self.steps.front() {
                Some(Step::PollTimeout) => {
                    self.steps.pop_front();
                    Ok(false)
                }
                Some(Step::StopDuringPoll) | None => {
                    self.steps.pop_front();
                    self.stop();
                    Ok(false)
                }
                Some(_) => Ok(true),
            }
        }

        fn next_buffer(&mut self) -> io::Result<(&[u8], BufferMeta)> {
            self.calls.push(Call::Next);
            match self.steps.pop_front() {
                Some(Step::Frame(data, meta)) => {
                    self.current = data;
                    Ok((self.current.as_slice(), meta))
                }
                Some(Step::DequeueTimeout) => {
                    Err(io::Error::new(io::ErrorKind::TimedOut, "VIDIOC_DQBUF"))
                }
                Some(Step::DequeueInterrupted) => {
                    Err(io::Error::new(io::ErrorKind::Interrupted, "VIDIOC_DQBUF"))
                }
                _ => {
                    self.stop();
                    Err(io::Error::new(io::ErrorKind::TimedOut, "VIDIOC_DQBUF"))
                }
            }
        }

        fn resync(&mut self) -> io::Result<()> {
            self.calls.push(Call::Resync);
            match self.steps.pop_front() {
                Some(Step::Resynced) => Ok(()),
                Some(Step::DequeueTimeout) => {
                    Err(io::Error::new(io::ErrorKind::TimedOut, "VIDIOC_DQBUF"))
                }
                _ => {
                    self.stop();
                    Err(io::Error::new(io::ErrorKind::TimedOut, "VIDIOC_DQBUF"))
                }
            }
        }
    }

    struct Harness {
        latest: ArcSwapOption<Frame>,
        ready: AtomicBool,
        running: Arc<AtomicBool>,
        activity: RwLock<Instant>,
        health: AtomicU8,
        config: CameraConfig,
        path: PathBuf,
    }

    impl Harness {
        fn new() -> Self {
            Self {
                latest: ArcSwapOption::empty(),
                ready: AtomicBool::new(false),
                running: Arc::new(AtomicBool::new(true)),
                activity: RwLock::new(Instant::now()),
                health: AtomicU8::new(0),
                config: CameraConfigBuilder::new()
                    .warmup_frames(0)
                    .idle_timeout(Duration::ZERO)
                    .build(),
                path: PathBuf::from("/dev/video-scripted"),
            }
        }

        /// Runs the loop with a two-phase clock: `start_ns` for the first reading (the stream
        /// set-up, GitHub #503), `now_ns` for every later reading (publication).
        fn run_with_clock(
            &self,
            steps: Vec<Step>,
            start_ns: u64,
            now_ns: u64,
        ) -> (Result<StreamExit, CameraError>, ScriptedSource) {
            let mut source = ScriptedSource::new(steps, Arc::clone(&self.running));
            let settings = StreamSettings {
                config: &self.config,
                device_path: &self.path,
                layout: yuyv_4x2(),
                sensor_type: SensorType::Rgb,
                poll_timeout: MAX_DQBUF_POLL_TIMEOUT,
                deep_grey: None,
                lamp_lit: false,
            };
            let targets = StreamTargets {
                latest_frame: &self.latest,
                is_ready: &self.ready,
                running: &self.running,
                last_activity: &self.activity,
                health: &self.health,
                streaming_health: STREAMING,
            };
            let readings = std::cell::Cell::new(0u32);
            let clock = || {
                let n = readings.get();
                readings.set(n.saturating_add(1));
                if n == 0 {
                    start_ns
                } else {
                    now_ns
                }
            };
            let result = run_capture_loop(&mut source, &settings, &targets, &clock);
            (result, source)
        }

        fn run(
            &self,
            steps: Vec<Step>,
            layout: NegotiatedFormat,
        ) -> (Result<StreamExit, CameraError>, ScriptedSource) {
            let mut source = ScriptedSource::new(steps, Arc::clone(&self.running));
            let settings = StreamSettings {
                config: &self.config,
                device_path: &self.path,
                layout,
                sensor_type: SensorType::Rgb,
                poll_timeout: MAX_DQBUF_POLL_TIMEOUT,
                deep_grey: None,
                lamp_lit: false,
            };
            let targets = StreamTargets {
                latest_frame: &self.latest,
                is_ready: &self.ready,
                running: &self.running,
                last_activity: &self.activity,
                health: &self.health,
                streaming_health: STREAMING,
            };
            let result = run_capture_loop(&mut source, &settings, &targets, &|| 42);
            (result, source)
        }
    }

    fn yuyv_4x2() -> NegotiatedFormat {
        validate_negotiated_format(PixelFormat::Yuyv, *b"YUYV", 4, 2, 0).unwrap()
    }

    fn good(fill: u8) -> Step {
        Step::Frame(
            vec![fill; 16],
            BufferMeta {
                bytesused: 16,
                error_flag: false,
                timestamp_ns: None,
                sequence: 0,
            },
        )
    }

    #[test]
    fn test_error_flag_frame_skipped() {
        let h = Harness::new();
        let flagged = Step::Frame(
            vec![0xEE; 16],
            BufferMeta {
                bytesused: 16,
                error_flag: true,
                timestamp_ns: None,
                sequence: 0,
            },
        );
        let (result, _) = h.run(vec![flagged], yuyv_4x2());
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        assert!(
            h.latest.load_full().is_none(),
            "an error-flagged frame must never be published"
        );
        assert!(!h.ready.load(Ordering::Acquire));

        let h = Harness::new();
        let flagged = Step::Frame(
            vec![0xEE; 16],
            BufferMeta {
                bytesused: 16,
                error_flag: true,
                timestamp_ns: None,
                sequence: 0,
            },
        );
        let (result, _) = h.run(vec![flagged, good(7)], yuyv_4x2());
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        let frame = h.latest.load_full().expect("the valid frame is published");
        assert_eq!(frame.data, vec![7; 16]);
        assert_eq!(frame.sequence, 0, "skipped frames never consume a sequence");
        assert_eq!(frame.format, PixelFormat::Yuyv);
        assert_eq!(frame.sensor_type, SensorType::Rgb);
        assert!(h.ready.load(Ordering::Acquire));
        assert_eq!(h.health.load(Ordering::Acquire), STREAMING);
    }

    #[test]
    fn test_short_frame_never_published() {
        let h = Harness::new();
        let short = Step::Frame(
            vec![1; 15],
            BufferMeta {
                bytesused: 15,
                error_flag: false,
                timestamp_ns: None,
                sequence: 0,
            },
        );
        let (result, _) = h.run(vec![short], yuyv_4x2());
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        assert!(h.latest.load_full().is_none());
    }

    #[test]
    fn test_padded_frame_published_tightly_packed() {
        let h = Harness::new();
        let layout = validate_negotiated_format(PixelFormat::Yuyv, *b"YUYV", 4, 2, 12).unwrap();
        let mut data = vec![1u8; 8];
        data.extend_from_slice(&[0xEE; 4]);
        data.extend_from_slice(&[2u8; 8]);
        data.extend_from_slice(&[0xEE; 4]);
        let step = Step::Frame(
            data,
            BufferMeta {
                bytesused: 24,
                error_flag: false,
                timestamp_ns: None,
                sequence: 0,
            },
        );
        let (result, _) = h.run(vec![step], layout);
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        let frame = h.latest.load_full().unwrap();
        let mut expected = vec![1u8; 8];
        expected.extend_from_slice(&[2u8; 8]);
        assert_eq!(frame.data, expected);
    }

    #[test]
    fn test_consecutive_invalid_frames_reopen_device() {
        let h = Harness::new();
        let steps = (0..MAX_CONSECUTIVE_REJECTED_FRAMES)
            .map(|_| {
                Step::Frame(
                    vec![0; 4],
                    BufferMeta {
                        bytesused: 4,
                        error_flag: false,
                        timestamp_ns: None,
                        sequence: 0,
                    },
                )
            })
            .collect();
        let (result, _) = h.run(steps, yuyv_4x2());
        let err = result.expect_err("a stream of invalid frames must reopen the device");
        assert!(
            matches!(err, CameraError::BufferDequeue { .. }),
            "unexpected error {err:?}"
        );
        assert!(h.latest.load_full().is_none());
    }

    #[test]
    fn test_poll_timeouts_escalate_to_starved() {
        let h = Harness::new();
        let limit = max_consecutive_poll_timeouts(MAX_DQBUF_POLL_TIMEOUT);
        let mut steps = vec![good(1)];
        steps.extend((0..limit).map(|_| Step::PollTimeout));
        let (result, source) = h.run(steps, yuyv_4x2());
        assert!(
            matches!(result, Err(CameraError::Starved)),
            "a sustained stall must be reported as Starved, got {result:?}"
        );
        let waits: Vec<_> = source
            .calls
            .iter()
            .filter_map(|c| match c {
                Call::Wait(t) => Some(*t),
                _ => None,
            })
            .collect();
        assert_eq!(waits.len(), limit as usize);
        assert!(
            waits.iter().all(|t| *t <= MAX_DQBUF_POLL_TIMEOUT),
            "every wait is bounded by the 250 ms poll timeout"
        );
    }

    #[test]
    fn test_frame_between_timeouts_resets_stall_budget() {
        let h = Harness::new();
        let limit = max_consecutive_poll_timeouts(MAX_DQBUF_POLL_TIMEOUT);
        let mut steps = vec![good(1)];
        steps.extend((1..limit).map(|_| Step::PollTimeout));
        steps.push(good(2));
        steps.extend((1..limit).map(|_| Step::PollTimeout));
        steps.push(Step::StopDuringPoll);
        let (result, _) = h.run(steps, yuyv_4x2());
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        assert_eq!(h.latest.load_full().unwrap().data, vec![2; 16]);
    }

    #[test]
    fn test_shutdown_observed_after_one_bounded_poll() {
        let h = Harness::new();
        let (result, source) = h.run(vec![good(1), Step::StopDuringPoll], yuyv_4x2());
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        assert_eq!(
            source.calls,
            vec![Call::Next, Call::Wait(MAX_DQBUF_POLL_TIMEOUT)],
            "the loop must exit right after the first poll that follows the stop request"
        );
    }

    #[test]
    fn test_dequeue_timeout_resyncs_without_requeue() {
        let h = Harness::new();
        let steps = vec![
            // First buffer never arrives within the driver poll (slow STREAMON).
            Step::DequeueTimeout,
            // Still nothing on the direct dequeue.
            Step::DequeueTimeout,
            // The pending buffer is dequeued (and discarded) without a second QBUF.
            Step::Resynced,
            good(5),
        ];
        let (result, source) = h.run(steps, yuyv_4x2());
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        assert_eq!(
            source.calls[..5],
            [
                Call::Next,
                Call::Resync,
                Call::Resync,
                Call::Wait(MAX_DQBUF_POLL_TIMEOUT),
                Call::Next,
            ],
            "after a dequeue timeout next_buffer must not be called before a resync"
        );
        assert_eq!(h.latest.load_full().unwrap().data, vec![5; 16]);
    }

    #[test]
    fn test_dequeue_interrupted_resyncs_instead_of_reopening() {
        let h = Harness::new();
        let steps = vec![
            // A signal interrupts the poll inside `next()` after it re-queued the last buffer.
            Step::DequeueInterrupted,
            // The pending buffer is dequeued (and discarded) without a second QBUF.
            Step::Resynced,
            good(7),
        ];
        let (result, source) = h.run(steps, yuyv_4x2());
        assert_eq!(
            result.unwrap(),
            StreamExit::Shutdown,
            "EINTR must not end the stream (no device reopen)"
        );
        assert_eq!(
            source.calls[..4],
            [
                Call::Next,
                Call::Resync,
                Call::Wait(MAX_DQBUF_POLL_TIMEOUT),
                Call::Next,
            ],
            "after an interrupted dequeue next_buffer must not be called before a resync"
        );
        assert_eq!(h.latest.load_full().unwrap().data, vec![7; 16]);
    }

    /// GitHub #285 (row RFX11): a signal-interrupted dequeue is not a poll timeout and never
    /// spends the stall budget, so it cannot tip a stream that is still delivering into
    /// `Starved`.
    #[test]
    fn test_rfx_dequeue_interrupted_does_not_count_as_stall() {
        let h = Harness::new();
        let limit = max_consecutive_poll_timeouts(MAX_DQBUF_POLL_TIMEOUT);
        let mut steps = vec![good(1)];
        // One poll timeout short of the stall budget.
        steps.extend((1..limit).map(|_| Step::PollTimeout));
        steps.push(Step::DequeueInterrupted);
        steps.push(Step::Resynced);
        steps.push(good(2));
        let (result, _) = h.run(steps, yuyv_4x2());
        assert_eq!(
            result.unwrap(),
            StreamExit::Shutdown,
            "EINTR must not be counted as a full poll timeout toward Starved"
        );
        assert_eq!(h.latest.load_full().unwrap().data, vec![2; 16]);
    }

    #[test]
    fn test_warmup_frames_are_discarded_before_validation() {
        let mut h = Harness::new();
        h.config.warmup_frames = 2;
        let (result, _) = h.run(vec![good(1), good(2), good(3)], yuyv_4x2());
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        assert_eq!(h.latest.load_full().unwrap().data, vec![3; 16]);
    }

    #[test]
    fn test_idle_timeout_suspends_stream() {
        let mut h = Harness::new();
        h.config.idle_timeout = Duration::from_millis(1);
        *h.activity.write().unwrap() = Instant::now() - Duration::from_secs(1);
        let (result, _) = h.run(vec![good(1)], yuyv_4x2());
        assert_eq!(result.unwrap(), StreamExit::Suspend);
    }

    #[test]
    fn test_idle_fps_throttles_publication() {
        let mut h = Harness::new();
        h.config.fps = 30;
        h.config.idle_fps = 5;
        h.config.idle_timeout = Duration::from_secs(10);
        // Past half the idle timeout: throttled to idle_fps.
        *h.activity.write().unwrap() = Instant::now() - Duration::from_secs(6);
        let (result, _) = h.run(vec![good(1), good(2), good(3)], yuyv_4x2());
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        let frame = h.latest.load_full().unwrap();
        assert_eq!(
            frame.data,
            vec![1; 16],
            "back-to-back frames inside one idle interval are not published"
        );
        assert_eq!(frame.sequence, 0);
    }

    #[test]
    fn test_deep_grey_format_validation() {
        let layout = validate_deep_grey_format(PixelFormat::Grey, 4, 2, 0).unwrap();
        assert_eq!(layout.format, PixelFormat::Grey);
        assert_eq!(
            layout.bytes_per_line, 8,
            "zero stride means tight 16-bit rows"
        );
        assert!(!layout.substituted);
        assert!(
            validate_deep_grey_format(PixelFormat::Yuyv, 4, 2, 10)
                .unwrap()
                .substituted
        );
        assert!(matches!(
            validate_deep_grey_format(PixelFormat::Grey, 4, 2, 7),
            Err(FormatValidationError::StrideTooSmall { .. })
        ));
        assert!(matches!(
            validate_deep_grey_format(PixelFormat::Grey, 0, 2, 0),
            Err(FormatValidationError::InvalidDimensions { .. })
        ));
    }

    #[test]
    fn test_deep_grey_buffer_validation() {
        let layout = validate_deep_grey_format(PixelFormat::Grey, 2, 2, 6).unwrap();
        let meta = |bytesused| BufferMeta {
            bytesused,
            error_flag: false,
            timestamp_ns: None,
            sequence: 0,
        };
        // Y16 little-endian, 2 px per row, 2 bytes of padding per row: keeps the high byte.
        let buf = [0x00, 0x10, 0x00, 0x20, 0xEE, 0xEE, 0x00, 0x30, 0x00, 0x40];
        let grey = validate_deep_grey_buffer(&buf, meta(10), &layout, DeepGreyFormat::Y16);
        assert_eq!(grey.unwrap(), vec![0x10, 0x20, 0x30, 0x40]);
        assert!(matches!(
            validate_deep_grey_buffer(&buf, meta(9), &layout, DeepGreyFormat::Y16),
            Err(FrameRejection::ShortBuffer { .. })
        ));
        assert_eq!(
            validate_deep_grey_buffer(
                &buf,
                BufferMeta {
                    bytesused: 10,
                    error_flag: true,
                    timestamp_ns: None,
                    sequence: 0,
                },
                &layout,
                DeepGreyFormat::Y16
            ),
            Err(FrameRejection::ErrorFlag)
        );
        assert!(matches!(
            validate_deep_grey_buffer(&buf, meta(11), &layout, DeepGreyFormat::Y16),
            Err(FrameRejection::BytesUsedExceedsBuffer { .. })
        ));
    }

    #[test]
    fn test_deep_grey_stream_publishes_grey8_frames() {
        let h = Harness::new();
        let layout = validate_deep_grey_format(PixelFormat::Grey, 2, 1, 0).unwrap();
        let mut source = ScriptedSource::new(
            vec![Step::Frame(
                vec![0x00, 0x7F, 0x00, 0x80],
                BufferMeta {
                    bytesused: 4,
                    error_flag: false,
                    timestamp_ns: None,
                    sequence: 0,
                },
            )],
            Arc::clone(&h.running),
        );
        let settings = StreamSettings {
            config: &h.config,
            device_path: &h.path,
            layout,
            sensor_type: SensorType::Infrared,
            poll_timeout: MAX_DQBUF_POLL_TIMEOUT,
            deep_grey: Some(DeepGreyFormat::Y16),
            lamp_lit: false,
        };
        let targets = StreamTargets {
            latest_frame: &h.latest,
            is_ready: &h.ready,
            running: &h.running,
            last_activity: &h.activity,
            health: &h.health,
            streaming_health: STREAMING,
        };
        let result = run_capture_loop(&mut source, &settings, &targets, &|| 42);
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        let frame = h.latest.load_full().unwrap();
        assert_eq!(frame.format, PixelFormat::Grey);
        assert_eq!(frame.data, vec![0x7F, 0x80]);
    }

    // ---- GitHub #503 (CAMV-02): driver capture time and sequence ----

    const SECOND: u64 = 1_000_000_000;
    const MS: u64 = 1_000_000;

    /// A valid 4x2 YUYV buffer carrying a driver timestamp and sequence.
    fn stamped(fill: u8, timestamp_ns: Option<u64>, sequence: u32) -> Step {
        Step::Frame(
            vec![fill; 16],
            BufferMeta {
                bytesused: 16,
                error_flag: false,
                timestamp_ns,
                sequence,
            },
        )
    }

    #[test]
    fn test_503_timestamp_flag_must_be_monotonic() {
        assert!(timestamp_is_monotonic(V4L2_BUF_FLAG_TIMESTAMP_MONOTONIC));
        // Other flags (MAPPED | QUEUED | DONE | ERROR) around the clock bits do not matter.
        assert!(timestamp_is_monotonic(
            V4L2_BUF_FLAG_TIMESTAMP_MONOTONIC | 0x0000_0047
        ));
        assert!(!timestamp_is_monotonic(0), "TIMESTAMP_UNKNOWN is untrusted");
        assert!(
            !timestamp_is_monotonic(0x0000_4000),
            "TIMESTAMP_COPY is untrusted"
        );
        assert!(
            !timestamp_is_monotonic(0x0000_6000),
            "an undefined clock value in the mask is untrusted"
        );
    }

    #[test]
    fn test_503_driver_timestamp_conversion() {
        assert_eq!(
            driver_timestamp_ns(true, 5, 250_000),
            Some(5 * SECOND + 250 * MS)
        );
        assert_eq!(driver_timestamp_ns(true, 0, 1), Some(1_000));
        assert_eq!(
            driver_timestamp_ns(false, 5, 250_000),
            None,
            "a non-monotonic stamp is never trusted"
        );
        assert_eq!(
            driver_timestamp_ns(true, 0, 0),
            None,
            "a zero stamp was not set by the driver"
        );
        assert_eq!(
            driver_timestamp_ns(true, 5, 1_000_000),
            None,
            "microseconds out of range"
        );
        assert_eq!(driver_timestamp_ns(true, u64::MAX, 0), None, "overflow");
    }

    #[test]
    fn test_503_frame_timestamp_is_min_of_driver_and_publication() {
        // Trusted driver stamp older than the publication: the driver stamp wins.
        assert_eq!(
            frame_timestamp_ns(Some(9 * SECOND), SECOND, 10 * SECOND),
            9 * SECOND
        );
        // A driver stamp in the future never makes a frame look fresher than its copy.
        assert_eq!(
            frame_timestamp_ns(Some(11 * SECOND), SECOND, 10 * SECOND),
            10 * SECOND
        );
        // No trusted stamp: the publication stamp is kept.
        assert_eq!(frame_timestamp_ns(None, SECOND, 10 * SECOND), 10 * SECOND);
        // A stamp before the stream set-up is clamped to it (GitHub #331 stays true).
        assert_eq!(
            frame_timestamp_ns(Some(SECOND / 2), SECOND, 10 * SECOND),
            SECOND
        );
        // A broken clock (start after now) still never exceeds the publication stamp.
        assert_eq!(
            frame_timestamp_ns(Some(5 * SECOND), 20 * SECOND, 10 * SECOND),
            10 * SECOND
        );
    }

    #[test]
    fn test_503_stale_buffer_age_bound() {
        // 30 fps: four intervals (133 ms) are below the floor.
        assert_eq!(
            stale_buffer_age_ns(30),
            u64::try_from(MIN_STALE_BUFFER_AGE.as_nanos()).unwrap()
        );
        // 5 fps: four intervals (800 ms) exceed the floor.
        assert_eq!(stale_buffer_age_ns(5), 800 * MS);
        // A zero rate falls back to the default rate, never to an unbounded age.
        assert_eq!(stale_buffer_age_ns(0), stale_buffer_age_ns(FALLBACK_FPS));
    }

    #[test]
    fn test_503_driver_sequence_jump_detection() {
        assert!(!driver_sequence_jumped(None, 7), "first buffer of a stream");
        assert!(!driver_sequence_jumped(Some(7), 8), "consecutive");
        assert!(!driver_sequence_jumped(Some(7), 7), "repeated counter");
        assert!(!driver_sequence_jumped(Some(7), 6), "backwards counter");
        assert!(driver_sequence_jumped(Some(7), 9), "one frame dropped");
        assert!(
            driver_sequence_jumped(Some(u32::MAX), 1),
            "jump across wrap"
        );
        assert!(!driver_sequence_jumped(Some(u32::MAX), 0), "plain wrap");
    }

    /// The issue's regression test: the published frame carries the driver capture time, not
    /// the publication time.
    #[test]
    fn test_503_published_frame_carries_driver_timestamp() {
        let h = Harness::new();
        let driver = 10 * SECOND - 50 * MS;
        let (result, _) = h.run_with_clock(vec![stamped(3, Some(driver), 0)], SECOND, 10 * SECOND);
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        let frame = h.latest.load_full().expect("a fresh frame is published");
        assert_eq!(frame.data, vec![3; 16]);
        assert_eq!(frame.timestamp_mono_ns, driver);
    }

    #[test]
    fn test_503_untrusted_driver_timestamp_keeps_publication_stamp() {
        let h = Harness::new();
        let (result, _) = h.run_with_clock(vec![stamped(3, None, 0)], SECOND, 10 * SECOND);
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        assert_eq!(h.latest.load_full().unwrap().timestamp_mono_ns, 10 * SECOND);
    }

    #[test]
    fn test_503_future_driver_timestamp_is_capped_at_publication() {
        let h = Harness::new();
        let (result, _) =
            h.run_with_clock(vec![stamped(3, Some(11 * SECOND), 0)], SECOND, 10 * SECOND);
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        assert_eq!(h.latest.load_full().unwrap().timestamp_mono_ns, 10 * SECOND);
    }

    /// A buffer that waited in the driver queue while the capture thread stalled (driver
    /// stamp one second older than the clock) is never published; the next fresh buffer is,
    /// as the first frame of the stream.
    #[test]
    fn test_503_stale_backlog_buffer_is_not_published() {
        let h = Harness::new();
        let (result, _) =
            h.run_with_clock(vec![stamped(1, Some(9 * SECOND), 0)], SECOND, 10 * SECOND);
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        assert!(
            h.latest.load_full().is_none(),
            "a one-second-old buffer must not be published"
        );
        assert!(!h.ready.load(Ordering::Acquire));

        let h = Harness::new();
        let steps = vec![
            stamped(1, Some(9 * SECOND), 10),
            stamped(2, Some(9 * SECOND + 33 * MS), 11),
            stamped(3, Some(10 * SECOND - 10 * MS), 40),
        ];
        let (result, _) = h.run_with_clock(steps, SECOND, 10 * SECOND);
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        let frame = h.latest.load_full().expect("the fresh buffer is published");
        assert_eq!(frame.data, vec![3; 16]);
        assert_eq!(frame.timestamp_mono_ns, 10 * SECOND - 10 * MS);
        assert_eq!(
            frame.sequence, 0,
            "dropped backlog never consumes a sequence"
        );
    }

    /// Stale backlog buffers are not rejections: they never push the stream towards a reopen.
    #[test]
    fn test_503_stale_buffers_do_not_count_as_rejections() {
        let h = Harness::new();
        let steps = (0..MAX_CONSECUTIVE_REJECTED_FRAMES)
            .map(|i| stamped(1, Some(SECOND + u64::from(i)), i))
            .collect();
        let (result, _) = h.run_with_clock(steps, SECOND, 10 * SECOND);
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        assert!(h.latest.load_full().is_none());
    }

    /// A driver whose every stamp is stale (a clock that is not `CLOCK_MONOTONIC` despite the
    /// flag) does not silence the stream forever: past the bound its stamps are distrusted and
    /// the publication stamp is used, the behaviour of a driver without the flag.
    #[test]
    fn test_503_persistently_stale_driver_clock_falls_back_to_publication_stamp() {
        let h = Harness::new();
        let mut steps: Vec<Step> = (0..MAX_CONSECUTIVE_STALE_BUFFERS)
            .map(|i| stamped(1, Some(SECOND + u64::from(i)), i))
            .collect();
        steps.push(stamped(2, Some(2 * SECOND), MAX_CONSECUTIVE_STALE_BUFFERS));
        let (result, _) = h.run_with_clock(steps, SECOND, 10 * SECOND);
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        let frame = h.latest.load_full().expect("the stream is not silenced");
        assert_eq!(frame.data, vec![2; 16]);
        assert_eq!(frame.timestamp_mono_ns, 10 * SECOND);
    }

    /// Trust in the driver clock is recoverable: a distrusted clock is trusted again after
    /// `MIN_CONSECUTIVE_FRESH_BUFFERS` fresh monotonic stamps in a row, and that buffer already
    /// carries the driver stamp.
    #[test]
    fn test_503_driver_clock_trust_recovers_after_fresh_run() {
        let start = SECOND;
        let now = 10 * SECOND;
        let age = stale_buffer_age_ns(30);
        let mut trust = DriverClockTrust::new();
        assert!(trust.is_trusted());
        for i in 1..MAX_CONSECUTIVE_STALE_BUFFERS {
            assert_eq!(
                trust.classify(Some(SECOND + u64::from(i)), start, now, age),
                (BufferStamp::Stale, DriverClockEvent::None)
            );
        }
        assert_eq!(
            trust.classify(Some(SECOND), start, now, age),
            (BufferStamp::Stale, DriverClockEvent::Distrusted)
        );
        assert!(!trust.is_trusted());
        for i in 1..MIN_CONSECUTIVE_FRESH_BUFFERS {
            assert_eq!(
                trust.classify(Some(now - u64::from(i) * MS), start, now, age),
                (BufferStamp::Publish(now), DriverClockEvent::None),
                "a distrusted clock keeps the publication stamp until the fresh run completes"
            );
        }
        assert_eq!(
            trust.classify(Some(now - 5 * MS), start, now, age),
            (
                BufferStamp::Publish(now - 5 * MS),
                DriverClockEvent::Retrusted
            )
        );
        assert!(trust.is_trusted());
        // Trusted again: the stale bound applies anew from an empty run.
        assert_eq!(
            trust.classify(Some(SECOND), start, now, age),
            (BufferStamp::Stale, DriverClockEvent::None)
        );
    }

    /// A stale or missing stamp while distrusted restarts the fresh run, so a clock that is
    /// fresh only now and then is never trusted again.
    #[test]
    fn test_503_interrupted_fresh_run_keeps_driver_clock_distrusted() {
        let start = SECOND;
        let now = 10 * SECOND;
        let age = stale_buffer_age_ns(30);
        let mut trust = DriverClockTrust::new();
        for _ in 0..MAX_CONSECUTIVE_STALE_BUFFERS {
            trust.classify(Some(SECOND), start, now, age);
        }
        assert!(!trust.is_trusted());
        for interruption in [Some(SECOND), None] {
            for _ in 1..MIN_CONSECUTIVE_FRESH_BUFFERS {
                trust.classify(Some(now - MS), start, now, age);
            }
            assert_eq!(
                trust.classify(interruption, start, now, age),
                (BufferStamp::Publish(now), DriverClockEvent::None),
                "a distrusted clock never drops a buffer"
            );
            assert!(!trust.is_trusted());
        }
    }

    /// End to end: after the fallback, a driver whose stamps become fresh again stamps the
    /// published frames with its capture time once the fresh run completes.
    #[test]
    fn test_503_stream_re_trusts_recovered_driver_clock() {
        let h = Harness::new();
        let mut steps: Vec<Step> = (0..MAX_CONSECUTIVE_STALE_BUFFERS)
            .map(|i| stamped(1, Some(SECOND + u64::from(i)), i))
            .collect();
        let fresh_from = MAX_CONSECUTIVE_STALE_BUFFERS;
        for i in 0..MIN_CONSECUTIVE_FRESH_BUFFERS {
            let stamp = 10 * SECOND - 40 * MS + u64::from(i) * MS;
            steps.push(stamped(2, Some(stamp), fresh_from + i));
        }
        let (result, _) = h.run_with_clock(steps, SECOND, 10 * SECOND);
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        let frame = h.latest.load_full().expect("the stream is not silenced");
        assert_eq!(
            frame.timestamp_mono_ns,
            10 * SECOND - 40 * MS + u64::from(MIN_CONSECUTIVE_FRESH_BUFFERS - 1) * MS,
            "the recovered driver clock stamps the frame again"
        );
    }

    /// A short drained backlog resets the stale run: later fresh driver stamps stay trusted.
    #[test]
    fn test_503_short_backlog_keeps_driver_clock_trusted() {
        let h = Harness::new();
        let steps = vec![
            stamped(1, Some(9 * SECOND), 0),
            stamped(2, Some(9 * SECOND + 33 * MS), 1),
            stamped(3, Some(10 * SECOND - 20 * MS), 9),
        ];
        let (result, _) = h.run_with_clock(steps, SECOND, 10 * SECOND);
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        assert_eq!(
            h.latest.load_full().unwrap().timestamp_mono_ns,
            10 * SECOND - 20 * MS
        );
    }

    /// Raw `v4l2_buffer` clock fields: a negative second or microsecond field, or a clock
    /// other than `CLOCK_MONOTONIC` (`TIMESTAMP_COPY`, unknown), leaves the stamp untrusted.
    #[test]
    fn test_503_buffer_timestamp_from_raw_fields() {
        const COPY: u32 = 0x0000_4000;
        let mono = V4L2_BUF_FLAG_TIMESTAMP_MONOTONIC;
        assert_eq!(
            buffer_timestamp_ns(mono, 5, 250_000),
            Some(5 * SECOND + 250 * MS)
        );
        assert_eq!(
            buffer_timestamp_ns(mono | 0x0000_0001, 5, 250_000),
            Some(5 * SECOND + 250 * MS),
            "flags outside the timestamp mask are ignored"
        );
        assert_eq!(buffer_timestamp_ns(mono, -1, 0), None, "negative seconds");
        assert_eq!(
            buffer_timestamp_ns(mono, 5, -1),
            None,
            "negative microseconds"
        );
        assert_eq!(buffer_timestamp_ns(mono, i64::MIN, i64::MIN), None);
        assert_eq!(
            buffer_timestamp_ns(COPY, 5, 250_000),
            None,
            "a TIMESTAMP_COPY stamp is set by the application, not the driver clock"
        );
        assert_eq!(
            buffer_timestamp_ns(COPY | mono, 5, 250_000),
            None,
            "an undefined clock value in the mask is untrusted"
        );
        assert_eq!(buffer_timestamp_ns(0, 5, 250_000), None, "unknown clock");
        assert_eq!(buffer_timestamp_ns(mono, 0, 0), None, "unset stamp");
        assert_eq!(buffer_timestamp_ns(mono, 5, 1_000_000), None);
        assert_eq!(buffer_timestamp_ns(mono, i64::MAX, 0), None, "overflow");
        assert_eq!(
            buffer_timestamp_ns(mono, i64::from(i32::MIN), 0),
            None,
            "a negative 32-bit time_t widened to i64"
        );
    }

    /// A driver whose counter skips on every buffer cannot defeat the idle throttle: forced
    /// publications are limited to one per throttle interval.
    #[test]
    fn test_503_sequence_jumps_are_rate_limited_by_idle_throttle() {
        let mut h = Harness::new();
        h.config.fps = 30;
        h.config.idle_fps = 5;
        h.config.idle_timeout = Duration::from_secs(10);
        *h.activity.write().unwrap() = Instant::now() - Duration::from_secs(6);
        let steps = (0u8..20)
            .map(|i| stamped(i + 1, None, u32::from(i) * 2))
            .collect();
        let (result, _) = h.run_with_clock(steps, SECOND, 10 * SECOND);
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        let frame = h.latest.load_full().unwrap();
        assert_eq!(
            frame.sequence, 1,
            "the first publication and one forced publication only, not one per jump"
        );
        assert_eq!(frame.data, vec![2; 16]);
    }

    /// While the idle throttle holds publication, the first buffer after a driver sequence
    /// jump (frames dropped during a stall) is published at once, so it replaces any backlog
    /// frame already published.
    #[test]
    fn test_503_sequence_jump_publishes_past_idle_throttle() {
        let mut h = Harness::new();
        h.config.fps = 30;
        h.config.idle_fps = 5;
        h.config.idle_timeout = Duration::from_secs(10);
        *h.activity.write().unwrap() = Instant::now() - Duration::from_secs(6);
        let steps = vec![
            stamped(1, None, 10),
            stamped(2, None, 11),
            stamped(3, None, 30),
            stamped(4, None, 31),
        ];
        let (result, _) = h.run_with_clock(steps, SECOND, 10 * SECOND);
        assert_eq!(result.unwrap(), StreamExit::Shutdown);
        let frame = h.latest.load_full().unwrap();
        assert_eq!(
            frame.data,
            vec![3; 16],
            "the first frame after the jump is published; the throttle then applies again"
        );
        assert_eq!(frame.sequence, 1);
    }
}
