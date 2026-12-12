//! POSIX clock reading of the presence state (moved from `soos_daemon::pipeline`, GitHub #671
//! PR 10). `soos_daemon::pipeline::current_monotonic_nanos_from_clock` delegates here and maps
//! the error to `DaemonError::Clock` with the same message.

use crate::PresenceError;

/// Retrieves monotonic nanoseconds from the specified POSIX clock identifier.
///
/// # Errors
///
/// Returns [`PresenceError::Clock`] if `clock_gettime` fails or returns negative components.
pub fn nanos_from_clock(clock_id: nix::time::ClockId) -> Result<u64, PresenceError> {
    match nix::time::clock_gettime(clock_id) {
        Ok(ts) => {
            let sec = ts.tv_sec();
            let nsec = ts.tv_nsec();
            if sec >= 0 && nsec >= 0 {
                let sec_ns = u64::try_from(sec)
                    .map_err(|e| PresenceError::Clock(format!("Invalid clock seconds {sec}: {e}")))?
                    .saturating_mul(1_000_000_000);
                let nsec_u64 = u64::try_from(nsec).map_err(|e| {
                    PresenceError::Clock(format!("Invalid clock nanoseconds {nsec}: {e}"))
                })?;
                Ok(sec_ns.saturating_add(nsec_u64))
            } else {
                Err(PresenceError::Clock(format!(
                    "Negative clock timestamp returned: sec={sec}, nsec={nsec}"
                )))
            }
        }
        Err(err) => Err(PresenceError::Clock(format!("clock_gettime failed: {err}"))),
    }
}
