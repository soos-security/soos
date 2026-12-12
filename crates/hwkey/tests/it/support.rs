//! Software FIDO2 credential for the tests: a deterministic P-256 key that builds and signs
//! assertion `authenticatorData` exactly as a CTAP2 authenticator does.

use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use soos_hwkey::{
    rp_id_hash, AssertionResponse, ChallengeBook, CredentialId, CredentialRecord, CredentialStore,
    IssuedChallenge, KeyId, Label, Nonce, PublicKey, Purpose, UserName, FLAG_UP, FLAG_UV,
};

/// A software authenticator holding one credential.
pub struct SoftKey {
    pub key: SigningKey,
    pub credential_id: Vec<u8>,
    pub counter: u32,
}

impl SoftKey {
    pub fn new(seed: u8, credential_id: &[u8]) -> Self {
        Self {
            key: SigningKey::from_slice(&[seed; 32]).unwrap(),
            credential_id: credential_id.to_vec(),
            counter: 0,
        }
    }

    pub fn public_key(&self) -> PublicKey {
        let point = self.key.verifying_key().to_sec1_point(false);
        PublicKey::from_sec1(point.as_bytes()).unwrap()
    }

    pub fn auth_data(flags: u8, counter: u32) -> Vec<u8> {
        let mut data = rp_id_hash().to_vec();
        data.push(flags);
        data.extend_from_slice(&counter.to_be_bytes());
        data
    }

    pub fn sign(&self, auth_data: &[u8], client_data_hash: &[u8; 32]) -> Vec<u8> {
        let mut message = auth_data.to_vec();
        message.extend_from_slice(client_data_hash);
        let signature: Signature = self.key.sign(&message);
        signature.to_der().as_bytes().to_vec()
    }

    /// One assertion with `flags`, the counter incremented first (as a real key does).
    pub fn assert(&mut self, client_data_hash: &[u8; 32], flags: u8) -> Assertion {
        self.counter += 1;
        let auth_data = Self::auth_data(flags, self.counter);
        let signature = self.sign(&auth_data, client_data_hash);
        Assertion {
            credential_id: self.credential_id.clone(),
            auth_data,
            signature,
        }
    }

    /// A touched, PIN-verified assertion.
    pub fn assert_verified(&mut self, client_data_hash: &[u8; 32]) -> Assertion {
        self.assert(client_data_hash, FLAG_UP | FLAG_UV)
    }

    pub fn record(&self, key_id: KeyId, user: &str, label: &str) -> CredentialRecord {
        CredentialRecord::fido2(
            key_id,
            user_name(user),
            Label::parse(label).unwrap(),
            CredentialId::new(&self.credential_id).unwrap(),
            self.public_key(),
            0,
        )
    }
}

/// An owned assertion response.
pub struct Assertion {
    pub credential_id: Vec<u8>,
    pub auth_data: Vec<u8>,
    pub signature: Vec<u8>,
}

impl Assertion {
    pub fn response(&self) -> AssertionResponse<'_> {
        AssertionResponse {
            credential_id: &self.credential_id,
            authenticator_data: &self.auth_data,
            signature: &self.signature,
        }
    }
}

pub fn user_name(name: &str) -> UserName {
    UserName::parse(name).unwrap()
}

pub fn key_id(byte: u8) -> KeyId {
    KeyId::from_bytes([byte; 16]).unwrap()
}

pub fn nonce(byte: u8) -> Nonce {
    Nonce::from_bytes([byte; 32]).unwrap()
}

/// A store with one enrolled FIDO2 key `kid` for `alice`.
pub fn store_with(soft: &SoftKey, kid: KeyId) -> CredentialStore {
    let mut store = CredentialStore::new();
    store.enroll(soft.record(kid, "alice", "yubikey")).unwrap();
    store
}

/// Issues a challenge for `alice` with `purpose` at `now_ms` (30 s lifetime).
pub fn issue(book: &mut ChallengeBook, byte: u8, purpose: Purpose, now_ms: u64) -> IssuedChallenge {
    book.issue(nonce(byte), &user_name("alice"), purpose, now_ms, 30_000)
        .unwrap()
}
