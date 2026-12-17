//! Passkey-set watch of the credential store (security review 2026-11-10 batch 1, GitHub
//! #478, findings #569 `PPHY-01` and #585 `PUID-01`; ADR 2026-11-20 "Passkey-Set Notices,
//! Funnel Unlock Notices and Attributed Audit Lines in `soos-remote`").
//!
//! The service remembers the set of stored credential ids (as SHA-256 digests) in a baseline
//! file next to the credential store, `remote-passkeys-seen.json`:
//! `{"version":1,"seen":["<64 lowercase hex>",…]}` (`deny_unknown_fields`, at most
//! `MAX_PASSKEY_BASELINE_BYTES`, at most `MAX_PASSKEYS` distinct digests). Every fresh parse of
//! the store is compared with it, so a passkey added or removed by any means (the
//! registration ceremony, `soos-remote passkeys remove`, or a direct write of the file by a
//! process of the owner's uid) is reported once to the sink, which writes a `WARN` audit line
//! and queues an activity push notice.
//!
//! - A **missing** baseline (first start, upgrade) is recorded silently.
//! - An **unreadable** baseline (malformed, too large, insecure owner or mode, a symbolic
//!   link) counts as the empty set: every stored passkey is reported as added, and the file is
//!   rewritten.
//! - A baseline write failure is ignored (the change is still reported once; the in-memory
//!   set moves on).
//!
//! The baseline is a file of the desktop uid like the store itself: a same-uid writer that
//! rewrites both files suppresses the notice (accepted residual, `Docs/REMOTE_COMPANION.md`
//! section 8; the structural fix is a dedicated service uid). Nothing here logs.

use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::{MAX_PASSKEYS, MAX_PASSKEY_BASELINE_BYTES};
use soos_companion_state::{check_parent_dir, read_owned_file, write_atomic};
use soos_web_crypto::RandomSource;

/// The only baseline format version.
const BASELINE_VERSION: u32 = 1;

/// A change of the stored credential-id set (counts only, each at most `MAX_PASSKEYS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasskeySetChange {
    /// Ids present now and not before.
    pub added: u32,
    /// Ids present before and not now.
    pub removed: u32,
}

/// Receives every change (called synchronously; it must not block).
pub type PasskeyChangeSink = Arc<dyn Fn(PasskeySetChange) + Send + Sync>;

/// Pure: the change from `known` to `current` (sets of SHA-256 digests, order and duplicates
/// ignored); `None` when both name the same ids.
#[must_use]
pub fn diff_passkey_sets(known: &[[u8; 32]], current: &[[u8; 32]]) -> Option<PasskeySetChange> {
    let added = count_missing(current, known);
    let removed = count_missing(known, current);
    if added == 0 && removed == 0 {
        None
    } else {
        Some(PasskeySetChange { added, removed })
    }
}

/// Number of distinct digests of `from` absent from `other` (saturating).
fn count_missing(from: &[[u8; 32]], other: &[[u8; 32]]) -> u32 {
    let mut count: u32 = 0;
    for (index, digest) in from.iter().enumerate() {
        let repeated = from.iter().take(index).any(|earlier| earlier == digest);
        if !repeated && !other.contains(digest) {
            count = count.saturating_add(1);
        }
    }
    count
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BaselineJson {
    version: u32,
    seen: Vec<String>,
}

/// Lowercase hex of one digest.
fn hex_of(digest: &[u8; 32]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// One digest from exactly 64 lowercase hex digits.
fn digest_of(text: &str) -> Option<[u8; 32]> {
    let bytes = text.as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let mut digest = [0u8; 32];
    let (pairs, _) = bytes.as_chunks::<2>();
    for (slot, &[high, low]) in digest.iter_mut().zip(pairs) {
        *slot = hex_value(high)?
            .checked_mul(16)?
            .checked_add(hex_value(low)?)?;
    }
    Some(digest)
}

/// Value of one lowercase hex digit.
fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => byte.checked_sub(b'0'),
        b'a'..=b'f' => byte.checked_sub(b'a').and_then(|v| v.checked_add(10)),
        _ => None,
    }
}

