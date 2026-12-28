//! `soos-admin` — Non-biometric diagnostic and administrative CLI.

#![forbid(unsafe_code)]
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "Administrative CLI diagnostic tool requires stdout/stderr communication"
)]

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use clap::{CommandFactory, FromArgMatches};
use soos_admin_cli::args::NetworkLockAction;
use soos_admin_cli::args::SettingsAction;
use soos_admin_cli::args::SwitchAction;
use soos_admin_cli::args::{
    camera_list_sensor_preference_given, CameraAction, Cli, Commands, OutputFormat,
    DEFAULT_SOCKET_PATH,
};
use soos_admin_cli::args::{IrEmitterAction, IrEmitterModeArg};
use soos_admin_cli::camera::{
    collect_list_report, probe_report, resolve_list_settings, CameraEnvironment,
};
use soos_admin_cli::error::AdminCliError;
use soos_admin_cli::feature_switch::{disable_feature, enable_feature, FeatureSwitch};
use soos_admin_cli::ir_emitter::{
    check_ir_node, configure_ir_emitter, ensure_same_node, probe_ir_emitter, ConfigureRequest,
    IrEmitterEnv, WriteOutcome,
};
use soos_admin_cli::logs::fetch_and_filter_logs;
use soos_admin_cli::network_lock::{
    install_network_lock, may_modify_root, network_lock_status, uninstall_network_lock, FileAction,
    InstallOptions, NetworkLockEnv, ProcServiceProbe, NETWORK_LOCK_RFKILL_DIR,
    NETWORK_LOCK_RFKILL_FILE, NETWORK_LOCK_RULES_DIR, NETWORK_LOCK_RULES_FILE,
};
use soos_admin_cli::redact::DefaultRedactionFilter;
use soos_admin_cli::settings_apply;
use soos_admin_cli::status::query_status;
use soos_admin_cli::test_pam::{effective_timeout_ms, simulate_pam_auth};
use soos_admin_cli::user::add_user_to_soos_group;
use soos_camera_v4l::diagnostics::SystemV4lDeviceProbe;
use soos_camera_v4l::uvc_xu::{UvcXuDevice, PROBE_MAX_UNIT_ID};
use soos_camera_v4l::IrEmitterMode;

