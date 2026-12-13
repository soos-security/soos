//! PAM module argument parsing and runtime configuration.

use std::path::{Path, PathBuf};

/// Default socket path for the privileged background daemon.
pub const DEFAULT_SOCKET_PATH: &str = "/run/soos/daemon.sock";

/// Default total execution timeout budget (milliseconds).
pub const DEFAULT_TIMEOUT_MS: u64 = 1000;

/// Minimum allowable timeout budget (milliseconds).
pub const MIN_TIMEOUT_MS: u64 = 10;

/// Maximum allowable timeout budget (milliseconds).
pub const MAX_TIMEOUT_MS: u64 = 5000;

/// Default service identifier if not provided.
pub const DEFAULT_SERVICE: &str = "pam_soos";

/// Default directory holding the administrator disable flag files
/// (`disabled`, `gdm.disable`, `<service>.disable`).
pub const DEFAULT_FLAG_DIR: &str = "/etc/soos";

/// UID the daemon end of the socket must run as (GitHub #731): `soos-daemon` runs as root.
///
/// The module reads the server end's credentials with `SO_PEERCRED` right after connecting
/// and returns `PAM_IGNORE` without sending anything when they differ. Not settable from
/// PAM arguments; only code that builds a [`PamConfig`] (the unprivileged test harnesses)
/// may expect another UID through [`PamConfig::daemon_uid`], and the test-only
/// `daemon_uid=` argument exists only with the never-shipped `test-daemon-uid` feature.
pub const DAEMON_UID: u32 = 0;

/// Maximum length of a PAM argument string (bytes) to prevent unbounded reads.
const MAX_ARG_LEN: usize = 256;

/// Maximum number of arguments parsed from PAM.
const MAX_ARGC: usize = 64;

/// Optional special operational mode specified via PAM arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PamEvent {
    /// Password authentication failed; notify daemon for intrusion telemetry.
    PasswordFailed,
}

/// Test-only fault to inject inside the `catch_unwind` region (review finding PAM-01).
///
/// The variants are always defined so that [`PamConfig`] has the same shape in every build,
/// but the PAM argument `fault_inject=<mode>` is parsed **only** when the crate is compiled
/// with the opt-in `fault-injection` feature; production builds always keep `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultInject {
    /// Explicit panic with a fixed, secret-free payload.
    Panic,
    /// Arithmetic overflow trapped by `overflow-checks = true` (the class of panic the
    /// release profile deliberately enables).
    Overflow,
}

/// Parsed configuration for the PAM module execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PamConfig {
    /// Latency budget in milliseconds.
    pub timeout_ms: u64,
    /// Special event mode (e.g. password-failed).
    pub event: Option<PamEvent>,
    /// Path to the daemon Unix domain socket.
    pub socket_path: PathBuf,
    /// PAM service name.
    pub service: String,
    /// True when `service` was set by an explicit `service=` PAM argument. When false,
    /// [`PamConfig::apply_pam_service`] replaces it with the `PAM_SERVICE` item.
    pub service_from_args: bool,
    /// Directory holding the administrator disable flag files ([`DEFAULT_FLAG_DIR`]).
    /// Not settable from PAM arguments.
    pub flag_dir: PathBuf,
    /// UID the daemon end of the socket must have ([`DAEMON_UID`], root, by default);
    /// checked with `SO_PEERCRED` before any request or event is sent (GitHub #731).
    /// Not settable from PAM arguments in production builds: the unprivileged test
    /// harnesses set it in code (or with the test-only `test-daemon-uid` feature).
    pub daemon_uid: u32,
    /// Optional `uid=` PAM argument. It never overrides `PAM_USER`: the flow honours it
    /// only when `PAM_USER` resolves to this UID and otherwise returns `PAM_IGNORE`
    /// (GitHub #302).
    pub uid: Option<u32>,
    /// Explicitly disabled via PAM argument.
    pub disabled: bool,
    /// Custom disable flag file path (defaults to checking standard system flags).
    pub disable_file: Option<PathBuf>,
    /// Armed fault-injection mode; only ever `Some` when built with the `fault-injection`
    /// feature (Docker matrix T10). Always `None` in production builds.
    pub fault_inject: Option<FaultInject>,
    /// The `key_pin` PAM argument (GitHub #817 PR 3, review MAJOR-2): this stack may ask a
    /// security key PIN through the PAM conversation. Off by default: without it the module
    /// never prompts for a PIN and never runs the PIN relay (a key mode then returns
    /// `PAM_IGNORE`). Only stacks whose application shows each prompt to the user may enable
    /// it (`sudo`, `login`, a greeter with a real conversation); never a screen locker that
    /// answers every hidden prompt with the typed password (`swaylock`, `swaylock-plugin`).
    pub key_pin: bool,
}

