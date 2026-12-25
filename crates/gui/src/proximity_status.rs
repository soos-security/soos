//! Proximity state rows of the Live Inspection telemetry card (GitHub #682 last code slice, spec
//! `AI/architect_spec_proximity_gui_status.md`).
//!
//! The daemon writes `/run/soos/proximity-status` (`root:soos 0640`, enums only) while the
//! proximity gate or the walk-away lock is enabled. This module reads it, bounded and without
//! following a symlink or blocking on a FIFO, at most every [`PROXIMITY_POLL_INTERVAL`], and turns
//! it into two rows: the phone (pairing and state) and the gate. The words are those of the soos
//! app (`Docs/UI_DESIGN.md`); nothing here shows an address, a key or a signal value.

#![forbid(unsafe_code)]

use std::fs::OpenOptions;
use std::io::{ErrorKind, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use soos_proximity::{
    decode_status, gate_view, AdapterHealth, GateMode, GateView, IgnoreReason, PairingState,
    ProximityState, RefuseReason, RuntimeStatus, MAX_STATUS_LEN,
};

/// Runtime directory of the daemon (next to `daemon.sock`).
pub const PROXIMITY_RUNTIME_DIR: &str = "/run/soos";
/// Status file name; equals `soos_daemon::proximity::STATUS_FILE`.
pub const PROXIMITY_STATUS_FILE: &str = "proximity-status";
/// Shortest delay between two reads of the status file.
pub const PROXIMITY_POLL_INTERVAL: Duration = Duration::from_secs(2);

/// What the status file says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProximityView {
    /// No file: the proximity gate and the walk-away lock are off, or the daemon is stopped.
    Off,
    /// Permission denied. [`read_proximity_view`] never returns it (a denied read is
    /// [`ProximityView::Off`]: outside the socket group `/run/soos` itself is closed, so the
    /// feature cannot be told apart from absent); kept for a caller that knows the file exists.
    Unreadable,
    /// Not a status record this version understands (or not a regular file).
    Invalid,
    /// The daemon's current view.
    Running(RuntimeStatus),
}

/// The colour class of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowTone {
    /// Nothing to report (off, unknown).
    Muted,
    /// The gate lets face and presence through.
    Good,
    /// The gate is ignored: face and presence work without the phone.
    Warning,
    /// The gate refuses (or the pairing is invalid).
    Bad,
}

/// One row of the Analysis card: a state of the service that concerns the person now. Fixed texts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusRow {
    /// What it is about.
    pub label: &'static str,
    /// Its state, short.
    pub value: &'static str,
    /// What it means, in the tooltip and for assistive tools; empty when `value` says it all.
    pub note: &'static str,
    /// Colour class.
    pub tone: RowTone,
}

/// Note of a state that this account may not read.
pub const NOTE_NO_ACCESS: &str = "This account cannot read it.";
/// Note of a state that could not be understood.
pub const NOTE_INVALID: &str = "What the service wrote could not be understood.";

/// Reads `<dir>/proximity-status`: `O_NOFOLLOW`, `O_NONBLOCK`, regular file only, at most
/// `MAX_STATUS_LEN + 1` bytes. A missing file and a denied read (`EACCES` on the file or on
/// `/run/soos` for a user outside the socket group) are both [`ProximityView::Off`]: no row.
#[must_use]
pub fn read_proximity_view(dir: &Path) -> ProximityView {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_CLOEXEC | nix::libc::O_NONBLOCK)
        .open(dir.join(PROXIMITY_STATUS_FILE))
    {
        Ok(file) => file,
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::NotFound | ErrorKind::PermissionDenied
            ) =>
        {
            return ProximityView::Off
        }
        Err(_) => return ProximityView::Invalid,
    };
    if !file.metadata().is_ok_and(|m| m.file_type().is_file()) {
        return ProximityView::Invalid;
    }
    let limit = u64::try_from(MAX_STATUS_LEN).unwrap_or(u64::MAX);
    let mut bytes = Vec::with_capacity(MAX_STATUS_LEN);
    if file
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .is_err()
    {
        return ProximityView::Invalid;
    }
    decode_status(&bytes).map_or(ProximityView::Invalid, ProximityView::Running)
}

