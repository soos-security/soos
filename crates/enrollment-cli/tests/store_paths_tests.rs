//! `soos-enroll` works on the stores of `daemon.toml`, and `rekey` never replaces the key of a
//! store it does not see (GitHub #949; rows ESP7-ESP13).
//!
//! Every test uses a temporary directory, never `/etc/soos` or `/var/lib/soos`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::fs;
use std::path::{Path, PathBuf};

use clap::Parser;
use soos_biometric_store::{
    sealed_key_path, staged_key_path, BiometricStore, BiometricStoreError, BiometricTemplate,
    CredentialSealer, MasterKey, SystemdCreds, DEFAULT_BIOMETRICS_DIR,
};
use soos_enrollment_cli::service::build_full_service_with_notes;
use soos_enrollment_cli::{
    build_evidence_for_migration, build_key_paths, build_rekey_paths,
    build_templates_for_migration, format_rekey_json, open_store_for_write, run_keys_seal,
    run_keys_unseal, run_rekey_paths, Cli, Commands, EnrollmentCliError, MigrateArgs, RekeyArgs,
    RekeyPaths, RekeyStore, RekeySummary, StorePathConfig, DEFAULT_KEY_PATH,
};
use soos_evidence_store::{EvidenceConfig, EvidenceStore};
use tempfile::TempDir;
use zeroize::Zeroizing;

struct Host {
    root: TempDir,
}