impl PamConfig {
    /// Adopts the `PAM_SERVICE` item as the service name unless `service=` was given.
    ///
    /// The installed PAM lines (`soos-admin gdm enable`, packaging snippets) pass no
    /// `service=` argument, so without this the module always reported `pam_soos` and the
    /// GDM flag never applied (review PAM-05, GitHub #176). The value must be UTF-8, is
    /// trimmed and bounded to [`soos_protocol::MAX_SERVICE_LEN`] bytes on a char boundary;
    /// anything else keeps the current value.
    pub fn apply_pam_service(&mut self, pam_service: &[u8]) {
        if self.service_from_args {
            return;
        }
        let Ok(name) = std::str::from_utf8(pam_service) else {
            return;
        };
        let name = name.trim();
        let mut end = name.len().min(soos_protocol::MAX_SERVICE_LEN);
        while end > 0 && !name.is_char_boundary(end) {
            end = end.saturating_sub(1);
        }
        if let Some(bounded) = name.get(..end) {
            if !bounded.is_empty() {
                self.service = bounded.to_string();
            }
        }
    }

    /// Returns true if PAM authentication is explicitly disabled for this service or globally.
    ///
    /// Checked flags (all under [`PamConfig::flag_dir`], `/etc/soos` by default):
    /// `disabled` (global), `gdm.disable` (any service whose name contains `gdm`),
    /// `<service>.disable` and, when the service is a known alias (`sudo-i`, `su-l`,
    /// `runuser-l`, security review 2026-11-10, PAM-03 / GitHub #560), the canonical name's
    /// `<canonical>.disable` too (only for service names made of `[A-Za-z0-9._-]` that do
    /// not start with `.`, so a crafted name can never reach outside the flag directory).
    ///
    /// Every probe is [`flag_present`] (fail closed on a stat error other than `NotFound`,
    /// security review 2026-11-10, PAM-02 / GitHub #559): a dangling symlink, a symlink
    /// loop, a flag directory that is not a directory, or a parent the PAM host cannot
    /// traverse now disables face authentication instead of silently keeping it enabled.
    pub fn is_disabled(&self) -> bool {
        if self.disabled {
            return true;
        }

        // Check custom disable file if provided
        if let Some(ref path) = self.disable_file {
            if flag_present(path) {
                return true;
            }
        }

        service_flag_names(&self.service)
            .iter()
            .any(|name| flag_present(&self.flag_dir.join(name)))
    }
}

/// `true` when `path` exists as any directory entry, **and** on every stat error other than
/// `NotFound` (fail closed, security review 2026-11-10, PAM-02 / GitHub #559).
///
/// `symlink_metadata` does not follow the final path component, so a dangling symlink or a
/// symlink loop counts as present. `Path::exists()` (the former rule) returns `false` on
/// `EACCES`, `ELOOP`, `ENOTDIR` and `EIO`, which silently kept face authentication enabled
/// whenever an unprivileged PAM host could not stat the operator's kill switch. Byte-for-byte
/// the rule of `soos_daemon::presence::switch::PresenceSwitch::is_engaged`. Re-evaluated on
/// every call; no cache, so a TOCTOU swap of the entry is observed on the next probe.
///
/// When the probe is undeterminable (any error other than `NotFound`), one diagnostic line
/// is logged through [`crate::syslog::log_warning`] naming the flag path and the
/// `io::ErrorKind`, so the fail-closed path is never silent to an administrator who expected
/// the flag to be absent. No secret and no caller-controlled payload is ever in that line:
/// `path` is only ever a fixed name under [`PamConfig::flag_dir`] or [`DEFAULT_FLAG_DIR`].
#[must_use]
pub fn flag_present(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Ok(_) => true,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
        Err(err) => {
            crate::syslog::log_warning(&format!(
                "disable-flag probe of '{}' could not be resolved ({}); treating the flag as \
                 present and disabling face authentication (fail closed)",
                path.display(),
                err.kind()
            ));
            true
        }
    }
}