/// The two rows of `view`: the phone, and whether it is needed to unlock.
#[must_use]
pub fn proximity_rows(view: ProximityView) -> [StatusRow; 2] {
    let (phone, gate) = match view {
        ProximityView::Off => (
            ("Not in use", "", RowTone::Muted),
            ("No", "", RowTone::Muted),
        ),
        ProximityView::Unreadable => {
            let row = ("Not known", NOTE_NO_ACCESS, RowTone::Muted);
            (row, row)
        }
        ProximityView::Invalid => {
            let row = ("Not known", NOTE_INVALID, RowTone::Muted);
            (row, row)
        }
        ProximityView::Running(status) => (phone_words(&status), gate_words(&status)),
    };
    let row = |label, (value, note, tone)| StatusRow {
        label,
        value,
        note,
        tone,
    };
    [
        row("Nearby phone", phone),
        row("Phone needed to unlock", gate),
    ]
}

type Words = (&'static str, &'static str, RowTone);

fn phone_words(status: &RuntimeStatus) -> Words {
    let (value, note) = match (status.pairing, status.adapter, status.state) {
        (PairingState::NotPaired, ..) => ("Not paired", ""),
        (PairingState::Invalid, ..) => {
            return (
                "Pairing not valid",
                "Pair the phone again: Settings, Phone.",
                RowTone::Bad,
            )
        }
        (_, AdapterHealth::Off, _) => ("Bluetooth is off", "The phone is paired."),
        (_, AdapterHealth::Missing, _) => ("No Bluetooth adapter", "The phone is paired."),
        (_, AdapterHealth::Broken, _) => ("Bluetooth error", "The phone is paired."),
        (_, _, ProximityState::Near) => ("Near", ""),
        (_, _, ProximityState::Uncertain) => (
            "Not detected",
            "The phone is paired. Its signal is weak, or soos has just started.",
        ),
        (_, _, ProximityState::Away) => ("Away", "The phone is paired."),
    };
    (value, note, RowTone::Muted)
}

fn gate_words(status: &RuntimeStatus) -> Words {
    /// The phone is not asked for: what that means.
    const WITHOUT: &str = "Your face unlocks without the phone.";
    let needed = if status.gate == GateMode::PresenceOnly {
        "Needed only to unlock when you arrive. The password always works."
    } else {
        "Needed each time your face unlocks this PC. The password always works."
    };
    match gate_view(status) {
        GateView::Off => ("No", "", RowTone::Muted),
        GateView::Open => ("Yes, phone near", needed, RowTone::Good),
        GateView::Ignored(reason) => {
            let value = match reason {
                IgnoreReason::AdapterOff => "Ignored: Bluetooth is off",
                IgnoreReason::AdapterMissing => "Ignored: no Bluetooth adapter",
                IgnoreReason::AdapterBroken => "Ignored: Bluetooth error",
                IgnoreReason::NotPaired => "Ignored: no phone paired",
            };
            (value, WITHOUT, RowTone::Warning)
        }
        GateView::Closed(reason) => {
            let value = match reason {
                RefuseReason::Away => "Yes, phone away",
                RefuseReason::Uncertain => "Yes, phone not detected",
                RefuseReason::PairingInvalid => "Yes, pairing not valid",
            };
            (value, needed, RowTone::Bad)
        }
    }
}

/// The rows the card shows: none while the feature is off (no status file), so a PC without a
/// proximity gate or walk-away lock shows no proximity row at all.
#[must_use]
pub fn shown_rows(view: ProximityView) -> Option<[StatusRow; 2]> {
    (view != ProximityView::Off).then(|| proximity_rows(view))
}

/// Rereads the status file at most every [`PROXIMITY_POLL_INTERVAL`] (one bounded tmpfs read).
#[derive(Debug)]
pub struct ProximityPoll {
    /// `None`: never reads (README capture).
    dir: Option<PathBuf>,
    last: Option<Instant>,
    view: ProximityView,
}

