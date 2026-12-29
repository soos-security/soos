//! HWK19: enrolment and the PIN/UV auth protocols — `soos-admin key enroll` succeeds with the
//! PIN and the touch over the real CTAP2 encoding (protocols 2 and 1), the stored credential
//! then verifies presence and unlock assertions, and every failure stores nothing.

use std::time::{Duration, Instant};

use soos_hwkey::{
    verify_presence, verify_unlock, ChallengeBook, KeyStatus, Label, Nonce, Purpose, StoreError,
    UserName, FLAG_UV, MAX_KEYS_PER_USER, RP_ID,
};
use soos_hwkey_adapter::ctap2::{AuthenticatorInfo, PERMISSION_GET_ASSERTION};
use soos_hwkey_adapter::enroll::{is_duplicate_key, KeyUse};
use soos_hwkey_adapter::pin_protocol::{
    aes256_cbc_decrypt, aes256_cbc_encrypt, hkdf_sha256_32, Pin,
};
use soos_hwkey_adapter::{
    enroll, AssertionRequest, Authenticator, AuthenticatorError, CredentialMaker,
    CredentialStoreFile, EnrollError, EnrollRequest, HidAuthenticator, MadeCredential,
    MakeCredentialRequest, MockAuthenticator, PinUvAuthParam, RawAssertion, StoreFileError, Touch,
};

use crate::fake_key::{FakeHid, SoftCtap, FAKE_PIN};

fn alice() -> UserName {
    UserName::parse("alice").unwrap()
}