impl Host {
    fn new() -> Self {
        Self {
            root: TempDir::new().unwrap(),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn write_config(&self, text: &str) -> StorePathConfig {
        fs::write(self.path("daemon.toml"), text).unwrap();
        StorePathConfig::read(&self.path("daemon.toml"))
    }

    /// Every store relocated.
    fn relocated(&self) -> StorePathConfig {
        self.write_config(&self.relocated_text())
    }

    fn relocated_text(&self) -> String {
        format!(
            "[pipeline]\ncamera_device = \"/dev/null\"\nbiometrics_dir = {:?}\n\
             master_key_path = {:?}\n[pipeline.evidence]\nbase_dir = {:?}\nkey_path = {:?}\n",
            self.path("templates"),
            self.path("m.key"),
            self.path("snapshots"),
            self.path("e.key"),
        )
    }

    fn rekey_paths(&self) -> RekeyPaths {
        RekeyPaths {
            key_path: self.path("m.key"),
            biometrics_dir: self.path("templates"),
            evidence_dir: self.path("snapshots"),
            evidence_key_path: self.path("e.key"),
        }
    }
}

fn enroll(key: &Path, dir: &Path, uid: u32) {
    let template = BiometricTemplate::new(
        uid,
        "arcface_w600k_mbf".to_string(),
        "2.0.0".to_string(),
        1_700_000_000,
        Zeroizing::new(vec![0.25; 512]),
    )
    .unwrap();
    BiometricStore::new(dir, MasterKey::load_or_create(key).unwrap())
        .unwrap()
        .enroll(&template)
        .unwrap();
}

fn store_snapshot(key: &Path, dir: &Path) {
    let key_bytes = soos_evidence_store::MasterKey::load_or_create(key).unwrap();
    EvidenceStore::new(
        EvidenceConfig::enabled_with_dir(dir.to_path_buf(), key.to_path_buf()),
        key_bytes,
    )
    .store_snapshot(
        1000,
        "PasswordFailed",
        b"frame",
        Some("2026-12-01"),
        Some(1_796_083_200),
    )
    .unwrap();
}

fn cli(args: &[&str]) -> Cli {
    Cli::try_parse_from([&["soos-enroll"], args].concat()).unwrap()
}

fn rekey_args(cli: &Cli) -> &RekeyArgs {
    match &cli.command {
        Commands::Rekey(args) => args,
        other => panic!("unexpected {other:?}"),
    }
}

fn rekey(
    config: &StorePathConfig,
    args: &[&str],
) -> Result<(RekeyPaths, RekeySummary), EnrollmentCliError> {
    let cli = cli(&[&["rekey"], args].concat());
    let args = rekey_args(&cli);
    let paths = build_rekey_paths(&cli, args, config)?;
    let summary = run_rekey_paths(&paths, &args.allow_empty, &SystemdCreds::system(), false)?;
    Ok((paths, summary))
}

/// ESP7: without a path flag, `rekey` rotates the stores that `daemon.toml` names.
#[test]
fn test_esp7_rekey_rotates_the_stores_of_the_daemon_config() {
    let host = Host::new();
    let config = host.relocated();
    let (key, dir) = (host.path("m.key"), host.path("templates"));
    enroll(&key, &dir, 1);
    store_snapshot(&host.path("e.key"), &host.path("snapshots"));
    let old_key = MasterKey::load_existing(&key).unwrap();
    let old_evidence_key = fs::read(host.path("e.key")).unwrap();

    let (paths, summary) = rekey(&config, &[]).unwrap();
    assert_eq!(paths, host.rekey_paths());
    assert!(!summary.has_failures(), "{summary:?}");
    assert_eq!(summary.templates.rewritten, 1);
    assert_eq!(summary.evidence.rewritten, 1);

    let new_key = MasterKey::load_existing(&key).unwrap();
    assert_ne!(new_key, old_key);
    assert!(BiometricStore::new(&dir, new_key)
        .unwrap()
        .get(1)
        .unwrap()
        .is_some());
    assert_ne!(fs::read(host.path("e.key")).unwrap(), old_evidence_key);
    // A second run decrypts every file again: they are under the committed keys.
    let (_, again) = rekey(&config, &[]).unwrap();
    assert_eq!(
        (again.templates.rewritten, again.evidence.rewritten),
        (1, 1)
    );

    // ESP12: both outputs name the key file and the directory of each store.
    let json: serde_json::Value = serde_json::from_str(&format_rekey_json(&summary)).unwrap();
    for (store, key, dir) in [
        ("templates", "m.key", "templates"),
        ("evidence", "e.key", "snapshots"),
    ] {
        for (field, name) in [("key_file", key), ("directory", dir)] {
            assert_eq!(
                json.pointer(&format!("/{store}/{field}")).unwrap(),
                host.path(name).to_str().unwrap()
            );
        }
    }
    let main = include_str!("../src/main.rs");
    let table = main
        .split("fn print_rekey_summary(")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .unwrap();
    assert!(table.contains("store.key_file") && table.contains("store.directory"));
}

/// ESP8: a flag wins over `daemon.toml`, which wins over the built-in default.
#[test]
fn test_esp8_flags_win_then_the_config_then_the_defaults() {
    let host = Host::new();
    let config = host.relocated();
    let flags = cli(&[
        "rekey",
        "--biometrics-dir",
        "/opt/t",
        "--key-file",
        "/opt/m.key",
        "--evidence-dir",
        "/opt/e",
        "--evidence-key-file",
        "/opt/e.key",
    ]);
    let from_flags = RekeyPaths {
        key_path: PathBuf::from("/opt/m.key"),
        biometrics_dir: PathBuf::from("/opt/t"),
        evidence_dir: PathBuf::from("/opt/e"),
        evidence_key_path: PathBuf::from("/opt/e.key"),
    };
    assert_eq!(
        build_rekey_paths(&flags, rekey_args(&flags), &config).unwrap(),
        from_flags
    );
    let one = cli(&["rekey", "--evidence-dir", "/opt/e"]);
    assert_eq!(
        build_rekey_paths(&one, rekey_args(&one), &config).unwrap(),
        RekeyPaths {
            evidence_dir: PathBuf::from("/opt/e"),
            ..host.rekey_paths()
        }
    );

    let defaults = RekeyPaths {
        key_path: PathBuf::from(DEFAULT_KEY_PATH),
        biometrics_dir: PathBuf::from(DEFAULT_BIOMETRICS_DIR),
        evidence_dir: PathBuf::from(soos_evidence_store::DEFAULT_EVIDENCE_DIR),
        evidence_key_path: PathBuf::from(soos_evidence_store::DEFAULT_KEY_PATH),
    };
    let bare = cli(&["rekey"]);
    for config in [
        StorePathConfig::read(&host.path("absent.toml")),
        host.write_config("[pipeline]\nwarmup_frames = 3\n"),
    ] {
        assert_eq!(
            build_rekey_paths(&bare, rekey_args(&bare), &config).unwrap(),
            defaults
        );
    }
    // The built-in defaults are those of soos-daemon.
    let daemon = include_str!("../../daemon/src/config.rs");
    assert!(daemon.contains(&format!(
        "master_key_path: PathBuf::from(\"{DEFAULT_KEY_PATH}\")"
    )));
    assert!(daemon
        .contains("biometrics_dir: PathBuf::from(soos_biometric_store::DEFAULT_BIOMETRICS_DIR)"));
    assert!(daemon.contains("evidence: soos_evidence_store::EvidenceConfig::default()"));
    let evidence = EvidenceConfig::default();
    assert_eq!(evidence.base_dir, defaults.evidence_dir);
    assert_eq!(evidence.key_path, defaults.evidence_key_path);
}

/// ESP9: a configuration that soos-daemon would refuse is an error, never the default paths,
/// unless flags give every path the command uses.
#[test]
fn test_esp9_an_unusable_config_is_never_replaced_by_the_defaults() {
    let host = Host::new();
    let directory = StorePathConfig::read(host.root.path());
    let unusable = [
        directory,
        host.write_config("[pipeline\n"),
        host.write_config("[pipeline]\nbiometrics_dir = 3\n"),
        host.write_config("pipeline = 1\n"),
    ];
    for config in &unusable {
        let bare = cli(&["rekey"]);
        match build_rekey_paths(&bare, rekey_args(&bare), config) {
            Err(EnrollmentCliError::InvalidDaemonStorePaths(message)) => {
                assert!(message.contains(host.root.path().to_str().unwrap()));
            }
            other => panic!("expected InvalidDaemonStorePaths, got {other:?}"),
        }
        assert!(build_key_paths(&bare, None, config).is_err());

        let partial = cli(&["--key-file", "/opt/m.key", "list"]);
        assert!(config.template_store(&partial).is_err());
        let full = cli(&[
            "--key-file",
            "/opt/m.key",
            "--biometrics-dir",
            "/opt/t",
            "list",
        ]);
        assert_eq!(
            config.template_store(&full).unwrap(),
            (PathBuf::from("/opt/m.key"), PathBuf::from("/opt/t"))
        );
    }

    // Paths the CLI does not accept are refused, never replaced.
    for path in ["relative/t", "/srv/t", "/var/lib/../t", ""] {
        let config = host.write_config(&format!("[pipeline]\nbiometrics_dir = {path:?}\n"));
        assert!(
            matches!(
                config.template_store(&cli(&["list"])),
                Err(EnrollmentCliError::InvalidPath(_))
            ),
            "{path:?}"
        );
    }
}

/// ESP10: the other subcommands open the store of `daemon.toml`.
#[test]
fn test_esp10_the_other_subcommands_use_the_stores_of_the_daemon_config() {
    let host = Host::new();
    let config = host.relocated();
    enroll(&host.path("m.key"), &host.path("templates"), 7);

    for command in [
        &["list"] as &[&str],
        &["import", "--uid", "7", "--file", "-"],
        &["delete", "--uid", "7", "--yes"],
        &["presence", "on", "--uid", "7"],
        &["presence", "off", "--uid", "7"],
    ] {
        let (key, dir) = config.template_store(&cli(command)).unwrap();
        let store = open_store_for_write(&key, &dir).unwrap();
        assert!(store.get(7).unwrap().is_some(), "{command:?}");
    }
    let keys = build_key_paths(&cli(&["list"]), None, &config).unwrap();
    assert_eq!(keys.key_path, host.path("m.key"));
    assert_eq!(keys.evidence_key_path, host.path("e.key"));

    // The camera commands: the real builder, with mock camera and inference.
    let fresh = Host::new();
    fresh.relocated();
    let service = build_full_service_with_notes(
        &cli(&["--mock", "enroll", "--uid", "7"]),
        &fresh.path("daemon.toml"),
        &mut |_| {},
    );
    assert!(service.is_ok(), "{:?}", service.err());
    assert!(fresh.path("m.key").exists() && fresh.path("templates").exists());

    // Every builder of the binary reads the system daemon.toml.
    let service = include_str!("../src/service.rs");
    let store_only = service
        .split("pub fn build_store_only(")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .unwrap();
    assert!(store_only.contains("StorePathConfig::system().template_store(cli)"));
    let main = include_str!("../src/main.rs");
    assert_eq!(
        main.matches("StorePathConfig::system()").count(),
        3,
        "migrate, rekey and keys"
    );
}

/// ESP11: both stores are checked before anything changes; the refusal names the key file, the
/// directory and the flag, and a confirmation counts for the store it names only.
#[test]
fn test_esp11_rekey_refuses_an_empty_store_and_changes_nothing() {
    let host = Host::new();
    let config = host.relocated();
    let (key, evidence_key) = (host.path("m.key"), host.path("e.key"));
    enroll(&key, &host.path("templates"), 1);
    soos_evidence_store::MasterKey::load_or_create(&evidence_key).unwrap();
    let before = || (fs::read(&key).unwrap(), fs::read(&evidence_key).unwrap());
    let keys = before();

    let refused = |args: &[&str], names: &[&str]| {
        let message = match rekey(&config, args) {
            Err(EnrollmentCliError::RekeyEmptyStore(message)) => message,
            other => panic!("expected RekeyEmptyStore, got {other:?}"),
        };
        for name in names {
            assert!(message.contains(name), "{name} in {message}");
        }
        assert_eq!(before(), keys, "no key changes, of either store");
        assert!(!staged_key_path(&key).exists() && !staged_key_path(&evidence_key).exists());
        message
    };
    let snapshots = host.path("snapshots");
    let evidence_names = [
        evidence_key.to_str().unwrap(),
        snapshots.to_str().unwrap(),
        "--allow-empty evidence",
    ];
    let message = refused(&[], &evidence_names);
    assert!(!message.contains("--allow-empty templates"), "{message}");
    fs::create_dir(&snapshots).unwrap();
    refused(&[], &evidence_names);
    refused(&["--allow-empty", "templates"], &evidence_names);

    // The template store empty too: one run names both, and evidence alone is not enough.
    fs::remove_file(host.path("templates").join("1.cbor.enc")).unwrap();
    refused(&[], &["--allow-empty templates", "--allow-empty evidence"]);
    refused(
        &["--allow-empty", "evidence"],
        &[key.to_str().unwrap(), "--allow-empty templates"],
    );

    let (_, summary) = rekey(
        &config,
        &["--allow-empty", "templates", "--allow-empty", "evidence"],
    )
    .unwrap();
    assert!(!summary.has_failures(), "{summary:?}");
    let rotated = before();
    assert!(rotated.0 != keys.0 && rotated.1 != keys.1);
    assert!(Cli::try_parse_from(["soos-enroll", "rekey", "--allow-empty"]).is_err());
}

/// ESP13: a missing key is still nothing to rotate, whatever its directory holds; an unfinished
/// rotation over an empty store keeps both keys.
#[test]
fn test_esp13_missing_key_is_skipped_and_an_unfinished_rotation_is_kept() {
    let host = Host::new();
    let config = host.relocated();
    let (_, summary) = rekey(&config, &[]).unwrap();
    assert!(summary.templates.skipped.is_some() && summary.evidence.skipped.is_some());
    assert_eq!(
        summary.templates.key_file,
        host.path("m.key").to_str().unwrap()
    );
    assert!(!host.path("m.key").exists());

    let key = host.path("m.key");
    let old_key = MasterKey::load_or_create(&key).unwrap();
    fs::copy(&key, staged_key_path(&key)).unwrap();
    assert!(matches!(
        rekey(&config, &[]),
        Err(EnrollmentCliError::RekeyEmptyStore(_))
    ));
    assert_eq!(MasterKey::load_existing(&key).unwrap(), old_key);
    assert!(staged_key_path(&key).exists());
    assert_eq!(RekeyStore::Templates.to_string(), "templates");
}

/// ESP11 for a sealed key: refused before the credential is decrypted, and the credential is the
/// key file named.
#[test]
fn test_esp11_a_sealed_key_of_an_empty_store_is_kept() {
    let host = Host::new();
    let config = host.relocated();
    let credential = sealed_key_path(&host.path("e.key"));
    fs::write(&credential, b"sealed").unwrap();
    match rekey(&config, &[]) {
        Err(EnrollmentCliError::RekeyEmptyStore(message)) => {
            assert!(message.contains(credential.to_str().unwrap()), "{message}");
        }
        other => panic!("expected RekeyEmptyStore, got {other:?}"),
    }
    assert_eq!(fs::read(&credential).unwrap(), b"sealed");
}

/// The credential is the name and the key, unencrypted.
struct PlainSealer;

impl CredentialSealer for PlainSealer {
    fn check_available(&self, _require_tpm2: bool) -> Result<(), BiometricStoreError> {
        Ok(())
    }

    fn seal(&self, name: &str, plaintext: &[u8]) -> Result<Vec<u8>, BiometricStoreError> {
        Ok([name.as_bytes(), b"=", plaintext].concat())
    }

    fn unseal(&self, name: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, BiometricStoreError> {
        sealed
            .strip_prefix([name.as_bytes(), b"="].concat().as_slice())
            .map(|key| Zeroizing::new(key.to_vec()))
            .ok_or_else(|| BiometricStoreError::CredentialCommand("wrong name".to_string()))
    }
}

/// One template and one snapshot under one key file, `one.key`.
fn shared_key_host() -> (Host, RekeyPaths) {
    let host = Host::new();
    let key = host.path("one.key");
    enroll(&key, &host.path("templates"), 1);
    store_snapshot(&key, &host.path("snapshots"));
    let paths = RekeyPaths {
        key_path: key.clone(),
        evidence_key_path: key,
        ..host.rekey_paths()
    };
    (host, paths)
}

/// Every regular file under `dir` with its bytes, except the key lock.
fn files(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files(&path));
        } else if path.extension().is_none_or(|ext| ext != "lock") {
            found.push((path.clone(), fs::read(&path).unwrap_or_default()));
        }
    }
    found.sort();
    found
}

