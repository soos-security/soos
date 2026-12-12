//! One position of the PC, bounded and redacted.
//!
//! The only way out of a [`Fix`] is [`Fix::response_body`], the JSON body of the HTTP answer.
//! `Debug` prints `Fix(<redacted>)`; there is no `Display`, no `Clone`, no `Copy`, no accessor
//! and no serde implementation, so a fix cannot be formatted into a log line, copied into a
//! store or handed to a push payload builder. The fields are wiped when the fix is dropped.

use std::fmt;
use std::fmt::Write as _;

use zeroize::Zeroize;

use crate::{LocateError, MAX_ACCURACY_M};

/// One position: latitude and longitude in degrees (WGS 84), accuracy radius in metres and the
/// time of the fix in Unix seconds.
pub struct Fix {
    latitude: f64,
    longitude: f64,
    accuracy_m: f64,
    fixed_at_unix_s: u64,
}

impl Fix {
    /// A checked fix: finite latitude in `-90..=90`, finite longitude in `-180..=180`, finite
    /// accuracy in `0..=MAX_ACCURACY_M`. Anything else is [`LocateError::NoFix`].
    ///
    /// # Errors
    ///
    /// [`LocateError::NoFix`].
    pub fn new(
        latitude: f64,
        longitude: f64,
        accuracy_m: f64,
        fixed_at_unix_s: u64,
    ) -> Result<Self, LocateError> {
        let valid = latitude.is_finite()
            && longitude.is_finite()
            && accuracy_m.is_finite()
            && (-90.0..=90.0).contains(&latitude)
            && (-180.0..=180.0).contains(&longitude)
            && (0.0..=MAX_ACCURACY_M).contains(&accuracy_m);
        if valid {
            Ok(Self {
                latitude,
                longitude,
                accuracy_m,
                fixed_at_unix_s,
            })
        } else {
            Err(LocateError::NoFix)
        }
    }

    /// The JSON body of the answer: `{"result":"located","latitude":…,"longitude":…,
    /// "accuracy_m":…,"fixed_at":…}`. Degrees with six decimals (about 0.1 m), the accuracy
    /// rounded up to whole metres, `fixed_at` in Unix seconds.
    #[must_use]
    pub fn response_body(&self) -> Vec<u8> {
        let accuracy = whole_metres(self.accuracy_m);
        let mut body = String::with_capacity(128);
        let _ = write!(
            body,
            "{{\"result\":\"located\",\"latitude\":{:.6},\"longitude\":{:.6},\"accuracy_m\":{},\"fixed_at\":{}}}",
            self.latitude, self.longitude, accuracy, self.fixed_at_unix_s
        );
        body.into_bytes()
    }
}

/// `accuracy_m` (finite, `0..=MAX_ACCURACY_M`, checked by [`Fix::new`]) rounded up to whole
/// metres.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is finite and within 0..=1_000_000 (checked by Fix::new), so it fits u32 exactly"
)]
fn whole_metres(accuracy_m: f64) -> u32 {
    accuracy_m.ceil().clamp(0.0, MAX_ACCURACY_M) as u32
}

impl fmt::Debug for Fix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Fix(<redacted>)")
    }
}

impl Drop for Fix {
    fn drop(&mut self) {
        self.latitude.zeroize();
        self.longitude.zeroize();
        self.accuracy_m.zeroize();
        self.fixed_at_unix_s.zeroize();
    }
}
