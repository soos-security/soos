//! Restore record on disk and crash recovery (spec section 8.5, matrix RNG3, RNG15,
//! invariants RNG-S3 and RNG-S3b).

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

use std::fs;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::path::Path;

use common::{
    build, dir_uid, fixture_bytes, internal, original, Rig, ScriptedRunner, INTERNAL_NAME,
};
use soos_ring::mock::{Call, MockSink, Op};
use soos_ring::pipewire::PipewireSink;
use soos_ring::tools::Tool;
use soos_ring::{
    AudioError, Backend, Level, RecoverOutcome, RestoreError, RestoreFile, RestoreRecord, SinkId,
    MAX_RESTORE_FILE_BYTES, RECOVERY_MAX_AGE_S, RESTORE_FILE_NAME, RESTORE_FUTURE_SKEW_S,
};

const NOW: u64 = 1_800_000_000;

fn record(saved: u64) -> RestoreRecord {
    RestoreRecord {
        backend: Backend::PipeWire,
        sink_name: SinkId::new(INTERNAL_NAME).unwrap(),
        level: Level::Uniform { milli: 780 },
        muted: false,
        saved_unix_s: saved,
    }
}

fn file_in(dir: &Path) -> RestoreFile {
    RestoreFile::in_dir(dir.to_path_buf(), dir_uid(dir))
}

fn mock() -> (MockSink, soos_ring::mock::MockHandle) {
    MockSink::new(internal(), vec![internal()], original())
}

fn restore_calls(h: &soos_ring::mock::MockHandle) -> Vec<Call> {
    h.calls()
        .into_iter()
        .filter(|c| matches!(c, Call::Restore { .. }))
        .collect()
}

fn rewrite_json(path: &Path, f: impl FnOnce(&mut serde_json::Value)) {
    let mut v: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    f(&mut v);
    fs::write(path, serde_json::to_vec(&v).unwrap()).unwrap();
}

#[test]
fn test_rng_file_is_0600_and_refuses_symlink() {
    let dir = tempfile::tempdir().unwrap();
    let rf = file_in(dir.path());
    rf.persist(&record(NOW)).unwrap();
    let path = rf.path();
    assert_eq!(path, dir.path().join(RESTORE_FILE_NAME));
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let bytes = fs::read(&path).unwrap();
    assert!(bytes.len() as u64 <= MAX_RESTORE_FILE_BYTES);
    // The record carries the names the spec fixes and never the volatile numeric node id.
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(v["version"], 1);
    assert_eq!(v["backend"], "pipewire");
    assert_eq!(v["sink_name"], INTERNAL_NAME);
    assert_eq!(v["muted"], false);
    assert_eq!(v["saved_unix_s"], NOW);
    assert!(v.get("level").is_some());
    let text = String::from_utf8(bytes).unwrap();
    assert!(
        !text.contains("node_id") && !text.contains("\"id\""),
        "no numeric id: {text}"
    );
    assert_eq!(rf.load(NOW).unwrap(), Some(record(NOW)), "round trip");

    // A symlink in place of the file is refused and removed; nothing is written.
    let target = dir.path().join("elsewhere.json");
    fs::rename(&path, &target).unwrap();
    symlink(&target, &path).unwrap();
    let (mut sink, handle) = mock();
    assert_eq!(rf.recover(&mut sink, NOW), RecoverOutcome::Discarded);
    assert!(restore_calls(&handle).is_empty());
    assert!(
        fs::symlink_metadata(&path).is_err(),
        "the symlink must be removed"
    );
}

#[test]
fn test_rng_persist_refuses_loose_or_foreign_directory() {
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        file_in(dir.path()).persist(&record(NOW)),
        Err(RestoreError::BadDirectory)
    );
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o770)).unwrap();
    assert_eq!(
        file_in(dir.path()).persist(&record(NOW)),
        Err(RestoreError::BadDirectory)
    );
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let foreign = RestoreFile::in_dir(
        dir.path().to_path_buf(),
        dir_uid(dir.path()).wrapping_add(1),
    );
    assert_eq!(
        foreign.persist(&record(NOW)),
        Err(RestoreError::BadDirectory)
    );
    assert!(file_in(dir.path()).persist(&record(NOW)).is_ok());
}

