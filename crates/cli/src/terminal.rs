//! Terminal side of the menu (binary only): the full screen, the key loop, the signal flags
//! and one run of a forwarded program with the terminal handed over to it. The state and the
//! drawing live in the library (`menu`, `ui`). Same terminal handling as `soos-setup`
//! (`crates/setup-tui/src/terminal.rs`).

use std::io::{self, BufRead, Read, Write};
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

use soos_cli::forward::{
    command, exit_code_of_error, failure_message, resolve_sibling, Tool, EXIT_NOT_FOUND,
};
use soos_cli::input::{KeyReader, Poll};
use soos_cli::menu::{Menu, MenuAction};
use soos_cli::ui::render;

/// Longest wait for a key before the signal flags are checked again.
const POLL: Duration = Duration::from_millis(200);
/// Bound of the line read while the menu waits for Enter after a run.
const MAX_ENTER_BYTES: u64 = 1024;
/// Exit code when the terminal went away (hang-up).
pub const EXIT_HANGUP: u8 = 129;
/// Exit code when the menu is interrupted or terminated by a signal.
pub const EXIT_SIGNAL: u8 = 130;

type Tui = Terminal<CrosstermBackend<io::Stdout>>;

/// SIGINT and SIGQUIT (`interrupt`) and SIGTERM and SIGHUP (`terminate`) only set a flag: the
/// menu is never killed while a forwarded program runs in the foreground (a Ctrl-C there is
/// for the program). SIGHUP also sets `hangup`.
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

    fn exit_code(&self) -> u8 {
        if self.hangup.load(Ordering::SeqCst) {
            EXIT_HANGUP
        } else {
            EXIT_SIGNAL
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

fn restore_terminal() {
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), LeaveAlternateScreen, cursor::Show);
}

/// Restores the terminal before the previous panic hook prints.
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

/// Runs the sibling `tool` once with the terminal (no shell, no `PATH` lookup); returns its
/// exit code, `None` when a signal ended it.
fn run_program(tool: Tool, args: &[String]) -> Option<i32> {
    let Some(path) = resolve_sibling(tool) else {
        say(&format!(
            "soos-cli: cannot locate the directory of soos-cli, so {} cannot be found",
            tool.program()
        ));
        return Some(i32::from(EXIT_NOT_FOUND));
    };
    let os_args: Vec<std::ffi::OsString> = args.iter().map(std::ffi::OsString::from).collect();
    // The setup wizard runs a script relative to the current directory: say which one.
    let place = match (tool, std::env::current_dir()) {
        (Tool::Setup, Ok(dir)) => format!(" in {}", dir.display()),
        _ => String::new(),
    };
    say(&format!(
        "soos-cli: running {} {}{place}",
        tool.program(),
        args.join(" ")
    ));
    match command(&path, tool, &os_args).status() {
        Ok(status) => status.code(),
        Err(e) => {
            say(&format!("soos-cli: {}", failure_message(tool, &path, &e)));
            Some(i32::from(exit_code_of_error(&e)))
        }
    }
}

/// Waits for Enter after a run; false when the terminal is closed.
fn wait_for_enter() -> bool {
    say("soos-cli: press Enter to return to the menu.");
    let mut line = String::new();
    matches!(
        io::stdin().lock().take(MAX_ENTER_BYTES).read_line(&mut line),
        Ok(n) if n > 0
    )
}

/// Leaves the full screen with `code`; on a hang-up the ratatui terminal is not dropped (its
/// `Drop` may print to a dead standard error), as in `soos-setup`.
fn leave(terminal: Tui, code: u8) -> u8 {
    if code == EXIT_HANGUP {
        let _leaked = std::mem::ManuallyDrop::new(terminal);
    }
    code
}

fn drive(menu: &mut Menu, signals: &Signals, keys: &mut KeyReader) -> io::Result<u8> {
    let (mut guard, mut terminal) = enter_full_screen()?;
    loop {
        if signals.any() {
            return Ok(leave(terminal, signals.exit_code()));
        }
        if terminal.draw(|frame| render(frame, menu)).is_err() {
            return Ok(leave(terminal, EXIT_HANGUP));
        }
        let pressed = match keys.next(POLL) {
            Poll::Keys(pressed) => pressed,
            Poll::Idle => continue,
            Poll::Closed => return Ok(leave(terminal, EXIT_HANGUP)),
        };
        let mut action = MenuAction::None;
        for key in pressed {
            action = menu.handle(key);
            if action != MenuAction::None {
                break;
            }
        }
        match action {
            MenuAction::None => {}
            MenuAction::Quit(code) => return Ok(leave(terminal, code)),
            MenuAction::Run { tool, args } => {
                drop(terminal);
                drop(guard);
                if signals.any() {
                    return Ok(signals.exit_code());
                }
                let code = run_program(tool, &args);
                // A Ctrl-C during the run was for the program (same process group).
                signals.interrupt.store(false, Ordering::SeqCst);
                menu.run_finished(code);
                if signals.terminate.load(Ordering::SeqCst) {
                    return Ok(signals.exit_code());
                }
                if !wait_for_enter() {
                    return Ok(EXIT_HANGUP);
                }
                (guard, terminal) = enter_full_screen()?;
            }
        }
    }
}

/// The interactive menu: returns its exit code after the full screen is left.
pub fn run_menu(is_root: bool, signals: &Signals) -> u8 {
    install_panic_hook();
    let mut menu = Menu::new(is_root);
    let mut keys = match KeyReader::spawn(io::stdin()) {
        Ok(keys) => keys,
        Err(_) => {
            say("soos-cli: the terminal input cannot be read.");
            return EXIT_HANGUP;
        }
    };
    match drive(&mut menu, signals, &mut keys) {
        Ok(code) => code,
        Err(_) => {
            say("soos-cli: the terminal failed; the menu stopped.");
            EXIT_HANGUP
        }
    }
}