/// Every flag file name [`PamConfig::is_disabled`] probes for `service`, in order:
/// `disabled`, then `gdm.disable` when `service` contains `gdm`, then `<service>.disable`
/// (when the name is flag-safe), then `<canonical>.disable` when the canonical name differs
/// from `service` (security review 2026-11-10, PAM-03 / GitHub #560). Unsafe stems are
/// skipped, never joined to the flag directory.
#[must_use]
pub fn service_flag_names(service: &str) -> Vec<String> {
    let mut names = vec!["disabled".to_string()];

    if service.contains("gdm") {
        names.push("gdm.disable".to_string());
    }

    if is_flag_safe_service_name(service) {
        names.push(format!("{service}.disable"));
    }

    let canonical = soos_protocol::service::canonical_service(service);
    if canonical != service && is_flag_safe_service_name(canonical) {
        names.push(format!("{canonical}.disable"));
    }

    names
}

/// True when `name` can be used verbatim as a flag file stem inside the flag directory.
fn is_flag_safe_service_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

impl Default for PamConfig {
    fn default() -> Self {
        Self {
            timeout_ms: DEFAULT_TIMEOUT_MS,
            event: None,
            socket_path: PathBuf::from(DEFAULT_SOCKET_PATH),
            service: DEFAULT_SERVICE.to_string(),
            service_from_args: false,
            flag_dir: PathBuf::from(DEFAULT_FLAG_DIR),
            daemon_uid: DAEMON_UID,
            uid: None,
            disabled: false,
            disable_file: None,
            fault_inject: None,
            key_pin: false,
        }
    }
}

/// Longest key name echoed in an [`ConfigWarning::UnknownArgument`] warning (bytes).
const MAX_ECHOED_KEY_LEN: usize = 32;

/// A rejected or adjusted PAM argument (review PAM-17, GitHub #265).
///
/// Each warning is logged once at `LOG_AUTHPRIV | LOG_WARNING` by [`parse_argv`],
/// [`parse_cstrs`] and [`collect_argv_logged`]. A warning carries key names, argument
/// positions and numeric bounds only, never a rejected value: an unknown argument echoes
/// its key only when that key is short and made of `[A-Za-z0-9_-]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigWarning {
    /// The argument at `index` (position in `argv`) has `MAX_ARG_LEN` (256) bytes or more.
    ArgumentTooLong { index: usize },
    /// The `argv` entry at `index` is a null pointer.
    NullArgument { index: usize },
    /// Arguments beyond the first `MAX_ARGC` (64) were ignored.
    TooManyArguments { ignored: usize },
    /// The argument at `index` (position in the parsed list) is not valid UTF-8.
    NotUtf8 { index: usize },
    /// `key=` has a value that cannot be parsed; the default is kept.
    InvalidValue { key: &'static str },
    /// `key=` has an empty value; the default is kept.
    EmptyValue { key: &'static str },
    /// `timeout_ms=` was outside `MIN_TIMEOUT_MS..=MAX_TIMEOUT_MS` and was clamped.
    TimeoutClamped { requested: u64, applied: u64 },
    /// `service=` was longer than `MAX_SERVICE_LEN` bytes and was cut on a character boundary.
    ServiceTruncated,
    /// Unrecognized argument; `key` is `None` when the key is not safe to echo.
    UnknownArgument { key: Option<String> },
}

impl core::fmt::Display for ConfigWarning {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::ArgumentTooLong { index } => write!(
                f,
                "PAM argument #{index} is {MAX_ARG_LEN} bytes or longer and was ignored"
            ),
            Self::NullArgument { index } => {
                write!(f, "PAM argument #{index} is a null pointer and was ignored")
            }
            Self::TooManyArguments { ignored } => write!(
                f,
                "{ignored} PAM argument(s) beyond the first {MAX_ARGC} were ignored"
            ),
            Self::NotUtf8 { index } => {
                write!(f, "PAM argument #{index} is not valid UTF-8 and was ignored")
            }
            Self::InvalidValue { key } => write!(
                f,
                "invalid value for PAM argument '{key}'; the default was kept"
            ),
            Self::EmptyValue { key } => write!(
                f,
                "empty value for PAM argument '{key}'; the default was kept"
            ),
            Self::TimeoutClamped { requested, applied } => write!(
                f,
                "timeout_ms={requested} is outside {MIN_TIMEOUT_MS}..={MAX_TIMEOUT_MS} ms; using {applied} ms"
            ),
            Self::ServiceTruncated => write!(
                f,
                "service= is longer than {} bytes and was truncated",
                soos_protocol::MAX_SERVICE_LEN
            ),
            Self::UnknownArgument { key: Some(key) } => {
                write!(f, "unknown PAM argument '{key}' was ignored")
            }
            Self::UnknownArgument { key: None } => write!(
                f,
                "unknown PAM argument with an unprintable or overlong key was ignored"
            ),
        }
    }
}

