//! The code that links a phone, as `soos-remote phone` prints it (GitHub #920;
//! `AI/architect_spec_desktop_interface.md` section 9).
//!
//! A thread asks the companion for the code, hands its picture over, and looks for a new passkey
//! until the code has expired or nobody shows it any more. The code is a secret for five minutes: it
//! comes through the output of the child only, stays in memory that is wiped, and no type here prints
//! it.

use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use zeroize::Zeroizing;

use crate::feature_control::{wait_within, FeaturePaths};
use crate::phones::{linked, Phone};
use crate::privileged::Notify;

/// How many phones the companion accepts (`soos_remote::MAX_PASSKEYS`).
pub const MOST_PHONES: usize = 4;
/// Most bytes of an answer that are read.
pub(crate) const MOST_BYTES: usize = 16_384;
/// How long the companion may take to answer.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);
/// Light modules around the symbol, and the sides that a symbol with them can have.
const QUIET: usize = 4;
const SIDES: std::ops::RangeInclusive<usize> = 29..=185;

// ---------------------------------------------------------------------------------------------
// The picture
// ---------------------------------------------------------------------------------------------

/// The symbol to scan, with the light modules around it. It holds the code: it is wiped when it goes.
pub struct Picture {
    side: usize,
    /// Row by row; `true` is dark.
    dark: Zeroizing<Vec<bool>>,
}

impl fmt::Debug for Picture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Picture(<redacted>)")
    }
}

impl Picture {
    /// Reads the output of `soos-remote phone`: a square of half blocks, an empty line, the address.
    /// Anything else gives nothing.
    #[must_use]
    pub fn read(output: &[u8]) -> Option<Self> {
        let mut lines = std::str::from_utf8(output).ok()?.lines().peekable();
        let side = lines.peek()?.chars().count();
        if !SIDES.contains(&side) || side.is_multiple_of(2) {
            return None;
        }
        // Reserved whole: a buffer that grows would leave a copy behind.
        let all = side.saturating_mul(side.saturating_add(1));
        let mut dark = Zeroizing::new(Vec::with_capacity(all));
        for _ in 0..side.div_ceil(2) {
            let line = lines.next()?;
            if line.chars().count() != side {
                return None;
            }
            for lights in [['\u{2588}', '\u{2580}'], ['\u{2588}', '\u{2584}']] {
                for block in line.chars() {
                    if !matches!(block, '\u{2588}' | '\u{2580}' | '\u{2584}' | ' ') {
                        return None;
                    }
                    dark.push(!lights.contains(&block));
                }
            }
        }
        // The last line has one row of modules, not two.
        dark.truncate(side.saturating_mul(side));
        let address = lines
            .next()
            .filter(|line| line.is_empty())
            .and(lines.next())?;
        if !(address.starts_with("https://") && address.contains("#enroll=")) {
            return None;
        }
        let picture = Self { side, dark };
        picture.has_quiet_edges().then_some(picture)
    }

    fn has_quiet_edges(&self) -> bool {
        let edge = |n: usize| n < QUIET || n >= self.side.saturating_sub(QUIET);
        let mut rows = self.rows().enumerate();
        rows.all(|(y, row)| {
            let mut row = row.iter().enumerate();
            row.all(|(x, dark)| !dark || !(edge(x) || edge(y)))
        })
    }

    /// How many modules a side has, the light ones around the symbol included.
    #[must_use]
    pub fn side(&self) -> usize {
        self.side
    }

    /// The rows from top to bottom; `true` is dark.
    pub fn rows(&self) -> impl Iterator<Item = &[bool]> {
        self.dark.chunks(self.side.max(1))
    }
}

// ---------------------------------------------------------------------------------------------
// The companion
// ---------------------------------------------------------------------------------------------

/// Runs `soos-remote` (another one in a test).
pub trait Companion: Send {
    /// What it printed, when it succeeded.
    fn run(&self, args: &[&str]) -> Option<Zeroizing<Vec<u8>>>;
}

/// The `soos-remote` of the account, the one that its user unit starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemCompanion {
    program: PathBuf,
    config: Option<PathBuf>,
    limit: Duration,
}

impl SystemCompanion {
    /// The one of the account that runs the app. Reads the password database: not for the thread of
    /// the interface.
    #[must_use]
    pub fn of_this_account() -> Option<Box<dyn Companion>> {
        Some(Box::new(Self::of(FeaturePaths::system())?))
    }

