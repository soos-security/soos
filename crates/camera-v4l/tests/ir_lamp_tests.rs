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
use soos_camera_v4l::ir_lamp::{light, mean_luma, LampError, UnlitFilter, UNLIT_LUMA_GAP};
use soos_camera_v4l::ir_mock::MockXuControl;
use soos_camera_v4l::uvc_xu::{XuControl, XuError, XuQuery};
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
    // The write itself fails.
    let mut refusing = control();
    refusing.fail_set_after(0);
    assert!(light(&mut refusing, Some(CAMERA), &descriptor()).is_err());
    assert_eq!(refusing.value(4, 6).unwrap(), OFF);
    // The read back after the write fails.
    let mut control = control();
    control.fail_get_cur_after(1, XuError::Io(5));
    assert!(light(&mut control, Some(CAMERA), &descriptor()).is_err());
    assert_eq!(control.value(4, 6).unwrap(), OFF);
    assert_eq!(writes(&control), 2);
}

/// A control that accepts a write and ignores it.
struct Deaf(MockXuControl);

impl XuControl for Deaf {
    fn query(
        &mut self,
        unit: u8,
        selector: u8,
        query: XuQuery,
        data: &mut [u8],
    ) -> Result<(), XuError> {
        if query == XuQuery::SetCur {
            return Ok(());
        }
        self.0.query(unit, selector, query, data)
    }
}

/// ILP3: a control that ignores the write is an error, never a lamp believed lit.
#[test]
fn test_ilp3_an_ignored_write_is_not_a_lit_lamp() {
    let result = light(Deaf(control()), Some(CAMERA), &descriptor());
    assert!(matches!(result, Err(LampError::NotApplied)));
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

/// ILP4: a slow fade never withholds more than three frames in a row, and a strobing stream that
/// darkens keeps its lit frames and only them.
#[test]
fn test_ilp4_a_slow_fade_never_starves_the_stream() {
    let ramp: Vec<u8> = (0..=200).rev().collect();
    let kept = published(&ramp);
    assert!(kept.len() >= 50, "{kept:?}");
    assert!(
        kept.windows(2).all(|pair| pair[0] - pair[1] <= 4),
        "{kept:?}"
    );

    let fading: Vec<u8> = (0..30u8).flat_map(|i| [0, 200 - 4 * i]).collect();
    let lit: Vec<u8> = (0..30u8).map(|i| 200 - 4 * i).collect();
    assert_eq!(published(&fading), lit);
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
        let mut withheld = 0;
        for (i, mean) in means.iter().enumerate() {
            let unlit = filter.is_unlit(*mean);
            withheld = if unlit { withheld + 1 } else { 0 };
            prop_assert!(withheld <= 3);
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