/// Logs every warning at `LOG_AUTHPRIV | LOG_WARNING` (one line each).
fn log_warnings(warnings: &[ConfigWarning]) {
    for warning in warnings {
        crate::syslog::log_warning(&format!("configuration: {warning}"));
    }
}

/// Parses an iterator of [`&CStr`] references (e.g. from `pam-bindings`) into a [`PamConfig`].
///
/// Rejected arguments keep the default and are logged ([`ConfigWarning`]).
pub fn parse_cstrs<'a, I>(args: I) -> PamConfig
where
    I: IntoIterator<Item = &'a std::ffi::CStr>,
{
    let (config, warnings) = parse_cstrs_with_warnings(args);
    log_warnings(&warnings);
    config
}

/// [`parse_cstrs`] returning the warnings instead of logging them.
///
/// At most `MAX_ARGC` arguments are parsed and an argument of `MAX_ARG_LEN` bytes or
/// more is ignored, exactly like [`parse_argv`].
pub fn parse_cstrs_with_warnings<'a, I>(args: I) -> (PamConfig, Vec<ConfigWarning>)
where
    I: IntoIterator<Item = &'a std::ffi::CStr>,
{
    let mut config = PamConfig::default();
    let mut warnings = Vec::new();
    let mut iter = args.into_iter();
    for (index, cstr) in iter.by_ref().take(MAX_ARGC).enumerate() {
        if cstr.to_bytes().len() >= MAX_ARG_LEN {
            warnings.push(ConfigWarning::ArgumentTooLong { index });
            continue;
        }
        match cstr.to_str() {
            Ok(s) => apply_arg(&mut config, s.trim(), &mut warnings),
            Err(_) => warnings.push(ConfigWarning::NotUtf8 { index }),
        }
    }
    let ignored = iter.count();
    if ignored > 0 {
        warnings.push(ConfigWarning::TooManyArguments { ignored });
    }
    (config, warnings)
}

/// Returns the key of an unknown argument when it is safe to echo in a log line.
fn echoable_key(arg: &str) -> Option<String> {
    let key = arg.split_once('=').map_or(arg, |(k, _)| k);
    let safe = !key.is_empty()
        && key.len() <= MAX_ECHOED_KEY_LEN
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'));
    safe.then(|| key.to_owned())
}

/// Returns `s` cut to at most `max` bytes on a UTF-8 character boundary.
fn truncate_on_char_boundary(s: &str, max: usize) -> &str {
    let mut end = s.len().min(max);
    while end > 0 && !s.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    s.get(..end).unwrap_or_default()
}