/// ESP16 (GitHub #949): `rekey` refuses one key file for both stores, however it is named, and
/// no confirmation bypasses the refusal.
#[test]
fn test_esp16_rekey_refuses_one_key_file_for_both_stores() {
    let assert_refused = |host: &Host, paths: &RekeyPaths| {
        let before = files(host.root.path());
        for allow in [&[] as &[_], &[RekeyStore::Templates, RekeyStore::Evidence]] {
            let message = match run_rekey_paths(paths, allow, &PlainSealer, false) {
                Err(EnrollmentCliError::SharedKeyFile(message)) => message,
                other => panic!("expected SharedKeyFile, got {other:?}"),
            };
            for name in [
                "[pipeline] master_key_path",
                "[pipeline.evidence] key_path",
                paths.key_path.to_str().unwrap(),
                paths.evidence_key_path.to_str().unwrap(),
            ] {
                assert!(message.contains(name), "{name} in {message}");
            }
            assert_eq!(files(host.root.path()), before, "nothing changes");
        }
    };

    // The same path, plain then sealed.
    let (host, paths) = shared_key_host();
    assert_refused(&host, &paths);
    run_keys_seal(
        &paths.key_path,
        &paths.evidence_key_path,
        &PlainSealer,
        false,
    )
    .unwrap();
    assert!(!paths.key_path.exists());
    assert_refused(&host, &paths);

    // The credentials are hard links of each other.
    let linked = RekeyPaths {
        evidence_key_path: host.path("other.key"),
        ..paths.clone()
    };
    fs::hard_link(
        sealed_key_path(&linked.key_path),
        sealed_key_path(&linked.evidence_key_path),
    )
    .unwrap();
    assert_refused(&host, &linked);

    // A hard link, and a symbolic link in a parent directory.
    let (host, mut paths) = shared_key_host();
    paths.evidence_key_path = host.path("hard.key");
    fs::hard_link(&paths.key_path, &paths.evidence_key_path).unwrap();
    assert_refused(&host, &paths);
    fs::remove_file(&paths.evidence_key_path).unwrap();
    fs::create_dir(host.path("sub")).unwrap();
    std::os::unix::fs::symlink(host.root.path(), host.path("sub").join("up")).unwrap();
    paths.evidence_key_path = host.path("sub").join("up").join("one.key");
    let before = fs::read(&paths.key_path).unwrap();
    assert!(matches!(
        run_rekey_paths(&paths, &[], &PlainSealer, false),
        Err(EnrollmentCliError::SharedKeyFile(_))
    ));
    assert_eq!(fs::read(&paths.key_path).unwrap(), before);

    // Two paths that cannot be compared.
    let (host, mut paths) = shared_key_host();
    std::os::unix::fs::symlink(host.path("loop"), host.path("loop")).unwrap();
    paths.evidence_key_path = host.path("loop").join("one.key");
    let before = fs::read(&paths.key_path).unwrap();
    assert!(matches!(
        run_rekey_paths(&paths, &[], &PlainSealer, false),
        Err(EnrollmentCliError::SharedKeyFile(_))
    ));
    assert_eq!(fs::read(&paths.key_path).unwrap(), before);
}

