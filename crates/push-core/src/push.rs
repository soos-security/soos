//! Web Push domain moved from `crates/remote/src/push.rs` (GitHub #671; ADR 2026-10-06 "Web
//! Push Notifications for Failed-Password Alerts Through a Separate Sender Unit", architect spec
//! `AI/architect_spec_remote_web_push.md` §5): the `0600` subscription store, the pure
//! coalescing scheduler, the notification payloads, the activity and alarm notices, the
//! transport seam and the `GET /api/push` view types. `soos-remote` re-exports every item at
//! its former path and keeps the Unix-socket transport, the runtime and the dispatcher.
//!
//! Back-online notices (ADR 2026-10-13 "Offline History and Back-Online Push Notifications in
//! `soos-remote`") share the scheduler's spacing and hourly budget with the alert summaries and
//! are built from an [`OfflineNotice`] (enums and times) only.
//!
//! Privacy (O-2): a notification is built only from enums and counts through a fixed
//! vocabulary; no journal text, no account name and never a typed password reaches it.
//! Nothing here logs: no endpoint (a capability URL), key, JWT or ciphertext is ever logged,
//! echoed or returned.

use std::collections::VecDeque;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use base64ct::{Base64UrlUnpadded, Encoding};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Deserializer, Serialize};
use sha2::Sha256;
use soos_companion_state::{
    check_parent_dir, read_owned_file_with_capacity, try_lock_file, write_atomic, BoxFuture,
    StateFileError, StoreLock,
};
use soos_password_alerts::alerts::{Attempt, AttemptKind};
use soos_password_alerts::journal::{AccountClass, SourceClass};
use soos_push_protocol::{
    system_push_socket_path, DeliveryReply, DeliveryRequest, PushEndpoint, PushHost,
};
use soos_web_crypto::webpush::{
    encode_subscription_keys, parse_subscription_keys, UaKeys, VapidKey, WebPushError,
};
use soos_web_crypto::{RandomSource, MAX_PUSH_PLAINTEXT_BYTES};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::offline::{duration_label, OfflineNotice, OfflineReason};
use crate::{
    MAX_PUSH_SEQUENCE, MAX_PUSH_STORE_BYTES, MAX_PUSH_SUBSCRIPTIONS, PUSH_COALESCE_MS,
    PUSH_MAX_PER_HOUR, PUSH_MIN_INTERVAL_MS, PUSH_RECEIPT_TAG_BYTES, PUSH_RECEIPT_TAG_CHARS,
};

/// The rolling window of `PUSH_MAX_PER_HOUR`.
const HOUR_MS: u64 = 3_600_000;
/// Version of the store file.
const STORE_VERSION: u32 = 1;
/// The Declarative Web Push marker (`"web_push": 8030`).
const DECLARATIVE_WEB_PUSH: u32 = 8030;
/// Version of the `soos` payload member.
const PAYLOAD_VERSION: u32 = 1;
/// `notification.tag` of each kind, the worker's tag (`sw.js`), so a browser that shows a
/// Declarative Web Push message itself groups it like the worker and the worker learns the kind
/// from `event.notification` alone (GitHub #568).
const TAG_ALERTS: &str = "soos-alerts";
const TAG_ONLINE: &str = "soos-online";
const TAG_ACTIVITY: &str = "soos-activity";
const TAG_TEST: &str = "soos-test";

// ---------------------------------------------------------------------------------------
// Sequence numbers and delivery receipts (GitHub #568 follow-ups)
// ---------------------------------------------------------------------------------------

// Message sequence numbers and delivery receipts of the Web Push notifications (GitHub #568,
// ADR 2026-12-12 "Web Push Sequence Numbers and Authenticated Delivery Receipts", architect
// spec `AI/architect_spec_push_sequence_receipt.md`).
//
// Every message sent to a subscription carries, inside the encrypted payload, a sequence
// number `s` and a receipt tag `r`:
//
// - `s` is strictly increasing per subscription and never below the send time in Unix
//   milliseconds ([`next_sequence`]), so a new subscription, a renewed one and a store
//   re-created by `push reset` all start above any number the phone's worker remembers. It
//   never exceeds [`MAX_PUSH_SEQUENCE`] (JavaScript's `Number.MAX_SAFE_INTEGER`), so the worker
//   compares it exactly.
// - `r` is HMAC-SHA-256 of a per-store receipt key over the endpoint and `s`, truncated to
//   [`PUSH_RECEIPT_TAG_BYTES`] and rendered as base64url ([`receipt_tag`]). It proves that the
//   phone decrypted that one message, and nothing else: it marks that message delivered and
//   opens no other route (no session, no unlock, no lock, no camera, no status).
//
// Nothing here logs; the key and the tags have no `Debug`.

/// Domain separation of the receipt MAC input.
const RECEIPT_DOMAIN: &[u8] = b"soos web push receipt v1";

/// The per-store receipt key (32 random bytes, kept in the `0600` push store). No `Debug`.
#[derive(Clone)]
pub struct ReceiptKey(Zeroizing<[u8; 32]>);

impl ReceiptKey {
    /// A fresh key from `random`; `None` when the random source fails.
    #[must_use]
    pub fn generate(random: &RandomSource) -> Option<Self> {
        let mut bytes = Zeroizing::new([0u8; 32]);
        random(bytes.as_mut_slice()).ok()?;
        Some(Self(bytes))
    }

    /// The key of its stored base64url text; `None` unless exactly 32 bytes in canonical
    /// unpadded base64url.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let raw = Zeroizing::new(Base64UrlUnpadded::decode_vec(text).ok()?);
        let bytes: [u8; 32] = raw.as_slice().try_into().ok()?;
        let key = Self(Zeroizing::new(bytes));
        // Canonical form only: the text must be what the store writes back.
        (key.encode().as_str() == text).then_some(key)
    }

    /// The stored base64url text of the key.
    #[must_use]
    pub fn encode(&self) -> Zeroizing<String> {
        Zeroizing::new(Base64UrlUnpadded::encode_string(self.0.as_slice()))
    }

    fn mac(&self, endpoint: &PushEndpoint, seq: u64) -> [u8; PUSH_RECEIPT_TAG_BYTES] {
        let mut out = [0u8; PUSH_RECEIPT_TAG_BYTES];
        // HMAC accepts a key of any length: this never fails.
        if let Ok(mut mac) = <Hmac<Sha256> as Mac>::new_from_slice(self.0.as_slice()) {
            mac.update(RECEIPT_DOMAIN);
            mac.update(&[0]);
            mac.update(endpoint.as_str().as_bytes());
            mac.update(&[0]);
            mac.update(&seq.to_be_bytes());
            let full = mac.finalize().into_bytes();
            for (slot, byte) in out.iter_mut().zip(full.iter()) {
                *slot = *byte;
            }
        }
        out
    }
}

/// The sequence number and receipt tag of one message to one subscription. No `Debug`: the
/// tag is the receipt capability of that message.
#[derive(Clone, PartialEq, Eq)]
pub struct PushStamp {
    /// The message's sequence number (`notification.data.s`).
    pub seq: u64,
    /// The receipt tag (`notification.data.r`), [`PUSH_RECEIPT_TAG_CHARS`] base64url
    /// characters.
    pub receipt: String,
}

/// The receipt tag of message `seq` to `endpoint` under `key`.
#[must_use]
pub fn receipt_tag(key: &ReceiptKey, endpoint: &PushEndpoint, seq: u64) -> String {
    Base64UrlUnpadded::encode_string(&key.mac(endpoint, seq))
}

/// Whether `tag` is the receipt tag of message `seq` to `endpoint` (constant-time comparison;
/// a tag of any other length or alphabet is refused before the comparison).
#[must_use]
pub fn receipt_matches(key: &ReceiptKey, endpoint: &PushEndpoint, seq: u64, tag: &str) -> bool {
    if tag.len() != PUSH_RECEIPT_TAG_CHARS {
        return false;
    }
    let Ok(presented) = Base64UrlUnpadded::decode_vec(tag) else {
        return false;
    };
    if presented.len() != PUSH_RECEIPT_TAG_BYTES {
        return false;
    }
    bool::from(
        key.mac(endpoint, seq)
            .as_slice()
            .ct_eq(presented.as_slice()),
    )
}