fn run() -> Result<(), AdminCliError> {
    // Parsed through `ArgMatches` so `camera list` can tell an explicit `--sensor-preference`
    // from the clap default (the daemon configuration applies only to the latter).
    let matches = Cli::command().get_matches();
    let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());
    let socket_path: PathBuf = cli
        .socket_path
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_SOCKET_PATH));

    match &cli.command {
        Commands::Status(args) => {
            let report = query_status(&socket_path, &args.unit)?;

            match cli.format {
                OutputFormat::Table => {
                    print!("{}", report.format_table());
                    // GitHub #683: the proximity gate, from the daemon's runtime status file
                    // next to its socket (an ignored gate is shown in upper case).
                    let runtime_dir = socket_path.parent().unwrap_or(Path::new("/"));
                    println!(
                        "Proximity Gate:      {}",
                        soos_admin_cli::proximity::runtime_summary(
                            soos_admin_cli::proximity::read_runtime(runtime_dir)
                        )
                    );
                    // GitHub #811: the maximum security mode, from the daemon configuration.
                    println!(
                        "Absence Lock:        {}",
                        soos_admin_cli::presence_mode::absence_lock_summary(Path::new(
                            soos_admin_cli::daemon_config::DEFAULT_DAEMON_CONFIG_PATH
                        ))
                    );
                    // GitHub #819 PR 4: the experimental sonar, from the daemon configuration
                    // (enums and the bound only; the helper runs in the owner's session).
                    println!(
                        "Sonar:               {}",
                        soos_admin_cli::sonar_config::sonar_summary(Path::new(
                            soos_admin_cli::daemon_config::DEFAULT_DAEMON_CONFIG_PATH
                        ))
                    );
                    // GitHub #680: the double-blink gesture and its opt-in eye-state model.
                    println!(
                        "Presence Intent:     {}",
                        soos_admin_cli::presence_intent::presence_intent_summary(Path::new(
                            soos_admin_cli::daemon_config::DEFAULT_DAEMON_CONFIG_PATH
                        ))
                    );
                    // GitHub #817: the security key unlock mode, flagged when the daemon's
                    // connection timeout is too short for the key touch.
                    println!(
                        "Security Key Unlock: {}",
                        soos_admin_cli::hwkey::key_unlock_summary(Path::new(
                            soos_admin_cli::daemon_config::DEFAULT_DAEMON_CONFIG_PATH
                        ))
                    );
                    // GitHub #817 PR 5: the lock-on-removal state, from the daemon's
                    // runtime status file next to its socket (enums only).
                    println!(
                        "Key Removal Lock:    {}",
                        soos_admin_cli::hwkey::removal_summary(runtime_dir)
                    );
                }
                OutputFormat::Json => {
                    println!("{}", report.to_json());
                }
            }

            if !report.is_healthy {
                std::process::exit(1);
            }
        }

        Commands::TestPam(args) => {
            let uid = args.uid.unwrap_or_else(|| nix::unistd::getuid().as_raw());
            let effective_ms = effective_timeout_ms(args.timeout_ms);
            if effective_ms != args.timeout_ms {
                eprintln!(
                    "[WARN] --timeout-ms {} is outside the PAM range; using {effective_ms} ms \
                     (pam_soos.so clamps timeout_ms the same way).",
                    args.timeout_ms
                );
            }
            let report = simulate_pam_auth(&socket_path, uid, &args.service, args.timeout_ms)?;

            match cli.format {
                OutputFormat::Table => {
                    print!("{}", report.format_table());
                }
                OutputFormat::Json => {
                    println!("{}", report.to_json());
                }
            }

            // GitHub #312: a rejected `Allow` (other nonce, late, stale) is a failure too.
            let code = report.exit_code();
            if code != 0 {
                std::process::exit(code);
            }
        }

        Commands::Logs(args) => {
            let filter = DefaultRedactionFilter;
            let mut stdout = io::stdout();
            fetch_and_filter_logs(args, &filter, &mut stdout)?;
        }

        Commands::AddUser(args) => {
            add_user_to_soos_group(&args.username)?;
            println!("[OK] User '{}' added to 'soos' group.", args.username);
        }

        Commands::Camera(args) => {
            if let CameraAction::IrEmitter(ir) = &args.action {
                return run_ir_emitter(&ir.action, cli.format);
            }
            let env = CameraEnvironment::default();
            let probe = SystemV4lDeviceProbe;
            let (text, code) = match &args.action {
                CameraAction::List(list) => {
                    let cli_preference = camera_list_sensor_preference_given(&matches)
                        .then_some(list.sensor_preference);
                    let settings =
                        resolve_list_settings(list.device.as_deref(), cli_preference, &list.config);
                    // On stderr, so the JSON on stdout keeps its schema.
                    eprint!("{}", settings.note());
                    let report = collect_list_report(
                        &env,
                        &probe,
                        settings.applied_preference(),
                        settings.explicit_device.as_deref(),
                    );
                    let json = list.json || cli.format == OutputFormat::Json;
                    let text = if json {
                        report.to_json()
                    } else {
                        report.format_table()
                    };
                    (text, report.exit_code())
                }
                CameraAction::Probe(probe_args) => {
                    let report = probe_report(&env, &probe, &probe_args.device);
                    let json = probe_args.json || cli.format == OutputFormat::Json;
                    let text = if json {
                        report.to_json()
                    } else {
                        report.format_table()
                    };
                    (text, report.exit_code())
                }
                CameraAction::IrEmitter(_) => return Ok(()),
            };
            println!("{}", text.trim_end());
            if code != 0 {
                std::process::exit(code);
            }
        }

        Commands::NetworkLock(args) => run_network_lock(&args.action, cli.format)?,

        Commands::LostMode(args) => run_lost_mode(&args.action, cli.format)?,

        Commands::Face(args) => run_feature_switch(FeatureSwitch::Face, args.action)?,

        Commands::Presence(args) => run_feature_switch(FeatureSwitch::Presence, args.action)?,

        Commands::Proximity(args) => run_proximity(&args.action, cli.format),

        Commands::Key(args) => run_key(&args.action, cli.format)?,

        Commands::AbsenceLock(args) => run_absence_lock(args.action, &args.config)?,
        Commands::Sonar(args) => run_sonar(args.action, &args.config)?,

        Commands::KeyUnlock(args) => run_key_unlock(args)?,

        Commands::Settings(args) => run_settings(args.action)?,

        Commands::Remote(args) => match args.action {
            soos_admin_cli::args::RemoteAction::ServeCheck => {
                let report = soos_admin_cli::serve_check::serve_check();
                match cli.format {
                    OutputFormat::Table => print!("{}", report.format_table()),
                    OutputFormat::Json => println!("{}", report.to_json()),
                }
                let code = report.exit_code();
                if code != 0 {
                    std::process::exit(code);
                }
            }
        },

        Commands::Pam(args) => match &args.action {
            soos_admin_cli::PamAction::Check { pam_dir, services } => {
                let report = soos_admin_cli::pam_check::check_pam_services(pam_dir, services)?;
                match cli.format {
                    OutputFormat::Table => print!("{}", report.format_table()),
                    OutputFormat::Json => println!("{}", report.to_json()),
                }
                let code = report.exit_code();
                if code != 0 {
                    std::process::exit(code);
                }
            }
        },

        Commands::Gdm(args) => {
            if args.action == soos_admin_cli::GdmAction::Enable {
                // Never point GDM at a module that is not installed (GitHub #177).
                let dirs: Vec<std::path::PathBuf> = match &args.pam_module_dir {
                    Some(dir) => vec![dir.clone()],
                    None => soos_admin_cli::gdm::DEFAULT_PAM_MODULE_DIRS
                        .iter()
                        .map(std::path::PathBuf::from)
                        .collect(),
                };
                if soos_admin_cli::gdm::find_pam_module(&dirs).is_none() {
                    return Err(AdminCliError::GdmConfig(format!(
                        "{} not found in {}; install soos first or pass --pam-module-dir",
                        soos_admin_cli::gdm::PAM_MODULE_FILE,
                        dirs.iter()
                            .map(|d| d.display().to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )));
                }
            }
            // GitHub #581: the flag is the one pam_soos.so reads for the service of --pam-file.
            let flag_dir = std::path::Path::new(soos_admin_cli::gdm::DEFAULT_FLAG_DIR);
            let service = soos_admin_cli::gdm::pam_service_name(&args.pam_file);
            let disable_file = match (&args.disable_file, service) {
                (Some(file), _) => file.clone(),
                (None, Some(service)) => {
                    soos_admin_cli::gdm::default_disable_file(flag_dir, service)
                }
                (None, None) => flag_dir.join("gdm.disable"),
            };
            let outside = disable_file.parent() != Some(flag_dir);
            if outside {
                if args.action == soos_admin_cli::GdmAction::Disable {
                    return Err(AdminCliError::GdmConfig(format!(
                        "pam_soos.so reads its disable flags only from {}; '{}' would never be \
                         read, so nothing was written (omit --disable-file)",
                        flag_dir.display(),
                        disable_file.display()
                    )));
                }
                eprintln!(
                    "[WARN] pam_soos.so reads its disable flags only from {}; '{}' is not one \
                     of them. The Status below is computed from {}.",
                    flag_dir.display(),
                    disable_file.display(),
                    flag_dir.display()
                );
            }
            let mut status = soos_admin_cli::gdm::configure_gdm_with_options(
                &args.action,
                &args.pam_file,
                &disable_file,
                soos_admin_cli::gdm::GdmOptions { force: args.force },
            )?;
            if outside {
                status.enabled =
                    status.installed && !soos_admin_cli::gdm::module_disabled(flag_dir, service);
            }
            match cli.format {
                OutputFormat::Table => {
                    println!("GDM Biometric Integration Status:");
                    println!("  PAM Service File:  {}", status.pam_file.display());
                    println!(
                        "  Installed in PAM:  {}",
                        if status.installed { "Yes" } else { "No" }
                    );
                    if let Some(stack) = &status.shared_stack {
                        // A validated include name ([A-Za-z0-9._-]): no terminal escapes.
                        println!("  Shared soos Rule:  {stack}");
                    }
                    println!("  Disable Flag File: {}", status.disable_file.display());
                    println!(
                        "  Status:            {}",
                        if status.enabled {
                            "Enabled"
                        } else {
                            "Disabled"
                        }
                    );
                }
                OutputFormat::Json => {
                    let json = serde_json::to_string_pretty(&status).map_err(|e| {
                        AdminCliError::GdmConfig(format!("Failed to serialize JSON: {e}"))
                    })?;
                    println!("{json}");
                }
            }
        }
    }

    Ok(())
}

