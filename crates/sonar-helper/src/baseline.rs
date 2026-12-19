//! Codec of the calibrated baseline kept between starts of the helper (GitHub #819 PR 4, owner
//! decision of 2026-12-19; ADR 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing",
//! amendment "PR 4"). Pure: bytes in, bytes out; [`crate::store`] does the file I/O.
//!
//! The record holds echo magnitudes, never audio: the mean magnitude of the direct path, the
//! matched-filter noise power and one mean magnitude per lag of the echo window (at most
//! `soos_sonar::MAX_ECHO_LAGS`, always fewer values than one analysed frame has samples). It is
//! bound to the format version, the DSP revision, the sonar configuration and a fingerprint of
//! the built-in output and input it was calibrated on: any difference makes it unusable, so a
//! changed speaker, microphone or configuration falls back to the camera-only watch until the
//! owner calibrates again. Decoding is strict: exact length, known magic and version, the
//! expected configuration, then `soos_sonar::Baseline::restore` applies the gates again.
//!
//! Layout, little endian: magic (8 bytes), version (`u16`), DSP revision (`u16`), sample rate,
//! chirp start and end, chirp length and fade length in samples, amplitude bits, range in
//! centimetres, number of echo bins (eight `u32`), route fingerprint (`u64`), direct magnitude
//! and noise power (`f32` bits), then one `f32` per echo bin.

use soos_sonar::{Baseline, EchoAnalyzer, SonarConfig, MAX_ECHO_LAGS};

use crate::error::BaselineError;
use crate::route::InternalRoute;

/// First bytes of every record.
pub const BASELINE_MAGIC: [u8; 8] = *b"SOOSSONB";
/// Format version of the record.
pub const BASELINE_VERSION: u16 = 1;
/// Revision of the echo analysis the magnitudes come from; bumped when `soos-sonar` changes
/// how a profile is computed, so older records are refused instead of misread.
pub const BASELINE_DSP_REVISION: u16 = 1;
/// Bytes before the magnitudes.
pub const BASELINE_HEADER_LEN: usize = 8 + 2 + 2 + 8 * 4 + 8 + 4 + 4;
/// Largest record: the header and [`MAX_ECHO_LAGS`] magnitudes.
pub const MAX_BASELINE_BYTES: usize = BASELINE_HEADER_LEN + MAX_ECHO_LAGS * 4;

/// A decoded record: the baseline and the route it was calibrated on.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredBaseline {
    fingerprint: u64,
    baseline: Baseline,
}

impl StoredBaseline {
    /// Whether `route` is the output and input the baseline was calibrated on.
    #[must_use]
    pub fn matches(&self, route: &InternalRoute) -> bool {
        route_fingerprint(route) == self.fingerprint
    }

    /// The fingerprint of the calibrated route.
    #[must_use]
    pub const fn fingerprint(&self) -> u64 {
        self.fingerprint
    }

    /// The baseline.
    #[must_use]
    pub fn into_baseline(self) -> Baseline {
        self.baseline
    }
}

