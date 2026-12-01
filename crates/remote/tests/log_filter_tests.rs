//! Contract test of the fixed `soos-remote` log filter (security review 2026-11-10 batch 1,
//! GitHub #478; finding #611 `RUNLB-01`; spec `AI/architect_spec_remote_passkey_visibility.md`
//! §2.1; matrix RPV7).
//!
//! The only test of this binary changes the process environment (`RUST_LOG`), so it lives
//! alone in its own test binary: no other test reads the environment concurrently.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::io::Write;
use std::sync::{Arc, Mutex};

use tracing_subscriber::fmt::MakeWriter;

use soos_remote::audit;
use soos_remote::logging::service_filter;
use soos_remote::SERVICE_LOG_DIRECTIVE;

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<u8>>>);

struct CaptureWriter(Arc<Mutex<Vec<u8>>>);

impl Write for CaptureWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Capture {
    type Writer = CaptureWriter;

    fn make_writer(&'a self) -> Self::Writer {
        CaptureWriter(Arc::clone(&self.0))
    }
}

/// RPV7 (RUNLB-01 regression): whatever `RUST_LOG` the service inherits (`off`, `warn`, a
/// target-only directive, `trace`), the production filter keeps every audit line at `info`
/// and never enables `debug` output.
#[test]
fn test_rpv_service_filter_ignores_rust_log() {
    assert_eq!(SERVICE_LOG_DIRECTIVE, "info");
    for value in [
        "off",
        "warn",
        "other_crate=debug",
        "trace",
        "soos_remote=error",
    ] {
        std::env::set_var("RUST_LOG", value);
        let capture = Capture::default();
        let subscriber = tracing_subscriber::fmt()
            .with_env_filter(service_filter())
            .with_ansi(false)
            .with_writer(capture.clone())
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            audit::passkey_set_changed(soos_remote::passkey_watch::PasskeySetChange {
                added: 1,
                removed: 0,
            });
            audit::lock_requested(soos_remote::identity::PathClass::Funnel);
            tracing::debug!("debug detail that must stay hidden");
        });
        let text = String::from_utf8(capture.0.lock().unwrap().clone()).unwrap();
        assert!(
            text.contains("passkey set changed"),
            "RUST_LOG={value}: {text}"
        );
        assert!(
            text.contains("remote lock requested"),
            "RUST_LOG={value}: {text}"
        );
        assert!(
            !text.contains("debug detail"),
            "RUST_LOG={value} raised verbosity: {text}"
        );
    }
    std::env::remove_var("RUST_LOG");
}