/// `soos-admin camera ir-emitter probe|configure` (GitHub #378). Single-threaded: the device
/// test blocks the termination signals of this (only) thread.
fn run_ir_emitter(action: &IrEmitterAction, format: OutputFormat) -> Result<(), AdminCliError> {
    let camera = CameraEnvironment::default();
    let probe = SystemV4lDeviceProbe;
    let env = IrEmitterEnv {
        camera: &camera,
        probe: &probe,
        euid: nix::unistd::geteuid().as_raw(),
    };
    let open = |device: &std::path::Path| -> Result<UvcXuDevice, AdminCliError> {
        let node = check_ir_node(&env, device)?;
        let opened = UvcXuDevice::open(&node.node)
            .map_err(|e| AdminCliError::IrEmitter(format!("cannot open the camera node: {e}")))?;
        // The descriptor must be the node that was classified Infrared uvcvideo.
        ensure_same_node(node.rdev, opened.rdev())?;
        Ok(opened)
    };
    match action {
        IrEmitterAction::Probe(args) => {
            let mut device = open(&args.device)?;
            let units = args.unit.map_or(1..=PROBE_MAX_UNIT_ID, |unit| unit..=unit);
            let report = probe_ir_emitter(&env, &args.device, units, &args.config, &mut device)?;
            if args.json || format == OutputFormat::Json {
                println!("{}", report.to_json());
            } else {
                print!("{}", report.format_table());
            }
            let code = report.exit_code();
            if code != 0 {
                std::process::exit(code);
            }
        }
        IrEmitterAction::Configure(args) => {
            let mut device = open(&args.device)?;
            let request = ConfigureRequest {
                device: args.device.clone(),
                mode: match args.mode {
                    IrEmitterModeArg::Off => IrEmitterMode::Off,
                    IrEmitterModeArg::Auto => IrEmitterMode::Auto,
                },
                unit: args.unit,
                selector: args.selector,
                on: args.on.0.clone(),
                off: args.off.0.clone(),
                config_path: args.config.clone(),
                dry_run: args.dry_run,
                test_on_device: args.test_on_device,
            };
            let report = configure_ir_emitter(&env, &request, &mut device)?;
            if report.device_test.is_some() {
                println!(
                    "[OK] The control read back both payloads; the original value was restored."
                );
            }
            print!("{}", report.section);
            match report.written {
                None => println!("[OK] Dry run: nothing was written."),
                Some(WriteOutcome::Created) => {
                    println!("[OK] Created {} (mode 0644).", args.config.display())
                }
                Some(WriteOutcome::Updated) => {
                    println!("[OK] Updated {}.", args.config.display());
                }
            }
        }
    }
    Ok(())
}