/// The sequence number after `previous` for a message sent at `now_unix_ms`: the greater of
/// `previous + 1` and `now_unix_ms` (capped at [`MAX_PUSH_SEQUENCE`]); `None` when it would
/// exceed [`MAX_PUSH_SEQUENCE`] (the subscription can no longer be stamped: fail closed).
#[must_use]
pub fn next_sequence(previous: u64, now_unix_ms: u64) -> Option<u64> {
    let after = previous.checked_add(1)?;
    let next = after.max(now_unix_ms.min(MAX_PUSH_SEQUENCE));
    (next <= MAX_PUSH_SEQUENCE).then_some(next)
}

// ---------------------------------------------------------------------------------------
// Store (spec §5.1)
// ---------------------------------------------------------------------------------------

/// One stored subscription. No `Debug`.
pub struct PushSubscription {
    /// The validated endpoint.
    pub endpoint: PushEndpoint,
    /// The phone's keys.
    pub keys: UaKeys,
    /// When it was added (Unix seconds).
    pub created_unix_s: u64,
}

impl PushSubscription {
    fn duplicate(&self) -> Self {
        Self {
            endpoint: self.endpoint.clone(),
            keys: self.keys.clone(),
            created_unix_s: self.created_unix_s,
        }
    }
}

/// The parsed store. No `Debug`.
pub struct PushStoreFile {
    /// The VAPID key.
    pub key: VapidKey,
    /// At most `MAX_PUSH_SUBSCRIPTIONS` subscriptions, in insertion order.
    pub subscriptions: Vec<PushSubscription>,
    /// The delivery receipt key (GitHub #568); created by the first stamped message.
    receipt_key: Option<ReceiptKey>,
    /// The last sequence number of each subscription that has one (GitHub #568); an entry
    /// whose endpoint is no longer stored is never written back.
    sequences: Vec<(PushEndpoint, u64)>,
}

impl PushStoreFile {
    /// The last sequence number sent to `endpoint` (0 before the first stamped message).
    #[must_use]
    pub fn sequence(&self, endpoint: &PushEndpoint) -> u64 {
        self.sequences
            .iter()
            .find(|(e, _)| e == endpoint)
            .map_or(0, |(_, seq)| *seq)
    }

    /// The subscription whose message `seq` carries the receipt tag `tag` (GitHub #568):
    /// `seq` must be a number this store issued to it (`1..=sequence`) and `tag` its receipt
    /// tag under the store's receipt key. Every subscription is checked (no early exit);
    /// `None` without a receipt key or a match. The only use of a receipt tag.
    #[must_use]
    pub fn verify_receipt(&self, seq: u64, tag: &str) -> Option<PushEndpoint> {
        let key = self.receipt_key.as_ref()?;
        let mut found = None;
        for sub in &self.subscriptions {
            let issued = seq != 0 && seq <= self.sequence(&sub.endpoint);
            if receipt_matches(key, &sub.endpoint, seq, tag) && issued && found.is_none() {
                found = Some(sub.endpoint.clone());
            }
        }
        found
    }
}

/// Store failure. Fixed texts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PushStoreError {
    /// Insecure (symlink, mode, owner, not a regular file) or oversized.
    #[error("push store refused")]
    Refused,
    /// Not a valid store (never repaired).
    #[error("push store malformed")]
    Malformed,
    /// An I/O operation failed.
    #[error("push store input/output failed")]
    Io,
    /// Another writer holds the store lock.
    #[error("push store busy")]
    Locked,
    /// The random source failed.
    #[error("random source failed")]
    Random,
    /// The store already holds `MAX_PUSH_SUBSCRIPTIONS` subscriptions.
    #[error("too many push subscriptions")]
    TooMany,
    /// The store file does not exist (only service start and `push reset` create it).
    #[error("push store missing")]
    Missing,
    /// The subscription's sequence number reached `MAX_PUSH_SEQUENCE` (GitHub #568).
    #[error("push sequence exhausted")]
    Exhausted,
}

/// Result of [`PushStore::upsert`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpsertResult {
    /// A new endpoint was stored.
    Added,
    /// An existing endpoint got new keys (creation time kept).
    Replaced,
}

/// Result of [`PushStore::replace_or_upsert`] (ADR 2026-10-12, S-8c).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenewResult {
    /// A new endpoint was stored (no old endpoint removed).
    Added,
    /// An existing endpoint got new keys (no old endpoint removed).
    Replaced,
    /// The old endpoint was removed and the new endpoint added.
    Renewed,
    /// The old endpoint was removed and the already stored new endpoint got new keys.
    RenewedExisting,
}

/// A secret string that is wiped on drop, even when parsing fails half-way. No `Debug`.
pub struct SecretText(pub Zeroizing<String>);

impl<'de> Deserialize<'de> for SecretText {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(|text| Self(Zeroizing::new(text)))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoreIn {
    version: u32,
    vapid_private_key: SecretText,
    subscriptions: Vec<SubscriptionIn>,
    /// Absent in a store written before GitHub #568.
    #[serde(default)]
    receipt_key: Option<SecretText>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubscriptionIn {
    endpoint: String,
    p256dh: String,
    auth: SecretText,
    created_unix_s: u64,
    /// The last sequence number (GitHub #568); absent (0) before the first stamped message.
    #[serde(default)]
    seq: u64,
}

#[derive(Serialize)]
struct StoreOut<'a> {
    version: u32,
    vapid_private_key: &'a str,
    subscriptions: Vec<SubscriptionOut<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    receipt_key: Option<&'a str>,
}

#[derive(Serialize)]
struct SubscriptionOut<'a> {
    endpoint: &'a str,
    p256dh: &'a str,
    auth: &'a str,
    created_unix_s: u64,
    #[serde(skip_serializing_if = "is_zero")]
    seq: u64,
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes the field by reference"
)]
fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// The `keys` member of a subscribe body. No `Debug`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubscribeKeys {
    /// The phone's public key (base64url).
    pub p256dh: String,
    /// The authentication secret (base64url), wiped on drop.
    pub auth: SecretText,
}

/// The JSON body of `POST /api/push/subscribe` (spec §6.2). No `Debug`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
pub struct SubscribeBody {
    /// The endpoint, validated by `PushEndpoint::parse`.
    pub endpoint: String,
    /// Accepted and ignored.
    #[serde(default)]
    #[allow(dead_code, reason = "Accepted and ignored (spec §6.2 step 5)")]
    pub expiration_time: Option<serde::de::IgnoredAny>,
    /// The subscription keys.
    pub keys: SubscribeKeys,
    /// Endpoint of the subscription this one renews (`pushsubscriptionchange`, S-8c).
    #[serde(default)]
    pub replaces_endpoint: Option<String>,
}

/// The JSON body of `POST /api/push/unsubscribe` (spec §6.3).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnsubscribeBody {
    /// The endpoint, validated by `PushEndpoint::parse`.
    pub endpoint: String,
}

fn parse_store(bytes: &[u8]) -> Result<PushStoreFile, PushStoreError> {
    let parsed: StoreIn = serde_json::from_slice(bytes).map_err(|_| PushStoreError::Malformed)?;
    if parsed.version != STORE_VERSION || parsed.subscriptions.len() > MAX_PUSH_SUBSCRIPTIONS {
        return Err(PushStoreError::Malformed);
    }
    let raw = Zeroizing::new(
        Base64UrlUnpadded::decode_vec(&parsed.vapid_private_key.0)
            .map_err(|_| PushStoreError::Malformed)?,
    );
    let scalar: Zeroizing<[u8; 32]> = Zeroizing::new(
        raw.as_slice()
            .try_into()
            .map_err(|_| PushStoreError::Malformed)?,
    );
    let key = VapidKey::from_bytes(&scalar).map_err(|_| PushStoreError::Malformed)?;
    let receipt_key = match &parsed.receipt_key {
        None => None,
        Some(text) => Some(ReceiptKey::parse(&text.0).ok_or(PushStoreError::Malformed)?),
    };
    let mut subscriptions: Vec<PushSubscription> = Vec::with_capacity(parsed.subscriptions.len());
    let mut sequences = Vec::new();
    for entry in &parsed.subscriptions {
        if entry.seq > MAX_PUSH_SEQUENCE {
            return Err(PushStoreError::Malformed);
        }
        let endpoint =
            PushEndpoint::parse(&entry.endpoint).map_err(|_| PushStoreError::Malformed)?;
        if subscriptions.iter().any(|s| s.endpoint == endpoint) {
            return Err(PushStoreError::Malformed);
        }
        let keys = parse_subscription_keys(&entry.p256dh, &entry.auth.0)
            .map_err(|_| PushStoreError::Malformed)?;
        if entry.seq != 0 {
            sequences.push((endpoint.clone(), entry.seq));
        }
        subscriptions.push(PushSubscription {
            endpoint,
            keys,
            created_unix_s: entry.created_unix_s,
        });
    }
    Ok(PushStoreFile {
        key,
        subscriptions,
        receipt_key,
        sequences,
    })
}

