//! Terminal side of the menu (binary only): the full screen, the key loop, the signal flags, one
//! run of a forwarded program inside the screen, and the page where `sudo` asks for the password.
//! The state, the drawing and the `sudo` commands live in the library.
//!
//! The full screen is opened once and left once. During a run the terminal is out of raw mode, so
//! that a Ctrl-C reaches the program; it only sets a flag here. `soos-setup` alone, a full-screen
//! program, gets the whole terminal.

use std::io::{self, PipeReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::crossterm::{cursor, execute};
use ratatui::layout::{Rect, Size};
use ratatui::{Frame, Terminal};
use signal_hook::consts::signal::{SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP};

use soos_cli::elevate;
use soos_cli::forward::{
    command, exit_code_of_error, failure_message, resolve_sibling, Tool, EXIT_NOT_FOUND,
};
use soos_cli::input::{Key, KeyReader, Poll};
use soos_cli::menu::{command_line, Menu, MenuAction, ENTRIES};
use soos_cli::padlock::Padlock;
use soos_cli::report::{Captured, LiveText, Report};
use soos_cli::slats;
use soos_cli::style::Look;
use soos_cli::ui::{
    measure, render_live, render_menu, render_password, render_report, render_running, PASSWORD,
};

/// Longest wait for a key before the signal flags are checked again, and a step of the padlock.
const POLL: Duration = Duration::from_millis(100);
/// Time between two pictures of the opening.
const PICTURE: Duration = Duration::from_millis(33);
/// A program that ends before this many waits shows no page of its own: it would only flash.
const QUICK: u16 = 2;
/// A line that stays open this long is a question: what comes next follows an answer.
const QUESTION: Duration = Duration::from_millis(200);
/// Longest wait for keys typed ahead: they come through the thread of the reader.
const TYPED_AHEAD: Duration = Duration::from_millis(30);
/// Reads of a program's output that may wait to be shown.
const WAITING_READS: usize = 16;
/// Exit code when the terminal went away (hang-up).
pub const EXIT_HANGUP: u8 = 129;
/// Exit code when the menu is interrupted or terminated by a signal.
pub const EXIT_SIGNAL: u8 = 130;

type Tui = Terminal<CrosstermBackend<io::Stdout>>;

/// SIGINT and SIGQUIT (`interrupt`) and SIGTERM and SIGHUP (`terminate`) only set a flag: the
/// menu is never killed while a forwarded program runs in the foreground (a Ctrl-C there is
/// for the program). SIGHUP also sets `hangup`. SIGTSTP (`stop`) stops the program at once, and the
/// menu after it gave the screen back ([`Session::pause`]).
pub struct Signals {
    interrupt: Arc<AtomicBool>,
    terminate: Arc<AtomicBool>,
    hangup: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    /// A program has the whole terminal: a Ctrl-Z stops the menu like any program.
    handed: Arc<AtomicBool>,
}

impl Signals {
    /// Registers the flags.
    pub fn register() -> io::Result<Self> {
        let interrupt = Arc::new(AtomicBool::new(false));
        let terminate = Arc::new(AtomicBool::new(false));
        let hangup = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let handed = Arc::new(AtomicBool::new(false));
        for sig in [SIGINT, SIGQUIT] {
            signal_hook::flag::register(sig, Arc::clone(&interrupt))?;
        }
        for sig in [SIGTERM, SIGHUP] {
            signal_hook::flag::register(sig, Arc::clone(&terminate))?;
        }
        signal_hook::flag::register(SIGHUP, Arc::clone(&hangup))?;
        signal_hook::flag::register_conditional_default(SIGTSTP, Arc::clone(&handed))?;
        signal_hook::flag::register(SIGTSTP, Arc::clone(&stop))?;
        Ok(Self {
            interrupt,
            terminate,
            hangup,
            stop,
            handed,
        })
    }

    fn any(&self) -> bool {
        self.interrupt.load(Ordering::SeqCst) || self.terminate.load(Ordering::SeqCst)
    }

    /// True when the terminal hung up. A SIGHUP alone does not say so: anybody can send one.
    fn terminal_is_gone(&self) -> bool {
        self.hangup.load(Ordering::SeqCst) && write_raw("\x1b[?25h").is_err()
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
    let _ = write_raw("\x1b[r\x1b[0m");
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

/// The full screen and what is drawn on it.
struct Screen {
    // Before the guard: ratatui shows the cursor when it is dropped.
    tui: Tui,
    _guard: Restore,
    look: Look,
}

impl Screen {
    fn open(look: Look) -> io::Result<Self> {
        enable_raw_mode()?;
        let guard = Restore;
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            Clear(ClearType::All),
            cursor::Hide
        )?;
        Ok(Self {
            tui: Terminal::new(CrosstermBackend::new(io::stdout()))?,
            _guard: guard,
            look,
        })
    }

    /// Everything is written at the next `draw`: what is on the screen is no longer known. A page in
    /// colour covers every cell, so nothing is cleared first and nothing flashes. Never
    /// `Terminal::clear`: it asks the terminal where the cursor is, and our reader gets the answer.
    fn repaint(&mut self) -> io::Result<()> {
        if !self.look.coloured() {
            execute!(io::stdout(), Clear(ClearType::All))?;
        }
        // Else the one that is dropped does it, and panics when the terminal is gone.
        self.tui.show_cursor()?;
        self.tui = Terminal::new(CrosstermBackend::new(io::stdout()))?;
        execute!(io::stdout(), cursor::Hide)
    }

    /// Draws a page; returns what `page` returns.
    fn draw(&mut self, page: impl FnOnce(&mut Frame<'_>) -> u16) -> io::Result<u16> {
        let mut below = 0;
        self.tui.draw(|frame| below = page(frame))?;
        Ok(below)
    }

    fn size(&self) -> io::Result<Size> {
        self.tui.size()
    }

    /// Leaves the full screen with `code`; on a hang-up the ratatui terminal is not dropped (its
    /// `Drop` may print to a dead standard error), as in `soos-setup`.
    fn leave(self, code: u8) -> u8 {
        if code == EXIT_HANGUP {
            let _leaked = std::mem::ManuallyDrop::new(self.tui);
        }
        code
    }
}

fn say(text: &str) {
    let _ = writeln!(io::stdout().lock(), "{text}");
}

/// Writes `text` as it is, sequences included.
fn write_raw(text: &str) -> io::Result<()> {
    let mut out = io::stdout().lock();
    out.write_all(text.as_bytes())?;
    out.flush()
}

/// What the menu does after a page.
enum Next {
    /// Back to the list.
    Menu,
    /// The end, with this exit code.
    Leave(u8),
}

/// How a run ended.
struct Ending {
    code: Option<i32>,
    text: String,
}

struct Session<'a> {
    screen: Screen,
    menu: Menu,
    lock: Padlock,
    signals: &'a Signals,
    keys: &'a mut KeyReader,
    sudo: Option<PathBuf>,
    /// `sudo` was asked for something: its ticket is dropped at the end.
    used_sudo: bool,
}

/// Reads the output of a program on a thread, until every writer closed it.
fn read_output(mut output: PipeReader) -> io::Result<Receiver<Vec<u8>>> {
    let (tx, rx) = mpsc::sync_channel(WAITING_READS);
    thread::Builder::new()
        .name("soos-cli-output".to_string())
        .spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match output.read(&mut buf) {
                    Ok(0) => return,
                    Ok(n) => {
                        let bytes = buf.get(..n).unwrap_or(&[]).to_vec();
                        if tx.send(bytes).is_err() {
                            return;
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => return,
                }
            }
        })?;
    Ok(rx)
}

fn quiet(mut command: Command) -> io::Result<ExitStatus> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
}