fn label(text: &str) -> Label {
    Label::parse(text).unwrap()
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

fn pin(text: &str) -> Pin {
    Pin::new(text.to_owned()).unwrap()
}

fn store() -> (tempfile::TempDir, CredentialStoreFile) {
    let tmp = tempfile::tempdir().unwrap();
    let file = CredentialStoreFile::new(tmp.path().join("hwkey"));
    (tmp, file)
}

fn run(
    file: &CredentialStoreFile,
    maker: &mut impl CredentialMaker,
    label_text: &str,
    pin_text: &str,
) -> Result<soos_hwkey::KeyId, EnrollError> {
    let user = alice();
    let label = label(label_text);
    enroll(
        file,
        EnrollRequest {
            user: &user,
            label: &label,
        },
        maker,
        &pin(pin_text),
        soon(),
        || {},
    )
}

/// Enrols over the CTAP2 encoding with PIN protocol `protocol`, then proves the stored
/// credential: a silent presence assertion and a PIN-verified unlock.
fn enroll_and_use(protocol: u8) {
    let (_tmp, file) = store();
    let mut soft = SoftCtap::new(0x40 + protocol);
    soft.protocols = vec![protocol];
    soft.enrolled = false;
    let mut fake = FakeHid::new(soft);
    let key_id = {
        let mut key = HidAuthenticator::init(&mut fake, soon()).unwrap();
        let mut touched = false;
        let user = alice();
        let label = label("yubikey");
        let id = enroll(
            &file,
            EnrollRequest {
                user: &user,
                label: &label,
            },
            &mut key,
            &pin(FAKE_PIN),
            soon(),
            || touched = true,
        )
        .unwrap();
        assert!(touched, "the touch prompt runs before makeCredential");
        id
    };
    assert_eq!(fake.key.made, 1);
    let store = file.load().unwrap();
    let record = store.get(&key_id).unwrap();
    assert_eq!(record.status(), KeyStatus::Active);
    assert_eq!(record.user(), &alice());
    assert_eq!(record.label().as_str(), "yubikey");

    // The stored credential verifies a silent presence assertion over the transport.
    let mut book = ChallengeBook::new();
    let mut key = HidAuthenticator::init(&mut fake, soon()).unwrap();
    let issued = book
        .issue(
            Nonce::from_bytes([3; 32]).unwrap(),
            &alice(),
            Purpose::Presence,
            0,
            5_000,
        )
        .unwrap();
    let allow = store.allow_list(&alice());
    let raw = key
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
    let challenge = book.consume(&issued.nonce, 1).unwrap();
    verify_presence(&store, &challenge, &raw.response()).unwrap();

    // And a touched, PIN-verified unlock with a token scoped to getAssertion.
    let issued = book
        .issue(
            Nonce::from_bytes([4; 32]).unwrap(),
            &alice(),
            Purpose::Unlock,
            0,
            5_000,
        )
        .unwrap();
    let info = key.info(soon()).unwrap();
    let param = key
        .pin_uv_auth_param(
            &info,
            &pin(FAKE_PIN),
            PERMISSION_GET_ASSERTION,
            &issued.client_data_hash,
            soon(),
        )
        .unwrap();
    assert_eq!(param.protocol(), protocol);
    let raw = key
        .get_assertion(
            &AssertionRequest {
                rp_id: RP_ID,
                client_data_hash: issued.client_data_hash,
                allow_list: &allow,
                user_presence: true,
                pin_uv_auth: Some(&param),
            },
            soon(),
        )
        .unwrap();
    assert_ne!(raw.authenticator_data[32] & FLAG_UV, 0);
    let challenge = book.consume(&issued.nonce, 1).unwrap();
    verify_unlock(&store, &challenge, &raw.response()).unwrap();
}

#[test]
fn test_hwk19_enroll_with_pin_protocol_2() {
    enroll_and_use(2);
}

#[test]
fn test_hwk19_enroll_with_pin_protocol_1() {
    enroll_and_use(1);
}

#[test]
fn test_hwk19_wrong_pin_over_the_transport_stores_nothing() {
    let (_tmp, file) = store();
    let mut soft = SoftCtap::new(0x50);
    soft.enrolled = false;
    let mut fake = FakeHid::new(soft);
    {
        let mut key = HidAuthenticator::init(&mut fake, soon()).unwrap();
        assert_eq!(
            run(&file, &mut key, "yubikey", "000000").unwrap_err(),
            EnrollError::Authenticator(AuthenticatorError::PinInvalid)
        );
    }
    assert_eq!(fake.key.retries, 7, "the key counted the wrong PIN");
    assert_eq!(fake.key.made, 0);
    assert!(file.load().unwrap().is_empty());
}

#[test]
fn test_hwk19_enroll_with_the_mock_and_refuse_duplicates() {
    let (_tmp, file) = store();
    let mut mock = MockAuthenticator::new(0x51, b"mock-credential-51", FAKE_PIN);
    let first = run(&file, &mut mock, "yubikey", FAKE_PIN).unwrap();
    assert_eq!(file.load().unwrap().len(), 1);
    // The same label again: refused before the key is used.
    let mut other = MockAuthenticator::new(0x52, b"mock-credential-52", FAKE_PIN);
    assert_eq!(
        run(&file, &mut other, "yubikey", FAKE_PIN).unwrap_err(),
        EnrollError::Store(StoreFileError::Store(StoreError::DuplicateLabel))
    );
    assert_eq!(other.credentials_made(), 0);
    // The same physical key under another label: refused when writing.
    let error = run(&file, &mut mock, "backup", FAKE_PIN).unwrap_err();
    assert!(is_duplicate_key(&error), "{error:?}");
    let store = file.load().unwrap();
    assert_eq!(store.len(), 1);
    assert!(store.get(&first).is_some());
}

#[test]
fn test_hwk19_every_failure_stores_nothing() {
    type Setup = fn(&mut MockAuthenticator);
    let cases: [(&str, Setup, EnrollError); 9] = [
        (
            "no PIN support",
            |m| {
                m.set_info(AuthenticatorInfo {
                    client_pin: None,
                    cred_protect: true,
                    ..AuthenticatorInfo::default()
                });
            },
            EnrollError::NoPinSupport,
        ),
        (
            "no PIN set",
            |m| {
                m.set_info(AuthenticatorInfo {
                    client_pin: Some(false),
                    cred_protect: true,
                    pin_protocols: vec![2],
                    ..AuthenticatorInfo::default()
                });
            },
            EnrollError::NoPinSet,
        ),
        (
            "no credProtect",
            |m| {
                m.set_info(AuthenticatorInfo {
                    client_pin: Some(true),
                    cred_protect: false,
                    pin_protocols: vec![2],
                    ..AuthenticatorInfo::default()
                });
            },
            EnrollError::NoCredProtect,
        ),
        (
            "no touch",
            |m| m.set_touch(Touch::Never),
            EnrollError::Authenticator(AuthenticatorError::UserActionTimeout),
        ),
        (
            "removed",
            |m| m.set_plugged(false),
            EnrollError::Authenticator(AuthenticatorError::DeviceRemoved),
        ),
        (
            "credProtect not applied",
            |m| m.set_cred_protect_output(None),
            EnrollError::PolicyNotMet,
        ),
        (
            "credProtect level 1",
            |m| m.set_cred_protect_output(Some(1)),
            EnrollError::PolicyNotMet,
        ),
        (
            "no UV flag",
            |m| m.clear_flags(FLAG_UV),
            EnrollError::PolicyNotMet,
        ),
        (
            "no UP flag",
            |m| m.clear_flags(soos_hwkey::FLAG_UP),
            EnrollError::PolicyNotMet,
        ),
    ];
    for (name, setup, expected) in cases {
        let (_tmp, file) = store();
        let mut mock = MockAuthenticator::new(0x53, b"mock-credential-53", FAKE_PIN);
        setup(&mut mock);
        assert_eq!(
            run(&file, &mut mock, "yubikey", FAKE_PIN).unwrap_err(),
            expected,
            "{name}"
        );
        assert!(file.load().unwrap().is_empty(), "{name}: nothing stored");
    }
    // Wrong PIN, then a blocked PIN.
    let (_tmp, file) = store();
    let mut mock = MockAuthenticator::new(0x54, b"mock-credential-54", FAKE_PIN);
    assert_eq!(
        run(&file, &mut mock, "yubikey", "111111").unwrap_err(),
        EnrollError::Authenticator(AuthenticatorError::PinInvalid)
    );
    for _ in 0..7 {
        let _ = run(&file, &mut mock, "yubikey", "111111");
    }
    assert_eq!(
        run(&file, &mut mock, "yubikey", FAKE_PIN).unwrap_err(),
        EnrollError::Authenticator(AuthenticatorError::PinBlocked)
    );
    assert!(file.load().unwrap().is_empty());
    assert_eq!(mock.credentials_made(), 0);
    // A deadline already passed.
    let mut mock = MockAuthenticator::new(0x55, b"mock-credential-55", FAKE_PIN);
    let user = alice();
    let label = label("yubikey");
    assert_eq!(
        enroll(
            &file,
            EnrollRequest {
                user: &user,
                label: &label
            },
            &mut mock,
            &pin(FAKE_PIN),
            Instant::now(),
            || {}
        )
        .unwrap_err(),
        EnrollError::Authenticator(AuthenticatorError::Timeout)
    );
    assert!(file.load().unwrap().is_empty());
}

#[test]
fn test_hwk19_store_limits_are_checked_before_the_key() {
    let (_tmp, file) = store();
    for i in 0..MAX_KEYS_PER_USER {
        let mut mock = MockAuthenticator::new(0x60 + i as u8, &[0x60 + i as u8; 20], FAKE_PIN);
        run(&file, &mut mock, &format!("k{i}"), FAKE_PIN).unwrap();
    }
    let mut extra = MockAuthenticator::new(0x70, &[0x70; 20], FAKE_PIN);
    assert_eq!(
        run(&file, &mut extra, "extra", FAKE_PIN).unwrap_err(),
        EnrollError::Store(StoreFileError::Store(StoreError::TooManyForUser))
    );
    assert_eq!(extra.credentials_made(), 0);
    assert_eq!(extra.pin_retries(), 8, "the PIN was never tried");
    // A store with a too open mode is refused (fail closed), nothing written.
    let (tmp, file) = store();
    std::fs::create_dir(tmp.path().join("hwkey")).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(
        tmp.path().join("hwkey"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    let mut mock = MockAuthenticator::new(0x71, &[0x71; 20], FAKE_PIN);
    assert_eq!(
        run(&file, &mut mock, "yubikey", FAKE_PIN).unwrap_err(),
        EnrollError::Store(StoreFileError::Permissions)
    );
    assert_eq!(mock.credentials_made(), 0);
}

#[test]
fn test_hwk19_pin_rules_and_crypto_vectors() {
    assert!(Pin::new("123".into()).is_err());
    assert!(Pin::new("1234".into()).is_ok());
    assert!(Pin::new("x".repeat(64)).is_err());
    assert!(Pin::new("12\u{0}34".into()).is_err());
    assert!(!format!("{:?}", pin("482913")).contains("482913"));
    // RFC 5869 test case 1 (first 32 bytes of the 42-byte OKM).
    let ikm = [0x0b; 22];
    let salt: Vec<u8> = (0x00..=0x0c).collect();
    let info: Vec<u8> = (0xf0..=0xf9).collect();
    let okm = hkdf_sha256_32(&salt, &ikm, &info).unwrap();
    assert_eq!(
        okm.as_slice(),
        [
            0x3c, 0xb2, 0x5f, 0x25, 0xfa, 0xac, 0xd5, 0x7a, 0x90, 0x43, 0x4f, 0x64, 0xd0, 0x36,
            0x2f, 0x2a, 0x2d, 0x2d, 0x0a, 0x90, 0xcf, 0x1a, 0x5a, 0x4c, 0x5d, 0xb0, 0x2d, 0x56,
            0xec, 0xc4, 0xc5, 0xbf
        ]
    );
    // NIST SP 800-38A F.2.5 (CBC-AES256.Encrypt), first two blocks.
    let key: [u8; 32] = [
        0x60, 0x3d, 0xeb, 0x10, 0x15, 0xca, 0x71, 0xbe, 0x2b, 0x73, 0xae, 0xf0, 0x85, 0x7d, 0x77,
        0x81, 0x1f, 0x35, 0x2c, 0x07, 0x3b, 0x61, 0x08, 0xd7, 0x2d, 0x98, 0x10, 0xa3, 0x09, 0x14,
        0xdf, 0xf4,
    ];
    let iv: [u8; 16] = core::array::from_fn(|i| i as u8);
    let plain = [
        0x6b, 0xc1, 0xbe, 0xe2, 0x2e, 0x40, 0x9f, 0x96, 0xe9, 0x3d, 0x7e, 0x11, 0x73, 0x93, 0x17,
        0x2a, 0xae, 0x2d, 0x8a, 0x57, 0x1e, 0x03, 0xac, 0x9c, 0x9e, 0xb7, 0x6f, 0xac, 0x45, 0xaf,
        0x8e, 0x51,
    ];
    let cipher = aes256_cbc_encrypt(&key, &iv, &plain).unwrap();
    assert_eq!(
        cipher,
        [
            0xf5, 0x8c, 0x4c, 0x04, 0xd6, 0xe5, 0xf1, 0xba, 0x77, 0x9e, 0xab, 0xfb, 0x5f, 0x7b,
            0xfb, 0xd6, 0x9c, 0xfc, 0x4e, 0x96, 0x7e, 0xdb, 0x80, 0x8d, 0x67, 0x9f, 0x77, 0x7b,
            0xc6, 0x70, 0x2c, 0x7d
        ]
    );
    assert_eq!(
        aes256_cbc_decrypt(&key, &iv, &cipher).unwrap().as_slice(),
        plain
    );
    assert!(aes256_cbc_encrypt(&key, &iv, &plain[..15]).is_err());
}

/// HWK50 (GitHub #931): the use of a key follows what the PIN relay of the unlock needs, not what
/// enrolment accepts: only PIN protocol 2 unlocks.
#[test]
fn test_hwk50_the_use_of_a_key_follows_the_relay() {
    let info = |protocols: &[u8]| AuthenticatorInfo {
        client_pin: Some(true),
        cred_protect: true,
        pin_protocols: protocols.to_vec(),
        ..AuthenticatorInfo::default()
    };
    for (protocols, expected) in [
        (&[2, 1][..], KeyUse::Unlock),
        (&[2], KeyUse::Unlock),
        (&[1], KeyUse::LockOnRemovalOnly),
        (&[], KeyUse::LockOnRemovalOnly),
    ] {
        let info = info(protocols);
        assert_eq!(KeyUse::of(&info), expected, "{protocols:?}");
        // Whatever its use, the key is still enrolled.
        let (_tmp, file) = store();
        let mut mock = MockAuthenticator::new(0x56, b"mock-credential-56", FAKE_PIN);
        mock.set_info(info);
        run(&file, &mut mock, "yubikey", FAKE_PIN).unwrap();
        assert_eq!(file.load().unwrap().len(), 1);
    }
}

/// A key that creates credentials as `maker` and answers assertions as `answers`, and checks
/// that enrolment asks one silent assertion while the store is still empty.
struct TwoFaced<'a> {
    maker: MockAuthenticator,
    answers: MockAuthenticator,
    file: &'a CredentialStoreFile,
    asked: usize,
}

#[allow(
    clippy::panic_in_result_fn,
    reason = "the test key asserts how enrolment asks it"
)]
impl Authenticator for TwoFaced<'_> {
    fn get_assertion(
        &mut self,
        request: &AssertionRequest<'_>,
        deadline: Instant,
    ) -> Result<RawAssertion, AuthenticatorError> {
        self.asked += 1;
        assert!(!request.user_presence && request.pin_uv_auth.is_none());
        assert!(self.file.load().unwrap().is_empty(), "asked before storing");
        self.answers.get_assertion(request, deadline)
    }
}

