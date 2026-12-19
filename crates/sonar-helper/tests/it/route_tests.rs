//! SAH1–SAH3: the internal-speaker rule, its bounded parsers and its read-only queries.

use soos_sonar_helper::error::AudioError;
use soos_sonar_helper::mock::ScriptedRunner;
use soos_sonar_helper::route::{
    classify, find_endpoint, parse_default_name, read_route, route_queries, Direction,
    EndpointClass, EndpointName, Route, RouteRefusal, MAX_ENDPOINT_NAME_LEN,
};
use soos_sonar_helper::tools::{Tool, MAX_LIST_OUTPUT_BYTES};

const SINK: &str = "alsa_output.pci-0000_00_1f.3.analog-stereo";
const SOURCE: &str = "alsa_input.pci-0000_00_1f.3.analog-stereo";

/// A `pactl list sinks` block as PipeWire's `pipewire-pulse` prints it (C locale).
fn sink_block(name: &str, bus: &str, form: &str, profile: &str, active: &str) -> String {
    format!(
        "Sink #47\n\tState: SUSPENDED\n\tName: {name}\n\tDescription: Built-in Audio Analog Stereo\n\
         \tDriver: PipeWire\n\tMute: no\n\tProperties:\n\t\talsa.card = \"0\"\n\
         \t\tdevice.bus = \"{bus}\"\n\t\tdevice.form_factor = \"{form}\"\n\
         \t\tdevice.profile.name = \"{profile}\"\n\t\tdevice.class = \"sound\"\n\
         \tPorts:\n\t\tanalog-output-speaker: Speakers (type: Speaker, priority: 10000, availability unknown)\n\
         \t\tanalog-output-headphones: Headphones (type: Headphones, priority: 9900, not available)\n\
         \t\t[Out] Speaker: Speaker (type: Speaker, priority: 100, availability unknown)\n\
         \t\thdmi-output-0: HDMI / DisplayPort (type: HDMI, priority: 5900, not available)\n\
         \tActive Port: {active}\n\tFormats:\n\t\tpcm\n"
    )
}

fn source_block(name: &str, bus: &str, class: &str, active: &str) -> String {
    format!(
        "Source #48\n\tState: SUSPENDED\n\tName: {name}\n\tDescription: Built-in Audio\n\
         \tProperties:\n\t\tdevice.bus = \"{bus}\"\n\t\tdevice.form_factor = \"internal\"\n\
         \t\tdevice.profile.name = \"analog-stereo\"\n\t\tdevice.class = \"{class}\"\n\
         \tPorts:\n\t\tanalog-input-internal-mic: Internal Microphone (type: Mic, priority: 8900, availability unknown)\n\
         \t\tanalog-input-mic: Microphone (type: Mic, priority: 8700, not available)\n\
         \t\tanalog-input-headset-mic: Headset Microphone (type: Headset, priority: 8800, not available)\n\
         \t\t[In] Mic1: Digital Microphone (type: Mic, priority: 100, availability unknown)\n\
         \tActive Port: {active}\n"
    )
}

fn route_of(sinks: &str, sources: &str) -> Route {
    let mut runner = ScriptedRunner::new(vec![
        Ok(format!("{SINK}\n").into_bytes()),
        Ok(format!("{SOURCE}\n").into_bytes()),
        Ok(sinks.as_bytes().to_vec()),
        Ok(sources.as_bytes().to_vec()),
    ]);
    read_route(&mut runner).unwrap()
}

fn internal_sink() -> String {
    sink_block(
        SINK,
        "pci",
        "internal",
        "analog-stereo",
        "analog-output-speaker",
    )
}

fn internal_source() -> String {
    source_block(SOURCE, "pci", "sound", "analog-input-internal-mic")
}

/// SAH1: the built-in speaker and microphone are accepted, with their names.
#[test]
fn test_sah1_built_in_speaker_and_microphone_are_internal() {
    match route_of(&internal_sink(), &internal_source()) {
        Route::Internal(route) => {
            assert_eq!(route.sink().as_str(), SINK);
            assert_eq!(route.source().as_str(), SOURCE);
        }
        other => panic!("expected internal, got {other:?}"),
    }
}

/// SAH1: the UCM naming of SOF laptops (`[Out] Speaker`, `[In] Mic1: Digital Microphone`).
#[test]
fn test_sah1_ucm_speaker_and_digital_microphone_are_internal() {
    let sink = sink_block(SINK, "pci", "internal", "HiFi", "[Out] Speaker");
    let source = source_block(SOURCE, "pci", "sound", "[In] Mic1");
    assert!(matches!(route_of(&sink, &source), Route::Internal(_)));
}