impl Session<'_> {
    fn width(&self) -> io::Result<u16> {
        let Size { width, height } = self.screen.size()?;
        Ok(measure(Rect::new(0, 0, width, height), self.screen.look).width)
    }

    /// The slats, until a key: it only ends them.
    fn opening(&mut self) -> io::Result<Next> {
        let Size { width, height } = self.screen.size()?;
        let look = self.screen.look;
        if measure(Rect::new(0, 0, width, height), look).scale == 0 {
            return Ok(Next::Menu);
        }
        let start = Instant::now();
        loop {
            let ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
            if ms >= slats::OPENING_MS || self.signals.any() {
                return Ok(Next::Menu);
            }
            let menu = &self.menu;
            self.screen.draw(|frame| {
                let below = render_menu(frame, menu, look);
                slats::opening(frame.buffer_mut(), look, ms);
                below
            })?;
            match self.keys.next(PICTURE) {
                Poll::Idle => {}
                Poll::Keys(_) => return Ok(Next::Menu),
                Poll::Closed => return Ok(Next::Leave(EXIT_HANGUP)),
            }
        }
    }

    fn drive(&mut self) -> io::Result<u8> {
        if let Next::Leave(code) = self.opening()? {
            return Ok(code);
        }
        let look = self.screen.look;
        loop {
            if self.signals.any() {
                return Ok(self.signals.exit_code());
            }
            let width = self.width()?;
            self.lock.step(width);
            let (menu, lock) = (&self.menu, &self.lock);
            self.screen.draw(|frame| {
                let below = render_menu(frame, menu, look);
                lock.draw(frame.buffer_mut(), look, below);
                below
            })?;
            let pressed = match self.keys.next(POLL) {
                Poll::Keys(pressed) => pressed,
                Poll::Idle => continue,
                Poll::Closed => return Ok(EXIT_HANGUP),
            };
            let (chosen, noticed) = (self.menu.selected(), self.menu.notice().is_some());
            let mut action = MenuAction::None;
            for key in pressed {
                action = self.menu.handle(key);
                if action != MenuAction::None {
                    break;
                }
            }
            if chosen != self.menu.selected() {
                self.lock.reads();
            }
            let next = match action {
                MenuAction::Quit(code) => return Ok(code),
                // A read that is still asked for would take the keys of the program.
                MenuAction::Run { .. } | MenuAction::RunAsRoot { .. } if self.keys.pending() => {
                    continue
                }
                MenuAction::Run { tool, args } => self.run(tool, &args, false)?,
                MenuAction::RunAsRoot { tool, args } => self.run(tool, &args, true)?,
                MenuAction::None => {
                    if noticed != self.menu.notice().is_some() {
                        self.screen.repaint()?;
                    }
                    continue;
                }
            };
            if let Next::Leave(code) = next {
                return Ok(code);
            }
            self.screen.repaint()?;
        }
    }

    /// The title of the chosen entry and its command.
    fn chosen(&self) -> (&'static str, String) {
        ENTRIES
            .get(self.menu.selected())
            .map_or(("", String::new()), |e| (e.title, command_line(e)))
    }

    /// Runs the sibling `tool` once inside the screen (no shell, no `PATH` lookup) and shows what
    /// it wrote.
    fn run(&mut self, tool: Tool, args: &[String], as_root: bool) -> io::Result<Next> {
        let Some(path) = resolve_sibling(tool) else {
            return self.finish(Ending {
                code: Some(i32::from(EXIT_NOT_FOUND)),
                text: format!(
                    "The directory of soos-cli is not known, so {} cannot be found.",
                    tool.program()
                ),
            });
        };
        self.signals.stop.store(false, Ordering::SeqCst);
        // Before a password is asked for, and before the screen is given away.
        if let Err(e) = path.metadata() {
            return self.finish(cannot_run(tool, &path, &e));
        }
        if tool == Tool::Setup {
            return self.hand_over(tool, path, args);
        }
        let os_args: Vec<std::ffi::OsString> = args.iter().map(std::ffi::OsString::from).collect();
        let started = match (as_root, self.sudo.clone()) {
            (true, Some(sudo)) => {
                if !self.password(&sudo)? {
                    return Ok(if self.signals.terminate.load(Ordering::SeqCst) {
                        Next::Leave(self.signals.exit_code())
                    } else {
                        Next::Menu
                    });
                }
                elevate::run(&sudo, &path, args)
            }
            _ => command(&path, tool, &os_args),
        };
        let ending = match self.watch(started, self.menu.chosen_talks(), as_root) {
            Ok(ending) => ending,
            Err(e) => cannot_run(tool, &path, &e),
        };
        self.back_to_keys()?;
        if self.signals.terminate.load(Ordering::SeqCst) {
            return Ok(Next::Leave(self.signals.exit_code()));
        }
        self.finish(ending)
    }

    /// Runs `program` with its output in the page. `live`: it talks with the user. `as_root`: this
    /// process may not end it.
    fn watch(&mut self, mut program: Command, live: bool, as_root: bool) -> io::Result<Ending> {
        debug_assert!(!live || !self.keys.pending(), "the program reads the keys");
        let (output, input) = io::pipe()?;
        program.stdout(input.try_clone()?).stderr(input);
        program.stdin(if live {
            Stdio::inherit()
        } else {
            Stdio::null()
        });
        disable_raw_mode()?;
        let mut captured = Captured::default();
        let mut text = if live {
            Some(self.live_page("")?)
        } else {
            None
        };
        let mut size = self.screen.size()?;
        let mut child = program.spawn()?;
        // The writing ends of the pipe are the program's alone, so that it closes with it.
        drop(program);
        let chunks = read_output(output)?;
        let (mut ticks, mut last) = (0u16, Instant::now());
        loop {
            match chunks.recv_timeout(POLL) {
                Ok(bytes) => {
                    let answered =
                        text.as_ref().is_some_and(LiveText::open) && last.elapsed() > QUESTION;
                    last = Instant::now();
                    if answered {
                        captured.answered();
                    }
                    let new = captured.push(&bytes);
                    if let Some(text) = &mut text {
                        let mut new = text.feed(&new, answered);
                        if !text.open() {
                            // What the user types is in the column of the page too.
                            new.push_str(&text.margin());
                        }
                        write_raw(&new)?;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
                // Something it left behind may still hold the pipe.
                Err(RecvTimeoutError::Timeout) if child.try_wait()?.is_some() => break,
                Err(RecvTimeoutError::Timeout) if live => {
                    if size != self.screen.size()? {
                        size = self.screen.size()?;
                        text = Some(self.live_page(captured.text())?);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    ticks = ticks.wrapping_add(1);
                    if ticks >= QUICK {
                        // The terminal shows what is typed meanwhile: a page in colour covers it.
                        if ticks == QUICK || (self.screen.look.coloured() && ticks % 10 == 0) {
                            self.screen.repaint()?;
                        }
                        self.running_page(ticks)?;
                    }
                }
            }
            if self.pause(child.id())? {
                size = self.screen.size()?;
                if live {
                    text = Some(self.live_page(captured.text())?);
                }
            }
            if self.signals.terminal_is_gone() {
                // For the program too.
                return Ok(Ending {
                    code: None,
                    text: String::new(),
                });
            }
            if self.signals.terminate.load(Ordering::SeqCst) && !as_root {
                child.kill()?;
                break;
            }
            // A program of root cannot be ended from here, and it must not be left on the terminal of
            // the user: the menu ends after it.
        }
        Ok(Ending {
            code: child.wait()?.code(),
            text: captured.text().to_string(),
        })
    }

    /// Ctrl-Z: the terminal stopped the program `pid` already. Gives the screen back, stops here too,
    /// and takes the screen again when the shell goes on with both. True when that happened. Without
    /// a shell to go on with them the kernel stops no program, and nothing stops here either.
    fn pause(&mut self, pid: u32) -> io::Result<bool> {
        if !self.signals.stop.swap(false, Ordering::SeqCst) || !stopped(pid) {
            return Ok(false);
        }
        write_raw("\x1b[r\x1b[0m")?;
        execute!(io::stdout(), LeaveAlternateScreen, cursor::Show)?;
        signal_hook::low_level::emulate_default_handler(SIGTSTP)?;
        execute!(io::stdout(), EnterAlternateScreen, cursor::Hide)?;
        self.screen.repaint()?;
        Ok(true)
    }

    fn running_page(&mut self, ticks: u16) -> io::Result<()> {
        let ((title, command), look) = (self.chosen(), self.screen.look);
        let width = self.width()?;
        self.lock.step(width);
        let lock = &self.lock;
        self.screen.draw(|frame| {
            let below = render_running(frame, title, &command, ticks, look);
            lock.draw(frame.buffer_mut(), look, below);
            below
        })?;
        Ok(())
    }

    /// Draws the page of a program that talks, with `so_far` on it. Below its head, the terminal
    /// scrolls the text by itself.
    fn live_page(&mut self, so_far: &str) -> io::Result<LiveText> {
        let ((title, command), look) = (self.chosen(), self.screen.look);
        self.screen.repaint()?;
        let top = self
            .screen
            .draw(|frame| render_live(frame, title, &command, look))?;
        let Size { width, height } = self.screen.size()?;
        let page = measure(Rect::new(0, 0, width, height), look);
        // A region needs two rows.
        let first = top.saturating_add(1).min(height.saturating_sub(1)).max(1);
        write_raw(&format!(
            "\x1b[{first};{height}r\x1b[{first};1H{}\x1b[?25h",
            look.page_sequence()
        ))?;
        let mut text = LiveText::new(page.left, page.width);
        write_raw(&text.feed(so_far, false))?;
        Ok(text)
    }

    /// Raw mode again after a run or a password.
    fn back_to_keys(&mut self) -> io::Result<()> {
        write_raw("\x1b[r\x1b[0m\x1b[?25l")?;
        enable_raw_mode()?;
        // A Ctrl-C was for the program (same process group).
        self.signals.interrupt.store(false, Ordering::SeqCst);
        self.signals.stop.store(false, Ordering::SeqCst);
        self.screen.repaint()
    }

    /// Keys typed before a page answer nothing on it. A read stays asked for, so this is never
    /// called before a program that reads the terminal: the read would take its first line.
    fn drop_keys(&mut self) {
        while let Poll::Keys(_) = self.keys.next(TYPED_AHEAD) {}
    }

    /// Shows how a run ended, until a key.
    fn finish(&mut self, ending: Ending) -> io::Result<Next> {
        self.drop_keys();
        let (title, command) = self.chosen();
        let good = ending.code == Some(0);
        self.menu.run_finished(ending.code);
        let ended = self.menu.take_notice();
        let note = if good { command } else { ended };
        let mut report = Report::new(title, note, good, &ending.text);
        if self.menu.chosen_talks() {
            report.to_end();
        }
        if good {
            self.lock.joy();
        } else {
            self.lock.worry();
        }
        self.screen.repaint()?;
        let look = self.screen.look;
        loop {
            // A signal ends the menu here too (F-059 of GitHub #965).
            if self.signals.any() {
                return Ok(Next::Leave(self.signals.exit_code()));
            }
            let width = self.width()?;
            self.lock.step(width);
            let lock = &self.lock;
            self.screen.draw(|frame| {
                let below = render_report(frame, &mut report, look);
                lock.draw(frame.buffer_mut(), look, below);
                below
            })?;
            match self.keys.next(POLL) {
                Poll::Idle => {}
                Poll::Closed => return Ok(Next::Leave(EXIT_HANGUP)),
                Poll::Keys(pressed) => {
                    for key in pressed {
                        match key {
                            Key::Up | Key::Down => report.scroll(key),
                            Key::Enter | Key::Quit | Key::Char('q') => return Ok(Next::Menu),
                            Key::Char(_) => {}
                        }
                    }
                }
            }
        }
    }

    /// Gives the whole terminal to a full-screen program.
    fn hand_over(&mut self, tool: Tool, path: PathBuf, args: &[String]) -> io::Result<Next> {
        let os_args: Vec<std::ffi::OsString> = args.iter().map(std::ffi::OsString::from).collect();
        restore_terminal();
        // shortcut: without a shell a Ctrl-Z here stops the menu for good (closing the window ends it);
        // to watch the program as `pause` does when the packages install `soos-setup`.
        self.signals.handed.store(true, Ordering::SeqCst);
        let status = command(&path, tool, &os_args).status();
        self.signals.handed.store(false, Ordering::SeqCst);
        enable_raw_mode()?;
        execute!(io::stdout(), EnterAlternateScreen, cursor::Hide)?;
        self.back_to_keys()?;
        if self.signals.terminate.load(Ordering::SeqCst) {
            return Ok(Next::Leave(self.signals.exit_code()));
        }
        self.finish(match status {
            Ok(status) => Ending {
                code: status.code(),
                text: "It had the whole screen.".to_string(),
            },
            Err(e) => cannot_run(tool, &path, &e),
        })
    }

    /// True when `sudo` runs a command without a question. Else the notice of the menu says why,
    /// unless the user stopped it with Ctrl-C.
    fn password(&mut self, sudo: &Path) -> io::Result<bool> {
        self.used_sudo = true;
        // A `sudo` that cannot be started gives no rights: the same as one that refuses.
        let granted = || quiet(elevate::ticket(sudo)).is_ok_and(|status| status.success());
        if granted() {
            return Ok(true);
        }
        let accepted = self.ask_password(sudo).is_ok_and(|status| status.success());
        let stopped = self.signals.any();
        self.back_to_keys()?;
        if !stopped && accepted && granted() {
            return Ok(true);
        }
        self.drop_keys();
        if !stopped {
            self.lock.worry();
            self.menu.sudo_failed(if accepted {
                "This PC asks for the password at every command."
            } else {
                "That did not work. Check the password, and that this account may administer this PC."
            });
        }
        Ok(false)
    }

    /// `sudo` reads the password itself, on the page. All that it writes, like its lecture to a new
    /// user, scrolls below the band.
    fn ask_password(&mut self, sudo: &Path) -> io::Result<ExitStatus> {
        let look = self.screen.look;
        let left = self.password_page()?;
        let pad = " ".repeat(usize::from(left));
        let mut prompt = format!("{pad}{PASSWORD}");
        let version = elevate::version(sudo).stdin(Stdio::null()).output()?;
        if left > 0 && version.stdout.starts_with(b"Sudo version ") {
            // It writes "Sorry, try again." at the left edge, then this prompt again: the prompt moves
            // the line above it under the text, and draws its field (`get_password` of setup.sh).
            let field = usize::from(self.width()?).saturating_sub(PASSWORD.len());
            prompt = format!(
                "\x1b[A\r\x1b[{left}@\x1b[B{prompt}\x1b[?7l{}{}{}\x1b[?7h\x1b[{}G",
                look.field_sequence(),
                " ".repeat(field),
                look.page_sequence(),
                pad.len().saturating_add(PASSWORD.len()).saturating_add(1)
            );
        }
        disable_raw_mode()?;
        let mut size = self.screen.size()?;
        let mut child: Child = elevate::ask(sudo, &prompt).spawn()?;
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(status);
            }
            // Only a terminal that is gone ends the wait: left alone, `sudo` would take the next line
            // typed in the shell as the password. Another signal ends the menu after `sudo`.
            if self.signals.terminal_is_gone() {
                return Err(io::Error::from(io::ErrorKind::Interrupted));
            }
            if self.pause(child.id())? || size != self.screen.size()? {
                size = self.screen.size()?;
                let left = self.password_page()?;
                let column = usize::from(left).saturating_add(PASSWORD.len());
                write_raw(&format!("\x1b[{}G", column.saturating_add(1)))?;
            }
            thread::sleep(POLL);
        }
    }

    /// Draws the page of the password, with the cursor at the start of the row of its field. Returns
    /// the columns before the page.
    fn password_page(&mut self) -> io::Result<u16> {
        let ((title, command), look) = (self.chosen(), self.screen.look);
        self.lock.hides();
        let lock = &self.lock;
        self.screen.repaint()?;
        let row = self.screen.draw(|frame| {
            let row = render_password(frame, title, &command, look);
            // Below the rows of three tries.
            lock.draw(frame.buffer_mut(), look, row.saturating_add(6));
            row
        })?;
        let Size { width, height } = self.screen.size()?;
        let page = measure(Rect::new(0, 0, width, height), look);
        let region = if height.saturating_sub(row) > 8 {
            format!(
                "\x1b[{};{}r",
                page.top.saturating_add(1),
                row.saturating_add(5)
            )
        } else {
            "\x1b[r".to_string()
        };
        write_raw(&format!(
            "{region}\x1b[{};1H{}\x1b[?25h",
            row.saturating_add(1),
            look.page_sequence()
        ))?;
        Ok(page.left)
    }
}

