//! PipeWire adapter: parsers, argv builders and the sink over a scripted tool runner (spec
//! sections 8.5, 9.2, matrix RNG5, RNG-F2).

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

use common::{fixture, fixture_bytes, ScriptedRunner};
use soos_ring::pipewire::{
    classify, get_volume_args, inspect_args, parse_get_volume, parse_inspect, parse_pw_dump,
    playback_args, set_mute_args, set_volume_args, PipewireSink,
};
use soos_ring::tools::Tool;
use soos_ring::{
    AudioError, AudioSink, Level, SinkClass, SinkHandle, SinkId, SinkInfo, SinkSnapshot,
};

const INTERNAL: &str = "alsa_output.pci-0000_80_1f.3.analog-stereo";

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| (*x).to_string()).collect()
}

fn internal_info() -> SinkInfo {
    let id = SinkId::new(INTERNAL).unwrap();
    SinkInfo {
        id: id.clone(),
        handle: SinkHandle::PipeWire {
            node_id: 89,
            node_name: id,
        },
        class: SinkClass::InternalAnalog,
    }
}

#[test]
fn test_rng_classify_table() {
    let table: [(Option<&str>, Option<&str>, &str, SinkClass); 12] = [
        (
            Some("pci"),
            Some("analog-stereo"),
            "alsa_output.pci-0000_80_1f.3.analog-stereo",
            SinkClass::InternalAnalog,
        ),
        (
            Some("pci"),
            Some("analog-surround-51"),
            "alsa_output.x",
            SinkClass::InternalAnalog,
        ),
        (
            Some("pci"),
            Some("hdmi-stereo"),
            "alsa_output.pci-0000_02_00.1.hdmi-stereo",
            SinkClass::External,
        ),
        (
            Some("pci"),
            Some("iec958-stereo"),
            "alsa_output.x",
            SinkClass::External,
        ),
        (
            Some("pci"),
            Some("displayport-stereo"),
            "alsa_output.x",
            SinkClass::External,
        ),
        (
            Some("pci"),
            None,
            "alsa_output.pci-0000_02_00.1.hdmi-stereo",
            SinkClass::External,
        ),
        (
            Some("bluetooth"),
            Some("a2dp-sink"),
            "bluez_output.AA.1",
            SinkClass::External,
        ),
        (
            Some("usb"),
            Some("analog-stereo"),
            "alsa_output.usb-Dock.analog-stereo",
            SinkClass::External,
        ),
        (None, None, "easyeffects_sink", SinkClass::Unknown),
        (None, Some("analog-stereo"), "weird", SinkClass::Unknown),
        (
            Some("pci"),
            Some("pro-audio"),
            "alsa_output.x",
            SinkClass::Unknown,
        ),
        (Some("pci"), None, "alsa_output.x", SinkClass::Unknown),
    ];
    for (bus, profile, name, expected) in table {
        assert_eq!(
            classify(bus, profile, name),
            expected,
            "{bus:?} {profile:?} {name}"
        );
    }
}

#[test]
fn test_rng_parse_inspect_default_sink_of_the_owner_host() {
    let (id, name) = parse_inspect(&fixture("wpctl_inspect_default.txt")).unwrap();
    assert_eq!(id, 89);
    assert_eq!(name.as_str(), INTERNAL);
}

#[test]
fn test_rng_parse_inspect_refuses_a_source_and_garbage() {
    assert!(
        parse_inspect(&fixture("wpctl_inspect_source.txt")).is_err(),
        "Audio/Source is not a sink"
    );
    for bad in [
        "",
        "garbage",
        "id x, type PipeWire:Interface:Node\n  * media.class = \"Audio/Sink\"\n  * node.name = \"a\"\n",
        "id 5, type PipeWire:Interface:Node\n  * media.class = \"Audio/Sink\"\n",
        "id 5, type PipeWire:Interface:Node\n  * node.name = \"a\"\n",
        "id 5, type PipeWire:Interface:Node\n  * media.class = \"Audio/Sink\"\n  * node.name = \"-evil\"\n",
        "id 5, type PipeWire:Interface:Node\n  * media.class = \"Audio/Sink\"\n  * node.name = \"a b;c\"\n",
        "id 99999999999, type PipeWire:Interface:Node\n  * media.class = \"Audio/Sink\"\n  * node.name = \"a\"\n",
    ] {
        assert!(parse_inspect(bad).is_err(), "must refuse {bad:?}");
    }
    let long_line = format!(
        "id 5, type PipeWire:Interface:Node\n  * media.class = \"Audio/Sink\"\n  * node.name = \"a\"\n  * x = \"{}\"\n",
        "y".repeat(2000)
    );
    assert!(
        parse_inspect(&long_line).is_err(),
        "a line over MAX_TOOL_LINE_BYTES is refused"
    );
}

