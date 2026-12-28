//! `soos-remote` binary entry point (GitHub #339, spec §2.2, §4; Funnel/passkey spec §9.1).
//!
//! Start sequence: tracing to stderr (journald; the fixed `info` filter of
//! `logging::service_filter`, never `RUST_LOG`, GitHub #478) → refuse root → command line → default
//! configuration path → bounded configuration load → either one of the local subcommands
//! (`enroll-code`, `phone`, `passkeys list`, `passkeys remove N`, `sessions revoke-all`) or the service: current-thread Tokio
//! runtime → socket directory and listener → `serve` until SIGTERM / SIGINT.
//! Configuration-class failures exit `EXIT_CONFIG` (78, never restarted by the user unit),
//! runtime failures exit `EXIT_RUNTIME` (1, restarted).
//!
//! With `password_alerts = true` the service resolves the owner's login once (passwd entry
//! of the process uid) and wires the `journalctl` source of the failed-password alerts (ADR
//! 2026-10-06 "Failed-Password Alerts in `soos-remote` From the System Journal"); an
//! unresolvable login leaves the alerts `unavailable` and the service still starts.
//!
//! With `push_notifications = true` the service also wires Web Push (ADR 2026-10-06 "Web
//! Push Notifications for Failed-Password Alerts Through a Separate Sender Unit"): the store
//! `remote-push.json` next to the credential store and the Unix-socket transport to
//! `soos-push-sender`. `push list`, `push remove N` and `push reset` manage the store
//! locally; their lines never contain an endpoint path or a key.
//!
//! With `camera_view = true` the service also wires the live camera view (ADR 2026-10-07
//! "Live Camera View in `soos-remote` Through the Daemon Preview Channel"): one daemon
//! preview client per view on `/run/soos/daemon.sock` (root peer only), never a device.
//!
//! With `battery_status = true` (the default) the service also wires the battery level of
//! the PC from the kernel power-supply class directory (ADR 2026-10-07 "Live Battery Level in
//! `soos-remote`"). The runtime shutdown is bounded by `RUNTIME_SHUTDOWN_TIMEOUT_MS`, so a
//! blocking read stuck in a hung driver never delays the service stop past that bound.
//!
//! With `offline_alerts = true` (which requires `push_notifications = true`) the service also
//! records offline intervals and sends a back-online push (ADR 2026-10-13 "Offline History and
//! Back-Online Push Notifications in `soos-remote`"): the store `remote-network.json` next to
//! the credential store, read-only NetworkManager and logind property reads.
//!
//! Subcommand output goes through `writeln!` on a locked stdout; nothing printed ever
//! contains a credential id, a public key, a user handle or a Tailscale login. The enrollment
//! code is printed exactly once, by `enroll-code` or `phone` (inside the pairing URL and its QR
//! code, GitHub #735 PR 3), and never logged. `phone` without `rp_id` exits
//! `EXIT_PHONE_NO_RP_ID` (2) with one line and writes no code.

#![forbid(unsafe_code)]

use std::env;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use clap::{Parser, Subcommand};
use tracing::{error, info, warn};

use soos_locate::geoclue::GeoClueSource;
use soos_locate::LocateMode;
use soos_push_protocol::{PUSH_SOCKET_DIR_NAME, PUSH_SOCKET_FILE_NAME};
use soos_remote::alerts::AlertSettings;
use soos_remote::auth::system_random;
use soos_remote::battery::SysfsBattery;
use soos_remote::camera::CameraSettings;
use soos_remote::camera_ipc::{DaemonPreviewClient, PreviewSource, PreviewSourceFactory};
use soos_remote::config::{
    check_not_root, default_config_path, load_config, load_config_with_android,
    resolve_alerts_ack_path, resolve_credentials_path, resolve_network_store_path,
    resolve_push_store_path, AndroidAppConfig, RemoteConfig, RemoteGates,
};
use soos_remote::credentials::device_bound::{CredentialKind, DeviceBoundPolicy};
use soos_remote::credentials::{credential_fingerprint, CredentialStore, StoreError};
use soos_remote::enroll::{issue_code, remove_code_file};
use soos_remote::journal::{JournalctlSource, OwnerLogin};
use soos_remote::logging::service_filter;
use soos_remote::logind::ZbusSessionSource;
use soos_remote::lost_mode::DaemonLostModeClient;
use soos_remote::offline::{OfflineClock, OfflineSettings, SystemOfflineClock, ZbusNetworkSource};
use soos_remote::phone::{phone_lines, EXIT_PHONE_NO_RP_ID};
use soos_remote::push::{
    push_socket_candidates, subscription_line, PushSettings, PushStore, PushStoreError,
    UnixPushTransport,
};
use soos_remote::ring::RingSettings;
use soos_remote::server::{serve, ServerState};
use soos_remote::sessions_revoke::request_revoke_all;
use soos_remote::socket::{bind_listener, prepare_socket_dir, SocketError};
use soos_remote::tap_notice::DaemonTapNoticeClient;
use soos_remote::unlock_grant::DaemonUnlockGrantClient;
use soos_remote::unlock_history::{boot_pause, HistoryWiring, HISTORY_PAUSE};
use soos_remote::unlock_permit::DaemonUnlockPermitClient;
use soos_remote::{
    CAMERA_DAEMON_SOCKET_PATH, CONFIG_ACCEPTED, CONFIG_REFUSED, EXIT_CONFIG, EXIT_RUNTIME,
    KILL_SWITCH_PATH, MAX_PASSKEYS, MAX_PUSH_SUBSCRIPTIONS, RUNTIME_SHUTDOWN_TIMEOUT_MS,
    STORE_LOCK_TIMEOUT_MS,
};
use soos_ring::tools::START_DEADLINE_MS;
use soos_ring::{NoopObserver, RestoreFile, RingControl, RingSupervisor, SystemSink};