/// Pure: the digests of a baseline file; `None` for anything but the exact format.
fn parse_baseline(bytes: &[u8]) -> Option<Vec<[u8; 32]>> {
    if bytes.len() > MAX_PASSKEY_BASELINE_BYTES {
        return None;
    }
    let json: BaselineJson = serde_json::from_slice(bytes).ok()?;
    if json.version != BASELINE_VERSION || json.seen.len() > MAX_PASSKEYS {
        return None;
    }
    let mut digests: Vec<[u8; 32]> = Vec::with_capacity(json.seen.len());
    for text in &json.seen {
        let digest = digest_of(text)?;
        if digests.contains(&digest) {
            return None;
        }
        digests.push(digest);
    }
    Some(digests)
}

/// Pure: the baseline file of `digests` (at most `MAX_PASSKEYS` are written).
fn encode_baseline(digests: &[[u8; 32]]) -> Vec<u8> {
    let json = BaselineJson {
        version: BASELINE_VERSION,
        seen: digests.iter().take(MAX_PASSKEYS).map(hex_of).collect(),
    };
    serde_json::to_vec(&json).unwrap_or_default()
}

/// What the first observation found on disk.
enum Baseline {
    /// No file.
    Missing,
    /// A valid file.
    Known(Vec<[u8; 32]>),
    /// Any refusal (format, size, owner, mode, symbolic link, I/O).
    Unreadable,
}

/// The watch held by the service's credential store.
pub struct PasskeyWatch {
    path: PathBuf,
    uid: u32,
    random: RandomSource,
    /// The last set seen (`None` before the first observation).
    known: Option<Vec<[u8; 32]>>,
    sink: PasskeyChangeSink,
}

impl std::fmt::Debug for PasskeyWatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PasskeyWatch(<redacted>)")
    }
}

impl PasskeyWatch {
    /// A watch persisting its baseline at `path` (owned by `uid`, mode `0600`), reporting to
    /// `sink`.
    #[must_use]
    pub fn new(path: PathBuf, uid: u32, random: RandomSource, sink: PasskeyChangeSink) -> Self {
        Self {
            path,
            uid,
            random,
            known: None,
            sink,
        }
    }

    /// Compares `current` (the digests of the store just parsed; empty without a store file)
    /// with the last set seen. On the first call the baseline file is read: missing → recorded
    /// silently; unreadable → the empty set. On a difference the baseline is rewritten (a
    /// failure is ignored), the set moves on and the sink is called once.
    pub fn observe(&mut self, current: &[[u8; 32]]) {
        let known = match self.known.take() {
            Some(known) => known,
            None => match self.read_baseline() {
                Baseline::Missing => {
                    self.write_baseline(current);
                    self.known = Some(current.to_vec());
                    return;
                }
                Baseline::Known(known) => known,
                Baseline::Unreadable => Vec::new(),
            },
        };
        match diff_passkey_sets(&known, current) {
            None => self.known = Some(known),
            Some(change) => {
                self.write_baseline(current);
                self.known = Some(current.to_vec());
                (self.sink)(change);
            }
        }
    }

    fn read_baseline(&self) -> Baseline {
        match read_owned_file(&self.path, self.uid, MAX_PASSKEY_BASELINE_BYTES) {
            Ok(None) => Baseline::Missing,
            Ok(Some((bytes, _))) => match parse_baseline(&bytes) {
                Some(known) => Baseline::Known(known),
                None => Baseline::Unreadable,
            },
            Err(_) => Baseline::Unreadable,
        }
    }

    fn write_baseline(&self, digests: &[[u8; 32]]) {
        let bytes = encode_baseline(digests);
        if bytes.is_empty() || bytes.len() > MAX_PASSKEY_BASELINE_BYTES {
            return;
        }
        if let Ok(dir) = check_parent_dir(&self.path, self.uid) {
            let _ = write_atomic(&self.path, &dir, &bytes, &self.random);
        }
    }
}