    /// The one of the account of `paths`, with its settings. A program in the folder of a person is
    /// never run by root.
    #[must_use]
    pub fn of(paths: FeaturePaths) -> Option<Self> {
        if paths.running_as_root {
            return None;
        }
        // Not `HOME`, which anything can set: the home that systemd gives to the unit (`%h`).
        let user = nix::unistd::User::from_uid(nix::unistd::Uid::from_raw(paths.uid));
        let home = user.ok().flatten()?.dir;
        let program = home.join(".local/bin/soos-remote");
        Some(Self::at(program, paths.remote_config, ANSWER_WITHIN))
    }

    /// The program at this place, which must answer within `limit`.
    #[must_use]
    pub fn at(program: PathBuf, config: Option<PathBuf>, limit: Duration) -> Self {
        Self {
            program,
            config,
            limit,
        }
    }

    /// The whole line of `args`, with the settings of the account; `None` for a path that is not
    /// UTF-8.
    pub(crate) fn args(&self, args: &[&str]) -> Option<Vec<String>> {
        let mut all = Vec::new();
        if let Some(config) = &self.config {
            all.extend(["--config".to_owned(), config.to_str()?.to_owned()]);
        }
        all.extend(args.iter().map(|arg| (*arg).to_owned()));
        Some(all)
    }

    /// Where the program is.
    #[must_use]
    pub fn program(&self) -> &Path {
        &self.program
    }
}

impl Companion for SystemCompanion {
    fn run(&self, args: &[&str]) -> Option<Zeroizing<Vec<u8>>> {
        let mut command = Command::new(&self.program);
        if let Some(config) = &self.config {
            command.arg("--config").arg(config);
        }
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command
            .spawn()
            .map_err(|e| tracing::warn!("soos-remote did not start ({})", e.kind()))
            .ok()?;
        // An answer fits in the pipe, so the child does not wait for a reader.
        let status = wait_within(&mut child, self.limit, "soos-remote")
            .map_err(|e| tracing::warn!("{e}"))
            .ok()?;
        if !status.success() {
            tracing::warn!("soos-remote refused (exit code {:?})", status.code());
            return None;
        }
        let most = u64::try_from(MOST_BYTES).ok()?.saturating_add(1);
        // More room than is ever read: the buffer does not grow, so no copy is left behind.
        let mut said = Zeroizing::new(Vec::with_capacity(MOST_BYTES.saturating_add(64)));
        child
            .stdout
            .take()?
            .take(most)
            .read_to_end(&mut said)
            .ok()?;
        (said.len() <= MOST_BYTES).then_some(said)
    }
}

// ---------------------------------------------------------------------------------------------
// The life of a code
// ---------------------------------------------------------------------------------------------

/// How long things take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pace {
    /// The life of a code (`soos_remote::ENROLL_CODE_TTL_S`).
    pub life: Duration,
    /// The time between two looks at the passkeys.
    pub every: Duration,
    /// How long to look after the end: a phone may have been linked at the last moment.
    pub late: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            life: Duration::from_secs(300),
            every: Duration::from_secs(2),
            late: Duration::from_secs(6),
        }
    }
}

/// Where it stands.
#[derive(Debug)]
pub enum Step {
    /// The code is being made.
    Preparing,
    /// To scan now.
    Code(Picture),
    /// A new phone is registered.
    Linked,
    /// The code is of no use any more.
    Expired,
    /// No more phones are accepted.
    Full,
    /// The companion did not give a code.
    Failed,
}

/// The end of a code, by the clock that never goes back and by the one of the wall: the first does
/// not count the time that the PC sleeps.
#[derive(Clone, Copy)]
struct End {
    steady: Instant,
    wall: SystemTime,
}

impl End {
    fn after(life: Duration) -> Option<Self> {
        Some(Self {
            steady: Instant::now().checked_add(life)?,
            wall: SystemTime::now().checked_add(life)?,
        })
    }

    fn left(self) -> Duration {
        self.left_at(Instant::now(), SystemTime::now())
    }

    fn left_at(self, steady: Instant, wall: SystemTime) -> Duration {
        let wall = self.wall.duration_since(wall);
        self.steady
            .saturating_duration_since(steady)
            .min(wall.unwrap_or_default())
    }
}

/// One code, from the click to its end. Dropping it wipes the picture and ends the thread.
pub struct PhoneLink {
    step: Step,
    end: Option<End>,
    news: Receiver<(Step, Option<End>)>,
    /// Never used: the thread ends when it goes.
    _shown: Sender<()>,
}