/// Command line of `soos-remote`.
#[derive(Debug, Parser)]
#[command(
    name = "soos-remote",
    about = "soos remote companion: lock status, remote lock and passkey-protected remote unlock over a Unix socket behind Tailscale Serve or Funnel",
    disable_help_subcommand = true
)]
struct Args {
    /// Configuration file (default: $XDG_CONFIG_HOME/soos/remote.toml, else
    /// $HOME/.config/soos/remote.toml).
    #[arg(long, value_name = "PATH", global = true)]
    config: Option<PathBuf>,
    /// Without a subcommand the service runs.
    #[command(subcommand)]
    command: Option<Command>,
}

/// Local administration subcommands (never reachable over the socket).
#[derive(Debug, Subcommand)]
enum Command {
    /// Print a one-time enrollment code (valid 5 minutes, single use) to register a passkey
    /// from the phone over the tailnet.
    EnrollCode,
    /// Print one QR code that pairs the phone: it opens https://<rp_id>/#enroll=<code> with a
    /// fresh one-time code (valid 5 minutes, single use) to create the passkey and open the app.
    Phone,
    /// Read the configuration as the service does at its start, and do nothing else: exit 0 and
    /// one line when it is accepted, 78 when it is refused.
    CheckConfig,
    /// List or remove the registered passkeys.
    Passkeys {
        #[command(subcommand)]
        action: PasskeysAction,
    },
    /// List or remove the Web Push subscriptions, or replace the push key.
    Push {
        #[command(subcommand)]
        action: PushAction,
    },
    /// End the Funnel web sessions without removing a passkey.
    Sessions {
        #[command(subcommand)]
        action: SessionsAction,
    },
}

/// `soos-remote sessions …`.
#[derive(Debug, Subcommand)]
enum SessionsAction {
    /// End every Funnel web session at its next request (a stolen session cookie included);
    /// the registered passkeys are kept, so the phone signs in again with its passkey.
    RevokeAll,
}

/// `soos-remote push …`.
#[derive(Debug, Subcommand)]
enum PushAction {
    /// Index, push service host and creation time of every subscription.
    List,
    /// Remove subscription number N (as shown by `list`, 1-based).
    Remove {
        /// 1-based index.
        index: usize,
    },
    /// Replace the push key and drop every subscription (each phone must enable
    /// notifications again).
    Reset,
}

/// `soos-remote passkeys …`.
#[derive(Debug, Subcommand)]
enum PasskeysAction {
    /// Index, kind, registration time, backup state and a short fingerprint of every passkey.
    List,
    /// Remove passkey number N (as shown by `list`, 1-based).
    Remove {
        /// 1-based index.
        index: usize,
    },
}