fn serialize_store(file: &PushStoreFile) -> Result<Zeroizing<Vec<u8>>, PushStoreError> {
    let private = Zeroizing::new(Base64UrlUnpadded::encode_string(&file.key.to_bytes()[..]));
    let encoded: Vec<(String, Zeroizing<String>)> = file
        .subscriptions
        .iter()
        .map(|s| encode_subscription_keys(&s.keys))
        .collect();
    let receipt = file.receipt_key.as_ref().map(ReceiptKey::encode);
    let out = StoreOut {
        version: STORE_VERSION,
        vapid_private_key: &private,
        receipt_key: receipt.as_ref().map(|text| text.as_str()),
        subscriptions: file
            .subscriptions
            .iter()
            .zip(&encoded)
            .map(|(s, (p256dh, auth))| SubscriptionOut {
                endpoint: s.endpoint.as_str(),
                p256dh,
                auth,
                created_unix_s: s.created_unix_s,
                seq: file.sequence(&s.endpoint),
            })
            .collect(),
    };
    let bytes = Zeroizing::new(serde_json::to_vec(&out).map_err(|_| PushStoreError::Io)?);
    if bytes.len() > MAX_PUSH_STORE_BYTES {
        return Err(PushStoreError::Io);
    }
    Ok(bytes)
}

/// The store error of a state-file failure: insecure or oversized is refused, any other failure
/// is an I/O failure (the state-file primitives report no other kind).
fn from_store_error(err: StateFileError) -> PushStoreError {
    match err {
        StateFileError::Insecure | StateFileError::TooLarge => PushStoreError::Refused,
        StateFileError::Io => PushStoreError::Io,
    }
}

/// The Web Push store file (`remote-push.json`, `0600`, owner-checked, ≤ 16 KiB). Every use
/// re-reads the file; only [`PushStore::load_or_create`] (service start) and
/// [`PushStore::reset`] (`soos-remote push reset`) ever create it.
#[derive(Clone)]
pub struct PushStore {
    path: PathBuf,
    owner_uid: u32,
}

impl std::fmt::Debug for PushStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PushStore")
    }
}

impl PushStore {
    /// Store at `path`, owned by `owner_uid`.
    #[must_use]
    pub fn new(path: PathBuf, owner_uid: u32) -> Self {
        Self { path, owner_uid }
    }

    /// The store path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Absent → `Ok(None)`. Present → strict checks (regular file, owner, no group/other
    /// bits, ≤ `MAX_PUSH_STORE_BYTES`, `O_NOFOLLOW`), then the JSON, every entry re-validated.
    ///
    /// # Errors
    /// [`PushStoreError::Refused`], [`PushStoreError::Malformed`], [`PushStoreError::Io`].
    pub fn load(&self) -> Result<Option<PushStoreFile>, PushStoreError> {
        let read = read_owned_file_with_capacity(
            &self.path,
            self.owner_uid,
            MAX_PUSH_STORE_BYTES,
            MAX_PUSH_STORE_BYTES.saturating_add(1),
        )
        .map_err(from_store_error)?;
        match read {
            None => Ok(None),
            Some((bytes, _)) => {
                let bytes = Zeroizing::new(bytes);
                parse_store(&bytes).map(Some)
            }
        }
    }

    fn lock(&self) -> Result<StoreLock, PushStoreError> {
        match try_lock_file(&self.path, self.owner_uid) {
            Ok(Some(lock)) => Ok(lock),
            Ok(None) => Err(PushStoreError::Locked),
            Err(err) => Err(from_store_error(err)),
        }
    }

    fn write(&self, file: &PushStoreFile, random: &RandomSource) -> Result<(), PushStoreError> {
        let dir = check_parent_dir(&self.path, self.owner_uid).map_err(from_store_error)?;
        let bytes = serialize_store(file)?;
        write_atomic(&self.path, &dir, &bytes, random).map_err(from_store_error)
    }

    /// Service start only: an absent file is created with a fresh key and no subscription
    /// (temp file + `fsync` + `rename` under the lock); a present file is never written.
    ///
    /// # Errors
    /// The errors of [`PushStore::load`], [`PushStoreError::Random`] (nothing created),
    /// [`PushStoreError::Locked`], [`PushStoreError::Io`].
    pub fn load_or_create(&self, random: &RandomSource) -> Result<PushStoreFile, PushStoreError> {
        if let Some(file) = self.load()? {
            return Ok(file);
        }
        let key = VapidKey::generate(random).map_err(|_| PushStoreError::Random)?;
        let _lock = self.lock()?;
        if let Some(file) = self.load()? {
            return Ok(file);
        }
        let file = PushStoreFile {
            key,
            subscriptions: Vec::new(),
            receipt_key: None,
            sequences: Vec::new(),
        };
        self.write(&file, random)?;
        Ok(file)
    }

    /// Locked read-modify-write; an absent file is [`PushStoreError::Missing`] (nothing
    /// created).
    fn update<T>(
        &self,
        random: &RandomSource,
        f: impl FnOnce(&mut PushStoreFile) -> Result<Option<T>, PushStoreError>,
        unchanged: T,
    ) -> Result<T, PushStoreError> {
        let _lock = self.lock()?;
        let mut file = self.load()?.ok_or(PushStoreError::Missing)?;
        match f(&mut file)? {
            Some(result) => {
                self.write(&file, random)?;
                Ok(result)
            }
            None => Ok(unchanged),
        }
    }

    /// Adds `sub`, or replaces the keys of its endpoint (creation time kept).
    ///
    /// # Errors
    /// [`PushStoreError::TooMany`] for a new endpoint on a full store (nothing written),
    /// [`PushStoreError::Missing`], and the load/lock/write errors.
    pub fn upsert(
        &self,
        sub: PushSubscription,
        random: &RandomSource,
    ) -> Result<UpsertResult, PushStoreError> {
        self.upsert_ref(&sub, random)
    }

    /// [`PushStore::upsert`] by reference (the store-lock retry loop may call it again with the
    /// same `sub`).
    ///
    /// # Errors
    /// The errors of [`PushStore::upsert`].
    pub fn upsert_ref(
        &self,
        sub: &PushSubscription,
        random: &RandomSource,
    ) -> Result<UpsertResult, PushStoreError> {
        self.update(
            random,
            |file| {
                if let Some(existing) = file
                    .subscriptions
                    .iter_mut()
                    .find(|s| s.endpoint == sub.endpoint)
                {
                    existing.keys = sub.keys.clone();
                    return Ok(Some(UpsertResult::Replaced));
                }
                if file.subscriptions.len() >= MAX_PUSH_SUBSCRIPTIONS {
                    return Err(PushStoreError::TooMany);
                }
                file.subscriptions.push(sub.duplicate());
                Ok(Some(UpsertResult::Added))
            },
            UpsertResult::Replaced,
        )
    }

    /// One locked update (S-8c): removes `old` when present and different from
    /// `sub.endpoint`, then upserts `sub`; the capacity is counted after the removal and
    /// [`PushStoreError::TooMany`] writes nothing.
    ///
    /// # Errors
    /// [`PushStoreError::TooMany`] for a new endpoint on a full store (nothing written),
    /// [`PushStoreError::Missing`], and the load/lock/write errors.
    pub fn replace_or_upsert(
        &self,
        sub: &PushSubscription,
        old: Option<&PushEndpoint>,
        random: &RandomSource,
    ) -> Result<RenewResult, PushStoreError> {
        let old = old.filter(|old| **old != sub.endpoint);
        self.update(
            random,
            |file| {
                let removed = old.is_some_and(|old| {
                    let before = file.subscriptions.len();
                    file.subscriptions.retain(|s| s.endpoint != *old);
                    file.subscriptions.len() != before
                });
                if let Some(existing) = file
                    .subscriptions
                    .iter_mut()
                    .find(|s| s.endpoint == sub.endpoint)
                {
                    existing.keys = sub.keys.clone();
                    return Ok(Some(if removed {
                        RenewResult::RenewedExisting
                    } else {
                        RenewResult::Replaced
                    }));
                }
                if file.subscriptions.len() >= MAX_PUSH_SUBSCRIPTIONS {
                    return Err(PushStoreError::TooMany);
                }
                file.subscriptions.push(sub.duplicate());
                Ok(Some(if removed {
                    RenewResult::Renewed
                } else {
                    RenewResult::Added
                }))
            },
            RenewResult::Replaced,
        )
    }