/// `soos-admin network-lock status|install|uninstall` (GitHub #365).
fn run_network_lock(action: &NetworkLockAction, format: OutputFormat) -> Result<(), AdminCliError> {
    let euid = nix::unistd::geteuid().as_raw();
    match action {
        NetworkLockAction::Status { root } => {
            if root.as_os_str().is_empty() {
                return Err(AdminCliError::NetworkLock(
                    "--root must not be empty".into(),
                ));
            }
            let env = NetworkLockEnv {
                root: root.clone(),
                required_owner_uid: 0,
            };
            let probe = ProcServiceProbe { root: root.clone() };
            let report = network_lock_status(&env, &probe);
            match format {
                OutputFormat::Table => print!("{}", report.format_table()),
                OutputFormat::Json => println!("{}", report.to_json()),
            }
            let code = report.exit_code();
            if code != 0 {
                std::process::exit(code);
            }
        }
        NetworkLockAction::Install { rfkill, root } => {
            require_modifiable_root(root, euid)?;
            let report = install_network_lock(root, InstallOptions { rfkill: *rfkill }, euid == 0)?;
            print_file_action(
                report.rules,
                &root
                    .join(NETWORK_LOCK_RULES_DIR)
                    .join(NETWORK_LOCK_RULES_FILE),
                "polkitd applies it immediately",
            );
            print_file_action(
                report.rfkill_rule,
                &root
                    .join(NETWORK_LOCK_RFKILL_DIR)
                    .join(NETWORK_LOCK_RFKILL_FILE),
                "reboot so that the seat user loses access to /dev/rfkill",
            );
        }
        NetworkLockAction::Uninstall { root } => {
            require_modifiable_root(root, euid)?;
            let report = uninstall_network_lock(root)?;
            print_file_action(
                report.rules,
                &root
                    .join(NETWORK_LOCK_RULES_DIR)
                    .join(NETWORK_LOCK_RULES_FILE),
                "",
            );
            print_file_action(
                report.rfkill_rule,
                &root
                    .join(NETWORK_LOCK_RFKILL_DIR)
                    .join(NETWORK_LOCK_RFKILL_FILE),
                "",
            );
        }
    }
    Ok(())
}

/// Runs the `key` subcommand (GitHub #817): root only.
fn run_key(action: &soos_admin_cli::KeyAction, format: OutputFormat) -> Result<(), AdminCliError> {
    use soos_admin_cli::hwkey;
    hwkey::require_root(nix::unistd::geteuid().as_raw())?;
    match action {
        soos_admin_cli::KeyAction::List { dir } => {
            let rows = hwkey::list(dir)?;
            match format {
                OutputFormat::Table => print!("{}", hwkey::format_table(&rows)),
                OutputFormat::Json => println!("{}", hwkey::format_json(&rows)),
            }
        }
        soos_admin_cli::KeyAction::Revoke { key_id, dir } => {
            let row = hwkey::revoke(dir, key_id)?;
            println!(
                "[OK] Key {} ({} of {}) revoked; it can no longer unlock.",
                row.key_id, row.label, row.user
            );
        }
        soos_admin_cli::KeyAction::Purge { dir } => {
            let removed = hwkey::purge(dir)?;
            println!("[OK] {removed} revoked key(s) removed from the store.");
        }
        soos_admin_cli::KeyAction::Enroll {
            user,
            label,
            device,
            dir,
        } => run_key_enroll(user, label, device.as_deref(), dir)?,
        soos_admin_cli::KeyAction::EnrollStick {
            user,
            label,
            uuid,
            accept_copy_risk,
            dir,
        } => {
            // The warning is printed whatever happens next (GitHub #817: say it plainly).
            eprintln!("{}", hwkey::STICK_COPY_WARNING);
            let (user, label, volume) =
                hwkey::parse_stick_enroll(user, label, uuid, *accept_copy_risk)?;
            let row = hwkey::enroll_stick(
                dir,
                &soos_hwkey_adapter::StickLocator::system(),
                (&user, &label, &volume),
            )?;
            println!(
                "[OK] Plain stick {} ({} of {}) enrolled. It unlocks only together with the \
                 face ([hwkey] mode = \"key_and_face\", plain_stick = true).",
                row.key_id, row.label, row.user
            );
        }
    }
    Ok(())
}