fn main() -> ExitCode {
    // Fixed filter, never the environment (GitHub #478, RUNLB-01): an inherited variable can
    // neither silence the audit lines nor raise dependency logging.
    let _ = tracing_subscriber::fmt()
        .with_env_filter(service_filter())
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .without_time()
        .try_init();

    // No core dump of camera frames or keys (GitHub #593): first, before anything is read.
    if !soos_remote::process_guard::disable_core_dumps().is_complete() {
        warn!("core dump protection incomplete: a crash may write memory to disk");
    }

    let uid = nix::unistd::getuid().as_raw();
    let euid = nix::unistd::geteuid().as_raw();
    if let Err(err) = check_not_root(uid, euid) {
        error!(%err, "refusing to start");
        return ExitCode::from(EXIT_CONFIG);
    }

    let args = match Args::try_parse() {
        Ok(args) => args,
        Err(err) => {
            if matches!(
                err.kind(),
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion
            ) {
                let _ = err.print();
                return ExitCode::SUCCESS;
            }
            error!(kind = ?err.kind(), "invalid command line");
            return ExitCode::from(EXIT_CONFIG);
        }
    };

    let config_path = match args.config {
        Some(path) => path,
        None => match default_config_path(
            env::var_os("XDG_CONFIG_HOME").as_deref(),
            env::var_os("HOME").as_deref(),
        ) {
            Ok(path) => path,
            Err(err) => {
                error!(%err, "no configuration path");
                return ExitCode::from(EXIT_CONFIG);
            }
        },
    };
    let checks = matches!(args.command, Some(Command::CheckConfig));
    let runtime_dir = env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let config = match load_config(&config_path, runtime_dir.as_deref()) {
        Ok(config) => config,
        Err(err) => {
            error!(%err, "configuration refused");
            return refused(checks);
        }
    };
    // The optional `[android]` override (ADR 2026-12-11), never logged: `load_config` has already
    // validated it; this second bounded read returns it, and a file that changed in between
    // refuses the start.
    let (android, gates, locate, locate_funnel, device_bound, unlock_history) =
        match load_config_with_android(&config_path, runtime_dir.as_deref()) {
            Ok(loaded) if loaded.remote == config => (
                loaded.android,
                loaded.gates,
                loaded.locate,
                loaded.locate_funnel,
                loaded.device_bound,
                loaded.unlock_history,
            ),
            Ok(_) => {
                error!("configuration changed during start-up");
                return refused(checks);
            }
            Err(err) => {
                error!(%err, "configuration refused");
                return refused(checks);
            }
        };
    let credentials_path = match resolve_credentials_path(&config.auth, &config_path) {
        Ok(path) => path,
        Err(err) => {
            error!(%err, "configuration refused");
            return refused(checks);
        }
    };

    match args.command {
        Some(Command::EnrollCode) => enroll_code(&config, uid),
        Some(Command::Phone) => phone(&config, uid),
        Some(Command::CheckConfig) => say_lines(&[CONFIG_ACCEPTED.to_owned()]),
        Some(Command::Passkeys { action }) => passkeys(action, &config_path, credentials_path, uid),
        Some(Command::Push { action }) => push_command(action, &credentials_path, uid),
        Some(Command::Sessions {
            action: SessionsAction::RevokeAll,
        }) => sessions_revoke_all(&config, uid),
        None => {
            // Which files are in effect (GitHub #533): the journal names the configuration and
            // the passkey store this service loaded, before anything else it does.
            info!(
                config_path = %config_path.display(),
                credentials_path = %credentials_path.display(),
                "configuration loaded"
            );
            // The legacy default sender socket (no explicit `push_socket_path`): the system
            // socket is tried first (ADR 2026-10-23).
            let derived_push_socket = runtime_dir
                .as_deref()
                .map(|dir| dir.join(PUSH_SOCKET_DIR_NAME).join(PUSH_SOCKET_FILE_NAME));
            // The intruder alarm state file sits next to the loaded remote.toml (GitHub #743).
            let intruder_state_path = soos_intruder::state_path_next_to(&config_path);
            run_service(
                config,
                ServiceOptions {
                    android,
                    gates,
                    locate,
                    locate_funnel,
                    device_bound,
                    unlock_history,
                },
                credentials_path,
                uid,
                derived_push_socket,
                intruder_state_path,
            )
        }
    }
}

