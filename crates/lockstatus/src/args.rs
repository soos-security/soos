//! Command line of `soos-lockstatus`.

use std::path::PathBuf;

use clap::error::ErrorKind;
use clap::parser::ValueSource;
use clap::{CommandFactory, FromArgMatches, Parser};

use crate::alarm::{parse_frame_size, MAX_FRAME_DIM, MAX_FRAME_PATH_BYTES};
use crate::format::OutputFormat;

/// Usage error of `--alarm` outside `--watch` (text unchanged).
pub const ALARM_OUTSIDE_WATCH: &str = "--alarm is accepted only with --watch";
/// Usage error of `--on-path` / `--off-path` outside `--alarm-frame` (text unchanged).
pub const FRAME_PATHS_OUTSIDE_ALARM_FRAME: &str =
    "--on-path and --off-path are accepted only with --alarm-frame";
/// Usage error of an explicit `--format` outside `--once`.
pub const FORMAT_OUTSIDE_ONCE: &str = "--format is accepted only with --once";
/// Usage error of an explicit `--interval-ms` outside `--watch`.
pub const INTERVAL_OUTSIDE_WATCH: &str = "--interval-ms is accepted only with --watch";
/// Usage error of `--remote-view` outside `--watch`.
pub const REMOTE_VIEW_OUTSIDE_WATCH: &str = "--remote-view is accepted only with --watch";
/// Usage error of `--eyes` outside `--watch` (GitHub #840, spec `AI/architect_spec_lock_eyes.md`
/// §4.1).
pub const EYES_OUTSIDE_WATCH: &str = "--eyes is accepted only with --watch";

/// clap id of [`Args::format`] (the field name). It must stay the exact id: clap 4.6
/// `ArgMatches::value_source` panics on an unknown id in debug builds and returns `None` (a silent
/// bypass of the check) in release builds; LMF1 pins it.
const FORMAT_ID: &str = "format";
/// clap id of [`Args::interval_ms`] (the field name); same rule as [`FORMAT_ID`].
const INTERVAL_MS_ID: &str = "interval_ms";

/// Frame of `--alarm-svg`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum SvgFrame {
    /// The four red edge bands.
    On,
    /// The empty transparent document of the same size.
    Off,
}

/// Reads the coarse soos face-scan state of the current user for a screen locker.
#[derive(Debug, Clone, Parser)]
#[command(name = "soos-lockstatus", version)]
#[command(group(
    clap::ArgGroup::new("mode")
        .required(true)
        .args(["once", "watch", "alarm_frame", "alarm_svg", "lost_mode", "design"])
))]
pub struct Args {
    /// Print the current state once and exit 0 (hyprlock `cmd[update:N]`).
    #[arg(long)]
    pub once: bool,
    /// Print the lost-mode sign once (a fixed line and the optional contact line, or nothing
    /// when the sign is off or lost mode is not armed) and exit 0 (GitHub #908).
    #[arg(long)]
    pub lost_mode: bool,
    /// Print the design of the lock screen (`curtain`, `banner`, `eyes` or `off`) from the
    /// user's own `lock-screen.toml`, `banner` in any doubt, and exit 0 (GitHub #1008).
    #[arg(long)]
    pub design: bool,
    /// Print one JSON line per state change until stdout closes.
    #[arg(long)]
    pub watch: bool,
    /// Print the hyprlock intruder alarm frame path (`--on-path` while the 0.5 Hz blink is on,
    /// else `--off-path`) and exit 0 (hyprlock `image` `reload_cmd`).
    #[arg(long, requires_all = ["on_path", "off_path"])]
    pub alarm_frame: bool,
    /// Print the hyprlock intruder alarm SVG frame of `--frame-size` and exit (set-up helper).
    #[arg(long, value_enum, value_name = "FRAME", requires = "frame_size")]
    pub alarm_svg: Option<SvgFrame>,
    /// Output format of `--once` (refused with any other mode).
    #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
    pub format: OutputFormat,
    /// Daemon socket path.
    #[arg(long, default_value = crate::DEFAULT_SOCKET_PATH)]
    pub socket: PathBuf,
    /// Poll interval of `--watch` in milliseconds (clamped to 250..=2000; refused without
    /// `--watch`).
    #[arg(long, default_value_t = crate::DEFAULT_POLL_INTERVAL_MS)]
    pub interval_ms: u64,
    /// Add the `remote_view` key to every `--watch` line (a `soos-remote` live camera view is
    /// being served; GitHub #763). Without it the line keeps its three keys. Refused without
    /// `--watch`.
    #[arg(long)]
    pub remote_view: bool,
    /// Add the `alarm` key to every `--watch` line (the intruder alarm wants the lights to
    /// flash; GitHub #743). Without it the line keeps its keys.
    #[arg(long)]
    pub alarm: bool,
    /// Add the `eyes` key to every `--watch` line: 0 while the lock-screen eyes setting is
    /// off, else its density (GitHub #840). Refused without `--watch`.
    #[arg(long)]
    pub eyes: bool,
    /// Path printed by `--alarm-frame` while the blink is on (printed verbatim).
    #[arg(long, value_name = "PATH", value_parser = parse_frame_path)]
    pub on_path: Option<String>,
    /// Path printed by `--alarm-frame` otherwise (printed verbatim).
    #[arg(long, value_name = "PATH", value_parser = parse_frame_path)]
    pub off_path: Option<String>,
    /// Size of the `--alarm-svg` frame, `WxH` in pixels (each side 1..=8192).
    #[arg(long, value_name = "WxH", value_parser = parse_frame_size_arg, requires = "alarm_svg")]
    pub frame_size: Option<(u32, u32)>,
    /// Reduce motion (static glyphs).
    #[arg(long)]
    pub reduce_motion: bool,
}

