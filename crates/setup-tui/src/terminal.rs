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
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::crossterm::{cursor, execute};
use ratatui::Terminal;
use signal_hook::consts::signal::{SIGHUP, SIGINT, SIGQUIT, SIGTERM};

use soos_setup_tui::progress::{relay, RunReport, StepStatus};
use soos_setup_tui::steps::Step;
use soos_setup_tui::ui::render;
use soos_setup_tui::wizard::{Action, Key, Wizard};

/// Longest wait for a key before the signal flags are checked again.
const POLL: Duration = Duration::from_millis(200);
/// Bound of the line read while the wizard waits for Enter after a run.
const MAX_ENTER_BYTES: u64 = 1024;
/// Exit code passed to the wizard when the script cannot be started (as a shell: 126).
const EXIT_CANNOT_START: i32 = 126;

type Tui = Terminal<CrosstermBackend<io::Stdout>>;

/// SIGINT and SIGQUIT (`interrupt`) and SIGTERM and SIGHUP (`terminate`) only set a flag: the
/// wizard is never killed while the setup script runs, so it keeps reading the script's output
/// and the script's rollback never writes to a closed pipe.
pub struct Signals {
    interrupt: Arc<AtomicBool>,
    terminate: Arc<AtomicBool>,
}

impl Signals {
    /// Registers the four flags.
    pub fn register() -> io::Result<Self> {
        let interrupt = Arc::new(AtomicBool::new(false));
        let terminate = Arc::new(AtomicBool::new(false));
        for sig in [SIGINT, SIGQUIT] {
            signal_hook::flag::register(sig, Arc::clone(&interrupt))?;
        }
        for sig in [SIGTERM, SIGHUP] {
            signal_hook::flag::register(sig, Arc::clone(&terminate))?;
        }
        Ok(Self {
            interrupt,
            terminate,
        })
    }

    fn any(&self) -> bool {
        self.interrupt.load(Ordering::SeqCst) || self.terminate.load(Ordering::SeqCst)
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

fn key_of(code: KeyCode, modifiers: KeyModifiers) -> Option<Key> {
    if modifiers.contains(KeyModifiers::CONTROL) {
        return matches!(code, KeyCode::Char('c' | 'd')).then_some(Key::Quit);
    }
    Some(match code {
        KeyCode::Up | KeyCode::BackTab => Key::Up,
        KeyCode::Down | KeyCode::Tab => Key::Down,
        KeyCode::Enter => Key::Enter,
        KeyCode::Esc => Key::Back,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Char(c) => Key::Char(c),
        _ => return None,
    })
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

fn wait_for_enter(code: Option<i32>) {
    let ended = code.map_or_else(|| "a signal".to_string(), |c| format!("exit {c}"));
    say(&format!(
        "soos-setup: setup ended ({ended}). Read its output above, then press Enter to return to the wizard."
    ));
    let mut line = String::new();
    let _ = io::stdin()
        .lock()
        .take(MAX_ENTER_BYTES)
        .read_line(&mut line);
}

fn drive(wizard: &mut Wizard, script: &Path, signals: &Signals) -> io::Result<u8> {
    let (mut guard, mut terminal) = enter_full_screen()?;
    loop {
        if signals.any() {
            return Ok(wizard.exit_code());
        }
        terminal.draw(|frame| render(frame, wizard))?;
        let ready = match event::poll(POLL) {
            Ok(ready) => ready,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => false,
            Err(e) => return Err(e),
        };
        if !ready {
            continue;
        }
        let action = match event::read() {
            Ok(Event::Key(k)) if k.kind == KeyEventKind::Press => {
                key_of(k.code, k.modifiers).map_or(Action::None, |key| wizard.handle(key))
            }
            Ok(_) => Action::None,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => Action::None,
            Err(e) => return Err(e),
        };
        match action {
            Action::None => {}
            Action::Quit(code) => return Ok(code),
            Action::Run(args) => {
                drop(terminal);
                drop(guard);
                // A SIGTERM, SIGHUP (or a stray SIGINT) that arrived before the run: never start
                // the script.
                if signals.any() {
                    return Ok(wizard.exit_code());
                }
                let (code, report) = run_script(script, &args);
                // A Ctrl-C during the run was for setup (same process group); it rolled back.
                signals.interrupt.store(false, Ordering::SeqCst);
                wizard.run_finished(code, &report);
                if signals.terminate.load(Ordering::SeqCst) {
                    return Ok(wizard.exit_code());
                }
                wait_for_enter(code);
                (guard, terminal) = enter_full_screen()?;
            }
        }
    }
}

/// The interactive wizard: returns its exit code after the full screen is left and the final
/// summary printed.
pub fn run_wizard(script: &Path, signals: &Signals) -> u8 {
    install_panic_hook();
    let mut wizard = Wizard::new(&script.display().to_string());
    let code = match drive(&mut wizard, script, signals) {
        Ok(code) => code,
        Err(_) => {
            say("soos-setup: the terminal failed; the wizard stopped.");
            wizard.exit_code()
        }
    };
    for line in wizard.final_summary() {
        say(&line);
    }
    code
}
