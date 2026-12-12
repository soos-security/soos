//! The lock-on-removal monitor of the daemon (`[hwkey] lock_on_removal`, off by default; ADR
//! 2026-12-12 "Physical Security Key Transport and Enrolment").
//!
//! One synchronous [`RemovalMonitor::step`] per poll, run by the daemon on a blocking thread
//! every [`REMOVAL_POLL_INTERVAL_MS`]:
//! - **Disarmed**: the FIDO devices under sysfs are scanned (bounded). Each device identity
//!   not probed yet gets one silent presence check (`up = false`, no PIN, `credProtect` 2 lets
//!   the key answer for an allowed credential) per user with an active FIDO2 key, bounded by
//!   [`PRESENCE_PROBE_TIMEOUT`]. A verified [`soos_hwkey::PresenceProof`] whose counter
//!   commits to the store arms the [`RemovalWatch`] and binds it to that device identity
//!   (review MINOR-3 of #817). Only a probe that completed (an answer, or "no enrolled
//!   credential") is remembered; a probe that failed (open error, timeout, busy key) is retried
//!   with a bounded backoff ([`PROBE_BACKOFF_FIRST_MS`] doubling up to
//!   [`PROBE_BACKOFF_MAX_MS`], at most [`MAX_PROBE_FAILURES`] times; review MINOR-1 of #817
//!   PR 2). A device is probed again after it is plugged in again or the store changed (a key
//!   enrolled meanwhile). [`RemovalMonitor::step_with_stop`] checks the caller's stop request
//!   between two probes (review MINOR-2), so one step never outlives a stop by more than one
//!   probe.
//! - **Armed**: a revoked or deleted armed key disarms at once; otherwise
//!   [`still_present`] gives a tri-state [`DeviceState`]; [`RemovalAction::Lock`] comes out
//!   exactly once after the confirmation polls, and [`DeviceState::Unknown`] never locks
//!   (owner decision of 2026-12-12; review MINOR-2).
//!
//! The monitor never unlocks and never names logind: the daemon turns
//! [`RemovalAction::Lock`] into its dedicated `lock_session` call. Nothing here logs.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use soos_hwkey::{
    verify_presence, ChallengeBook, CredentialStore, DeviceState, KeyId, KeyKind, KeyMode,
    KeyPolicy, KeyStatus, PresenceProof, Purpose, RemovalAction, RemovalWatch, UserName, RP_ID,
};

use crate::authenticator::{AssertionRequest, Authenticator, AuthenticatorError};
use crate::hid_authenticator::HidAuthenticator;
use crate::hidraw::{open_verified, scan, still_present, DeviceIdentity, FidoDevice, SYSFS_HIDRAW};
use crate::random;
use crate::store_file::CredentialStoreFile;
use crate::transport::HidrawDevice;

/// Period of one poll.
pub const REMOVAL_POLL_INTERVAL_MS: u64 = 500;
/// Bound of one presence probe (open, INIT and every silent assertion of one device).
pub const PRESENCE_PROBE_TIMEOUT: Duration = Duration::from_millis(1_500);
/// Lifetime of a presence challenge.
pub const PRESENCE_CHALLENGE_TTL_MS: u64 = 5_000;
/// Most device identities remembered as probed.
pub const MAX_PROBED_DEVICES: usize = 16;
/// Delay before the first retry of a failed probe.
pub const PROBE_BACKOFF_FIRST_MS: u64 = 1_000;
/// Longest delay between two retries of a failed probe.
pub const PROBE_BACKOFF_MAX_MS: u64 = 30_000;
/// Failed probes of one device before it is left alone until it is plugged in again.
pub const MAX_PROBE_FAILURES: u32 = 5;

/// The probe bookkeeping of one device identity.
#[derive(Debug, Clone)]
struct Probed {
    identity: DeviceIdentity,
    /// The device was probed to completion (or gave up after [`MAX_PROBE_FAILURES`]).
    done: bool,
    failures: u32,
    retry_at_ms: u64,
}

/// What one probe of one device concluded.
enum ProbeOutcome {
    /// A verified and committed presence.
    Armed(PresenceProof),
    /// The device answered: it holds no enrolled credential, or its answer did not verify.
    Completed,
    /// The probe could not finish (open error, timeout, busy key, store write): retry later.
    Failed,
}

/// The backoff before retry number `failures` (1-based).
fn probe_backoff_ms(failures: u32) -> u64 {
    let shift = failures.saturating_sub(1).min(16);
    PROBE_BACKOFF_FIRST_MS
        .saturating_mul(1u64 << shift)
        .min(PROBE_BACKOFF_MAX_MS)
}

/// Opens a FIDO device as an [`Authenticator`].
pub trait DeviceOpener {
    /// The opened key.
    type Device: Authenticator;

    /// Opens `device`, bounded by `deadline`.
    ///
    /// # Errors
    /// Every [`AuthenticatorError`].
    fn open(
        &mut self,
        device: &FidoDevice,
        deadline: Instant,
    ) -> Result<Self::Device, AuthenticatorError>;
}