/// FNV-1a 64 of the sink and source names: binds a record to the built-in output and input it
/// was calibrated on without storing the names. Not a secret: a forged record from the owner's
/// own processes can only change when the camera wakes (ADR item (1)).
#[must_use]
pub fn route_fingerprint(route: &InternalRoute) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let parts: [&[u8]; 4] = [
        b"sink\0",
        route.sink().as_str().as_bytes(),
        b"\0source\0",
        route.source().as_str().as_bytes(),
    ];
    for part in parts {
        for byte in part {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

fn to_u32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// The configuration words of the header, in layout order.
fn config_words(config: &SonarConfig, echo_bins: usize) -> [u32; 8] {
    [
        config.sample_rate().hz(),
        config.start_hz(),
        config.end_hz(),
        to_u32(config.chirp_len()),
        to_u32(config.fade_len()),
        config.amplitude().to_bits(),
        config.range_cm(),
        to_u32(echo_bins),
    ]
}

/// Encodes `baseline`, calibrated on `route`, with `config` (the configuration the analyser was
/// built from).
///
/// # Errors
///
/// [`BaselineError::ConfigChanged`] when `config` is not the baseline's configuration,
/// [`BaselineError::TooLarge`] past [`MAX_BASELINE_BYTES`] (never for a validated
/// configuration).
pub fn encode_baseline(
    baseline: &Baseline,
    config: &SonarConfig,
    route: &InternalRoute,
) -> Result<Vec<u8>, BaselineError> {
    if baseline.analyzer() != &EchoAnalyzer::new(config) {
        return Err(BaselineError::ConfigChanged);
    }
    let magnitudes = baseline.magnitudes();
    let len = BASELINE_HEADER_LEN.saturating_add(magnitudes.len().saturating_mul(4));
    if len > MAX_BASELINE_BYTES {
        return Err(BaselineError::TooLarge);
    }
    let mut out = Vec::with_capacity(len);
    out.extend_from_slice(&BASELINE_MAGIC);
    out.extend_from_slice(&BASELINE_VERSION.to_le_bytes());
    out.extend_from_slice(&BASELINE_DSP_REVISION.to_le_bytes());
    for word in config_words(config, magnitudes.len()) {
        out.extend_from_slice(&word.to_le_bytes());
    }
    out.extend_from_slice(&route_fingerprint(route).to_le_bytes());
    out.extend_from_slice(&baseline.direct_magnitude().to_bits().to_le_bytes());
    out.extend_from_slice(&baseline.noise_power().to_bits().to_le_bytes());
    for magnitude in magnitudes {
        out.extend_from_slice(&magnitude.to_bits().to_le_bytes());
    }
    Ok(out)
}

/// Reads little-endian words from a byte slice; every read is bounds checked.
struct Reader<'a> {
    bytes: &'a [u8],
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], BaselineError> {
        let (head, rest) = self
            .bytes
            .split_first_chunk::<N>()
            .ok_or(BaselineError::Malformed)?;
        self.bytes = rest;
        Ok(*head)
    }

    fn u16(&mut self) -> Result<u16, BaselineError> {
        self.take::<2>().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Result<u32, BaselineError> {
        self.take::<4>().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Result<u64, BaselineError> {
        self.take::<8>().map(u64::from_le_bytes)
    }

    fn f32(&mut self) -> Result<f32, BaselineError> {
        self.u32().map(f32::from_bits)
    }
}

/// Decodes a record for `config`, strictly.
///
/// # Errors
///
/// [`BaselineError::TooLarge`], [`BaselineError::Malformed`] (magic, length, counts),
/// [`BaselineError::Version`], [`BaselineError::ConfigChanged`], or
/// [`BaselineError::Rejected`] when the values no longer pass the calibration gates.
pub fn decode_baseline(
    bytes: &[u8],
    config: &SonarConfig,
) -> Result<StoredBaseline, BaselineError> {
    if bytes.len() > MAX_BASELINE_BYTES {
        return Err(BaselineError::TooLarge);
    }
    let mut reader = Reader { bytes };
    if reader.take::<8>()? != BASELINE_MAGIC {
        return Err(BaselineError::Malformed);
    }
    if reader.u16()? != BASELINE_VERSION || reader.u16()? != BASELINE_DSP_REVISION {
        return Err(BaselineError::Version);
    }
    let analyzer = EchoAnalyzer::new(config);
    let bins = analyzer.echo_lags();
    let mut words = [0_u32; 8];
    for word in &mut words {
        *word = reader.u32()?;
    }
    if words != config_words(config, bins) {
        return Err(BaselineError::ConfigChanged);
    }
    if bytes.len() != BASELINE_HEADER_LEN.saturating_add(bins.saturating_mul(4)) {
        return Err(BaselineError::Malformed);
    }
    let fingerprint = reader.u64()?;
    let direct = reader.f32()?;
    let noise = reader.f32()?;
    let mut magnitudes = Vec::with_capacity(bins);
    for _ in 0..bins {
        magnitudes.push(reader.f32()?);
    }
    if !reader.bytes.is_empty() {
        return Err(BaselineError::Malformed);
    }
    let baseline = Baseline::restore(analyzer, direct, noise, &magnitudes)
        .map_err(|_| BaselineError::Rejected)?;
    Ok(StoredBaseline {
        fingerprint,
        baseline,
    })
}
