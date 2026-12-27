//! HWK25: the daemon side of the PIN blind relay against the mock key's real protocol-2
//! authenticator side — the PAM math of `soos-ctap-pin` unlocks with the right PIN, a wrong
//! PIN costs a retry and blocks at zero, a replayed or foreign `pinUvAuthParam` is refused, and
//! the opened-identity check refuses a device that took the node since the scan (MINOR-4).
//!
//! HWK46–HWK47 (GitHub #928): the silent probe that picks the key is a verified challenge. A
//! device that only echoes an enrolled credential id is refused and receives nothing else.

#![allow(
    clippy::panic_in_result_fn,
    reason = "test helpers assert the relay invariants while returning the key's answer"
)]

use std::fs;
use std::time::{Duration, Instant};

use soos_ctap_pin::{relay_pin_hash, relay_pin_uv_auth_param, Pin};
use soos_hwkey::{
    CredentialId, CredentialRecord, CredentialStore, KeyId, Label, PublicKey, UserName, RP_ID,
};
use soos_hwkey_adapter::ctaphid::{encode_message, CMD_CBOR};
use soos_hwkey_adapter::hidraw::{check_opened_identity, scan};
use soos_hwkey_adapter::{
    first_holding, holds_credential, supports_relay, AssertionRequest, Authenticator,
    AuthenticatorError, HidAuthenticator, MockAuthenticator, PinRelay, PinUvAuthParam,
    RawAssertion, MAX_UNLOCK_DEVICES,
};

use crate::fake_key::{FakeHid, SoftCtap, FAKE_CID, FAKE_PIN};

const CREDENTIAL: &[u8] = b"mock-credential-relay";
const PIN: &str = "4682";

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

fn alice() -> UserName {
    UserName::parse("alice").unwrap()
}

/// A store where `alice` enrolled one key, last seen at `sign_count`.
fn enrolled(credential: &[u8], public_key: &[u8], sign_count: u32) -> CredentialStore {
    let mut store = CredentialStore::new();
    store
        .enroll(CredentialRecord::fido2(
            KeyId::from_bytes([0x51; 16]).unwrap(),
            alice(),
            Label::parse("yubikey").unwrap(),
            CredentialId::new(credential).unwrap(),
            PublicKey::from_sec1(public_key).unwrap(),
            sign_count,
        ))
        .unwrap();
    store
}

/// The PAM side, then the key side, of one relay; returns the `pinUvAuthParam` for `cdh`.
fn relay(
    key: &mut MockAuthenticator,
    pin: &str,
    cdh: &[u8; 32],
) -> Result<[u8; 32], AuthenticatorError> {
    let info = key.relay_info(soon())?;
    assert!(supports_relay(&info));
    let agreement = key.key_agreement(soon())?;
    let pin = Pin::from_bytes(pin.as_bytes()).unwrap();
    let (platform, shared, pin_hash_enc) =
        relay_pin_hash(&[0x42; 32], &[0x24; 16], &agreement, &pin).unwrap();
    let token_enc = key.relay_pin_token(&info, &platform, &pin_hash_enc, soon())?;
    Ok(*relay_pin_uv_auth_param(&shared, &token_enc, cdh).unwrap())
}

fn assertion(
    key: &mut MockAuthenticator,
    cdh: [u8; 32],
    param: Option<&PinUvAuthParam>,
) -> Result<(), AuthenticatorError> {
    let allow: [&[u8]; 1] = [CREDENTIAL];
    key.get_assertion(
        &AssertionRequest {
            rp_id: RP_ID,
            client_data_hash: cdh,
            allow_list: &allow,
            user_presence: true,
            pin_uv_auth: param,
        },
        soon(),
    )
    .map(|raw| {
        let flags = raw.authenticator_data[32];
        assert_eq!(flags & soos_hwkey::FLAG_UV, soos_hwkey::FLAG_UV);
    })
}

#[test]
fn test_hwk25_relay_with_the_right_pin_unlocks() {
    let mut key = MockAuthenticator::new(0x21, CREDENTIAL, PIN);
    let cdh = [0x77; 32];
    let param = relay(&mut key, PIN, &cdh).unwrap();
    let param = PinUvAuthParam::new(2, &param).unwrap();
    assertion(&mut key, cdh, Some(&param)).unwrap();
    assert_eq!(key.relay_calls(), 2);
}

