//! `soos-enroll` — Root enrollment and diagnostic tool CLI entry point.

#![forbid(unsafe_code)]
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "CLI administrative tool requires stdout/stderr communication with the administrator"
)]

use std::io::{self, Write};

use clap::Parser;

use soos_enrollment_cli::args::{
    resolve_target_uid, Cli, Commands, KeysSubcommand, OutputFormat, PresenceSubcommand,
};
use soos_enrollment_cli::error::EnrollmentCliError;
use soos_enrollment_cli::service::{
    format_account_warnings, format_colour_camera_notes, MOCK_EMBEDDING_MODEL_ID,
};
use soos_enrollment_cli::{
    build_evidence_for_migration, build_full_service_with_notes, build_key_paths,
    build_rekey_paths, build_store_only, build_templates_for_migration, check_privileges,
    format_attention_calibration_json, format_attention_window_toml,
    format_distance_calibration_json, format_enrolled_json, format_enrolled_table_row,
    format_key_seal_json, format_migration_json, format_rekey_json, format_suggested_ratio,
    lock_process_memory_best_effort, run_keys_seal, run_keys_unseal, run_migration_with_reasons,
    run_rekey_paths, AttentionWindowCalibration, DistanceCalibration, EnrollmentService,
    KeySealSummary, MigrationSummary, RekeySummary, StorePathConfig, DELETE_SUCCESS_MESSAGE,
    EMBEDDING_MODEL_VERSION, KEYS_DAEMON_RUNNING_HINT, KEYS_EXIT_KEY_IN_USE,
    MEMORY_LOCK_REFUSED_WARNING, MODEL_ID_EMBEDDING, REKEY_BACKUP_REMINDER,
    REKEY_DAEMON_RUNNING_HINT, REKEY_EXIT_KEY_IN_USE, SEAL_TPM_CLEAR_WARNING,
};
use soos_protocol::Verdict;

fn prompt_stdin(prompt: &str) -> bool {
    print!("{prompt}");
    let _ = io::stdout().flush();
    let mut input = String::new();
    if io::stdin().read_line(&mut input).is_ok() {
        let trimmed = input.trim().to_lowercase();
        trimmed == "y" || trimmed == "yes"
    } else {
        false
    }
}

/// Prints the human-readable `migrate` summary: counts, UIDs, paths and reasons only.
fn print_migration_summary(summary: &MigrationSummary) {
    let migrated_label = if summary.dry_run {
        "Would migrate:  "
    } else {
        "Migrated:       "
    };
    if summary.dry_run {
        println!("[DRY RUN] No file is written.");
    }
    for (name, store) in [
        ("Biometric templates", &summary.templates),
        ("Evidence snapshots", &summary.evidence),
    ] {
        println!("{name}:");
        if let Some(reason) = &store.skipped {
            println!("  Skipped:        {reason}");
            continue;
        }
        println!("  {migrated_label}{}", store.migrated);
        println!("  Already current: {}", store.already_current);
        println!("  Failed:         {}", store.failed);
        for failure in &store.failures {
            println!("  [FAILED] {}: {}", failure.item, failure.error);
        }
    }
    print_reenrollment_notice(&summary.reenrollment_required);
}

/// Prints the human-readable `keys seal` / `keys unseal` summary: states only (GitHub #501).
fn print_key_seal_summary(summary: &KeySealSummary, sealing: bool) {
    println!("master.key:   {}", summary.master_key);
    println!("evidence.key: {}", summary.evidence_key);
    if sealing {
        println!("[WARNING] {SEAL_TPM_CLEAR_WARNING}");
    }
}

