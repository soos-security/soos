//! SAH4–SAH5: fixed tool paths, the bounded spawner, stream lifetime and the stream arguments.
//! The process tests run only harmless coreutils programs, never an audio tool.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use soos_sonar_helper::audio::{stream_args, STREAM_PROPERTIES};
use soos_sonar_helper::error::AudioError;
use soos_sonar_helper::tools::{
    accept_candidate, candidates, resolve_from, run_query, StreamChildren, Tool,
};

fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| (*w).to_string()).collect()
}

fn tmp() -> PathBuf {
    std::env::temp_dir()
}

/// SAH4: every candidate is an absolute path in a fixed system directory; no bare name, so
/// nothing is ever looked up through `PATH`.
#[test]
fn test_sah4_candidates_are_fixed_absolute_paths() {
    for tool in [Tool::Pactl, Tool::PwCat] {
        let list = candidates(tool);
        assert!(!list.is_empty());
        for path in list {
            assert!(Path::new(path).is_absolute(), "{path}");
            assert!(
                path.starts_with("/usr/bin/")
                    || path.starts_with("/usr/local/bin/")
                    || path.starts_with("/run/current-system/sw/bin/"),
                "{path}"
            );
        }
    }
}

/// SAH4: a candidate is refused when relative, writable by group or others, not executable, or
/// owned by another user.
#[test]
fn test_sah4_candidate_acceptance_rules() {
    let dir = tempfile::tempdir().unwrap();
    let tool = dir.path().join("tool");
    fs::write(&tool, b"#!/bin/sh\n").unwrap();
    let uid = fs::metadata(&tool).unwrap().uid();
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(accept_candidate(&tool, uid));
    assert!(!accept_candidate(&tool, uid.wrapping_add(1)));
    assert!(!accept_candidate(Path::new("tool"), uid));
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o775)).unwrap();
    assert!(!accept_candidate(&tool, uid));
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o757)).unwrap();
    assert!(!accept_candidate(&tool, uid));
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(!accept_candidate(&tool, uid));
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
    let missing = dir.path().join("missing");
    assert_eq!(
        resolve_from(&[missing, tool.clone()], uid),
        Some(tool.clone())
    );
    assert_eq!(resolve_from(&[dir.path().to_path_buf()], uid), None);
}

/// SAH4: a query sees a cleared environment (only `XDG_RUNTIME_DIR`, no `PATH`).
#[test]
fn test_sah4_query_environment_is_cleared() {
    let out = run_query(
        Path::new("/usr/bin/env"),
        &[],
        &tmp(),
        4_096,
        Duration::from_secs(5),
    )
    .unwrap();
    let text = String::from_utf8(out).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 1, "{text}");
    assert!(lines[0].starts_with("XDG_RUNTIME_DIR="), "{text}");
}

/// SAH4: queries are bounded by their output limit, their deadline and their exit status.
#[test]
fn test_sah4_query_bounds() {
    let printf = Path::new("/usr/bin/printf");
    assert_eq!(
        run_query(
            printf,
            &args(&["hello"]),
            &tmp(),
            16,
            Duration::from_secs(5)
        )
        .unwrap(),
        b"hello"
    );
    assert_eq!(
        run_query(printf, &args(&["hello"]), &tmp(), 2, Duration::from_secs(5)),
        Err(AudioError::TooLarge)
    );
    assert_eq!(
        run_query(
            Path::new("/usr/bin/false"),
            &[],
            &tmp(),
            16,
            Duration::from_secs(5)
        ),
        Err(AudioError::Exit)
    );
    let started = Instant::now();
    assert_eq!(
        run_query(
            Path::new("/usr/bin/sleep"),
            &args(&["5"]),
            &tmp(),
            16,
            Duration::from_millis(200)
        ),
        Err(AudioError::Timeout)
    );
    assert!(started.elapsed() < Duration::from_secs(3));
    assert_eq!(
        run_query(
            Path::new("relative"),
            &[],
            &tmp(),
            16,
            Duration::from_secs(1)
        ),
        Err(AudioError::Spawn)
    );
}

/// SAH4: a capture stream converts little-endian `f32`, ends with `EndOfStream`, and every read
/// is bounded by the deadline.
#[test]
fn test_sah4_capture_stream_is_bounded() {
    let head = args(&["-c", "8", "/dev/zero"]);
    let mut stream = StreamChildren::spawn(
        (Path::new("/usr/bin/head"), &head),
        None,
        &tmp(),
        Duration::from_secs(5),
    )
    .unwrap();
    let mut out = [1.0_f32; 2];
    stream.read_samples(&mut out).unwrap();
    assert_eq!(out, [0.0, 0.0]);
    assert_eq!(
        stream.read_samples(&mut out[..1]),
        Err(AudioError::EndOfStream)
    );

    let sleep = args(&["5"]);
    let mut silent = StreamChildren::spawn(
        (Path::new("/usr/bin/sleep"), &sleep),
        None,
        &tmp(),
        Duration::from_millis(200),
    )
    .unwrap();
    let started = Instant::now();
    assert_eq!(silent.read_samples(&mut out), Err(AudioError::Timeout));
    assert!(started.elapsed() < Duration::from_secs(3));
}

/// SAH4: dropping a stream kills and reaps both children at once, and a dead playback child
/// ends the run.
#[test]
fn test_sah4_children_end_with_their_run() {
    let long = args(&["30"]);
    let started = Instant::now();
    let stream = StreamChildren::spawn(
        (Path::new("/usr/bin/sleep"), &long),
        Some((Path::new("/usr/bin/sleep"), &long, vec![0.0; 16])),
        &tmp(),
        Duration::from_secs(1),
    )
    .unwrap();
    drop(stream);
    assert!(started.elapsed() < Duration::from_secs(5));

    let zero = args(&["-c", "4096", "/dev/zero"]);
    let mut stream = StreamChildren::spawn(
        (Path::new("/usr/bin/head"), &zero),
        Some((Path::new("/usr/bin/true"), &[], vec![0.0; 16])),
        &tmp(),
        Duration::from_secs(1),
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let mut out = [0.0_f32; 4];
    assert_eq!(stream.read_samples(&mut out), Err(AudioError::EndOfStream));
}

/// SAH5: stream arguments are raw mono 32-bit float at 48 kHz on the named device, never set a
/// volume, a mute, a port or a default, and pin the stream to its target: no move when it goes
/// away (`node.dont-reconnect`) and no fallback to the default device when it is missing at link
/// time (`node.dont-fallback`). `pw-cat` is the only stream tool (no `pacat` fallback).
#[test]
fn test_sah5_stream_arguments_change_nothing() {
    assert!(STREAM_PROPERTIES.contains("\"node.dont-reconnect\": true"));
    assert!(STREAM_PROPERTIES.contains("\"node.dont-fallback\": true"));
    for playback in [true, false] {
        let list = stream_args(playback, "alsa_output.pci-0.analog-stereo");
        let joined = list.join(" ");
        assert!(joined.contains("48000"), "{joined}");
        assert!(joined.contains("f32"));
        assert!(joined.contains(if playback { "--playback" } else { "--record" }));
        let target = list.iter().position(|a| a == "--target").unwrap();
        assert_eq!(list[target + 1], "alsa_output.pci-0.analog-stereo");
        let properties = list.iter().position(|a| a == "--properties").unwrap();
        assert_eq!(list[properties + 1], STREAM_PROPERTIES);
        for banned in ["volume", "mute", "port", "default", "profile"] {
            assert!(!joined.contains(banned), "{banned} in {joined}");
        }
        assert_eq!(list.last().map(String::as_str), Some("-"));
    }
}