/// The production opener: `/dev/hidrawN` through CTAPHID, opened by identity (review MINOR-4
/// of #817: the device number and the sysfs identity are checked on the opened descriptor).
#[derive(Debug, Clone, Copy, Default)]
pub struct HidrawOpener;

impl DeviceOpener for HidrawOpener {
    type Device = HidAuthenticator<HidrawDevice>;

    fn open(
        &mut self,
        device: &FidoDevice,
        deadline: Instant,
    ) -> Result<Self::Device, AuthenticatorError> {
        let opened = open_verified(std::path::Path::new(SYSFS_HIDRAW), device)?;
        HidAuthenticator::init(opened, deadline)
    }
}

/// The monitor's view for the status file and the logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemovalStatus {
    /// No verified key is armed.
    Disarmed,
    /// The armed key is plugged in.
    Present,
    /// The armed key was missing at the last poll (the lock fires on confirmation).
    Absent,
    /// sysfs could not be read: the key counts as present, nothing locks.
    Unknown,
}

impl RemovalStatus {
    /// Stable lowercase name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disarmed => "disarmed",
            Self::Present => "present",
            Self::Absent => "absent",
            Self::Unknown => "unknown",
        }
    }
}

/// Why the watch changed this step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArmChange {
    /// Nothing changed.
    None,
    /// A verified presence armed the watch.
    Armed,
    /// The armed key was revoked or removed from the store.
    Revoked,
}

/// What one step did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepReport {
    /// The view after the step.
    pub status: RemovalStatus,
    /// [`RemovalAction::Lock`] at most once per removal.
    pub action: RemovalAction,
    /// Arming changes.
    pub change: ArmChange,
}

/// The lock-on-removal monitor.
pub struct RemovalMonitor<O> {
    class_dir: PathBuf,
    store: CredentialStoreFile,
    watch: RemovalWatch,
    armed_device: Option<DeviceIdentity>,
    probed: Vec<Probed>,
    store_digest: Option<[u8; 32]>,
    book: ChallengeBook,
    opener: O,
    status: RemovalStatus,
}

impl<O> std::fmt::Debug for RemovalMonitor<O> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemovalMonitor")
            .field("armed", &self.watch.is_armed())
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

impl<O: DeviceOpener> RemovalMonitor<O> {
    /// A disarmed monitor. With `lock_on_removal` off it never probes, never arms and never
    /// locks. Performs no I/O.
    #[must_use]
    pub fn new(
        lock_on_removal: bool,
        class_dir: PathBuf,
        store: CredentialStoreFile,
        opener: O,
    ) -> Self {
        let policy = KeyPolicy::new(KeyMode::Off, false, lock_on_removal).unwrap_or_default();
        Self {
            class_dir,
            store,
            watch: RemovalWatch::new(&policy),
            armed_device: None,
            probed: Vec::new(),
            store_digest: None,
            book: ChallengeBook::new(),
            opener,
            status: RemovalStatus::Disarmed,
        }
    }

    /// The device opener (read-only; tests count its opens).
    #[must_use]
    pub fn opener(&self) -> &O {
        &self.opener
    }

    /// Whether a removal would lock now.
    #[must_use]
    pub fn is_armed(&self) -> bool {
        self.watch.is_armed()
    }

    /// The current view.
    #[must_use]
    pub fn status(&self) -> RemovalStatus {
        self.status
    }

    /// One poll at monotonic `now_ms`.
    pub fn step(&mut self, now_ms: u64) -> StepReport {
        self.step_with_stop(now_ms, &|| false)
    }

    /// One poll at monotonic `now_ms`; `stop` is checked before each device probe, and a
    /// requested stop ends the step at once (review MINOR-2 of #817 PR 2).
    pub fn step_with_stop(&mut self, now_ms: u64, stop: &dyn Fn() -> bool) -> StepReport {
        let (action, change) = match (self.watch.armed_key(), self.armed_device.clone()) {
            (Some(key_id), Some(identity)) => self.poll_armed(key_id, &identity),
            _ => (RemovalAction::None, self.probe_new_devices(now_ms, stop)),
        };
        StepReport {
            status: self.status,
            action,
            change,
        }
    }

    fn disarm(&mut self) {
        if let Some(key_id) = self.watch.armed_key() {
            self.watch.disarm_key(&key_id);
        }
        self.armed_device = None;
        self.status = RemovalStatus::Disarmed;
    }

    fn poll_armed(
        &mut self,
        key_id: KeyId,
        identity: &DeviceIdentity,
    ) -> (RemovalAction, ArmChange) {
        // A store that cannot be read keeps the watch: it only ever removes rights.
        if let Ok(store) = self.store.load() {
            let active = store
                .get(&key_id)
                .is_some_and(|r| r.status() == KeyStatus::Active);
            if !active {
                self.disarm();
                return (RemovalAction::None, ArmChange::Revoked);
            }
        }
        let state = still_present(&self.class_dir, identity);
        let action = self.watch.observe_state(state);
        if action == RemovalAction::Lock {
            self.armed_device = None;
            self.status = RemovalStatus::Disarmed;
        } else {
            self.status = match state {
                DeviceState::Present => RemovalStatus::Present,
                DeviceState::Absent => RemovalStatus::Absent,
                DeviceState::Unknown => RemovalStatus::Unknown,
            };
        }
        (action, ArmChange::None)
    }