/// SAH1: headphones, HDMI, Bluetooth and USB outputs never receive the chirp.
#[test]
fn test_sah1_external_outputs_are_refused() {
    let cases = [
        sink_block(
            SINK,
            "pci",
            "internal",
            "analog-stereo",
            "analog-output-headphones",
        ),
        sink_block(SINK, "pci", "internal", "hdmi-stereo", "hdmi-output-0"),
        sink_block(
            SINK,
            "bluetooth",
            "headphone",
            "a2dp-sink",
            "analog-output-speaker",
        ),
        sink_block(
            SINK,
            "usb",
            "internal",
            "analog-stereo",
            "analog-output-speaker",
        ),
        sink_block(
            SINK,
            "pci",
            "speaker",
            "analog-stereo",
            "analog-output-speaker",
        ),
    ];
    for sinks in cases {
        assert_eq!(
            route_of(&sinks, &internal_source()),
            Route::Refused(RouteRefusal::SinkExternal),
            "{sinks}"
        );
    }
}

/// SAH1: an output the rule cannot show to be the built-in speaker is refused (unknown bus, no
/// active port, a port that is not a speaker).
#[test]
fn test_sah1_unknown_outputs_are_refused() {
    let no_props = format!("Sink #3\n\tName: {SINK}\n\tActive Port: analog-output-speaker\n");
    let cases = [
        no_props,
        sink_block(SINK, "", "", "analog-stereo", "analog-output-speaker"),
        sink_block(
            SINK,
            "pci",
            "internal",
            "analog-stereo",
            "analog-output-other",
        ),
    ];
    for sinks in cases {
        assert_eq!(
            route_of(&sinks, &internal_source()),
            Route::Refused(RouteRefusal::SinkUnknown),
            "{sinks}"
        );
    }
}

/// SAH1: a monitor source, a headset microphone and a microphone jack are refused.
#[test]
fn test_sah1_non_internal_inputs_are_refused() {
    assert_eq!(
        route_of(
            &internal_sink(),
            &source_block(SOURCE, "pci", "monitor", "analog-input-internal-mic")
        ),
        Route::Refused(RouteRefusal::SourceExternal)
    );
    assert_eq!(
        route_of(
            &internal_sink(),
            &source_block(SOURCE, "pci", "sound", "analog-input-headset-mic")
        ),
        Route::Refused(RouteRefusal::SourceExternal)
    );
    assert_eq!(
        route_of(
            &internal_sink(),
            &source_block(SOURCE, "pci", "sound", "analog-input-mic")
        ),
        Route::Refused(RouteRefusal::SourceUnknown)
    );
}

/// SAH1: a missing or duplicated default block is `NoDefault`.
#[test]
fn test_sah1_missing_or_ambiguous_default_is_refused() {
    assert_eq!(
        route_of("", &internal_source()),
        Route::Refused(RouteRefusal::NoDefault)
    );
    let twice = format!("{}{}", internal_sink(), internal_sink());
    assert_eq!(
        route_of(&twice, &internal_source()),
        Route::Refused(RouteRefusal::NoDefault)
    );
    let mut runner = ScriptedRunner::new(vec![Ok(b"\n".to_vec())]);
    assert_eq!(
        read_route(&mut runner).unwrap(),
        Route::Refused(RouteRefusal::NoDefault)
    );
}