    /// Removes `endpoint`; `Ok(false)` when absent (nothing written).
    ///
    /// # Errors
    /// [`PushStoreError::Missing`] and the load/lock/write errors.
    pub fn remove_endpoint(
        &self,
        endpoint: &PushEndpoint,
        random: &RandomSource,
    ) -> Result<bool, PushStoreError> {
        self.update(
            random,
            |file| {
                let before = file.subscriptions.len();
                file.subscriptions.retain(|s| s.endpoint != *endpoint);
                Ok((file.subscriptions.len() != before).then_some(true))
            },
            false,
        )
    }

    /// CLI: removes subscription `index` (1-based); `Ok(false)` when out of range.
    ///
    /// # Errors
    /// [`PushStoreError::Missing`] and the load/lock/write errors.
    pub fn remove_index(
        &self,
        index: usize,
        random: &RandomSource,
    ) -> Result<bool, PushStoreError> {
        self.update(
            random,
            |file| {
                let Some(position) = index.checked_sub(1) else {
                    return Ok(None);
                };
                if position >= file.subscriptions.len() {
                    return Ok(None);
                }
                file.subscriptions.remove(position);
                Ok(Some(true))
            },
            false,
        )
    }

    /// Draws the next sequence number of `endpoint` and its receipt tag in one locked update
    /// (GitHub #568): the number is written to the store before the message is built, so no
    /// number is ever sent twice, even across a restart. A store without a receipt key gets
    /// one in the same write. `Ok(None)` when `endpoint` is no longer stored (nothing
    /// written).
    ///
    /// # Errors
    /// [`PushStoreError::Exhausted`] at [`MAX_PUSH_SEQUENCE`], [`PushStoreError::Random`] when
    /// the receipt key cannot be drawn (nothing written), [`PushStoreError::Missing`], and the
    /// load/lock/write errors.
    pub fn next_stamp(
        &self,
        endpoint: &PushEndpoint,
        now_unix_ms: u64,
        random: &RandomSource,
    ) -> Result<Option<PushStamp>, PushStoreError> {
        self.update(
            random,
            |file| {
                if !file.subscriptions.iter().any(|s| s.endpoint == *endpoint) {
                    return Ok(None);
                }
                let seq = next_sequence(file.sequence(endpoint), now_unix_ms)
                    .ok_or(PushStoreError::Exhausted)?;
                let key = match file.receipt_key.clone() {
                    Some(key) => key,
                    None => ReceiptKey::generate(random).ok_or(PushStoreError::Random)?,
                };
                let receipt = receipt_tag(&key, endpoint, seq);
                file.receipt_key = Some(key);
                file.sequences.retain(|(e, _)| e != endpoint);
                file.sequences.push((endpoint.clone(), seq));
                Ok(Some(Some(PushStamp { seq, receipt })))
            },
            None,
        )
    }

    /// The path must be absent or a regular file owned by the uid (never followed).
    fn check_resettable(&self) -> Result<(), PushStoreError> {
        match fs::symlink_metadata(&self.path) {
            Ok(meta) if meta.file_type().is_file() && meta.uid() == self.owner_uid => Ok(()),
            Ok(_) => Err(PushStoreError::Refused),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(_) => Err(PushStoreError::Io),
        }
    }

    /// CLI `push reset`: replaces the file (any mode, any content, as long as it is a regular
    /// file of the uid) with a fresh key and no subscription.
    ///
    /// # Errors
    /// [`PushStoreError::Refused`] (symlink, foreign owner, not a file),
    /// [`PushStoreError::Random`] (old file untouched), lock and write errors.
    pub fn reset(&self, random: &RandomSource) -> Result<PushStoreFile, PushStoreError> {
        self.check_resettable()?;
        let key = VapidKey::generate(random).map_err(|_| PushStoreError::Random)?;
        let _lock = self.lock()?;
        self.check_resettable()?;
        let file = PushStoreFile {
            key,
            subscriptions: Vec::new(),
            receipt_key: None,
            sequences: Vec::new(),
        };
        self.write(&file, random)?;
        Ok(file)
    }
}

/// path or a key).
#[must_use]
pub fn subscription_line(index: usize, sub: &PushSubscription) -> String {
    format!(
        "{index}  {}  created {}",
        sub.endpoint.host(),
        sub.created_unix_s
    )
}

// ---------------------------------------------------------------------------------------
// Scheduler (spec §5.2)
// ---------------------------------------------------------------------------------------

/// Accumulated live attempts since the last send (enums, counts and times only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PushSummary {
    /// Wrong passwords (saturating).
    pub wrong_password: u32,
    /// Attempts while locked out (saturating).
    pub locked_out: u32,
    /// Source class of the newest attempt.
    pub newest_source: SourceClass,
    /// Account class of the newest attempt.
    pub newest_account: AccountClass,
    /// Kind of the newest attempt.
    pub newest_kind: AttemptKind,
    /// Journal time (ms) of the oldest attempt.
    pub first_unix_ms: u64,
    /// Journal time (ms) of the newest attempt.
    pub last_unix_ms: u64,
}

impl PushSummary {
    fn of(attempt: Attempt) -> Self {
        let ms = attempt.at_us / 1000;
        let (wrong_password, locked_out) = match attempt.kind {
            AttemptKind::WrongPassword => (1, 0),
            AttemptKind::LockedOut => (0, 1),
        };
        Self {
            wrong_password,
            locked_out,
            newest_source: attempt.class,
            newest_account: attempt.account,
            newest_kind: attempt.kind,
            first_unix_ms: ms,
            last_unix_ms: ms,
        }
    }

    /// Pure fold of an undelivered (older) summary into a newer one: counts add
    /// (saturating), the time span widens, `newest_*` come from the operand with the greater
    /// `last_unix_ms` (ties: `newer`).
    #[must_use]
    pub fn merge(older: &PushSummary, newer: &PushSummary) -> PushSummary {
        let newest = if older.last_unix_ms > newer.last_unix_ms {
            older
        } else {
            newer
        };
        PushSummary {
            wrong_password: older.wrong_password.saturating_add(newer.wrong_password),
            locked_out: older.locked_out.saturating_add(newer.locked_out),
            newest_source: newest.newest_source,
            newest_account: newest.newest_account,
            newest_kind: newest.newest_kind,
            first_unix_ms: older.first_unix_ms.min(newer.first_unix_ms),
            last_unix_ms: older.last_unix_ms.max(newer.last_unix_ms),
        }
    }
}

/// The pending summary and its scheduling facts.
#[derive(Debug, Clone, Copy)]
struct Pending {
    summary: PushSummary,
    first_noted_ms: u64,
    newest_at_us: u64,
}

/// Pure coalescing scheduler: the first live attempt after a quiet period is sent
/// `PUSH_COALESCE_MS` later, then at most one summary per `PUSH_MIN_INTERVAL_MS` and
/// `PUSH_MAX_PER_HOUR` per rolling hour (monotonic milliseconds).
#[derive(Debug, Default)]
pub struct PushScheduler {
    pending: Option<Pending>,
    last_sent_ms: Option<u64>,
    sent: VecDeque<u64>,
    /// The pending back-online notice (ADR 2026-10-13), sharing the spacing and hourly budget.
    offline: Option<PendingNotice>,
}

/// The pending back-online notice and when it was first noted.
#[derive(Debug, Clone, Copy)]
struct PendingNotice {
    notice: OfflineNotice,
    first_noted_ms: u64,
}

/// A message due at the time of [`PushScheduler::take_due`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DueMessage {
    /// A failed-password alert summary.
    Alert(PushSummary),
    /// A back-online notice (ADR 2026-10-13).
    BackOnline(OfflineNotice),
}

