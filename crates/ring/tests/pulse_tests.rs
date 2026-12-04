//! PulseAudio adapter parsers and argv builders against recorded outputs (spec section 9.3,
//! matrix RNG5, RNG-F2). The adapter is unverified against a live server (risk R2).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use common::{fixture, fixture_bytes};
use soos_ring::pulse::{
    force_volume_args, parse_default_sink, parse_list_sinks, parse_sink_mute, parse_sink_volume,
    playback_args, restore_volume_args, set_sink_mute_args,
};
use soos_ring::tools::MAX_ENUM_OUTPUT_BYTES;
use soos_ring::{AudioError, Level, SinkClass, SinkHandle, SinkId};

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| (*x).to_string()).collect()
}

#[test]
fn test_rng_pulse_parse_list_sinks_classifies_and_drops_hostile_names() {
    let sinks = parse_list_sinks(&fixture_bytes("pactl_list_sinks.txt")).unwrap();
    assert_eq!(
        sinks.len(),
        3,
        "the '-evil' sink must be dropped: {sinks:?}"
    );
    let by_name = |n: &str| sinks.iter().find(|s| s.id.as_str() == n).unwrap();
    let internal = by_name("alsa_output.pci-0000_00_1f.3.analog-stereo");
    assert_eq!(internal.class, SinkClass::InternalAnalog);
    assert!(
        matches!(&internal.handle, SinkHandle::Pulse { name } if name.as_str() == internal.id.as_str())
    );
    assert_eq!(
        by_name("bluez_output.AA_BB_CC_DD_EE_FF.1").class,
        SinkClass::External
    );
    assert_eq!(
        by_name("alsa_output.pci-0000_02_00.1.hdmi-stereo").class,
        SinkClass::External
    );
}

#[test]
fn test_rng_pulse_parse_list_sinks_bounded_and_fail_closed() {
    assert_eq!(
        parse_list_sinks(&vec![b'x'; MAX_ENUM_OUTPUT_BYTES + 1]),
        Err(AudioError::TooLarge)
    );
    if let Ok(v) = parse_list_sinks(b"garbage that is not pactl output") {
        assert!(v.is_empty());
    }
    let mut text = String::new();
    for i in 0..40 {
        text.push_str(&format!(
            "Sink #{i}\n\tName: sink{i}\n\tProperties:\n\t\tdevice.bus = \"pci\"\n\n"
        ));
    }
    let sinks = parse_list_sinks(text.as_bytes()).unwrap();
    assert!(
        sinks.len() <= soos_ring::MAX_SINKS,
        "at most MAX_SINKS blocks are read"
    );
}

#[test]
fn test_rng_pulse_parse_sink_volume_per_channel() {
    assert_eq!(
        parse_sink_volume(&fixture("pactl_get_sink_volume.txt")).unwrap(),
        Level::PerChannel(vec![36044, 40000])
    );
    assert_eq!(
        parse_sink_volume("Volume: mono: 65536 / 100% / 0.00 dB\n").unwrap(),
        Level::PerChannel(vec![65536])
    );
}

#[test]
fn test_rng_pulse_parse_sink_volume_fails_closed() {
    for bad in ["", "garbage", "Volume:", "Volume: front-left: x / 55%"] {
        assert!(parse_sink_volume(bad).is_err(), "must refuse {bad:?}");
    }
    let many: Vec<String> = (0..33).map(|i| format!("c{i}: 100 / 1% / 0 dB")).collect();
    assert!(
        parse_sink_volume(&format!("Volume: {}\n", many.join(", "))).is_err(),
        "more than MAX_CHANNELS channels is refused"
    );
}

#[test]
fn test_rng_pulse_parse_sink_mute() {
    assert_eq!(
        parse_sink_mute(&fixture("pactl_get_sink_mute.txt")),
        Ok(true)
    );
    assert_eq!(parse_sink_mute("Mute: no\n"), Ok(false));
    for bad in ["", "Mute: maybe", "garbage", "Mute:"] {
        assert!(parse_sink_mute(bad).is_err(), "must refuse {bad:?}");
    }
}

#[test]
fn test_rng_pulse_parse_default_sink() {
    assert_eq!(
        parse_default_sink("alsa_output.pci-0000_00_1f.3.analog-stereo\n")
            .unwrap()
            .as_str(),
        "alsa_output.pci-0000_00_1f.3.analog-stereo"
    );
    for bad in ["", "\n", "-x\n", "a b\n", "a\nb\n"] {
        assert!(parse_default_sink(bad).is_err(), "must refuse {bad:?}");
    }
}

#[test]
fn test_rng_pulse_argv_builders() {
    let sink = SinkId::new("alsa_output.pci-0000_00_1f.3.analog-stereo").unwrap();
    let n = sink.as_str();
    assert_eq!(
        set_sink_mute_args(&sink, false),
        s(&["set-sink-mute", n, "0"])
    );
    assert_eq!(
        set_sink_mute_args(&sink, true),
        s(&["set-sink-mute", n, "1"])
    );
    assert_eq!(
        force_volume_args(&sink, 100),
        s(&["set-sink-volume", n, "100%"])
    );
    assert_eq!(
        force_volume_args(&sink, 37),
        s(&["set-sink-volume", n, "37%"])
    );
    assert_eq!(
        restore_volume_args(&sink, &[36044, 40000]),
        s(&["set-sink-volume", n, "36044", "40000"])
    );
    assert_eq!(
        playback_args(&sink),
        s(&[
            "--playback",
            "--raw",
            "--rate=48000",
            "--channels=1",
            "--format=s16le",
            &format!("--device={n}"),
            "--volume=65536",
            "--latency-msec=100",
        ])
    );
}

/// T-8 (constraint 12): two Pulse sinks with the same `Name:` are ambiguous and both dropped.
#[test]
fn test_rng_pulse_duplicate_sink_name_is_dropped() {
    let one = "Sink #1\n\tName: alsa_output.pci-0000_00_1f.3.analog-stereo\n\tProperties:\n\t\tdevice.bus = \"pci\"\n\t\tdevice.profile.name = \"analog-stereo\"\n\n";
    let two = "Sink #2\n\tName: alsa_output.pci-0000_00_1f.3.analog-stereo\n\tProperties:\n\t\tdevice.bus = \"usb\"\n\n";
    let sinks = parse_list_sinks(format!("{one}{two}").as_bytes()).unwrap();
    assert!(
        sinks
            .iter()
            .all(|s| s.id.as_str() != "alsa_output.pci-0000_00_1f.3.analog-stereo"),
        "{sinks:?}"
    );
}