impl PhoneLink {
    /// Asks for a code. `find` gives the companion and is called on the new thread; `notify` is
    /// called at each news.
    pub fn start(
        find: impl FnOnce() -> Option<Box<dyn Companion>> + Send + 'static,
        pace: Pace,
        notify: Notify,
    ) -> Self {
        let (tell, news) = mpsc::channel();
        let (shown, gone) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("soos-gui-phone-link".to_owned())
            .spawn(move || {
                let say = |step, end| {
                    let _ = tell.send((step, end));
                    notify();
                };
                match find() {
                    Some(companion) => follow(companion.as_ref(), pace, &say, &gone),
                    None => say(Step::Failed, None),
                }
            });
        // Without a thread the channel is closed, which `step` reads as a failure.
        if let Err(e) = started {
            tracing::warn!("no code was asked: {e}");
        }
        Self {
            step: Step::Preparing,
            end: None,
            news,
            _shown: shown,
        }
    }

    /// Where it stands now. Does not block.
    pub fn step(&mut self) -> &Step {
        loop {
            match self.news.try_recv() {
                Ok((step, end)) => {
                    self.step = step;
                    self.end = end;
                }
                Err(TryRecvError::Disconnected) if matches!(self.step, Step::Preparing) => {
                    self.step = Step::Failed;
                }
                Err(_) => break,
            }
        }
        if matches!(self.step, Step::Code(_)) && self.left().is_zero() {
            self.step = Step::Expired;
        }
        &self.step
    }

    /// The last step that was seen.
    #[must_use]
    pub fn last(&self) -> &Step {
        &self.step
    }

    /// How long the code can still be used.
    #[must_use]
    pub fn left(&self) -> Duration {
        self.end.map(End::left).unwrap_or_default()
    }
}

/// The companion keeps one code, the last one. Two dialogs in a row ask one after the other, so that
/// the code on screen is that one.
static ONE_CODE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// A fresh code and its end, unless nobody waits for it any more.
fn fresh(
    companion: &dyn Companion,
    pace: Pace,
    gone: &Receiver<()>,
) -> Option<(Picture, End, End)> {
    let _turn = ONE_CODE_AT_A_TIME
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if gone.try_recv() != Err(TryRecvError::Empty) {
        return None;
    }
    // Counted from before the code exists, so it never looks valid for longer than it is.
    let end = End::after(pace.life)?;
    let last_look = End::after(pace.life.saturating_add(pace.late))?;
    let picture = Picture::read(&companion.run(&["phone"])?)?;
    Some((picture, end, last_look))
}

/// Asks for the code, then looks for a new phone until `gone` says that nobody shows it any more.
fn follow(
    companion: &dyn Companion,
    pace: Pace,
    say: &dyn Fn(Step, Option<End>),
    gone: &Receiver<()>,
) {
    let Some(before) = linked(companion) else {
        return say(Step::Failed, None);
    };
    if before.len() >= MOST_PHONES {
        return say(Step::Full, None);
    }
    let Some((picture, end, last_look)) = fresh(companion, pace, gone) else {
        return say(Step::Failed, None);
    };
    say(Step::Code(picture), Some(end));
    let mut over = false;
    while !last_look.left().is_zero() {
        if gone.recv_timeout(pace.every) != Err(RecvTimeoutError::Timeout) {
            return;
        }
        let now = linked(companion).unwrap_or_default();
        let known = |phone: &Phone| before.iter().any(|old| old.print == phone.print);
        if !now.iter().all(known) {
            return say(Step::Linked, None);
        }
        if !over && end.left().is_zero() {
            over = true;
            // The window may be at rest: it lets go of the picture.
            say(Step::Expired, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// DUI126: the time that is left is the shorter of the two clocks, so a code does not look valid
    /// after the PC has slept, nor when its clock was set back.
    #[test]
    #[allow(clippy::unwrap_used, reason = "unit test")]
    fn test_dui126_a_pc_that_slept_does_not_keep_the_code() {
        let life = Duration::from_secs(300);
        let end = End::after(life).unwrap();
        let steady = end.steady.checked_sub(life).unwrap();
        let wall = end.wall.checked_sub(life).unwrap();
        let after = |s: u64, w: u64| {
            let steady = steady.checked_add(Duration::from_secs(s)).unwrap();
            let wall = wall.checked_add(Duration::from_secs(w)).unwrap();
            end.left_at(steady, wall).as_secs()
        };
        assert_eq!(after(10, 10), 290);
        assert_eq!(after(10, 200), 100, "asleep for a while");
        assert_eq!(after(10, 4000), 0, "asleep for longer than the code");
        assert_eq!(after(200, 0), 100, "the clock was set back");
        assert_eq!(after(301, 0), 0);
    }
}