#[test]
fn test_rng_stale_temp_from_crashed_pid_does_not_block_persist() {
    let dir = tempfile::tempdir().unwrap();
    for n in 0..8 {
        fs::write(
            dir.path()
                .join(format!("soos-ring-restore.json.99999.{n}.tmp")),
            b"junk",
        )
        .unwrap();
    }
    let rf = file_in(dir.path());
    rf.persist(&record(NOW)).unwrap();
    rf.persist(&record(NOW + 1)).unwrap();
    assert_eq!(rf.load(NOW + 1).unwrap(), Some(record(NOW + 1)));
    let own_temps = fs::read_dir(dir.path())
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".tmp") && !n.contains(".99999."))
        .count();
    assert_eq!(
        own_temps, 0,
        "a successful persist leaves no temp file behind"
    );
}

#[test]
fn test_rng_orphan_temps_removed() {
    let dir = tempfile::tempdir().unwrap();
    let orphan1 = dir.path().join("soos-ring-restore.json.123.0.tmp");
    let orphan2 = dir.path().join("soos-ring-restore.json.456.17.tmp");
    let unrelated = dir.path().join("pipewire-0.lock");
    let near = dir.path().join("soos-ring-restore.json.bak");
    let other_tmp = dir.path().join("other.tmp");
    for p in [&orphan1, &orphan2, &unrelated, &near, &other_tmp] {
        fs::write(p, b"x").unwrap();
    }
    // A matching directory and a matching symlink are not regular files: left alone.
    let dir_named = dir.path().join("soos-ring-restore.json.5.0.tmp");
    fs::create_dir(&dir_named).unwrap();
    let link_named = dir.path().join("soos-ring-restore.json.6.0.tmp");
    symlink(&unrelated, &link_named).unwrap();
    let (mut sink, handle) = mock();
    assert_eq!(
        file_in(dir.path()).recover(&mut sink, NOW),
        RecoverOutcome::NoFile
    );
    assert!(
        !orphan1.exists() && !orphan2.exists(),
        "orphan temp files are deleted"
    );
    assert!(
        unrelated.exists() && near.exists() && other_tmp.exists(),
        "nothing else is touched"
    );
    assert!(dir_named.is_dir());
    assert!(fs::symlink_metadata(&link_named).is_ok());
    assert!(restore_calls(&handle).is_empty());
}

#[test]
fn test_rng_recover_restores_fresh_file() {
    let dir = tempfile::tempdir().unwrap();
    let rf = file_in(dir.path());
    rf.persist(&record(NOW - 10)).unwrap();
    let (mut sink, handle) = mock();
    assert_eq!(rf.recover(&mut sink, NOW), RecoverOutcome::Restored);
    assert_eq!(
        restore_calls(&handle),
        vec![Call::Restore {
            sink: INTERNAL_NAME.into(),
            level: Level::Uniform { milli: 780 },
            muted: false
        }]
    );
    assert!(
        !rf.path().exists(),
        "the file is deleted after a successful restore"
    );
    assert_eq!(rf.recover(&mut sink, NOW), RecoverOutcome::NoFile);
}

