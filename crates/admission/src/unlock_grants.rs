//! The last yes of soos for each account, in memory (GitHub #921, ADR 2026-12-26 "Last Way of
//! Opening, Kept in the Memory of the Daemon"; spec `AI/architect_spec_phone_activity.md` 5.2).
//!
//! The daemon writes one method and one time per account after a yes was delivered, and answers
//! `RequestKind::LastUnlock` from it. It is information for the owner's phone: nothing may be
//! authorised from it. It is never written to a file or a log, and has no `Debug`.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use soos_protocol::types::{UnlockGrant, UnlockMethod};

/// A yes older than this is never served.
pub const GRANT_TTL_MS: u64 = 30_000;
/// Accounts remembered; the oldest yes leaves.
pub const GRANT_MAX_ACCOUNTS: usize = 16;
const NS_PER_MS: u64 = 1_000_000;

/// One slot per account, shared by the dispatcher, the presence worker and the tap driver.
#[derive(Clone, Default)]
pub struct UnlockGrants {
    slots: Arc<Mutex<BTreeMap<u32, UnlockGrant>>>,
}

impl UnlockGrants {
    /// Replaces the slot of `uid`, unless it holds a newer yes: a call that ends late is noted
    /// late. `boot_ns` is `CLOCK_BOOTTIME`, read before the yes was given. A poisoned lock records
    /// nothing.
    pub fn record(&self, uid: u32, method: UnlockMethod, boot_ns: u64) {
        let Ok(mut slots) = self.slots.lock() else {
            return;
        };
        let boot_ms = boot_ns / NS_PER_MS;
        if slots.get(&uid).is_some_and(|last| last.boot_ms > boot_ms) {
            return;
        }
        slots.insert(uid, UnlockGrant { method, boot_ms });
        if slots.len() > GRANT_MAX_ACCOUNTS {
            let oldest = slots.iter().min_by_key(|(_, grant)| grant.boot_ms);
            if let Some(oldest) = oldest.map(|(uid, _)| *uid) {
                slots.remove(&oldest);
            }
        }
    }

    /// The slot of `uid`; `None` when absent, older than [`GRANT_TTL_MS`], dated after `now` or on
    /// a poisoned lock. A slot that is too old is erased.
    #[must_use]
    pub fn view(&self, uid: u32, now_boot_ns: u64) -> Option<UnlockGrant> {
        let mut slots = self.slots.lock().ok()?;
        let grant = *slots.get(&uid)?;
        // `None`: noted after the caller read its clock.
        let age_ms = (now_boot_ns / NS_PER_MS).checked_sub(grant.boot_ms)?;
        if age_ms <= GRANT_TTL_MS {
            return Some(grant);
        }
        slots.remove(&uid);
        None
    }
}
