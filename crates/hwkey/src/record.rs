//! Credential records and the store rules, with a strict canonical text codec. The store file
//! itself (root-owned `0600`, atomic writes under a lock) is handled by `soos-hwkey-adapter`.
//!
//! Format: the header line, then one line per record, fields separated by one space:
//! - `fido2 <key-id> <user> <label> <active|revoked> <credential-id-hex> <public-key-hex>
//!   <sign-count>`
//! - `stick <key-id> <user> <label> <active|revoked> <volume|-> <generation> <current-hex>
//!   <pending-hex|-> <history-hex,...|-> <ok|compromised>` (`volume` is the filesystem UUID of
//!   the stick, GitHub #817 PR 4; `-` for an unbound record, which the daemon never uses)
//!
//! Decoding re-encodes and compares byte for byte, so only the canonical form is accepted.

use std::fmt;

use subtle::ConstantTimeEq;

use crate::hex;
use crate::ids::{CredentialId, KeyId, Label, PublicKey, UserName, VolumeId};
use crate::pad::{
    self, parse_canonical_u64, CommittedStick, PadError, PadProof, PadSecret, PadState, StickPad,
};

/// First line of the store.
pub const STORE_HEADER: &str = "soos-hwkey-store v1";
/// Most records in the store (revoked records included).
pub const MAX_RECORDS: usize = 32;
/// Most active keys per user (a main key and backups).
pub const MAX_KEYS_PER_USER: usize = 8;
/// Largest store file accepted.
pub const MAX_STORE_BYTES: usize = 32 * 1024;

/// The kind of key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    /// A FIDO2/CTAP2 security key (YubiKey, Nitrokey, SoloKey, Pico 2 with pico-fido).
    Fido2,
    /// A plain USB stick with a rotating pad (only with the face).
    PlainStick,
}

impl KeyKind {
    /// Stable lowercase name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fido2 => "fido2",
            Self::PlainStick => "stick",
        }
    }
}

/// Whether a key may still be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyStatus {
    /// Usable.
    Active,
    /// Revoked by `soos-admin key revoke`: refused for ever, kept listed for the audit trail.
    Revoked,
}

impl KeyStatus {
    /// Stable lowercase name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Revoked => "revoked",
        }
    }
}

/// A store operation refused; fixed English reason classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreError {
    /// [`MAX_RECORDS`] reached.
    Full,
    /// [`MAX_KEYS_PER_USER`] active keys reached for this user.
    TooManyForUser,
    /// The key id is already used.
    DuplicateKeyId,
    /// The user already has a key with this label.
    DuplicateLabel,
    /// This credential is already enrolled.
    DuplicateCredential,
    /// No such key.
    NotFound,
    /// The key is already revoked.
    AlreadyRevoked,
    /// The key is revoked or of another kind.
    NotActive,
    /// The signature counter would move backwards.
    CounterRegression,
    /// The store file is larger than [`MAX_STORE_BYTES`].
    TooLarge,
    /// The store file is not canonical.
    Malformed,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Full => "key store is full",
            Self::TooManyForUser => "user already has the maximum number of keys",
            Self::DuplicateKeyId => "key id already exists",
            Self::DuplicateLabel => "user already has a key with this label",
            Self::DuplicateCredential => "credential is already enrolled",
            Self::NotFound => "no such key",
            Self::AlreadyRevoked => "key is already revoked",
            Self::NotActive => "key is not active",
            Self::CounterRegression => "signature counter moved backwards",
            Self::TooLarge => "key store is too large",
            Self::Malformed => "key store is malformed",
        })
    }
}

impl std::error::Error for StoreError {}

/// The secret-side material of a record.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Material {
    Fido2 {
        credential_id: CredentialId,
        public_key: PublicKey,
        sign_count: u32,
    },
    PlainStick {
        volume: Option<VolumeId>,
        state: PadState,
    },
}