/// Unix time in seconds (0 when the clock is before the epoch).
fn now_unix_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Unix time in milliseconds (0 when the clock is before the epoch), the wall clock of the
/// offline history (R3-1: read here, injected elsewhere).
fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The offline history settings (`None` when `offline_alerts` is off, which the configuration
/// allows only together with push, or when the store path is refused).
fn offline_wiring(
    config: &RemoteConfig,
    credentials_path: &std::path::Path,
) -> Option<OfflineSettings> {
    if !(config.offline.enabled && config.push.enabled) {
        return None;
    }
    match resolve_network_store_path(credentials_path) {
        Ok(store_path) => Some(OfflineSettings { store_path }),
        Err(err) => {
            warn!(%err, "offline history path refused: offline alerts unavailable");
            None
        }
    }
}

/// Writes `text` and a newline on a locked stdout.
fn say(text: &str) -> Result<(), std::io::Error> {
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    writeln!(out, "{text}")?;
    out.flush()
}

/// The configuration is refused: `check-config` says it on stdout, in one fixed line.
fn refused(checks: bool) -> ExitCode {
    if checks {
        let _ = say(CONFIG_REFUSED);
    }
    ExitCode::from(EXIT_CONFIG)
}

/// `soos-remote enroll-code`: a fresh 5-minute single-use code, written (hashed) to the
/// socket directory and printed once.
fn enroll_code(config: &RemoteConfig, uid: u32) -> ExitCode {
    let Some(rp_id) = config.auth.rp_id.as_deref() else {
        error!("rp_id is not configured");
        return ExitCode::from(EXIT_CONFIG);
    };
    let Some(socket_dir) = config.socket_path.parent() else {
        error!("socket path has no parent directory");
        return ExitCode::from(EXIT_CONFIG);
    };
    if let Err(err) = prepare_socket_dir(socket_dir, uid) {
        return socket_failure(&err, "socket directory refused");
    }
    let code = match issue_code(socket_dir, now_unix_s(), &system_random()) {
        Ok(code) => code,
        Err(err) => {
            error!(%err, "enrollment code refused");
            return ExitCode::from(EXIT_RUNTIME);
        }
    };
    let shown = code.display();
    let printed = say(&format!(
        "Enrollment code: {shown} (valid 5 min, single use)"
    ))
    .and_then(|()| {
        say(&format!(
            "Open https://{rp_id} on the phone over the tailnet (VPN on), then tap \"Add this device's passkey\" and type the code."
        ))
    });
    match printed {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::from(EXIT_RUNTIME),
    }
}

/// `soos-remote sessions revoke-all` (GitHub #749): writes the local request file in the
/// socket directory; the running service ends every web session at its next request or
/// keep-alive (or at its next start), without touching the passkeys. No `rp_id` is needed.
fn sessions_revoke_all(config: &RemoteConfig, uid: u32) -> ExitCode {
    let Some(socket_dir) = config.socket_path.parent() else {
        error!("socket path has no parent directory");
        return ExitCode::from(EXIT_CONFIG);
    };
    if let Err(err) = prepare_socket_dir(socket_dir, uid) {
        return socket_failure(&err, "socket directory refused");
    }
    if let Err(err) = request_revoke_all(socket_dir, &system_random()) {
        error!(%err, "session revocation refused");
        return ExitCode::from(EXIT_RUNTIME);
    }
    let printed =
        say("Every Funnel web session ends at its next request; the registered passkeys are kept.")
            .and_then(|()| say("Sign in again on the phone with your passkey."));
    match printed {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::from(EXIT_RUNTIME),
    }
}

/// `soos-remote phone`: a fresh one-time code issued exactly like `enroll-code`, printed once
/// as the QR code of `https://<rp_id>/#enroll=<code>`, the same URL as text and a one-line
/// instruction (spec §3.5). Without `rp_id`: one line, no code, `EXIT_PHONE_NO_RP_ID`.
fn phone(config: &RemoteConfig, uid: u32) -> ExitCode {
    let Some(rp_id) = config.auth.rp_id.as_deref() else {
        error!("rp_id is not configured in remote.toml: soos-remote phone needs the full node host name");
        return ExitCode::from(EXIT_PHONE_NO_RP_ID);
    };
    let Some(socket_dir) = config.socket_path.parent() else {
        error!("socket path has no parent directory");
        return ExitCode::from(EXIT_CONFIG);
    };
    if let Err(err) = prepare_socket_dir(socket_dir, uid) {
        return socket_failure(&err, "socket directory refused");
    }
    let code = match issue_code(socket_dir, now_unix_s(), &system_random()) {
        Ok(code) => code,
        Err(err) => {
            error!(%err, "enrollment code refused");
            return ExitCode::from(EXIT_RUNTIME);
        }
    };
    let lines = match phone_lines(rp_id, &code) {
        Ok(lines) => lines,
        Err(err) => {
            // A code nobody can see is withdrawn at once.
            remove_code_file(socket_dir);
            error!(%err, "pairing code not drawn");
            return ExitCode::from(EXIT_RUNTIME);
        }
    };
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let printed = lines
        .iter()
        .try_for_each(|line| writeln!(out, "{line}"))
        .and_then(|()| out.flush());
    match printed {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::from(EXIT_RUNTIME),
    }
}

/// `soos-remote passkeys list|remove N` on the resolved credential store.
fn passkeys(
    action: PasskeysAction,
    config_path: &std::path::Path,
    credentials_path: PathBuf,
    uid: u32,
) -> ExitCode {
    let mut store = CredentialStore::new(credentials_path.clone(), uid);
    match action {
        PasskeysAction::List => list_passkeys(&mut store, config_path, &credentials_path),
        PasskeysAction::Remove { index } => remove_passkey(&mut store, index, &credentials_path),
    }
}

/// Names the configuration and the store it read (GitHub #533), then prints one line per
/// stored passkey: index, kind (GitHub #354), registration time, backup state and the first 8
/// hex digits of SHA-256(credential id) (never the id itself). A missing store is reported as such, never
/// as "No passkey registered.".
fn list_passkeys(
    store: &mut CredentialStore,
    config_path: &std::path::Path,
    credentials_path: &std::path::Path,
) -> ExitCode {
    let file = match store.load() {
        Ok(file) => file.cloned(),
        Err(err) => {
            error!(%err, store = %credentials_path.display(), "credential store refused");
            return ExitCode::from(EXIT_RUNTIME);
        }
    };
    let mut lines = Vec::with_capacity(MAX_PASSKEYS.saturating_add(3));
    lines.push(format!("Configuration: {}", config_path.display()));
    let Some(file) = file else {
        lines.push(format!(
            "Passkey store not found at {}.",
            credentials_path.display()
        ));
        return say_lines(&lines);
    };
    lines.push(format!("Passkey store: {}", credentials_path.display()));
    let records = file.passkeys;
    if records.is_empty() {
        lines.push("No passkey registered.".to_string());
    }
    for (number, record) in (1usize..).zip(records.iter()) {
        let fingerprint = credential_fingerprint(&record.credential_id);
        let backup = match (record.backup_eligible, record.backup_state) {
            (true, true) => "synced",
            (true, false) => "sync-capable, not backed up",
            (false, _) => "device-bound",
        };
        let kind = CredentialKind::of(record.backup_eligible).as_str();
        lines.push(format!(
            "{number}  kind={kind}  created_unix_s={}  {backup}  fingerprint={fingerprint}",
            record.created_unix_s
        ));
    }
    say_lines(&lines)
}

/// Prints `lines` on stdout; `EXIT_RUNTIME` when stdout fails.
fn say_lines(lines: &[String]) -> ExitCode {
    for line in lines {
        if say(line).is_err() {
            return ExitCode::from(EXIT_RUNTIME);
        }
    }
    ExitCode::SUCCESS
}

/// Removes record `index` (1-based). The user handle is kept even when the last record goes.
fn remove_passkey(
    store: &mut CredentialStore,
    index: usize,
    credentials_path: &std::path::Path,
) -> ExitCode {
    if index == 0 || index > MAX_PASSKEYS {
        error!(store = %credentials_path.display(), "no such passkey");
        return ExitCode::from(EXIT_CONFIG);
    }
    let removed = store.update(&system_random(), |current| {
        let mut file = current.ok_or(StoreError::NoSuchPasskey)?;
        let position = index.saturating_sub(1);
        if position >= file.passkeys.len() {
            return Err(StoreError::NoSuchPasskey);
        }
        file.passkeys.remove(position);
        Ok((file, ()))
    });
    match removed {
        Ok(()) => match say(&format!("Passkey {index} removed.")) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::from(EXIT_RUNTIME),
        },
        Err(StoreError::NoSuchPasskey) => {
            error!(store = %credentials_path.display(), "no such passkey");
            ExitCode::from(EXIT_CONFIG)
        }
        Err(err) => {
            error!(%err, "credential store refused");
            ExitCode::from(EXIT_RUNTIME)
        }
    }
}