/// Prints the human-readable `rekey` summary: paths, counts and reasons only, never key material.
fn print_rekey_summary(summary: &RekeySummary) {
    for (name, store) in [
        ("Biometric templates (master.key)", &summary.templates),
        ("Evidence snapshots (evidence.key)", &summary.evidence),
    ] {
        println!("{name}:");
        println!("  Key file:        {}", store.key_file);
        println!("  Directory:       {}", store.directory);
        if let Some(reason) = &store.skipped {
            println!("  Skipped:         {reason}");
            continue;
        }
        if let Some(error) = &store.failed {
            println!("  [FAILED] {error}");
            continue;
        }
        if store.resumed {
            println!("  Resumed an interrupted rotation.");
        }
        println!("  Rewritten:       {}", store.rewritten);
        println!("  Already current: {}", store.already_current);
        if !store.old_key_overwritten {
            println!(
                "  [WARN] The old key file could not be overwritten in place (it is unlinked)."
            );
        }
    }
    println!("{REKEY_BACKUP_REMINDER}");
}

/// Prints one line per UID whose template belongs to another embedding model than the
/// loaded one (GitHub #278): `migrate` never converts embeddings, the user must re-enroll.
fn print_reenrollment_notice(uids: &[u32]) {
    for uid in uids {
        println!(
            "[WARN] UID {uid}: template not enrolled with the loaded embedding model \
             '{MODEL_ID_EMBEDDING}'; face authentication falls back to the password until \
             re-enrollment (sudo soos-enroll enroll -i {uid})."
        );
    }
}

/// Prints the human-readable `presence calibrate-distance` report (GitHub #766): the
/// suggestion and frame counts only, never a measured face size.
fn print_distance_calibration(calibration: &DistanceCalibration) {
    println!(
        "[OK] {} of {} frames showed exactly one face at your seat.",
        calibration.usable_frames, calibration.evaluated_frames
    );
    println!("Suggested setting for /etc/soos/daemon.toml:");
    println!("  [presence]");
    println!("  min_face_ratio = {}", format_suggested_ratio(calibration));
    if calibration.default_rejects_seat {
        println!(
            "[WARN] The shipped default (0.10) would refuse you at this seat: presence \
             auto-unlock would not unlock until you lean in."
        );
    }
    println!(
        "Nothing was written. Edit /etc/soos/daemon.toml as root, then restart soos-daemon \
         (a larger value requires you to sit closer)."
    );
}

/// Prints the human-readable `presence calibrate-attention` report (GitHub #686): the frame
/// counts and the suggested window only, never a per-frame pose. The owner reads the window on
/// purpose (their own calibration); the daemon never logs a pose.
fn print_attention_calibration(calibration: &AttentionWindowCalibration) {
    println!(
        "[OK] {} of {} frames gave a head pose while you looked at the screen.",
        calibration.usable_frames(),
        calibration.evaluated_frames
    );
    println!("Suggested setting for /etc/soos/daemon.toml (enables the attention gate):");
    for line in format_attention_window_toml(calibration) {
        println!("  {line}");
    }
    println!(
        "Nothing was written. Edit /etc/soos/daemon.toml as root (merge these keys into an \
         existing [presence] table), then restart soos-daemon."
    );
}

/// Builds the camera service, printing on stderr the notes of the very `daemon.toml` read the
/// build applies (GitHub #289, #291), before the camera is opened: an unusable file or an
/// ignored key, named but never quoted.
fn build_camera_service(cli: &Cli) -> Result<EnrollmentService, EnrollmentCliError> {
    build_full_service_with_notes(
        cli,
        std::path::Path::new(soos_camera_v4l::daemon_config::DEFAULT_DAEMON_CONFIG_PATH),
        &mut |notes| {
            for note in notes {
                eprintln!("[WARN] {note}");
            }
        },
    )
}