/// Overall bound of `key enroll` once the PIN is typed (PIN token and touch).
const KEY_ENROLL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
/// Bound of opening the key (`CTAPHID_INIT`).
const KEY_OPEN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// `soos-admin key enroll` (GitHub #817): root and a terminal; checks the store and the key
/// before asking the PIN; prints only the key id, label and user.
fn run_key_enroll(
    user: &str,
    label: &str,
    device: Option<&str>,
    dir: &std::path::Path,
) -> Result<(), AdminCliError> {
    use soos_admin_cli::hwkey;
    use std::io::IsTerminal;
    let stdin = std::io::stdin();
    hwkey::require_terminal(stdin.is_terminal())?;
    let (user, label) = hwkey::parse_enroll_names(user, label)?;
    hwkey::check_enroll(dir, &user, &label)?;
    let class_dir = std::path::Path::new(soos_hwkey_adapter::hidraw::SYSFS_HIDRAW);
    let device = hwkey::choose_device(class_dir, device)?;
    // Ctrl-C at any point from here restores the terminal echo before the process ends.
    hwkey::restore_echo_on_interrupt(&stdin);
    print!("PIN of the security key ({}): ", device.node());
    let _ = std::io::Write::flush(&mut std::io::stdout());
    let pin = hwkey::read_pin_without_echo(&stdin)?;
    let after = |bound| {
        let now = std::time::Instant::now();
        now.checked_add(bound).unwrap_or(now)
    };
    let open_deadline = after(KEY_OPEN_TIMEOUT);
    // Opened by identity (review MINOR-4 of #817): a device that took the node since the scan
    // is refused.
    let mut key =
        soos_hwkey_adapter::HidAuthenticator::open_verified(class_dir, &device, open_deadline)
            .map_err(|e| {
                hwkey::KeyCommandError::Enroll(soos_hwkey_adapter::EnrollError::Authenticator(e))
            })?;
    let deadline = after(KEY_ENROLL_TIMEOUT);
    let row = hwkey::enroll_with(dir, &user, &label, &mut key, &pin, deadline, || {
        println!("Touch the security key now.");
    })?;
    println!(
        "[OK] Key {} ({} of {}) enrolled.",
        row.key_id, row.label, row.user
    );
    Ok(())
}

/// Runs the `proximity` subcommand (GitHub #682): `status` is read-only and always exits 0;
/// `pair` and `unpair` need root and exit 1 on failure.
fn run_proximity(action: &soos_admin_cli::ProximityAction, format: OutputFormat) {
    match action {
        soos_admin_cli::ProximityAction::Pair { dir } => run_proximity_pair(dir),
        soos_admin_cli::ProximityAction::Unpair { dir } => run_proximity_unpair(dir),
        soos_admin_cli::ProximityAction::Status { dir, runtime_dir } => {
            let report = soos_admin_cli::proximity::ProximityStatusReport::probe_with_runtime(
                dir,
                soos_admin_cli::proximity::read_runtime(runtime_dir),
            );
            match format {
                OutputFormat::Table => print!("{}", report.format_table()),
                OutputFormat::Json => println!("{}", report.to_json()),
            }
        }
    }
}

/// Exits 1 unless the effective user is root (`pair` and `unpair` write the root-owned store
/// and change the system's Bluetooth bonds).
fn require_root_for_proximity(action: &str) {
    if !nix::unistd::geteuid().is_root() {
        eprintln!("[ERROR] `soos-admin proximity {action}` needs root (use sudo)");
        std::process::exit(1);
    }
}

/// The BlueZ client of `pair` and `unpair`, or exit 1.
fn proximity_bluez() -> soos_bluez_pairing::ZbusPairingBluez {
    match soos_bluez_pairing::ZbusPairingBluez::new() {
        Ok(client) => client,
        Err(err) => {
            eprintln!("[ERROR] Bluetooth: {err}");
            std::process::exit(1);
        }
    }
}