/// Retries `op` while the push store is locked by the service, for at most
/// `STORE_LOCK_TIMEOUT_MS` (blocking sleeps are fine in the CLI).
fn with_push_lock<T>(
    mut op: impl FnMut() -> Result<T, PushStoreError>,
) -> Result<T, PushStoreError> {
    let started = std::time::Instant::now();
    loop {
        match op() {
            Err(PushStoreError::Locked)
                if started.elapsed() < std::time::Duration::from_millis(STORE_LOCK_TIMEOUT_MS) =>
            {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            other => return other,
        }
    }
}

/// `soos-remote push list|remove N|reset` on the push store next to the credential store.
fn push_command(action: PushAction, credentials_path: &std::path::Path, uid: u32) -> ExitCode {
    let path = match resolve_push_store_path(credentials_path) {
        Ok(path) => path,
        Err(err) => {
            error!(%err, "configuration refused");
            return ExitCode::from(EXIT_CONFIG);
        }
    };
    let store = PushStore::new(path, uid);
    let random = system_random();
    let lines = match action {
        PushAction::List => match store.load() {
            Ok(Some(file)) if !file.subscriptions.is_empty() => (1usize..)
                .zip(file.subscriptions.iter())
                .map(|(number, sub)| subscription_line(number, sub))
                .collect(),
            Ok(_) => vec!["No push subscription.".to_string()],
            Err(err) => {
                error!(%err, "push store refused");
                return ExitCode::from(EXIT_RUNTIME);
            }
        },
        PushAction::Remove { index } => {
            if index == 0 || index > MAX_PUSH_SUBSCRIPTIONS {
                error!("no such push subscription");
                return ExitCode::from(EXIT_CONFIG);
            }
            match with_push_lock(|| store.remove_index(index, &random)) {
                Ok(true) => vec![format!("Push subscription {index} removed.")],
                Ok(false) => {
                    error!("no such push subscription");
                    return ExitCode::from(EXIT_CONFIG);
                }
                Err(err) => {
                    error!(%err, "push store refused");
                    return ExitCode::from(EXIT_RUNTIME);
                }
            }
        }
        PushAction::Reset => match with_push_lock(|| store.reset(&random)) {
            Ok(_) => vec![
                "Push key replaced; every subscription was removed.".to_string(),
                "Open the soos app on each phone and tap \"Enable notifications\" again."
                    .to_string(),
            ],
            Err(err) => {
                error!(%err, "push store refused");
                return ExitCode::from(EXIT_RUNTIME);
            }
        },
    };
    for line in lines {
        if say(&line).is_err() {
            return ExitCode::from(EXIT_RUNTIME);
        }
    }
    ExitCode::SUCCESS
}

/// The Web Push settings and transport (`None` when push is off or `rp_id`/the socket path
/// is missing, which the configuration already refuses). Without an explicit
/// `push_socket_path` the transport tries the system sender socket first, then the legacy
/// per-user one (`push_socket_candidates`).
fn push_wiring(
    config: &RemoteConfig,
    credentials_path: &std::path::Path,
    uid: u32,
    derived_push_socket: Option<&std::path::Path>,
) -> Option<(PushSettings, Arc<UnixPushTransport>)> {
    if !config.push.enabled {
        return None;
    }
    let rp_id = config.auth.rp_id.clone()?;
    let socket_path = config.push.socket_path.clone()?;
    let store_path = match resolve_push_store_path(credentials_path) {
        Ok(path) => path,
        Err(err) => {
            warn!(%err, "push store path refused: push notifications unavailable");
            return None;
        }
    };
    let subject = config
        .push
        .vapid_subject
        .clone()
        .unwrap_or_else(|| format!("https://{rp_id}"));
    Some((
        PushSettings {
            store_path,
            subject,
            previews: config.push.previews,
            rp_id,
        },
        Arc::new(UnixPushTransport::with_candidates(
            push_socket_candidates(&socket_path, derived_push_socket, uid),
            uid,
        )),
    ))
}

/// The settings of `remote.toml` kept outside [`RemoteConfig`]: the `[android]` override, the
/// gates, `locate` and `locate_funnel` (GitHub #679), `device_bound_actions` (GitHub #354),
/// `unlock_history` (GitHub #921).
struct ServiceOptions {
    android: Option<AndroidAppConfig>,
    gates: RemoteGates,
    locate: LocateMode,
    locate_funnel: bool,
    device_bound: DeviceBoundPolicy,
    unlock_history: bool,
}

/// The service: current-thread runtime, then [`run`].
fn run_service(
    config: RemoteConfig,
    options: ServiceOptions,
    credentials_path: PathBuf,
    uid: u32,
    derived_push_socket: Option<PathBuf>,
    intruder_state_path: Option<PathBuf>,
) -> ExitCode {
    if config.allow_unlock && config.auth.rp_id.is_none() {
        warn!("allow_unlock is set but rp_id is not: every remote unlock is refused");
    }
    if options.unlock_history && config.auth.rp_id.is_none() {
        warn!("unlock_history is set but rp_id is not: no history is kept");
    }
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(err) => {
            error!(%err, "runtime start failed");
            return ExitCode::from(EXIT_RUNTIME);
        }
    };
    let code = runtime.block_on(run(
        config,
        options,
        credentials_path,
        uid,
        derived_push_socket,
        intruder_state_path,
    ));
    // Blocking-pool tasks still running (a battery read stuck in a hung driver, a push store
    // write, which is temp file + fsync + rename) are abandoned after this bound (B-13).
    runtime.shutdown_timeout(Duration::from_millis(RUNTIME_SHUTDOWN_TIMEOUT_MS));
    code
}