/// One enrolled key; credential material is redacted in `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct CredentialRecord {
    key_id: KeyId,
    user: UserName,
    label: Label,
    status: KeyStatus,
    pub(crate) material: Material,
}

impl fmt::Debug for CredentialRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CredentialRecord")
            .field("key_id", &self.key_id)
            .field("user", &self.user)
            .field("label", &self.label)
            .field("kind", &self.kind())
            .field("status", &self.status)
            .field("material", &"<redacted>")
            .finish()
    }
}

impl CredentialRecord {
    /// A FIDO2 credential as returned by `authenticatorMakeCredential`.
    #[must_use]
    pub fn fido2(
        key_id: KeyId,
        user: UserName,
        label: Label,
        credential_id: CredentialId,
        public_key: PublicKey,
        sign_count: u32,
    ) -> Self {
        Self {
            key_id,
            user,
            label,
            status: KeyStatus::Active,
            material: Material::Fido2 {
                credential_id,
                public_key,
                sign_count,
            },
        }
    }

    /// A plain stick enrolled with `first`, not bound to a filesystem: the pure store rules
    /// accept it, but the daemon never looks for it (use [`Self::plain_stick_on`]). Returns the
    /// record and the pad to write on the stick (generation 0).
    #[must_use]
    pub fn plain_stick(
        key_id: KeyId,
        user: UserName,
        label: Label,
        first: &PadSecret,
    ) -> (Self, StickPad) {
        Self::stick(key_id, user, label, None, first)
    }

    /// A plain stick on the filesystem `volume` enrolled with `first` (`soos-admin key
    /// enroll-stick`); returns the record and the pad to write on the stick (generation 0).
    #[must_use]
    pub fn plain_stick_on(
        key_id: KeyId,
        user: UserName,
        label: Label,
        volume: VolumeId,
        first: &PadSecret,
    ) -> (Self, StickPad) {
        Self::stick(key_id, user, label, Some(volume), first)
    }

    fn stick(
        key_id: KeyId,
        user: UserName,
        label: Label,
        volume: Option<VolumeId>,
        first: &PadSecret,
    ) -> (Self, StickPad) {
        let pad = StickPad::new(key_id, 0, first.clone());
        let record = Self {
            key_id,
            user,
            label,
            status: KeyStatus::Active,
            material: Material::PlainStick {
                volume,
                state: PadState::enroll(&pad),
            },
        };
        (record, pad)
    }

    /// The filesystem UUID of a bound plain stick.
    #[must_use]
    pub fn volume(&self) -> Option<&VolumeId> {
        match &self.material {
            Material::PlainStick { volume, .. } => volume.as_ref(),
            Material::Fido2 { .. } => None,
        }
    }

    /// The key id.
    #[must_use]
    pub fn key_id(&self) -> KeyId {
        self.key_id
    }

    /// The user.
    #[must_use]
    pub fn user(&self) -> &UserName {
        &self.user
    }

    /// The label.
    #[must_use]
    pub fn label(&self) -> &Label {
        &self.label
    }

    /// The status.
    #[must_use]
    pub fn status(&self) -> KeyStatus {
        self.status
    }

    /// The kind.
    #[must_use]
    pub fn kind(&self) -> KeyKind {
        match self.material {
            Material::Fido2 { .. } => KeyKind::Fido2,
            Material::PlainStick { .. } => KeyKind::PlainStick,
        }
    }

    /// The stored signature counter of a FIDO2 key.
    #[must_use]
    pub fn sign_count(&self) -> Option<u32> {
        match self.material {
            Material::Fido2 { sign_count, .. } => Some(sign_count),
            Material::PlainStick { .. } => None,
        }
    }

    fn compromised(&self) -> bool {
        matches!(&self.material, Material::PlainStick { state, .. } if state.compromised)
    }

    fn credential_id(&self) -> Option<&CredentialId> {
        match &self.material {
            Material::Fido2 { credential_id, .. } => Some(credential_id),
            Material::PlainStick { .. } => None,
        }
    }

