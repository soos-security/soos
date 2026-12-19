//! Terminal side of the interactive wizard (binary only): the full screen, the key loop, the
//! signal flags and one run of the setup script with its output relayed to the terminal. The
//! state and the drawing live in the library (`wizard`, `ui`).

use std::io::{self, BufRead, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::crossterm::{cursor, execute};
use ratatui::Terminal;
use signal_hook::consts::signal::{SIGHUP, SIGINT, SIGQUIT, SIGTERM};

use soos_setup_tui::input::{KeyReader, Poll, EXIT_HANGUP};
use soos_setup_tui::progress::{relay, RunReport, StepStatus};
use soos_setup_tui::steps::Step;
use soos_setup_tui::ui::render;
use soos_setup_tui::wizard::{Action, Wizard};

/// Longest wait for a key before the signal flags are checked again.
const POLL: Duration = Duration::from_millis(200);
/// Bound of the line read while the wizard waits for Enter after a run.
const MAX_ENTER_BYTES: u64 = 1024;
/// Exit code passed to the wizard when the script cannot be started (as a shell: 126).
const EXIT_CANNOT_START: i32 = 126;

type Tui = Terminal<CrosstermBackend<io::Stdout>>;

/// SIGINT and SIGQUIT (`interrupt`) and SIGTERM and SIGHUP (`terminate`) only set a flag: the
/// wizard is never killed while the setup script runs, so it keeps reading the script's output
/// and the script's rollback never writes to a closed pipe. SIGHUP also sets `hangup`, so the
/// wizard leaves with [`EXIT_HANGUP`].
pub struct Signals {
    interrupt: Arc<AtomicBool>,
    terminate: Arc<AtomicBool>,
    hangup: Arc<AtomicBool>,
}

impl Signals {
    /// Registers the flags.
    pub fn register() -> io::Result<Self> {
        let interrupt = Arc::new(AtomicBool::new(false));
        let terminate = Arc::new(AtomicBool::new(false));
        let hangup = Arc::new(AtomicBool::new(false));
        for sig in [SIGINT, SIGQUIT] {
            signal_hook::flag::register(sig, Arc::clone(&interrupt))?;
        }
        for sig in [SIGTERM, SIGHUP] {
            signal_hook::flag::register(sig, Arc::clone(&terminate))?;
        }
        signal_hook::flag::register(SIGHUP, Arc::clone(&hangup))?;
        Ok(Self {
            interrupt,
            terminate,
            hangup,
        })
    }

    fn any(&self) -> bool {
        self.interrupt.load(Ordering::SeqCst) || self.terminate.load(Ordering::SeqCst)
    }

    /// The exit code when a flag ends the wizard: [`EXIT_HANGUP`] after SIGHUP, otherwise the
    /// wizard's own code.
    fn exit_code(&self, wizard: &Wizard) -> u8 {
        if self.hangup.load(Ordering::SeqCst) {
            EXIT_HANGUP
        } else {
            wizard.exit_code()
        }
    }
}

/// Restores the terminal when dropped: raw mode off, main screen, cursor shown.
struct Restore;

impl Drop for Restore {
    fn drop(&mut self) {
        restore_terminal();
    }
}

/// Raw mode off, main screen, cursor shown (harmless when already restored).
fn restore_terminal() {
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), LeaveAlternateScreen, cursor::Show);
}

/// Restores the terminal before the previous panic hook prints, so a panic message is never
/// lost in the alternate screen.
fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal();
        previous(info);
    }));
}

fn enter_full_screen() -> io::Result<(Restore, Tui)> {
    enable_raw_mode()?;
    let guard = Restore;
    // Cleared here rather than with `Terminal::clear`, which queries the cursor position and
    // fails on a terminal that does not answer the query.
    execute!(
        io::stdout(),
        EnterAlternateScreen,
        Clear(ClearType::All),
        cursor::Hide
    )?;
    let terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    Ok((guard, terminal))
}

fn say(text: &str) {
    let _ = writeln!(io::stdout().lock(), "{text}");
}

fn status_word(status: StepStatus) -> &'static str {
    match status {
        StepStatus::Pending => "pending",
        StepStatus::Done => "done",
        StepStatus::Skipped => "skipped",
        StepStatus::Failed => "failed",
    }
}

/// Runs the setup script once: no shell, stdin and stderr inherited, stdout relayed to the
/// terminal and read for the phase markers until the script exits.
fn run_script(script: &Path, args: &[String]) -> (Option<i32>, RunReport) {
    let mut report = RunReport::new();
    say(&format!(
        "soos-setup: running {} {}",
        script.display(),
        args.join(" ")
    ));
    let mut child = match Command::new(script)
        .args(args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => {
            say("soos-setup: the setup script cannot be started");
            return (Some(EXIT_CANNOT_START), report);
        }
    };
    if let Some(out) = child.stdout.take() {
        let total = Step::ALL.len();
        let _ = relay(out, io::stdout(), &mut report, |step: Step, status| {
            let n = Step::ALL
                .iter()
                .position(|s| *s == step)
                .map_or(0, |i| i.saturating_add(1));
            say(&format!(
                "soos-setup: step {n} of {total}, {}: {}",
                step.title(),
                status_word(status)
            ));
        });
    }
    let code = child.wait().ok().and_then(|status| status.code());
    (code, report)
}