/// Socket preparation, signal handling and the server loop (inside the runtime).
async fn run(
    config: RemoteConfig,
    options: ServiceOptions,
    credentials_path: PathBuf,
    uid: u32,
    derived_push_socket: Option<PathBuf>,
    intruder_state_path: Option<PathBuf>,
) -> ExitCode {
    let ServiceOptions {
        android,
        gates,
        locate,
        locate_funnel,
        device_bound,
        unlock_history,
    } = options;
    let Some(parent) = config.socket_path.parent() else {
        error!("socket path has no parent directory");
        return ExitCode::from(EXIT_CONFIG);
    };
    if let Err(err) = prepare_socket_dir(parent, uid) {
        return socket_failure(&err, "socket directory refused");
    }
    let listener = match bind_listener(&config.socket_path, uid) {
        Ok(listener) => listener,
        Err(err) => return socket_failure(&err, "socket bind refused"),
    };
    info!(socket_path = %config.socket_path.display(), "listening");

    let mut sigterm = match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        Ok(signal) => signal,
        Err(err) => {
            error!(%err, "signal handler setup failed");
            return ExitCode::from(EXIT_RUNTIME);
        }
    };
    let shutdown = async move {
        tokio::select! {
            _ = sigterm.recv() => {}
            _ = tokio::signal::ctrl_c() => {}
        }
        info!("shutdown signal received");
    };

    let alerts = config
        .alerts
        .enabled
        .then(|| alert_settings(&config, &credentials_path, uid));
    let push = push_wiring(
        &config,
        &credentials_path,
        uid,
        derived_push_socket.as_deref(),
    );
    let camera = config.camera.enabled.then(|| {
        let factory: PreviewSourceFactory = Arc::new(move || -> Box<dyn PreviewSource> {
            Box::new(DaemonPreviewClient::new(
                PathBuf::from(CAMERA_DAEMON_SOCKET_PATH),
                uid,
            ))
        });
        (CameraSettings::from_config(&config.camera), factory)
    });
    let offline = offline_wiring(&config, &credentials_path);
    let ring = if config.ring.enabled {
        ring_wiring(uid).await
    } else {
        None
    };
    let battery = if config.battery.enabled {
        Some(Arc::new(SysfsBattery::kernel()))
    } else {
        None
    };
    // Security review 2026-11-10 (GitHub #607, #595, #637): the configured gates and the
    // global kill switch, always applied by the service.
    let state = ServerState::new(config, uid, ZbusSessionSource::new())
        .with_credentials_path(credentials_path)
        .with_gates(gates)
        // GitHub #354: the opt-in device-bound policy of unlock and camera start (off by default).
        .with_device_bound(device_bound)
        .with_kill_switch_path(PathBuf::from(KILL_SWITCH_PATH))
        // GitHub #570: arming lost mode from the phone, always wired; the route needs a fresh
        // passkey assertion and can only arm, never clear.
        .with_lost_mode(Arc::new(DaemonLostModeClient::new(
            PathBuf::from(CAMERA_DAEMON_SOCKET_PATH),
            uid,
        )));
    // GitHub #684 (owner decision of 2026-12-23): the permit asks with the kind that adds the
    // rate limit shared with the proximity tap unlock, falling back for an older daemon. Laid
    // out by hand: the invariant HWK45 pins the text of this call.
    #[rustfmt::skip]
    let state = state
        .with_unlock_permit(Arc::new(DaemonUnlockPermitClient::new(
            PathBuf::from(CAMERA_DAEMON_SOCKET_PATH),
            uid,
        ).with_tap_gate()));
    let mut state = state
        // GitHub #684: the activity notice of a proximity tap unlock. Polled only when Web Push
        // is active; the daemon answers a refusal unless `[proximity] tap_unlock` is on.
        .with_tap_notice(Arc::new(DaemonTapNoticeClient::new(
            PathBuf::from(CAMERA_DAEMON_SOCKET_PATH),
            uid,
        )));
    // GitHub #921: opt-in. Without it nothing reads logind, and the daemon is never asked.
    if unlock_history {
        state = state.with_unlock_history(HistoryWiring {
            grants: Arc::new(DaemonUnlockGrantClient::new(
                PathBuf::from(CAMERA_DAEMON_SOCKET_PATH),
                uid,
            )),
            clock: Arc::new(SystemOfflineClock::new(Arc::new(now_unix_ms))),
            pause: Arc::new(|| Box::pin(boot_pause(HISTORY_PAUSE))),
        });
    }
    if let Some(app) = android {
        state = state.with_android_app(app);
    }
    // GitHub #679: the GeoClue source is built only for `locate = "on_request"`; with `off` the
    // routes answer 404 and no system bus connection is ever opened for a position.
    if locate == LocateMode::OnRequest {
        state = state
            .with_locate(locate, Arc::new(GeoClueSource::new()))
            .with_locate_funnel(locate_funnel);
    }
    if let Some(settings) = alerts {
        state = state.with_password_alerts(settings, Arc::new(JournalctlSource));
    }
    if let Some((settings, transport)) = push {
        state = state.with_push(settings, transport);
    }
    if let Some((settings, factory)) = camera {
        state = state.with_camera(settings, factory);
    }
    if let Some((settings, control)) = ring {
        state = state.with_ring(settings, control);
    }
    // The intruder alarm state file (GitHub #743); without a path the alarm stays disarmed
    // and its status says the file is unreadable. The engine probe is never wired here.
    if let Some(path) = intruder_state_path {
        state = state.with_intruder_state_path(path);
    }
    // The alarm signal file of the lock-screen vignette (GitHub #743, part 2) lives in the
    // validated runtime directory; the light test hook is never wired here.
    if let Some(dir) = ring_runtime_dir(uid) {
        state = state.with_intruder_light_dir(dir);
    }
    if let Some(source) = battery {
        state = state.with_battery(source);
    }
    if let Some(settings) = offline {
        let clock: Arc<dyn OfflineClock> = Arc::new(SystemOfflineClock::new(Arc::new(now_unix_ms)));
        state = state.with_offline_alerts(settings, Arc::new(ZbusNetworkSource::new()), clock);
    }
    let state = Arc::new(state);
    match serve(listener, state, shutdown).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            error!(%err, "server stopped");
            ExitCode::from(EXIT_RUNTIME)
        }
    }
}