impl Args {
    /// The mode checks clap cannot express: `requires` pointing at a boolean flag is satisfied
    /// by its implicit `false` default. Checked in this order, the first violation wins:
    /// 1. `--alarm` outside `--watch`;
    /// 2. `--on-path` / `--off-path` outside `--alarm-frame`;
    /// 3. `--remote-view` outside `--watch`;
    /// 4. `--eyes` outside `--watch`.
    ///
    /// `--format` and `--interval-ms` carry a default value, so only the value source tells an
    /// explicit flag from an absent one: [`Args::try_parse_checked`] checks them.
    ///
    /// # Errors
    ///
    /// A clap usage error naming the misplaced flag.
    pub fn validate(&self) -> Result<(), clap::Error> {
        if self.alarm && !self.watch {
            return Err(Self::command().error(ErrorKind::ArgumentConflict, ALARM_OUTSIDE_WATCH));
        }
        if (self.on_path.is_some() || self.off_path.is_some()) && !self.alarm_frame {
            return Err(
                Self::command().error(ErrorKind::ArgumentConflict, FRAME_PATHS_OUTSIDE_ALARM_FRAME)
            );
        }
        if self.remote_view && !self.watch {
            return Err(
                Self::command().error(ErrorKind::ArgumentConflict, REMOTE_VIEW_OUTSIDE_WATCH)
            );
        }
        if self.eyes && !self.watch {
            return Err(Self::command().error(ErrorKind::ArgumentConflict, EYES_OUTSIDE_WATCH));
        }
        Ok(())
    }

    /// Parses `argv` (program name first) and applies every mode check: clap parsing, then
    /// [`Args::validate`], then the explicit-value checks of `--format` (only with `--once`) and
    /// `--interval-ms` (only with `--watch`), decided by `ArgMatches::value_source(..) ==
    /// Some(ValueSource::CommandLine)` because both carry a default value.
    ///
    /// Only `ValueSource::CommandLine` is refused, deliberately: these arguments have no `env =`
    /// attribute and no `default_missing_value`, so an absent flag is `DefaultValue` and
    /// `--flag v` / `--flag=v` are `CommandLine`. If `env = ...` is ever added to `format` or
    /// `interval_ms`, an `EnvVariable` value would bypass the check. `--help` and `--version`
    /// keep priority: clap reports them while parsing, before any mode check.
    ///
    /// # Errors
    ///
    /// The clap error of parsing, or an `ArgumentConflict` error naming the misplaced flag.
    pub fn try_parse_checked<I, T>(argv: I) -> Result<Self, clap::Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<std::ffi::OsString> + Clone,
    {
        let matches = Self::command().try_get_matches_from(argv)?;
        let args =
            Self::from_arg_matches(&matches).map_err(|err| err.format(&mut Self::command()))?;
        args.validate()?;
        if !args.once && from_command_line(&matches, FORMAT_ID) {
            return Err(Self::command().error(ErrorKind::ArgumentConflict, FORMAT_OUTSIDE_ONCE));
        }
        if !args.watch && from_command_line(&matches, INTERVAL_MS_ID) {
            return Err(Self::command().error(ErrorKind::ArgumentConflict, INTERVAL_OUTSIDE_WATCH));
        }
        Ok(args)
    }
}

/// Whether the argument `id` was given explicitly on the command line (not its default value).
fn from_command_line(matches: &clap::ArgMatches, id: &str) -> bool {
    matches.value_source(id) == Some(ValueSource::CommandLine)
}

/// An `--on-path` / `--off-path` value: non-empty, at most `MAX_FRAME_PATH_BYTES` bytes, and no
/// control character (C0, DEL or C1), so the output is always one printable line.
///
/// # Errors
///
/// A message naming the rule the value breaks.
pub fn parse_frame_path(text: &str) -> Result<String, String> {
    if text.is_empty() {
        return Err("the path is empty".to_owned());
    }
    if text.len() > MAX_FRAME_PATH_BYTES {
        return Err(format!(
            "the path is longer than {MAX_FRAME_PATH_BYTES} bytes"
        ));
    }
    if text.chars().any(char::is_control) {
        return Err("the path contains a control character".to_owned());
    }
    Ok(text.to_owned())
}

/// A `--frame-size` value through [`parse_frame_size`].
fn parse_frame_size_arg(text: &str) -> Result<(u32, u32), String> {
    parse_frame_size(text).ok_or_else(|| {
        format!("expected WxH with each side in 1..={MAX_FRAME_DIM} (digits only, lowercase x)")
    })
}
