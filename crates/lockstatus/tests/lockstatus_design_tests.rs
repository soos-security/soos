//! LDE1 (GitHub #1008, spec `AI/architect_spec_lock_designs_everywhere.md` section 2):
//! `soos-lockstatus --design` prints the design of the lock screen for the adapters that cannot
//! read the setting themselves. Every doubt is the banner; the daemon is never asked.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::PathBuf;
use std::process::{Command, Output};

use soos_lockstatus::args::Args;

struct Home(tempfile::TempDir);

impl Home {
    fn new() -> Self {
        let home = Self(tempfile::tempdir().unwrap());
        std::fs::create_dir_all(home.file().parent().unwrap()).unwrap();
        home
    }

    fn file(&self) -> PathBuf {
        self.0.path().join("config/soos/lock-screen.toml")
    }

    fn write(&self, text: &str, mode: u32) {
        std::fs::write(self.file(), text).unwrap();
        std::fs::set_permissions(self.file(), std::fs::Permissions::from_mode(mode)).unwrap();
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_soos-lockstatus"))
            .args(args)
            .env("HOME", self.0.path())
            .env("XDG_CONFIG_HOME", self.0.path().join("config"))
            .output()
            .unwrap()
    }

    fn design(&self) -> String {
        let out = self.run(&["--design"]);
        assert!(out.status.success());
        assert!(out.stderr.is_empty());
        String::from_utf8(out.stdout).unwrap()
    }
}

#[test]
fn test_lde1_prints_the_word_of_the_file() {
    let home = Home::new();
    for word in ["curtain", "banner", "eyes", "off"] {
        home.write(&format!("# a comment\ndesign = \"{word}\"\n"), 0o600);
        assert_eq!(home.design(), word);
    }
}

#[test]
fn test_lde1_every_doubt_is_the_banner() {
    let home = Home::new();
    assert_eq!(home.design(), "banner", "no file");
    for text in [
        "",
        "design = curtain\n",
        "design = \"stars\"\n",
        "design = \"off\"\nx = 1\n",
    ] {
        home.write(text, 0o600);
        assert_eq!(home.design(), "banner", "{text:?}");
    }
    home.write(&format!("design = \"off\"\n#{}", "x".repeat(512)), 0o600);
    assert_eq!(home.design(), "banner", "too long");
    home.write("design = \"off\"\n", 0o622);
    assert_eq!(home.design(), "banner", "writable by others");
    let target = home.0.path().join("target");
    std::fs::rename(home.file(), &target).unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600)).unwrap();
    symlink(&target, home.file()).unwrap();
    assert_eq!(home.design(), "banner", "a link");

    let out = Command::new(env!("CARGO_BIN_EXE_soos-lockstatus"))
        .arg("--design")
        .env_clear()
        .output()
        .unwrap();
    assert!(out.status.success() && out.stderr.is_empty());
    assert_eq!(out.stdout, b"banner", "no home");
}

/// A mode of its own: with another mode it is a usage error, quiet like `--once`.
#[test]
fn test_lde1_is_a_mode_and_asks_no_daemon() {
    let home = Home::new();
    for other in ["--once", "--watch", "--lost-mode"] {
        let out = home.run(&["--design", other]);
        assert!(out.status.success(), "{other}");
        assert!(out.stdout.is_empty() && out.stderr.is_empty(), "{other}");
        assert!(Args::try_parse_checked(["soos-lockstatus", "--design", other]).is_err());
    }
    let socket = home.0.path().join("daemon.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    listener.set_nonblocking(true).unwrap();
    let out = home.run(&["--design", "--socket", socket.to_str().unwrap()]);
    assert_eq!(out.stdout, b"banner");
    assert!(listener.accept().is_err(), "nobody connected");
}