#[test]
fn test_rng_recover_discards_old_or_malformed_file() {
    type Corrupt = Box<dyn Fn(&Path)>;
    let cases: Vec<(&str, Corrupt)> = vec![
        (
            "muted as a string",
            Box::new(|p| rewrite_json(p, |v| v["muted"] = "false".into())),
        ),
        (
            "unknown extra field",
            Box::new(|p| rewrite_json(p, |v| v["extra"] = 1.into())),
        ),
        (
            "sink_name with NUL",
            Box::new(|p| rewrite_json(p, |v| v["sink_name"] = "a\u{0}b".into())),
        ),
        (
            "sink_name with a space",
            Box::new(|p| rewrite_json(p, |v| v["sink_name"] = "a b".into())),
        ),
        (
            "sink_name non-ASCII",
            Box::new(|p| rewrite_json(p, |v| v["sink_name"] = "caf\u{e9}".into())),
        ),
        (
            "saved_unix_s u64::MAX",
            Box::new(|p| rewrite_json(p, |v| v["saved_unix_s"] = u64::MAX.into())),
        ),
        (
            "saved_unix_s zero",
            Box::new(|p| rewrite_json(p, |v| v["saved_unix_s"] = 0.into())),
        ),
        (
            "saved_unix_s negative",
            Box::new(|p| rewrite_json(p, |v| v["saved_unix_s"] = (-5).into())),
        ),
        (
            "garbage",
            Box::new(|p| fs::write(p, b"not json at all").unwrap()),
        ),
        ("empty", Box::new(|p| fs::write(p, b"").unwrap())),
        ("json null", Box::new(|p| fs::write(p, b"null").unwrap())),
        (
            "version 2",
            Box::new(|p| rewrite_json(p, |v| v["version"] = 2.into())),
        ),
        (
            "version missing",
            Box::new(|p| {
                rewrite_json(p, |v| {
                    v.as_object_mut().unwrap().remove("version");
                })
            }),
        ),
        (
            "sink_name missing",
            Box::new(|p| {
                rewrite_json(p, |v| {
                    v.as_object_mut().unwrap().remove("sink_name");
                })
            }),
        ),
        (
            "hostile sink_name",
            Box::new(|p| rewrite_json(p, |v| v["sink_name"] = "-evil;x".into())),
        ),
        (
            "unknown backend",
            Box::new(|p| rewrite_json(p, |v| v["backend"] = "alsa".into())),
        ),
        (
            "saved time as string",
            Box::new(|p| rewrite_json(p, |v| v["saved_unix_s"] = "now".into())),
        ),
        (
            "older than an hour",
            Box::new(|p| {
                rewrite_json(p, |v| {
                    v["saved_unix_s"] = (NOW - RECOVERY_MAX_AGE_S - 1).into()
                })
            }),
        ),
        (
            "oversize",
            Box::new(|p| {
                let pad = " ".repeat(usize::try_from(MAX_RESTORE_FILE_BYTES).unwrap());
                let mut bytes = fs::read(p).unwrap();
                bytes.extend_from_slice(pad.as_bytes());
                fs::write(p, bytes).unwrap();
            }),
        ),
    ];
    for (name, corrupt) in cases {
        let dir = tempfile::tempdir().unwrap();
        let rf = file_in(dir.path());
        rf.persist(&record(NOW - 5)).unwrap();
        corrupt(&rf.path());
        let (mut sink, handle) = mock();
        assert_eq!(
            rf.recover(&mut sink, NOW),
            RecoverOutcome::Discarded,
            "case {name}"
        );
        assert!(
            restore_calls(&handle).is_empty(),
            "case {name}: nothing may be written"
        );
        assert!(
            !rf.path().exists(),
            "case {name}: the stale file is removed"
        );
    }
}

#[test]
fn test_rng_recover_discards_future_and_too_old_saved_time() {
    // (saved_unix_s, restored?) around the window [now - 3600, now + 60].
    let table = [
        (NOW - RECOVERY_MAX_AGE_S, true),
        (NOW - RECOVERY_MAX_AGE_S - 1, false),
        (NOW, true),
        (NOW + RESTORE_FUTURE_SKEW_S, true),
        (NOW + RESTORE_FUTURE_SKEW_S + 1, false),
        (NOW + 86_400, false),
        (0, false),
    ];
    for (saved, restored) in table {
        let dir = tempfile::tempdir().unwrap();
        let rf = file_in(dir.path());
        rf.persist(&record(saved)).unwrap();
        let (mut sink, handle) = mock();
        let outcome = rf.recover(&mut sink, NOW);
        let expected = if restored {
            RecoverOutcome::Restored
        } else {
            RecoverOutcome::Discarded
        };
        assert_eq!(outcome, expected, "saved {saved} against now {NOW}");
        assert_eq!(
            restore_calls(&handle).len(),
            usize::from(restored),
            "saved {saved}"
        );
    }
}

