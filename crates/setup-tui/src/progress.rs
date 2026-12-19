//! Progress of one `scripts/setup.sh` run, read from the phase markers it prints
//! (`[DONE] <phase>`, `[FAIL] <phase>`, `[SKIP] <phase>`). Only the phase label is read: the
//! text after it (paths, codes) is never kept.

use std::io::{self, Read, Write};

use crate::command::SetupOutcome;
use crate::steps::Step;

/// Longest output line that is parsed; a longer line is dropped up to its newline.
pub const MAX_LINE_BYTES: usize = 4096;
/// Size of one read of the script output.
const CHUNK_BYTES: usize = 4096;

/// Verdict of one marker line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// `[DONE]`.
    Done,
    /// `[FAIL]`.
    Failed,
    /// `[SKIP]`.
    Skipped,
}

/// Status of one step in the step list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum StepStatus {
    /// Not reported.
    Pending,
    /// Skipped by `setup.sh` (not needed, or turned off).
    Skipped,
    /// Done.
    Done,
    /// Failed.
    Failed,
}

impl From<Verdict> for StepStatus {
    fn from(v: Verdict) -> Self {
        match v {
            Verdict::Done => StepStatus::Done,
            Verdict::Failed => StepStatus::Failed,
            Verdict::Skipped => StepStatus::Skipped,
        }
    }
}

fn step_of_label(label: &str) -> Option<Step> {
    Some(match label {
        "packages" => Step::Packages,
        "toolchain" => Step::Toolchain,
        "build" => Step::Build,
        "system" => Step::System,
        "access" => Step::Access,
        "presence" | "absence lock" | "sonar" | "key unlock" | "eye model" => Step::Presence,
        "lock widget" | "lock screen (GNOME)" => Step::LockScreen,
        "verify" => Step::DaemonCheck,
        "enrollment" => Step::Enrollment,
        "companion"
        | "companion config"
        | "companion units"
        | "push sender"
        | "camera view (daemon)" => Step::Companion,
        _ => return None,
    })
}

/// The step and verdict of a marker line; any other line is `None`.
pub fn parse_marker(line: &str) -> Option<(Step, Verdict)> {
    let (verdict, rest) = if let Some(rest) = line.strip_prefix("[DONE] ") {
        (Verdict::Done, rest)
    } else if let Some(rest) = line.strip_prefix("[FAIL] ") {
        (Verdict::Failed, rest)
    } else {
        (Verdict::Skipped, line.strip_prefix("[SKIP] ")?)
    };
    let label = rest.split(':').next().unwrap_or("").trim();
    step_of_label(label).map(|step| (step, verdict))
}

/// The status of every step after one or more runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunReport {
    status: [StepStatus; Step::ALL.len()],
}

impl Default for RunReport {
    fn default() -> Self {
        Self::new()
    }
}

fn index_of(step: Step) -> usize {
    Step::ALL.iter().position(|s| *s == step).unwrap_or(0)
}

impl RunReport {
    /// Every step pending.
    pub fn new() -> Self {
        Self {
            status: [StepStatus::Pending; Step::ALL.len()],
        }
    }

    /// The status of `step`.
    pub fn status(&self, step: Step) -> StepStatus {
        self.status
            .get(index_of(step))
            .copied()
            .unwrap_or(StepStatus::Pending)
    }

    /// Records a marker; the strongest status wins (failed, done, skipped, pending). True when
    /// the status changed.
    pub fn record(&mut self, step: Step, verdict: Verdict) -> bool {
        let new = StepStatus::from(verdict);
        match self.status.get_mut(index_of(step)) {
            Some(slot) if new > *slot => {
                *slot = new;
                true
            }
            _ => false,
        }
    }

    /// A newer run's reported statuses replace the older ones; unreported steps are kept.
    pub fn merge(&mut self, newer: &RunReport) {
        for (slot, new) in self.status.iter_mut().zip(newer.status.iter()) {
            if *new != StepStatus::Pending {
                *slot = *new;
            }
        }
    }

    /// The first failed step, in step order.
    pub fn first_failed(&self) -> Option<Step> {
        Step::ALL
            .into_iter()
            .find(|s| self.status(*s) == StepStatus::Failed)
    }

    /// Number of steps done or skipped by `setup.sh`.
    pub fn completed(&self) -> usize {
        self.status
            .iter()
            .filter(|s| matches!(s, StepStatus::Done | StepStatus::Skipped))
            .count()
    }
}

/// Splits a byte stream into lines of at most [`MAX_LINE_BYTES`] bytes.
#[derive(Debug, Default)]
pub struct LineSplitter {
    line: Vec<u8>,
    overflow: bool,
}

impl LineSplitter {
    /// An empty splitter.
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds bytes; `on_line` gets every complete UTF-8 line (without `\n` or a final `\r`).
    /// A line longer than the bound, or not UTF-8, is dropped.
    pub fn push(&mut self, bytes: &[u8], mut on_line: impl FnMut(&str)) {
        for &b in bytes {
            if b == b'\n' {
                if !self.overflow {
                    let line = self.line.strip_suffix(b"\r").unwrap_or(&self.line);
                    if let Ok(text) = std::str::from_utf8(line) {
                        on_line(text);
                    }
                }
                self.line.clear();
                self.overflow = false;
            } else if !self.overflow {
                if self.line.len() >= MAX_LINE_BYTES {
                    self.line.clear();
                    self.overflow = true;
                } else {
                    self.line.push(b);
                }
            }
        }
    }
}

/// Copies the script output to `writer` byte for byte (a prompt without a newline included)
/// and records its markers in `report`; `on_change` gets every status change. A write error
/// stops the copy but never the reading, so the script never writes to a closed pipe while
/// the wizard runs. Returns at end of stream or on a read error.
pub fn relay<R: Read, W: Write>(
    mut reader: R,
    mut writer: W,
    report: &mut RunReport,
    mut on_change: impl FnMut(Step, StepStatus),
) -> io::Result<()> {
    let mut buf = [0u8; CHUNK_BYTES];
    let mut splitter = LineSplitter::new();
    let mut copying = true;
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        let chunk = buf.get(..n).unwrap_or(&[]);
        // Line by line, so a progress note never lands inside a later prompt.
        for piece in chunk.split_inclusive(|b| *b == b'\n') {
            if copying && (writer.write_all(piece).is_err() || writer.flush().is_err()) {
                copying = false;
            }
            splitter.push(piece, |line| {
                if let Some((step, verdict)) = parse_marker(line) {
                    if report.record(step, verdict) {
                        on_change(step, report.status(step));
                    }
                }
            });
        }
    }
}

/// The step a failed run is attributed to: from the exit code first, then the first failed
/// step of the run's report. `None` for a success or when nothing says which step failed.
pub fn failure_step(outcome: SetupOutcome, report: &RunReport) -> Option<Step> {
    match outcome {
        SetupOutcome::Done => None,
        SetupOutcome::EnrollmentFailed => Some(Step::Enrollment),
        SetupOutcome::CompanionFailed | SetupOutcome::FunnelUnverified => Some(Step::Companion),
        SetupOutcome::BuildFailed => Some(Step::Build),
        SetupOutcome::SystemPhaseRefused => Some(Step::System),
        SetupOutcome::DaemonNotReady => report.first_failed().or(Some(Step::DaemonCheck)),
        SetupOutcome::Failed
        | SetupOutcome::PamRolledBack
        | SetupOutcome::UsageError
        | SetupOutcome::Interrupted
        | SetupOutcome::Unknown => report.first_failed(),
    }
}