impl PushScheduler {
    /// An idle scheduler.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds one live attempt noted at monotonic `now_ms`.
    pub fn note(&mut self, attempt: Attempt, now_ms: u64) {
        match self.pending.as_mut() {
            None => {
                self.pending = Some(Pending {
                    summary: PushSummary::of(attempt),
                    first_noted_ms: now_ms,
                    newest_at_us: attempt.at_us,
                });
            }
            Some(pending) => {
                let s = &mut pending.summary;
                match attempt.kind {
                    AttemptKind::WrongPassword => {
                        s.wrong_password = s.wrong_password.saturating_add(1);
                    }
                    AttemptKind::LockedOut => s.locked_out = s.locked_out.saturating_add(1),
                }
                let ms = attempt.at_us / 1000;
                s.first_unix_ms = s.first_unix_ms.min(ms);
                s.last_unix_ms = s.last_unix_ms.max(ms);
                if attempt.at_us >= pending.newest_at_us {
                    pending.newest_at_us = attempt.at_us;
                    s.newest_source = attempt.class;
                    s.newest_account = attempt.account;
                    s.newest_kind = attempt.kind;
                }
            }
        }
    }

    /// The earliest send time of a message first noted at `first_noted_ms` under the shared
    /// coalescing delay, spacing and hourly cap.
    fn budget_due(&self, first_noted_ms: u64) -> u64 {
        let mut due = first_noted_ms.saturating_add(PUSH_COALESCE_MS);
        if let Some(last) = self.last_sent_ms {
            due = due.max(last.saturating_add(PUSH_MIN_INTERVAL_MS));
        }
        if self.sent.len() >= usize::try_from(PUSH_MAX_PER_HOUR).unwrap_or(usize::MAX) {
            if let Some(oldest) = self.sent.front() {
                due = due.max(oldest.saturating_add(HOUR_MS));
            }
        }
        due
    }

    /// When the pending summary may be sent; `None` without a pending summary.
    #[must_use]
    pub fn due_at(&self) -> Option<u64> {
        let pending = self.pending.as_ref()?;
        Some(self.budget_due(pending.first_noted_ms))
    }

    /// Records one send at `now_ms` in the shared budget.
    fn record_send(&mut self, now_ms: u64) {
        while self
            .sent
            .front()
            .is_some_and(|t| t.saturating_add(HOUR_MS) <= now_ms)
        {
            self.sent.pop_front();
        }
        let cap = usize::try_from(PUSH_MAX_PER_HOUR).unwrap_or(usize::MAX);
        while self.sent.len() >= cap {
            self.sent.pop_front();
        }
        self.sent.push_back(now_ms);
        self.last_sent_ms = Some(now_ms);
    }

    /// The pending summary when it is due at `now_ms` (the send is recorded).
    pub fn take(&mut self, now_ms: u64) -> Option<PushSummary> {
        let due = self.due_at()?;
        if due > now_ms {
            return None;
        }
        let pending = self.pending.take()?;
        self.record_send(now_ms);
        Some(pending.summary)
    }

    /// Notes a back-online notice at monotonic `now_ms` (merged into a pending one, whose
    /// first-noted time is kept).
    pub fn note_offline(&mut self, notice: OfflineNotice, now_ms: u64) {
        self.offline = Some(match self.offline {
            Some(held) => PendingNotice {
                notice: OfflineNotice::merge(&held.notice, &notice),
                first_noted_ms: held.first_noted_ms,
            },
            None => PendingNotice {
                notice,
                first_noted_ms: now_ms,
            },
        });
    }

    /// When the pending back-online notice may be sent; `None` without one.
    #[must_use]
    pub fn offline_due_at(&self) -> Option<u64> {
        let held = self.offline.as_ref()?;
        Some(self.budget_due(held.first_noted_ms))
    }

    /// The next message due at `now_ms`, the send recorded in the shared budget. When both
    /// are due, the one first noted earlier goes first (the alert summary wins ties).
    pub fn take_due(&mut self, now_ms: u64) -> Option<DueMessage> {
        let alert = self
            .pending
            .as_ref()
            .filter(|_| self.due_at().is_some_and(|due| due <= now_ms))
            .map(|p| p.first_noted_ms);
        let notice = self
            .offline
            .as_ref()
            .filter(|_| self.offline_due_at().is_some_and(|due| due <= now_ms))
            .map(|p| p.first_noted_ms);
        let alert_first = match (alert, notice) {
            (Some(a), Some(n)) => a <= n,
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (None, None) => return None,
        };
        if alert_first {
            self.take(now_ms).map(DueMessage::Alert)
        } else {
            let held = self.offline.take()?;
            self.record_send(now_ms);
            Some(DueMessage::BackOnline(held.notice))
        }
    }
}

// ---------------------------------------------------------------------------------------
// Payload (spec §5.4)
// ---------------------------------------------------------------------------------------

/// What a push notification shows on the phone's lock screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PushPreviews {
    /// Source class, account class, kind and counts.
    #[default]
    Detailed,
    /// A fixed generic text (counts kept in the hidden payload member).
    Generic,
}

#[derive(Serialize)]
struct Payload<'a> {
    web_push: u32,
    /// Always `true` (GitHub #568): a browser that implements Declarative Web Push hands the
    /// message to the worker (`event.notification`), which checks its freshness; the
    /// declarative notification stays the fallback when the worker does not run.
    mutable: bool,
    notification: NotificationText<'a>,
    soos: PayloadSoos,
}

#[derive(Serialize)]
struct NotificationText<'a> {
    title: &'a str,
    body: &'a str,
    navigate: String,
    lang: &'a str,
    tag: &'a str,
    /// The event time (Unix ms) of an alert summary or a back-online notice, for browsers that
    /// display it; absent for the kinds without an event time (activity, test). Never the time
    /// the worker checks: WebKit's declarative parser drops it, so `event.notification.timestamp`
    /// is the display time there.
    #[serde(skip_serializing_if = "Option::is_none")]
    timestamp: Option<u64>,
    /// The same event time as `{"t": ms}`, the only time the worker checks (GitHub #568):
    /// `notification.data` survives every declarative parser, WebKit's included. A stamped
    /// message adds its sequence number `s` and receipt tag `r` (GitHub #568 follow-ups).
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<NotificationData>,
}

/// `notification.data`: the event time of a timed kind, then the sequence number and the
/// receipt tag of a stamped message; `None` when it would be empty.
#[derive(Serialize)]
struct NotificationData {
    #[serde(skip_serializing_if = "Option::is_none")]
    t: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    s: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    r: Option<String>,
}

impl NotificationData {
    fn of(event_unix_ms: Option<u64>, stamp: Option<&PushStamp>) -> Option<Self> {
        if event_unix_ms.is_none() && stamp.is_none() {
            return None;
        }
        Some(Self {
            t: event_unix_ms,
            s: stamp.map(|stamp| stamp.seq),
            r: stamp.map(|stamp| stamp.receipt.clone()),
        })
    }
}

#[derive(Serialize)]
struct PayloadSoos {
    v: u32,
    kind: &'static str,
    wrong_password: u32,
    locked_out: u32,
    source: Option<SourceClass>,
    account: Option<AccountClass>,
    last_unix_ms: Option<u64>,
}

fn source_label(source: SourceClass) -> &'static str {
    match source {
        SourceClass::LockScreen => "lock screen",
        SourceClass::Sudo => "sudo",
        SourceClass::Login => "login",
        SourceClass::Other => "other",
    }
}

fn account_label(account: AccountClass) -> &'static str {
    match account {
        AccountClass::Owner => "your account",
        AccountClass::Root => "root",
        AccountClass::Other => "another account",
    }
}

fn counted(n: u32, singular: &str, plural: &str) -> String {
    if n == 1 {
        format!("{n} {singular}")
    } else {
        format!("{n} {plural}")
    }
}