/// `soos-admin proximity pair` (GitHub #682).
fn run_proximity_pair(dir: &std::path::Path) {
    require_root_for_proximity("pair");
    if !nix::unistd::isatty(std::os::fd::AsRawFd::as_raw_fd(&std::io::stdin())).unwrap_or(false) {
        eprintln!(
            "[ERROR] Pairing needs a terminal on stdin: the owner confirms the code shown on \
             both screens."
        );
        std::process::exit(1);
    }
    let bluez = proximity_bluez();
    let mut ui = TerminalPairingUi;
    match soos_admin_cli::proximity_pair::pair(&bluez, dir, &mut ui) {
        Ok(outcome) => print!("{}", outcome.summary()),
        Err(err) => {
            eprintln!("[ERROR] Pairing failed, nothing was stored: {err}");
            if let Some(advice) = err.advice() {
                eprintln!("[HINT] {advice}");
            }
            std::process::exit(1);
        }
    }
}

/// `soos-admin proximity unpair` (GitHub #682).
fn run_proximity_unpair(dir: &std::path::Path) {
    require_root_for_proximity("unpair");
    let bluez = proximity_bluez();
    match soos_admin_cli::proximity_pair::unpair(&bluez, dir) {
        Ok(outcome) => {
            print!("{}", outcome.summary());
            let code = outcome.exit_code();
            if code != 0 {
                std::process::exit(code);
            }
        }
        Err(err) => {
            eprintln!("[ERROR] Unpairing failed: {err}");
            std::process::exit(1);
        }
    }
}

/// The terminal side of `proximity pair`: steps and the code on stderr, the answer from stdin
/// within `CONFIRM_TIMEOUT`. The code is shown to the person pairing only, never logged.
struct TerminalPairingUi;

impl soos_admin_cli::proximity_pair::PairingUi for TerminalPairingUi {
    fn step(&mut self, step: soos_admin_cli::proximity_pair::PairStep) {
        eprintln!("{}", step.label());
    }

    fn confirm_code(&mut self, code: soos_bluez_pairing::ConfirmationCode) -> bool {
        use std::io::Write as _;
        eprintln!("Confirmation code: {}", code.digits());
        eprint!(
            "Check that the phone shows the same code and accept it there, then type 'yes' \
             here: "
        );
        let _ = std::io::stderr().flush();
        read_answer_within(soos_admin_cli::proximity_pair::CONFIRM_TIMEOUT)
            .is_some_and(|answer| answer.trim().eq_ignore_ascii_case("yes"))
    }
}

/// Most bytes of the owner's answer to the code (`yes` and a newline fit many times over).
const MAX_ANSWER_LEN: usize = 64;

/// One line from the terminal on stdin (at most [`MAX_ANSWER_LEN`] bytes) if it is complete
/// within `limit`. Fully bounded (review MINOR 3 of #682): every wait is a `poll` on the time
/// left, and each `read` follows a readiness report and takes only what is there, so no read
/// can outlive the deadline and the bond's own deadline always fires. A stdin that is not a
/// terminal is refused: the code comparison needs a person.
fn read_answer_within(limit: std::time::Duration) -> Option<String> {
    use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
    use std::os::fd::{AsFd as _, AsRawFd as _};
    let stdin = std::io::stdin();
    let fd = stdin.as_fd();
    if !nix::unistd::isatty(fd.as_raw_fd()).unwrap_or(false) {
        return None;
    }
    let deadline = std::time::Instant::now().checked_add(limit)?;
    let mut line = Vec::with_capacity(MAX_ANSWER_LEN);
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return None;
        }
        let millis = u16::try_from(left.as_millis()).unwrap_or(u16::MAX);
        let mut fds = [PollFd::new(fd, PollFlags::POLLIN)];
        match poll(&mut fds, PollTimeout::from(millis)) {
            Ok(0) | Err(nix::errno::Errno::EINTR) => continue,
            Ok(_) => {}
            Err(_) => return None,
        }
        let mut chunk = [0_u8; MAX_ANSWER_LEN];
        let room = MAX_ANSWER_LEN.saturating_sub(line.len());
        let n = match nix::unistd::read(fd.as_raw_fd(), chunk.get_mut(..room)?) {
            Ok(0) | Err(_) => return None,
            Ok(n) => n,
        };
        line.extend_from_slice(chunk.get(..n)?);
        if line.contains(&b'\n') {
            return String::from_utf8(line).ok();
        }
        if line.len() >= MAX_ANSWER_LEN {
            return None;
        }
    }
}

