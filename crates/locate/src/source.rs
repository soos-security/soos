//! The position source seam and the deadline of one fix.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use crate::{Fix, LocateError};

/// The future of one fix.
pub type FixFuture<'a> = Pin<Box<dyn Future<Output = Result<Fix, LocateError>> + Send + 'a>>;

/// Where a fix comes from: [`crate::geoclue::GeoClueSource`] in production, the scripted
/// source of the `mock` feature in tests.
pub trait PositionSource: Send + Sync {
    /// One fix. An implementation opens its resources here, never in its constructor, and
    /// releases them before the future completes or when it is dropped.
    fn fix(&self) -> FixFuture<'_>;
}

/// One fix of `source` under `deadline`; a fix still pending at the deadline is dropped (its
/// resources with it) and answers [`LocateError::Timeout`].
///
/// # Errors
///
/// Every [`LocateError`] of the source, and [`LocateError::Timeout`].
pub async fn locate_within(
    source: &dyn PositionSource,
    deadline: Duration,
) -> Result<Fix, LocateError> {
    match tokio::time::timeout(deadline, source.fix()).await {
        Ok(result) => result,
        Err(_) => Err(LocateError::Timeout),
    }
}