/// The UTC minute of a Unix time in milliseconds, `YYYY-MM-DD HH:MM UTC` (proleptic
/// Gregorian calendar; total for every `u64`, the year is then longer than four digits). The
/// suffix of the visible text of every alert summary and back-online notice (GitHub #568), so
/// that a notification delivered again later is recognisable on every display path. UTC because
/// the companion carries no time-zone database.
#[must_use]
pub fn utc_minute_label(unix_ms: u64) -> String {
    const DAY_MS: u64 = 86_400_000;
    let days = unix_ms / DAY_MS;
    let in_day = unix_ms % DAY_MS;
    let hour = in_day / 3_600_000;
    let minute = (in_day % 3_600_000) / 60_000;
    // Civil date from days since 1970-01-01 (H. Hinnant's algorithm, unsigned form: the input
    // is never before the epoch). Below the era every value is under 146 097 * 5, so the
    // saturating forms never saturate; they only keep the arithmetic lint-clean.
    let z = days.saturating_add(719_468);
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = doe
        .saturating_sub(doe / 1460)
        .saturating_add(doe / 36_524)
        .saturating_sub(doe / 146_096)
        / 365;
    let doy = doe.saturating_sub(
        yoe.saturating_mul(365)
            .saturating_add(yoe / 4)
            .saturating_sub(yoe / 100),
    );
    let mp = doy.saturating_mul(5).saturating_add(2) / 153;
    let day = doy
        .saturating_sub(mp.saturating_mul(153).saturating_add(2) / 5)
        .saturating_add(1);
    let month = if mp < 10 {
        mp.saturating_add(3)
    } else {
        mp.saturating_sub(9)
    };
    let year = era
        .saturating_mul(400)
        .saturating_add(yoe)
        .saturating_add(u64::from(month <= 2));
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

/// `body` followed by the UTC minute of `event_unix_ms` (GitHub #568).
fn with_event_time(body: &str, event_unix_ms: u64) -> String {
    format!("{body} \u{b7} {}", utc_minute_label(event_unix_ms))
}

fn render<T: Serialize>(payload: &T) -> Result<Vec<u8>, WebPushError> {
    let bytes = serde_json::to_vec(payload).map_err(|_| WebPushError::Encode)?;
    if bytes.len() > MAX_PUSH_PLAINTEXT_BYTES {
        return Err(WebPushError::PlaintextTooLarge);
    }
    Ok(bytes)
}

/// The Declarative Web Push JSON of an alert summary (≤ `MAX_PUSH_PLAINTEXT_BYTES`), built
/// only from enums and counts.
///
/// # Errors
/// [`WebPushError::Encode`], [`WebPushError::PlaintextTooLarge`].
pub fn alert_payload(
    summary: &PushSummary,
    previews: PushPreviews,
    rp_id: &str,
) -> Result<Vec<u8>, WebPushError> {
    render_alert(summary, previews, rp_id, None)
}

/// [`alert_payload`] stamped with the message's sequence number and receipt tag
/// (`notification.data.s` and `.r`, GitHub #568): the form the companion sends.
///
/// # Errors
/// [`WebPushError::Encode`], [`WebPushError::PlaintextTooLarge`].
pub fn alert_payload_stamped(
    summary: &PushSummary,
    previews: PushPreviews,
    rp_id: &str,
    stamp: &PushStamp,
) -> Result<Vec<u8>, WebPushError> {
    render_alert(summary, previews, rp_id, Some(stamp))
}

fn render_alert(
    summary: &PushSummary,
    previews: PushPreviews,
    rp_id: &str,
    stamp: Option<&PushStamp>,
) -> Result<Vec<u8>, WebPushError> {
    let (title, body, source, account) = match previews {
        PushPreviews::Generic => (
            "Security alert on your PC",
            "Open soos for details".to_string(),
            None,
            None,
        ),
        PushPreviews::Detailed => {
            let place = format!(
                "{}, {}",
                source_label(summary.newest_source),
                account_label(summary.newest_account)
            );
            let locked = counted(
                summary.locked_out,
                "attempt while locked out",
                "attempts while locked out",
            );
            let body = if summary.wrong_password == 0 && summary.locked_out > 0 {
                format!("{locked} \u{2014} {place}")
            } else {
                let wrong = counted(summary.wrong_password, "wrong password", "wrong passwords");
                if summary.locked_out > 0 {
                    format!("{wrong} \u{2014} {place} and {locked}")
                } else {
                    format!("{wrong} \u{2014} {place}")
                }
            };
            (
                "Failed password on your PC",
                body,
                Some(summary.newest_source),
                Some(summary.newest_account),
            )
        }
    };
    let body = with_event_time(&body, summary.last_unix_ms);
    render(&Payload {
        web_push: DECLARATIVE_WEB_PUSH,
        mutable: true,
        notification: NotificationText {
            title,
            body: &body,
            navigate: format!("https://{rp_id}/"),
            lang: "en",
            tag: TAG_ALERTS,
            timestamp: Some(summary.last_unix_ms),
            data: NotificationData::of(Some(summary.last_unix_ms), stamp),
        },
        soos: PayloadSoos {
            v: PAYLOAD_VERSION,
            kind: "alerts",
            wrong_password: summary.wrong_password,
            locked_out: summary.locked_out,
            source,
            account,
            last_unix_ms: Some(summary.last_unix_ms),
        },
    })
}

/// The test notification payload.
///
/// # Errors
/// [`WebPushError::Encode`], [`WebPushError::PlaintextTooLarge`].
pub fn test_payload(rp_id: &str) -> Result<Vec<u8>, WebPushError> {
    render_test(rp_id, None)
}

/// [`test_payload`] stamped with the message's sequence number and receipt tag (GitHub #568).
///
/// # Errors
/// [`WebPushError::Encode`], [`WebPushError::PlaintextTooLarge`].
pub fn test_payload_stamped(rp_id: &str, stamp: &PushStamp) -> Result<Vec<u8>, WebPushError> {
    render_test(rp_id, Some(stamp))
}

fn render_test(rp_id: &str, stamp: Option<&PushStamp>) -> Result<Vec<u8>, WebPushError> {
    render(&Payload {
        web_push: DECLARATIVE_WEB_PUSH,
        mutable: true,
        notification: NotificationText {
            title: "soos test notification",
            body: "Notifications from your PC work",
            navigate: format!("https://{rp_id}/"),
            lang: "en",
            tag: TAG_TEST,
            timestamp: None,
            data: NotificationData::of(None, stamp),
        },
        soos: PayloadSoos {
            v: PAYLOAD_VERSION,
            kind: "test",
            wrong_password: 0,
            locked_out: 0,
            source: None,
            account: None,
            last_unix_ms: None,
        },
    })
}

#[derive(Serialize)]
struct OfflinePayload<'a> {
    web_push: u32,
    mutable: bool,
    notification: NotificationText<'a>,
    soos: PayloadOffline,
}

#[derive(Serialize)]
struct PayloadOffline {
    v: u32,
    kind: &'static str,
    reason: Option<OfflineReason>,
    intervals: u32,
    first_start_unix_ms: u64,
    last_end_unix_ms: u64,
}

fn offline_reason_label(reason: OfflineReason) -> &'static str {
    match reason {
        OfflineReason::NetworkLost => "network lost",
        OfflineReason::WifiDisabled => "Wi-Fi turned off",
        OfflineReason::Sleep => "sleep",
        OfflineReason::ShutdownOrCrash => "shutdown or crash",
    }
}

/// The Declarative Web Push JSON of a back-online notice (≤ `MAX_PUSH_PLAINTEXT_BYTES`), built
/// only from the notice's enums and times through a fixed vocabulary (ADR 2026-10-13).
///
/// # Errors
/// [`WebPushError::Encode`], [`WebPushError::PlaintextTooLarge`].
pub fn back_online_payload(
    notice: &OfflineNotice,
    previews: PushPreviews,
    rp_id: &str,
) -> Result<Vec<u8>, WebPushError> {
    render_back_online(notice, previews, rp_id, None)
}

/// [`back_online_payload`] stamped with the message's sequence number and receipt tag
/// (GitHub #568).
///
/// # Errors
/// [`WebPushError::Encode`], [`WebPushError::PlaintextTooLarge`].
pub fn back_online_payload_stamped(
    notice: &OfflineNotice,
    previews: PushPreviews,
    rp_id: &str,
    stamp: &PushStamp,
) -> Result<Vec<u8>, WebPushError> {
    render_back_online(notice, previews, rp_id, Some(stamp))
}

fn render_back_online(
    notice: &OfflineNotice,
    previews: PushPreviews,
    rp_id: &str,
    stamp: Option<&PushStamp>,
) -> Result<Vec<u8>, WebPushError> {
    let (title, body, reason) = match previews {
        PushPreviews::Generic => (
            "Update from your PC",
            "Open soos for details".to_string(),
            None,
        ),
        PushPreviews::Detailed => {
            let duration = duration_label(notice.last_duration_ms);
            let label = offline_reason_label(notice.reason);
            let body = if notice.intervals <= 1 {
                format!("Offline for {duration} ({label})")
            } else {
                format!(
                    "Offline {} times, latest for {duration} ({label})",
                    notice.intervals
                )
            };
            ("Your PC is back online", body, Some(notice.reason))
        }
    };
    let body = with_event_time(&body, notice.last_end_unix_ms);
    render(&OfflinePayload {
        web_push: DECLARATIVE_WEB_PUSH,
        mutable: true,
        notification: NotificationText {
            title,
            body: &body,
            navigate: format!("https://{rp_id}/"),
            lang: "en",
            tag: TAG_ONLINE,
            timestamp: Some(notice.last_end_unix_ms),
            data: NotificationData::of(Some(notice.last_end_unix_ms), stamp),
        },
        soos: PayloadOffline {
            v: PAYLOAD_VERSION,
            kind: "back_online",
            reason,
            intervals: notice.intervals,
            first_start_unix_ms: notice.first_start_unix_ms,
            last_end_unix_ms: notice.last_end_unix_ms,
        },
    })
}

