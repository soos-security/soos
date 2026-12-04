//! Output selection of the owner amendment of 2026-12-03 (spec section 3.7, matrix RNG12,
//! RNG-F9). Pure function, no I/O.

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

use common::{bluetooth, fixture_bytes, hdmi, internal, usb, virtual_sink};
use soos_ring::mock::pw_sink;
use soos_ring::{choose_sink, pipewire, RingOutput, SinkClass, SinkId};

#[test]
fn test_rng_bluetooth_default_with_internal_uses_internal() {
    let all = [bluetooth(), internal(), hdmi()];
    let (sink, out) = choose_sink(&bluetooth(), &all);
    assert_eq!(sink, internal());
    assert_eq!(out, RingOutput::InternalSpeaker);
}

#[test]
fn test_rng_usb_default_with_internal_uses_internal() {
    let all = [usb(), internal()];
    let (sink, out) = choose_sink(&usb(), &all);
    assert_eq!(sink, internal());
    assert_eq!(out, RingOutput::InternalSpeaker);
}

#[test]
fn test_rng_hdmi_pci_default_with_internal_uses_internal() {
    // The discrete GPU HDMI function is device.bus = pci too; its class is External by profile.
    let all = [hdmi(), internal()];
    let (sink, out) = choose_sink(&hdmi(), &all);
    assert_eq!(sink, internal());
    assert_eq!(out, RingOutput::InternalSpeaker);
}

#[test]
fn test_rng_internal_default_with_jack_uses_default() {
    // Jack and speakers are two ports of the same sink: the default is used, never touched.
    let all = [internal(), bluetooth()];
    let (sink, out) = choose_sink(&internal(), &all);
    assert_eq!(sink, internal());
    assert_eq!(out, RingOutput::DefaultOutput);
}

#[test]
fn test_rng_no_internal_uses_default() {
    let all = [bluetooth(), hdmi(), usb()];
    let (sink, out) = choose_sink(&bluetooth(), &all);
    assert_eq!(sink, bluetooth());
    assert_eq!(out, RingOutput::DefaultOutput);
    let (sink, out) = choose_sink(&bluetooth(), &[]);
    assert_eq!(sink, bluetooth());
    assert_eq!(out, RingOutput::DefaultOutput);
}

#[test]
fn test_rng_two_internal_candidates_use_default() {
    let second = pw_sink(
        120,
        "alsa_output.pci-0000_03_00.0.analog-stereo",
        SinkClass::InternalAnalog,
    );
    let all = [bluetooth(), internal(), second];
    let (sink, out) = choose_sink(&bluetooth(), &all);
    assert_eq!(sink, bluetooth(), "two PCI analog cards are ambiguous");
    assert_eq!(out, RingOutput::DefaultOutput);
}

#[test]
fn test_rng_unknown_default_uses_default() {
    // A virtual default (Easy Effects) is not positively external: the default plays.
    let all = [virtual_sink(), internal()];
    let (sink, out) = choose_sink(&virtual_sink(), &all);
    assert_eq!(sink, virtual_sink());
    assert_eq!(out, RingOutput::DefaultOutput);
}

#[test]
fn test_rng_list_error_uses_default() {
    // A `list_sinks` error or an oversize listing reaches `choose_sink` as an empty list.
    let (sink, out) = choose_sink(&usb(), &[]);
    assert_eq!(sink, usb());
    assert_eq!(out, RingOutput::DefaultOutput);
    // And an over-size `pw-dump` is refused by the parser, never partially trusted.
    let huge = vec![b' '; soos_ring::tools::MAX_ENUM_OUTPUT_BYTES + 1];
    assert_eq!(
        pipewire::parse_pw_dump(&huge),
        Err(soos_ring::AudioError::TooLarge)
    );
}

#[test]
fn test_rng_hostile_sink_name_dropped() {
    // The fixture holds a sink named "-evil sink; rm -rf" that claims pci + analog: it must not
    // be in the candidate list, so it can never be classified InternalAnalog.
    let sinks = pipewire::parse_pw_dump(&fixture_bytes("pw_dump_owner.json")).unwrap();
    assert!(
        sinks.iter().all(|s| !s.id.as_str().contains("evil")),
        "a hostile name must be dropped from the list: {sinks:?}"
    );
    assert!(SinkId::new("-evil sink; rm -rf").is_err());
    // With a Bluetooth default the only internal candidate is the real card.
    let default = sinks
        .iter()
        .find(|s| s.id.as_str().starts_with("bluez_output"))
        .unwrap()
        .clone();
    let (chosen, out) = choose_sink(&default, &sinks);
    assert_eq!(
        chosen.id.as_str(),
        "alsa_output.pci-0000_80_1f.3.analog-stereo"
    );
    assert_eq!(out, RingOutput::InternalSpeaker);
}

#[test]
fn test_rng_default_is_never_modified_by_the_choice() {
    let all = [bluetooth(), internal()];
    let before = bluetooth();
    let _ = choose_sink(&before, &all);
    assert_eq!(before, bluetooth());
}