#[test]
fn test_rng_recover_rejects_foreign_uid_symlink_and_loose_mode() {
    // Loose mode on the file.
    let dir = tempfile::tempdir().unwrap();
    let rf = file_in(dir.path());
    rf.persist(&record(NOW)).unwrap();
    fs::set_permissions(rf.path(), fs::Permissions::from_mode(0o644)).unwrap();
    let (mut sink, handle) = mock();
    assert_eq!(
        rf.recover(&mut sink, NOW),
        RecoverOutcome::Discarded,
        "mode 0644"
    );
    assert!(restore_calls(&handle).is_empty());

    // Foreign owner: the recoverer expects another uid than the file owner.
    let dir = tempfile::tempdir().unwrap();
    let rf = file_in(dir.path());
    rf.persist(&record(NOW)).unwrap();
    let foreign = RestoreFile::in_dir(
        dir.path().to_path_buf(),
        dir_uid(dir.path()).wrapping_add(1),
    );
    let (mut sink, handle) = mock();
    assert_ne!(
        foreign.recover(&mut sink, NOW),
        RecoverOutcome::Restored,
        "foreign uid"
    );
    assert!(restore_calls(&handle).is_empty());
    assert_eq!(
        fs::metadata(rf.path()).map(|m| m.uid()).unwrap_or(0),
        dir_uid(dir.path())
    );

    // A directory that other users can write to is not trusted either.
    let dir = tempfile::tempdir().unwrap();
    let rf = file_in(dir.path());
    rf.persist(&record(NOW)).unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o777)).unwrap();
    let (mut sink, handle) = mock();
    assert_ne!(
        rf.recover(&mut sink, NOW),
        RecoverOutcome::Restored,
        "world-writable runtime dir"
    );
    assert!(restore_calls(&handle).is_empty());
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn test_rng_recover_keeps_file_when_restore_fails() {
    let dir = tempfile::tempdir().unwrap();
    let rf = file_in(dir.path());
    rf.persist(&record(NOW)).unwrap();
    let (mut sink, handle) = mock();
    handle.fail_always(Op::Restore, AudioError::Exit(1));
    assert_eq!(rf.recover(&mut sink, NOW), RecoverOutcome::KeptForRetry);
    assert!(
        rf.path().exists(),
        "kept, so the next start answers RestorePending"
    );
}

// ---- recovery by NAME through the PipeWire adapter (finding 5) -----------------------------

fn dump_with(entries: &[(u32, &str, &str)]) -> Vec<u8> {
    let nodes: Vec<String> = entries
        .iter()
        .map(|(id, name, class)| format!(
            "{{\"id\":{id},\"type\":\"PipeWire:Interface:Node\",\"info\":{{\"props\":{{\"media.class\":\"{class}\",\"node.name\":\"{name}\",\"device.bus\":\"pci\",\"device.profile.name\":\"analog-stereo\"}}}}}}"
        ))
        .collect();
    format!("[{}]", nodes.join(",")).into_bytes()
}

/// A scripted PipeWire: `pw-dump` answers `dump` (or fails), `wpctl inspect <id|default>` answers
/// from `nodes` (id, name, class), writes succeed.
fn pw_runner(
    dump: Option<Vec<u8>>,
    nodes: Vec<(String, String, String)>,
) -> (PipewireSink, common::CallLog) {
    let (runner, calls) = ScriptedRunner::new(move |tool, args| match tool {
        Tool::PwDump => dump.clone().ok_or(AudioError::NotFound),
        Tool::Wpctl if args.first().map(String::as_str) == Some("inspect") => {
            let key = args.get(1).cloned().unwrap_or_default();
            nodes
                .iter()
                .find(|(k, _, _)| *k == key)
                .map(|(k, name, class)| {
                    let id = if k.starts_with('@') { "89" } else { k.as_str() };
                    format!("id {id}, type PipeWire:Interface:Node\n  * media.class = \"{class}\"\n  * node.name = \"{name}\"\n").into_bytes()
                })
                .ok_or(AudioError::Exit(1))
        }
        Tool::Wpctl => Ok(Vec::new()),
        _ => Err(AudioError::NotFound),
    });
    (PipewireSink::with_runner(Box::new(runner)), calls)
}