fn apply_arg(config: &mut PamConfig, trimmed: &str, warnings: &mut Vec<ConfigWarning>) {
    if trimmed.is_empty() {
        return;
    }
    if let Some(val) = trimmed.strip_prefix("timeout_ms=") {
        match val.trim().parse::<u64>() {
            Ok(parsed) => {
                let applied = parsed.clamp(MIN_TIMEOUT_MS, MAX_TIMEOUT_MS);
                if applied != parsed {
                    warnings.push(ConfigWarning::TimeoutClamped {
                        requested: parsed,
                        applied,
                    });
                }
                config.timeout_ms = applied;
            }
            Err(_) => warnings.push(ConfigWarning::InvalidValue { key: "timeout_ms" }),
        }
    } else if trimmed == "event=password-failed" {
        config.event = Some(PamEvent::PasswordFailed);
    } else if trimmed.starts_with("event=") {
        warnings.push(ConfigWarning::InvalidValue { key: "event" });
    } else if trimmed == "disabled" {
        config.disabled = true;
    } else if trimmed == "key_pin" {
        config.key_pin = true;
    } else if let Some(val) = trimmed.strip_prefix("disable_if_file=") {
        let path_str = val.trim();
        if path_str.is_empty() {
            warnings.push(ConfigWarning::EmptyValue {
                key: "disable_if_file",
            });
        } else {
            config.disable_file = Some(PathBuf::from(path_str));
        }
    } else if let Some((key, val)) = trimmed
        .strip_prefix("socket_path=")
        .map(|v| ("socket_path", v))
        .or_else(|| trimmed.strip_prefix("socket=").map(|v| ("socket", v)))
    {
        let path_str = val.trim();
        if path_str.is_empty() {
            warnings.push(ConfigWarning::EmptyValue { key });
        } else {
            config.socket_path = PathBuf::from(path_str);
        }
    } else if let Some(val) = trimmed.strip_prefix("service=") {
        let s = val.trim();
        if s.is_empty() {
            warnings.push(ConfigWarning::EmptyValue { key: "service" });
        } else {
            // Cut on a character boundary (GitHub #265): `s.get(..64)` returned None when
            // byte 64 fell inside a multibyte character and kept the default service.
            let bounded = truncate_on_char_boundary(s, soos_protocol::MAX_SERVICE_LEN);
            if bounded.len() < s.len() {
                warnings.push(ConfigWarning::ServiceTruncated);
            }
            if !bounded.is_empty() {
                config.service = bounded.to_string();
                config.service_from_args = true;
            }
        }
    } else if let Some(val) = trimmed.strip_prefix("uid=") {
        match val.trim().parse::<u32>() {
            Ok(parsed) => config.uid = Some(parsed),
            Err(_) => warnings.push(ConfigWarning::InvalidValue { key: "uid" }),
        }
    } else if let Some(val) = trimmed.strip_prefix("fault_inject=") {
        apply_fault_inject_arg(config, val.trim());
    } else if !apply_test_daemon_uid_arg(config, trimmed, warnings) {
        warnings.push(ConfigWarning::UnknownArgument {
            key: echoable_key(trimmed),
        });
    }
}

/// Parses the test-only `daemon_uid=<uid>` argument (feature `test-daemon-uid` only,
/// GitHub #731): the unprivileged contract tests that drive the C entry point with a mock
/// daemon owned by the test user. Returns `true` when the argument was consumed.
#[cfg(feature = "test-daemon-uid")]
fn apply_test_daemon_uid_arg(
    config: &mut PamConfig,
    trimmed: &str,
    warnings: &mut Vec<ConfigWarning>,
) -> bool {
    let Some(val) = trimmed.strip_prefix("daemon_uid=") else {
        return false;
    };
    match val.trim().parse::<u32>() {
        Ok(parsed) => config.daemon_uid = parsed,
        Err(_) => warnings.push(ConfigWarning::InvalidValue { key: "daemon_uid" }),
    }
    true
}

/// Production builds have no `daemon_uid=` argument: it is an unknown argument and the
/// daemon end must always run as [`DAEMON_UID`] (GitHub #731).
#[cfg(not(feature = "test-daemon-uid"))]
fn apply_test_daemon_uid_arg(
    _config: &mut PamConfig,
    _trimmed: &str,
    _warnings: &mut Vec<ConfigWarning>,
) -> bool {
    false
}

/// Parses the test-only `fault_inject=<mode>` argument (feature `fault-injection` only).
#[cfg(feature = "fault-injection")]
fn apply_fault_inject_arg(config: &mut PamConfig, mode: &str) {
    config.fault_inject = match mode {
        "panic" => Some(FaultInject::Panic),
        "overflow" => Some(FaultInject::Overflow),
        _ => None,
    };
}

/// Production builds ignore `fault_inject=<mode>` entirely: the hook cannot be armed.
#[cfg(not(feature = "fault-injection"))]
fn apply_fault_inject_arg(_config: &mut PamConfig, _mode: &str) {}