/// Runs the `lost-mode` subcommand (security review 2026-11-10, PPHY-02 / GitHub #570).
fn run_lost_mode(
    action: &soos_admin_cli::LostModeAction,
    format: OutputFormat,
) -> Result<(), AdminCliError> {
    use soos_admin_cli::LostModeAction;
    match action {
        LostModeAction::Status {
            runtime_dir,
            state_dir,
        } => {
            let dirs = latch_dirs(runtime_dir, state_dir);
            let report = soos_admin_cli::LostModeReport::probe_dirs(&dirs);
            match format {
                OutputFormat::Table => print!("{}", report.format_table()),
                OutputFormat::Json => println!("{}", report.to_json()),
            }
            let code = report.exit_code();
            if code != 0 {
                std::process::exit(code);
            }
        }
        LostModeAction::Arm {
            runtime_dir,
            state_dir,
        } => {
            require_root("arming lost mode")?;
            let dirs = latch_dirs(runtime_dir, state_dir);
            match soos_admin_cli::lost_mode::arm_persistent_at(&dirs)? {
                soos_admin_cli::lost_mode::ArmLocation::Persistent => println!(
                    "[OK] Lost mode armed: face, presence, tap, security key and remote unlock \
                     are suspended until 'sudo soos-admin lost-mode clear'; it survives a reboot."
                ),
                soos_admin_cli::lost_mode::ArmLocation::RuntimeOnly => println!(
                    "[WARN] Lost mode armed in the runtime directory only (the persistent \
                     directory is unusable): a reboot clears it. Check '{}'.",
                    dirs.state.display()
                ),
            }
            println!(
                "A running soos-daemon locks the seat sessions within about a second; the \
                 password keeps working."
            );
        }
        LostModeAction::Clear {
            runtime_dir,
            state_dir,
        } => {
            require_root("clearing lost mode")?;
            let dirs = latch_dirs(runtime_dir, state_dir);
            match soos_admin_cli::lost_mode::clear_all(&dirs)? {
                FileAction::Removed => println!("[OK] Lost mode cleared."),
                // `clear_all` only ever removes or reports absent latches; this arm is
                // defensive, never exercised today.
                FileAction::Absent | FileAction::Written => {
                    println!("[OK] Lost mode was not armed.");
                }
            }
        }
    }
    Ok(())
}

/// The two latch locations of a `lost-mode` action (GitHub #908).
fn latch_dirs(
    runtime_dir: &std::path::Path,
    state_dir: &std::path::Path,
) -> soos_admin_cli::lost_mode::LatchDirs {
    soos_admin_cli::lost_mode::LatchDirs {
        runtime: runtime_dir.to_path_buf(),
        state: state_dir.to_path_buf(),
    }
}

/// `soos-admin absence-lock on|off` (GitHub #811): one line with the mode and the outcome.
fn run_absence_lock(
    action: soos_admin_cli::args::AbsenceLockAction,
    config: &Path,
) -> Result<(), AdminCliError> {
    use soos_admin_cli::absence_lock_config::{
        write_absence_lock, AbsenceLockOutcome, AbsenceLockRequest,
    };
    use soos_admin_cli::args::AbsenceLockAction;
    let (request, mode) = match action {
        AbsenceLockAction::On { delay_s } => (AbsenceLockRequest::On { delay_s }, "on"),
        AbsenceLockAction::Off => (AbsenceLockRequest::Off, "off"),
    };
    let shown = soos_camera_v4l::diagnostics::sanitize_display_text(&config.to_string_lossy());
    match write_absence_lock(config, request)? {
        AbsenceLockOutcome::Unchanged => println!("absence lock: {mode} ({shown} unchanged)"),
        AbsenceLockOutcome::Updated => {
            println!("absence lock: {mode} ({shown} updated; restart soos-daemon to apply)")
        }
        AbsenceLockOutcome::Created => {
            println!("absence lock: {mode} ({shown} created; restart soos-daemon to apply)")
        }
    }
    Ok(())
}

/// `soos-admin sonar on|off` (GitHub #819 PR 4): one line with the mode and the outcome, and
/// with `on` the user-side steps (never run from here: the helper lives in the owner's
/// session).
fn run_sonar(
    action: soos_admin_cli::args::SonarAction,
    config: &Path,
) -> Result<(), AdminCliError> {
    use soos_admin_cli::args::SonarAction;
    use soos_admin_cli::sonar_config::{write_sonar, SonarOutcome, SonarRequest};
    let (request, mode) = match action {
        SonarAction::On { max_unconfirmed_s } => (SonarRequest::On { max_unconfirmed_s }, "on"),
        SonarAction::Off => (SonarRequest::Off, "off"),
    };
    let shown = soos_camera_v4l::diagnostics::sanitize_display_text(&config.to_string_lossy());
    match write_sonar(config, request)? {
        SonarOutcome::Unchanged => println!("sonar: {mode} ({shown} unchanged)"),
        SonarOutcome::Updated => {
            println!("sonar: {mode} ({shown} updated; restart soos-daemon to apply)")
        }
    }
    match request {
        SonarRequest::On { .. } => {
            println!("{}", soos_admin_cli::sonar_config::SONAR_USER_STEPS);
        }
        SonarRequest::Off => {
            println!("{}", soos_admin_cli::sonar_config::SONAR_USER_STOP);
        }
    }
    Ok(())
}