    fn encode(&self) -> String {
        let head = format!(
            "{} {} {} {} {}",
            self.kind().as_str(),
            self.key_id.to_hex(),
            self.user.as_str(),
            self.label.as_str(),
            self.status.as_str()
        );
        match &self.material {
            Material::Fido2 {
                credential_id,
                public_key,
                sign_count,
            } => format!(
                "{head} {} {} {sign_count}",
                hex::encode(credential_id.as_bytes()),
                hex::encode(public_key.as_bytes())
            ),
            Material::PlainStick { volume, state } => {
                let volume = volume.as_ref().map_or("-", VolumeId::as_str);
                let pending = state
                    .pending
                    .map_or_else(|| "-".to_owned(), |d| hex::encode(&d));
                let history = if state.history.is_empty() {
                    "-".to_owned()
                } else {
                    state
                        .history
                        .iter()
                        .map(|d| hex::encode(d))
                        .collect::<Vec<_>>()
                        .join(",")
                };
                format!(
                    "{head} {volume} {} {} {pending} {history} {}",
                    state.generation,
                    hex::encode(&state.current),
                    if state.compromised {
                        "compromised"
                    } else {
                        "ok"
                    }
                )
            }
        }
    }

    fn decode(line: &str) -> Option<Self> {
        let fields: Vec<&str> = line.split(' ').collect();
        let (kind, rest) = fields.split_first()?;
        let [key_id, user, label, status, material @ ..] = rest else {
            return None;
        };
        let key_id = KeyId::parse(key_id).ok()?;
        let user = UserName::parse(user).ok()?;
        let label = Label::parse(label).ok()?;
        let status = match *status {
            "active" => KeyStatus::Active,
            "revoked" => KeyStatus::Revoked,
            _ => return None,
        };
        let material = match (*kind, material) {
            ("fido2", [credential_id, public_key, sign_count]) => Material::Fido2 {
                credential_id: CredentialId::new(&hex::decode(credential_id)?).ok()?,
                public_key: PublicKey::from_sec1(&hex::decode(public_key)?).ok()?,
                sign_count: u32::try_from(parse_canonical_u64(sign_count)?).ok()?,
            },
            ("stick", [volume, generation, current, pending, history, flag]) => {
                let volume = match *volume {
                    "-" => None,
                    text => Some(VolumeId::parse(text).ok()?),
                };
                let history = if *history == "-" {
                    Vec::new()
                } else {
                    history
                        .split(',')
                        .map(hex::decode_array::<32>)
                        .collect::<Option<Vec<_>>>()?
                };
                if history.len() > pad::PAD_HISTORY {
                    return None;
                }
                Material::PlainStick {
                    volume,
                    state: PadState {
                        generation: parse_canonical_u64(generation)?,
                        current: hex::decode_array(current)?,
                        pending: match *pending {
                            "-" => None,
                            digest => Some(hex::decode_array(digest)?),
                        },
                        history,
                        compromised: match *flag {
                            "ok" => false,
                            "compromised" => true,
                            _ => return None,
                        },
                    },
                }
            }
            _ => return None,
        };
        Some(Self {
            key_id,
            user,
            label,
            status,
            material,
        })
    }
}

/// What `soos-admin key list` shows: no credential id, key, pad or counter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyListing {
    /// The key id (for `soos-admin key revoke`).
    pub key_id: KeyId,
    /// The user.
    pub user: UserName,
    /// The label.
    pub label: Label,
    /// The kind.
    pub kind: KeyKind,
    /// The status.
    pub status: KeyStatus,
    /// A plain stick whose copy was detected.
    pub compromised: bool,
}

/// All enrolled keys.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CredentialStore {
    records: Vec<CredentialRecord>,
}