fn run() -> Result<(), EnrollmentCliError> {
    // Parse first so that `--help`, `--version` and usage errors work for any user; every
    // subcommand still requires root (GitHub #237).
    let cli = Cli::parse();
    check_privileges(true)?;
    // Keep the master key, templates and frames out of swap (GitHub #572); best effort.
    if !lock_process_memory_best_effort() {
        eprintln!("{MEMORY_LOCK_REFUSED_WARNING}");
    }

    match &cli.command {
        Commands::Enroll(args) => {
            // Show the resolved target before any frame is captured (GitHub #184).
            let target_uid = resolve_target_uid(args.uid, args.username.as_deref())?;
            println!("Enrollment target UID: {target_uid}");
            if args.model_id != MODEL_ID_EMBEDDING || args.model_version != EMBEDDING_MODEL_VERSION
            {
                eprintln!(
                    "[WARN] Recording model '{}' version '{}' instead of the loaded embedding \
                     model '{MODEL_ID_EMBEDDING}' version '{EMBEDDING_MODEL_VERSION}': \
                     soos-daemon refuses templates bound to a different model.",
                    args.model_id, args.model_version
                );
            }
            if cli.mock {
                eprintln!(
                    "[WARN] --mock: the capture and the embedding are simulated. The template \
                     is recorded under model '{MOCK_EMBEDDING_MODEL_ID}', which soos-daemon \
                     refuses, and never replaces a real template."
                );
            }
            let service = build_camera_service(&cli)?;
            let outcome = service.enroll(args, |summary| {
                println!("\n=== Biometric Enrollment Summary ===");
                println!("Target UID:           {}", summary.uid);
                println!("Frames evaluated:     {}", summary.frames_evaluated);
                println!("Valid face frames:    {}", summary.valid_candidates);
                println!("PAD-rejected frames:  {}", summary.pad_rejections);
                println!("Selected score:       {:.2}", summary.best_score);
                println!("Embedding dimension:  {}", summary.embedding_dim);
                println!("Model ID:             {}", summary.model_id);
                println!("Model Version:        {}", summary.model_version);
                // GitHub #525: the thresholds soos-daemon applies, and where they come from.
                let (matching, liveness) = (summary.match_threshold, summary.pad_threshold);
                println!("Match threshold:      {matching:.4}");
                println!("PAD threshold:        {liveness:.4}");
                println!("Threshold source:     {}", summary.threshold_source);
                if summary.already_enrolled {
                    println!(
                        "[WARN] UID {} is already enrolled: saving REPLACES the existing template.",
                        summary.uid
                    );
                }
                println!("====================================\n");

                prompt_stdin("Save and encrypt this biometric template? [y/N]: ")
            })?;

            if outcome.replaced_existing {
                println!(
                    "[WARN] The previous template of UID {} was replaced.",
                    outcome.uid
                );
            }
            println!(
                "[OK] User {} enrolled successfully ({} frames evaluated, quality score: {:.2}).",
                outcome.uid, outcome.frames_evaluated, outcome.best_score
            );
        }

        Commands::Verify(args) => {
            let service = build_camera_service(&cli)?;
            let report = service.verify(args)?;

            println!("\n====================================================");
            println!("            SOOS BIOMETRIC VERIFICATION REPORT      ");
            println!("====================================================");
            println!("Target UID:          {}", report.uid);
            println!("Verdict:             {:?}", report.verdict);
            println!(
                "Match Score:         {:.4} (threshold: {:.4})",
                report.match_score, report.match_threshold
            );
            println!("Face Count:          {}", report.face_count);
            println!("PAD Anti-Spoof:      {}", report.pad_status());
            println!("Threshold source:    {}", report.threshold_source);
            println!("----------------------------------------------------");
            println!("Latency Breakdown:");
            println!("  Camera Capture:    {:.2} ms", report.latency.capture_ms);
            println!("  Vision Pipeline:   {:.2} ms", report.latency.pipeline_ms);
            println!("  Cosine Match:      {:.2} ms", report.latency.matching_ms);
            println!("  Total Roundtrip:   {:.2} ms", report.latency.total_ms);
            println!("====================================================\n");

            if report.verdict != Verdict::Allow {
                std::process::exit(1);
            }
        }

        Commands::Delete(args) => {
            let service = build_store_only(&cli)?;
            service.delete(args, |uid| {
                let prompt =
                    format!("Are you sure you want to delete the template for UID {uid}? [y/N]: ");
                prompt_stdin(&prompt)
            })?;

            println!("{DELETE_SUCCESS_MESSAGE}");
        }

        Commands::List(args) => {
            let service = build_store_only(&cli)?;
            let summaries = service.list(args)?;
            // GitHub #499: templates whose account no longer owns the UID (or that record no
            // account) are flagged on standard error; the JSON document stays unchanged.
            for line in format_account_warnings(&service.list_account_bindings()?) {
                eprintln!("{line}");
            }
            for line in format_colour_camera_notes(&service.list_without_colour_camera()?) {
                eprintln!("{line}");
            }

            match args.format {
                OutputFormat::Table => {
                    if summaries.is_empty() {
                        println!("No biometric templates currently enrolled.");
                    } else {
                        println!(
                            "{:<8} {:<16} {:<16} {:<10} {:<12} {:<6}",
                            "UID", "USERNAME", "MODEL", "VERSION", "TIMESTAMP", "DIM"
                        );
                        println!("{:-<72}", "");
                        for s in &summaries {
                            println!("{}", format_enrolled_table_row(s));
                        }
                    }
                }
                OutputFormat::Json => {
                    println!("{}", format_enrolled_json(&summaries));
                }
            }
            // Re-enrollment notice on stderr, so the JSON on stdout stays machine-readable
            // (GitHub #278).
            for s in &summaries {
                if !soos_inference_ort::template_matches_model(
                    MODEL_ID_EMBEDDING,
                    Some(soos_inference_ort::EMBEDDING_DIMENSION),
                    &s.model_id,
                    s.embedding_dim,
                ) {
                    eprintln!(
                        "[WARN] UID {}: template model '{}' ({}-D) is not the loaded embedding \
                         model '{MODEL_ID_EMBEDDING}'; re-enroll with: sudo soos-enroll enroll -i {}",
                        s.uid,
                        soos_camera_v4l::diagnostics::sanitize_display_text(&s.model_id),
                        s.embedding_dim,
                        s.uid
                    );
                }
            }
        }

        Commands::Import(cmd) => {
            let service = build_store_only(&cli)?;
            let outcome = service.import_with_overwrite(&cmd.args, cmd.yes)?;
            if outcome.replaced_existing {
                println!(
                    "[WARN] The previous template of UID {} was replaced.",
                    outcome.uid
                );
            }
            println!(
                "[OK] Biometric template for UID {} imported successfully (embedding dim: {}).",
                outcome.uid, outcome.embedding_dim
            );
        }

        Commands::Presence(cmd) => {
            if let PresenceSubcommand::CalibrateDistance(args) = &cmd.command {
                // GitHub #766: camera and detector only; no template is read or written.
                let service = build_camera_service(&cli)?;
                let calibration = service.calibrate_distance(args)?;
                match args.format {
                    OutputFormat::Table => print_distance_calibration(&calibration),
                    OutputFormat::Json => {
                        println!("{}", format_distance_calibration_json(&calibration));
                    }
                }
                return Ok(());
            }
            if let PresenceSubcommand::CalibrateAttention(args) = &cmd.command {
                // GitHub #686: camera and detector only; no template is read or written.
                let service = build_camera_service(&cli)?;
                let calibration = service.calibrate_attention(args)?;
                match args.format {
                    OutputFormat::Table => print_attention_calibration(&calibration),
                    OutputFormat::Json => {
                        println!("{}", format_attention_calibration_json(&calibration));
                    }
                }
                return Ok(());
            }
            let service = build_store_only(&cli)?;
            match &cmd.command {
                PresenceSubcommand::On(target) => {
                    let uid = service.set_presence(target, true)?;
                    println!(
                        "[OK] UID {uid} opted in to presence auto-unlock: while its session is \
                         locked, soos-daemon unlocks it when the face is verified, without a \
                         keypress. Presence does not run the lock screen's own PAM stack, so a \
                         second factor (security key, one-time code) is not asked for."
                    );
                }
                PresenceSubcommand::Off(target) => {
                    let uid = service.set_presence(target, false)?;
                    println!("[OK] UID {uid} opted out of presence auto-unlock.");
                }
                PresenceSubcommand::Status(target) => {
                    let (uid, enabled) = service.presence_status(target)?;
                    println!(
                        "Presence auto-unlock for UID {uid}: {}",
                        if enabled { "on" } else { "off" }
                    );
                }
                // Handled above, before the store is opened.
                PresenceSubcommand::CalibrateDistance(_)
                | PresenceSubcommand::CalibrateAttention(_) => {}
            }
        }

        Commands::Migrate(args) => {
            // Never creates the master key, the evidence key or a store directory (GitHub #287).
            check_privileges(true)?;
            let config = StorePathConfig::system();
            let templates = build_templates_for_migration(&cli, &config)?;
            let evidence = build_evidence_for_migration(args, &config)?;
            let summary = run_migration_with_reasons(
                args,
                templates.as_ref().map_err(|r| *r),
                evidence.as_ref(),
                true,
            )?;

            match args.format {
                OutputFormat::Table => print_migration_summary(&summary),
                OutputFormat::Json => println!("{}", format_migration_json(&summary)),
            }
            if summary.has_failures() {
                std::process::exit(1);
            }
        }

        Commands::Rekey(args) => {
            let paths = build_rekey_paths(&cli, args, &StorePathConfig::system())?;
            let sealer = soos_biometric_store::SystemdCreds::system();
            let summary = match run_rekey_paths(&paths, &args.allow_empty, &sealer, true) {
                Ok(summary) => summary,
                Err(EnrollmentCliError::BiometricStore(
                    soos_biometric_store::BiometricStoreError::KeyInUse,
                )) => {
                    eprintln!("[ERROR] {REKEY_DAEMON_RUNNING_HINT}");
                    std::process::exit(REKEY_EXIT_KEY_IN_USE);
                }
                Err(e) => return Err(e),
            };
            match args.format {
                OutputFormat::Table => print_rekey_summary(&summary),
                OutputFormat::Json => println!("{}", format_rekey_json(&summary)),
            }
            if summary.has_failures() {
                std::process::exit(1);
            }
        }

        Commands::Keys(keys) => {
            // GitHub #501: opt-in sealing; the system systemd-creds, never a PATH lookup.
            let sealer = soos_biometric_store::SystemdCreds::system();
            let config = StorePathConfig::system();
            let (result, format, sealing) = match &keys.command {
                KeysSubcommand::Seal(args) => {
                    let paths = build_key_paths(&cli, args.evidence_key_file.as_ref(), &config)?;
                    (
                        run_keys_seal(&paths.key_path, &paths.evidence_key_path, &sealer, true),
                        args.format,
                        true,
                    )
                }
                KeysSubcommand::Unseal(args) => {
                    let paths = build_key_paths(&cli, args.evidence_key_file.as_ref(), &config)?;
                    (
                        run_keys_unseal(&paths.key_path, &paths.evidence_key_path, &sealer, true),
                        args.format,
                        false,
                    )
                }
            };
            let summary = match result {
                Ok(summary) => summary,
                Err(EnrollmentCliError::BiometricStore(
                    soos_biometric_store::BiometricStoreError::KeyInUse,
                )) => {
                    eprintln!("[ERROR] {KEYS_DAEMON_RUNNING_HINT}");
                    std::process::exit(KEYS_EXIT_KEY_IN_USE);
                }
                Err(e) => return Err(e),
            };
            match format {
                OutputFormat::Table => print_key_seal_summary(&summary, sealing),
                OutputFormat::Json => println!("{}", format_key_seal_json(&summary)),
            }
        }

        Commands::DebugVision(args) => {
            let service = build_camera_service(&cli)?;
            let path = service.debug_vision(args)?;
            println!("\n[OK] Visual debugging report generated successfully (mode 0600).");
            if args.embed_frame {
                println!(
                    "[WARNING] The report embeds a raw camera frame (biometric data); delete it after use."
                );
            } else {
                println!(
                    "The report contains detection geometry only; pass --embed-frame to include the camera frame."
                );
            }
            println!("Open the following file in your web browser to visualize the detection:");
            println!("  file://{}\n", path.display());
        }
    }

    Ok(())
}

fn main() {
    if let Err(err) = run() {
        eprintln!("[ERROR] {err}");
        std::process::exit(1);
    }
}
