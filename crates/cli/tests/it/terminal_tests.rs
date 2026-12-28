//! SCM11: the real menu on a pseudo-terminal (`script` of util-linux), next to fake programs: a
//! result is shown inside the one full screen, and every way out gives the terminal back.

use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(30);
const OPEN: &str = "\x1b[?1049h";
const CLOSE: &str = "\x1b[?1049l";

struct Screen {
    dir: tempfile::TempDir,
    child: Child,
    keys: ChildStdin,
    seen: Arc<Mutex<Vec<u8>>>,
    from: usize,
}

fn program(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\n{body}\n")).expect("write program");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod program");
}

impl Screen {
    /// The menu, with `admin` as the body of its `soos-admin`.
    fn start(admin: &str) -> Self {
        Self::start_on("xterm-256color", admin)
    }

    fn start_on(term: &str, admin: &str) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("soos-cli-tty")
            .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
            .expect("scratch dir");
        let cli = dir.path().join("soos-cli");
        fs::hard_link(env!("CARGO_BIN_EXE_soos-cli"), &cli)
            .or_else(|_| fs::copy(env!("CARGO_BIN_EXE_soos-cli"), &cli).map(|_| ()))
            .expect("soos-cli");
        program(&dir.path().join("soos-admin"), admin);
        // `echo` runs once soos-cli ended, on the screen that it gave back.
        let line = format!(
            "trap : INT; trap '' HUP; stty rows 30 cols 100; '{}'; code=$?; echo $code > '{}'; echo \"left with $code\"; stty -a",
            cli.display(),
            dir.path().join("code").display()
        );
        let mut child = Command::new("/usr/bin/script")
            .args(["-q", "-e", "-c", &line, "/dev/null"])
            .env_clear()
            .env("TERM", term)
            .env("SHELL", "/bin/sh")
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("script (util-linux) is required");
        let keys = child.stdin.take().expect("stdin");
        let mut out = child.stdout.take().expect("stdout");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n) = out.read(&mut buf) {
                if n == 0 {
                    break;
                }
                sink.lock().unwrap().extend_from_slice(&buf[..n]);
            }
        });
        Self {
            dir,
            child,
            keys,
            seen,
            from: 0,
        }
    }

    fn all(&self) -> String {
        String::from_utf8_lossy(&self.seen.lock().unwrap()).into_owned()
    }

    /// Waits until `text` was written after the last match.
    fn wait(&mut self, text: &str) {
        let start = Instant::now();
        loop {
            let all = self.all();
            if let Some(at) = all[self.from..].find(text) {
                self.from = self.from.saturating_add(at).saturating_add(text.len());
                return;
            }
            assert!(start.elapsed() < WAIT, "{text:?} never came: {all:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn press(&mut self, keys: &str) {
        std::thread::sleep(Duration::from_millis(300));
        self.keys.write_all(keys.as_bytes()).expect("keys");
        self.keys.flush().expect("flush");
    }

    /// Sends SIGTERM to the menu, whose number is `pid`.
    fn terminate(&self, pid: &str) {
        let killed = Command::new("/bin/kill")
            .args(["-TERM", pid])
            .status()
            .expect("kill");
        assert!(killed.success());
    }

    /// A key ends the opening, and does nothing else.
    fn skip_opening(&mut self) {
        self.wait(OPEN);
        self.press(" ");
        self.wait("Quit");
    }
}

/// A test that fails closes its terminal: else the menu would wait for a key for ever.
impl Drop for Screen {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn test_scm11_a_result_is_shown_without_leaving_the_screen() {
    let mut s = Screen::start("echo \"answer: $1\"; echo problem >&2; exit 3");
    s.skip_opening();
    s.press("\r");
    s.wait("exit 3");
    s.wait("answer:");
    s.wait("problem");
    s.wait("menu");
    s.press("\r");
    s.wait("Quit");
    s.press("q");
    s.wait("left with 0");
    let all = s.all();
    assert_eq!(all.matches(OPEN).count(), 1, "one screen, opened once");
    assert_eq!(all.matches(CLOSE).count(), 1, "and left once");
    s.wait(" echo ");
    assert!(all.contains("\x1b[?25h"), "the cursor is back");
}

#[test]
fn test_scm11_ctrl_c_stops_the_program_and_not_the_menu() {
    let mut s = Screen::start("exec sleep 60");
    s.skip_opening();
    s.press("\r");
    s.wait("Ctrl-C");
    s.press("\x03");
    s.wait("signal");
    s.press("\r");
    s.wait("Quit");
    s.press("q");
    s.wait("left with 0");
}

/// What a program leaves behind may keep its output open: the result does not wait for it.
#[test]
fn test_scm11_a_process_left_behind_does_not_hold_the_menu() {
    let mut s = Screen::start("sleep 60 & echo done");
    s.skip_opening();
    s.press("\r");
    let start = Instant::now();
    s.wait("done");
    assert!(start.elapsed() < Duration::from_secs(20));
    s.wait("menu");
    s.press("q");
    s.wait("Quit");
    s.press("q");
    s.wait("left with 0");
}

/// A page in plain text clears the screen first, and must not ask the terminal anything for it: the
/// answer would come among the keys.
#[test]
fn test_scm11_a_terminal_without_colours_works_the_same() {
    let mut s = Screen::start_on("xterm", "echo fine");
    s.wait("Quit");
    s.press("\r");
    s.wait("fine");
    s.wait("menu");
    s.press("\r");
    s.wait("Quit");
    s.press("q");
    s.wait("left with 0");
    assert!(!s.all().contains("\x1b[6n"), "where is the cursor?");
}

/// F-059 of GitHub #965: a signal ends the menu while it shows a result.
#[test]
fn test_scm11_a_signal_at_the_result_ends_the_menu() {
    // The program answers with the process of the menu, which waits for it.
    let mut s = Screen::start("echo \"pid=$PPID.\"");
    s.skip_opening();
    s.press("\r");
    s.wait("pid=");
    s.wait("menu");
    let all = s.all();
    let pid = all.split("pid=").nth(1).and_then(|r| r.split('.').next());
    s.terminate(pid.expect("pid"));
    s.wait("left with 130");
    assert!(s.all().contains(CLOSE), "the terminal is given back");
}

#[test]
fn test_scm11_a_signal_during_a_run_ends_both() {
    // The number of the menu goes through a file: the page shows nothing before the end.
    let mut s = Screen::start("echo $PPID > \"$(dirname \"$0\")/menu\"; exec sleep 60");
    s.skip_opening();
    s.press("\r");
    s.wait("Ctrl-C");
    let pid = fs::read_to_string(s.dir.path().join("menu")).expect("menu");
    s.terminate(pid.trim());
    s.wait("left with 130");
    assert!(s.all().contains(CLOSE), "the terminal is given back");
}

/// The window is closed: exit 129, never a panic (101).
#[test]
fn test_scm11_a_closed_terminal_ends_the_menu() {
    for running in [false, true] {
        let mut s = Screen::start("exec sleep 60");
        s.skip_opening();
        if running {
            s.press("\r");
            s.wait("Ctrl-C");
        }
        s.child.kill().expect("close the terminal");
        let start = Instant::now();
        let code = s.dir.path().join("code");
        while fs::read_to_string(&code).map_or(true, |c| c.is_empty()) {
            assert!(start.elapsed() < WAIT, "running {running}: still there");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(fs::read_to_string(&code).expect("code"), "129\n");
    }
}