    fn probe_new_devices(&mut self, now_ms: u64, stop: &dyn Fn() -> bool) -> ArmChange {
        self.status = RemovalStatus::Disarmed;
        if !self.watch.enabled() {
            return ArmChange::None;
        }
        let Ok(store) = self.store.load() else {
            return ArmChange::None;
        };
        let digest: [u8; 32] = Sha256::digest(store.encode().as_bytes()).into();
        if self.store_digest != Some(digest) {
            // A key enrolled or revoked meanwhile: every plugged device is worth a new probe.
            self.store_digest = Some(digest);
            self.probed.clear();
        }
        let users = fido_users(&store);
        if users.is_empty() {
            return ArmChange::None;
        }
        let Ok(scan) = scan(&self.class_dir) else {
            return ArmChange::None;
        };
        if !scan.incomplete {
            self.probed
                .retain(|seen| scan.devices.iter().any(|d| d.identity() == &seen.identity));
        }
        for device in &scan.devices {
            let index = match self
                .probed
                .iter()
                .position(|seen| &seen.identity == device.identity())
            {
                Some(index) => index,
                None if self.probed.len() >= MAX_PROBED_DEVICES => break,
                None => {
                    self.probed.push(Probed {
                        identity: device.identity().clone(),
                        done: false,
                        failures: 0,
                        retry_at_ms: 0,
                    });
                    self.probed.len().saturating_sub(1)
                }
            };
            let due = self
                .probed
                .get(index)
                .is_some_and(|seen| !seen.done && now_ms >= seen.retry_at_ms);
            if !due {
                continue;
            }
            if stop() {
                break;
            }
            let outcome = self.probe(device, &store, &users, now_ms);
            let Some(seen) = self.probed.get_mut(index) else {
                break;
            };
            match outcome {
                ProbeOutcome::Armed(proof) => {
                    seen.done = true;
                    self.watch.arm_presence(&proof);
                    self.armed_device = Some(device.identity().clone());
                    self.status = RemovalStatus::Present;
                    return ArmChange::Armed;
                }
                ProbeOutcome::Completed => seen.done = true,
                ProbeOutcome::Failed => {
                    seen.failures = seen.failures.saturating_add(1);
                    seen.done = seen.failures >= MAX_PROBE_FAILURES;
                    seen.retry_at_ms = now_ms.saturating_add(probe_backoff_ms(seen.failures));
                }
            }
        }
        ArmChange::None
    }

    /// One silent presence check of `device` for each user; the first verified and committed
    /// proof wins.
    fn probe(
        &mut self,
        device: &FidoDevice,
        store: &CredentialStore,
        users: &[UserName],
        now_ms: u64,
    ) -> ProbeOutcome {
        let Some(deadline) = Instant::now().checked_add(PRESENCE_PROBE_TIMEOUT) else {
            return ProbeOutcome::Failed;
        };
        let Ok(mut key) = self.opener.open(device, deadline) else {
            return ProbeOutcome::Failed;
        };
        for user in users {
            let Ok(nonce) = random::nonce() else {
                return ProbeOutcome::Failed;
            };
            let Ok(issued) = self.book.issue(
                nonce,
                user,
                Purpose::Presence,
                now_ms,
                PRESENCE_CHALLENGE_TTL_MS,
            ) else {
                return ProbeOutcome::Failed;
            };
            let allow = store.allow_list(user);
            let answer = key.get_assertion(
                &AssertionRequest {
                    rp_id: RP_ID,
                    client_data_hash: issued.client_data_hash,
                    allow_list: &allow,
                    user_presence: false,
                    pin_uv_auth: None,
                },
                deadline,
            );
            // Always consumed: one challenge, one answer.
            let Ok(challenge) = self.book.consume(&issued.nonce, now_ms) else {
                return ProbeOutcome::Failed;
            };
            let raw = match answer {
                Ok(raw) => raw,
                Err(AuthenticatorError::NoCredentials) => continue,
                Err(_) => return ProbeOutcome::Failed,
            };
            let Ok(proof) = verify_presence(store, &challenge, &raw.response()) else {
                return ProbeOutcome::Completed;
            };
            if self.store.update(|s| s.commit_presence(&proof)).is_err() {
                return ProbeOutcome::Failed;
            }
            return ProbeOutcome::Armed(proof);
        }
        ProbeOutcome::Completed
    }
}

/// The distinct users with an active FIDO2 key, in store order.
fn fido_users(store: &CredentialStore) -> Vec<UserName> {
    let mut users: Vec<UserName> = Vec::new();
    for listing in store.listing() {
        if listing.kind == KeyKind::Fido2
            && listing.status == KeyStatus::Active
            && !users.contains(&listing.user)
        {
            users.push(listing.user);
        }
    }
    users
}
