//! Scripted position source of the locate suites (GitHub #679): counts every fix (each one is
//! where the GeoClue source would open its system bus connection) and answers a programmable
//! result after an optional delay of the paused tokio clock.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use soos_locate::{Fix, FixFuture, LocateError, LocateMode, PositionSource};

/// The fix the scripted source answers: Paris, 34.2 m, at a fixed Unix second.
pub const LATITUDE: f64 = 48.856_613;
pub const LONGITUDE: f64 = 2.352_222;
pub const ACCURACY_M: f64 = 34.2;
pub const FIXED_AT: u64 = 1_765_500_000;
/// Fragments of the coordinates that must never appear in a log line or a file.
pub const COORDINATE_NEEDLES: [&str; 4] = ["48.85", "856613", "2.3522", "352222"];

/// What the next fixes answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer {
    Located,
    Fail(LocateError),
    Hang,
}

pub struct ScriptedLocator {
    pub calls: AtomicUsize,
    pub answer: Mutex<Answer>,
    pub delay: Mutex<Duration>,
}

impl ScriptedLocator {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            calls: AtomicUsize::new(0),
            answer: Mutex::new(Answer::Located),
            delay: Mutex::new(Duration::ZERO),
        })
    }

    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    pub fn set(&self, answer: Answer) {
        *self.answer.lock().unwrap() = answer;
    }

    pub fn set_delay(&self, delay: Duration) {
        *self.delay.lock().unwrap() = delay;
    }

    /// The `Options::locate` value of this source with `mode`.
    pub fn wired(
        self: &Arc<Self>,
        mode: LocateMode,
    ) -> Option<(LocateMode, Arc<dyn PositionSource>)> {
        let source: Arc<dyn PositionSource> = self.clone();
        Some((mode, source))
    }
}

impl PositionSource for ScriptedLocator {
    fn fix(&self) -> FixFuture<'_> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let answer = *self.answer.lock().unwrap();
        let delay = *self.delay.lock().unwrap();
        Box::pin(async move {
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            match answer {
                Answer::Located => Fix::new(LATITUDE, LONGITUDE, ACCURACY_M, FIXED_AT),
                Answer::Fail(error) => Err(error),
                Answer::Hang => std::future::pending().await,
            }
        })
    }
}
