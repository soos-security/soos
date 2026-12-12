//! HWK9: CTAPHID framing — round trips at every size class, bounds, sequence errors,
//! keepalives, device errors and foreign channels.

use soos_hwkey_adapter::ctaphid::{
    encode_message, Frame, FrameError, Reassembler, CMD_CBOR, CMD_ERROR, CMD_INIT, CMD_KEEPALIVE,
    CONT_DATA_LEN, INIT_DATA_LEN, KEEPALIVE_UP_NEEDED, MAX_MESSAGE_LEN, REPORT_LEN,
};

const CID: u32 = 0x1122_3344;

fn roundtrip(len: usize) {
    let payload: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
    let reports = encode_message(CID, CMD_CBOR, &payload).unwrap();
    let expected_reports = if len <= INIT_DATA_LEN {
        1
    } else {
        1 + (len - INIT_DATA_LEN).div_ceil(CONT_DATA_LEN)
    };
    assert_eq!(reports.len(), expected_reports, "len {len}");
    let mut reassembler = Reassembler::new(CID);
    for (i, report) in reports.iter().enumerate() {
        let frame = reassembler.push(report).unwrap();
        if i + 1 == reports.len() {
            assert_eq!(
                frame,
                Frame::Complete {
                    cmd: CMD_CBOR,
                    payload: payload.clone()
                }
            );
        } else {
            assert_eq!(frame, Frame::Incomplete);
        }
    }
}

#[test]
fn test_hwk9_roundtrip_every_size_class() {
    for len in [
        0,
        1,
        INIT_DATA_LEN,
        INIT_DATA_LEN + 1,
        INIT_DATA_LEN + CONT_DATA_LEN,
        1024,
        MAX_MESSAGE_LEN,
    ] {
        roundtrip(len);
    }
}

#[test]
fn test_hwk9_header_layout() {
    let reports = encode_message(CID, CMD_INIT, &[0xaa; 8]).unwrap();
    let init = reports[0];
    assert_eq!(&init[..7], &[0x11, 0x22, 0x33, 0x44, 0x86, 0x00, 0x08]);
    assert_eq!(&init[7..15], &[0xaa; 8]);
    assert!(init[15..].iter().all(|b| *b == 0));
    let long = encode_message(CID, CMD_CBOR, &[1; INIT_DATA_LEN + 2]).unwrap();
    assert_eq!(&long[1][..5], &[0x11, 0x22, 0x33, 0x44, 0x00]);
}

#[test]
fn test_hwk9_bounds_and_commands() {
    assert_eq!(
        encode_message(CID, CMD_CBOR, &vec![0; MAX_MESSAGE_LEN + 1]).unwrap_err(),
        FrameError::TooLarge
    );
    assert_eq!(
        encode_message(CID, 0x90, &[]).unwrap_err(),
        FrameError::InvalidCommand
    );
    // A device announcing more than the maximum is refused before any buffering.
    let mut report = [0u8; REPORT_LEN];
    report[..7].copy_from_slice(&[0x11, 0x22, 0x33, 0x44, 0x90, 0xff, 0xff]);
    assert_eq!(
        Reassembler::new(CID).push(&report).unwrap_err(),
        FrameError::TooLarge
    );
}

#[test]
fn test_hwk9_sequence_errors_and_interruptions() {
    let reports = encode_message(CID, CMD_CBOR, &[5; 200]).unwrap();
    // A continuation without an init.
    assert_eq!(
        Reassembler::new(CID).push(&reports[1]).unwrap_err(),
        FrameError::Sequence
    );
    // A skipped sequence number.
    let mut r = Reassembler::new(CID);
    r.push(&reports[0]).unwrap();
    assert_eq!(r.push(&reports[2]).unwrap_err(), FrameError::Sequence);
    // A new init in the middle of a message.
    let mut r = Reassembler::new(CID);
    r.push(&reports[0]).unwrap();
    assert_eq!(r.push(&reports[0]).unwrap_err(), FrameError::Interrupted);
}

#[test]
fn test_hwk9_keepalive_error_and_foreign_channel() {
    let mut r = Reassembler::new(CID);
    let keepalive = encode_message(CID, CMD_KEEPALIVE, &[KEEPALIVE_UP_NEEDED]).unwrap();
    assert_eq!(
        r.push(&keepalive[0]).unwrap(),
        Frame::Keepalive(KEEPALIVE_UP_NEEDED)
    );
    let error = encode_message(CID, CMD_ERROR, &[0x06]).unwrap();
    assert_eq!(r.push(&error[0]).unwrap_err(), FrameError::Device(0x06));
    let foreign = encode_message(0x5555_5555, CMD_CBOR, &[1]).unwrap();
    assert_eq!(r.push(&foreign[0]).unwrap(), Frame::OtherChannel);
    // A keepalive in the middle of a message does not break it.
    let reports = encode_message(CID, CMD_CBOR, &[9; 100]).unwrap();
    r.push(&reports[0]).unwrap();
    assert_eq!(
        r.push(&keepalive[0]).unwrap(),
        Frame::Keepalive(KEEPALIVE_UP_NEEDED)
    );
    assert_eq!(
        r.push(&reports[1]).unwrap(),
        Frame::Complete {
            cmd: CMD_CBOR,
            payload: vec![9; 100]
        }
    );
}