/// The user's runtime directory for the ring: the absolute `$XDG_RUNTIME_DIR`, a real directory
/// owned by `uid` without group or other access (it holds the restore record and the audio
/// sockets). `None` leaves the ring unavailable; it is never replaced by `/tmp`.
fn ring_runtime_dir(uid: u32) -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let dir = PathBuf::from(env::var_os("XDG_RUNTIME_DIR")?);
    if !dir.is_absolute() {
        return None;
    }
    let meta = std::fs::symlink_metadata(&dir).ok()?;
    (meta.is_dir() && meta.uid() == uid && meta.mode() & 0o077 == 0).then_some(dir)
}

/// The ring: startup recovery of an unclean stop (bounded, never fatal: a down audio server or a
/// missing tool only logs one fixed line) and the supervisor. `None` without a usable runtime
/// directory (the ring then answers `audio_unavailable`).
async fn ring_wiring(uid: u32) -> Option<(RingSettings, Arc<dyn RingControl>)> {
    let Some(dir) = ring_runtime_dir(uid) else {
        warn!("runtime directory unusable: the ring is unavailable");
        return None;
    };
    let restore = RestoreFile::in_dir(dir.clone(), uid);
    let recover_file = restore.clone();
    let recover_dir = dir.clone();
    let recovery = tokio::task::spawn_blocking(move || {
        let mut sink = SystemSink::new(recover_dir);
        recover_file.recover(&mut sink, now_unix_s())
    });
    if tokio::time::timeout(Duration::from_millis(START_DEADLINE_MS), recovery)
        .await
        .is_err()
    {
        warn!("previous audio level recovery timed out: it is retried at the next ring");
    }
    let supervisor = RingSupervisor::spawn(SystemSink::new(dir), Box::new(NoopObserver), restore);
    Some((RingSettings::default(), Arc::new(supervisor)))
}