/// True when the process `pid` is stopped, or stops within a moment.
fn stopped(pid: u32) -> bool {
    (0..10).any(|_| {
        thread::sleep(Duration::from_millis(20));
        // `PID (NAME) STATE …`, where NAME can hold anything.
        std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .is_ok_and(|stat| stat.rsplit(')').next().is_some_and(|s| s.starts_with(" T")))
    })
}

fn cannot_run(tool: Tool, path: &Path, e: &io::Error) -> Ending {
    Ending {
        code: Some(i32::from(exit_code_of_error(e))),
        text: failure_message(tool, path, e),
    }
}

/// The interactive menu: returns its exit code after the full screen is left.
pub fn run_menu(is_root: bool, signals: &Signals) -> u8 {
    install_panic_hook();
    let mut keys = match KeyReader::spawn(io::stdin()) {
        Ok(keys) => keys,
        Err(_) => {
            say("soos-cli: the terminal input cannot be read.");
            return EXIT_HANGUP;
        }
    };
    let screen = match Screen::open(Look::detect()) {
        Ok(screen) => screen,
        Err(_) => {
            say("soos-cli: the terminal failed; the menu stopped.");
            return EXIT_HANGUP;
        }
    };
    let mut menu = Menu::new(is_root);
    let sudo = elevate::find_sudo().filter(|_| !is_root);
    if sudo.is_some() {
        menu.allow_sudo();
    }
    let mut session = Session {
        screen,
        menu,
        lock: Padlock::new(std::process::id()),
        signals,
        keys: &mut keys,
        sudo,
        used_sudo: false,
    };
    // A terminal that cannot be written or read any more is gone.
    let code = session.drive().unwrap_or(EXIT_HANGUP);
    if let (true, Some(sudo)) = (session.used_sudo, &session.sudo) {
        let _ = quiet(elevate::forget(sudo));
    }
    session.screen.leave(code)
}