#[test]
fn test_hwk25_wrong_pin_costs_a_retry_and_blocks_at_zero() {
    let mut key = MockAuthenticator::new(0x22, CREDENTIAL, PIN);
    let before = key.pin_retries();
    assert_eq!(
        relay(&mut key, "0000", &[1; 32]),
        Err(AuthenticatorError::PinInvalid)
    );
    assert_eq!(key.pin_retries(), before - 1);
    let mut last = Ok([0; 32]);
    for _ in 1..before {
        last = relay(&mut key, "0000", &[1; 32]);
    }
    assert_eq!(last, Err(AuthenticatorError::PinBlocked));
    // Blocked: even the right PIN is refused now.
    assert_eq!(
        relay(&mut key, PIN, &[1; 32]),
        Err(AuthenticatorError::PinBlocked)
    );
}

#[test]
fn test_hwk25_param_is_bound_to_the_client_data_hash() {
    let mut key = MockAuthenticator::new(0x23, CREDENTIAL, PIN);
    let param = relay(&mut key, PIN, &[0x10; 32]).unwrap();
    let param = PinUvAuthParam::new(2, &param).unwrap();
    // A replay of the param on another challenge is refused by the key.
    assert_eq!(
        assertion(&mut key, [0x11; 32], Some(&param)),
        Err(AuthenticatorError::PinAuthInvalid)
    );
    // A forged param is refused.
    let forged = PinUvAuthParam::new(2, &[0u8; 32]).unwrap();
    assert_eq!(
        assertion(&mut key, [0x10; 32], Some(&forged)),
        Err(AuthenticatorError::PinAuthInvalid)
    );
}

#[test]
fn test_hwk25_silent_probe_selects_the_key_holding_a_credential() {
    let mut key = MockAuthenticator::new(0x24, CREDENTIAL, PIN);
    let store = enrolled(CREDENTIAL, &key.public_key(), 0);
    holds_credential(&mut key, &store, &alice(), soon()).unwrap();
    let other = enrolled(b"another", &key.public_key(), 0);
    assert_eq!(
        holds_credential(&mut key, &other, &alice(), soon()),
        Err(AuthenticatorError::NoCredentials)
    );
    // The probe never spends a PIN retry.
    assert_eq!(key.pin_retries(), soos_hwkey_adapter::MOCK_PIN_RETRIES);
}

#[test]
fn test_hwk25_opened_identity_must_match_the_scan() {
    let tmp = tempfile::tempdir().unwrap();
    let class = tmp.path().join("class");
    let target = tmp.path().join("devices").join("0003:1050:0407.0012");
    fs::create_dir_all(&target).unwrap();
    fs::write(
        target.join("report_descriptor"),
        [0x06, 0xd0, 0xf1, 0x09, 0x01, 0xa1, 0x01, 0xc0],
    )
    .unwrap();
    let entry = class.join("hidraw4");
    fs::create_dir_all(&entry).unwrap();
    std::os::unix::fs::symlink(&target, entry.join("device")).unwrap();
    fs::write(entry.join("dev"), "243:4\n").unwrap();
    let device = scan(&class).unwrap().devices.remove(0);
    check_opened_identity(&class, &device, 243, 4).unwrap();
    // Another device number on the opened descriptor: refused.
    assert_eq!(
        check_opened_identity(&class, &device, 243, 5),
        Err(AuthenticatorError::DeviceRemoved)
    );
    // Another device took the node since the scan: refused.
    let other = tmp.path().join("devices").join("0003:20a0:42b1.0013");
    fs::create_dir_all(&other).unwrap();
    fs::remove_file(entry.join("device")).unwrap();
    std::os::unix::fs::symlink(&other, entry.join("device")).unwrap();
    assert_eq!(
        check_opened_identity(&class, &device, 243, 4),
        Err(AuthenticatorError::DeviceRemoved)
    );
    // An unreadable or malformed dev file: refused.
    fs::remove_file(entry.join("device")).unwrap();
    std::os::unix::fs::symlink(&target, entry.join("device")).unwrap();
    for text in ["", "243", "243:", ":4", "a:4", "243:4:1"] {
        fs::write(entry.join("dev"), text).unwrap();
        assert_eq!(
            check_opened_identity(&class, &device, 243, 4),
            Err(AuthenticatorError::DeviceRemoved),
            "{text:?}"
        );
    }
}

