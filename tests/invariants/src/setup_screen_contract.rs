//! One command, one screen: `./setup.sh` (GitHub #901; ADR 2026-12-23 "One Command, One Screen:
//! `./setup.sh`"; spec `AI/architect_spec_setup_single_screen.md`; rows SSC1-SSC41).
//!
//! A child module of `setup_contract`, so that it reuses its fake checkout. The screen runs on a
//! pseudo-terminal given by `script` (util-linux) and is driven key by key: a key is sent only
//! once the text it answers is on the screen. No real `sudo`, camera, package manager or
//! Tailscale is reachable.

use super::*;
use std::io::{Read, Write};
use std::process::{Child, ChildStdin};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SCREEN: &str = "setup.sh";
const WAIT: Duration = Duration::from_secs(30);
/// Draws the slats and the logo of the screen.
const SLATS: &str = "scripts/setup_slats.awk";
const ENTER: &str = "\r";
const DOWN: &str = "\x1b[B";

const LEAVE_SCREEN: &str = "\x1b[?1049l";
const ENTER_SCREEN: &str = "\x1b[?1049h";

/// `sudo -v` asks on the terminal like the real one and records a ticket; the other forms
/// delegate to the harness stub.
const STUB_SUDO_TICKET: &str = r#"
case "${1:-} ${2:-}" in
    "-n -v") echo refresh >> "${STUB_STATE}/refresh"; [[ -e "${STUB_STATE}/ticket" ]]; exit ;;
    "-v -p") printf '%s' "$3" > /dev/tty; IFS= read -rs _ < /dev/tty; touch "${STUB_STATE}/ticket"; exit 0 ;;
    "--version ") echo "Sudo version 1.9.16"; exit 0 ;;
    "-k ") rm -f "${STUB_STATE}/ticket"; exit 0 ;;
    "-n --") [[ -e "${STUB_STATE}/ticket" ]] || { echo "sudo: a password is required" >&2; exit 1; }; shift ;;
    "-- "*) echo "sudo would ask under the progress bar" >&2; exit 97 ;;
esac
exec "$(dirname "$0")/sudo.run" "$@"
"#;

/// An engine that only records how it was called; its Tailscale side follows files of the state
/// directory.
const STUB_ENGINE: &str = r#"
printf '[DETECT] distribution: Arch Linux (family: arch)\n'
# As long as the output of a real build.
printf 'x%.0s\n' {1..150000}
[[ " $* " == *" --only-phase pam "* ]] && printf '[DONE] pam: already done\n'
# As the real engine (SRD19): an option of the companion for a file it cannot write is refused.
config="${HOME}/.config/soos/remote.toml"
if [[ " $* " == *" --funnel "* && ( -L "${config}" || ( -e "${config}" && ! -r "${config}" ) ) ]]; then
    echo '[ERROR] The phone companion options cannot be applied: unsafe path'
    exit 2
fi
if [[ " $* " == *" --no-enroll "* && " $* " != *" --no-remote "* ]]; then
    if [[ "$(cat "${STUB_STATE}/ts" 2>/dev/null)" == Running ]]; then
        touch "${STUB_STATE}/published"
        mkdir -p "${HOME}/.local/bin"
        cp "${STUB_FAKES}/soos-remote" "${HOME}/.local/bin/soos-remote"
        exit "${STUB_PUBLISH_RC:-0}"
    else
        echo NeedsLogin > "${STUB_STATE}/ts"
    fi
fi
exit 0
"#;

const STUB_EXPOSURE: &str = r#"
case "${1:-}" in
    detect)
        printf 'state=%s\ncaps_https=yes\n' "$(cat "${STUB_STATE}/ts" 2>/dev/null || echo absent)"
        [[ -e "${STUB_STATE}/published" ]] && echo handler=ours || echo handler=none ;;
    prepare) echo "[INFO]  Sign in to Tailscale"; echo "https://login.tailscale.com/a/SECRETLINK"; echo Running > "${STUB_STATE}/ts" ;;
esac
"#;

const STUB_REMOTE: &str = r#"
case "${1:-}" in
    phone) echo "QRSECRET"; touch "${STUB_STATE}/passkey" ;;
    passkeys) if [[ -e "${STUB_STATE}/passkey" ]]; then echo "1  kind=synced"; else echo "No passkey registered."; fi ;;
esac
"#;

/// The stock Arch `system-auth` (pambase), the stack the engine activates.
const STOCK_STACK: &str = "#%PAM-1.0\n\
auth       required                    pam_faillock.so      preauth\n\
-auth      [success=2 default=ignore]  pam_systemd_home.so\n\
auth       [success=1 default=bad]     pam_unix.so          try_first_pass nullok\n\
auth       [default=die]               pam_faillock.so      authfail\n\
auth       optional                    pam_permit.so\n\
auth       required                    pam_env.so\n\
auth       required                    pam_faillock.so      authsucc\n\
account    required                    pam_unix.so\n\
password   required                    pam_unix.so\n\
session    required                    pam_unix.so\n";

fn screen_harness(tag: &str) -> Harness {
    let h = Harness::new(&format!("screen_{tag}"));
    fs::create_dir_all(h.root.join("etc/pam.d")).expect("pam.d");
    fs::write(h.root.join("etc/pam.d/system-auth"), STOCK_STACK).expect("system-auth");
    let real = workspace_root().join(SCREEN);
    assert!(
        real.is_file(),
        "./setup.sh must exist at the repository root"
    );
    fs::copy(&real, h.repo.join(SCREEN)).expect("copy setup.sh");
    fs::copy(workspace_root().join(SLATS), h.repo.join(SLATS)).expect("copy the slats");
    let header = format!("#!{}\n", bash_path().display());
    let stub = |body: &str| format!("{header}{STUB_PROLOGUE}{body}");
    fs::rename(h.stubs.join("sudo"), h.stubs.join("sudo.run")).expect("keep sudo stub");
    write_exec(
        &h.stubs.join("sudo"),
        &format!("{header}{STUB_SUDO_TICKET}"),
    );
    write_exec(&h.dir.join("fakes/soos-remote"), &stub(STUB_REMOTE));
    let path_var = std::env::var_os("PATH").expect("PATH");
    for tool in ["stty", "setsid", "awk"] {
        let found = std::env::split_paths(&path_var)
            .map(|d| d.join(tool))
            .find(|p| is_executable(p))
            .expect(tool);
        std::os::unix::fs::symlink(found, h.dir.join("tools").join(tool)).expect("link");
    }
    h
}

/// Replaces the engine and the exposure helper by recorders (phone flow only).
fn stub_engine(h: &Harness) {
    let header = format!("#!{}\n", bash_path().display());
    for (rel, body) in [
        ("scripts/setup.sh", STUB_ENGINE),
        ("scripts/setup_exposure.sh", STUB_EXPOSURE),
    ] {
        write_exec(&h.repo.join(rel), &format!("{header}{STUB_PROLOGUE}{body}"));
    }
}