#[test]
fn test_rng_parse_get_volume() {
    assert_eq!(
        parse_get_volume(&fixture("wpctl_get_volume.txt")).unwrap(),
        (Level::Uniform { milli: 780 }, false)
    );
    assert_eq!(
        parse_get_volume(&fixture("wpctl_get_volume_muted.txt")).unwrap(),
        (Level::Uniform { milli: 400 }, true)
    );
    assert_eq!(
        parse_get_volume("Volume: 0.00\n").unwrap().0,
        Level::Uniform { milli: 0 }
    );
    assert_eq!(
        parse_get_volume("Volume: 4.00\n").unwrap().0,
        Level::Uniform { milli: 4000 }
    );
}

#[test]
fn test_rng_parse_get_volume_fails_closed() {
    for bad in [
        "",
        "garbage",
        "Volume:",
        "Volume: NaN",
        "Volume: inf",
        "Volume: -inf",
        "Volume: -0.10",
        "Volume: 4.01",
        "Volume: 99999999999",
        "Volume: 0.5 0.5",
        "volume: 0.50",
        "Mute: yes",
    ] {
        assert!(parse_get_volume(bad).is_err(), "must refuse {bad:?}");
    }
}

#[test]
fn test_rng_parse_pw_dump_owner_fixture() {
    let sinks = parse_pw_dump(&fixture_bytes("pw_dump_owner.json")).unwrap();
    let by_name = |n: &str| sinks.iter().find(|s| s.id.as_str() == n).unwrap();
    assert_eq!(
        sinks.len(),
        5,
        "five Audio/Sink nodes; the source and the hostile name are dropped: {sinks:?}"
    );
    let internal = by_name(INTERNAL);
    assert_eq!(internal.class, SinkClass::InternalAnalog);
    assert!(
        matches!(&internal.handle, SinkHandle::PipeWire { node_id: 89, node_name } if node_name.as_str() == INTERNAL)
    );
    assert_eq!(
        by_name("alsa_output.pci-0000_02_00.1.hdmi-stereo").class,
        SinkClass::External
    );
    assert_eq!(
        by_name("bluez_output.AA_BB_CC_DD_EE_FF.1").class,
        SinkClass::External
    );
    assert_eq!(
        by_name("alsa_output.usb-Dock-00.analog-stereo").class,
        SinkClass::External
    );
    assert_eq!(by_name("easyeffects_sink").class, SinkClass::Unknown);
    assert!(sinks
        .iter()
        .all(|s| s.id.as_str() != "alsa_input.pci-0000_80_1f.3.analog-stereo"));
}

#[test]
fn test_rng_parse_pw_dump_fails_closed_and_is_bounded() {
    for bad in [
        "",
        "garbage",
        "{}",
        "null",
        "[1,2,3]x",
        "[{\"id\":",
        "\"text\"",
    ] {
        assert!(
            parse_pw_dump(bad.as_bytes()).is_err(),
            "must refuse {bad:?}"
        );
    }
    assert_eq!(parse_pw_dump(b"[]").unwrap(), Vec::new());
    // More than MAX_SINKS sinks: the extra ones are ignored, never an error, never a panic.
    let nodes: Vec<String> = (0..40)
        .map(|i| format!(
            "{{\"id\":{},\"type\":\"PipeWire:Interface:Node\",\"info\":{{\"props\":{{\"media.class\":\"Audio/Sink\",\"node.name\":\"sink{i}\"}}}}}}",
            100 + i
        ))
        .collect();
    let json = format!("[{}]", nodes.join(","));
    let sinks = parse_pw_dump(json.as_bytes()).unwrap();
    assert_eq!(sinks.len(), soos_ring::MAX_SINKS);
}