impl ProximityPoll {
    /// A poll of `dir`; performs no I/O.
    #[must_use]
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir: Some(dir),
            last: None,
            view: ProximityView::Off,
        }
    }

    /// A poll that never reads and always answers [`ProximityView::Off`] (synthetic captures).
    #[must_use]
    pub fn disabled() -> Self {
        Self {
            dir: None,
            last: None,
            view: ProximityView::Off,
        }
    }

    /// The view at `now`, read again when the last read is older than the interval.
    pub fn view_at(&mut self, now: Instant) -> ProximityView {
        let Some(dir) = self.dir.as_deref() else {
            return ProximityView::Off;
        };
        let due = self
            .last
            .is_none_or(|at| now.saturating_duration_since(at) >= PROXIMITY_POLL_INTERVAL);
        if due {
            self.view = read_proximity_view(dir);
            self.last = Some(now);
        }
        self.view
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "unit test")]
mod tests {
    use super::*;
    use soos_proximity::{encode_status, AdapterHealth, GateMode, ProximityState};

    fn status(
        pairing: PairingState,
        state: ProximityState,
        adapter: AdapterHealth,
    ) -> RuntimeStatus {
        RuntimeStatus {
            gate: GateMode::FaceAndPresence,
            walk_away: true,
            pairing,
            state,
            adapter,
        }
    }

    /// PXY45: missing is off; a record is read; garbage, oversize, a symlink, a directory and a
    /// FIFO are invalid (never followed, never blocking).
    #[test]
    fn test_pxy45_read_proximity_view() {
        let temp = tempfile::tempdir().unwrap();
        assert_eq!(read_proximity_view(temp.path()), ProximityView::Off);
        let s = status(
            PairingState::Paired,
            ProximityState::Near,
            AdapterHealth::Working,
        );
        let file = temp.path().join(PROXIMITY_STATUS_FILE);
        std::fs::write(&file, encode_status(&s)).unwrap();
        assert_eq!(read_proximity_view(temp.path()), ProximityView::Running(s));
        std::fs::write(&file, "garbage\n").unwrap();
        assert_eq!(read_proximity_view(temp.path()), ProximityView::Invalid);
        std::fs::write(&file, vec![b'a'; MAX_STATUS_LEN + 1]).unwrap();
        assert_eq!(read_proximity_view(temp.path()), ProximityView::Invalid);
        std::fs::remove_file(&file).unwrap();
        let target = temp.path().join("real");
        std::fs::write(&target, encode_status(&s)).unwrap();
        std::os::unix::fs::symlink(&target, &file).unwrap();
        assert_eq!(read_proximity_view(temp.path()), ProximityView::Invalid);
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert_eq!(read_proximity_view(temp.path()), ProximityView::Invalid);
        std::fs::remove_dir(&file).unwrap();
        nix::unistd::mkfifo(&file, nix::sys::stat::Mode::from_bits_truncate(0o600)).unwrap();
        assert_eq!(read_proximity_view(temp.path()), ProximityView::Invalid);
    }

