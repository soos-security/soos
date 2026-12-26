//! The infrared lamp while the camera streams (GitHub #1002; matrix ILP1–ILP4): only the
//! configured camera is written, the original value always comes back, and only a frame clearly
//! darker than a recent one is unlit.

#![cfg(feature = "mock-camera")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use proptest::prelude::*;
use soos_camera_v4l::ir_emitter_config::{
    IrEmitterMode, IrEmitterSettings, UsbDeviceId, XuEmitterDescriptor,
};
use soos_camera_v4l::ir_lamp::{light, mean_luma, UnlitFilter, UNLIT_LUMA_GAP};
use soos_camera_v4l::ir_mock::MockXuControl;
use soos_camera_v4l::uvc_xu::{XuError, XuQuery};
use soos_camera_v4l::CameraConfig;

const OFF: [u8; 3] = [1, 3, 1];
const ON: [u8; 3] = [1, 3, 2];
const CAMERA: UsbDeviceId = UsbDeviceId {
    vendor: 0x3277,
    product: 0x0018,
};

fn descriptor() -> XuEmitterDescriptor {
    XuEmitterDescriptor::new(CAMERA, 4, 6, ON.to_vec(), OFF.to_vec()).unwrap()
}

fn control() -> MockXuControl {
    MockXuControl::new().with_control(4, 6, 0x03, OFF.to_vec())
}

fn writes(control: &MockXuControl) -> usize {
    control
        .requests()
        .iter()
        .filter(|(_, _, query)| *query == XuQuery::SetCur)
        .count()
}

/// ILP1: the lamp is on while the guard lives and the original value is back after it.
#[test]
fn test_ilp1_lamp_is_on_until_the_guard_is_dropped() {
    let mut control = control();
    let lamp = light(&mut control, Some(CAMERA), &descriptor()).unwrap();
    drop(lamp);
    assert_eq!(control.value(4, 6).unwrap(), OFF);
    assert_eq!(writes(&control), 2, "on, then the original value");
    assert!(control.requests().len() <= 6, "bounded requests");
}

/// ILP2: another camera, or one whose USB id cannot be read, receives no request at all.
#[test]
fn test_ilp2_another_camera_receives_no_request() {
    let other = UsbDeviceId {
        vendor: 0x3277,
        product: 0x0019,
    };
    for observed in [None, Some(other)] {
        let mut control = control();
        assert!(light(&mut control, observed, &descriptor()).is_err());
        assert!(control.requests().is_empty(), "{observed:?}");
    }
}

/// ILP3: every failure is an error, and the original value is back whenever a write happened.
#[test]
fn test_ilp3_every_failure_leaves_the_original_value() {
    for query in [XuQuery::GetInfo, XuQuery::GetLen, XuQuery::GetCur] {
        let mut control = control();
        control.fail_query(query, XuError::Io(5));
        assert!(light(&mut control, Some(CAMERA), &descriptor()).is_err());
        assert_eq!(writes(&control), 0, "{query:?}");
    }
    // The read back after the write fails.
    let mut control = control();
    control.fail_get_cur_after(1, XuError::Io(5));
    assert!(light(&mut control, Some(CAMERA), &descriptor()).is_err());
    assert_eq!(control.value(4, 6).unwrap(), OFF);
    assert_eq!(writes(&control), 2);
}

fn published(means: &[u8]) -> Vec<u8> {
    let mut filter = UnlitFilter::default();
    means
        .iter()
        .copied()
        .filter(|mean| !filter.is_unlit(*mean))
        .collect()
}

/// ILP4: the measured sequence of the real module keeps only its lit frames, whichever comes
/// first, and across one or two frames lost by the driver.
#[test]
fn test_ilp4_alternating_stream_keeps_only_lit_frames() {
    assert_eq!(published(&[0, 47, 0, 47, 0, 47]), [47, 47, 47]);
    assert_eq!(published(&[47, 0, 47, 0, 47]), [47, 47]);
    assert_eq!(published(&[0, 47, 0, 0, 47, 0]), [47, 47]);
    assert_eq!(published(&[0, 47, 47, 0, 47]), [47, 47, 47]);
}

/// ILP4: daylight, a steady lamp and a gap below the limit publish everything but the first
/// frame, whose state is unknown.
#[test]
fn test_ilp4_steady_stream_is_published() {
    assert_eq!(published(&[136; 5]), [136; 4]);
    assert_eq!(published(&[130, 132, 130, 132]), [132, 130, 132]);
    assert_eq!(published(&[0; 4]), [0; 3], "a dark room is not hidden");
    assert_eq!(published(&[255; 4]), [255; 3], "nor a dazzled sensor");
    assert_eq!(UNLIT_LUMA_GAP, 3);
}

/// ILP4: after the light of the room goes out, frames come back within the window.
#[test]
fn test_ilp4_a_darker_room_is_published_after_three_frames() {
    assert_eq!(published(&[136, 136, 20, 20, 20, 20, 20]), [136, 20, 20]);
}

/// ILP4: the mean covers the whole picture and an empty buffer is dark, never a panic.
#[test]
fn test_ilp4_mean_luma() {
    assert_eq!(mean_luma(&[]), 0);
    assert_eq!(mean_luma(&[200; 640 * 360]), 200);
    let half: Vec<u8> = (0..640 * 360)
        .map(|i| if i < 640 * 180 { 0 } else { 100 })
        .collect();
    assert!((49..=51).contains(&mean_luma(&half)));
}

proptest! {
    /// ILP4: a frame at least as bright as the three before it is always published.
    #[test]
    fn test_ilp4_the_brightest_frame_is_never_dropped(means in prop::collection::vec(any::<u8>(), 2..40)) {
        let mut filter = UnlitFilter::default();
        for (i, mean) in means.iter().enumerate() {
            let unlit = filter.is_unlit(*mean);
            let before = means[i.saturating_sub(3)..i].iter().max();
            if before.is_some_and(|max| mean >= max) {
                prop_assert!(!unlit);
            }
        }
    }
}

/// ILP5: only `mode = "auto"` yields a control to drive, and no camera drives one by default.
#[test]
fn test_ilp5_only_auto_drives_the_lamp() {
    assert!(CameraConfig::default().ir_emitter.is_none());
    assert!(IrEmitterSettings::default().active_descriptor().is_none());
    let mut settings = IrEmitterSettings {
        mode: IrEmitterMode::Off,
        descriptor: Some(descriptor()),
    };
    assert!(settings.active_descriptor().is_none());
    settings.mode = IrEmitterMode::Auto;
    assert_eq!(settings.active_descriptor(), Some(descriptor()));
}