#[test]
fn test_rng_argv_builders() {
    assert_eq!(
        inspect_args("@DEFAULT_AUDIO_SINK@"),
        s(&["inspect", "@DEFAULT_AUDIO_SINK@"])
    );
    assert_eq!(inspect_args("89"), s(&["inspect", "89"]));
    assert_eq!(get_volume_args(89), s(&["get-volume", "89"]));
    assert_eq!(set_mute_args(89, false), s(&["set-mute", "89", "0"]));
    assert_eq!(set_mute_args(89, true), s(&["set-mute", "89", "1"]));
    for (milli, text) in [
        (1000, "1.00"),
        (780, "0.78"),
        (400, "0.40"),
        (4000, "4.00"),
        (0, "0.00"),
    ] {
        assert_eq!(
            set_volume_args(89, milli),
            s(&["set-volume", "89", text]),
            "milli {milli}"
        );
    }
    let target = SinkId::new(INTERNAL).unwrap();
    assert_eq!(
        playback_args(&target),
        s(&[
            "--playback",
            "--raw",
            "--rate",
            "48000",
            "--channels",
            "1",
            "--format",
            "s16",
            "--media-role",
            "Alarm",
            "--latency",
            "100ms",
            "--volume",
            "1.0",
            "--target",
            INTERNAL,
            "-",
        ])
    );
}

fn answering(
    name_for_inspect: &'static str,
) -> impl FnMut(Tool, &[String]) -> Result<Vec<u8>, AudioError> + Send {
    move |tool, args| {
        match (tool, args.first().map(String::as_str)) {
        (Tool::Wpctl, Some("inspect")) => Ok(format!(
            "id 89, type PipeWire:Interface:Node\n  * media.class = \"Audio/Sink\"\n  * node.name = \"{name_for_inspect}\"\n"
        ).into_bytes()),
        (Tool::Wpctl, Some("get-volume")) => Ok(b"Volume: 0.78\n".to_vec()),
        (Tool::Wpctl, _) => Ok(Vec::new()),
        _ => Err(AudioError::NotFound),
    }
    }
}

#[test]
fn test_rng_snapshot_reads_volume_and_mute_of_the_given_sink() {
    let (runner, calls) = ScriptedRunner::new(answering(INTERNAL));
    let mut sink = PipewireSink::with_runner(Box::new(runner));
    let snap = sink.snapshot(&internal_info()).unwrap();
    assert_eq!(snap.level, Level::Uniform { milli: 780 });
    assert!(!snap.muted);
    assert_eq!(snap.sink, internal_info());
    assert!(calls
        .lock()
        .unwrap()
        .iter()
        .any(|(t, a)| *t == Tool::Wpctl && *a == s(&["get-volume", "89"])));
}

#[test]
fn test_rng_force_level_unmutes_then_sets_volume_after_a_name_check() {
    let (runner, calls) = ScriptedRunner::new(answering(INTERNAL));
    let mut sink = PipewireSink::with_runner(Box::new(runner));
    sink.force_level(&internal_info(), 37).unwrap();
    let log: Vec<Vec<String>> = calls
        .lock()
        .unwrap()
        .iter()
        .map(|(_, a)| a.clone())
        .collect();
    let mute = log
        .iter()
        .position(|a| *a == s(&["set-mute", "89", "0"]))
        .expect("set-mute 0");
    let vol = log
        .iter()
        .position(|a| *a == s(&["set-volume", "89", "0.37"]))
        .expect("set-volume 0.37");
    assert!(mute < vol, "unmute first, then the volume: {log:?}");
    assert!(
        log.iter()
            .position(|a| *a == s(&["inspect", "89"]))
            .unwrap()
            < mute,
        "the node name is re-checked before the first write: {log:?}"
    );
}

#[test]
fn test_rng_write_refused_when_inspect_name_differs() {
    // The id was reused by another node between resolution and write: nothing may be written.
    let (runner, calls) = ScriptedRunner::new(answering("alsa_output.some-other-node"));
    let mut sink = PipewireSink::with_runner(Box::new(runner));
    assert!(sink.force_level(&internal_info(), 100).is_err());
    let snapshot = SinkSnapshot {
        sink: internal_info(),
        level: Level::Uniform { milli: 780 },
        muted: false,
    };
    assert!(sink.restore(&snapshot).is_err());
    let writes = calls
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, a)| a.first().is_some_and(|f| f.starts_with("set-")))
        .count();
    assert_eq!(
        writes, 0,
        "no wpctl set-* may run when the node name differs"
    );
}