fn writes(calls: &common::CallLog) -> Vec<Vec<String>> {
    calls
        .lock()
        .unwrap()
        .iter()
        .map(|(_, a)| a.clone())
        .filter(|a| a.first().is_some_and(|f| f.starts_with("set-")))
        .collect()
}

#[test]
fn test_rng_recover_re_resolves_changed_node_id() {
    // The file was written when the sink was node 89; the server restarted and it is node 120.
    let dir = tempfile::tempdir().unwrap();
    let rf = file_in(dir.path());
    rf.persist(&record(NOW)).unwrap();
    let (mut sink, calls) = pw_runner(
        Some(dump_with(&[
            (120, INTERNAL_NAME, "Audio/Sink"),
            (121, "other", "Audio/Sink"),
        ])),
        vec![("120".into(), INTERNAL_NAME.into(), "Audio/Sink".into())],
    );
    assert_eq!(rf.recover(&mut sink, NOW), RecoverOutcome::Restored);
    let w = writes(&calls);
    assert!(
        w.iter()
            .any(|a| a.get(1).map(String::as_str) == Some("120")),
        "writes go to the new id: {w:?}"
    );
    assert!(
        w.iter()
            .all(|a| a.get(1).map(String::as_str) == Some("120")),
        "never to the stale id: {w:?}"
    );
    assert!(!w.is_empty());
}

#[test]
fn test_rng_recover_discards_when_sink_missing() {
    let dir = tempfile::tempdir().unwrap();
    let rf = file_in(dir.path());
    rf.persist(&record(NOW)).unwrap();
    let (mut sink, calls) = pw_runner(
        Some(dump_with(&[(121, "some.other.sink", "Audio/Sink")])),
        vec![],
    );
    assert_eq!(rf.recover(&mut sink, NOW), RecoverOutcome::Discarded);
    assert!(
        writes(&calls).is_empty(),
        "nothing is written for a sink that is gone"
    );
    assert!(!rf.path().exists());
}

#[test]
fn test_rng_recover_discards_when_name_is_now_a_source() {
    let dir = tempfile::tempdir().unwrap();
    let rf = file_in(dir.path());
    rf.persist(&record(NOW)).unwrap();
    let (mut sink, calls) = pw_runner(
        Some(dump_with(&[(61, INTERNAL_NAME, "Audio/Source")])),
        vec![],
    );
    assert_eq!(rf.recover(&mut sink, NOW), RecoverOutcome::Discarded);
    assert!(
        writes(&calls).is_empty(),
        "the name now belongs to a source: no write"
    );
}

