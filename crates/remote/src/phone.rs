//! `soos-remote phone`: the pairing QR code (GitHub #735 PR 3; ADR 2026-12-11 "Android App as a
//! Trusted Web Activity Shell With a One-QR Install"; architect spec
//! `AI/architect_spec_android_twa.md` §3.1 and §3.5).
//!
//! Pure: builds `https://<rp_id>/#enroll=<code>` and draws it as one QR code in UTF-8 half
//! blocks (two module rows per terminal line, the light modules drawn, so the symbol reads on a
//! dark terminal; phone scanners also read the inverted form on a light one). The code itself
//! is issued by [`crate::enroll::issue_code`], the path of `soos-remote enroll-code`. No clock,
//! file, environment or log is touched here; the caller prints the lines once on stdout.

use qrcodegen::{QrCode, QrCodeEcc};
use zeroize::Zeroizing;

use crate::enroll::EnrollCode;

/// Exit status of `soos-remote phone` when `rp_id` is not configured (spec §3.5).
pub const EXIT_PHONE_NO_RP_ID: u8 = 2;

/// Light modules around the symbol (the 4-module quiet zone of ISO/IEC 18004).
pub const PHONE_QR_QUIET_ZONE: usize = 4;

/// Fragment the web app pre-fills from (`ENROLL_FRAGMENT` of `assets/app.js`).
pub const PHONE_URL_FRAGMENT: &str = "#enroll=";

/// Longest text drawn: the URL of a 253-byte `rp_id` fits with room to spare.
pub const MAX_PHONE_QR_TEXT_BYTES: usize = 512;

/// The one-line instruction printed under the URL (ASCII only).
pub const PHONE_INSTRUCTION: &str = "Scan this code with the phone camera while the phone is on the tailnet, create the passkey right away (code valid 5 min, single use), then tap \"Open in the soos app\".";

/// Rendering failure; value-free.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PhoneError {
    /// Empty, longer than [`MAX_PHONE_QR_TEXT_BYTES`] or refused by the encoder.
    #[error("pairing URL cannot be drawn as a QR code")]
    Unencodable,
}

/// `https://<rp_id>/#enroll=<XXXXX-XXXXX>`; zeroized on drop.
#[must_use]
pub fn pairing_url(rp_id: &str, code: &EnrollCode) -> Zeroizing<String> {
    let shown = Zeroizing::new(code.display());
    Zeroizing::new(format!(
        "https://{rp_id}/{PHONE_URL_FRAGMENT}{}",
        shown.as_str()
    ))
}

/// Half-block character of a column: top and bottom module, `true` = light.
fn half_block(top_light: bool, bottom_light: bool) -> char {
    match (top_light, bottom_light) {
        (true, true) => '\u{2588}',
        (true, false) => '\u{2580}',
        (false, true) => '\u{2584}',
        (false, false) => ' ',
    }
}

/// Draws `text` as one QR code (error correction Medium, automatic mask) with the quiet zone:
/// `ceil(side / 2)` lines of exactly `side` characters, `side = size + 2 * quiet zone`.
///
/// # Errors
///
/// [`PhoneError::Unencodable`].
pub fn qr_lines(text: &str) -> Result<Vec<String>, PhoneError> {
    if text.is_empty() || text.len() > MAX_PHONE_QR_TEXT_BYTES {
        return Err(PhoneError::Unencodable);
    }
    let qr = QrCode::encode_text(text, QrCodeEcc::Medium).map_err(|_| PhoneError::Unencodable)?;
    let quiet = i32::try_from(PHONE_QR_QUIET_ZONE).map_err(|_| PhoneError::Unencodable)?;
    let low = quiet.checked_neg().ok_or(PhoneError::Unencodable)?;
    let high = qr
        .size()
        .checked_add(quiet)
        .ok_or(PhoneError::Unencodable)?;
    let side = usize::try_from(high.saturating_sub(low)).map_err(|_| PhoneError::Unencodable)?;
    let mut lines = Vec::with_capacity(side.div_ceil(2));
    // `get_module` is light (false) outside the symbol, which draws the quiet zone.
    for y in (low..high).step_by(2) {
        let below = y.checked_add(1).ok_or(PhoneError::Unencodable)?;
        let mut line = String::with_capacity(side.saturating_mul(3));
        for x in low..high {
            let top_light = !qr.get_module(x, y);
            let bottom_light = below < high && !qr.get_module(x, below);
            line.push(half_block(top_light, bottom_light));
        }
        lines.push(line);
    }
    Ok(lines)
}

/// The whole output of `soos-remote phone`: the QR lines, an empty line, the URL, the
/// instruction. The code appears in the URL line only.
///
/// # Errors
///
/// [`PhoneError::Unencodable`].
pub fn phone_lines(rp_id: &str, code: &EnrollCode) -> Result<Zeroizing<Vec<String>>, PhoneError> {
    let url = pairing_url(rp_id, code);
    let mut lines = Zeroizing::new(qr_lines(&url)?);
    lines.push(String::new());
    lines.push(url.as_str().to_owned());
    lines.push(PHONE_INSTRUCTION.to_owned());
    Ok(lines)
}