// ---------------------------------------------------------------------------------------
// Activity notice (GitHub #478; ADR 2026-11-20 "Passkey-Set Notices, Funnel Unlock Notices
// and Attributed Audit Lines in `soos-remote`")
// ---------------------------------------------------------------------------------------

/// What happened on the companion since the last activity notice: counts only, never a
/// fingerprint, a time or an identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ActivityNotice {
    /// Passkeys added to the store (any means, a direct file edit included).
    pub passkeys_added: u32,
    /// Passkeys removed from the store.
    pub passkeys_removed: u32,
    /// Accepted remote unlocks over Tailscale Funnel.
    pub funnel_unlocks: u32,
    /// Accepted find-my-PC rings over Tailscale Funnel (GitHub #678).
    pub funnel_rings: u32,
}

impl ActivityNotice {
    /// Pure fold of two pending notices (saturating counts).
    #[must_use]
    pub fn merge(older: &Self, newer: &Self) -> Self {
        Self {
            passkeys_added: older.passkeys_added.saturating_add(newer.passkeys_added),
            passkeys_removed: older
                .passkeys_removed
                .saturating_add(newer.passkeys_removed),
            funnel_unlocks: older.funnel_unlocks.saturating_add(newer.funnel_unlocks),
            funnel_rings: older.funnel_rings.saturating_add(newer.funnel_rings),
        }
    }

    /// Whether nothing is counted.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.passkeys_added == 0
            && self.passkeys_removed == 0
            && self.funnel_unlocks == 0
            && self.funnel_rings == 0
    }
}

/// Intruder alarm counts carried by the activity notice (GitHub #743, spec §1b.8); kept apart
/// from [`ActivityNotice`] so its exhaustive literals stay unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AlarmNotice {
    /// Alarms that rang.
    pub alarms: u32,
    /// Alarms that fired but could not ring.
    pub silent: u32,
}

impl AlarmNotice {
    /// Pure fold of two pending alarm notices (saturating counts).
    #[must_use]
    pub fn merge(older: &Self, newer: &Self) -> Self {
        Self {
            alarms: older.alarms.saturating_add(newer.alarms),
            silent: older.silent.saturating_add(newer.silent),
        }
    }

    /// Whether nothing is counted.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.alarms == 0 && self.silent == 0
    }
}

#[derive(Serialize)]
struct ActivityPayload<'a> {
    web_push: u32,
    mutable: bool,
    notification: NotificationText<'a>,
    soos: PayloadActivity<'a>,
}

#[derive(Serialize)]
struct PayloadActivity<'a> {
    v: u32,
    kind: &'static str,
    passkeys_added: u32,
    passkeys_removed: u32,
    funnel_unlocks: u32,
    funnel_rings: u32,
    /// Present iff the alarm notice is not empty (GitHub #743), so a notice without an alarm
    /// keeps the exact bytes of before.
    #[serde(skip_serializing_if = "Option::is_none")]
    intruder_alarms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    intruder_alarms_silent: Option<u32>,
    /// Present iff the notice has a tap unlock part (GitHub #684), so a notice without one
    /// keeps the exact bytes of before.
    #[serde(skip_serializing_if = "Option::is_none")]
    tap_unlocks: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tap_last_unix_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tap_phone: Option<&'a str>,
}

/// The proximity tap unlock part of an activity payload (GitHub #684), built by
/// `crate::tap_notice`: the sentence of the detailed preview and the three `soos` fields.
pub(crate) struct ActivityTapPart {
    /// The sentence, placed after the intruder alarm sentences; `None` leaves it out (the
    /// fields stay), for a notice that would not fit the plaintext bound with it.
    pub(crate) sentence: Option<String>,
    /// `soos.tap_unlocks`.
    pub(crate) unlocks: u32,
    /// `soos.tap_last_unix_ms`.
    pub(crate) last_unix_ms: u64,
    /// `soos.tap_phone`: eight lowercase hex digits.
    pub(crate) phone: String,
}

/// The fixed-vocabulary sentences of the intruder alarm counts (GitHub #743, spec §1b.8): rang,
/// then could not ring.
fn alarm_sentences(alarm: &AlarmNotice) -> Vec<String> {
    let mut parts = Vec::with_capacity(2);
    match alarm.alarms {
        0 => {}
        1 => parts.push(
            "Intruder alarm: the PC rang after wrong passwords on its lock screen".to_string(),
        ),
        n => parts.push(format!(
            "{n} intruder alarms on the PC after wrong passwords on its lock screen"
        )),
    }
    match alarm.silent {
        0 => {}
        1 => parts.push("Intruder alarm triggered, but the PC could not ring".to_string()),
        n => parts.push(format!(
            "{n} intruder alarms triggered, but the PC could not ring"
        )),
    }
    parts
}

/// The fixed-vocabulary sentences of a notice: unlocks, rings, passkeys added, passkeys removed.
fn activity_sentences(notice: &ActivityNotice) -> Vec<String> {
    let mut parts = Vec::with_capacity(4);
    match notice.funnel_unlocks {
        0 => {}
        1 => parts.push("PC unlocked over the Internet".to_string()),
        n => parts.push(format!("{n} remote unlocks over the Internet")),
    }
    match notice.funnel_rings {
        0 => {}
        1 => parts.push("PC rung over the Internet".to_string()),
        n => parts.push(format!("{n} remote rings over the Internet")),
    }
    match notice.passkeys_added {
        0 => {}
        1 => parts.push("A passkey was added".to_string()),
        n => parts.push(format!("{n} passkeys were added")),
    }
    match notice.passkeys_removed {
        0 => {}
        1 => parts.push("A passkey was removed".to_string()),
        n => parts.push(format!("{n} passkeys were removed")),
    }
    parts
}

/// The Declarative Web Push JSON of an activity notice (≤ `MAX_PUSH_PLAINTEXT_BYTES`), built
/// only from the notice's counts through a fixed vocabulary.
///
/// # Errors
/// [`WebPushError::Encode`], [`WebPushError::PlaintextTooLarge`].
pub fn activity_payload(
    notice: &ActivityNotice,
    previews: PushPreviews,
    rp_id: &str,
) -> Result<Vec<u8>, WebPushError> {
    activity_payload_with(notice, &AlarmNotice::default(), previews, rp_id)
}

/// [`activity_payload`] with the intruder alarm counts (GitHub #743, spec §1b.8): the alarm
/// sentences come first; `intruder_alarms` and `intruder_alarms_silent` are added to the
/// `soos` object; generic previews never name the alarm.
///
/// # Errors
/// [`WebPushError::Encode`], [`WebPushError::PlaintextTooLarge`].
pub fn activity_payload_with(
    notice: &ActivityNotice,
    alarm: &AlarmNotice,
    previews: PushPreviews,
    rp_id: &str,
) -> Result<Vec<u8>, WebPushError> {
    render_activity(notice, alarm, None, previews, rp_id, None)
}

/// [`activity_payload_with`] stamped with the message's sequence number and receipt tag
/// (GitHub #568).
///
/// # Errors
/// [`WebPushError::Encode`], [`WebPushError::PlaintextTooLarge`].
pub fn activity_payload_stamped(
    notice: &ActivityNotice,
    alarm: &AlarmNotice,
    previews: PushPreviews,
    rp_id: &str,
    stamp: &PushStamp,
) -> Result<Vec<u8>, WebPushError> {
    render_activity(notice, alarm, None, previews, rp_id, Some(stamp))
}

