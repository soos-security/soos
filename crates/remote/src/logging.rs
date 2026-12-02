//! Log filter of the `soos-remote` service (security review 2026-11-10 batch 1, GitHub #478,
//! finding #611 `RUNLB-01`; ADR 2026-11-20 "Passkey-Set Notices, Funnel Unlock Notices and
//! Attributed Audit Lines in `soos-remote`").
//!
//! The filter is fixed in code: `RUST_LOG` (or any other environment variable) is never read,
//! so a variable inherited from the desktop session or the systemd user manager can neither
//! drop the audit lines of `crate::audit` (`info`/`warn`, target `soos_remote::audit`) nor
//! raise dependency logging of this Internet-facing service. The push sender follows the
//! same rule (ADR 2026-10-06 "Web Push Notifications for Failed-Password Alerts Through a
//! Separate Sender Unit" item (9)).

use tracing_subscriber::EnvFilter;

use crate::SERVICE_LOG_DIRECTIVE;

/// The fixed filter of the service: [`SERVICE_LOG_DIRECTIVE`] (`info`) for every target.
#[must_use]
pub fn service_filter() -> EnvFilter {
    EnvFilter::new(SERVICE_LOG_DIRECTIVE)
}
