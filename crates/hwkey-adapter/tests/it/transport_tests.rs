//! HWK18: the CTAPHID transport against an in-memory key and a real descriptor pair — INIT,
//! keepalive, cancel at the deadline, CTAP2 error statuses, oversized and malformed answers,
//! and the hidraw file I/O bounded by `poll(2)`.

use std::fs::File;
use std::os::fd::OwnedFd;
use std::time::{Duration, Instant};

use nix::sys::socket::{socketpair, AddressFamily, SockFlag, SockType};
use soos_hwkey::RP_ID;
use soos_hwkey_adapter::ctaphid::{
    encode_message, CMD_CBOR, CMD_ERROR, CMD_INIT, CMD_PING, REPORT_LEN,
};
use soos_hwkey_adapter::transport::{CtapHidChannel, HidDevice, HidrawDevice};
use soos_hwkey_adapter::{AssertionRequest, Authenticator, AuthenticatorError, HidAuthenticator};

use crate::fake_key::{FakeHid, SoftCtap, FAKE_CID};

const NONCE: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, 8];

fn after(ms: u64) -> Instant {
    Instant::now() + Duration::from_millis(ms)
}

fn request<'a>(allow: &'a [&'a [u8]]) -> AssertionRequest<'a> {
    AssertionRequest {
        rp_id: RP_ID,
        client_data_hash: [9; 32],
        allow_list: allow,
        user_presence: false,
        pin_uv_auth: None,
    }
}

#[test]
fn test_hwk18_init_allocates_a_channel_and_ignores_other_nonces() {
    let mut fake = FakeHid::new(SoftCtap::new(0x21));
    fake.script.foreign_init_first = true;
    let channel = CtapHidChannel::init(&mut fake, NONCE, after(500)).unwrap();
    assert_eq!(channel.cid(), FAKE_CID);
}

#[test]
fn test_hwk18_init_refuses_bad_answers_and_times_out() {
    for (cid, len) in [(Some(0xffff_ffff), None), (Some(0), None), (None, Some(16))] {
        let mut fake = FakeHid::new(SoftCtap::new(0x22));
        fake.script.init_cid = cid;
        fake.script.init_len = len;
        assert_eq!(
            CtapHidChannel::init(&mut fake, NONCE, after(500)).unwrap_err(),
            AuthenticatorError::Protocol,
            "{cid:?} {len:?}"
        );
    }
    let mut fake = FakeHid::new(SoftCtap::new(0x23));
    fake.script.mute_init = true;
    let start = Instant::now();
    assert_eq!(
        CtapHidChannel::init(&mut fake, NONCE, after(80)).unwrap_err(),
        AuthenticatorError::Timeout
    );
    assert!(start.elapsed() < Duration::from_millis(500));
    let mut fake = FakeHid::new(SoftCtap::new(0x24));
    fake.removed = true;
    assert_eq!(
        CtapHidChannel::init(&mut fake, NONCE, after(80)).unwrap_err(),
        AuthenticatorError::DeviceRemoved
    );
}

#[test]
fn test_hwk18_keepalives_are_counted_and_never_extend_the_deadline() {
    let mut fake = FakeHid::new(SoftCtap::new(0x25));
    fake.script.keepalives = 3;
    fake.script.foreign_channel_noise = true;
    let mut key = HidAuthenticator::init(&mut fake, after(500)).unwrap();
    let id = vec![0x25; 48];
    let allow = [id.as_slice()];
    let raw = key.get_assertion(&request(&allow), after(500)).unwrap();
    assert_eq!(raw.credential_id, id);
    assert_eq!(key.channel().keepalives(), 3);
    assert!(key.channel().touch_requested());
}

#[test]
fn test_hwk18_deadline_cancels_the_request() {
    let mut fake = FakeHid::new(SoftCtap::new(0x26));
    fake.script.silent = true;
    let id = vec![0x26; 48];
    let allow = [id.as_slice()];
    {
        let mut key = HidAuthenticator::init(&mut fake, after(500)).unwrap();
        let start = Instant::now();
        assert_eq!(
            key.get_assertion(&request(&allow), after(120)).unwrap_err(),
            AuthenticatorError::Timeout
        );
        let elapsed = start.elapsed();
        assert!(elapsed >= Duration::from_millis(100), "{elapsed:?}");
        assert!(elapsed < Duration::from_millis(600), "{elapsed:?}");
        assert_eq!(key.channel().keepalives(), 3);
    }
    assert_eq!(fake.cancels, 1, "CTAPHID_CANCEL sent once at the deadline");
}

#[test]
fn test_hwk18_ctap2_error_status_is_mapped() {
    for (status, expected) in [
        (0x31, AuthenticatorError::PinInvalid),
        (0x2e, AuthenticatorError::NoCredentials),
        (0x27, AuthenticatorError::OperationDenied),
        (0x2f, AuthenticatorError::UserActionTimeout),
        (0x99, AuthenticatorError::Protocol),
    ] {
        let mut fake = FakeHid::new(SoftCtap::new(0x27));
        fake.script
            .raw
            .push_back(encode_message(FAKE_CID, CMD_CBOR, &[status]).unwrap());
        let mut key = HidAuthenticator::init(&mut fake, after(500)).unwrap();
        let id = vec![0x27; 48];
        let allow = [id.as_slice()];
        assert_eq!(
            key.get_assertion(&request(&allow), after(500)).unwrap_err(),
            expected,
            "status {status:#x}"
        );
    }
}

fn oversize_announcement() -> Vec<[u8; REPORT_LEN]> {
    let mut report = [0u8; REPORT_LEN];
    report[..4].copy_from_slice(&FAKE_CID.to_be_bytes());
    report[4] = 0x80 | CMD_CBOR;
    report[5] = 0xff;
    report[6] = 0xff;
    vec![report]
}

#[test]
fn test_hwk18_oversized_or_malformed_answers_are_refused() {
    let cases: Vec<Vec<[u8; REPORT_LEN]>> = vec![
        oversize_announcement(),
        encode_message(FAKE_CID, CMD_ERROR, &[0x06]).unwrap(),
        encode_message(FAKE_CID, CMD_PING, &[0]).unwrap(),
        encode_message(FAKE_CID, CMD_CBOR, &[]).unwrap(),
        encode_message(FAKE_CID, CMD_CBOR, &[0x00, 0xff, 0x00]).unwrap(),
        // A valid empty map followed by trailing garbage.
        encode_message(FAKE_CID, CMD_CBOR, &[0x00, 0xa0, 0x01]).unwrap(),
        // A map without the authenticator data.
        encode_message(FAKE_CID, CMD_CBOR, &[0x00, 0xa0]).unwrap(),
        // A CBOR array nested far beyond the recursion limit.
        encode_message(
            FAKE_CID,
            CMD_CBOR,
            &[[0x00].as_slice(), &[0x81; 200]].concat(),
        )
        .unwrap(),
        // An array announcing 2^32 elements in a short message.
        encode_message(
            FAKE_CID,
            CMD_CBOR,
            &[0x00, 0xa1, 0x01, 0x9a, 0xff, 0xff, 0xff, 0xff],
        )
        .unwrap(),
    ];
    for (index, raw) in cases.into_iter().enumerate() {
        let mut fake = FakeHid::new(SoftCtap::new(0x28));
        fake.script.raw.push_back(raw);
        let mut key = HidAuthenticator::init(&mut fake, after(500)).unwrap();
        let id = vec![0x28; 48];
        let allow = [id.as_slice()];
        assert_eq!(
            key.get_assertion(&request(&allow), after(300)).unwrap_err(),
            AuthenticatorError::Protocol,
            "case {index}"
        );
    }
    // The key's own answer works with a longer allow list, but an answer naming a credential
    // outside the allow list is refused.
    let mut fake = FakeHid::new(SoftCtap::new(0x29));
    let mut key = HidAuthenticator::init(&mut fake, after(500)).unwrap();
    let ours = vec![0x29; 48];
    let both = [b"other".as_slice(), ours.as_slice()];
    assert!(key.get_assertion(&request(&both), after(500)).is_ok());
}

/// An answer naming a credential outside the allow list (a misbehaving key) is refused.
#[test]
fn test_hwk18_answer_outside_the_allow_list_is_refused() {
    use ciborium::value::{Integer, Value};
    let answer = Value::Map(vec![
        (
            Value::Integer(Integer::from(1)),
            Value::Map(vec![
                (Value::Text("id".into()), Value::Bytes(b"zzz".to_vec())),
                (Value::Text("type".into()), Value::Text("public-key".into())),
            ]),
        ),
        (Value::Integer(Integer::from(2)), Value::Bytes(vec![0; 37])),
        (
            Value::Integer(Integer::from(3)),
            Value::Bytes(vec![0x30; 8]),
        ),
    ]);
    let mut body = vec![0u8];
    ciborium::ser::into_writer(&answer, &mut body).unwrap();
    let mut fake = FakeHid::new(SoftCtap::new(0x2b));
    fake.script
        .raw
        .push_back(encode_message(FAKE_CID, CMD_CBOR, &body).unwrap());
    let mut key = HidAuthenticator::init(&mut fake, after(500)).unwrap();
    let allow = [b"other".as_slice(), b"another".as_slice()];
    assert_eq!(
        key.get_assertion(&request(&allow), after(500)).unwrap_err(),
        AuthenticatorError::Protocol
    );
}

#[test]
fn test_hwk18_removed_key_is_reported() {
    let mut fake = FakeHid::new(SoftCtap::new(0x2a));
    fake.script.remove_on_cbor = true;
    let mut key = HidAuthenticator::init(&mut fake, after(500)).unwrap();
    let id = vec![0x2a; 48];
    let allow = [id.as_slice()];
    assert_eq!(
        key.get_assertion(&request(&allow), after(300)).unwrap_err(),
        AuthenticatorError::DeviceRemoved
    );
}

/// A `SOCK_SEQPACKET` pair keeps report boundaries like a hidraw node.
fn pair() -> (HidrawDevice, File) {
    let (a, b): (OwnedFd, OwnedFd) = socketpair(
        AddressFamily::Unix,
        SockType::SeqPacket,
        None,
        SockFlag::SOCK_NONBLOCK | SockFlag::SOCK_CLOEXEC,
    )
    .unwrap();
    (HidrawDevice::from_file(File::from(a)), File::from(b))
}

#[test]
fn test_hwk18_hidraw_file_io_is_bounded_by_poll() {
    use std::io::{Read, Write};
    let (mut device, mut peer) = pair();
    let report = encode_message(FAKE_CID, CMD_INIT, &NONCE).unwrap()[0];
    device.write_report(&report, after(200)).unwrap();
    let mut written = [0u8; 128];
    let n = peer.read(&mut written).unwrap();
    assert_eq!(n, REPORT_LEN + 1, "report id byte plus the report");
    assert_eq!(written[0], 0, "report id 0");
    assert_eq!(&written[1..=REPORT_LEN], &report[..]);
    // Nothing to read: `None` once the deadline passed, never a blocking read.
    let start = Instant::now();
    assert_eq!(device.read_report(after(60)).unwrap(), None);
    let elapsed = start.elapsed();
    assert!(elapsed >= Duration::from_millis(50) && elapsed < Duration::from_millis(500));
    // One report in.
    peer.write_all(&report).unwrap();
    assert_eq!(device.read_report(after(200)).unwrap(), Some(report));
    // A short report is a protocol error.
    peer.write_all(&report[..10]).unwrap();
    assert_eq!(
        device.read_report(after(200)).unwrap_err(),
        AuthenticatorError::Protocol
    );
    // The peer gone: the key was removed.
    drop(peer);
    assert_eq!(
        device.read_report(after(200)).unwrap_err(),
        AuthenticatorError::DeviceRemoved
    );
}

#[test]
fn test_hwk18_open_refuses_non_devices() {
    let tmp = tempfile::tempdir().unwrap();
    let plain = tmp.path().join("hidraw0");
    std::fs::write(&plain, b"").unwrap();
    assert_eq!(
        HidrawDevice::open(&plain).unwrap_err(),
        AuthenticatorError::Protocol
    );
    assert_eq!(
        HidrawDevice::open(&tmp.path().join("hidraw1")).unwrap_err(),
        AuthenticatorError::DeviceRemoved
    );
    let link = tmp.path().join("hidraw2");
    std::os::unix::fs::symlink("/dev/null", &link).unwrap();
    assert!(
        HidrawDevice::open(&link).is_err(),
        "a symbolic link is never followed"
    );
}
