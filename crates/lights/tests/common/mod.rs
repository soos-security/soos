//! Shared helpers of the `soos-lights` contract (GitHub #743 part 3, spec §3.11).

#![allow(
    dead_code,
    reason = "Shared test fixtures library used conditionally across test modules"
)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "Contractual test helpers utilize direct assertions, unwrap, and indexing"
)]

pub mod blob;
pub mod fake_server;
pub mod fixtures;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use soos_intruder::alarm_signal::{write_alarm_signal, AlarmSignal, ALARM_SIGNAL_FILE_NAME};
use soos_lights::overrides::Overrides;
use soos_lights::{Log, Options};

use fake_server::{FakeServer, Packet};

pub fn uid() -> u32 {
    nix::unistd::getuid().as_raw()
}

/// A 0700 runtime directory.
pub fn runtime_dir() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    fs::set_permissions(d.path(), fs::Permissions::from_mode(0o700)).unwrap();
    d
}

pub fn now_unix_ms() -> u64 {
    u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

/// Options for a fake server: the listener belongs to the test uid.
pub fn options(server: &FakeServer, dir: &tempfile::TempDir) -> Options {
    Options {
        endpoint: server.endpoint(),
        expected_server_uid: uid(),
        reduce_motion: false,
        runtime_dir: dir.path().to_path_buf(),
        uid: uid(),
        overrides: Overrides::default(),
        // Part 3b §3b.8: the per-test temporary directory (0700, unique per test), so the
        // durable base copy never touches the real home.
        state_dir: Some(dir.path().join("soos")),
        // Part 5 §5.10 (L10): the keyboard path is disabled (`bus_socket: None`), so no
        // existing test reaches a bus.
        kbd: soos_lights::kbd::KbdOptions::default(),
    }
}

/// Writes a live v2 signal refreshed now.
pub fn write_live_signal(dir: &tempfile::TempDir) {
    let now = now_unix_ms();
    write_alarm_signal(dir.path(), uid(), &AlarmSignal::flashing(now, now)).unwrap();
}

/// Writes an arbitrary signal value.
pub fn write_signal(dir: &tempfile::TempDir, signal: &AlarmSignal) {
    write_alarm_signal(dir.path(), uid(), signal).unwrap();
}

/// Writes raw bytes as the signal file (0600).
pub fn write_signal_bytes(dir: &tempfile::TempDir, bytes: &[u8]) {
    let path = dir.path().join(ALARM_SIGNAL_FILE_NAME);
    fs::write(&path, bytes).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
}

/// Writes an idle signal.
pub fn write_idle_signal(dir: &tempfile::TempDir) {
    write_alarm_signal(dir.path(), uid(), &AlarmSignal::idle()).unwrap();
}

/// A log that records every line.
#[derive(Debug, Default)]
pub struct RecLog {
    pub lines: Mutex<Vec<(String, String)>>,
}

impl RecLog {
    pub fn all(&self) -> Vec<(String, String)> {
        self.lines.lock().unwrap().clone()
    }

    pub fn warns(&self) -> Vec<String> {
        self.all()
            .into_iter()
            .filter(|(l, _)| l == "WARN")
            .map(|(_, t)| t)
            .collect()
    }

    pub fn count_containing(&self, needle: &str) -> usize {
        self.all()
            .iter()
            .filter(|(_, t)| t.contains(needle))
            .count()
    }
}

impl Log for RecLog {
    fn warn(&self, text: &str) {
        self.lines
            .lock()
            .unwrap()
            .push(("WARN".to_owned(), text.to_owned()));
    }

    fn info(&self, text: &str) {
        self.lines
            .lock()
            .unwrap()
            .push(("INFO".to_owned(), text.to_owned()));
    }
}

/// The `UPDATELEDS` frames of a device, with their arrival time.
pub fn frames(packets: &[Packet], device: u32) -> Vec<(Instant, Vec<u32>)> {
    packets
        .iter()
        .filter(|p| p.device == device)
        .filter_map(|p| p.leds().map(|c| (p.at, c)))
        .collect()
}

/// The all-red or all-black strobe frames of a device: `(time, on)`.
pub fn strobe_frames(packets: &[Packet], device: u32) -> Vec<(Instant, bool)> {
    frames(packets, device)
        .into_iter()
        .filter_map(|(at, c)| {
            if !c.is_empty() && c.iter().all(|x| *x == soos_lights::sdk::codec::RED) {
                Some((at, true))
            } else if !c.is_empty() && c.iter().all(|x| *x == soos_lights::sdk::codec::BLACK) {
                Some((at, false))
            } else {
                None
            }
        })
        .collect()
}

/// The driver frames of a device (Part 3b §3b.8): the [`strobe_frames`] after the device's
/// first `UPDATEMODE` to a non-saving mode (the base-off black frame and the base-off
/// `UPDATEMODE` of a saving mode come before it and never count).
pub fn driver_frames(packets: &[Packet], device: u32) -> Vec<(Instant, bool)> {
    let Some(start) = packets.iter().position(|p| {
        p.device == device
            && p.update_mode(4).is_some_and(|(_, m)| {
                m.flags & soos_lights::sdk::codec::MODE_FLAG_AUTOMATIC_SAVE == 0
            })
    }) else {
        return Vec::new();
    };
    strobe_frames(&packets[start..], device)
}

/// Packets of one id for one device.
pub fn of(packets: &[Packet], device: u32, id: u32) -> Vec<Packet> {
    packets
        .iter()
        .filter(|p| p.device == device && p.id == id)
        .cloned()
        .collect()
}

/// The restorable state of a device: active mode index, active mode record, and the colours
/// when the active mode is per-LED.
pub fn visible_state(
    c: &soos_lights::sdk::codec::Controller,
) -> (usize, soos_lights::sdk::codec::Mode, Option<Vec<u32>>) {
    let mode = c.modes[c.active_mode].clone();
    let colors =
        (mode.color_mode == soos_lights::sdk::codec::MODE_COLORS_PER_LED).then(|| c.colors.clone());
    (c.active_mode, mode, colors)
}

/// Minimum gap between consecutive instants, in ms.
pub fn min_gap_ms(times: &[Instant]) -> u128 {
    times
        .windows(2)
        .map(|w| w[1].duration_since(w[0]).as_millis())
        .min()
        .unwrap_or(u128::MAX)
}
