//! Scripted position source for tests (feature `mock`, never in a production build).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use crate::{Fix, FixFuture, LocateError, PositionSource};

/// What the next fixes answer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Script {
    /// A fix with these values (latitude, longitude, accuracy in metres, Unix seconds).
    Fix(f64, f64, f64, u64),
    /// This error.
    Fail(LocateError),
    /// Never answers (the deadline decides).
    Hang,
}

/// A source that counts its fixes and answers the current [`Script`] after an optional delay.
#[derive(Debug)]
pub struct ScriptedSource {
    script: Mutex<Script>,
    delay: Mutex<Duration>,
    calls: AtomicUsize,
}

impl ScriptedSource {
    /// A source answering `script` at once.
    #[must_use]
    pub fn new(script: Script) -> Self {
        Self {
            script: Mutex::new(script),
            delay: Mutex::new(Duration::ZERO),
            calls: AtomicUsize::new(0),
        }
    }

    /// Replaces the script of the next fixes.
    pub fn set(&self, script: Script) {
        *self.script.lock().unwrap_or_else(PoisonError::into_inner) = script;
    }

    /// Delays every answer by `delay` (tokio time).
    pub fn set_delay(&self, delay: Duration) {
        *self.delay.lock().unwrap_or_else(PoisonError::into_inner) = delay;
    }

    /// How many fixes were asked (each one is where the production source would open its bus
    /// connection).
    #[must_use]
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl PositionSource for ScriptedSource {
    fn fix(&self) -> FixFuture<'_> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let script = *self.script.lock().unwrap_or_else(PoisonError::into_inner);
        let delay = *self.delay.lock().unwrap_or_else(PoisonError::into_inner);
        Box::pin(async move {
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            match script {
                Script::Fix(latitude, longitude, accuracy_m, at) => {
                    Fix::new(latitude, longitude, accuracy_m, at)
                }
                Script::Fail(error) => Err(error),
                Script::Hang => std::future::pending().await,
            }
        })
    }
}
