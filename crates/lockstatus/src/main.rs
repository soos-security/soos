//! `soos-lockstatus`: prints the coarse soos face-scan state of the current user for a screen
//! locker (`Docs/LOCKSCREEN_WIDGET.md`).
//!
//! `--once` is run by hyprlock `cmd[update:N]` labels, which render stdout verbatim: it always
//! exits 0, never writes to stderr and finishes within `ONCE_EXIT_BUDGET_MS`; every daemon or transport
//! failure prints the Idle rendering, and a usage error with `--once` prints nothing. `--watch` prints one JSON line per change until stdout closes (`--remote-view` adds the remote
//! camera view key, `--alarm` the intruder alarm key, `--eyes` the lock-screen eyes key).
//!
//! Each mode flag is refused outside its mode (`--format` outside `--once`; `--interval-ms`,
//! `--remote-view`, `--alarm` and `--eyes` outside `--watch`; the frame paths outside `--alarm-frame`).
//!
//! `--alarm-frame` is run by a hyprlock `image` `reload_cmd` (GitHub #743 part 4): it prints the
//! on or off frame path of the 0.5 Hz alarm blink, never contacts the daemon, never writes a file
//! or to stderr, and a usage error with it prints nothing, like `--once`. `--alarm-svg` prints a
//! set-up SVG frame on stdout.

#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::io::Write;
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::process::ExitCode;

use soos_lockstatus::alarm::{alarm_live, alarm_svg, hyprlock_frame_on, unix_now_ms};
use soos_lockstatus::args::{Args, SvgFrame};
use soos_lockstatus::client::monotonic_now_ms;
use soos_lockstatus::format::once_output;
use soos_lockstatus::motion::{resolve_motion_prefs, MotionPrefs, REDUCE_MOTION_ENV};
use soos_lockstatus::poll::{
    output_closed, watch_with_eyes_face, watch_with_options, EyesWatchOptions, FacePoller, Poller,
    RealClock, WatchKeys, WatchOptions,
};
use soos_lockstatus::shared::{boottime_now_ms, shared_fetch};
use soos_lockstatus::view::LockView;
use soos_lockstatus::EXCHANGE_BUDGET_MS;

fn main() -> ExitCode {
    // No panic message may reach stderr (hyprlock and the desktop adapters read our streams).
    std::panic::set_hook(Box::new(|_| {}));
    let raw: Vec<OsString> = std::env::args_os().collect();
    // These modes are run by a lock screen: their usage errors stay quiet.
    let quiet = raw.iter().skip(1).any(|arg| {
        arg == "--once" || arg == "--alarm-frame" || arg == "--lost-mode" || arg == "--design"
    });
    let args = match Args::try_parse_checked(&raw) {
        Ok(args) => args,
        Err(err) => return usage_error(&err, quiet),
    };
    if args.alarm_frame {
        return run_alarm_frame(&args);
    }
    if args.lost_mode {
        return run_lost_mode(&args);
    }
    if args.design {
        return run_design();
    }
    if let Some(frame) = args.alarm_svg {
        return run_alarm_svg(frame, args.frame_size);
    }
    if args.once {
        let format = args.format;
        let text = std::panic::catch_unwind(move || run_once(&args)).unwrap_or_else(|_| {
            once_output(format, &LockView::UNAVAILABLE, 0, MotionPrefs::default())
        });
        let mut stdout = std::io::stdout().lock();
        // A closed stdout is not worth reporting: the locker went away.
        let _ignored = stdout
            .write_all(text.as_bytes())
            .and_then(|()| stdout.flush());
        return ExitCode::SUCCESS;
    }
    if std::panic::catch_unwind(move || run_watch(&args)).is_ok() {
        ExitCode::SUCCESS
    } else {
        let _ignored = writeln!(std::io::stderr(), "soos-lockstatus: internal error");
        ExitCode::FAILURE
    }
}

/// `--lost-mode` (GitHub #908): one bounded `LostModeSign` exchange; prints the sign followed by a
/// newline, or nothing when it is hidden or on any failure; always exits 0 and never writes to
/// stderr (a lock screen renders stdout verbatim).
fn run_lost_mode(args: &Args) -> ExitCode {
    let socket = args.socket.clone();
    let text = std::panic::catch_unwind(move || {
        let view = soos_lockstatus::lost_mode::fetch_lost_mode_sign(
            &socket,
            soos_lockstatus::current_uid(),
            std::time::Duration::from_millis(soos_lockstatus::EXCHANGE_BUDGET_MS),
        );
        soos_lockstatus::lost_mode::sign_text(&view)
    })
    .unwrap_or_default();
    if !text.is_empty() {
        let mut stdout = std::io::stdout().lock();
        // A closed stdout is not worth reporting: the locker went away.
        let _ignored = writeln!(stdout, "{text}").and_then(|()| stdout.flush());
    }
    ExitCode::SUCCESS
}

/// `--design` (GitHub #1008): the word of the user's setting, without a newline. No daemon.
fn run_design() -> ExitCode {
    let design = std::panic::catch_unwind(|| {
        soos_lock_eyes::design::chosen_design(
            std::env::var_os("XDG_CONFIG_HOME").as_deref(),
            std::env::var_os("HOME").as_deref(),
            soos_lockstatus::current_uid(),
        )
    })
    .unwrap_or_default();
    let mut stdout = std::io::stdout().lock();
    // A closed stdout is not worth reporting: the locker went away.
    let _ignored = stdout
        .write_all(design.word().as_bytes())
        .and_then(|()| stdout.flush());
    ExitCode::SUCCESS
}