/// The failed-password alert settings: the owner's login (passwd entry of `uid`; `None`
/// when unresolvable or invalid), the configured lock-screen programs and the
/// acknowledgement file next to the credential store (`None`: in memory only).
fn alert_settings(
    config: &RemoteConfig,
    credentials_path: &std::path::Path,
    uid: u32,
) -> AlertSettings {
    let owner_login = match nix::unistd::User::from_uid(nix::unistd::Uid::from_raw(uid)) {
        Ok(Some(user)) => OwnerLogin::parse(&user.name),
        Ok(None) | Err(_) => None,
    };
    if owner_login.is_none() {
        warn!("owner login unresolved: password alerts unavailable");
    }
    AlertSettings {
        owner_login,
        lock_screen_programs: config.alerts.lock_screen_programs.clone(),
        ack_path: resolve_alerts_ack_path(credentials_path).ok(),
    }
}

/// Persistent socket failures are configuration-class (`EXIT_CONFIG`); `Io` is retried by
/// systemd (`EXIT_RUNTIME`).
fn socket_failure(err: &SocketError, context: &'static str) -> ExitCode {
    error!(%err, "{context}");
    if err.is_persistent() {
        ExitCode::from(EXIT_CONFIG)
    } else {
        ExitCode::from(EXIT_RUNTIME)
    }
}