#[test]
fn test_rng_recover_without_pw_dump_uses_default_only_if_name_matches() {
    // pw-dump is not installed: the fallback is the default sink, only when its name matches.
    let dump = || None;
    let default_key = "@DEFAULT_AUDIO_SINK@".to_string();

    let dir = tempfile::tempdir().unwrap();
    let rf = file_in(dir.path());
    rf.persist(&record(NOW)).unwrap();
    let (mut sink, calls) = pw_runner(
        dump(),
        vec![
            (
                default_key.clone(),
                INTERNAL_NAME.into(),
                "Audio/Sink".into(),
            ),
            ("89".into(), INTERNAL_NAME.into(), "Audio/Sink".into()),
        ],
    );
    assert_eq!(
        rf.recover(&mut sink, NOW),
        RecoverOutcome::Restored,
        "default has the recorded name"
    );
    assert!(!writes(&calls).is_empty());

    for (label, name, class) in [
        ("different default", "alsa_output.some-other", "Audio/Sink"),
        ("default is now a source", INTERNAL_NAME, "Audio/Source"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let rf = file_in(dir.path());
        rf.persist(&record(NOW)).unwrap();
        let (mut sink, calls) = pw_runner(
            dump(),
            vec![(default_key.clone(), name.into(), class.into())],
        );
        assert_eq!(
            rf.recover(&mut sink, NOW),
            RecoverOutcome::Discarded,
            "{label}"
        );
        assert!(writes(&calls).is_empty(), "{label}: nothing is written");
    }
}

#[test]
fn test_rng_recover_fixture_dump_of_the_owner_host() {
    // The recorded dump of the owner's host lists the internal card as node 89.
    let dir = tempfile::tempdir().unwrap();
    let rf = file_in(dir.path());
    rf.persist(&record(NOW)).unwrap();
    let (mut sink, calls) = pw_runner(
        Some(fixture_bytes("pw_dump_owner.json")),
        vec![("89".into(), INTERNAL_NAME.into(), "Audio/Sink".into())],
    );
    assert_eq!(rf.recover(&mut sink, NOW), RecoverOutcome::Restored);
    assert!(writes(&calls)
        .iter()
        .all(|a| a.get(1).map(String::as_str) == Some("89")));
}

// ---- ordering inside a ring: the record exists before the first mutation -------------------

#[test]
fn test_rng_file_written_before_force_level() {
    use std::sync::{Arc, Mutex};
    let rig: Rig = build(internal(), vec![internal()]);
    let path = rig.restore.path();
    let seen = Arc::new(Mutex::new(Vec::<(&'static str, bool)>::new()));
    for (label, op) in [("snapshot", Op::Snapshot), ("force_level", Op::ForceLevel)] {
        let (path, seen) = (path.clone(), Arc::clone(&seen));
        rig.handle.set_hook(op, move || {
            seen.lock().unwrap().push((label, path.exists()))
        });
    }
    rig.start_ok(100, 30);
    let seen = seen.lock().unwrap().clone();
    assert_eq!(
        seen,
        vec![("snapshot", false), ("force_level", true)],
        "the snapshot is taken first, persisted, and only then is the level forced"
    );
    let calls = rig.calls();
    let snap = calls
        .iter()
        .position(|c| matches!(c, Call::Snapshot(_)))
        .unwrap();
    let force = calls
        .iter()
        .position(|c| matches!(c, Call::ForceLevel(..)))
        .unwrap();
    assert!(snap < force);
    assert!(
        rig.restore.path().exists(),
        "the record stays on disk while ringing"
    );
}

/// T-3 (audit constraint 16): a level outside the bounds is never written back. The record is
/// produced through `persist` so the test does not depend on the JSON shape of `Level`; a
/// writer that refuses such a record is also correct.
#[test]
fn test_rng_recover_discards_out_of_bounds_levels() {
    use soos_ring::{MAX_CHANNELS, MAX_LEVEL_MILLI};
    // Baseline: a valid record round-trips (so a refusal below is about the level).
    let dir = tempfile::tempdir().unwrap();
    let rf = file_in(dir.path());
    rf.persist(&record(NOW)).unwrap();
    assert!(rf.load(NOW).unwrap().is_some());
    let bad: Vec<(&str, Level)> = vec![
        (
            "above MAX_LEVEL_MILLI",
            Level::Uniform {
                milli: MAX_LEVEL_MILLI + 1,
            },
        ),
        ("u32::MAX", Level::Uniform { milli: u32::MAX }),
        (
            "too many channels",
            Level::PerChannel(vec![100; MAX_CHANNELS + 1]),
        ),
        ("no channel", Level::PerChannel(Vec::new())),
        (
            "channel above max",
            Level::PerChannel(vec![MAX_LEVEL_MILLI + 1]),
        ),
    ];
    for (label, level) in bad {
        let dir = tempfile::tempdir().unwrap();
        let rf = file_in(dir.path());
        let mut r = record(NOW);
        r.level = level;
        if rf.persist(&r).is_err() {
            continue;
        }
        let (mut sink, handle) = mock();
        assert_eq!(
            rf.recover(&mut sink, NOW),
            RecoverOutcome::Discarded,
            "{label}"
        );
        assert!(
            restore_calls(&handle).is_empty(),
            "{label}: nothing is written"
        );
    }
}

/// T-3: the extreme wall-clock values never panic (checked arithmetic around `now`).
#[test]
fn test_rng_recover_extreme_now_does_not_panic() {
    for now in [0, 1, 3_599, 3_600, u64::MAX - 1, u64::MAX] {
        let dir = tempfile::tempdir().unwrap();
        let rf = file_in(dir.path());
        rf.persist(&record(now)).unwrap();
        let (mut sink, _handle) = mock();
        let _ = rf.recover(&mut sink, now);
        let dir = tempfile::tempdir().unwrap();
        let rf = file_in(dir.path());
        rf.persist(&record(u64::MAX)).unwrap();
        let _ = rf.recover(&mut sink, now);
    }
}

/// Runs `f` on a thread and fails instead of hanging.
fn bounded<T: Send + 'static>(what: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(std::time::Duration::from_secs(10))
        .unwrap_or_else(|_| panic!("{what} hung"))
}

/// T-4 (constraint 15): a socket or a directory in place of the file is discarded without being
/// opened (a FIFO or socket must never block recovery) and nothing is written.
#[test]
fn test_rng_recover_socket_or_directory_at_the_path_is_discarded() {
    for kind in ["socket", "directory", "fifo-like regular dir"] {
        let dir = tempfile::tempdir().unwrap();
        let rf = file_in(dir.path());
        let path = rf.path();
        let _listener = match kind {
            "socket" => Some(std::os::unix::net::UnixListener::bind(&path).unwrap()),
            _ => {
                fs::create_dir(&path).unwrap();
                None
            }
        };
        let (mut sink, handle) = mock();
        let outcome = bounded(kind, move || rf.recover(&mut sink, NOW));
        assert_eq!(outcome, RecoverOutcome::Discarded, "{kind}");
        assert!(restore_calls(&handle).is_empty(), "{kind}");
    }
}

/// T-4 (constraint 17): orphan cleanup deletes only `soos-ring-restore.json.<digits>.<digits>.tmp`
/// regular files of the expected uid and leaves every lookalike alone.
#[test]
fn test_rng_orphan_cleanup_leaves_lookalikes_symlinks_and_foreign_files() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("soos-ring-restore.json.77.1.tmp");
    let lookalikes = [
        "soos-ring-restore.json.tmp",
        "soos-ring-restore.json.abc.def.tmp",
        "soos-ring-restore.json.1.tmp",
        "soos-ring-restore.json.1.2.3.tmp",
        "soos-ring-restore.json.1.2.tmp.bak",
        "xsoos-ring-restore.json.1.2.tmp",
        "soos-ring-restore.json..tmp",
    ];
    fs::write(&real, b"x").unwrap();
    for name in lookalikes {
        fs::write(dir.path().join(name), b"x").unwrap();
    }
    let target = dir.path().join("target");
    fs::write(&target, b"x").unwrap();
    let link = dir.path().join("soos-ring-restore.json.88.1.tmp");
    symlink(&target, &link).unwrap();
    let sub = dir.path().join("soos-ring-restore.json.99.1.tmp");
    fs::create_dir(&sub).unwrap();
    let (mut sink, _h) = mock();
    let _ = file_in(dir.path()).recover(&mut sink, NOW);
    assert!(!real.exists(), "the real orphan is removed");
    for name in lookalikes {
        assert!(dir.path().join(name).exists(), "{name} must be left alone");
    }
    assert!(
        fs::symlink_metadata(&link).is_ok(),
        "a symlink is never followed or removed"
    );
    assert!(target.exists() && sub.is_dir());

    // A recoverer that expects another uid owns none of these files: nothing is deleted.
    let dir = tempfile::tempdir().unwrap();
    let orphan = dir.path().join("soos-ring-restore.json.5.5.tmp");
    fs::write(&orphan, b"x").unwrap();
    let foreign = RestoreFile::in_dir(
        dir.path().to_path_buf(),
        dir_uid(dir.path()).wrapping_add(1),
    );
    let (mut sink, _h) = mock();
    let _ = foreign.recover(&mut sink, NOW);
    assert!(orphan.exists(), "a file of another uid is left alone");
}