/// Parses PAM `argc` and `argv` into a [`PamConfig`].
///
/// Rejected arguments keep the default and are logged ([`ConfigWarning`]).
///
/// # Safety
///
/// If `argv` is non-null and `argc > 0`, `argv` must point to an array containing at least
/// `argc` pointers. Individual string pointers must either be null or point to null-terminated
/// C strings or valid memory of at least `MAX_ARG_LEN` bytes.
pub unsafe fn parse_argv(argc: i32, argv: *const *const u8) -> PamConfig {
    // SAFETY: same contract as this function.
    let (config, warnings) = unsafe { parse_argv_with_warnings(argc, argv) };
    log_warnings(&warnings);
    config
}

/// [`parse_argv`] returning the warnings instead of logging them.
///
/// # Safety
///
/// Same contract as [`parse_argv`].
pub unsafe fn parse_argv_with_warnings(
    argc: i32,
    argv: *const *const u8,
) -> (PamConfig, Vec<ConfigWarning>) {
    // SAFETY: same contract as this function.
    let (args, mut warnings) = unsafe { collect_argv(argc, argv) };
    let (config, parse_warnings) = parse_cstrs_with_warnings(args);
    warnings.extend(parse_warnings);
    (config, warnings)
}

/// [`collect_argv`] logging its warnings; used by the exported `pam_sm_authenticate`.
///
/// # Safety
///
/// Same contract as [`parse_argv`]; the returned strings borrow the caller's memory and
/// must not outlive the PAM call.
pub unsafe fn collect_argv_logged<'a>(
    argc: i32,
    argv: *const *const u8,
) -> Vec<&'a std::ffi::CStr> {
    // SAFETY: same contract as this function.
    let (args, warnings) = unsafe { collect_argv(argc, argv) };
    log_warnings(&warnings);
    args
}

/// Reads at most `MAX_ARGC` `argv` entries as bounded C strings.
///
/// A null entry, an entry without a NUL byte within `MAX_ARG_LEN` bytes and entries
/// beyond `MAX_ARGC` are skipped with a [`ConfigWarning`].
///
/// # Safety
///
/// Same contract as [`parse_argv`]; the returned strings borrow the caller's memory.
pub unsafe fn collect_argv<'a>(
    argc: i32,
    argv: *const *const u8,
) -> (Vec<&'a std::ffi::CStr>, Vec<ConfigWarning>) {
    let mut args = Vec::new();
    let mut warnings = Vec::new();

    if argv.is_null() || argc <= 0 {
        return (args, warnings);
    }

    let Ok(total) = usize::try_from(argc) else {
        return (args, warnings);
    };
    let count = total.min(MAX_ARGC);

    for index in 0..count {
        // SAFETY: `index < count <= argc`, `argv` is non-null and holds `argc` pointers;
        // pointer arithmetic from a non-null base is never null, so only the entry itself
        // is checked below (GitHub #264).
        let arg_ptr = unsafe { *argv.add(index) };
        if arg_ptr.is_null() {
            warnings.push(ConfigWarning::NullArgument { index });
            continue;
        }
        match extract_bounded_cstr(arg_ptr) {
            Some(arg) => args.push(arg),
            None => warnings.push(ConfigWarning::ArgumentTooLong { index }),
        }
    }

    if total > count {
        warnings.push(ConfigWarning::TooManyArguments {
            ignored: total.saturating_sub(count),
        });
    }

    (args, warnings)
}

/// Borrows a null-terminated C string of fewer than `MAX_ARG_LEN` bytes, reading at
/// most `MAX_ARG_LEN` bytes; `None` when no NUL byte is found within that bound.
fn extract_bounded_cstr<'a>(ptr: *const u8) -> Option<&'a std::ffi::CStr> {
    if ptr.is_null() {
        return None;
    }

    let mut len = 0usize;
    while len < MAX_ARG_LEN {
        // SAFETY: `len < MAX_ARG_LEN` bounds the pointer read within a known small region.
        let byte = unsafe { *ptr.add(len) };
        if byte == 0 {
            // SAFETY: `ptr` points to `len` initialized bytes followed by the NUL byte just read.
            let with_nul = unsafe { std::slice::from_raw_parts(ptr, len.saturating_add(1)) };
            return std::ffi::CStr::from_bytes_with_nul(with_nul).ok();
        }
        len = len.saturating_add(1);
    }

    // Unterminated within bounds
    None
}