/// HWK31: `clientPIN.getPinRetries` is encoded canonically and its answer decoded strictly;
/// the mock reports the retries left without spending one.
#[test]
fn test_hwk31_pin_retries_are_read_without_spending_one() {
    use soos_hwkey_adapter::ctap2::{decode_pin_retries, encode_get_pin_retries};
    // 0x06 {1: 2, 2: 1}
    assert_eq!(
        encode_get_pin_retries(2).unwrap(),
        [0x06, 0xa2, 0x01, 0x02, 0x02, 0x01]
    );
    // {3: 5}
    assert_eq!(decode_pin_retries(&[0xa1, 0x03, 0x05]).unwrap(), 5);
    // {3: 8, 4: true} (powerCycleState) is accepted.
    assert_eq!(
        decode_pin_retries(&[0xa2, 0x03, 0x08, 0x04, 0xf5]).unwrap(),
        8
    );
    for bad in [
        &[0xa0][..],                     // no pinRetries
        &[0xa1, 0x03, 0x19, 0x01, 0x00], // 256
        &[0xa1, 0x03, 0x20],             // negative
        &[0xa1, 0x03, 0x41, 0x00],       // bytes
        &[0xa1, 0x03, 0x05, 0x00],       // trailing byte
    ] {
        assert_eq!(decode_pin_retries(bad), Err(AuthenticatorError::Protocol));
    }

    let mut key = MockAuthenticator::new(0x31, CREDENTIAL, PIN);
    let full = key.pin_retries();
    assert_eq!(key.read_pin_retries(soon()).unwrap(), full);
    assert_eq!(
        key.read_pin_retries(soon()).unwrap(),
        full,
        "reading spends nothing"
    );
    let _ = relay(&mut key, "0000", &[1; 32]);
    assert_eq!(key.read_pin_retries(soon()).unwrap(), full - 1);
    key.set_pin_retries(2);
    assert_eq!(key.read_pin_retries(soon()).unwrap(), 2);
    key.set_plugged(false);
    assert_eq!(
        key.read_pin_retries(soon()),
        Err(AuthenticatorError::DeviceRemoved)
    );
}

/// `status 0 || {1: {id, type}, 2: authData, 3: signature}` with arbitrary data and signature.
fn echoed_answer(credential_id: &[u8]) -> Vec<u8> {
    use ciborium::value::Value;
    let text = |v: &str| Value::Text(v.to_owned());
    let body = Value::Map(vec![
        (
            Value::from(1),
            Value::Map(vec![
                (text("id"), Value::Bytes(credential_id.to_vec())),
                (text("type"), text("public-key")),
            ]),
        ),
        (Value::from(2), Value::Bytes(vec![0xaa; 37])),
        (Value::from(3), Value::Bytes(vec![0xde, 0xad, 0xbe, 0xef])),
    ]);
    let mut out = vec![0];
    ciborium::ser::into_writer(&body, &mut out).unwrap();
    out
}

/// A device that names the credential of `owner` but signs with its own key.
fn impostor(owner: &SoftCtap) -> SoftCtap {
    let mut other = SoftCtap::new(0x66);
    other.credential_id = owner.credential_id.clone();
    other
}

/// HWK46: an enrolled credential id proves nothing alone, through the real transport and
/// decoder: arbitrary bytes and a valid signature of another key are both refused.
#[test]
fn test_hwk46_an_echoed_credential_id_is_not_a_proof() {
    let owner = SoftCtap::new(0x41);
    let store = enrolled(&owner.credential_id, &owner.public_key(), 0);

    let mut echo = FakeHid::new(SoftCtap::new(0x66));
    echo.script.raw.push_back(
        encode_message(FAKE_CID, CMD_CBOR, &echoed_answer(&owner.credential_id)).unwrap(),
    );
    let mut other_key = FakeHid::new(impostor(&owner));
    for fake in [&mut echo, &mut other_key] {
        let mut key = HidAuthenticator::init(fake, soon()).unwrap();
        assert_eq!(
            holds_credential(&mut key, &store, &alice(), soon()),
            Err(AuthenticatorError::Unproven)
        );
    }

    // The genuine key passes the same check over the same transport.
    let mut genuine = FakeHid::new(owner);
    let mut key = HidAuthenticator::init(&mut genuine, soon()).unwrap();
    holds_credential(&mut key, &store, &alice(), soon()).unwrap();
}

/// Records what the genuine key answers, or replays it.
struct Recorder<'a> {
    key: Option<&'a mut MockAuthenticator>,
    answer: Option<RawAssertion>,
}

impl Authenticator for Recorder<'_> {
    fn get_assertion(
        &mut self,
        request: &AssertionRequest<'_>,
        deadline: Instant,
    ) -> Result<RawAssertion, AuthenticatorError> {
        if let Some(key) = self.key.as_mut() {
            self.answer = Some(key.get_assertion(request, deadline)?);
        }
        self.answer.clone().ok_or(AuthenticatorError::Protocol)
    }
}

/// HWK46: every probe has its own challenge, so a recorded answer of the genuine key is
/// refused, and the genuine key can be probed again without its counter being stored.
#[test]
fn test_hwk46_a_recorded_answer_is_not_a_proof() {
    let mut genuine = MockAuthenticator::new(0x24, CREDENTIAL, PIN);
    let store = enrolled(CREDENTIAL, &genuine.public_key(), 0);
    let mut recorder = Recorder {
        key: Some(&mut genuine),
        answer: None,
    };
    holds_credential(&mut recorder, &store, &alice(), soon()).unwrap();
    let mut replay = Recorder {
        key: None,
        answer: recorder.answer,
    };
    assert_eq!(
        holds_credential(&mut replay, &store, &alice(), soon()),
        Err(AuthenticatorError::Unproven)
    );
    holds_credential(&mut genuine, &store, &alice(), soon()).unwrap();
}