impl CredentialStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of records (revoked ones included).
    #[must_use]
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// No record at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// The record of `key_id`.
    #[must_use]
    pub fn get(&self, key_id: &KeyId) -> Option<&CredentialRecord> {
        self.records.iter().find(|r| r.key_id == *key_id)
    }

    pub(crate) fn records(&self) -> &[CredentialRecord] {
        &self.records
    }

    fn get_mut(&mut self, key_id: &KeyId) -> Option<&mut CredentialRecord> {
        self.records.iter_mut().find(|r| r.key_id == *key_id)
    }

    /// Adds a record under the store rules.
    ///
    /// # Errors
    /// [`StoreError::Full`], [`StoreError::TooManyForUser`], [`StoreError::DuplicateKeyId`],
    /// [`StoreError::DuplicateLabel`] or [`StoreError::DuplicateCredential`].
    pub fn enroll(&mut self, record: CredentialRecord) -> Result<(), StoreError> {
        if self.records.len() >= MAX_RECORDS {
            return Err(StoreError::Full);
        }
        let active_for_user = self
            .records
            .iter()
            .filter(|r| r.user == record.user && r.status == KeyStatus::Active)
            .count();
        if record.status == KeyStatus::Active && active_for_user >= MAX_KEYS_PER_USER {
            return Err(StoreError::TooManyForUser);
        }
        if self.records.iter().any(|r| r.key_id == record.key_id) {
            return Err(StoreError::DuplicateKeyId);
        }
        if self
            .records
            .iter()
            .any(|r| r.user == record.user && r.label == record.label)
        {
            return Err(StoreError::DuplicateLabel);
        }
        if let (Some(volume), KeyStatus::Active) = (record.volume(), record.status) {
            // Two active sticks on one filesystem would read the same pad file.
            if self
                .records
                .iter()
                .any(|r| r.status == KeyStatus::Active && r.volume() == Some(volume))
            {
                return Err(StoreError::DuplicateCredential);
            }
        }
        if let Some(new_id) = record.credential_id() {
            if self
                .records
                .iter()
                .filter_map(CredentialRecord::credential_id)
                .any(|id| id.matches(new_id.as_bytes()))
            {
                return Err(StoreError::DuplicateCredential);
            }
        }
        self.records.push(record);
        Ok(())
    }

    /// Whether a new active key labelled `label` for `user` would pass the store rules, so an
    /// enrolment can fail before the key is touched; [`Self::enroll`] checks again under the
    /// store lock (and also refuses a duplicate credential).
    ///
    /// # Errors
    /// [`StoreError::Full`], [`StoreError::TooManyForUser`] or [`StoreError::DuplicateLabel`].
    pub fn can_enroll(&self, user: &UserName, label: &Label) -> Result<(), StoreError> {
        if self.records.len() >= MAX_RECORDS {
            return Err(StoreError::Full);
        }
        let active_for_user = self
            .records
            .iter()
            .filter(|r| r.user == *user && r.status == KeyStatus::Active)
            .count();
        if active_for_user >= MAX_KEYS_PER_USER {
            return Err(StoreError::TooManyForUser);
        }
        if self
            .records
            .iter()
            .any(|r| r.user == *user && r.label == *label)
        {
            return Err(StoreError::DuplicateLabel);
        }
        Ok(())
    }

    /// [`Self::can_enroll`] for a plain stick on `volume`, which must not hold another active
    /// stick: checked before anything is written on the stick, so a refused enrolment never
    /// overwrites the pad of an enrolled stick.
    ///
    /// # Errors
    /// [`StoreError::Full`], [`StoreError::TooManyForUser`], [`StoreError::DuplicateLabel`] or
    /// [`StoreError::DuplicateCredential`].
    pub fn can_enroll_stick(
        &self,
        user: &UserName,
        label: &Label,
        volume: &VolumeId,
    ) -> Result<(), StoreError> {
        self.can_enroll(user, label)?;
        if self
            .records
            .iter()
            .any(|r| r.status == KeyStatus::Active && r.volume() == Some(volume))
        {
            return Err(StoreError::DuplicateCredential);
        }
        Ok(())
    }

    /// Revokes a key for ever (it stays listed).
    ///
    /// # Errors
    /// [`StoreError::NotFound`] or [`StoreError::AlreadyRevoked`].
    pub fn revoke(&mut self, key_id: &KeyId) -> Result<(), StoreError> {
        let record = self.get_mut(key_id).ok_or(StoreError::NotFound)?;
        if record.status == KeyStatus::Revoked {
            return Err(StoreError::AlreadyRevoked);
        }
        record.status = KeyStatus::Revoked;
        Ok(())
    }

    /// Removes every revoked record and returns how many were removed (review MINOR-5 of
    /// #817): revoked records stay listed for the audit trail until the owner purges them, so
    /// they never fill [`MAX_RECORDS`] for good. Active records keep their order.
    pub fn purge_revoked(&mut self) -> usize {
        let before = self.records.len();
        self.records.retain(|r| r.status == KeyStatus::Active);
        before.saturating_sub(self.records.len())
    }

    /// The listing, in store order.
    #[must_use]
    pub fn listing(&self) -> Vec<KeyListing> {
        self.records
            .iter()
            .map(|r| KeyListing {
                key_id: r.key_id,
                user: r.user.clone(),
                label: r.label.clone(),
                kind: r.kind(),
                status: r.status,
                compromised: r.compromised(),
            })
            .collect()
    }

    /// Credential ids of the active FIDO2 keys of `user` (the CTAP2 `allowList`).
    #[must_use]
    pub fn allow_list(&self, user: &UserName) -> Vec<&[u8]> {
        self.records
            .iter()
            .filter(|r| r.user == *user && r.status == KeyStatus::Active)
            .filter_map(CredentialRecord::credential_id)
            .map(CredentialId::as_bytes)
            .collect()
    }

    /// The filesystem UUIDs of every bound plain-stick record, whatever its status (the
    /// rotation lock files of these volumes are kept by the adapter's prune).
    #[must_use]
    pub fn stick_volumes(&self) -> Vec<&VolumeId> {
        self.records
            .iter()
            .filter_map(CredentialRecord::volume)
            .collect()
    }

    /// The bound plain sticks of `user` the daemon may look for: active, not compromised, with
    /// their filesystem UUID, in store order.
    #[must_use]
    pub fn sticks(&self, user: &UserName) -> Vec<(KeyId, VolumeId)> {
        self.records
            .iter()
            .filter(|r| r.user == *user && r.status == KeyStatus::Active && !r.compromised())
            .filter_map(|r| r.volume().map(|v| (r.key_id, v.clone())))
            .collect()
    }

    /// Stores a new counter after a verified assertion.
    pub(crate) fn commit_counter(
        &mut self,
        key_id: &KeyId,
        received: u32,
    ) -> Result<(), StoreError> {
        let record = self.get_mut(key_id).ok_or(StoreError::NotFound)?;
        if record.status != KeyStatus::Active {
            return Err(StoreError::NotActive);
        }
        let Material::Fido2 { sign_count, .. } = &mut record.material else {
            return Err(StoreError::NotActive);
        };
        if (received != 0 || *sign_count != 0) && received <= *sign_count {
            return Err(StoreError::CounterRegression);
        }
        *sign_count = received;
        Ok(())
    }

    /// Checks the pad of a plain stick of `user` and starts the next rotation with `next`.
    /// Returns the proof and the pad to write on the stick; call
    /// [`Self::commit_stick`] with the proof once it is written and read back. Persist the store before writing
    /// the stick. A retired pad marks the key compromised (persist that too).
    ///
    /// # Errors
    /// Every [`PadError`] but [`PadError::Malformed`] and [`PadError::NoPendingRotation`].
    pub fn verify_stick(
        &mut self,
        user: &UserName,
        presented: &StickPad,
        next: PadSecret,
    ) -> Result<(PadProof, StickPad), PadError> {
        let key_id = presented.key_id();
        let record = self
            .records
            .iter_mut()
            .find(|r| r.key_id == key_id && r.user == *user)
            .ok_or(PadError::UnknownKey)?;
        let status = record.status;
        let Material::PlainStick { state, .. } = &mut record.material else {
            return Err(PadError::UnknownKey);
        };
        if status == KeyStatus::Revoked {
            return Err(PadError::Revoked);
        }
        let written = state.verify_and_rotate(key_id, presented, next)?;
        let proof = pad::proof(key_id, user, &written);
        Ok((proof, written))
    }

    /// The pad returned by [`Self::verify_stick`] is on the stick, confirmed without its proof.
    /// Test support only (feature `test-support`, enabled from `[dev-dependencies]` tables): a
    /// production build has no way to confirm a rotation but [`Self::commit_stick`], which
    /// checks the proof's own pending digest (review of #817 PR 4).
    ///
    /// # Errors
    /// [`PadError::UnknownKey`], [`PadError::Compromised`] or [`PadError::NoPendingRotation`].
    #[cfg(any(test, feature = "test-support"))]
    pub fn confirm_stick_written(&mut self, key_id: &KeyId) -> Result<(), PadError> {
        let record = self.get_mut(key_id).ok_or(PadError::UnknownKey)?;
        let Material::PlainStick { state, .. } = &mut record.material else {
            return Err(PadError::UnknownKey);
        };
        state.confirm()
    }

    /// The next pad of `proof` (from [`Self::verify_stick`]) is on the stick, read back:
    /// confirms the rotation and returns the committed stick, the only stick factor
    /// [`crate::decide`] takes (GitHub #817 PR 4). Persist the store afterwards.
    ///
    /// # Errors
    /// [`PadError::UnknownKey`] (no such stick of the proof's user), [`PadError::Revoked`],
    /// [`PadError::Compromised`], [`PadError::NoPendingRotation`] or [`PadError::Superseded`]
    /// (the pending rotation is not the one `proof` started).
    pub fn commit_stick(&mut self, proof: &PadProof) -> Result<CommittedStick, PadError> {
        let key_id = proof.key_id();
        let record = self
            .records
            .iter_mut()
            .find(|r| r.key_id == key_id && r.user == *proof.user())
            .ok_or(PadError::UnknownKey)?;
        let status = record.status;
        let Material::PlainStick { state, .. } = &mut record.material else {
            return Err(PadError::UnknownKey);
        };
        if status == KeyStatus::Revoked {
            return Err(PadError::Revoked);
        }
        state.confirm_proof(proof)?;
        Ok(pad::committed(proof))
    }

    /// The canonical text form.
    #[must_use]
    pub fn encode(&self) -> String {
        let mut out = format!("{STORE_HEADER}\n");
        for record in &self.records {
            out.push_str(&record.encode());
            out.push('\n');
        }
        out
    }

    /// Decodes the canonical text form and re-checks every store rule.
    ///
    /// # Errors
    /// [`StoreError::TooLarge`], [`StoreError::Malformed`] or any rule violation.
    pub fn decode(bytes: &[u8]) -> Result<Self, StoreError> {
        if bytes.len() > MAX_STORE_BYTES {
            return Err(StoreError::TooLarge);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| StoreError::Malformed)?;
        let body = text
            .strip_prefix(STORE_HEADER)
            .and_then(|rest| rest.strip_prefix('\n'))
            .ok_or(StoreError::Malformed)?;
        let mut store = Self::new();
        if !body.is_empty() {
            let lines = body.strip_suffix('\n').ok_or(StoreError::Malformed)?;
            for line in lines.split('\n') {
                let record = CredentialRecord::decode(line).ok_or(StoreError::Malformed)?;
                store.enroll(record)?;
            }
        }
        if !bool::from(store.encode().as_bytes().ct_eq(bytes)) {
            return Err(StoreError::Malformed);
        }
        Ok(store)
    }
}