impl CredentialMaker for TwoFaced<'_> {
    fn info(&mut self, deadline: Instant) -> Result<AuthenticatorInfo, AuthenticatorError> {
        self.maker.info(deadline)
    }

    fn pin_uv_auth_param(
        &mut self,
        info: &AuthenticatorInfo,
        pin: &Pin,
        permissions: u8,
        client_data_hash: &[u8; 32],
        deadline: Instant,
    ) -> Result<PinUvAuthParam, AuthenticatorError> {
        CredentialMaker::pin_uv_auth_param(
            &mut self.maker,
            info,
            pin,
            permissions,
            client_data_hash,
            deadline,
        )
    }

    fn make_credential(
        &mut self,
        request: &MakeCredentialRequest<'_>,
        deadline: Instant,
    ) -> Result<MadeCredential, AuthenticatorError> {
        self.maker.make_credential(request, deadline)
    }
}

/// HWK51 (GitHub #931): the key must answer one silent presence assertion that verifies against
/// its new credential before the record is stored; the unlock and the lock on removal both
/// depend on that answer.
#[test]
fn test_hwk51_a_key_that_gives_no_verified_silent_answer_is_not_stored() {
    let credential = b"mock-credential-57";
    // The answer verifies: stored after exactly one assertion.
    let genuine = || MockAuthenticator::new(0x57, credential, FAKE_PIN);
    let (_tmp, file) = store();
    let mut key = TwoFaced {
        maker: genuine(),
        answers: genuine(),
        file: &file,
        asked: 0,
    };
    run(&file, &mut key, "yubikey", FAKE_PIN).unwrap();
    assert_eq!(key.asked, 1);
    assert_eq!(file.load().unwrap().len(), 1);

    // The answer is signed by another key.
    let (_tmp, file) = store();
    let mut key = TwoFaced {
        maker: genuine(),
        answers: MockAuthenticator::new(0x58, credential, FAKE_PIN),
        file: &file,
        asked: 0,
    };
    assert_eq!(
        run(&file, &mut key, "yubikey", FAKE_PIN).unwrap_err(),
        EnrollError::NoSilentAnswer(AuthenticatorError::Unproven)
    );
    assert_eq!(key.asked, 1);
    assert!(file.load().unwrap().is_empty());

    // The key wants its PIN for every assertion (`alwaysUv`).
    let (_tmp, file) = store();
    let mut key = genuine();
    key.set_silent_refused(true);
    assert_eq!(
        run(&file, &mut key, "yubikey", FAKE_PIN).unwrap_err(),
        EnrollError::NoSilentAnswer(AuthenticatorError::PinRequired)
    );
    assert_eq!(key.credentials_made(), 1);
    assert!(file.load().unwrap().is_empty());
}