/// ESP16: the documented way out, a copy of the key for the evidence store, keeps both stores.
#[test]
fn test_esp16_a_copy_of_the_shared_key_makes_the_rotation_possible() {
    let (host, mut paths) = shared_key_host();
    paths.evidence_key_path = host.path("copy.key");
    fs::copy(&paths.key_path, &paths.evidence_key_path).unwrap();
    for _ in 0..2 {
        // The second run reads every file under the keys of the first.
        let summary = run_rekey_paths(&paths, &[], &PlainSealer, false).unwrap();
        assert!(!summary.has_failures(), "{summary:?}");
        assert_eq!(
            (summary.templates.rewritten, summary.evidence.rewritten),
            (1, 1)
        );
    }
}

/// ESP17: `keys seal` and `keys unseal` overwrite the file they retire, so they refuse two hard
/// links of one key; one path given twice is sealed once and keeps working.
#[test]
fn test_esp17_keys_seal_and_unseal_never_wipe_a_linked_key() {
    let (host, paths) = shared_key_host();
    let key = fs::read(&paths.key_path).unwrap();
    let sealed = run_keys_seal(&paths.key_path, &paths.key_path, &PlainSealer, false).unwrap();
    assert_eq!(sealed.evidence_key, "already_sealed");
    run_keys_unseal(&paths.key_path, &paths.key_path, &PlainSealer, false).unwrap();
    assert_eq!(fs::read(&paths.key_path).unwrap(), key);

    fs::create_dir(host.path("sub")).unwrap();
    let link = host.path("sub").join("one.key");
    fs::hard_link(&paths.key_path, &link).unwrap();
    assert!(matches!(
        run_keys_seal(&paths.key_path, &link, &PlainSealer, false),
        Err(EnrollmentCliError::SharedKeyFile(_))
    ));
    assert_eq!(fs::read(&link).unwrap(), key);
    assert_eq!(fs::read(&paths.key_path).unwrap(), key);

    fs::remove_file(&link).unwrap();
    run_keys_seal(&paths.key_path, &link, &PlainSealer, false).unwrap();
    let credential = fs::read(sealed_key_path(&paths.key_path)).unwrap();
    fs::hard_link(sealed_key_path(&paths.key_path), sealed_key_path(&link)).unwrap();
    assert!(matches!(
        run_keys_unseal(&paths.key_path, &link, &PlainSealer, false),
        Err(EnrollmentCliError::SharedKeyFile(_))
    ));
    assert_eq!(fs::read(sealed_key_path(&link)).unwrap(), credential);
}