/// The text a person reads: the bytes without their terminal sequences.
fn visible(bytes: &[u8]) -> String {
    let mut out = Vec::new();
    let mut it = bytes.iter().copied();
    while let Some(b) = it.next() {
        if b != 0x1b {
            out.push(b);
        } else if it.next() == Some(b'[') {
            // A CSI sequence ends with a byte of 0x40..=0x7e.
            let _ = it.find(|b| (0x40..=0x7e).contains(b));
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

struct Screen {
    child: Child,
    keys: ChildStdin,
    seen: Arc<Mutex<Vec<u8>>>,
    from: usize,
}

impl Screen {
    fn start(h: &Harness, args: &[&str]) -> Self {
        Self::start_with_rows(h, args, 24)
    }

    fn start_with_rows(h: &Harness, args: &[&str], rows: u16) -> Self {
        Self::start_after(h, args, rows, "")
    }

    /// `first`: shell commands run in the terminal before the screen.
    fn start_after(h: &Harness, args: &[&str], rows: u16, first: &str) -> Self {
        fs::write(&h.log, "").expect("reset log");
        let quote = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
        let mut line = vec![
            format!("stty rows {rows} cols 80; {first} exec"),
            quote(&bash_path().display().to_string()),
            quote(&h.repo.join(SCREEN).display().to_string()),
        ];
        line.extend(h.fake_root_args().iter().map(|a| quote(a)));
        line.extend(args.iter().map(|a| quote(a)));
        let mut cmd = Command::new("/usr/bin/script");
        cmd.args(["-q", "-e", "-c", &line.join(" "), "/dev/null"])
            .current_dir(&h.dir)
            .env_clear()
            .env("TERM", "xterm-256color")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for (k, v) in &h.env {
            cmd.env(k, v);
        }
        let mut child = cmd.spawn().expect("script (util-linux) is required");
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
            child,
            keys,
            seen,
            from: 0,
        }
    }

    fn all(&self) -> String {
        String::from_utf8_lossy(&self.seen.lock().unwrap()).into_owned()
    }

    /// Waits for `text` after the last match, then sends `key`.
    fn answer(&mut self, text: &str, key: &str) {
        let end = Instant::now() + WAIT;
        loop {
            {
                let seen = visible(&self.seen.lock().unwrap());
                if let Some(at) = seen[self.from..].find(text) {
                    self.from += at + text.len();
                    break;
                }
            }
            assert!(
                Instant::now() < end,
                "{text:?} never appeared:\n{}",
                visible(&self.seen.lock().unwrap())
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        // The question is read after the page is drawn: its last line names the keys. Earlier keys are
        // dropped, and on a busy machine the title can be there long before that line.
        let end = Instant::now() + Duration::from_secs(5);
        while [ENTER, DOWN].contains(&key)
            && !visible(&self.seen.lock().unwrap())[self.from..].contains("Quit")
            && Instant::now() < end
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(150));
        self.keys.write_all(key.as_bytes()).expect("send key");
        self.keys.flush().expect("flush key");
    }

    fn finish(mut self) -> (i32, String) {
        let end = Instant::now() + WAIT;
        let status = loop {
            if let Some(status) = self.child.try_wait().expect("wait") {
                break status;
            }
            assert!(Instant::now() < end, "never ended:\n{}", self.all());
            std::thread::sleep(Duration::from_millis(20));
        };
        std::thread::sleep(Duration::from_millis(100));
        (status.code().unwrap_or(-1), self.all())
    }
}

/// A test that fails closes its terminal, and so ends its screen: else it would wait for a key for ever.
impl Drop for Screen {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn log_file(h: &Harness) -> PathBuf {
    h.home.join(".local/state/soos/setup.log")
}

/// Welcome, password, "Later" for the phone, last page.
fn no_phone(s: &mut Screen) {
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "secret-word\r");
    s.answer("Add your phone?", ENTER);
    s.answer("soos is ready", ENTER);
}

/// SSC1: executable strict bash, no `eval`, the password belongs to `sudo` alone.
#[test]
fn test_ssc1_static_rules() {
    let path = workspace_root().join(SCREEN);
    let mode = fs::metadata(&path)
        .expect("./setup.sh")
        .permissions()
        .mode();
    assert_eq!(mode & 0o111, 0o111, "./setup.sh must be executable");
    let code: String = read_repo(SCREEN)
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .map(|l| format!("{l}\n"))
        .collect();
    assert!(code.contains("set -euo pipefail"));
    assert!(code.contains("umask 077"));
    assert!(code.contains("trap '' TSTP"));
    for banned in [
        "eval ",
        "sudo -S",
        "--stdin",
        "ASKPASS",
        "/etc/pam.d",
        "curl ",
        "wget ",
        "-rsn1 -t", // bash can swallow a key that comes when a timed read ends
    ] {
        assert!(
            !code.contains(banned),
            "./setup.sh must not contain {banned:?}"
        );
    }
}

/// SSC2: from the first key to the last page in one screen, in the expected order.
#[test]
fn test_ssc2_one_screen_from_start_to_ready() {
    let h = screen_harness("happy");
    let mut s = Screen::start(&h, &[]);
    no_phone(&mut s);
    let (code, screen) = s.finish();
    assert_eq!(code, 0, "{screen}");
    assert_eq!(screen.matches(ENTER_SCREEN).count(), 1, "one screen only");
    assert_eq!(
        screen.matches(LEAVE_SCREEN).count(),
        1,
        "left once, at the end"
    );
    for noise in [
        "[DONE]",
        "[PLAN]",
        "[INFO]",
        "[DETECT]",
        "Compiling",
        "secret-word",
    ] {
        assert!(
            !screen.contains(noise),
            "{noise:?} on the screen:\n{screen}"
        );
    }
    let lines = h.log_lines();
    let order = [
        find_line(&lines, &["pacman -S"]),
        find_line(&lines, &["cargo build --release --locked --workspace"]),
        find_line(&lines, &["install.sh"]),
    ];
    assert!(order.is_sorted(), "{order:?}\n{lines:#?}");
}

/// SSC3: the log is private and holds the engine output, never the password.
#[test]
fn test_ssc3_private_log() {
    let h = screen_harness("log");
    let mut s = Screen::start(&h, &[]);
    no_phone(&mut s);
    assert_eq!(s.finish().0, 0);
    let log = fs::read_to_string(log_file(&h)).expect("log");
    let mode = fs::metadata(log_file(&h)).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert!(log.contains("[DONE] build"));
    assert!(!log.contains("secret-word"), "the password is in the log");
}

/// SSC4: a log path that is a symbolic link is never written through.
#[test]
fn test_ssc4_log_never_follows_a_link() {
    let h = screen_harness("loglink");
    let target = h.dir.join("precious");
    fs::write(&target, "keep").unwrap();
    fs::create_dir_all(log_file(&h).parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&target, log_file(&h)).unwrap();
    let mut s = Screen::start(&h, &[]);
    no_phone(&mut s);
    assert_eq!(s.finish().0, 0);
    assert_eq!(fs::read_to_string(&target).unwrap(), "keep");
}

/// SSC5: quitting on the first page runs nothing.
#[test]
fn test_ssc5_quit_changes_nothing() {
    let h = screen_harness("quit");
    let mut s = Screen::start(&h, &[]);
    s.answer("Enter  Start", "q");
    let (code, screen) = s.finish();
    assert_ne!(code, 0);
    assert!(screen.contains(LEAVE_SCREEN));
    let lines = h.log_lines();
    assert!(
        !lines
            .iter()
            .any(|l| l.starts_with("uid=0") || l.contains("cargo")),
        "{lines:#?}"
    );
}

/// SSC6: refused before anything runs: no terminal, SSH, root, an unknown option.
#[test]
fn test_ssc6_refusals() {
    let mut h = screen_harness("refuse");
    let out = Command::new(bash_path())
        .arg(h.repo.join(SCREEN))
        .env_clear()
        .envs(h.env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(code(&out), 2, "no terminal: {}", text(&out));
    let (rc, screen) = Screen::start(&h, &["--pam", "off"]).finish();
    assert_eq!(rc, 2);
    assert!(screen.contains("scripts/setup.sh"), "{screen}");
    h.set_env("SSH_CONNECTION", "192.0.2.1 1 192.0.2.2 22");
    assert_eq!(Screen::start(&h, &[]).finish().0, 2, "SSH");
    h.env.retain(|(k, _)| k != "SSH_CONNECTION");
    h.set_env("STUB_AS_ROOT", "1");
    assert_eq!(Screen::start(&h, &[]).finish().0, 2, "root");
    assert!(h.log_lines().is_empty(), "{:#?}", h.log_lines());
}

/// SSC7: a failed build is one sentence and a retry that goes on to the end.
#[test]
fn test_ssc7_failure_then_try_again() {
    let h = screen_harness("retry");
    let cargo = h.dir.join("fakes/cargo");
    let real = h.dir.join("fakes/cargo.real");
    fs::rename(&cargo, &real).unwrap();
    let flaky = format!(
        "#!{}\nif [[ ! -e '{m}' ]]; then : > '{m}'; exit 101; fi\nexec '{r}' \"$@\"\n",
        bash_path().display(),
        m = h.state.join("failed_once").display(),
        r = real.display()
    );
    write_exec(&cargo, &flaky);
    write_exec(&h.stubs.join("cargo"), &flaky);
    let mut s = Screen::start(&h, &[]);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("could not be built", "");
    s.answer("Try again", ENTER);
    s.answer("Add your phone?", ENTER);
    s.answer("soos is ready", ENTER);
    let (code, screen) = s.finish();
    assert_eq!(code, 0, "{screen}");
    assert_eq!(screen.matches(ENTER_SCREEN).count(), 1);
}

/// SSC7: a PC that soos refuses is told why, not how many errors there were.
#[test]
fn test_ssc7_refused_pc_shows_the_reason() {
    let h = screen_harness("refused");
    fs::remove_file(h.stubs.join("systemctl")).expect("no systemctl");
    let mut s = Screen::start(&h, &[]);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("This PC is not ready for soos", "");
    s.answer("systemctl", "q");
    let (code, screen) = s.finish();
    assert_ne!(code, 0);
    assert!(!screen.contains("Preflight failed"), "{screen}");
}

/// SSC8: a second run goes to the end again, and read-only leftovers of the build cache do not
/// stop it.
#[test]
fn test_ssc8_second_run_resumes() {
    let h = screen_harness("again");
    let mut s = Screen::start(&h, &[]);
    no_phone(&mut s);
    assert_eq!(s.finish().0, 0);
    // As the repository's own tests leave it; the engine refuses an unwritable build cache.
    let leftover = h.repo.join("target/leftover");
    fs::write(&leftover, "").unwrap();
    fs::set_permissions(&leftover, fs::Permissions::from_mode(0o444)).unwrap();
    let mut s = Screen::start(&h, &[]);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("Add your phone?", ENTER);
    s.answer("soos is ready", ENTER);
    assert_eq!(s.finish().0, 0);
}

/// SSC9: soos is ready without a face: nobody is enrolled and no face is checked, but the lock
/// screen is prepared, so that a face added in the app works at once. `scripts/setup.sh` alone
/// still wants the face first (SPA6).
#[test]
fn test_ssc9_ready_without_a_face() {
    let h = screen_harness("noface");
    let mut s = Screen::start(&h, &[]);
    no_phone(&mut s);
    let (code, screen) = s.finish();
    assert_eq!(code, 0, "{screen}");
    let lines = h.log_lines();
    assert!(!has_line(&lines, &["soos-enroll"]), "{lines:#?}");
    assert!(!has_line(&lines, &["test-pam"]), "{lines:#?}");
    let stack = fs::read_to_string(h.root.join("etc/pam.d/system-auth")).unwrap();
    assert!(stack.contains("pam_soos.so"), "{stack}");
    assert!(stack.contains("pam_unix.so"), "the password stays: {stack}");
}

/// SSC10: a daemon that lacks only its camera is ready, at once on a PC without one, after the
/// wait and with a warning when a camera does not start; never when anything else is missing. The
/// installer and the engine both ask so.
#[test]
fn test_ssc10_a_pc_without_a_camera_is_ready() {
    let dir = std::env::temp_dir().join(format!("soos_nocam_{}", std::process::id()));
    fs::remove_dir_all(&dir).ok();
    for sub in ["empty", "webcam"] {
        fs::create_dir_all(dir.join(sub)).unwrap();
    }
    fs::write(dir.join("webcam/video0"), "").unwrap();
    fs::write(dir.join("manifest.toml"), "").unwrap();
    let socket = dir.join("daemon.sock");
    let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let ready = |dev: Option<&str>, models: bool| {
        let admin = dir.join("soos-admin");
        write_exec(
            &admin,
            &format!(
                "#!/bin/sh\necho '{{\"socket_ready\": true, \"camera_ready\": false, \"models_verified\": {models}, \"is_healthy\": false}}'\nexit 1\n"
            ),
        );
        let mut cmd = Command::new(bash_path());
        cmd.arg(workspace_root().join("scripts/wait_daemon_ready.sh"))
            .arg("--socket")
            .arg(&socket)
            .arg("--manifest")
            .arg(dir.join("manifest.toml"))
            .arg("--admin")
            .arg(&admin)
            .args(["--timeout", "1"]);
        if let Some(dev) = dev {
            cmd.arg("--optional-camera").arg(dir.join(dev));
        }
        let out = cmd.output().expect("run");
        (code(&out) == 0, text(&out).contains("[WARN]"))
    };
    assert_eq!(ready(Some("empty"), true), (true, false));
    assert_eq!(ready(Some("webcam"), true), (true, true), "warned");
    assert!(!ready(Some("empty"), false).0, "models not verified");
    assert!(!ready(Some("webcam"), false).0, "models not verified");
    assert!(!ready(None, true).0, "only on request");
    fs::remove_dir_all(&dir).ok();
    for script in ["scripts/setup.sh", "scripts/install.sh"] {
        assert!(
            read_repo(script).contains("--optional-camera /dev"),
            "{script}"
        );
    }
}

/// SSC11: Ctrl-C reaches the engine, restores the terminal and drops the `sudo` ticket.
#[test]
fn test_ssc11_ctrl_c_restores_the_terminal() {
    let h = screen_harness("ctrlc");
    let slow = format!(
        "#!{}\necho started >> '{}'\nsleep 30\n",
        bash_path().display(),
        h.log.display()
    );
    write_exec(&h.dir.join("fakes/cargo"), &slow);
    write_exec(&h.stubs.join("cargo"), &slow);
    let mut s = Screen::start(&h, &[]);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    let begin = Instant::now();
    while !has_line(&h.log_lines(), &["started"]) {
        assert!(begin.elapsed() < WAIT, "{}", s.all());
        std::thread::sleep(Duration::from_millis(20));
    }
    s.answer("Build soos", "\x03");
    s.answer("stopped", "q");
    let (code, screen) = s.finish();
    assert_ne!(code, 0);
    assert!(
        begin.elapsed() < Duration::from_secs(20),
        "the build was not stopped"
    );
    assert_eq!(screen.matches(LEAVE_SCREEN).count(), 1);
    assert!(!h.state.join("ticket").exists(), "ticket kept");
}

/// An installed and enrolled PC whose engine and exposure helper are recorders.
fn phone_harness(tag: &str) -> Harness {
    let h = screen_harness(tag);
    stub_engine(&h);
    h
}

/// SSC12: phone flow: Tailscale installed, signed in, companion published, passkey awaited. The
/// link and the code are shown and never logged; Funnel stays off by default.
#[test]
fn test_ssc12_phone_in_the_same_screen() {
    let h = phone_harness("phone");
    let mut s = Screen::start_with_rows(&h, &[], 45);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("Add your phone?", DOWN);
    s.answer("Set up", ENTER);
    s.answer("Where will you use it?", ENTER);
    s.answer("Sign in", ENTER);
    s.answer("SECRETLINK", "");
    s.answer("QRSECRET", "");
    s.answer("soos is ready", ENTER);
    let (code, screen) = s.finish();
    assert_eq!(code, 0, "{screen}");
    assert_eq!(screen.matches(ENTER_SCREEN).count(), 1);
    assert!(!screen.contains("[INFO]"), "raw helper lines: {screen}");
    let log = fs::read_to_string(log_file(&h)).unwrap();
    assert!(!log.contains("SECRETLINK") && !log.contains("QRSECRET"));
    let lines = h.log_lines();
    let sign_in = find_line(
        &lines,
        &[
            "uid=0",
            "setup_exposure.sh prepare --action login --family arch",
            "--sign-in yes",
        ],
    );
    // Every engine call of the phone step carries the answer: the one that installs Tailscale and
    // the one that publishes (GitHub #934).
    let calls = phone_calls(&h);
    assert!(
        calls.iter().all(|l| l.contains("--funnel off")),
        "{calls:#?}"
    );
    let at: Vec<usize> = (0..lines.len())
        .filter(|&i| calls.contains(&lines[i]))
        .collect();
    let [install, publish] = at[..] else {
        panic!("two engine calls for the phone: {lines:#?}");
    };
    let pair = find_line(&lines, &["soos-remote phone"]);
    assert!(install < sign_in, "{lines:#?}");
    assert!(sign_in < publish && publish < pair, "{lines:#?}");
    assert!(!has_line(&lines, &["--funnel on"]));
}

/// SSC13: the engine reports cargo's counter only with `--progress`; the command is unchanged.
#[test]
fn test_ssc13_engine_progress_option() {
    for (h, extra, expected) in [
        (Harness::new("screen_no_progress"), None, "progress=/"),
        (
            screen_harness("progress"),
            Some("--progress"),
            "progress=always/80",
        ),
    ] {
        fs::write(h.state.join("ticket"), "").unwrap();
        let recorder = format!(
            "#!{}\nprintf 'progress=%s/%s\\n' \"${{CARGO_TERM_PROGRESS_WHEN:-}}\" \"${{CARGO_TERM_PROGRESS_WIDTH:-}}\" >> '{}'\nexec '{}' \"$@\"\n",
            bash_path().display(),
            h.log.display(),
            h.dir.join("fakes/cargo").display()
        );
        write_exec(&h.stubs.join("cargo"), &recorder);
        let mut args = vec!["--yes", "--no-enroll"];
        args.extend(extra);
        let out = h.run(&args);
        assert_eq!(code(&out), 0, "{}", text(&out));
        let lines = h.log_lines();
        assert!(lines.iter().any(|l| l == expected), "{extra:?}: {lines:#?}");
        find_line(&lines, &["cargo build --release --locked --workspace"]);
    }
}

/// SSC14: a stale package index is refreshed once, then the install is tried again; a second
/// failure stops the run.
#[test]
fn test_ssc14_stale_package_index_is_refreshed_once() {
    let h = Harness::new("screen_stale");
    h.os_release("PRETTY_NAME=\"Ubuntu 24.04\"\nID=ubuntu\nID_LIKE=debian\n");
    let apt = |fixes: bool| {
        format!(
            "#!{}\n{STUB_PROLOGUE}\nif [[ \"$1\" == update ]]; then {} exit 0; fi\n[[ -e \"${{STUB_STATE}}/fresh\" ]] || exit 100\nfor p in \"$@\"; do [[ \"$p\" == -* || \"$p\" == install ]] || touch \"${{STUB_STATE}}/pkg_${{p}}\"; done\n",
            bash_path().display(),
            if fixes { "touch \"${STUB_STATE}/fresh\";" } else { "" }
        )
    };
    write_exec(&h.stubs.join("apt-get"), &apt(false));
    let out = h.run(&["--yes", "--no-enroll"]);
    assert_eq!(code(&out), 1, "{}", text(&out));
    let count = |needle: &str| h.log_lines().iter().filter(|l| l.contains(needle)).count();
    let installs = count("uid=0 apt-get install");
    let refreshes = count("uid=0 apt-get update");
    assert_eq!((installs, refreshes), (2, 1));
    write_exec(&h.stubs.join("apt-get"), &apt(true));
    let out = h.run(&["--yes", "--no-enroll"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
}

/// SSC15: a failed Arch package step is never followed by an unasked upgrade.
#[test]
fn test_ssc15_arch_is_never_upgraded_without_asking() {
    let mut h = Harness::new("screen_arch");
    h.set_env("STUB_PKG_RC", "1");
    let out = h.run(&["--yes", "--no-enroll"]);
    assert_eq!(code(&out), 1, "{}", text(&out));
    assert!(!h.log_lines().iter().any(|l| l.contains("pacman -Sy")));
}

/// SSC15: the full Arch update runs once, as root, only after its explicit choice; then the
/// install goes on.
#[test]
fn test_ssc15_arch_update_is_an_explicit_choice() {
    let h = screen_harness("archupdate");
    let pacman = h.stubs.join("pacman");
    let real = h.stubs.join("pacman.real");
    fs::rename(&pacman, &real).unwrap();
    write_exec(
        &pacman,
        &format!(
            "#!{}\ncase \"$1\" in\n-Syu) echo \"uid=$(id -u) pacman $*\" >> '{log}'; touch '{m}'; exit 0 ;;\n-S) [[ -e '{m}' ]] || exit 1 ;;\nesac\nexec '{r}' \"$@\"\n",
            bash_path().display(),
            log = h.log.display(),
            m = h.state.join("updated").display(),
            r = real.display()
        ),
    );
    let mut s = Screen::start(&h, &[]);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("Some tools could not be installed", "");
    assert!(!has_line(&h.log_lines(), &["-Syu"]), "before the choice");
    s.answer("Update this PC", DOWN);
    s.answer("Update this PC", ENTER);
    s.answer("Add your phone?", ENTER);
    s.answer("soos is ready", ENTER);
    assert_eq!(s.finish().0, 0);
    let updates = h
        .log_lines()
        .iter()
        .filter(|l| l.starts_with("uid=0 pacman -Syu"))
        .count();
    assert_eq!(updates, 1);
    find_line(&h.log_lines(), &["uid=0 pacman -Syu --noconfirm"]);
}

/// SSC16: documentation and traceability.
#[test]
fn test_ssc16_docs_adr_matrix_walkthrough() {
    let readme = read_repo("README.md");
    let one = readme
        .find("\n./setup.sh")
        .expect("README leads with ./setup.sh");
    assert!(one < readme.find("./scripts/setup.sh").expect("engine in README"));
    assert!(read_repo("Docs/PACKAGING_AND_PROVISIONING.md").contains("`./setup.sh`"));
    assert!(read_repo("Docs/SETUP_TUI_CRATE.md").contains("`./setup.sh`"));
    assert!(read_repo("AI/DECISIONS.md").contains("One Command, One Screen: `./setup.sh`"));
    let matrix = read_repo("AI/VERIFICATION_MATRIX.md");
    for n in 1..=38 {
        assert!(matrix.contains(&format!("| SSC{n} |")), "row SSC{n}");
    }
    assert!(workspace_root()
        .join("AI/walkthroughs/477_setup_single_screen.md")
        .is_file());
}

/// SSC17: a PC that waits for its Tailscale identity gets the packages that read it (`jq`), with
/// Tailscale missing or already there; `--no-remote` installs none of them.
#[test]
fn test_ssc17_tailscale_reader_is_installed() {
    for (tag, tailscale, option, expected) in [
        ("jq_absent", false, "--no-enroll", true),
        ("jq_present", true, "--no-enroll", true),
        ("jq_no_remote", true, "--no-remote", false),
    ] {
        let mut h = Harness::new(&format!("screen_{tag}"));
        let runtime = h.dir.join("runtime");
        fs::create_dir_all(&runtime).unwrap();
        h.set_env("XDG_RUNTIME_DIR", &runtime.display().to_string());
        if !tailscale {
            fs::remove_file(h.stubs.join("tailscale")).expect("no tailscale");
        }
        let out = h.run(&["--yes", "--no-enroll", option]);
        assert_eq!(code(&out), 0, "{tag}: {}", text(&out));
        let lines = h.log_lines();
        assert_eq!(
            has_line(&lines, &["uid=0 pacman -S --needed", " jq "]),
            expected,
            "{tag}: {}\n{lines:#?}",
            text(&out)
        );
    }
}

/// SSC18: a companion published on the tailnet only (exit 8) still pairs the phone.
#[test]
fn test_ssc18_phone_pairs_without_funnel() {
    let mut h = phone_harness("nofunnel");
    h.set_env("STUB_PUBLISH_RC", "8");
    let mut s = Screen::start_with_rows(&h, &[], 45);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("Add your phone?", DOWN);
    s.answer("Set up", ENTER);
    s.answer("Where will you use it?", DOWN);
    s.answer("From any browser", ENTER);
    s.answer("Sign in", ENTER);
    s.answer("QRSECRET", "");
    s.answer("through Tailscale only", ENTER);
    assert_eq!(s.finish().0, 0);
    find_line(&h.log_lines(), &["setup.sh", "--funnel on"]);
}

/// SSC19: a `sudo` ticket lost during the build is never asked for under the progress bar; "Try
/// again" asks for the password and goes on to the end.
#[test]
fn test_ssc19_lost_ticket_is_asked_again() {
    let h = screen_harness("lost");
    let real = h.dir.join("fakes/cargo");
    fs::rename(&real, h.dir.join("fakes/cargo.real")).expect("keep cargo");
    let lossy = format!(
        "#!{}\n[[ -e '{state}/lost' ]] || {{ rm -f '{state}/ticket'; touch '{state}/lost'; }}\nexec '{}' \"$@\"\n",
        bash_path().display(),
        h.dir.join("fakes/cargo.real").display(),
        state = h.state.display()
    );
    write_exec(&real, &lossy);
    write_exec(&h.stubs.join("cargo"), &lossy);
    let mut s = Screen::start(&h, &[]);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("Try again", ENTER);
    s.answer("Password:", "x\r");
    s.answer("Add your phone?", ENTER);
    s.answer("soos is ready", ENTER);
    assert_eq!(s.finish().0, 0);
}

/// SSC20: Ctrl-C at a question ends the screen, Ctrl-Z does nothing; leaving the phone question
/// once soos is ready is not a failure.
#[test]
fn test_ssc20_leaving_at_a_question() {
    let h = screen_harness("leave");
    let mut s = Screen::start(&h, &[]);
    s.answer("Enter  Start", "\x03");
    let (code, screen) = s.finish();
    assert_eq!(code, 130, "{screen}");
    assert_eq!(screen.matches(LEAVE_SCREEN).count(), 1);
    assert!(h.log_lines().iter().all(|l| is_read_only_call(l)));
    let mut s = Screen::start(&h, &[]);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("Add your phone?", "q");
    let (code, screen) = s.finish();
    assert_eq!(code, 0, "{screen}");
    assert!(!screen.contains("not finished"));
    let mut s = Screen::start(&h, &[]);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("Add your phone?", "\x1a");
    std::thread::sleep(Duration::from_millis(300));
    s.keys.write_all(b"\x03").expect("Ctrl-C after Ctrl-Z");
    let (code, screen) = s.finish();
    assert_eq!(code, 0, "{screen}");
    assert!(!screen.contains("not finished"));
}

/// SSC21: a lock screen left without soos earlier (`--pam off`) is named, and changed only by an
/// explicit choice.
#[test]
fn test_ssc21_earlier_pam_off_is_a_choice() {
    let h = screen_harness("pamoff");
    fs::write(h.state.join("ticket"), "").unwrap();
    let out = h.run(&["--yes", "--no-remote", "--progress", "--pam", "off"]);
    assert_eq!(code(&out), 0, "{}", text(&out));
    let mut s = Screen::start(&h, &[]);
    s.answer("Enter  Start", ENTER);
    s.answer("out of the lock screen on this PC earlier", "");
    s.answer("Try again", ENTER);
    s.answer("Add your phone?", ENTER);
    s.answer("soos is ready", ENTER);
    assert_eq!(s.finish().0, 0);
    find_line(&h.log_lines(), &["--only-phase pam", "--pam on"]);
}

/// SSC22: the last page opens the app, detached and as the user, with the new group already in
/// effect; without a desktop there is nothing to open.
#[test]
fn test_ssc22_the_last_page_opens_the_app() {
    let mut h = screen_harness("openapp");
    let opened = h.state.join("opened");
    let app = h.root.join("usr/bin/soos");
    write_exec(
        &h.stubs.join("sg"),
        &format!(
            "#!{}\necho \"$*\" > '{o}.tmp'; mv '{o}.tmp' '{o}'\n",
            bash_path().display(),
            o = opened.display()
        ),
    );
    let mut s = Screen::start(&h, &[]);
    no_phone(&mut s);
    let (_, screen) = s.finish();
    assert!(!screen.contains("Open soos"), "no desktop: {screen}");
    assert!(!opened.exists());
    h.set_env("WAYLAND_DISPLAY", "wayland-0");
    let mut s = Screen::start(&h, &[]);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("Add your phone?", ENTER);
    s.answer("Open soos", ENTER);
    assert_eq!(s.finish().0, 0);
    let end = Instant::now() + WAIT;
    while !opened.exists() {
        assert!(Instant::now() < end, "the app was not opened");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        fs::read_to_string(&opened).unwrap().trim(),
        format!("soos -c exec {}", app.display())
    );
}

/// SSC23: a ticket that existed before the start is refreshed like a new one.
#[test]
fn test_ssc23_existing_ticket_is_kept_alive() {
    let h = screen_harness("early");
    fs::write(h.state.join("ticket"), "").unwrap();
    let screen = fs::read_to_string(h.repo.join(SCREEN)).unwrap();
    let fast = screen.replace("TICKET_REFRESH_S=50", "TICKET_REFRESH_S=0.1");
    assert_ne!(fast, screen);
    fs::write(h.repo.join(SCREEN), fast).unwrap();
    let mut s = Screen::start(&h, &[]);
    s.answer("Enter  Start", ENTER);
    s.answer("Add your phone?", "");
    let count = || {
        fs::read_to_string(h.state.join("refresh"))
            .unwrap()
            .lines()
            .count()
    };
    let before = count();
    std::thread::sleep(Duration::from_secs(1));
    assert!(count() > before + 2, "the ticket is not refreshed");
    s.answer("Quit", "q");
    assert_eq!(s.finish().0, 0);
}

/// SSC24: the bar never goes back: the installer's own "Installing" lines come after the build.
#[test]
fn test_ssc24_progress_never_goes_back() {
    let src = read_repo(SCREEN);
    let functions = &src[..src.find("# --- run ---").expect("run section")];
    let script = format!(
        "{functions}\nfor row in '[INFO]  Building: cargo' '[DONE] build: x' '[INFO]  Installing executable binaries...'; do track \"$row\"; echo \"$CURRENT\"; done\n"
    );
    // A file, as setup.sh is: it finds its own directory through BASH_SOURCE.
    let file = std::env::temp_dir().join(format!("soos_track_{}.sh", std::process::id()));
    fs::write(&file, script).unwrap();
    let out = Command::new(bash_path()).arg(&file).output().expect("run");
    fs::remove_file(&file).ok();
    assert_eq!(text(&out), "2\n3\n3\n", "the steps, and no error");
    assert!(read_repo("scripts/install.sh").contains("info \"Installing executable binaries..."));
}

/// SSC25: the Tailscale sign-in can be declined, and soos is still ready.
#[test]
fn test_ssc25_sign_in_can_be_skipped() {
    let h = phone_harness("nosignin");
    let mut s = Screen::start_with_rows(&h, &[], 45);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("Add your phone?", DOWN);
    s.answer("Set up", ENTER);
    s.answer("Where will you use it?", ENTER);
    s.answer("Sign in", DOWN);
    s.answer("Skip", ENTER);
    s.answer("soos is ready", ENTER);
    assert_eq!(s.finish().0, 0);
    assert!(!has_line(&h.log_lines(), &["prepare --action login"]));
}

/// A PC whose engine prints `lines` and exits 6 (PAM activation failed) on its first run, then
/// answers that soos is in the stack.
fn failed_pam_harness(tag: &str, lines: &str) -> Harness {
    let h = phone_harness(tag);
    let engine = format!(
        "#!{}\n{STUB_PROLOGUE}\nif [[ ! -e '{m}' ]]; then touch '{m}'; printf '%s\\n' {lines}; exit 6; fi\nprintf '[DONE] pam: already done\\n'\n",
        bash_path().display(),
        m = h.state.join("pam_failed").display()
    );
    write_exec(&h.repo.join("scripts/setup.sh"), &engine);
    h
}

/// SSC26: a PAM stack that could not be restored stops everything: the person is told not to log
/// out, nothing is tried again and the screen never says ready. A restored one is tried again, and
/// the page then says in plain words that the login is unchanged.
#[test]
fn test_ssc26_login_at_risk_is_never_passed() {
    let h = failed_pam_harness(
        "atrisk",
        "'[FAIL] pam: the stack is empty' '[ERROR] PAM activation FAILED and the PAM stack could NOT be restored automatically: follow'",
    );
    let mut s = Screen::start(&h, &[]);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("Do not log out or restart yet", "");
    s.answer("the stack is empty", "q");
    let (code, screen) = s.finish();
    assert_ne!(code, 0);
    assert!(!screen.contains("soos is ready"), "{screen}");
    assert!(screen.contains("Do not log out, restart or"), "{screen}");
    assert!(!screen.contains("Run ./setup.sh again"), "{screen}");
    assert!(h.state.join("ticket").exists(), "the repair needs it");
    let runs = |h: &Harness| {
        let lines = h.log_lines();
        lines.iter().filter(|l| l.contains(" setup.sh ")).count()
    };
    assert_eq!(runs(&h), 1, "{:#?}", h.log_lines());

    let h = failed_pam_harness(
        "restored",
        "'[FAIL] pam: x' '[ERROR] PAM activation FAILED; the PAM stack was restored to its content'",
    );
    let mut s = Screen::start(&h, &[]);
    no_phone(&mut s);
    assert_eq!(s.finish().0, 0);
    assert_eq!(runs(&h), 2, "{:#?}", h.log_lines());

    let path = h.repo.join("scripts/setup.sh");
    let once = fs::read_to_string(&path).expect("engine");
    write_exec(&path, &once.replace("; then touch ", "; then : "));
    fs::remove_file(h.state.join("pam_failed")).expect("fail again");
    let mut s = Screen::start(&h, &[]);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("The lock screen could not be prepared", "");
    s.answer("your password works", "q");
    let (_, screen) = s.finish();
    assert!(!screen.contains("PAM"), "{screen}");
}

/// SSC27: a lock screen skipped after a failure and prepared by the phone's own run counts.
#[test]
fn test_ssc27_phone_run_prepares_the_lock_screen_too() {
    let h = phone_harness("lateready");
    let path = h.repo.join("scripts/setup.sh");
    let engine = fs::read_to_string(&path)
        .unwrap()
        .replace(
            "[[ \" $* \" == *\" --only-phase pam \"* ]] && printf '[DONE] pam: already done\\n'",
            "if [[ \" $* \" == *\" --only-phase pam \"* ]]; then echo '[SKIP] pam: busy'; exit 0; fi\n[[ \" $* \" == *\" --funnel \"* ]] && printf '[DONE] pam: now\\n'",
        );
    assert!(engine.contains("pam: busy"));
    write_exec(&path, &engine);
    let mut s = Screen::start_with_rows(&h, &[], 45);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("could not be prepared", DOWN);
    s.answer("Skip", ENTER);
    s.answer("Add your phone?", DOWN);
    s.answer("Set up", ENTER);
    s.answer("Where will you use it?", ENTER);
    s.answer("Sign in", ENTER);
    s.answer("soos is ready", ENTER);
    assert_eq!(s.finish().0, 0);
}

/// SSC28: Ctrl-C during the PAM edit does not hide a failed restore; after a successful one, or
/// before the first change, the engine stops as interrupted and raises no alarm. The helper never lets a second signal stop its restore.
#[test]
fn test_ssc28_ctrl_c_does_not_hide_a_failed_restore() {
    // The helper ignores the signal and answers, or dies from it before any change.
    for (tag, trap, rc, page) in [
        ("sigbad", "trap '' INT", 4, "Do not log out or restart yet"),
        ("sigok", "trap '' INT", 1, "stopped"),
        ("sigearly", "trap - INT", 1, "stopped"),
    ] {
        let h = screen_harness(tag);
        write_exec(
            &h.repo.join("scripts/pam_activate.sh"),
            &format!(
                "#!{}\n{trap}\necho editing >> '{}'\nsleep 1\nprintf 'fail\\tthe disk is full\\n'\nexit {rc}\n",
                bash_path().display(),
                h.log.display()
            ),
        );
        let mut s = Screen::start(&h, &[]);
        s.answer("Enter  Start", ENTER);
        s.answer("Password:", "x\r");
        let begin = Instant::now();
        while !has_line(&h.log_lines(), &["editing"]) {
            assert!(begin.elapsed() < WAIT, "{}", s.all());
            std::thread::sleep(Duration::from_millis(20));
        }
        s.keys.write_all(b"\x03").expect("Ctrl-C");
        s.answer(page, "q");
        let (code, screen) = s.finish();
        assert_ne!(code, 0, "{tag}");
        assert!(!screen.contains("soos is ready"), "{tag}: {screen}");
        let alarm = screen.contains("Do not log out");
        assert_eq!(alarm, tag == "sigbad", "{tag}: {screen}");
    }
    let helper = read_repo("scripts/pam_activate.sh");
    assert!(!helper.contains("trap - HUP"), "a signal must not stop it");
}

/// The blue of the band and the pale page of the desktop app, as background colours.
const BLUE_PAGE: &str = "48;2;0;71;187m";
const PALE_PAGE: &str = "48;2;237;241;255m";

fn in_colour(h: &mut Harness) {
    h.set_env("LC_ALL", "C.UTF-8");
    h.set_env("COLORTERM", "truecolor");
}

/// SSC29: the screen wears the look of the app where the terminal can show it, and gives the
/// terminal back as it was. `NO_COLOR` or no UTF-8: plain text, no colour of ours.
#[test]
fn test_ssc29_look_of_the_app_or_plain_text() {
    let mut h = screen_harness("look");
    in_colour(&mut h);
    let mut s = Screen::start(&h, &[]);
    no_phone(&mut s);
    let (code, screen) = s.finish();
    assert_eq!(code, 0, "{screen}");
    for part in [BLUE_PAGE, PALE_PAGE, "\u{2584}", "\x1b]2;soos setup\x07"] {
        assert!(screen.contains(part), "{part:?}");
    }
    let end = &screen[screen.rfind(PALE_PAGE).unwrap()..];
    for part in [
        "\x1b[0m",
        "\x1b[?7h",
        "\x1b[?25h",
        LEAVE_SCREEN,
        "\x1b[23;2t",
    ] {
        assert!(end.contains(part), "{part:?} at the end: {end:?}");
    }
    for (name, value) in [("NO_COLOR", "1"), ("LC_ALL", "C")] {
        let mut h = screen_harness(&format!("plain_{name}"));
        in_colour(&mut h);
        h.set_env(name, value);
        let mut s = Screen::start(&h, &[]);
        no_phone(&mut s);
        let (code, screen) = s.finish();
        assert_eq!(code, 0, "{screen}");
        for part in ["38;2;", "48;2;", "48;5;", "\u{2584}", "\x1b]"] {
            assert!(!screen.contains(part), "{name}: {part:?}");
        }
        assert_eq!(screen.is_ascii(), name == "LC_ALL", "{name}");
    }
}

/// SSC30: a new window size draws the page and its choices again.
#[test]
fn test_ssc30_a_new_size_draws_the_page_again() {
    let mut h = screen_harness("resize");
    in_colour(&mut h);
    let grow = "(sleep 2; stty rows 40 cols 120) < /dev/tty &";
    let mut s = Screen::start_after(&h, &[], 24, grow);
    s.answer("Enter  Start", "");
    // The band is as wide as the new window: its corner is at column 120.
    let end = Instant::now() + WAIT;
    while !s.all().contains(";120H") {
        assert!(Instant::now() < end, "{}", s.all());
        std::thread::sleep(Duration::from_millis(20));
    }
    s.answer("Welcome to soos", "");
    s.answer("Enter  Start", "q");
    assert_ne!(s.finish().0, 0);
}

/// Changes the window and returns what was drawn for the new size, once `corner` is there.
fn after_resize(s: &mut Screen, h: &Harness, rows: u16, cols: u16, corner: &str) -> String {
    let before = s.all().len();
    fs::write(h.dir.join("size"), format!("rows {rows} cols {cols}\n")).expect("ask a size");
    let end = Instant::now() + WAIT;
    while !s.all()[before..].contains(corner) {
        assert!(Instant::now() < end, "{}", &s.all()[before..]);
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(400));
    let _ = fs::remove_file(h.dir.join("size"));
    s.all()[before..].to_owned()
}

/// Shell commands that change the window whenever the test writes a size.
fn resizer(h: &Harness) -> String {
    let file = h.dir.join("size").display().to_string();
    format!(
        "(n=0; while [ $n -lt 600 ]; do n=$((n + 1)); if [ -s '{file}' ]; then stty $(cat '{file}'); rm -f '{file}'; fi; sleep 0.1; done) < /dev/tty > /dev/null 2>&1 &"
    )
}

/// SSC33: every page follows the window: the questions, the password, the progress, the Tailscale
/// link (coloured only: the link is never drawn twice) and the pairing code (a new one).
#[test]
fn test_ssc33_every_page_follows_the_window() {
    let mut h = phone_harness("follow");
    in_colour(&mut h);
    write_exec(
        &h.dir.join("fakes/soos-remote"),
        &format!(
            "#!{}\n[[ \"${{1:-}}\" != phone ]] || echo QRSECRET\n",
            bash_path().display()
        ),
    );
    let slow = |rel: &str, seconds: u32| {
        let path = h.repo.join(rel);
        let body = fs::read_to_string(&path).expect("stub");
        let (first, rest) = body.split_once('\n').expect("shebang");
        write_exec(
            &path,
            &format!("{first}\n[[ \" $* \" == *' detect '* ]] || sleep {seconds}\n{rest}"),
        );
    };
    slow("scripts/setup.sh", 3);
    slow("scripts/setup_exposure.sh", 3);
    let first = resizer(&h);
    let mut s = Screen::start_after(&h, &[], 45, &first);
    s.answer("Enter  Start", "");
    let page = visible(after_resize(&mut s, &h, 50, 120, ";120H").as_bytes());
    assert!(page.contains("Welcome to soos") && page.contains("Enter  Start"));
    // Too small: one sentence, and the page comes back.
    let page = visible(after_resize(&mut s, &h, 10, 40, "larger").as_bytes());
    assert!(!page.contains("Start"), "{page}");
    s.keys.write_all(ENTER.as_bytes()).expect("ignored");
    let page = visible(after_resize(&mut s, &h, 45, 100, ";100H").as_bytes());
    assert!(page.contains("Enter  Start") && !page.contains("Password"));
    s.from = visible(&s.seen.lock().unwrap()).len();
    s.keys.write_all(ENTER.as_bytes()).expect("start");
    s.answer("Password:", "");
    let page = visible(after_resize(&mut s, &h, 46, 110, ";110H").as_bytes());
    assert!(page.contains("Your password") && page.contains("Password: "));
    s.keys.write_all(b"x\r").expect("password");
    s.answer("Setting up soos", "");
    let page = visible(after_resize(&mut s, &h, 47, 112, ";112H").as_bytes());
    assert!(page.contains("Build soos"), "{page}");
    s.answer("Add your phone?", DOWN);
    s.answer("Set up", ENTER);
    s.answer("Where will you use it?", ENTER);
    s.answer("Sign in", ENTER);
    s.answer("Ctrl-C stops.", "");
    let page = visible(after_resize(&mut s, &h, 48, 116, ";113H").as_bytes());
    assert!(!page.contains("Open the link"), "{page}");
    s.answer("Waiting for your phone", "");
    let page = visible(after_resize(&mut s, &h, 48, 114, "QRSECRET").as_bytes());
    assert!(page.contains("QRSECRET"), "{page}");
    s.answer("Waiting for your phone", "s");
    s.answer("Phone not connected", ENTER);
    let (code, screen) = s.finish();
    assert_eq!(code, 0, "{screen}");
}

/// SSC33: a window that is too small never hides that the login of this PC is at risk.
#[test]
fn test_ssc33_a_small_window_keeps_the_login_warning() {
    let h = failed_pam_harness(
        "smallrisk",
        "'[FAIL] pam: disk full' '[ERROR] the PAM stack could NOT be restored automatically'",
    );
    let first = resizer(&h);
    let mut s = Screen::start_after(&h, &[], 24, &first);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "");
    after_resize(&mut s, &h, 18, 58, "larger");
    s.keys.write_all(b"x\r").expect("password");
    s.answer("Do not log out or restart yet", "");
    s.answer("Make this window larger", "");
    after_resize(&mut s, &h, 5, 30, "Do not log out or restart yet");
    s.answer("Make this window larger", "q");
    assert_ne!(s.finish().0, 0);
}

/// The colours of a window, two half rows for each row, as the terminal would show them.
fn picture(drawn: &str, rows: usize, cols: usize) -> Vec<Vec<String>> {
    let mut cells = vec![vec![String::new(); cols]; 2 * rows];
    let (mut row, mut col, mut ink, mut paper) = (0, 0, String::new(), String::new());
    let mut rest = drawn;
    while let Some(c) = rest.chars().next() {
        if let Some(sequence) = rest.strip_prefix("\x1b[") {
            let end = sequence.find(|c: char| c.is_ascii_alphabetic()).unwrap();
            let (value, kind) = (&sequence[..end], &sequence[end..=end]);
            if kind == "H" {
                let (r, c) = value.split_once(';').expect("row and column");
                (row, col) = (
                    r.parse::<usize>().unwrap() - 1,
                    c.parse::<usize>().unwrap() - 1,
                );
            } else if kind == "m" {
                for part in value.trim_start_matches("0;").split(";48;") {
                    match part.strip_prefix("38;") {
                        Some(colour) => ink = colour.to_owned(),
                        None => paper = part.to_owned(),
                    }
                }
            }
            rest = &sequence[end + 1..];
            continue;
        }
        if c != '\n' {
            assert!(row < rows && col < cols, "outside the window: {row} {col}");
            cells[2 * row][col] = paper.clone();
            cells[2 * row + 1][col] = if c == ' ' { &paper } else { &ink }.clone();
            col += 1;
        }
        rest = &rest[c.len_utf8()..];
    }
    cells
}

/// Runs the program of the slats; `page` is the text of each row for the opening.
fn slats(rows: usize, cols: usize, pixel: usize, more: &[&str], page: &str) -> String {
    let left = (cols - 76 * pixel) / 2;
    let mut child = Command::new("awk")
        .args(["-v", &format!("rows={rows}"), "-v", &format!("cols={cols}")])
        .args(["-v", &format!("head={}", 6 * pixel)])
        .args(["-v", &format!("left={left}"), "-v"])
        .arg(format!("scale={pixel}"))
        .args(more)
        .arg("-f")
        .arg(workspace_root().join(SLATS))
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("awk");
    let mut input = child.stdin.take().expect("stdin");
    input.write_all(page.as_bytes()).expect("page");
    drop(input);
    let out = child.wait_with_output().expect("awk");
    assert!(out.status.success());
    String::from_utf8(out.stdout).expect("UTF-8")
}

const PALE: &str = "2;237;241;255";

/// SSC34: the band is the slats of the lock screen with the logo in pixels, at two sizes that
/// follow the window, and it never moves.
#[test]
fn test_ssc34_the_band_is_made_of_slats() {
    let mut logos = Vec::new();
    for (rows, cols, pixel) in [(24, 80, 1), (30, 131, 1), (48, 160, 2)] {
        let text = slats(rows, cols, pixel, &["-v", "depth=24"], "");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 34, "the band, its corners, 32 colours");
        let cells = picture(lines[0], rows, cols);
        // Twelve slats of one colour across the window, in three blues; the outer ones are lit.
        let mut top = cells[0].clone();
        top.dedup();
        assert_eq!(top.len(), 11, "the two in the middle are alike: {top:?}");
        assert!(top.iter().all(|c| c.starts_with("2;")));
        assert_ne!(cells[0][0], cells[12 * pixel - 1][0], "light at the foot");
        // The logo is the same drawing at every size, in the middle of the band.
        let left = (cols - 76 * pixel) / 2;
        let logo: Vec<String> = (0..12)
            .map(|y| {
                (0..76)
                    .map(|x| match cells[y * pixel][left + x * pixel].as_str() {
                        PALE => 'W',
                        "2;255;214;245" => 'L',
                        _ => '.',
                    })
                    .collect()
            })
            .collect();
        logos.push(logo);
    }
    assert!(logos.windows(2).all(|l| l[0] == l[1]), "{logos:#?}");
    // The propeller of the brand has two equal blades.
    let propeller: Vec<&str> = logos[0][2..11].iter().map(|row| &row[67..]).collect();
    let half_turn: Vec<String> = propeller
        .iter()
        .rev()
        .map(|row| row.chars().rev().collect())
        .collect();
    assert_eq!(half_turn, propeller);
    assert!(propeller.concat().contains("LLLL") && logos[0][3].starts_with("WWWWW"));
    let colours = slats(24, 80, 1, &["-v", "depth=8"], "");
    assert!(!colours.contains("8;2;") && colours.contains("48;5;25m"));

    for (rows, cols, pixel) in [
        (24, 80, 1),
        (36, 116, 1),
        (48, 156, 2),
        (48, 155, 1),
        (39, 156, 1),
    ] {
        let mut h = screen_harness(&format!("logo{rows}x{cols}"));
        in_colour(&mut h);
        let mut s = Screen::start_after(&h, &[], rows, &format!("stty cols {cols};"));
        s.answer("Enter  Start", "q");
        let (_, screen) = s.finish();
        // The corner under the band.
        assert!(
            screen.contains(&format!("\x1b[{};{cols}H", 6 * pixel + 1)),
            "{rows}x{cols}"
        );
    }
    // Without the drawing the band is a line of text.
    let mut h = screen_harness("noslats");
    in_colour(&mut h);
    fs::remove_file(h.repo.join(SLATS)).expect("no slats");
    let mut s = Screen::start(&h, &[]);
    no_phone(&mut s);
    assert_eq!(s.finish().0, 0);
    // The same when it goes away while the screen is open.
    let mut h = screen_harness("lostslats");
    in_colour(&mut h);
    let first = resizer(&h);
    let mut s = Screen::start_after(&h, &[], 24, &first);
    s.answer("Enter  Start", "");
    fs::remove_file(h.repo.join(SLATS)).expect("lost slats");
    after_resize(&mut s, &h, 30, 100, "Welcome");
    after_resize(&mut s, &h, 24, 80, "Welcome");
    s.keys.write_all(b"q").expect("quit");
    assert!(s.finish().1.contains("Setup is not finished."));
}

/// SSC36: the opening of the lock screen: closed slats, then each one rises, from the centre
/// outwards, and stops at the top as the band. The page comes after the last slat. A key ends it.
#[test]
fn test_ssc36_the_slats_open_on_the_first_page() {
    let page: String = (1..=24).map(|r| format!("\x1b[0mrow {r}.\n")).collect();
    let played = slats(24, 80, 1, &["-v", "depth=24", "-v", "open=1"], &page);
    let shut = played.find("row ").expect("the page comes");
    let first = picture(&played[..played.find("\x1b[24;1H").unwrap()], 24, 80);
    assert!(first[..46].iter().flatten().all(|c| c != PALE), "closed");
    // While it opens, a slat nearer to the centre is never behind the next one.
    let marks: Vec<usize> = played.match_indices("\x1b[23;1H").map(|(i, _)| i).collect();
    let mut opening = 0;
    for end in marks.iter().filter(|end| **end < shut) {
        let cells = picture(&played[..*end], 24, 80);
        let open = |x: usize| {
            let from_below = (0..46).rev();
            from_below.take_while(|y| cells[*y][x] == PALE).count()
        };
        let slat: Vec<usize> = (0..6).map(|i| open(80 * i / 12 + 1)).collect();
        assert!(slat.windows(2).all(|w| w[0] <= w[1]), "{slat:?}");
        opening += usize::from(slat[5] > 0 && slat[0] == 0);
    }
    assert!(opening > 0, "the centre goes first");
    for row in 8..=24 {
        assert_eq!(played.matches(&format!("row {row}.")).count(), 1, "{row}");
    }
    let band = slats(24, 80, 1, &["-v", "depth=24"], "");
    let band = picture(band.lines().next().unwrap(), 24, 80);
    assert_eq!(picture(&played, 24, 80)[..12], band[..12], "the band");

    // It is played once, and a key ends it at once.
    let mut h = screen_harness("opening");
    in_colour(&mut h);
    let mut s = Screen::start(&h, &[]);
    let end = Instant::now() + WAIT;
    while !s.all().contains("\x1b[24;1H") {
        assert!(Instant::now() < end, "{}", s.all());
        std::thread::sleep(Duration::from_millis(5));
    }
    let began = Instant::now();
    // Ctrl-Space comes as a NUL byte, which bash drops: the page must not wait for another key.
    s.keys.write_all(b"x\0").expect("skip");
    s.answer("Enter  Start", "");
    let skipped = began.elapsed();
    assert!(skipped < Duration::from_millis(1500), "{skipped:?}");
    s.keys.write_all(b"q").expect("quit");
    assert_ne!(s.finish().0, 0);
}

/// SSC37: the line under the step that runs. The build has a count, so its line fills; another step
/// has none, so a light passes along it. No percentage is made up on the page.
#[test]
fn test_ssc37_the_progress_is_under_its_step() {
    // The second locale is not installed, as on a new PC: bash then counts bytes.
    for (tag, locale) in [("line", "C.UTF-8"), ("linebytes", "xx_XX.UTF-8")] {
        let mut h = phone_harness(tag);
        h.set_env("NO_COLOR", "1");
        h.set_env("LC_ALL", locale);
        write_exec(
        &h.repo.join("scripts/setup.sh"),
        &format!(
            "#!{}\necho '[INFO]  Building: x'\nsleep 1\nfor n in 25 50; do printf '  Building [=> ] %s/100: x\\r' $n; sleep 1.5; done\necho '[DONE] build'\nsleep 1.5\necho '[DONE] pam'\n",
            bash_path().display()
        ),
    );
        let mut s = Screen::start(&h, &[]);
        s.answer("Enter  Start", ENTER);
        s.answer("Password:", "x\r");
        s.answer("Add your phone?", "q");
        let (_, screen) = s.finish();
        let screen = visible(screen.as_bytes());
        let line_under = |step: &str| -> Vec<(usize, bool)> {
            screen
                .match_indices(step)
                .filter_map(|(at, _)| {
                    let after = &screen[at..];
                    let start = after.find(['\u{2501}', '\u{2500}'])?;
                    let line: String = after[start..]
                        .chars()
                        .take_while(|c| "\u{2501}\u{2500}".contains(*c))
                        .collect();
                    // Only when the line comes right under this step.
                    (start < 90 && line.chars().count() == 73).then(|| {
                        (
                            line.matches('\u{2501}').count(),
                            line.starts_with('\u{2501}'),
                        )
                    })
                })
                .collect()
        };
        let build = line_under("50 of 100");
        let full: Vec<usize> = build.iter().map(|(n, _)| *n).collect();
        assert!(
            full.is_sorted() && build.iter().all(|(_, left)| *left),
            "{build:?}"
        );
        let last = *full.last().expect("a line under the build");
        assert!((30..=37).contains(&last), "half of 73 cells: {full:?}");
        // A light of at most 16 cells: it moves, and is not always at the left end.
        let passing = line_under("Install soos");
        assert!(passing.iter().all(|(n, _)| *n <= 16), "{passing:?}");
        assert!(passing.iter().any(|(_, left)| !left), "{passing:?}");
        assert!(passing.windows(2).any(|w| w[0] != w[1]), "{passing:?}");
        assert!(!screen.contains('%'), "no percentage on the page");
    }
}

/// SSC37: bytes that are not text in the log hide no line from the screen and show nothing on it.
#[test]
fn test_ssc37_a_strange_byte_does_not_hide_the_step() {
    let h = phone_harness("bytes");
    write_exec(
        &h.repo.join("scripts/setup.sh"),
        &format!(
            "#!{}\nprintf '\\377\\0\\n[DONE] build\\n[FAIL] deploy: disk full\\n'\nexit 50\n",
            bash_path().display()
        ),
    );
    let mut s = Screen::start(&h, &[]);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("Install soos: this step did not finish", "");
    s.answer("disk full", "q");
    let (_, screen) = s.finish();
    assert!(!screen.contains("grep:"), "{screen}");
}

/// The rows and columns where the padlock was drawn, in order: writes in its blue and pink.
fn padlock(screen: &str) -> Vec<(i32, i32)> {
    painted(screen, &["2;229;155;220", "2;0;71;187"])
}

/// The rows and columns of the writes in one of `colours`, in order, but those that start at the
/// left edge, as the band and the rows of a page do.
fn painted(screen: &str, colours: &[&str]) -> Vec<(i32, i32)> {
    let mut drawn = Vec::new();
    let mut at = None;
    for part in screen.split("\x1b[").skip(1) {
        let place = part.split_once('H').and_then(|(place, _)| {
            let (row, column) = place.split_once(';')?;
            Some((row.parse().ok()?, column.parse().ok()?))
        });
        if place.is_some() {
            at = place;
        } else if colours.iter().any(|colour| part.contains(colour)) {
            drawn.extend(at.take().filter(|(_, column)| *column > 1));
        }
    }
    drawn
}

/// SSC35: the padlock comes out of the ground right below the page, and lives there, cell by cell and
/// inside the window. It is not there when the page needs the room, in plain text, or when the login
/// of this PC is at risk.
#[test]
fn test_ssc35_the_padlock_lives_below_the_page() {
    for rows in [24, 44] {
        let mut h = screen_harness(&format!("padlock{rows}"));
        in_colour(&mut h);
        let mut s = Screen::start_with_rows(&h, &[], rows);
        s.answer("Enter  Start", "");
        // It may look around for some seconds before its next steps.
        let end = Instant::now() + WAIT;
        let mut walk: Vec<(i32, i32)> = Vec::new();
        while walk.iter().all(|at| at.1 == walk[0].1) {
            assert!(Instant::now() < end, "it never walks: {walk:?}");
            std::thread::sleep(Duration::from_millis(100));
            walk = padlock(&s.all());
        }
        assert!(walk.windows(2).all(|w| (w[0].1 - w[1].1).abs() <= 1));
        assert!(walk.iter().all(|at| at.1 <= 80 - 7), "{walk:?}");
        // It comes out of the ground: its shackle first, on the lowest of its rows.
        let ground = walk.iter().map(|at| at.0).max();
        assert_eq!(Some(walk[0].0), ground, "{walk:?}");
        // Right below the keys of the page, whatever the height of the window.
        let all = s.all();
        let page = &all[..all.rfind("Enter").expect("the keys")];
        let keys = page.rfind(";1H").expect("a row");
        let keys: i32 = page[page[..keys].rfind('[').unwrap() + 1..keys]
            .parse()
            .expect("its number");
        let lowest = i32::from(rows).min(keys + 5);
        assert!(
            walk.iter().all(|at| at.0 > keys && at.0 <= lowest),
            "{keys} {walk:?}"
        );
        s.keys.write_all(ENTER.as_bytes()).expect("start");
        // It turns its back while `sudo` reads the password, and nothing is drawn there.
        s.answer("Password:", "");
        let before = s.all().len();
        std::thread::sleep(Duration::from_secs(1));
        assert_eq!(s.all().len(), before);
        // What `sudo` writes, its lecture to a new user included, scrolls above the padlock.
        let all = s.all();
        let page = &all[all.rfind("Your password").expect("the password page")..];
        let above = padlock(page).iter().map(|at| at.0 - 1).min();
        let last = page
            .split("\x1b[")
            .filter_map(|part| part.split_once('r')?.0.split_once(';')?.1.parse().ok())
            .last();
        assert!(last.is_some() && last <= above, "{last:?} {above:?}");
        s.keys.write_all(b"x\r").expect("password");
        s.answer("Setting up soos", "");
        assert!(s.all()[all.len()..].contains("\x1b[r"), "the whole window");
        let at_work = s.all().len();
        s.answer("Add your phone?", "");
        // The logo stays still while something runs: its rows are drawn once, with the band.
        let work = s.all()[at_work..].to_owned();
        assert!(work.matches("\x1b[3;1H").count() <= 1, "the logo moves");
        s.keys.write_all(ENTER.as_bytes()).expect("later");
        s.answer("soos is ready", ENTER);
        assert_eq!(s.finish().0, 0);
    }

    let mut h = screen_harness("nopadlock");
    in_colour(&mut h);
    h.set_env("NO_COLOR", "1");
    let mut s = Screen::start_with_rows(&h, &[], 40);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("Add your phone?", "q");
    let (_, screen) = s.finish();
    assert!(!screen.contains("229;155;220"), "plain text");
    assert!(!screen.contains(['\u{2598}', '\u{2590}', '\u{259f}']));

    // A problem that fills the smallest window leaves no room.
    let long = "a long reason ".repeat(28);
    let mut h = phone_harness("longlock");
    write_exec(
        &h.repo.join("scripts/setup.sh"),
        &format!(
            "#!{}\necho '[ERROR] {long}'\nexit 2\n",
            bash_path().display()
        ),
    );
    in_colour(&mut h);
    let mut s = Screen::start_after(&h, &[], 20, "stty cols 60;");
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("This PC is not ready for soos", "");
    s.answer("Confirm", "");
    let before = padlock(&s.all()).len();
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(padlock(&s.all()).len(), before, "no room");
    s.keys.write_all(b"q").expect("quit");
    assert_ne!(s.finish().0, 0);

    let mut h = failed_pam_harness(
        "risklock",
        "'[FAIL] pam: disk full' '[ERROR] the PAM stack could NOT be restored automatically'",
    );
    in_colour(&mut h);
    let mut s = Screen::start_with_rows(&h, &[], 40);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("Do not log out or restart yet", "");
    s.answer("Confirm", "");
    std::thread::sleep(Duration::from_secs(1));
    s.keys.write_all(b"q").expect("quit");
    let (code, screen) = s.finish();
    assert_ne!(code, 0);
    let page = screen.find("Do not log out or restart yet").expect("page");
    assert_eq!(padlock(&screen[page..]), [], "no joke here");
}

/// SSC38: while something runs, the padlock stands on the progress line, in the rows kept free for
/// it: it runs after the end of the line that fills, and jumps when the step is done. In the
/// smallest window too, and it never covers a row of text.
#[test]
fn test_ssc38_the_padlock_runs_on_the_progress_line() {
    for (rows, cols) in [(24, 80), (20, 60)] {
        let mut h = phone_harness(&format!("runner{rows}"));
        in_colour(&mut h);
        write_exec(
            &h.repo.join("scripts/setup.sh"),
            &format!(
                "#!{}\necho '[INFO]  Building: x'\nfor n in 5 50 100; do printf '  Building [=> ] %s/100: x\\r' $n; sleep 5; done\nsleep 5\necho '[DONE] build'\nsleep 3\necho '[DONE] pam'\n",
                bash_path().display()
            ),
        );
        let mut s = Screen::start_after(&h, &[], rows, &format!("stty cols {cols};"));
        s.answer("Enter  Start", ENTER);
        s.answer("Password:", "x\r");
        s.answer("Add your phone?", "q");
        let (_, screen) = s.finish();
        // One picture of the progress for each title row.
        let pictures: Vec<&str> = screen.split("Setting up soos").skip(1).collect();
        assert!(pictures.len() > 60, "{}", pictures.len());
        let (mut build, mut jumped) = (Vec::new(), false);
        for picture in &pictures {
            let picture = picture.split("Add your phone?").next().unwrap();
            let line = picture.find('\u{2501}').expect("a progress line");
            let at = picture[..line].rfind(";1H").expect("its row");
            let row: i32 = picture[picture[..at].rfind('[').unwrap() + 1..at]
                .parse()
                .unwrap();
            for (y, x) in padlock(picture) {
                assert!((row - 4..row).contains(&y), "{y} is not on the line {row}");
                assert!(x + 7 <= cols, "{x}");
                if picture.contains(" of 100") {
                    build.push(x);
                }
            }
            // The step is done: it jumps with its eyes shut, one row higher than when it blinks.
            jumped |= painted(picture, &["2;96;136;230"])
                .iter()
                .any(|at| at.0 == row - 3);
        }
        assert!(jumped, "no jump");
        assert!(build.windows(2).all(|w| (w[0] - w[1]).abs() <= 1));
        assert!(
            build.first() < build.last() && *build.last().unwrap() >= cols - 12,
            "it follows the line to its end: {build:?}"
        );
        assert!(build.is_sorted(), "it never turns back: {build:?}");
    }
}

/// SSC31: in the smallest window a long problem leaves room for its choices, and nothing is ever
/// written below the last row, which would move the page.
#[test]
fn test_ssc31_a_long_problem_fits_the_smallest_window() {
    let long = "a long reason ".repeat(28);
    let mut h = failed_pam_harness(
        "small",
        &format!(
            "'[FAIL] pam: {long}' '[ERROR] the PAM stack could NOT be restored automatically'"
        ),
    );
    in_colour(&mut h);
    let mut s = Screen::start_after(&h, &[], 20, "stty cols 60;");
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("Do not log out or restart yet", "");
    s.answer("Show details", "");
    s.answer("Confirm", "q");
    let (_, screen) = s.finish();
    let lowest = screen
        .split("\x1b[")
        .filter_map(|part| part.split_once('H')?.0.split_once(';')?.0.parse().ok())
        .max();
    assert_eq!(lowest, Some(20), "the last row is used, none below it");
}

/// SSC32: the pairing code is drawn on a dark page, which its light modules need.
#[test]
fn test_ssc32_the_pairing_code_has_a_dark_page() {
    let mut h = phone_harness("darkcode");
    in_colour(&mut h);
    let mut s = Screen::start_with_rows(&h, &[], 45);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("Add your phone?", DOWN);
    s.answer("Set up", ENTER);
    s.answer("Where will you use it?", ENTER);
    s.answer("Sign in", ENTER);
    s.answer("QRSECRET", "");
    s.answer("soos is ready", ENTER);
    let (code, screen) = s.finish();
    assert_eq!(code, 0, "{screen}");
    let (before, after) = screen.split_once("QRSECRET").expect("the code");
    assert!(before.rfind(BLUE_PAGE) > before.rfind(PALE_PAGE));
    assert!(after.contains(PALE_PAGE), "the next page is light again");
}

/// SSC32: a phone skipped at its code is not shown as connected, even when the companion itself is
/// published on the tailnet only (exit 8). The link under the code may wrap.
#[test]
fn test_ssc32_a_skipped_phone_is_not_connected() {
    let mut h = phone_harness("skipcode");
    h.set_env("STUB_PUBLISH_RC", "8");
    write_exec(
        &h.dir.join("fakes/soos-remote"),
        &format!(
            "#!{}\n[[ \"${{1:-}}\" != phone ]] || echo QRSECRET\n",
            bash_path().display()
        ),
    );
    let mut s = Screen::start_with_rows(&h, &[], 45);
    s.answer("Enter  Start", ENTER);
    s.answer("Password:", "x\r");
    s.answer("Add your phone?", DOWN);
    s.answer("Set up", ENTER);
    s.answer("Where will you use it?", ENTER);
    s.answer("Sign in", ENTER);
    s.answer("Waiting for your phone", "s");
    s.answer("Phone not connected", ENTER);
    let (code, screen) = s.finish();
    assert_eq!(code, 0, "{screen}");
    assert!(!screen.contains("Phone connected"), "{screen}");
    let before = &screen[..screen.find("QRSECRET").expect("the code")];
    assert!(before.rfind("\x1b[?7h") > before.rfind("\x1b[?7l"));
}

fn remote_toml(h: &Harness) -> PathBuf {
    h.home.join(".config/soos/remote.toml")
}

fn user_file(h: &Harness, content: &str) {
    let dir = h.home.join(".config/soos");
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(remote_toml(h), content).unwrap();
}

/// The calls of the engine for the phone, in order.
fn phone_calls(h: &Harness) -> Vec<String> {
    h.log_lines()
        .into_iter()
        .filter(|l| l.contains("--no-enroll") && !l.contains("--no-remote"))
        .collect()
}

/// SSC39 (GitHub #934): the phone questions are skipped only for a file that setup wrote. For any
/// other one both are asked, and the answer goes with every call of the engine, the one that
/// installs Tailscale included.
#[test]
fn test_ssc39_a_file_of_the_owner_is_never_opened_to_the_internet_unasked() {
    let marker = read_repo("scripts/setup.sh")
        .lines()
        .find_map(|l| {
            l.strip_prefix("readonly REMOTE_CONFIG_MARKER=\"")?
                .strip_suffix('"')
                .map(str::to_string)
        })
        .expect("marker of the engine");
    assert!(read_repo(SCREEN).contains(&format!("readonly REMOTE_CONFIG_MARKER=\"{marker}\"\n")));
    let template = "# soos-remote configuration\nallowed_logins = []\n# allow_funnel = false\n";
    let identity = "allowed_logins = [\"a@example.com\"]\nrp_id = \"pc.tail1234.ts.net\"\n";
    for (tag, content, key, answer) in [
        ("template", template.to_string(), ENTER, "--funnel off"),
        ("owner", identity.to_string(), ENTER, "--funnel off"),
        ("ownernet", identity.to_string(), DOWN, "--funnel on"),
        (
            "explicit",
            format!("{identity}allow_funnel = true\n"),
            DOWN,
            "--funnel on",
        ),
        // Setup always writes its Funnel key: without it nothing says what the owner answered.
        (
            "nokey",
            format!("{marker}\n{identity}"),
            ENTER,
            "--funnel off",
        ),
        // The marker must be the first line, as for the engine.
        (
            "late",
            format!("{identity}{marker}\nallow_funnel = false\n"),
            ENTER,
            "--funnel off",
        ),
    ] {
        let h = phone_harness(&format!("asked{tag}"));
        user_file(&h, &content);
        let mut s = Screen::start_with_rows(&h, &[], 45);
        s.answer("Enter  Start", ENTER);
        s.answer("Password:", "x\r");
        s.answer("Add your phone?", DOWN);
        s.answer("Set up", ENTER);
        s.answer("Where will you use it?", key);
        if key == DOWN {
            s.answer("From any browser", ENTER);
        }
        s.answer("Sign in", ENTER);
        s.answer("soos is ready", ENTER);
        assert_eq!(s.finish().0, 0, "{tag}");
        let calls = phone_calls(&h);
        assert_eq!(calls.len(), 2, "{tag}: {calls:#?}");
        assert!(
            calls.iter().all(|l| l.contains(answer)),
            "{tag}: {calls:#?}"
        );
    }
}

/// SSC40 (GitHub #934): a file that setup wrote is only brought up to date, without a question or
/// an option; "Later" and a screen without a terminal never reach the phone companion.
#[test]
fn test_ssc40_a_file_of_setup_is_only_brought_up_to_date() {
    let marker = "# Managed by scripts/setup.sh (soos-setup): re-running setup rewrites this file.";
    let identity = "allowed_logins = [\"a@example.com\"]\nrp_id = \"pc.tail1234.ts.net\"\n";
    for value in ["true", "false"] {
        let h = phone_harness(&format!("mine{value}"));
        let content = format!("{marker}\n{identity}allow_funnel = {value}\n");
        user_file(&h, &content);
        let mut s = Screen::start_with_rows(&h, &[], 45);
        s.answer("Enter  Start", ENTER);
        s.answer("Password:", "x\r");
        s.answer("Sign in", ENTER);
        s.answer("soos is ready", ENTER);
        let (code, screen) = s.finish();
        assert_eq!(code, 0);
        assert!(!visible(screen.as_bytes()).contains("Add your phone?"));
        let calls = phone_calls(&h);
        assert_eq!(calls.len(), 2, "{calls:#?}");
        assert!(!has_line(&calls, &["--funnel"]), "{calls:#?}");
        assert_eq!(fs::read_to_string(remote_toml(&h)).unwrap(), content);
    }

    let h = phone_harness("ownerlater");
    user_file(&h, identity);
    let mut s = Screen::start(&h, &[]);
    no_phone(&mut s);
    assert_eq!(s.finish().0, 0);
    assert!(phone_calls(&h).is_empty());

    let h = phone_harness("ownernotty");
    user_file(&h, identity);
    let mut cmd = Command::new(bash_path());
    cmd.arg(h.repo.join(SCREEN))
        .env_clear()
        .stdin(Stdio::null());
    cmd.envs(h.env.iter().map(|(k, v)| (k, v)));
    assert_eq!(cmd.output().expect("run the screen").status.code(), Some(2));
    assert!(phone_calls(&h).is_empty());
    assert_eq!(fs::read_to_string(remote_toml(&h)).unwrap(), identity);
}

/// SSC41 (GitHub #934): a `remote.toml` that the engine refuses to write (SRD19) is said to be so:
/// no question whose answer could not be used, no engine call for the phone, nothing changed.
#[test]
fn test_ssc41_no_question_for_a_file_that_setup_cannot_use() {
    let content = "allowed_logins = [\"a@example.com\"]\nrp_id = \"pc.tail1234.ts.net\"\n";
    for (state, reason) in [
        ("link", "is a symbolic link"),
        ("linkeddir", "is a symbolic link"),
        ("unreadable", "cannot be read"),
        ("shareddir", "can be changed by other accounts"),
        ("directory", "is not a regular file"),
        ("backuplink", "is a symbolic link"),
    ] {
        let h = phone_harness(&format!("unusable{state}"));
        user_file(&h, content);
        let (file, dir) = (remote_toml(&h), h.home.join(".config/soos"));
        let aside = h.home.join("aside");
        let mode = |path: &Path, mode| {
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        };
        match state {
            "link" => {
                fs::rename(&file, &aside).unwrap();
                std::os::unix::fs::symlink(&aside, &file).unwrap();
            }
            "linkeddir" => {
                fs::rename(&dir, &aside).unwrap();
                std::os::unix::fs::symlink(&aside, &dir).unwrap();
            }
            "unreadable" => mode(&file, 0o000),
            "shareddir" => mode(&dir, 0o770),
            "directory" => {
                fs::remove_file(&file).unwrap();
                fs::create_dir(&file).unwrap();
            }
            _ => {
                std::os::unix::fs::symlink(&aside, dir.join("remote.toml.soos-setup.bak")).unwrap()
            }
        }
        let mut s = Screen::start_with_rows(&h, &[], 45);
        s.answer("Enter  Start", ENTER);
        s.answer("Password:", "x\r");
        s.answer("Your phone cannot be set up", ENTER);
        s.answer("Phone not connected", ENTER);
        let (code, screen) = s.finish();
        assert_eq!(code, 0, "{state}");
        let seen = visible(screen.as_bytes());
        let words = seen.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(words.contains(reason), "{state}: {words}");
        for question in ["Add your phone?", "Where will you use it?", "Sign in to"] {
            assert!(!seen.contains(question), "{state}: {question}");
        }
        assert!(phone_calls(&h).is_empty(), "{state}");
        if state == "unreadable" {
            mode(&file, 0o600);
        }
        if state != "directory" {
            assert_eq!(fs::read_to_string(&file).unwrap(), content, "{state}");
        }
    }
}