/// HWK46: the rules of the stored record apply: a counter that did not increase is refused, and
/// a revoked key or another account's key is not even named to the device.
#[test]
fn test_hwk46_the_stored_record_decides() {
    let mut key = MockAuthenticator::new(0x24, CREDENTIAL, PIN);
    let ahead = enrolled(CREDENTIAL, &key.public_key(), 100);
    assert_eq!(
        holds_credential(&mut key, &ahead, &alice(), soon()),
        Err(AuthenticatorError::Unproven)
    );
    let mut store = enrolled(CREDENTIAL, &key.public_key(), 0);
    let bob = UserName::parse("bob").unwrap();
    assert_eq!(
        holds_credential(&mut key, &store, &bob, soon()),
        Err(AuthenticatorError::NoCredentials)
    );
    store
        .revoke(&KeyId::from_bytes([0x51; 16]).unwrap())
        .unwrap();
    assert_eq!(
        holds_credential(&mut key, &store, &alice(), soon()),
        Err(AuthenticatorError::NoCredentials)
    );
}

/// HWK47: with the lying device scanned first the genuine key is selected and the relay works;
/// the lying device saw one `getAssertion` (0x02), never `getInfo` (0x04) or `clientPIN` (0x06).
#[test]
fn test_hwk47_the_genuine_key_is_selected_behind_a_lying_device() {
    let owner = SoftCtap::new(0x41);
    let store = enrolled(&owner.credential_id, &owner.public_key(), 0);
    let mut liar = FakeHid::new(impostor(&owner));
    let mut genuine = FakeHid::new(owner);
    let point = genuine.key.agreement.public_sec1();
    {
        let candidates = [&mut liar, &mut genuine].map(|fake| HidAuthenticator::init(fake, soon()));
        let mut key = first_holding(candidates, &store, &alice(), soon()).unwrap();
        let info = key.relay_info(soon()).unwrap();
        let agreement = key.key_agreement(soon()).unwrap();
        assert_eq!(agreement.as_slice(), point.as_slice(), "the genuine key");
        let pin = Pin::from_bytes(FAKE_PIN.as_bytes()).unwrap();
        let (platform, _shared, pin_hash_enc) =
            relay_pin_hash(&[0x42; 32], &[0x24; 16], &agreement, &pin).unwrap();
        key.relay_pin_token(&info, &platform, &pin_hash_enc, soon())
            .unwrap();
    }
    assert_eq!(liar.requests, [0x02]);
    // One probe, then getInfo, the key agreement and the PIN token: one PIN attempt in all.
    assert_eq!(genuine.requests, [0x02, 0x04, 0x06, 0x06]);
}

/// HWK47: without a proof nothing is selected, and at most [`MAX_UNLOCK_DEVICES`] devices are
/// opened, one after the other.
#[test]
fn test_hwk47_lying_devices_alone_select_nothing() {
    let owner = MockAuthenticator::new(0x24, CREDENTIAL, PIN);
    let store = enrolled(CREDENTIAL, &owner.public_key(), 0);
    let opened = std::cell::Cell::new(0);
    let liars = std::iter::repeat_with(|| {
        opened.set(opened.get() + 1);
        Ok(MockAuthenticator::new(0x66, CREDENTIAL, PIN))
    });
    assert_eq!(
        first_holding(liars, &store, &alice(), soon()).err(),
        Some(AuthenticatorError::Unproven)
    );
    assert_eq!(opened.get(), MAX_UNLOCK_DEVICES);
    // An honest key without the credential does not hide the lying device tried before it.
    let candidates = [(0x66, CREDENTIAL), (0x12, b"another")]
        .map(|(seed, credential)| Ok(MockAuthenticator::new(seed, credential, PIN)));
    assert_eq!(
        first_holding(candidates, &store, &alice(), soon()).err(),
        Some(AuthenticatorError::Unproven)
    );
    // A device that cannot be opened is passed over too; no device at all is "no credential".
    let removed = Err(AuthenticatorError::DeviceRemoved);
    first_holding([removed, Ok(owner)], &store, &alice(), soon()).unwrap();
    let nothing = std::iter::empty::<Result<MockAuthenticator, AuthenticatorError>>();
    assert_eq!(
        first_holding(nothing, &store, &alice(), soon()).err(),
        Some(AuthenticatorError::NoCredentials)
    );
}