#[test]
fn test_rng_restore_sets_volume_then_mute() {
    let (runner, calls) = ScriptedRunner::new(answering(INTERNAL));
    let mut sink = PipewireSink::with_runner(Box::new(runner));
    let snapshot = SinkSnapshot {
        sink: internal_info(),
        level: Level::Uniform { milli: 780 },
        muted: true,
    };
    sink.restore(&snapshot).unwrap();
    let log: Vec<Vec<String>> = calls
        .lock()
        .unwrap()
        .iter()
        .map(|(_, a)| a.clone())
        .collect();
    let vol = log
        .iter()
        .position(|a| *a == s(&["set-volume", "89", "0.78"]))
        .expect("set-volume");
    let mute = log
        .iter()
        .position(|a| *a == s(&["set-mute", "89", "1"]))
        .expect("set-mute 1");
    assert!(vol < mute, "volume then mute: {log:?}");
}

#[test]
fn test_rng_adapter_never_runs_default_or_port_or_profile_commands() {
    let (runner, calls) = ScriptedRunner::new(answering(INTERNAL));
    let mut sink = PipewireSink::with_runner(Box::new(runner));
    let info = internal_info();
    let _ = sink.snapshot(&info);
    let _ = sink.force_level(&info, 100);
    let _ = sink.read_level(&info);
    let _ = sink.restore(&SinkSnapshot {
        sink: info.clone(),
        level: Level::Uniform { milli: 500 },
        muted: false,
    });
    for (_, args) in calls.lock().unwrap().iter() {
        let first = args.first().map(String::as_str).unwrap_or("");
        assert!(
            ["inspect", "get-volume", "set-volume", "set-mute"].contains(&first),
            "unexpected wpctl subcommand {first}"
        );
    }
}

fn node_json(id: u32, name: &str, bus: &str, profile: &str) -> String {
    format!(
        "{{\"id\":{id},\"type\":\"PipeWire:Interface:Node\",\"info\":{{\"props\":{{\"media.class\":\"Audio/Sink\",\"node.name\":\"{name}\",\"device.bus\":\"{bus}\",\"device.profile.name\":\"{profile}\"}}}}}}"
    )
}

/// T-8 (constraint 12): a second sink claiming the internal card's `node.name` must not let
/// either of them be chosen as the internal sink (both dropped, never first-wins).
#[test]
fn test_rng_duplicate_node_name_is_never_the_internal_sink() {
    let dump = format!(
        "[{},{},{}]",
        node_json(89, INTERNAL, "pci", "analog-stereo"),
        node_json(120, INTERNAL, "usb", "analog-stereo"),
        node_json(
            91,
            "bluez_output.AA_BB_CC_DD_EE_FF.1",
            "bluetooth",
            "a2dp-sink"
        ),
    );
    let sinks = parse_pw_dump(dump.as_bytes()).unwrap();
    assert!(
        sinks.iter().all(|s| s.id.as_str() != INTERNAL),
        "an ambiguous name is dropped: {sinks:?}"
    );
    let default = sinks
        .iter()
        .find(|s| s.id.as_str().starts_with("bluez"))
        .unwrap()
        .clone();
    let (chosen, out) = soos_ring::choose_sink(&default, &sinks);
    assert_eq!(chosen.id, default.id);
    assert_eq!(out, soos_ring::RingOutput::DefaultOutput);
}

/// T-8: the same numeric id on two nodes is ambiguous too.
#[test]
fn test_rng_duplicate_node_id_is_never_the_internal_sink() {
    let dump = format!(
        "[{},{}]",
        node_json(89, INTERNAL, "pci", "analog-stereo"),
        node_json(
            89,
            "alsa_output.usb-Evil-00.analog-stereo",
            "usb",
            "analog-stereo"
        ),
    );
    let sinks = parse_pw_dump(dump.as_bytes()).unwrap();
    assert!(
        sinks.iter().all(|s| s.class != SinkClass::InternalAnalog),
        "two nodes with one id: neither is trusted as internal: {sinks:?}"
    );
}