/// Waits for Enter after a run; false when the terminal is closed (end of file or an error).
fn wait_for_enter(code: Option<i32>) -> bool {
    let ended = code.map_or_else(|| "a signal".to_string(), |c| format!("exit {c}"));
    say(&format!(
        "soos-setup: setup ended ({ended}). Read its output above, then press Enter to return to the wizard."
    ));
    let mut line = String::new();
    matches!(
        io::stdin()
            .lock()
            .take(MAX_ENTER_BYTES)
            .read_line(&mut line),
        Ok(n) if n > 0
    )
}

/// Leaves the full screen with `code`. On a hang-up the ratatui terminal is not dropped: its
/// `Drop` shows the cursor and, when that write fails on the dead terminal, prints to the dead
/// standard error with `eprintln!`, which panics. The process is about to exit, and the
/// [`Restore`] guard still restores what it can, ignoring errors.
fn leave(terminal: Tui, code: u8) -> u8 {
    if code == EXIT_HANGUP {
        let _leaked = std::mem::ManuallyDrop::new(terminal);
    }
    code
}

/// The key loop. It ends on a signal flag (checked at least every [`POLL`]), on a closed or
/// failing terminal ([`Poll::Closed`]: exit [`EXIT_HANGUP`], never a retry), or on the
/// wizard's own quit. Keys are read by [`KeyReader`], never by crossterm's event reader, which
/// spins forever on a hung-up terminal.
fn drive(
    wizard: &mut Wizard,
    script: &Path,
    signals: &Signals,
    keys: &mut KeyReader,
) -> io::Result<u8> {
    let (mut guard, mut terminal) = enter_full_screen()?;
    loop {
        if signals.any() {
            return Ok(leave(terminal, signals.exit_code(wizard)));
        }
        if terminal.draw(|frame| render(frame, wizard)).is_err() {
            return Ok(leave(terminal, EXIT_HANGUP));
        }
        let pressed = match keys.next(POLL) {
            Poll::Keys(pressed) => pressed,
            Poll::Idle => continue,
            Poll::Closed => return Ok(leave(terminal, EXIT_HANGUP)),
        };
        let mut action = Action::None;
        for key in pressed {
            action = wizard.handle(key);
            if action != Action::None {
                break;
            }
        }
        match action {
            Action::None => {}
            Action::Quit(code) => return Ok(leave(terminal, code)),
            Action::Run(args) => {
                if signals.hangup.load(Ordering::SeqCst) {
                    return Ok(leave(terminal, EXIT_HANGUP));
                }
                drop(terminal);
                drop(guard);
                // A SIGTERM, SIGHUP (or a stray SIGINT) that arrived before the run: never start
                // the script. No key read is pending here (`KeyReader` reads only on request), so
                // the script gets every key typed while it runs.
                if signals.any() {
                    return Ok(signals.exit_code(wizard));
                }
                let (mut code, report) = run_script(script, &args);
                // A Ctrl-C during the run was for setup (same process group); it rolled back.
                signals.interrupt.store(false, Ordering::SeqCst);
                wizard.run_finished(code, &report);
                if signals.terminate.load(Ordering::SeqCst) {
                    return Ok(signals.exit_code(wizard));
                }
                // A root step retried alone succeeded: the full command runs at once, without a
                // new confirmation (owner decision of 2026-12-12, GitHub #707.8). At most one
                // continuation follows a retry; the wizard queues none after a full run.
                if let Some(rest) = wizard.take_continuation() {
                    if signals.any() {
                        return Ok(signals.exit_code(wizard));
                    }
                    say("soos-setup: the step was retried alone and succeeded; the rest of setup runs now (finished steps are kept).");
                    let (rest_code, rest_report) = run_script(script, &rest);
                    signals.interrupt.store(false, Ordering::SeqCst);
                    wizard.run_finished(rest_code, &rest_report);
                    code = rest_code;
                    if signals.terminate.load(Ordering::SeqCst) {
                        return Ok(signals.exit_code(wizard));
                    }
                }
                if !wait_for_enter(code) {
                    return Ok(EXIT_HANGUP);
                }
                (guard, terminal) = enter_full_screen()?;
            }
        }
    }
}

/// The interactive wizard: returns its exit code after the full screen is left and the final
/// summary printed. `double_blink` tells whether `daemon.toml` already asks for the double blink
/// (the eye-state model question, GitHub #881).
pub fn run_wizard(script: &Path, signals: &Signals, double_blink: bool) -> u8 {
    install_panic_hook();
    let mut wizard = Wizard::new(&script.display().to_string()).with_double_blink(double_blink);
    let mut keys = match KeyReader::spawn(io::stdin()) {
        Ok(keys) => keys,
        Err(_) => {
            say("soos-setup: the terminal input cannot be read; the wizard stopped.");
            return EXIT_HANGUP;
        }
    };
    let code = match drive(&mut wizard, script, signals, &mut keys) {
        Ok(EXIT_HANGUP) => {
            say("soos-setup: the terminal went away; the wizard stopped (password login is unchanged).");
            EXIT_HANGUP
        }
        Ok(code) => code,
        Err(_) => {
            say("soos-setup: the terminal failed; the wizard stopped.");
            EXIT_HANGUP
        }
    };
    for line in wizard.final_summary() {
        say(&line);
    }
    code
}