/// Help and version go to stdout as usual; any other parse error is reported on stderr, except
/// with `--once` or `--alarm-frame` (`quiet`), which print nothing and exit 0 (a configuration
/// mistake never reaches hyprlock's stderr).
fn usage_error(err: &clap::Error, quiet: bool) -> ExitCode {
    use clap::error::ErrorKind;
    if matches!(
        err.kind(),
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
    ) {
        let _ignored = err.print();
        return ExitCode::SUCCESS;
    }
    if quiet {
        return ExitCode::SUCCESS;
    }
    let _ignored = err.print();
    ExitCode::from(2)
}

fn runtime_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from)
}

fn run_once(args: &Args) -> String {
    let outcome = shared_fetch(
        runtime_dir().as_deref(),
        &args.socket,
        soos_lockstatus::current_uid(),
        std::time::Duration::from_millis(EXCHANGE_BUDGET_MS),
        &boottime_now_ms,
    );
    let prefs = resolve_motion_prefs(
        args.reduce_motion,
        std::env::var_os(REDUCE_MOTION_ENV).as_deref(),
    );
    once_output(
        args.format,
        &outcome.view,
        monotonic_now_ms().unwrap_or(0),
        prefs,
    )
}

fn run_watch(args: &Args) {
    let runtime = runtime_dir();
    let uid = soos_lockstatus::current_uid();
    let mut poller = Poller::new(args.socket.clone(), runtime.clone(), uid, args.interval_ms);
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    // Ends when the reader closes stdout: detected before every step (a stable state writes
    // nothing) or by the first failed write. Both are a normal end.
    let keys = if args.remote_view {
        WatchKeys::WithRemoteView
    } else {
        WatchKeys::Base
    };
    let options = WatchOptions {
        alarm: args.alarm,
        ..WatchOptions::from(keys)
    };
    // Read at every alarm step; never depends on the daemon.
    let alarm = || alarm_live(runtime.as_deref(), uid, unix_now_ms());
    if args.eyes {
        // One open + fstat of the user's own setting per 500 ms tick; the daemon is polled
        // only while it reads a density (GitHub #840).
        let path = soos_lock_eyes::setting_path(
            std::env::var_os("XDG_CONFIG_HOME").as_deref(),
            std::env::var_os("HOME").as_deref(),
        );
        let mut watcher = soos_lock_eyes::SettingWatcher::new(path, uid);
        // GitHub #840: the eyes poll with the face-in-view bit (no signal from an older
        // daemon, which leaves every line as before).
        let mut face_poller =
            FacePoller::new(args.socket.clone(), runtime.clone(), uid, args.interval_ms);
        let _closed = watch_with_eyes_face(
            &mut face_poller,
            &mut out,
            &|| !output_closed(stdout.as_fd()),
            EyesWatchOptions {
                remote_view: args.remote_view,
                alarm: args.alarm,
            },
            &alarm,
            &mut || watcher.poll().wire_value(),
            &mut RealClock::new(),
        );
        return;
    }
    let _closed = watch_with_options(
        &mut poller,
        &mut out,
        &|| !output_closed(stdout.as_fd()),
        options,
        &alarm,
        &mut RealClock::new(),
    );
}

/// `--alarm-frame`: the on path while the alarm is live and the 0.5 Hz blink is in its on half,
/// else the off path (also after any error or panic). No newline, exit 0, nothing on stderr, no
/// daemon contact, no file written.
fn run_alarm_frame(args: &Args) -> ExitCode {
    let (Some(on_path), Some(off_path)) = (args.on_path.clone(), args.off_path.clone()) else {
        // Unreachable after parsing (both are required); print nothing, like a usage error.
        return ExitCode::SUCCESS;
    };
    let fallback = off_path.clone();
    let chosen = std::panic::catch_unwind(move || {
        // One clock read for both the live rule and the blink phase.
        let now = unix_now_ms();
        let live = alarm_live(
            runtime_dir().as_deref(),
            soos_lockstatus::current_uid(),
            now,
        );
        if now.is_some_and(|now| hyprlock_frame_on(live, now)) {
            on_path
        } else {
            off_path
        }
    })
    .unwrap_or(fallback);
    let mut stdout = std::io::stdout().lock();
    // A closed stdout is not worth reporting: hyprlock went away.
    let _ignored = stdout
        .write_all(chosen.as_bytes())
        .and_then(|()| stdout.flush());
    ExitCode::SUCCESS
}

/// `--alarm-svg`: the SVG frame and one newline on stdout (the user redirects it to a file).
fn run_alarm_svg(frame: SvgFrame, size: Option<(u32, u32)>) -> ExitCode {
    let document = size.and_then(|(width, height)| alarm_svg(frame == SvgFrame::On, width, height));
    let Some(mut document) = document else {
        // Unreachable after parsing (`--frame-size` is required and validated).
        let _ignored = writeln!(std::io::stderr(), "soos-lockstatus: invalid --frame-size");
        return ExitCode::from(2);
    };
    document.push('\n');
    let mut stdout = std::io::stdout().lock();
    let _ignored = stdout
        .write_all(document.as_bytes())
        .and_then(|()| stdout.flush());
    ExitCode::SUCCESS
}