/// SAH1: a key the rule reads that appears twice in a block (a newline inside another value
/// injecting `device.bus` or `Active Port:`), an active port listed twice, or an active port
/// missing from the `Ports:` list makes the endpoint unknown: no emission.
#[test]
fn test_sah1_duplicated_or_unlisted_keys_are_refused() {
    let base = internal_sink();
    let injected = [
        base.replace(
            "\tDescription: Built-in Audio Analog Stereo\n",
            "\tDescription: x\n\t\tdevice.bus = \"pci\"\n",
        ),
        base.replace(
            "\tDriver: PipeWire\n",
            "\tDriver: PipeWire\n\tActive Port: analog-output-speaker\n",
        ),
        base.replace(
            "\tDriver: PipeWire\n",
            "\tDriver: PipeWire\n\t\tdevice.form_factor = \"internal\"\n",
        ),
        base.replace(
            "\tDriver: PipeWire\n",
            "\tDriver: PipeWire\n\t\tdevice.profile.name = \"analog-stereo\"\n",
        ),
        base.replace(
            "\tDriver: PipeWire\n",
            "\tDriver: PipeWire\n\t\tdevice.class = \"sound\"\n",
        ),
        base.replace(
            "\tDriver: PipeWire\n",
            &format!("\tDriver: PipeWire\n\tName: {SINK}\n"),
        ),
        base.replace(
            "\tActive Port:",
            "\t\tanalog-output-speaker: Speakers (type: Speaker, priority: 1)\n\tActive Port:",
        ),
        base.replace(
            "\tActive Port: analog-output-speaker",
            "\tActive Port: analog-output-speaker-2",
        )
        .replace("analog-output-speaker-2", "analog-output-speakers"),
    ];
    for sinks in injected {
        assert_ne!(sinks, base);
        assert_eq!(
            route_of(&sinks, &internal_source()),
            Route::Refused(RouteRefusal::SinkUnknown),
            "{sinks}"
        );
    }
    let source = internal_source().replace(
        "\tDescription: Built-in Audio\n",
        "\tDescription: Built-in Audio\n\tActive Port: analog-input-internal-mic\n",
    );
    assert_eq!(
        route_of(&internal_sink(), &source),
        Route::Refused(RouteRefusal::SourceUnknown)
    );
    let name = EndpointName::new(SINK).unwrap();
    let info = find_endpoint(internal_sink().as_bytes(), Direction::Output, &name)
        .unwrap()
        .unwrap();
    assert!(info.active_port_listed && !info.duplicated);
}

/// SAH2: endpoint names are bounded and can never read as an option.
#[test]
fn test_sah2_endpoint_names_are_validated() {
    assert!(EndpointName::new(SINK).is_ok());
    for bad in [
        "",
        "-d",
        "--device=x",
        "a b",
        "a;b",
        "a/b",
        "a\u{e9}",
        &"x".repeat(MAX_ENDPOINT_NAME_LEN + 1),
    ] {
        assert_eq!(EndpointName::new(bad), Err(AudioError::BadOutput), "{bad}");
    }
    assert!(parse_default_name(b"a\nb\n").is_err());
    assert!(parse_default_name(b"\xff").is_err());
    assert_eq!(
        parse_default_name(b"  name.x \n").unwrap().as_str(),
        "name.x"
    );
}

/// SAH2: enumerations are bounded: over-size output refused, over-long lines skipped.
#[test]
fn test_sah2_enumeration_is_bounded() {
    let name = EndpointName::new(SINK).unwrap();
    let huge = vec![b'a'; MAX_LIST_OUTPUT_BYTES + 1];
    assert_eq!(
        find_endpoint(&huge, Direction::Output, &name),
        Err(AudioError::TooLarge)
    );
    let long_line = format!(
        "Sink #1\n\tName: {SINK}\n\t\tdevice.bus = \"{}\"\n\tActive Port: analog-output-speaker\n",
        "p".repeat(2_000)
    );
    let info = find_endpoint(long_line.as_bytes(), Direction::Output, &name)
        .unwrap()
        .unwrap();
    assert_eq!(info.bus, None);
    assert_eq!(classify(&info, Direction::Output), EndpointClass::Unknown);
}

/// SAH3: the route is read with exactly the four read-only `pactl` queries; a failing query is
/// an error (no emission), never a guessed route.
#[test]
fn test_sah3_route_uses_only_read_only_queries() {
    let mut runner = ScriptedRunner::new(vec![
        Ok(format!("{SINK}\n").into_bytes()),
        Ok(format!("{SOURCE}\n").into_bytes()),
        Ok(internal_sink().into_bytes()),
        Ok(internal_source().into_bytes()),
    ]);
    let calls = runner.calls.clone();
    assert!(matches!(read_route(&mut runner), Ok(Route::Internal(_))));
    let calls = calls.lock().unwrap().clone();
    let expected: Vec<(Tool, Vec<String>)> = route_queries()
        .into_iter()
        .map(|args| (Tool::Pactl, args))
        .collect();
    assert_eq!(calls, expected);
    for (_, args) in &calls {
        assert!(matches!(
            args.first().map(String::as_str),
            Some("get-default-sink" | "get-default-source" | "list")
        ));
    }
    let mut failing = ScriptedRunner::new(vec![Err(AudioError::NotFound)]);
    assert_eq!(read_route(&mut failing), Err(AudioError::NotFound));
}