/// ESP15 for `rekey`: a linked partition stops the run before the templates change too, and the
/// message never proposes `--allow-empty`.
#[test]
fn test_esp15_rekey_names_a_linked_partition_before_any_change() {
    let host = Host::new();
    let config = host.relocated();
    enroll(&host.path("m.key"), &host.path("templates"), 1);
    store_snapshot(&host.path("e.key"), &host.path("snapshots"));
    let partition = host.path("snapshots").join("2026-12-01");
    fs::rename(&partition, host.path("moved")).unwrap();
    std::os::unix::fs::symlink(host.path("moved"), &partition).unwrap();
    let before = files(host.root.path());

    let message = rekey(&config, &[]).unwrap_err().to_string();
    assert!(message.contains(partition.to_str().unwrap()), "{message}");
    assert!(!message.contains("--allow-empty"), "{message}");
    assert!(rekey(&config, &["--allow-empty", "evidence"]).is_err());
    assert_eq!(files(host.root.path()), before);
}

/// ESP9: the refusal of a configured path says which key of which file it comes from; the
/// refusal of an option does not.
#[test]
fn test_esp9_a_refused_path_names_its_key_of_the_config() {
    let host = Host::new();
    for (table, key) in [
        ("[pipeline]", "biometrics_dir"),
        ("[pipeline]", "master_key_path"),
        ("[pipeline.evidence]", "base_dir"),
        ("[pipeline.evidence]", "key_path"),
    ] {
        let config = host.write_config(&format!("{table}\n{key} = \"/srv/x\"\n"));
        let message = rekey(&config, &[]).unwrap_err().to_string();
        for name in [
            "/srv/x",
            &format!("{table} {key}"),
            host.path("daemon.toml").to_str().unwrap(),
        ] {
            assert!(message.contains(name), "{name} in {message}");
        }
    }
    let config = StorePathConfig::read(&host.path("absent.toml"));
    let message = rekey(&config, &["--evidence-dir", "/srv/x"])
        .unwrap_err()
        .to_string();
    assert!(!message.contains("daemon.toml"), "{message}");
}

/// ESP10: `migrate` opens both stores of `daemon.toml`.
#[test]
fn test_esp10_migrate_opens_the_stores_of_the_daemon_config() {
    let host = Host::new();
    let config = host.relocated();
    enroll(&host.path("m.key"), &host.path("templates"), 7);
    store_snapshot(&host.path("e.key"), &host.path("snapshots"));

    let templates = build_templates_for_migration(&cli(&["migrate"]), &config)
        .unwrap()
        .unwrap();
    assert!(templates.get(7).unwrap().is_some());
    let evidence = build_evidence_for_migration(&MigrateArgs::default(), &config)
        .unwrap()
        .unwrap();
    let snapshots = evidence.list_snapshots_for_date("2026-12-01").unwrap();
    assert_eq!(snapshots.len(), 1);
    assert!(snapshots
        .iter()
        .all(|path| path.starts_with(host.path("snapshots"))));
}
