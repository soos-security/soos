//! Command line of `soos-lockstatus`.

use std::path::PathBuf;

use clap::error::ErrorKind;
use clap::{CommandFactory, Parser};

use crate::alarm::{parse_frame_size, MAX_FRAME_DIM, MAX_FRAME_PATH_BYTES};
use crate::format::OutputFormat;

/// Usage error of `--alarm` outside `--watch`.
pub const ALARM_OUTSIDE_WATCH: &str = "--alarm is accepted only with --watch";
/// Usage error of `--on-path` / `--off-path` outside `--alarm-frame`.
pub const FRAME_PATHS_OUTSIDE_ALARM_FRAME: &str =
    "--on-path and --off-path are accepted only with --alarm-frame";
/// Usage error of an explicit `--format` outside `--once`.
pub const FORMAT_OUTSIDE_ONCE: &str = "--format is accepted only with --once";
/// Usage error of an explicit `--interval-ms` outside `--watch`.
pub const INTERVAL_OUTSIDE_WATCH: &str = "--interval-ms is accepted only with --watch";
/// Usage error of `--remote-view` outside `--watch`.
pub const REMOTE_VIEW_OUTSIDE_WATCH: &str = "--remote-view is accepted only with --watch";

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
        .args(["once", "watch", "alarm_frame", "alarm_svg"])
))]
pub struct Args {
    /// Print the current state once and exit 0 (hyprlock `cmd[update:N]`).
    #[arg(long)]
    pub once: bool,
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
    /// Output format of `--once`.
    #[arg(long, value_enum, default_value_t = OutputFormat::Text, requires = "once")]
    pub format: OutputFormat,
    /// Daemon socket path.
    #[arg(long, default_value = crate::DEFAULT_SOCKET_PATH)]
    pub socket: PathBuf,
    /// Poll interval of `--watch` in milliseconds (clamped to 250..=2000).
    #[arg(long, default_value_t = crate::DEFAULT_POLL_INTERVAL_MS, requires = "watch")]
    pub interval_ms: u64,
    /// Add the `remote_view` key to every `--watch` line (a `soos-remote` live camera view is
    /// being served; GitHub #763). Without it the line keeps its three keys.
    #[arg(long, requires = "watch")]
    pub remote_view: bool,
    /// Add the `alarm` key to every `--watch` line (the intruder alarm wants the lights to
    /// flash; GitHub #743). Without it the line keeps its keys.
    #[arg(long)]
    pub alarm: bool,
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
    /// by its implicit `false` default, so `--alarm` outside `--watch` and the frame paths
    /// outside `--alarm-frame` are refused here.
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
        Ok(())
    }

    /// Parses `argv` (program name first) and applies every mode check.
    ///
    /// Phase 2 stub (GitHub #743, P-1): parses and runs [`Args::validate`] only; the explicit
    /// `--format` / `--interval-ms` / `--remote-view` mode checks are not applied yet.
    ///
    /// # Errors
    ///
    /// The clap error of parsing, or an `ArgumentConflict` error naming the misplaced flag.
    pub fn try_parse_checked<I, T>(argv: I) -> Result<Self, clap::Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<std::ffi::OsString> + Clone,
    {
        let args = Self::try_parse_from(argv)?;
        args.validate()?;
        Ok(args)
    }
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