    /// PXY45: the rows for every view; an ignored gate is a warning, a closed one bad, an open
    /// one good; no digit (no address, key or signal value) in any row.
    #[test]
    fn test_pxy45_rows() {
        let off = proximity_rows(ProximityView::Off);
        assert_eq!(off[0].value, "Not in use");
        assert_eq!(off[1].value, "No");
        let near = proximity_rows(ProximityView::Running(status(
            PairingState::Paired,
            ProximityState::Near,
            AdapterHealth::Working,
        )));
        assert_eq!(near[0].label, "Nearby phone");
        assert_eq!(near[0].value, "Near");
        assert_eq!(near[1].label, "Phone needed to unlock");
        assert_eq!(near[1].value, "Yes, phone near");
        assert_eq!(near[1].tone, RowTone::Good);
        let ignored = proximity_rows(ProximityView::Running(status(
            PairingState::Paired,
            ProximityState::Uncertain,
            AdapterHealth::Off,
        )));
        assert_eq!(ignored[0].value, "Bluetooth is off");
        assert_eq!(ignored[1].value, "Ignored: Bluetooth is off");
        assert_eq!(ignored[1].note, "Your face unlocks without the phone.");
        assert_eq!(ignored[1].tone, RowTone::Warning);
        let away = proximity_rows(ProximityView::Running(status(
            PairingState::Paired,
            ProximityState::Away,
            AdapterHealth::Working,
        )));
        assert_eq!(away[0].value, "Away");
        assert_eq!(away[1].value, "Yes, phone away");
        assert_eq!(away[1].tone, RowTone::Bad);
        let unpaired = proximity_rows(ProximityView::Running(status(
            PairingState::NotPaired,
            ProximityState::Uncertain,
            AdapterHealth::Unknown,
        )));
        assert_eq!(unpaired[0].value, "Not paired");
        assert_eq!(unpaired[1].value, "Ignored: no phone paired");
        let invalid = proximity_rows(ProximityView::Running(status(
            PairingState::Invalid,
            ProximityState::Uncertain,
            AdapterHealth::Unknown,
        )));
        assert_eq!(invalid[0].value, "Pairing not valid");
        assert_eq!(invalid[0].tone, RowTone::Bad);
        assert_eq!(invalid[1].value, "Yes, pairing not valid");
        for view in [ProximityView::Unreadable, ProximityView::Invalid] {
            let [phone, gate] = proximity_rows(view);
            assert_eq!([phone.value, gate.value], ["Not known"; 2]);
            assert!(!phone.note.is_empty() && !gate.note.is_empty());
        }
        for rows in [off, near, ignored, away, unpaired, invalid] {
            for row in rows {
                let words = format!("{}{}", row.value, row.note);
                assert!(!words.chars().any(|c| c.is_ascii_digit()), "{row:?}");
            }
        }
    }

    /// PXY45: nothing is shown while the feature is off; every other view shows both rows.
    #[test]
    fn test_pxy45_rows_hidden_while_off() {
        assert!(shown_rows(ProximityView::Off).is_none());
        assert!(shown_rows(ProximityView::Unreadable).is_some());
        assert!(shown_rows(ProximityView::Invalid).is_some());
        let s = status(
            PairingState::NotPaired,
            ProximityState::Uncertain,
            AdapterHealth::Unknown,
        );
        assert!(shown_rows(ProximityView::Running(s)).is_some());
        let mut disabled = ProximityPoll::disabled();
        assert_eq!(disabled.view_at(Instant::now()), ProximityView::Off);
    }

    /// PXY45 (candid review MINOR 3): a denied read, of the file or of a closed directory like
    /// `/run/soos` outside the socket group, reads as off, so no row is shown.
    #[test]
    fn test_pxy45_denied_read_hides_the_rows() {
        use std::os::unix::fs::PermissionsExt;
        if nix::unistd::geteuid().is_root() {
            return; // root ignores the modes below
        }
        let temp = tempfile::tempdir().unwrap();
        let s = status(
            PairingState::Paired,
            ProximityState::Near,
            AdapterHealth::Working,
        );
        let file = temp.path().join(PROXIMITY_STATUS_FILE);
        std::fs::write(&file, encode_status(&s)).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
        assert_eq!(read_proximity_view(temp.path()), ProximityView::Off);
        assert!(shown_rows(read_proximity_view(temp.path())).is_none());
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
        let closed = temp.path().join("run");
        std::fs::create_dir(&closed).unwrap();
        std::fs::write(closed.join(PROXIMITY_STATUS_FILE), encode_status(&s)).unwrap();
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).unwrap();
        let view = read_proximity_view(&closed);
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(view, ProximityView::Off);
        assert!(shown_rows(view).is_none());
    }

    /// PXY45: the poll reads at most once per interval.
    #[test]
    fn test_pxy45_poll_is_throttled() {
        let temp = tempfile::tempdir().unwrap();
        let mut poll = ProximityPoll::new(temp.path().to_path_buf());
        let start = Instant::now();
        assert_eq!(poll.view_at(start), ProximityView::Off);
        let s = status(
            PairingState::Paired,
            ProximityState::Near,
            AdapterHealth::Working,
        );
        std::fs::write(temp.path().join(PROXIMITY_STATUS_FILE), encode_status(&s)).unwrap();
        assert_eq!(
            poll.view_at(start + Duration::from_millis(500)),
            ProximityView::Off,
            "not reread before the interval"
        );
        assert_eq!(
            poll.view_at(start + PROXIMITY_POLL_INTERVAL),
            ProximityView::Running(s)
        );
    }
}