/// The one renderer of the activity payload. `tap` (GitHub #684, `crate::tap_notice`) adds its
/// sentence after the alarm sentences and its three fields to the `soos` object; `None` keeps
/// the exact bytes of an activity notice without a tap unlock.
pub(crate) fn render_activity(
    notice: &ActivityNotice,
    alarm: &AlarmNotice,
    tap: Option<&ActivityTapPart>,
    previews: PushPreviews,
    rp_id: &str,
    stamp: Option<&PushStamp>,
) -> Result<Vec<u8>, WebPushError> {
    let (title, body) = match previews {
        PushPreviews::Generic => ("Update from your PC", "Open soos for details".to_string()),
        PushPreviews::Detailed => {
            let mut parts = alarm_sentences(alarm);
            parts.extend(tap.and_then(|tap| tap.sentence.clone()));
            parts.extend(activity_sentences(notice));
            ("Activity on your PC", parts.join("; "))
        }
    };
    let with_alarm = !alarm.is_empty();
    render(&ActivityPayload {
        web_push: DECLARATIVE_WEB_PUSH,
        mutable: true,
        notification: NotificationText {
            title,
            body: &body,
            navigate: format!("https://{rp_id}/"),
            lang: "en",
            tag: TAG_ACTIVITY,
            timestamp: None,
            data: NotificationData::of(None, stamp),
        },
        soos: PayloadActivity {
            v: PAYLOAD_VERSION,
            kind: "activity",
            passkeys_added: notice.passkeys_added,
            passkeys_removed: notice.passkeys_removed,
            funnel_unlocks: notice.funnel_unlocks,
            funnel_rings: notice.funnel_rings,
            intruder_alarms: with_alarm.then_some(alarm.alarms),
            intruder_alarms_silent: with_alarm.then_some(alarm.silent),
            tap_unlocks: tap.map(|tap| tap.unlocks),
            tap_last_unix_ms: tap.map(|tap| tap.last_unix_ms),
            tap_phone: tap.map(|tap| tap.phone.as_str()),
        },
    })
}

// ---------------------------------------------------------------------------------------
// Transport (spec §5.5)
// ---------------------------------------------------------------------------------------

/// Transport failure. Fixed texts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TransportError {
    /// The sender is not reachable (socket missing, not ours, connect failed, peer uid).
    #[error("push sender unavailable")]
    Unavailable,
    /// The exchange exceeded its bound.
    #[error("push sender timed out")]
    Timeout,
    /// The reply is malformed.
    #[error("push sender reply refused")]
    Protocol,
}

/// One delivery through the sender.
pub trait PushTransport: Send + Sync + 'static {
    /// Hands `request` to the sender and returns its reply.
    fn deliver(
        &self,
        request: DeliveryRequest,
    ) -> BoxFuture<'_, Result<DeliveryReply, TransportError>>;
}

/// One sender socket `soos-remote` may use and the peer uid it requires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushSocketCandidate {
    /// The socket path.
    pub path: PathBuf,
    /// The `SO_PEERCRED` uid of the listener.
    pub peer_uid: u32,
}

/// The socket `soos-remote` tries (ADR 2026-10-23 "Push Sender as a Sandboxed System
/// Service", amended by ADR 2026-12-11 "Retirement of the Legacy Push Sender User Unit").
/// `configured` is `config.push.socket_path`; `derived_default` is
/// `$XDG_RUNTIME_DIR/soos-push/push.sock` when it can be computed. When they are equal (no
/// explicit `push_socket_path`) the only candidate is the system socket
/// `/run/soos-push/<owner>/push.sock`, whose listener is PID 1 (peer uid 0, socket
/// activation): the runtime socket of the retired user unit is never tried (GitHub #752). An
/// explicit path is the only candidate (peer uid = owner).
#[must_use]
pub fn push_socket_candidates(
    configured: &Path,
    derived_default: Option<&Path>,
    owner_uid: u32,
) -> Vec<PushSocketCandidate> {
    if derived_default == Some(configured) {
        vec![PushSocketCandidate {
            path: system_push_socket_path(owner_uid),
            peer_uid: SYSTEM_SENDER_PEER_UID,
        }]
    } else {
        vec![PushSocketCandidate {
            path: configured.to_path_buf(),
            peer_uid: owner_uid,
        }]
    }
}

/// `SO_PEERCRED` uid of a socket-activated system sender: systemd (PID 1, root) called
/// `listen()` on it.
const SYSTEM_SENDER_PEER_UID: u32 = 0;

// ---------------------------------------------------------------------------------------
// View (spec §5.7)
// ---------------------------------------------------------------------------------------

/// `state` of `GET /api/push`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PushState {
    /// `push_notifications` is off.
    Disabled,
    /// Working.
    Active,
    /// The store cannot be used.
    Unavailable,
}

/// `reason` of an unavailable push view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PushUnavailableReason {
    /// The store is invalid or insecure (never overwritten).
    StoreFailed,
    /// The key could not be drawn.
    RngFailed,
    /// The store was deleted while running (never recreated by the service).
    StoreMissing,
}

/// The outcome of the last delivery attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LastDelivery {
    /// Accepted by the push service.
    Delivered,
    /// The subscription no longer exists (removed).
    Gone,
    /// Refused by the push service or the sender (kept, not retried).
    Rejected,
    /// Not sent or retries exhausted.
    Failed,
}

/// Reachability of `soos-push-sender`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SenderState {
    /// No exchange yet.
    Unknown,
    /// The last exchange got a reply.
    Reachable,
    /// The last connection failed.
    Unavailable,
}

/// The push service of a subscription.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PushService {
    /// `web.push.apple.com` (Safari, iOS / iPadOS 16.4+ home-screen apps).
    Apple,
    /// `fcm.googleapis.com` (Chrome, Samsung Internet and other Chromium browsers, Android
    /// included).
    Google,
    /// `updates.push.services.mozilla.com` (Firefox, Android included).
    Mozilla,
}

impl PushService {
    /// The service of a validated endpoint; exhaustive, each variant from its own host only.
    #[must_use]
    pub fn of(endpoint: &PushEndpoint) -> Self {
        match endpoint.push_host() {
            PushHost::Apple => Self::Apple,
            PushHost::Google => Self::Google,
            PushHost::Mozilla => Self::Mozilla,
        }
    }
}

/// One registered device: service and creation time only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PushDeviceView {
    /// The push service.
    pub service: PushService,
    /// When it was added (Unix seconds).
    pub created_unix_s: u64,
}

/// JSON of `GET /api/push`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PushView {
    /// State.
    pub state: PushState,
    /// `Some` iff `Unavailable`.
    pub reason: Option<PushUnavailableReason>,
    /// The VAPID public key (87 characters), only when `Active`.
    pub public_key: Option<String>,
    /// Stored subscriptions (0 unless `Active`).
    pub subscriptions: u32,
    /// One entry per stored subscription (empty unless `Active`).
    pub devices: Vec<PushDeviceView>,
    /// `None` until the first attempt.
    pub last_delivery: Option<LastDelivery>,
    /// Sender reachability.
    pub sender: SenderState,
    /// The phones' delivery receipts since the companion started (GitHub #568); absent until
    /// the first valid receipt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receipt: Option<PushReceiptView>,
}

/// `receipt` of `GET /api/push` (GitHub #568): what the phones confirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PushReceiptView {
    /// When the newest valid receipt reached the PC (Unix ms, the PC clock).
    pub unix_ms: u64,
    /// Whether every device the push service accepted a message for has confirmed its newest
    /// such message.
    pub current: bool,
}

impl PushView {
    /// The view of an unusable push runtime (no key, no device).
    #[must_use]
    pub fn unavailable(
        reason: PushUnavailableReason,
        last_delivery: Option<LastDelivery>,
        sender: SenderState,
    ) -> Self {
        Self {
            state: PushState::Unavailable,
            reason: Some(reason),
            public_key: None,
            subscriptions: 0,
            devices: Vec::new(),
            last_delivery,
            sender,
            receipt: None,
        }
    }

    /// The view while `push_notifications` is off.
    #[must_use]
    pub fn disabled() -> Self {
        Self {
            state: PushState::Disabled,
            reason: None,
            public_key: None,
            subscriptions: 0,
            devices: Vec::new(),
            last_delivery: None,
            sender: SenderState::Unknown,
            receipt: None,
        }
    }
}

/// What `main` resolves for the runtime.
#[derive(Debug, Clone)]
pub struct PushSettings {
    /// `remote-push.json` next to the credential store.
    pub store_path: PathBuf,
    /// VAPID `sub` (`vapid_subject`, else `https://<rp_id>`).
    pub subject: String,
    /// Lock-screen previews.
    pub previews: PushPreviews,
    /// The relying party (notification `navigate` origin).
    pub rp_id: String,
}