/// `soos-admin key-unlock <mode> [--plain-stick on|off]` (GitHub #817 PR 5; the plain stick is
/// kept as it is without `--plain-stick`): one line with the
/// settings and the outcome, the `soos-admin status` line of the result, and the drop-in line
/// `scripts/setup.sh` reads.
fn run_key_unlock(args: &soos_admin_cli::args::KeyUnlockArgs) -> Result<(), AdminCliError> {
    use soos_admin_cli::args::OnOff;
    use soos_admin_cli::key_unlock_config::{
        parse_mode, write_key_unlock, KeyUnlockOutcome, KeyUnlockRequest,
    };
    let request = KeyUnlockRequest {
        mode: parse_mode(&args.mode)?,
        plain_stick: args.plain_stick.map(|v| v == OnOff::On),
    };
    let shown = soos_camera_v4l::diagnostics::sanitize_display_text(&args.config.to_string_lossy());
    let (outcome, state) = write_key_unlock(&args.config, request)?;
    let what = match outcome {
        KeyUnlockOutcome::Unchanged => "unchanged",
        KeyUnlockOutcome::Updated => "updated; restart soos-daemon to apply",
        KeyUnlockOutcome::Created => "created; restart soos-daemon to apply",
    };
    let on = |b: bool| if b { "on" } else { "off" };
    println!(
        "key unlock: mode {}, plain stick {}, lock on removal {} ({shown} {what})",
        state.mode.as_str(),
        on(state.plain_stick),
        on(state.lock_on_removal)
    );
    println!("{}", state.drop_ins_line());
    Ok(())
}

/// `soos-admin settings apply` (GitHub #920.6): one line for the app, and exit code 1 unless saved.
fn run_settings(action: SettingsAction) -> Result<(), AdminCliError> {
    let SettingsAction::Apply { lower_protection } = action;
    let answer = settings_apply::run(lower_protection);
    // The app may be gone: the answer is then for nobody.
    let _ = writeln!(std::io::stdout(), "{}", answer.line());
    if answer.is_saved() {
        Ok(())
    } else {
        Err(AdminCliError::Settings)
    }
}

/// `soos-admin face|presence enable|disable` (GitHub #758): the fixed flag of `/etc/soos`.
fn run_feature_switch(switch: FeatureSwitch, action: SwitchAction) -> Result<(), AdminCliError> {
    if !nix::unistd::geteuid().is_root() {
        return Err(AdminCliError::FeatureSwitch(format!(
            "changing {} needs root (use sudo)",
            switch.flag_path().display()
        )));
    }
    let etc_dir = std::path::Path::new(soos_admin_cli::feature_switch::SOOS_ETC_DIR);
    let path = switch.flag_path();
    match action {
        SwitchAction::Disable => {
            disable_feature(etc_dir, switch)?;
            println!(
                "[OK] {} turned off ({} present).",
                switch.label(),
                path.display()
            );
        }
        SwitchAction::Enable => {
            match enable_feature(etc_dir, switch)? {
                FileAction::Removed => println!("[OK] Removed {}.", path.display()),
                FileAction::Absent | FileAction::Written => {
                    println!("[OK] {} was not present.", path.display());
                }
            }
            println!("[OK] {} turned on.", switch.label());
        }
    }
    Ok(())
}

/// Refuses with a clear message instead of a bare `EACCES` when the action needs root
/// (mirrors `network_lock::may_modify_root`'s usability guard).
fn require_root(action: &str) -> Result<(), AdminCliError> {
    if nix::unistd::geteuid().as_raw() == 0 {
        Ok(())
    } else {
        Err(AdminCliError::LostMode(format!(
            "{action} needs root (use sudo)"
        )))
    }
}

fn require_modifiable_root(root: &std::path::Path, euid: u32) -> Result<(), AdminCliError> {
    if may_modify_root(root, euid) {
        Ok(())
    } else {
        Err(AdminCliError::NetworkLock(
            "changing / needs root (use sudo), or pass --root <staging directory>".into(),
        ))
    }
}

fn print_file_action(action: FileAction, path: &std::path::Path, written_note: &str) {
    match action {
        FileAction::Written if written_note.is_empty() => {
            println!("[OK] Wrote {} (mode 0644).", path.display());
        }
        FileAction::Written => {
            println!("[OK] Wrote {} (mode 0644); {written_note}.", path.display());
        }
        FileAction::Removed => println!("[OK] Removed {}.", path.display()),
        FileAction::Absent => println!("[OK] {} is not installed.", path.display()),
    }
}

fn main() {
    if let Err(err) = run() {
        eprintln!("[ERROR] {err}");
        std::process::exit(1);
    }
}
