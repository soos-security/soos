//! HWK8: the end-to-end key flow against the mock authenticator — challenge, PIN, touch,
//! verification, store commit, mode decision and lock on removal.

use std::time::{Duration, Instant};

use soos_hwkey::{
    decide, verify_presence, verify_unlock, AssertionError, ChallengeBook, CredentialId,
    CredentialRecord, CredentialStore, FaceOutcome, KeyId, KeyMode, KeyPolicy, Label, Nonce,
    PublicKey, Purpose, RefuseReason, RemovalAction, RemovalWatch, UnlockProof, UserName, Verdict,
    FLAG_UP, FLAG_UV, RP_ID,
};
use soos_hwkey_adapter::{
    AssertionRequest, Authenticator, AuthenticatorError, MockAuthenticator, RawAssertion, Touch,
};

const PIN: &str = "482913";

fn alice() -> UserName {
    UserName::parse("alice").unwrap()
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

fn enrolled(mock: &MockAuthenticator) -> CredentialStore {
    let mut store = CredentialStore::new();
    store
        .enroll(CredentialRecord::fido2(
            KeyId::from_bytes([1; 16]).unwrap(),
            alice(),
            Label::parse("yubikey").unwrap(),
            CredentialId::new(mock.credential_id()).unwrap(),
            PublicKey::from_sec1(&mock.public_key()).unwrap(),
            0,
        ))
        .unwrap();
    store
}

struct Flow {
    store: CredentialStore,
    book: ChallengeBook,
    next_nonce: u8,
}

impl Flow {
    fn new(mock: &MockAuthenticator) -> Self {
        Self {
            store: enrolled(mock),
            book: ChallengeBook::new(),
            next_nonce: 1,
        }
    }

    /// One unlock attempt: `pin` (None = no PIN step), then the assertion and the verifier.
    fn unlock(
        &mut self,
        mock: &mut MockAuthenticator,
        pin: Option<&str>,
    ) -> Result<Result<UnlockProof, AssertionError>, AuthenticatorError> {
        let nonce = Nonce::from_bytes([self.next_nonce; 32]).unwrap();
        self.next_nonce += 1;
        let issued = self
            .book
            .issue(nonce, &alice(), Purpose::Unlock, 0, 30_000)
            .unwrap();
        let param = match pin {
            Some(pin) => Some(mock.pin_uv_auth_param(pin, &issued.client_data_hash)?),
            None => None,
        };
        let allow = self.store.allow_list(&alice());
        let request = AssertionRequest {
            rp_id: RP_ID,
            client_data_hash: issued.client_data_hash,
            allow_list: &allow,
            user_presence: true,
            pin_uv_auth: param.as_ref(),
        };
        let raw = mock.get_assertion(&request, soon())?;
        let challenge = self.book.consume(&issued.nonce, 1).unwrap();
        let verified = verify_unlock(&self.store, &challenge, &raw.response());
        if let Ok(proof) = &verified {
            self.store.commit_unlock(proof).unwrap();
        }
        Ok(verified)
    }
}

#[test]
fn test_hwk8_pin_and_touch_unlock_in_every_mode() {
    let mut mock = MockAuthenticator::new(0x11, b"mock-credential-1", PIN);
    let mut flow = Flow::new(&mock);
    let proof = flow.unlock(&mut mock, Some(PIN)).unwrap().unwrap();
    let user = alice();
    let cases = [
        (KeyMode::KeyOnly, FaceOutcome::NotMatched, Verdict::Allow),
        (KeyMode::KeyAndFace, FaceOutcome::Matched, Verdict::Allow),
        (
            KeyMode::KeyAndFace,
            FaceOutcome::NotMatched,
            Verdict::Refuse(RefuseReason::FaceNotMatched),
        ),
        (
            KeyMode::Fallback,
            FaceOutcome::CameraUnavailable,
            Verdict::Allow,
        ),
        (
            KeyMode::Fallback,
            FaceOutcome::NotMatched,
            Verdict::Refuse(RefuseReason::FaceNotMatched),
        ),
        (
            KeyMode::Off,
            FaceOutcome::NotMatched,
            Verdict::Refuse(RefuseReason::FaceNotMatched),
        ),
    ];
    for (mode, face, expected) in cases {
        let policy = KeyPolicy::new(mode, false, false).unwrap();
        assert_eq!(
            decide(&policy, &user, proof.factor(), face),
            expected,
            "{mode:?} {face:?}"
        );
    }
    // A second unlock works and moves the counter forward.
    flow.unlock(&mut mock, Some(PIN)).unwrap().unwrap();
    assert_eq!(
        flow.store
            .get(&KeyId::from_bytes([1; 16]).unwrap())
            .unwrap()
            .sign_count(),
        Some(2)
    );
}

#[test]
fn test_hwk8_wrong_pin_is_refused_and_blocks_the_key() {
    let mut mock = MockAuthenticator::new(0x12, b"mock-credential-2", PIN);
    let mut flow = Flow::new(&mock);
    assert_eq!(
        flow.unlock(&mut mock, Some("000000")).unwrap_err(),
        AuthenticatorError::PinInvalid
    );
    assert_eq!(mock.pin_retries(), 7);
    for _ in 0..6 {
        assert_eq!(
            flow.unlock(&mut mock, Some("111111")).unwrap_err(),
            AuthenticatorError::PinInvalid
        );
    }
    assert_eq!(
        flow.unlock(&mut mock, Some("222222")).unwrap_err(),
        AuthenticatorError::PinBlocked
    );
    // Even the right PIN is refused now: the key locked itself.
    assert_eq!(
        flow.unlock(&mut mock, Some(PIN)).unwrap_err(),
        AuthenticatorError::PinBlocked
    );
}

#[test]
fn test_hwk8_no_pin_or_no_touch_is_refused() {
    let mut mock = MockAuthenticator::new(0x13, b"mock-credential-3", PIN);
    let mut flow = Flow::new(&mock);
    // No PIN step: the key answers without UV and the verifier refuses.
    assert_eq!(
        flow.unlock(&mut mock, None).unwrap().unwrap_err(),
        AssertionError::UserVerificationMissing
    );
    // Nobody touches the key.
    mock.set_touch(Touch::Never);
    assert_eq!(
        flow.unlock(&mut mock, Some(PIN)).unwrap_err(),
        AuthenticatorError::UserActionTimeout
    );
    // A misbehaving key that claims success without the touch or the PIN.
    mock.set_touch(Touch::Given);
    mock.clear_flags(FLAG_UP);
    assert_eq!(
        flow.unlock(&mut mock, Some(PIN)).unwrap().unwrap_err(),
        AssertionError::UserPresenceMissing
    );
    mock.clear_flags(FLAG_UV);
    assert_eq!(
        flow.unlock(&mut mock, Some(PIN)).unwrap().unwrap_err(),
        AssertionError::UserVerificationMissing
    );
}

#[test]
fn test_hwk8_revoked_key_and_replays_are_refused() {
    let mut mock = MockAuthenticator::new(0x14, b"mock-credential-4", PIN);
    let mut flow = Flow::new(&mock);
    flow.unlock(&mut mock, Some(PIN)).unwrap().unwrap();
    // A cloned key replaying an old counter.
    mock.set_counter(0);
    assert_eq!(
        flow.unlock(&mut mock, Some(PIN)).unwrap().unwrap_err(),
        AssertionError::CounterRegression
    );
    // A recorded answer replayed against a fresh challenge.
    let nonce = Nonce::from_bytes([0x77; 32]).unwrap();
    let old = flow
        .book
        .issue(nonce, &alice(), Purpose::Unlock, 0, 30_000)
        .unwrap();
    let param = mock.pin_uv_auth_param(PIN, &old.client_data_hash).unwrap();
    let allow = flow.store.allow_list(&alice());
    let recorded: RawAssertion = mock
        .get_assertion(
            &AssertionRequest {
                rp_id: RP_ID,
                client_data_hash: old.client_data_hash,
                allow_list: &allow,
                user_presence: true,
                pin_uv_auth: Some(&param),
            },
            soon(),
        )
        .unwrap();
    drop(allow);
    let fresh = flow
        .book
        .issue(
            Nonce::from_bytes([0x78; 32]).unwrap(),
            &alice(),
            Purpose::Unlock,
            0,
            30_000,
        )
        .unwrap();
    let challenge = flow.book.consume(&fresh.nonce, 1).unwrap();
    assert_eq!(
        verify_unlock(&flow.store, &challenge, &recorded.response()).unwrap_err(),
        AssertionError::SignatureInvalid
    );
    // Revoked: the key is no longer in the allow list, and a direct answer is refused.
    flow.store
        .revoke(&KeyId::from_bytes([1; 16]).unwrap())
        .unwrap();
    assert!(flow.store.allow_list(&alice()).is_empty());
    let challenge = flow.book.consume(&old.nonce, 1).unwrap();
    assert_eq!(
        verify_unlock(&flow.store, &challenge, &recorded.response()).unwrap_err(),
        AssertionError::Revoked
    );
}

#[test]
fn test_hwk8_unplugged_late_or_foreign_key_is_refused() {
    let mut mock = MockAuthenticator::new(0x15, b"mock-credential-5", PIN);
    let flow = Flow::new(&mock);
    let allow = flow.store.allow_list(&alice());
    let request = AssertionRequest {
        rp_id: RP_ID,
        client_data_hash: [7; 32],
        allow_list: &allow,
        user_presence: true,
        pin_uv_auth: None,
    };
    assert_eq!(
        mock.get_assertion(&request, Instant::now()).unwrap_err(),
        AuthenticatorError::Timeout
    );
    let foreign = [b"someone-else".as_slice()];
    let other = AssertionRequest {
        allow_list: &foreign,
        ..request
    };
    assert_eq!(
        mock.get_assertion(&other, soon()).unwrap_err(),
        AuthenticatorError::NoCredentials
    );
    let wrong_rp = AssertionRequest {
        rp_id: "example.com",
        ..request
    };
    assert_eq!(
        mock.get_assertion(&wrong_rp, soon()).unwrap_err(),
        AuthenticatorError::NoCredentials
    );
    mock.set_plugged(false);
    assert_eq!(
        mock.get_assertion(&request, soon()).unwrap_err(),
        AuthenticatorError::DeviceRemoved
    );
}

#[test]
fn test_hwk8_silent_presence_arms_and_removal_locks_once() {
    let mut mock = MockAuthenticator::new(0x16, b"mock-credential-6", PIN);
    let mut flow = Flow::new(&mock);
    let issued = flow
        .book
        .issue(
            Nonce::from_bytes([9; 32]).unwrap(),
            &alice(),
            Purpose::Presence,
            0,
            30_000,
        )
        .unwrap();
    let allow = flow.store.allow_list(&alice());
    let raw = mock
        .get_assertion(
            &AssertionRequest {
                rp_id: RP_ID,
                client_data_hash: issued.client_data_hash,
                allow_list: &allow,
                user_presence: false,
                pin_uv_auth: None,
            },
            soon(),
        )
        .unwrap();
    drop(allow);
    let challenge = flow.book.consume(&issued.nonce, 1).unwrap();
    let proof = verify_presence(&flow.store, &challenge, &raw.response()).unwrap();
    flow.store.commit_presence(&proof).unwrap();
    let policy = KeyPolicy::new(KeyMode::Off, false, true).unwrap();
    let mut watch = RemovalWatch::new(&policy);
    watch.arm_presence(&proof);
    mock.set_plugged(false);
    let locks = (0..6)
        .map(|_| watch.observe(false))
        .filter(|a| *a == RemovalAction::Lock)
        .count();
    assert_eq!(locks, 1);
}

#[test]
fn test_hwk8_debug_output_is_redacted() {
    let mut mock = MockAuthenticator::new(0x17, &[0x5e; 20], PIN);
    let param = mock.pin_uv_auth_param(PIN, &[3; 32]).unwrap();
    let allow = [mock.credential_id().to_vec()];
    let allow_refs: Vec<&[u8]> = allow.iter().map(Vec::as_slice).collect();
    let request = AssertionRequest {
        rp_id: RP_ID,
        client_data_hash: [3; 32],
        allow_list: &allow_refs,
        user_presence: true,
        pin_uv_auth: Some(&param),
    };
    let raw = mock.get_assertion(&request, soon()).unwrap();
    let debug = format!("{param:?} {request:?} {raw:?}");
    assert!(
        !debug.contains("94, 94") && !debug.contains("5e5e"),
        "{debug}"
    );
    assert!(!debug.contains(PIN));
    for error in [
        AuthenticatorError::PinInvalid,
        AuthenticatorError::PinBlocked,
        AuthenticatorError::PinAuthInvalid,
        AuthenticatorError::PinRequired,
        AuthenticatorError::UserActionTimeout,
        AuthenticatorError::OperationDenied,
        AuthenticatorError::NoCredentials,
        AuthenticatorError::DeviceRemoved,
        AuthenticatorError::Timeout,
        AuthenticatorError::Protocol,
    ] {
        assert!(error.to_string().is_ascii());
    }
    assert_eq!(
        AuthenticatorError::from_ctap_status(0x31),
        AuthenticatorError::PinInvalid
    );
    assert_eq!(
        AuthenticatorError::from_ctap_status(0x34),
        AuthenticatorError::PinBlocked
    );
    assert_eq!(
        AuthenticatorError::from_ctap_status(0x2f),
        AuthenticatorError::UserActionTimeout
    );
    assert_eq!(
        AuthenticatorError::from_ctap_status(0x01),
        AuthenticatorError::Protocol
    );
}
